use crate::state::AppState;
use crate::wsl::parse_wsl_path;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunnerLogPayload {
    pub stream: String,
    pub line: String,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RunnerStatusPayload {
    pub is_running: bool,
    pub mode: Option<String>,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct GitDiffPayload {
    pub branch: String,
    pub diff: String,
    pub files_changed: usize,
    pub stash_count: usize,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SubagentToolCall {
    pub id: String,
    pub tool: String,
    pub status: String,
    pub summary: String,
    pub output_preview: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SessionInspectionPayload {
    pub session_id: String,
    pub agent_name: String,
    pub title: String,
    pub verdict: Option<String>,
    pub final_message: String,
    pub modified_files: Vec<String>,
    pub tool_calls: Vec<SubagentToolCall>,
}

#[tauri::command]
pub fn set_project_path(path: String, state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let root = PathBuf::from(&path);
    if !root.exists() {
        return Err("Le répertoire sélectionné n'existe pas.".into());
    }

    let specs_dir = root.join("specs");
    let mut specs = Vec::new();
    if specs_dir.exists() {
        if let Ok(entries) = fs::read_dir(specs_dir) {
            for entry in entries.flatten() {
                if entry.path().extension().and_then(|s| s.to_str()) == Some("md") {
                    if let Some(name) = entry.file_name().to_str() {
                        specs.push(name.to_string());
                    }
                }
            }
        }
    }
    specs.sort();

    *state.active_project.lock().unwrap() = Some(root);
    Ok(specs)
}

#[tauri::command]
pub fn read_plan(state: State<'_, AppState>) -> Result<String, String> {
    let guard = state.active_project.lock().unwrap();
    let root = guard.as_ref().ok_or("Aucun projet actif")?;
    let plan_path = root.join("PLAN.md");

    if !plan_path.exists() {
        return Ok(String::new());
    }
    fs::read_to_string(plan_path).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn write_plan(content: String, state: State<'_, AppState>) -> Result<(), String> {
    let guard = state.active_project.lock().unwrap();
    let root = guard.as_ref().ok_or("Aucun projet actif")?;
    let plan_path = root.join("PLAN.md");
    fs::write(plan_path, content).map_err(|e| e.to_string())
}

fn run_git_cmd(project_path: &PathBuf, git_args: &[&str]) -> Result<String, String> {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = if let Some(wsl) = parse_wsl_path(project_path) {
        let mut c = std::process::Command::new("wsl.exe");
        c.args(["-d", &wsl.distro, "--cd", &wsl.linux_path, "git"]);
        c.args(git_args);
        #[cfg(target_os = "windows")]
        c.creation_flags(0x08000000);
        c
    } else {
        let mut c = std::process::Command::new("git");
        c.current_dir(project_path);
        c.args(git_args);
        #[cfg(target_os = "windows")]
        c.creation_flags(0x08000000);
        c
    };

    let output = cmd.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[tauri::command]
pub fn get_git_diff(state: State<'_, AppState>) -> Result<GitDiffPayload, String> {
    let project_path = {
        let guard = state.active_project.lock().unwrap();
        guard.clone().ok_or("Aucun projet actif")?
    };

    let branch = run_git_cmd(&project_path, &["rev-parse", "--abbrev-ref", "HEAD"])
        .unwrap_or_else(|_| "unknown".into())
        .trim()
        .to_string();

    let diff = if branch == "develop" || branch == "main" || branch == "master" {
        let local_changes = run_git_cmd(&project_path, &["diff", "HEAD"]).unwrap_or_default();
        if !local_changes.trim().is_empty() {
            local_changes
        } else {
            run_git_cmd(&project_path, &["diff", &format!("origin/{}", branch)]).unwrap_or_default()
        }
    } else {
        run_git_cmd(&project_path, &["diff", "develop"])
            .or_else(|_| run_git_cmd(&project_path, &["diff", "origin/develop"]))
            .or_else(|_| run_git_cmd(&project_path, &["diff", "HEAD"]))
            .unwrap_or_default()
    };

    let files_changed = diff
        .lines()
        .filter(|line| line.starts_with("diff --git "))
        .count();

    let stash_list = run_git_cmd(&project_path, &["stash", "list"]).unwrap_or_default();
    let stash_count = stash_list.lines().filter(|l| !l.trim().is_empty()).count();

    Ok(GitDiffPayload {
        branch,
        diff,
        files_changed,
        stash_count,
    })
}

fn inspect_session_wsl(distro: &str, session_id: &str) -> Result<SessionInspectionPayload, String> {
    let js_script = r#"
const { DatabaseSync } = require('node:sqlite');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');

const sessionId = process.env.DF_SESSION_ID || '';
const dbPath = path.join(os.homedir(), '.local/share/opencode/opencode.db');
if (!fs.existsSync(dbPath)) {
  throw new Error('Base opencode.db introuvable');
}

const db = new DatabaseSync(dbPath, { readOnly: true });
db.exec('PRAGMA busy_timeout = 500;');

const sess = db.prepare('SELECT id, title, agent FROM session_v2 WHERE id = ?').get(sessionId);
if (!sess) {
  throw new Error('Session introuvable : ' + sessionId);
}

const rows = db.prepare(`
  SELECT p.message_id, p.ordinal, p.type AS ptype, p.call_id, p.data AS pdata, m.data AS mdata
  FROM session_part p
  LEFT JOIN session_message m ON p.message_id = m.id
  WHERE p.session_id = ?
  ORDER BY p.time_created ASC, p.ordinal ASC
`).all(sessionId);

let agentName = sess.agent || sess.title || 'subagent';
let finalMessage = '';
const modifiedFiles = new Set();
const toolCalls = [];

for (const row of rows) {
  let p = {}, m = {};
  try { p = JSON.parse(row.pdata || '{}'); } catch {}
  try { m = JSON.parse(row.mdata || '{}'); } catch {}

  if (m.agent) agentName = m.agent;

  const ptype = row.ptype || p.type || '';
  if (ptype === 'text' && typeof p.text === 'string' && p.text.trim()) {
    finalMessage = p.text.trim();
  } else if (ptype === 'tool' || ptype === 'tool-invocation') {
    const tool = p.name || p.tool || p.toolName || 'unknown';
    const stRaw = p.state;
    const inp = (stRaw && stRaw.input) || p.input || p.args || {};
    const st = (stRaw && typeof stRaw === 'object') ? stRaw.status : (stRaw || 'completed');
    const status = ['running', 'pending', 'call'].includes(st) ? 'running' : (st === 'error' ? 'error' : 'completed');

    const targetPath = inp.filePath || inp.path || inp.file;
    if (['write', 'edit', 'patch', 'multiedit'].includes(tool) && typeof targetPath === 'string') {
      modifiedFiles.add(targetPath);
    }

    let summary = '';
    if (typeof targetPath === 'string') summary = targetPath;
    else if (typeof inp.command === 'string') summary = inp.command;
    else if (typeof inp.pattern === 'string') summary = inp.pattern;
    else if (typeof inp.subagent_type === 'string') summary = '@' + inp.subagent_type;
    else summary = JSON.stringify(inp).slice(0, 120);

    let outPreview = null;
    if (stRaw && typeof stRaw === 'object' && stRaw.output) {
      outPreview = String(stRaw.output).slice(0, 300);
    } else if (p.output) {
      outPreview = String(p.output).slice(0, 300);
    }

    const tcId = row.call_id ? `${row.message_id}_${row.call_id}` : `${row.message_id}_${row.ordinal}`;
    toolCalls.push({
      id: String(tcId),
      tool: String(tool),
      status,
      summary: String(summary),
      outputPreview: outPreview
    });
  }
}

let verdict = null;
const upper = finalMessage.toUpperCase();
if (upper.includes('À CORRIGER') || upper.includes('A CORRIGER') || upper.includes('NON VALIDÉ') || upper.includes('BLOQUANT')) {
  verdict = 'À CORRIGER';
} else if (upper.includes('VALIDÉ') || upper.includes('VALIDE') || upper.includes('APPROUVÉ')) {
  verdict = 'VALIDÉ';
}

console.log(JSON.stringify({
  sessionId: String(sess.id),
  agentName: String(agentName),
  title: String(sess.title || ''),
  verdict,
  finalMessage: finalMessage.slice(-2500),
  modifiedFiles: Array.from(modifiedFiles),
  toolCalls
}));
"#;

    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = std::process::Command::new("wsl.exe");
    cmd.args([
        "-d",
        distro,
        "bash",
        "-c",
        "export PATH=\"$HOME/.nvm/versions/node/$(ls -1 $HOME/.nvm/versions/node 2>/dev/null | tail -n 1)/bin:$HOME/.local/share/fnm/aliases/default/bin:$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin:$PATH\"; node -",
    ]);
    cmd.env("DF_SESSION_ID", session_id);
    cmd.env("WSLENV", "DF_SESSION_ID/u");
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000);

    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(js_script.as_bytes())
            .map_err(|e| e.to_string())?;
    }

    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let json_line = stdout_str
        .lines()
        .rev()
        .find(|l| l.trim().starts_with('{'))
        .ok_or_else(|| format!("Sortie non-JSON de node: {}", stdout_str.trim()))?;

    serde_json::from_str(json_line).map_err(|e| e.to_string())
}

fn inspect_session_local(session_id: &str) -> Result<SessionInspectionPayload, String> {
    let db_path = dirs::data_local_dir()
        .map(|d| d.join("opencode").join("opencode.db"))
        .ok_or("Répertoire AppData introuvable")?;

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&db_path, flags).map_err(|e| e.to_string())?;
    conn.busy_timeout(Duration::from_millis(500)).map_err(|e| e.to_string())?;

    let (title, sess_agent): (String, Option<String>) = conn
        .query_row(
            "SELECT title, agent FROM session_v2 WHERE id = ?1",
            [session_id],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(1)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT p.message_id, p.ordinal, p.type, p.call_id, p.data, m.data 
             FROM session_part p
             LEFT JOIN session_message m ON p.message_id = m.id 
             WHERE p.session_id = ?1 ORDER BY p.time_created ASC, p.ordinal ASC",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([session_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                row.get::<_, Option<String>>(5)?.unwrap_or_default(),
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut agent_name = sess_agent.unwrap_or_else(|| {
        if title.is_empty() {
            "subagent".to_string()
        } else {
            title.clone()
        }
    });
    let mut final_message = String::new();
    let mut modified_files: Vec<String> = Vec::new();
    let mut tool_calls: Vec<SubagentToolCall> = Vec::new();

    for row in rows.flatten() {
        let (msg_id, ordinal, ptype_col, call_id, pdata, mdata) = row;
        let p: Value = serde_json::from_str(&pdata).unwrap_or(Value::Null);
        let m: Value = serde_json::from_str(&mdata).unwrap_or(Value::Null);

        if let Some(ag) = m.get("agent").and_then(|v| v.as_str()) {
            agent_name = ag.to_string();
        }

        let ptype = if !ptype_col.is_empty() {
            ptype_col.as_str()
        } else {
            p.get("type").and_then(|v| v.as_str()).unwrap_or("")
        };

        if ptype == "text" {
            if let Some(txt) = p.get("text").and_then(|v| v.as_str()) {
                if !txt.trim().is_empty() {
                    final_message = txt.trim().to_string();
                }
            }
        } else if ptype == "tool" || ptype == "tool-invocation" {
            let tool = p
                .get("name")
                .or_else(|| p.get("tool"))
                .or_else(|| p.get("toolName"))
                .and_then(|v| v.as_str())
                .unwrap_or("unknown");
            let inp = p
                .pointer("/state/input")
                .or_else(|| p.get("input"))
                .or_else(|| p.get("args"))
                .cloned()
                .unwrap_or(Value::Null);
            let st_str = p
                .get("state")
                .and_then(|s| s.get("status").or(Some(s)))
                .and_then(|v| v.as_str())
                .unwrap_or("completed");
            let status = match st_str {
                "running" | "pending" | "call" => "running",
                "error" => "error",
                _ => "completed",
            };

            let target = inp
                .get("filePath")
                .or_else(|| inp.get("path"))
                .or_else(|| inp.get("file"))
                .and_then(|v| v.as_str());

            if matches!(tool, "write" | "edit" | "patch" | "multiedit") {
                if let Some(path_str) = target {
                    if !modified_files.contains(&path_str.to_string()) {
                        modified_files.push(path_str.to_string());
                    }
                }
            }

            let summary = if let Some(path_str) = target {
                path_str.to_string()
            } else if let Some(cmd_str) = inp.get("command").and_then(|v| v.as_str()) {
                cmd_str.to_string()
            } else if let Some(pat_str) = inp.get("pattern").and_then(|v| v.as_str()) {
                pat_str.to_string()
            } else {
                inp.to_string().chars().take(120).collect()
            };

            let out_preview = p
                .get("state")
                .and_then(|s| s.get("output"))
                .or_else(|| p.get("output"))
                .and_then(|v| v.as_str())
                .map(|s| s.chars().take(300).collect());

            let tc_id = match call_id {
                Some(cid) => format!("{}_{}", msg_id, cid),
                None => format!("{}_{}", msg_id, ordinal),
            };

            tool_calls.push(SubagentToolCall {
                id: tc_id,
                tool: tool.to_string(),
                status: status.to_string(),
                summary,
                output_preview: out_preview,
            });
        }
    }

    let upper = final_message.to_uppercase();
    let verdict = if upper.contains("À CORRIGER") || upper.contains("A CORRIGER") || upper.contains("BLOQUANT") {
        Some("À CORRIGER".to_string())
    } else if upper.contains("VALIDÉ") || upper.contains("VALIDE") || upper.contains("APPROUVÉ") {
        Some("VALIDÉ".to_string())
    } else {
        None
    };

    let truncated_msg: String = final_message
        .chars()
        .rev()
        .take(2500)
        .collect::<String>()
        .chars()
        .rev()
        .collect();

    Ok(SessionInspectionPayload {
        session_id: session_id.to_string(),
        agent_name,
        title,
        verdict,
        final_message: truncated_msg,
        modified_files,
        tool_calls,
    })
}

#[tauri::command]
pub fn inspect_session(
    session_id: String,
    state: State<'_, AppState>,
) -> Result<SessionInspectionPayload, String> {
    let active_proj = {
        let guard = state.active_project.lock().unwrap();
        guard.clone()
    };

    match active_proj {
        Some(ref path) => {
            if let Some(wsl) = parse_wsl_path(path) {
                inspect_session_wsl(&wsl.distro, &session_id)
            } else {
                inspect_session_local(&session_id)
            }
        }
        None => inspect_session_wsl("Ubuntu-24.04", &session_id),
    }
}

fn build_prompt(
    mode: &str,
    spec_file: Option<&str>,
    custom_prompt: Option<&str>,
) -> Result<String, String> {
    match mode {
        "plan" => {
            let spec = spec_file.ok_or("Veuillez sélectionner une spécification (.md) pour le mode Plan.")?;
            Ok(format!(
                "Phase 1 uniquement : Analyse la spécification specs/{spec} et rédige le contrat détaillé dans PLAN.md à la racine. Ne modifie aucun code source et ne délègue pas encore l'implémentation."
            ))
        }
        "run" => {
            let spec = spec_file.ok_or("Veuillez sélectionner une spécification (.md) pour le mode Run.")?;
            Ok(format!(
                "Exécute le workflow complet (Phases 1 à 3) pour la spécification specs/{spec} en suivant strictement AGENTS.md et les garde-fous."
            ))
        }
        "resume" => Ok(
            "Mode Resume : Reprends l'exécution à partir du contrat existant PLAN.md et de l'état courant du dépôt Git (git status / git diff develop...HEAD). Termine les étapes restantes et lance les revues."
                .to_string(),
        ),
        "custom" => {
            let text = custom_prompt
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .ok_or("Veuillez saisir une instruction avant d'envoyer.")?;
            Ok(text.to_string())
        }
        _ => Err(format!("Mode d'exécution inconnu : {}", mode)),
    }
}

#[tauri::command]
pub async fn run_factory(
    mode: String,
    spec_file: Option<String>,
    custom_prompt: Option<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    {
        let mut running = state.is_running.lock().unwrap();
        if *running {
            return Err("Une session OpenCode est déjà en cours d'exécution.".into());
        }
        *running = true;
    }

    let project_path = {
        let guard = state.active_project.lock().unwrap();
        guard.clone().ok_or_else(|| {
            *state.is_running.lock().unwrap() = false;
            "Aucun projet actif sélectionné.".to_string()
        })?
    };

    let prompt = match build_prompt(&mode, spec_file.as_deref(), custom_prompt.as_deref()) {
        Ok(p) => p,
        Err(e) => {
            *state.is_running.lock().unwrap() = false;
            return Err(e);
        }
    };

    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();
    *state.stop_tx.lock().unwrap() = Some(stop_tx);

    let _ = app.emit(
        "runner-status",
        RunnerStatusPayload {
            is_running: true,
            mode: Some(mode.clone()),
            exit_code: None,
        },
    );

    let _ = app.emit(
        "runner-log",
        RunnerLogPayload {
            stream: "system".into(),
            line: format!("Démarrage OpenCode [mode: {}]...", mode.to_uppercase()),
        },
    );

    let app_clone = app.clone();
    let mode_clone = mode.clone();

    tauri::async_runtime::spawn(async move {
        let mut cmd = if let Some(wsl) = parse_wsl_path(&project_path) {
            let mut c = Command::new("wsl.exe");
            c.args([
                "-d",
                &wsl.distro,
                "--cd",
                &wsl.linux_path,
                "bash",
                "-c",
                "export PATH=\"$HOME/.nvm/versions/node/$(ls -1 $HOME/.nvm/versions/node 2>/dev/null | tail -n 1)/bin:$HOME/.local/share/fnm/aliases/default/bin:$HOME/.opencode/bin:$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin:$PATH\"; exec opencode run --agent feature-architect \"$DF_PROMPT\"",
            ]);
            c.env("DF_PROMPT", &prompt);
            c.env("WSLENV", "DF_PROMPT/u");
            #[cfg(target_os = "windows")]
            c.creation_flags(0x08000000);
            c
        } else {
            let mut c = Command::new("opencode");
            c.current_dir(&project_path);
            c.args(["run", "--agent", "feature-architect", &prompt]);
            #[cfg(target_os = "windows")]
            c.creation_flags(0x08000000);
            c
        };

        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = app_clone.emit(
                    "runner-log",
                    RunnerLogPayload {
                        stream: "stderr".into(),
                        line: format!("Échec du lancement d'OpenCode : {}", e),
                    },
                );
                let st = app_clone.state::<AppState>();
                *st.is_running.lock().unwrap() = false;
                *st.stop_tx.lock().unwrap() = None;
                let _ = app_clone.emit(
                    "runner-status",
                    RunnerStatusPayload {
                        is_running: false,
                        mode: Some(mode_clone),
                        exit_code: Some(-1),
                    },
                );
                return;
            }
        };

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        if let Some(out) = stdout {
            let app_out = app_clone.clone();
            tauri::async_runtime::spawn(async move {
                let mut reader = BufReader::new(out).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let _ = app_out.emit(
                        "runner-log",
                        RunnerLogPayload {
                            stream: "stdout".into(),
                            line,
                        },
                    );
                }
            });
        }

        if let Some(err) = stderr {
            let app_err = app_clone.clone();
            tauri::async_runtime::spawn(async move {
                let mut reader = BufReader::new(err).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let _ = app_err.emit(
                        "runner-log",
                        RunnerLogPayload {
                            stream: "stderr".into(),
                            line,
                        },
                    );
                }
            });
        }

        let exit_code = tokio::select! {
            status = child.wait() => {
                status.ok().and_then(|s| s.code())
            }
            _ = &mut stop_rx => {
                let _ = app_clone.emit(
                    "runner-log",
                    RunnerLogPayload {
                        stream: "system".into(),
                        line: "Arrêt manuel demandé : interruption du processus OpenCode...".into(),
                    },
                );
                let _ = child.kill().await;
                Some(130)
            }
        };

        let st = app_clone.state::<AppState>();
        *st.is_running.lock().unwrap() = false;
        *st.stop_tx.lock().unwrap() = None;

        let _ = app_clone.emit(
            "runner-log",
            RunnerLogPayload {
                stream: "system".into(),
                line: format!("Session terminée (code : {}).", exit_code.unwrap_or(-1)),
            },
        );

        let _ = app_clone.emit(
            "runner-status",
            RunnerStatusPayload {
                is_running: false,
                mode: Some(mode_clone),
                exit_code,
            },
        );
    });

    Ok(())
}

#[tauri::command]
pub fn stop_factory(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(tx) = state.stop_tx.lock().unwrap().take() {
        let _ = tx.send(());
        Ok(())
    } else {
        Err("Aucune session en cours à arrêter.".into())
    }
}
