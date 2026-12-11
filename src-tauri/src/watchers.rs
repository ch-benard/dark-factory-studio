use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::time::sleep;

use crate::state::AppState;

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AgentEvent {
    pub id: String,
    pub session_id: String,
    pub parent_session_id: Option<String>,
    pub agent: String,
    pub action: String,
    pub tool_name: Option<String>,
    pub status: String,
    pub timestamp: i64,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TokenMetrics {
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub context_used: u64,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OpenCodeSyncPayload {
    pub events: Vec<AgentEvent>,
    pub tokens: TokenMetrics,
    pub db_connected: bool,
}

fn get_opencode_db_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|dir| dir.join("opencode").join("opencode.db"))
}

fn poll_sqlite(project_filter: Option<String>) -> Result<OpenCodeSyncPayload, String> {
    let db_path = get_opencode_db_path().ok_or("Impossible de résoudre ~/.local/share")?;
    if !db_path.exists() {
        return Err("Base opencode.db introuvable".into());
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&db_path, flags).map_err(|e| e.to_string())?;
    conn.busy_timeout(Duration::from_millis(500)).map_err(|e| e.to_string())?;

    // 1. Récupération des sessions récentes (principale + sous-agents via parent_id)
    let mut stmt_sessions = conn
        .prepare(
            "SELECT id, parent_id, title, directory, time_updated 
             FROM session 
             ORDER BY time_updated DESC 
             LIMIT 20",
        )
        .map_err(|e| e.to_string())?;

    let sessions: Vec<(String, Option<String>, String, String, i64)> = stmt_sessions
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                row.get::<_, Option<i64>>(4)?.unwrap_or(0),
            ))
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|(_, _, _, dir, _)| {
            project_filter
                .as_ref()
                .map(|p| dir.starts_with(p))
                .unwrap_or(true)
        })
        .collect();

    let mut events = Vec::new();
    let mut total_input = 0u64;
    let mut total_cache = 0u64;
    let mut total_output = 0u64;
    let mut latest_context = 0u64;

    // 2. Extraction des messages & parts (appels d'outils, délégations task, tokens)
    for (sess_id, parent_id, title, _, _) in sessions.iter().take(10) {
        let mut stmt_parts = conn
            .prepare(
                "SELECT p.id, p.data, p.time_created, m.data 
                 FROM part p
                 JOIN message m ON p.message_id = m.id
                 WHERE m.session_id = ?1
                 ORDER BY p.time_created DESC
                 LIMIT 30",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt_parts
            .query_map([sess_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        for row in rows.flatten() {
            let (part_id, part_json, ts, msg_json) = row;
            let p_val: Value = serde_json::from_str(&part_json).unwrap_or(Value::Null);
            let m_val: Value = serde_json::from_str(&msg_json).unwrap_or(Value::Null);

            // Extraction des tokens depuis le message assistant
            if let Some(tokens) = m_val.get("tokens") {
                let inp = tokens.get("input").and_then(|v| v.as_u64()).unwrap_or(0);
                let out = tokens.get("output").and_then(|v| v.as_u64()).unwrap_or(0);
                let cache = tokens
                    .get("cache")
                    .and_then(|c| c.get("read"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);

                total_input += inp;
                total_output += out;
                total_cache += cache;

                if latest_context == 0 && (inp + cache) > 0 {
                    latest_context = inp + cache;
                }
            }

            // Extraction de l'agent actif et de l'outil appelé
            let agent_name = m_val
                .get("agent")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    if parent_id.is_some() {
                        title.clone()
                    } else {
                        "feature-architect".to_string()
                    }
                });

            let part_type = p_val.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if part_type == "tool" || part_type == "tool-invocation" {
                let tool = p_val
                    .get("tool")
                    .or_else(|| p_val.get("toolName"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");

                let state_str = p_val
                    .get("state")
                    .and_then(|s| s.get("status").or(Some(s)))
                    .and_then(|v| v.as_str())
                    .unwrap_or("completed");

                let status = match state_str {
                    "running" | "pending" | "call" => "running",
                    "error" => "error",
                    _ => "completed",
                };

                // Mise en avant des délégations subagent via l'outil `task`
                let action = if tool == "task" {
                    let subagent = p_val
                        .get("input")
                        .or_else(|| p_val.get("args"))
                        .and_then(|a| a.get("subagent_type").or_else(|| a.get("agent")))
                        .and_then(|v| v.as_str())
                        .unwrap_or("subagent");
                    format!("Délégation → @{}", subagent)
                } else {
                    format!("Outil : {}", tool)
                };

                events.push(AgentEvent {
                    id: part_id,
                    session_id: sess_id.clone(),
                    parent_session_id: parent_id.clone(),
                    agent: agent_name,
                    action,
                    tool_name: Some(tool.to_string()),
                    status: status.to_string(),
                    timestamp: ts,
                });
            }
        }
    }

    events.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    events.truncate(50);

    Ok(OpenCodeSyncPayload {
        events,
        tokens: TokenMetrics {
            input_tokens: total_input,
            cache_read_tokens: total_cache,
            output_tokens: total_output,
            context_used: latest_context,
        },
        db_connected: true,
    })
}

pub fn start_sqlite_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let project_filter = {
                let state = app.state::<AppState>();
                let guard = state.active_project.lock().unwrap();
                guard.as_ref().map(|p| p.to_string_lossy().to_string())
            };

            let payload = match poll_sqlite(project_filter) {
                Ok(data) => data,
                Err(_) => OpenCodeSyncPayload {
                    events: vec![],
                    tokens: TokenMetrics {
                        input_tokens: 0,
                        cache_read_tokens: 0,
                        output_tokens: 0,
                        context_used: 0,
                    },
                    db_connected: false,
                },
            };

            let _ = app.emit("opencode-sync", payload);
            sleep(Duration::from_millis(1500)).await;
        }
    });
}
