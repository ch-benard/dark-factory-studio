use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::process::Command;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::time::sleep;

use crate::state::AppState;
use crate::wsl::parse_wsl_path;

#[derive(Debug, Serialize, Deserialize, Clone)]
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

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TokenMetrics {
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    pub context_used: u64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct OpenCodeSyncPayload {
    pub events: Vec<AgentEvent>,
    pub tokens: TokenMetrics,
    pub db_connected: bool,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MinisForumTelemetry {
    pub online: bool,
    pub tokens_per_second: f64,
    pub active_model: String,
}

fn poll_sqlite_wsl(distro: &str, linux_project_dir: &str) -> Result<OpenCodeSyncPayload, String> {
    let clean_js_script = r#"
const { DatabaseSync } = require('node:sqlite');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');

const dbPath = path.join(os.homedir(), '.local/share/opencode/opencode.db');
if (!fs.existsSync(dbPath)) {
  console.log(JSON.stringify({
    dbConnected: false,
    events: [],
    tokens: { inputTokens: 0, cacheReadTokens: 0, outputTokens: 0, contextUsed: 0 }
  }));
  process.exit(0);
}

const projFilter = process.argv[1] || '';
const db = new DatabaseSync(dbPath, { readOnly: true });
db.exec('PRAGMA busy_timeout = 500;');

const sessions = db.prepare('SELECT id, parent_id, title, directory, time_updated FROM session ORDER BY time_updated DESC LIMIT 20').all()
  .filter(s => !projFilter || (s.directory || '').startsWith(projFilter));

const events = [];
let totIn = 0, totCache = 0, totOut = 0, latestCtx = 0;

const stmtParts = db.prepare(`
  SELECT p.id AS pid, p.data AS pdata, p.time_created AS ts, m.data AS mdata 
  FROM part p JOIN message m ON p.message_id = m.id 
  WHERE m.session_id = ? ORDER BY p.time_created DESC LIMIT 30
`);

for (const sess of sessions.slice(0, 10)) {
  for (const row of stmtParts.all(sess.id)) {
    let p = {}, m = {};
    try { p = JSON.parse(row.pdata || '{}'); } catch {}
    try { m = JSON.parse(row.mdata || '{}'); } catch {}

    if (m.tokens && typeof m.tokens === 'object') {
      const inp = Number(m.tokens.input || 0);
      const out = Number(m.tokens.output || 0);
      const cache = Number((m.tokens.cache && m.tokens.cache.read) || 0);
      totIn += inp;
      totOut += out;
      totCache += cache;
      if (latestCtx === 0 && (inp + cache) > 0) {
        latestCtx = inp + cache;
      }
    }

    const agent = m.agent || (sess.parent_id ? sess.title : 'feature-architect') || 'feature-architect';
    const ptype = p.type || '';
    if (ptype === 'tool' || ptype === 'tool-invocation') {
      const tool = p.tool || p.toolName || 'unknown';
      const stRaw = p.state;
      const st = (stRaw && typeof stRaw === 'object') ? stRaw.status : (stRaw || 'completed');
      const status = ['running', 'pending', 'call'].includes(st) ? 'running' : (st === 'error' ? 'error' : 'completed');

      let action = `Outil : ${tool}`;
      if (tool === 'task') {
        const inpObj = p.input || p.args || {};
        const sub = inpObj.subagent_type || inpObj.agent || 'subagent';
        action = `Délégation → @${sub}`;
      }

      events.push({
        id: String(row.pid),
        sessionId: String(sess.id),
        parentSessionId: sess.parent_id ? String(sess.parent_id) : null,
        agent: String(agent),
        action,
        toolName: String(tool),
        status,
        timestamp: Number(row.ts || 0)
      });
    }
  }
}

events.sort((a, b) => b.timestamp - a.timestamp);
console.log(JSON.stringify({
  dbConnected: true,
  events: events.slice(0, 50),
  tokens: {
    inputTokens: totIn,
    cacheReadTokens: totCache,
    outputTokens: totOut,
    contextUsed: latestCtx
  }
}));
"#;

    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new("wsl.exe");
    cmd.args(["-d", distro, "node", "-e", clean_js_script, linux_project_dir]);

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000);

    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }

    serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
}

fn poll_sqlite_local(project_filter: Option<String>) -> Result<OpenCodeSyncPayload, String> {
    let db_path = dirs::data_local_dir()
        .map(|d| d.join("opencode").join("opencode.db"))
        .ok_or("Répertoire AppData introuvable")?;

    if !db_path.exists() {
        return Err("opencode.db introuvable".into());
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&db_path, flags).map_err(|e| e.to_string())?;
    conn.busy_timeout(Duration::from_millis(500)).map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare("SELECT id, parent_id, title, directory, time_updated FROM session ORDER BY time_updated DESC LIMIT 20")
        .map_err(|e| e.to_string())?;

    let sessions: Vec<(String, Option<String>, String, String, i64)> = stmt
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
    let (mut tot_in, mut tot_cache, mut tot_out, mut latest_ctx) = (0u64, 0u64, 0u64, 0u64);

    for (sess_id, parent_id, title, _, _) in sessions.iter().take(10) {
        let mut stmt_parts = conn
            .prepare(
                "SELECT p.id, p.data, p.time_created, m.data 
                 FROM part p JOIN message m ON p.message_id = m.id 
                 WHERE m.session_id = ?1 ORDER BY p.time_created DESC LIMIT 30",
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

            if let Some(tokens) = m_val.get("tokens") {
                let inp = tokens.get("input").and_then(|v| v.as_u64()).unwrap_or(0);
                let out = tokens.get("output").and_then(|v| v.as_u64()).unwrap_or(0);
                let cache = tokens
                    .get("cache")
                    .and_then(|c| c.get("read"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                tot_in += inp;
                tot_out += out;
                tot_cache += cache;
                if latest_ctx == 0 && (inp + cache) > 0 {
                    latest_ctx = inp + cache;
                }
            }

            let agent_name = m_val
                .get("agent")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| {
                    if parent_id.is_some() {
                        title.clone()
                    } else {
                        "feature-architect".into()
                    }
                });

            let part_type = p_val.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if part_type == "tool" || part_type == "tool-invocation" {
                let tool = p_val
                    .get("tool")
                    .or_else(|| p_val.get("toolName"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown");
                let st_str = p_val
                    .get("state")
                    .and_then(|s| s.get("status").or(Some(s)))
                    .and_then(|v| v.as_str())
                    .unwrap_or("completed");
                let status = match st_str {
                    "running" | "pending" | "call" => "running",
                    "error" => "error",
                    _ => "completed",
                };
                let action = if tool == "task" {
                    let sub = p_val
                        .get("input")
                        .or_else(|| p_val.get("args"))
                        .and_then(|a| a.get("subagent_type").or_else(|| a.get("agent")))
                        .and_then(|v| v.as_str())
                        .unwrap_or("subagent");
                    format!("Délégation → @{}", sub)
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
            input_tokens: tot_in,
            cache_read_tokens: tot_cache,
            output_tokens: tot_out,
            context_used: latest_ctx,
        },
        db_connected: true,
    })
}

pub fn start_sqlite_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let active_proj = {
                let state = app.state::<AppState>();
                let guard = state.active_project.lock().unwrap();
                guard.clone()
            };

            let result = match active_proj {
                Some(ref path) => {
                    if let Some(wsl) = parse_wsl_path(path) {
                        poll_sqlite_wsl(&wsl.distro, &wsl.linux_path)
                    } else {
                        poll_sqlite_local(Some(path.to_string_lossy().to_string()))
                    }
                }
                None => poll_sqlite_wsl("Ubuntu", ""),
            };

            let payload = result.unwrap_or_else(|_| OpenCodeSyncPayload {
                events: vec![],
                tokens: TokenMetrics {
                    input_tokens: 0,
                    cache_read_tokens: 0,
                    output_tokens: 0,
                    context_used: 0,
                },
                db_connected: false,
            });

            let _ = app.emit("opencode-sync", payload);
            sleep(Duration::from_millis(1500)).await;
        }
    });
}

pub fn start_telemetry_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();

        loop {
            let mut online = false;
            let mut tps = 0.0;
            let mut model = "idle".to_string();

            if let Ok(resp) = client.get("http://192.168.1.133:8080/health").send().await {
                online = resp.status().is_success();
            }

            if online {
                if let Ok(resp) = client.get("http://192.168.1.133:8080/slots").send().await {
                    if let Ok(slots) = resp.json::<Value>().await {
                        if let Some(arr) = slots.as_array() {
                            if let Some(first) = arr.first() {
                                if let Some(m) = first.get("model").and_then(|v| v.as_str()) {
                                    model = m.to_string();
                                }
                                if let Some(n_decoded) = first
                                    .pointer("/next_token/0/n_decoded")
                                    .or_else(|| first.get("n_decoded"))
                                    .and_then(|v| v.as_f64())
                                {
                                    if n_decoded > 0.0 {
                                        tps = 31.0;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            let _ = app.emit(
                "minisforum-telemetry",
                MinisForumTelemetry {
                    online,
                    tokens_per_second: tps,
                    active_model: model,
                },
            );

            sleep(Duration::from_secs(3)).await;
        }
    });
}
