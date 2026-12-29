use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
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
    pub debug_error: Option<String>,
    pub computed_tps: f64,
    pub active_model: String,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MinisForumTelemetry {
    pub online: bool,
    pub tokens_per_second: f64,
    pub active_model: String,
    pub engine: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct InferenceTarget {
    base_url: String,
    api_key: Option<String>,
    engine_hint: Option<String>,
    expected_model: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct HealthInfo {
    online: bool,
    model: Option<String>,
    engine: Option<String>,
}

fn strip_jsonc_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;

    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }

        if c == '"' {
            in_string = true;
            out.push(c);
            continue;
        }

        if c == '/' {
            if let Some(&'/') = chars.peek() {
                chars.next();
                for next in chars.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
                continue;
            }
            if let Some(&'*') = chars.peek() {
                chars.next();
                while let Some(next) = chars.next() {
                    if next == '*' && matches!(chars.peek(), Some(&'/')) {
                        chars.next();
                        break;
                    }
                }
                continue;
            }
        }

        out.push(c);
    }

    // Supprime les virgules traînantes avant '}' ou ']' hors chaînes.
    let mut cleaned = String::with_capacity(out.len());
    let mut iter = out.chars().peekable();
    in_string = false;
    escaped = false;

    while let Some(c) = iter.next() {
        if in_string {
            cleaned.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            cleaned.push(c);
            continue;
        }
        if c == ',' {
            let look = iter.clone();
            let mut trailing = false;
            for nc in look {
                if nc.is_whitespace() {
                    continue;
                }
                if nc == '}' || nc == ']' {
                    trailing = true;
                }
                break;
            }
            if trailing {
                continue;
            }
        }
        cleaned.push(c);
    }

    cleaned
}

fn normalize_base_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    let without_v1 = trimmed.strip_suffix("/v1").unwrap_or(trimmed);
    without_v1.trim_end_matches('/').to_string()
}

fn infer_engine_name(id: &str, display_name: Option<&str>) -> Option<String> {
    let combined = format!("{} {}", id, display_name.unwrap_or("")).to_lowercase();
    if combined.contains("basalt") {
        Some("Basalt".to_string())
    } else if combined.contains("strata") {
        Some("Strata".to_string())
    } else if combined.contains("llama") {
        Some("Llama.cpp".to_string())
    } else {
        None
    }
}

fn resolve_api_key_local(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(path_str) = trimmed
        .strip_prefix("{file:")
        .and_then(|s| s.strip_suffix('}'))
    {
        let p = path_str.trim();
        let resolved = if let Some(rest) = p.strip_prefix("~/") {
            dirs::home_dir().map(|h| h.join(rest))
        } else {
            Some(PathBuf::from(p))
        };
        if let Some(file_path) = resolved
            && let Ok(content) = fs::read_to_string(file_path)
        {
            let key = content.trim().to_string();
            if !key.is_empty() {
                return Some(key);
            }
        }
        return None;
    }
    if let Some(var_name) = trimmed
        .strip_prefix("{env:")
        .and_then(|s| s.strip_suffix('}'))
    {
        if let Ok(val) = std::env::var(var_name.trim())
            && !val.trim().is_empty()
        {
            return Some(val.trim().to_string());
        }
        return None;
    }
    if !trimmed.starts_with('{') {
        return Some(trimmed.to_string());
    }
    None
}

fn run_wsl_bash(distro: &str, script: &str, env_pair: Option<(&str, &str)>) -> Option<String> {
    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new("wsl.exe");
    cmd.args(["-d", distro, "bash", "-s"]);
    if let Some((k, v)) = env_pair {
        cmd.env(k, v);
        cmd.env("WSLENV", format!("{}/u", k));
    }
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000);

    let mut child = cmd.spawn().ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let lf_script = script.replace('\r', "");
        stdin.write_all(lf_script.as_bytes()).ok()?;
    }
    let out = child.wait_with_output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

fn resolve_api_key_wsl(distro: &str, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Some(path_str) = trimmed
        .strip_prefix("{file:")
        .and_then(|s| s.strip_suffix('}'))
    {
        let script = r#"p="${DF_KEY_PATH/#\~/$HOME}"
if [ -f "$p" ]; then
  cat "$p"
fi
"#;
        return run_wsl_bash(distro, script, Some(("DF_KEY_PATH", path_str.trim())))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    if let Some(var_name) = trimmed
        .strip_prefix("{env:")
        .and_then(|s| s.strip_suffix('}'))
    {
        let script = "printenv \"$DF_KEY_VAR\" 2>/dev/null\n";
        return run_wsl_bash(distro, script, Some(("DF_KEY_VAR", var_name.trim())))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }
    if !trimmed.starts_with('{') {
        return Some(trimmed.to_string());
    }
    None
}

fn parse_opencode_config_targets<F>(
    raw_jsonc: &str,
    mut resolve_key: F,
    fallback_key: Option<String>,
) -> Vec<InferenceTarget>
where
    F: FnMut(&str) -> Option<String>,
{
    let cleaned = strip_jsonc_comments(raw_jsonc);
    let Ok(root) = serde_json::from_str::<Value>(&cleaned) else {
        return Vec::new();
    };
    let provider_maps: Vec<&serde_json::Map<String, Value>> = ["provider", "providers"]
        .into_iter()
        .filter_map(|key| root.get(key).and_then(|v| v.as_object()))
        .collect();
    if provider_maps.is_empty() {
        return Vec::new();
    }

    let build_target = |pid: &str,
                        pobj: &Value,
                        expected_model: Option<String>,
                        resolve_key: &mut F|
     -> Option<InferenceTarget> {
        let base_raw = pobj
            .pointer("/options/baseURL")
            .or_else(|| pobj.pointer("/options/baseUrl"))
            .or_else(|| pobj.pointer("/settings/baseURL"))
            .or_else(|| pobj.pointer("/settings/baseUrl"))
            .and_then(|v| v.as_str())?;
        let base_url = normalize_base_url(base_raw);
        if base_url.is_empty() {
            return None;
        }
        let api_key = pobj
            .pointer("/options/apiKey")
            .or_else(|| pobj.pointer("/settings/apiKey"))
            .and_then(|v| v.as_str())
            .and_then(&mut *resolve_key)
            .or_else(|| fallback_key.clone());
        let display_name = pobj.get("name").and_then(|v| v.as_str());
        Some(InferenceTarget {
            base_url,
            api_key,
            engine_hint: infer_engine_name(pid, display_name),
            expected_model,
        })
    };

    // Si un modèle actif est configuré (`provider/model`), on cible uniquement son moteur :
    // l'état « MinisForum » reflète ainsi le moteur qui fait réellement tourner le modèle chargé.
    if let Some(model_spec) = root.get("model").and_then(|v| v.as_str())
        && let Some((provider_id, model_id)) = model_spec.split_once('/')
        && let Some(pobj) = provider_maps.iter().find_map(|m| m.get(provider_id))
        && let Some(target) = build_target(
            provider_id,
            pobj,
            Some(model_id.to_string()),
            &mut resolve_key,
        )
    {
        return vec![target];
    }

    // Sinon, repli sur l'ensemble des providers locaux déclarés.
    let mut targets = Vec::new();
    for providers in provider_maps {
        for (pid, pobj) in providers {
            if let Some(target) = build_target(pid, pobj, None, &mut resolve_key) {
                targets.push(target);
            }
        }
    }
    targets
}

fn read_opencode_config_wsl(distro: &str, linux_dir: &str) -> Option<String> {
    let sh_script = r#"
for f in "$DF_PROJ_DIR/opencode.jsonc" "$DF_PROJ_DIR/opencode.json" "$HOME/.config/opencode/opencode.jsonc" "$HOME/.config/opencode/opencode.json"; do
  if [ -n "$f" ] && [ -f "$f" ]; then
    cat "$f"
    exit 0
  fi
done
"#;
    run_wsl_bash(distro, sh_script, Some(("DF_PROJ_DIR", linux_dir)))
}

fn load_inference_targets(project_path: Option<&PathBuf>) -> Vec<InferenceTarget> {
    let fallback_key = load_llama_api_key(project_path);

    // 1. Chemin WSL (ou aucun projet sélectionné -> Ubuntu-24.04 par défaut, comme le watcher SQLite)
    let wsl_info = project_path.and_then(|p| parse_wsl_path(p));
    let is_local_non_wsl = project_path.is_some() && wsl_info.is_none();

    if is_local_non_wsl {
        let mut local_candidates = Vec::new();
        if let Some(proj) = project_path {
            local_candidates.push(proj.join("opencode.jsonc"));
            local_candidates.push(proj.join("opencode.json"));
        }
        if let Some(home) = dirs::home_dir() {
            local_candidates.push(home.join(".config").join("opencode").join("opencode.jsonc"));
            local_candidates.push(home.join(".config").join("opencode").join("opencode.json"));
        }
        for path in local_candidates {
            if let Ok(content) = fs::read_to_string(&path) {
                let targets = parse_opencode_config_targets(
                    &content,
                    resolve_api_key_local,
                    fallback_key.clone(),
                );
                if !targets.is_empty() {
                    return targets;
                }
            }
        }
    }

    let distro = wsl_info
        .as_ref()
        .map(|w| w.distro.clone())
        .unwrap_or_else(|| "Ubuntu-24.04".to_string());
    let linux_dir = wsl_info
        .as_ref()
        .map(|w| w.linux_path.clone())
        .unwrap_or_default();

    if let Some(content) = read_opencode_config_wsl(&distro, &linux_dir) {
        let targets = parse_opencode_config_targets(
            &content,
            |raw| resolve_api_key_wsl(&distro, raw),
            fallback_key.clone(),
        );
        if !targets.is_empty() {
            return targets;
        }
    }

    // Repli si aucun opencode.jsonc/opencode.json n'est trouvé : Basalt (:8090), Strata (:8081), Llama.cpp (:8080)
    vec![
        InferenceTarget {
            base_url: "http://192.168.1.133:8090".to_string(),
            api_key: fallback_key.clone(),
            engine_hint: Some("Basalt".to_string()),
            expected_model: None,
        },
        InferenceTarget {
            base_url: "http://192.168.1.133:8081".to_string(),
            api_key: fallback_key.clone(),
            engine_hint: Some("Strata".to_string()),
            expected_model: None,
        },
        InferenceTarget {
            base_url: "http://192.168.1.133:8080".to_string(),
            api_key: fallback_key,
            engine_hint: Some("Llama.cpp".to_string()),
            expected_model: None,
        },
    ]
}

fn parse_health_response(status_ok: bool, body: &str, engine_hint: Option<&str>) -> HealthInfo {
    if !status_ok {
        return HealthInfo::default();
    }

    let mut info = HealthInfo {
        online: true,
        model: None,
        engine: engine_hint.map(|s| s.to_string()),
    };

    if let Ok(val) = serde_json::from_str::<Value>(body) {
        if let Some(loaded) = val.get("loaded").and_then(|v| v.as_bool())
            && !loaded
        {
            info.online = false;
        }
        if let Some(loading) = val.get("loading").and_then(|v| v.as_bool())
            && loading
        {
            info.online = false;
        }
        if let Some(st) = val.get("status").and_then(|v| v.as_str()) {
            let st_low = st.to_lowercase();
            if st_low != "ok" && st_low != "healthy" {
                info.online = false;
            }
        }
        if let Some(svc) = val.get("service").and_then(|v| v.as_str()) {
            if let Some(known) = infer_engine_name(svc, None) {
                info.engine = Some(known);
            } else if !svc.is_empty() && info.engine.is_none() {
                info.engine = Some(svc.to_string());
            }
        }
        if let Some(m) = val.get("model").and_then(|v| v.as_str())
            && !m.trim().is_empty()
        {
            info.model = Some(m.trim().to_string());
        }
    }

    info
}

fn parse_json_metrics(
    json: &Value,
    prev_generated: &mut Option<(u64, Instant)>,
    now: Instant,
) -> (f64, Option<String>, Option<String>) {
    let model = json
        .pointer("/engine/model")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    // Ne remplace le nom du moteur que si le champ identifie explicitement un moteur connu
    // (sur Basalt, `/engine/engine` contient un numéro de version comme "0.11.0").
    let engine = json
        .pointer("/engine/engine")
        .or_else(|| json.pointer("/engine/version"))
        .and_then(|v| v.as_str())
        .and_then(|s| infer_engine_name(s, None));

    let mut tps = 0.0;
    if let Some(live) = json.get("live").and_then(|v| v.as_object()) {
        let state = live
            .get("state")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        let generated = live.get("generated").and_then(|v| v.as_u64()).unwrap_or(0);

        if let Some(live_tps) = live.get("tok_s").and_then(|v| v.as_f64())
            && live_tps > 0.0
        {
            tps = (live_tps * 10.0).round() / 10.0;
        } else if state == "reading" {
            if let Some(prefill_tps) = live.get("prefill_tok_s_mean").and_then(|v| v.as_f64())
                && prefill_tps > 0.0
            {
                tps = (prefill_tps * 10.0).round() / 10.0;
            }
        } else if generated > 0 && state != "idle" {
            if let Some((prev_gen, t0)) = *prev_generated {
                let dt = now.duration_since(t0).as_secs_f64();
                if dt > 0.1 && generated > prev_gen {
                    let delta = (generated - prev_gen) as f64;
                    tps = ((delta / dt) * 10.0).round() / 10.0;
                }
            }
            if tps == 0.0
                && let Some(mean_tps) = live.get("tok_s_mean").and_then(|v| v.as_f64())
                && mean_tps > 0.0
            {
                tps = (mean_tps * 10.0).round() / 10.0;
            }
        }

        if generated > 0 {
            *prev_generated = Some((generated, now));
        } else {
            *prev_generated = None;
        }
    } else {
        *prev_generated = None;
    }

    (tps, model, engine)
}

fn extract_key_from_env_str(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cleaned = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        if let Some((k, v)) = cleaned.split_once('=') {
            let key = k.trim();
            if key == "LLAMA_API_KEY" || key == "OPENAI_API_KEY" || key == "MINISFORUM_API_KEY" {
                let val = v.trim().trim_matches(['"', '\'']).to_string();
                if !val.is_empty() {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn load_llama_api_key(project_path: Option<&PathBuf>) -> Option<String> {
    for env_var in ["LLAMA_API_KEY", "OPENAI_API_KEY", "MINISFORUM_API_KEY"] {
        if let Ok(val) = std::env::var(env_var)
            && !val.trim().is_empty()
        {
            return Some(val.trim().to_string());
        }
    }

    let mut candidates = Vec::new();
    if let Some(proj) = project_path {
        candidates.push(proj.join(".env"));
        candidates.push(proj.join(".env.local"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(".env"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join(".env"));
        }
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".env"));
    }

    for env_path in candidates {
        if let Ok(content) = fs::read_to_string(&env_path)
            && let Some(key) = extract_key_from_env_str(&content)
        {
            return Some(key);
        }
    }

    let distro = project_path
        .and_then(|p| parse_wsl_path(p))
        .map(|w| w.distro)
        .unwrap_or_else(|| "Ubuntu-24.04".to_string());

    let linux_dir = project_path
        .and_then(|p| parse_wsl_path(p))
        .map(|w| w.linux_path)
        .unwrap_or_default();

    let sh_script = r#"
for f in "$DF_PROJ_DIR/.env" "$DF_PROJ_DIR/.env.local" "$HOME/.env" "$HOME/.bashrc" "$HOME/.profile"; do
  if [ -f "$f" ]; then
    val=$(grep -E '^(export )?(LLAMA_API_KEY|OPENAI_API_KEY|MINISFORUM_API_KEY)=' "$f" | head -n 1 | cut -d '=' -f 2- | tr -d "\"' \r")
    if [ -n "$val" ]; then
      echo "$val"
      exit 0
    fi
  fi
done
if [ -f "$HOME/.config/opencode/opencode.json" ]; then
  grep -oE '"apiKey"\s*:\s*"[^"]+"' "$HOME/.config/opencode/opencode.json" | head -n 1 | cut -d '"' -f 4
fi
"#;

    if let Some(out) = run_wsl_bash(&distro, sh_script, Some(("DF_PROJ_DIR", &linux_dir))) {
        let key = out.trim().to_string();
        if !key.is_empty() && !key.starts_with('{') {
            return Some(key);
        }
    }

    None
}

fn poll_sqlite_wsl(distro: &str, linux_project_dir: &str) -> Result<OpenCodeSyncPayload, String> {
    let js_script = r#"
const { DatabaseSync } = require('node:sqlite');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');

const dbPath = path.join(os.homedir(), '.local/share/opencode/opencode.db');
if (!fs.existsSync(dbPath)) {
  console.log(JSON.stringify({
    dbConnected: false,
    debugError: 'db introuvable: ' + dbPath,
    events: [],
    tokens: { inputTokens: 0, cacheReadTokens: 0, outputTokens: 0, contextUsed: 0 },
    computedTps: 0,
    activeModel: 'idle'
  }));
  process.exit(0);
}

const projFilter = (process.env.DF_PROJ_DIR || '').replace(/\/+$/, '');
const db = new DatabaseSync(dbPath, { readOnly: true });
db.exec('PRAGMA busy_timeout = 500;');

const allSessions = db.prepare(`
  SELECT id, parent_id, title, directory, path, agent, model,
         tokens_input, tokens_output, tokens_cache_read, time_created, time_updated
  FROM session_v2
  ORDER BY time_updated DESC
  LIMIT 40
`).all();

const matchedSessions = allSessions.filter(s => {
  if (!projFilter) return true;
  const dir = (s.directory || s.path || '').replace(/\/+$/, '');
  return dir === projFilter || dir.startsWith(projFilter + '/') || projFilter.startsWith(dir + '/');
});

const sessions = matchedSessions.length > 0 ? matchedSessions : allSessions.slice(0, 8);

function formatRelativeAction(tool, inpObj, rootDir) {
  const cleanRoot = (rootDir || projFilter || '').replace(/\/+$/, '');
  const toRel = (val) => {
    if (typeof val !== 'string') return val;
    if (!cleanRoot) return val;
    const escaped = cleanRoot.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return val.replace(new RegExp(escaped + '/?', 'g'), '');
  };

  if (tool === 'task') {
    const sub = inpObj.subagent_type || inpObj.agent || 'subagent';
    const desc = inpObj.description ? ` (${toRel(inpObj.description)})` : '';
    return `Délégation → @${sub}${desc}`;
  }

  const target = inpObj.filePath || inpObj.path || inpObj.file;
  if (typeof target === 'string') {
    return `${tool} : ${toRel(target)}`;
  }

  if (typeof inpObj.command === 'string') {
    const cmdClean = toRel(inpObj.command).replace(/\s+/g, ' ').trim();
    return `${tool} : ${cmdClean}`;
  }

  if (typeof inpObj.pattern === 'string') {
    const scope = typeof inpObj.include === 'string' ? ` (${toRel(inpObj.include)})` : '';
    return `${tool} : "${inpObj.pattern}"${scope}`;
  }

  return `Outil : ${tool}`;
}

const events = [];
let totIn = 0, totCache = 0, totOut = 0, latestCtx = 0;
let computedTps = 0;
let activeModel = 'idle';

if (sessions.length > 0) {
  const primary = sessions[0];
  activeModel = primary.model || 'idle';

  const recentMsgs = db.prepare(`
    SELECT id, type, data, time_created, time_updated
    FROM session_message
    WHERE session_id = ? AND type = 'assistant'
    ORDER BY time_created DESC, seq DESC
    LIMIT 15
  `).all(primary.id);

  let totalGenMs = 0;
  for (const msg of recentMsgs) {
    let md = {};
    try { md = JSON.parse(msg.data || '{}'); } catch {}

    if (activeModel === 'idle' && md.model) {
      activeModel = typeof md.model === 'string' ? md.model : (md.model.id || 'idle');
    }

    if (md.time && typeof md.time === 'object') {
      const tStart = Number(md.time.firstToken || md.time.created || 0);
      const tEnd = Number(md.time.completed || md.time.streamed || msg.time_updated || 0);
      if (tEnd > tStart) {
        totalGenMs += (tEnd - tStart);
      }
    } else if (Number(msg.time_updated || 0) > Number(msg.time_created || 0)) {
      totalGenMs += (Number(msg.time_updated) - Number(msg.time_created));
    }
  }

  const pOut = Number(primary.tokens_output || 0);
  if (pOut > 0) {
    if (totalGenMs > 200) {
      // Le temps cumulé de génération (firstToken -> completed) reflète le temps réel passé par le GPU
      const rawTps = pOut / (totalGenMs / 1000);
      computedTps = Math.round(rawTps * 10) / 10;
    } else {
      const sessDurationSec = Math.max(1, (Number(primary.time_updated || 0) - Number(primary.time_created || 0)) / 1000);
      computedTps = Math.round((pOut / sessDurationSec) * 10) / 10;
    }
  }

  const sessCtx = Number(primary.tokens_input || 0) + Number(primary.tokens_cache_read || 0);
  const turnCount = Math.max(1, recentMsgs.length);
  if (sessCtx > 32768) {
    const avgPerTurn = Math.round(sessCtx / turnCount);
    latestCtx = avgPerTurn <= 32768 ? avgPerTurn : (sessCtx % 32768);
  } else {
    latestCtx = sessCtx;
  }
}

const stmtParts = db.prepare(`
  SELECT p.message_id, p.ordinal, p.type AS ptype, p.call_id, p.time_created AS ts,
         p.data AS pdata, m.data AS mdata
  FROM session_part p
  LEFT JOIN session_message m ON p.message_id = m.id
  WHERE p.session_id = ?
  ORDER BY p.time_created DESC, p.ordinal DESC
  LIMIT 40
`);

for (const sess of sessions.slice(0, 12)) {
  totIn += Number(sess.tokens_input || 0);
  totOut += Number(sess.tokens_output || 0);
  totCache += Number(sess.tokens_cache_read || 0);
  const sessRoot = sess.directory || sess.path || projFilter;

  for (const row of stmtParts.all(sess.id)) {
    let p = {}, m = {};
    try { p = JSON.parse(row.pdata || '{}'); } catch {}
    try { m = JSON.parse(row.mdata || '{}'); } catch {}

    const ptype = row.ptype || p.type || '';
    if (ptype === 'tool' || ptype === 'tool-invocation') {
      const tool = p.name || p.tool || p.toolName || 'unknown';
      const stRaw = p.state;
      const st = (stRaw && typeof stRaw === 'object') ? stRaw.status : (stRaw || 'completed');
      const status = ['running', 'pending', 'call'].includes(st) ? 'running' : (st === 'error' ? 'error' : 'completed');

      const agent = m.agent || sess.agent || (sess.parent_id ? sess.title : 'feature-architect') || 'feature-architect';
      const inpObj = (stRaw && stRaw.input) || p.input || p.args || {};
      const action = formatRelativeAction(tool, inpObj, sessRoot);

      const evId = row.call_id ? `${row.message_id}_${row.call_id}` : `${row.message_id}_${row.ordinal}`;
      events.push({
        id: String(evId),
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
  debugError: null,
  events: events.slice(0, 60),
  tokens: {
    inputTokens: totIn,
    cacheReadTokens: totCache,
    outputTokens: totOut,
    contextUsed: latestCtx
  },
  computedTps,
  activeModel
}));
"#;

    #[cfg(target_os = "windows")]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new("wsl.exe");
    cmd.args([
        "-d",
        distro,
        "bash",
        "-c",
        "export PATH=\"$HOME/.nvm/versions/node/$(ls -1 $HOME/.nvm/versions/node 2>/dev/null | tail -n 1)/bin:$HOME/.local/share/fnm/aliases/default/bin:$HOME/.local/bin:/usr/local/bin:/usr/bin:/bin:$PATH\"; node -",
    ]);
    cmd.env("DF_PROJ_DIR", linux_project_dir);
    cmd.env("WSLENV", "DF_PROJ_DIR/u");
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    cmd.creation_flags(0x08000000);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("wsl.exe spawn err: {}", e))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(js_script.as_bytes())
            .map_err(|e| format!("stdin write err: {}", e))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("wsl.exe wait err: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Err(format!(
            "WSL node err ({}): {} {}",
            output.status, stderr, stdout
        ));
    }

    let stdout_str = String::from_utf8_lossy(&output.stdout);
    let json_line = stdout_str
        .lines()
        .rev()
        .find(|l| l.trim().starts_with('{'))
        .ok_or_else(|| format!("Sortie non-JSON de node: {}", stdout_str.trim()))?;

    serde_json::from_str(json_line)
        .map_err(|e| format!("JSON parse err: {} | raw: {}", e, json_line))
}

fn strip_repo_prefix(text: &str, repo_root: &str) -> String {
    let clean_root = repo_root.trim_end_matches(['/', '\\']);
    if clean_root.is_empty() {
        return text.to_string();
    }
    let with_slash = format!("{}/", clean_root);
    let with_backslash = format!("{}\\", clean_root);
    text.replace(&with_slash, "")
        .replace(&with_backslash, "")
        .replace(clean_root, "")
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
    conn.busy_timeout(Duration::from_millis(500))
        .map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT id, parent_id, title, directory, agent, model, tokens_input, tokens_output, tokens_cache_read, time_created, time_updated 
             FROM session_v2 ORDER BY time_updated DESC LIMIT 30",
        )
        .map_err(|e| e.to_string())?;

    let norm_filter = project_filter.map(|p| p.trim_end_matches(['/', '\\']).to_string());

    type SessionRow = (
        String,
        Option<String>,
        String,
        String,
        Option<String>,
        Option<String>,
        u64,
        u64,
        u64,
        i64,
        i64,
    );

    let sessions: Vec<SessionRow> = stmt
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<i64>>(6)?.unwrap_or(0) as u64,
                row.get::<_, Option<i64>>(7)?.unwrap_or(0) as u64,
                row.get::<_, Option<i64>>(8)?.unwrap_or(0) as u64,
                row.get::<_, Option<i64>>(9)?.unwrap_or(0),
                row.get::<_, Option<i64>>(10)?.unwrap_or(0),
            ))
        })
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|(_, _, _, dir, _, _, _, _, _, _, _)| {
            if let Some(ref f) = norm_filter {
                let d = dir.trim_end_matches(['/', '\\']);
                d == f || d.starts_with(&format!("{}/", f)) || d.starts_with(&format!("{}\\", f))
            } else {
                true
            }
        })
        .collect();

    let mut latest_ctx = 0u64;
    let mut active_model = "idle".to_string();
    let mut computed_tps = 0.0;

    if let Some(primary) = sessions.first() {
        if let Some(ref m) = primary.5 {
            active_model = m.clone();
        }
        let sess_ctx = primary.6 + primary.8;
        latest_ctx = if sess_ctx > 32768 {
            sess_ctx % 32768
        } else {
            sess_ctx
        };
        if primary.7 > 0 {
            let dur_sec = ((primary.10 - primary.9).max(1000) as f64) / 1000.0;
            computed_tps = ((primary.7 as f64 / dur_sec) * 10.0).round() / 10.0;
        }
    }

    let mut events = Vec::new();
    let (mut tot_in, mut tot_cache, mut tot_out) = (0u64, 0u64, 0u64);

    for (sess_id, parent_id, title, dir, sess_agent, _, tin, tout, tcache, _, _) in
        sessions.iter().take(12)
    {
        tot_in += tin;
        tot_out += tout;
        tot_cache += tcache;
        let repo_root = if !dir.is_empty() {
            dir.as_str()
        } else {
            norm_filter.as_deref().unwrap_or("")
        };

        let mut stmt_parts = conn
            .prepare(
                "SELECT p.message_id, p.ordinal, p.type, p.call_id, p.time_created, p.data, m.data
                 FROM session_part p
                 LEFT JOIN session_message m ON p.message_id = m.id
                 WHERE p.session_id = ?1
                 ORDER BY p.time_created DESC, p.ordinal DESC
                 LIMIT 40",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt_parts
            .query_map([sess_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    row.get::<_, Option<String>>(6)?.unwrap_or_default(),
                ))
            })
            .map_err(|e| e.to_string())?;

        for row in rows.flatten() {
            let (msg_id, ordinal, ptype_col, call_id, ts, part_json, msg_json) = row;
            let p_val: Value = serde_json::from_str(&part_json).unwrap_or(Value::Null);
            let m_val: Value = serde_json::from_str(&msg_json).unwrap_or(Value::Null);

            let ptype = if !ptype_col.is_empty() {
                ptype_col.as_str()
            } else {
                p_val.get("type").and_then(|v| v.as_str()).unwrap_or("")
            };

            if ptype == "tool" || ptype == "tool-invocation" {
                let tool = p_val
                    .get("name")
                    .or_else(|| p_val.get("tool"))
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

                let agent_name = m_val
                    .get("agent")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                    .or_else(|| sess_agent.clone())
                    .unwrap_or_else(|| {
                        if parent_id.is_some() {
                            title.clone()
                        } else {
                            "feature-architect".into()
                        }
                    });

                let inp_obj = p_val
                    .pointer("/state/input")
                    .or_else(|| p_val.get("input"))
                    .or_else(|| p_val.get("args"))
                    .cloned()
                    .unwrap_or(Value::Null);

                let target_file = inp_obj
                    .get("filePath")
                    .or_else(|| inp_obj.get("path"))
                    .or_else(|| inp_obj.get("file"))
                    .and_then(|v| v.as_str());

                let action = if tool == "task" {
                    let sub = inp_obj
                        .get("subagent_type")
                        .or_else(|| inp_obj.get("agent"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("subagent");
                    format!("Délégation → @{}", sub)
                } else if let Some(tf) = target_file {
                    format!("{} : {}", tool, strip_repo_prefix(tf, repo_root))
                } else if let Some(cmd_str) = inp_obj.get("command").and_then(|v| v.as_str()) {
                    format!("{} : {}", tool, strip_repo_prefix(cmd_str, repo_root))
                } else {
                    format!("Outil : {}", tool)
                };

                let ev_id = match call_id {
                    Some(cid) => format!("{}_{}", msg_id, cid),
                    None => format!("{}_{}", msg_id, ordinal),
                };

                events.push(AgentEvent {
                    id: ev_id,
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

    events.sort_by_key(|a| std::cmp::Reverse(a.timestamp));
    events.truncate(60);

    Ok(OpenCodeSyncPayload {
        events,
        tokens: TokenMetrics {
            input_tokens: tot_in,
            cache_read_tokens: tot_cache,
            output_tokens: tot_out,
            context_used: latest_ctx,
        },
        db_connected: true,
        debug_error: None,
        computed_tps,
        active_model,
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
                None => poll_sqlite_wsl("Ubuntu-24.04", ""),
            };

            let payload = result.unwrap_or_else(|err| OpenCodeSyncPayload {
                events: vec![],
                tokens: TokenMetrics {
                    input_tokens: 0,
                    cache_read_tokens: 0,
                    output_tokens: 0,
                    context_used: 0,
                },
                db_connected: false,
                debug_error: Some(err),
                computed_tps: 0.0,
                active_model: "idle".to_string(),
            });

            let _ = app.emit("opencode-sync", payload);
            sleep(Duration::from_millis(1500)).await;
        }
    });
}

fn parse_prom_metric(metrics_text: &str, metric_name: &str) -> Option<f64> {
    for line in metrics_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(after_name) = trimmed.strip_prefix(metric_name)
            && (after_name.starts_with(' ') || after_name.starts_with('{'))
            && let Some(val_str) = trimmed.split_whitespace().last()
            && let Ok(val) = val_str.parse::<f64>()
        {
            return Some(val);
        }
    }
    None
}

pub fn start_telemetry_watcher(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();

        let mut prev_tokens_total: Option<f64> = None;
        let mut prev_tick: Option<Instant> = None;
        let mut slot_prev_decoded: HashMap<u64, (u64, Instant)> = HashMap::new();
        let mut strata_prev_generated: Option<(u64, Instant)> = None;
        let mut last_base_url: Option<String> = None;
        let mut cached_targets: Vec<InferenceTarget> = Vec::new();
        let mut last_config_lookup: Option<Instant> = None;

        loop {
            let active_proj = {
                let state = app.state::<AppState>();
                let guard = state.active_project.lock().unwrap();
                guard.clone()
            };

            let should_reload_config = cached_targets.is_empty()
                || last_config_lookup
                    .map(|t| t.elapsed() > Duration::from_secs(15))
                    .unwrap_or(true);

            if should_reload_config {
                cached_targets = load_inference_targets(active_proj.as_ref());
                last_config_lookup = Some(Instant::now());
            }

            let mut online = false;
            let mut tps = 0.0;
            let mut model = "idle".to_string();
            let mut engine: Option<String> = None;
            let mut active_target: Option<InferenceTarget> = None;

            for target in &cached_targets {
                let health_url = format!("{}/health", target.base_url);
                let mut resp_opt = client.get(&health_url).send().await.ok();

                if let Some(ref resp) = resp_opt
                    && resp.status().as_u16() == 401
                    && let Some(ref key) = target.api_key
                {
                    resp_opt = client.get(&health_url).bearer_auth(key).send().await.ok();
                }

                if let Some(resp) = resp_opt {
                    let ok = resp.status().is_success();
                    let body = resp.text().await.unwrap_or_default();
                    let info = parse_health_response(ok, &body, target.engine_hint.as_deref());
                    if info.online {
                        online = true;
                        engine = info.engine.or_else(|| target.engine_hint.clone());
                        if let Some(m) = info.model.or_else(|| target.expected_model.clone()) {
                            model = m;
                        }
                        active_target = Some(target.clone());
                        break;
                    }
                }
            }

            if !online && let Some(first) = cached_targets.first() {
                engine = first.engine_hint.clone();
            }

            if let Some(target) = active_target {
                if last_base_url.as_deref() != Some(target.base_url.as_str()) {
                    prev_tokens_total = None;
                    prev_tick = None;
                    slot_prev_decoded.clear();
                    strata_prev_generated = None;
                    last_base_url = Some(target.base_url.clone());
                }

                let mut unauthorized = false;
                let mut is_strata_metrics = false;

                let metrics_url = format!("{}/metrics", target.base_url);
                let mut metrics_req = client.get(&metrics_url);
                if let Some(ref key) = target.api_key {
                    metrics_req = metrics_req.bearer_auth(key);
                }

                if let Ok(resp) = metrics_req.send().await {
                    if resp.status().is_success() {
                        if let Ok(text) = resp.text().await {
                            let trimmed = text.trim_start();
                            if trimmed.starts_with('{')
                                && let Ok(json) = serde_json::from_str::<Value>(trimmed)
                                && (json.get("live").is_some() || json.get("engine").is_some())
                            {
                                is_strata_metrics = true;
                                let (json_tps, json_model, json_engine) = parse_json_metrics(
                                    &json,
                                    &mut strata_prev_generated,
                                    Instant::now(),
                                );
                                tps = json_tps;
                                if let Some(m) = json_model {
                                    model = m;
                                }
                                if let Some(eng) = json_engine {
                                    engine = Some(eng);
                                }
                            } else {
                                if engine.is_none() {
                                    engine = Some("Llama.cpp".to_string());
                                }
                                let current_total =
                                    parse_prom_metric(&text, "llamacpp:tokens_predicted_total")
                                        .or_else(|| {
                                            parse_prom_metric(
                                                &text,
                                                "llamacpp_tokens_predicted_total",
                                            )
                                        });

                                if let Some(curr) = current_total {
                                    let now = Instant::now();
                                    if let (Some(prev), Some(t0)) = (prev_tokens_total, prev_tick) {
                                        let dt = now.duration_since(t0).as_secs_f64();
                                        if dt > 0.1 && curr >= prev {
                                            let delta = curr - prev;
                                            tps = ((delta / dt) * 10.0).round() / 10.0;
                                        }
                                    }
                                    prev_tokens_total = Some(curr);
                                    prev_tick = Some(now);
                                }
                            }
                        }
                    } else if resp.status().as_u16() == 401 {
                        unauthorized = true;
                    }
                }

                if !unauthorized && !is_strata_metrics {
                    let slots_url = format!("{}/slots", target.base_url);
                    let mut slots_req = client.get(&slots_url);
                    if let Some(ref key) = target.api_key {
                        slots_req = slots_req.bearer_auth(key);
                    }

                    if let Ok(resp) = slots_req.send().await {
                        if resp.status().is_success() {
                            if let Ok(slots) = resp.json::<Value>().await
                                && let Some(arr) = slots.as_array()
                            {
                                let mut slot_tps_sum = 0.0;
                                let now = Instant::now();

                                for slot in arr {
                                    if let Some(m) = slot.get("model").and_then(|v| v.as_str())
                                        && !m.is_empty()
                                    {
                                        model = m.to_string();
                                    }
                                    let slot_id =
                                        slot.get("id").and_then(|v| v.as_u64()).unwrap_or(0);
                                    let is_processing = slot
                                        .get("is_processing")
                                        .or_else(|| slot.get("state"))
                                        .map(|v| {
                                            v.as_bool()
                                                .unwrap_or_else(|| v.as_u64().unwrap_or(0) > 0)
                                        })
                                        .unwrap_or(false);

                                    let n_decoded = slot
                                        .pointer("/next_token/0/n_decoded")
                                        .or_else(|| slot.get("n_decoded"))
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0);

                                    if let Some((prev_dec, t0)) = slot_prev_decoded.get(&slot_id) {
                                        let dt = now.duration_since(*t0).as_secs_f64();
                                        if dt > 0.1 && n_decoded > *prev_dec {
                                            slot_tps_sum += (n_decoded - *prev_dec) as f64 / dt;
                                        }
                                    }
                                    if is_processing || n_decoded > 0 {
                                        slot_prev_decoded.insert(slot_id, (n_decoded, now));
                                    } else {
                                        slot_prev_decoded.remove(&slot_id);
                                    }
                                }

                                if tps == 0.0 && slot_tps_sum > 0.0 {
                                    tps = (slot_tps_sum * 10.0).round() / 10.0;
                                }
                            }
                        } else if resp.status().as_u16() == 401 {
                            unauthorized = true;
                        }
                    }
                }

                if unauthorized {
                    cached_targets.clear();
                }
            } else {
                prev_tokens_total = None;
                prev_tick = None;
                slot_prev_decoded.clear();
                strata_prev_generated = None;
                last_base_url = None;
            }

            let _ = app.emit(
                "minisforum-telemetry",
                MinisForumTelemetry {
                    online,
                    tokens_per_second: tps,
                    active_model: model,
                    engine,
                },
            );

            sleep(Duration::from_secs(2)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_jsonc_comments_without_breaking_urls() {
        let raw = r#"{
            // commentaire ligne
            "provider": {
                "minisforum-strata": {
                    "options": {
                        "baseURL": "http://192.168.1.133:8081/v1", /* commentaire bloc */
                    },
                },
            },
        }"#;
        let cleaned = strip_jsonc_comments(raw);
        let parsed: Value = serde_json::from_str(&cleaned).expect("JSON valide attendu");
        assert_eq!(
            parsed.pointer("/provider/minisforum-strata/options/baseURL"),
            Some(&Value::String("http://192.168.1.133:8081/v1".into()))
        );
    }

    #[test]
    fn selects_active_model_provider_from_opencode_jsonc() {
        let cfg = r#"{
            "provider": {
                "minisforum-strata": {
                    "name": "MinisForum B550 - Strata",
                    "options": {
                        "baseURL": "http://192.168.1.133:8081/v1",
                        "apiKey": "{file:~/.config/opencode/strata.key}"
                    }
                },
                "minisforum-llama": {
                    "name": "MinisForum B550 - Llama.cpp",
                    "options": {
                        "baseURL": "http://192.168.1.133:8080/v1",
                        "apiKey": "literal-key"
                    }
                }
            },
            "model": "minisforum-strata/qwen4-35b-a3b-balanced"
        }"#;

        let targets = parse_opencode_config_targets(
            cfg,
            |raw| {
                if raw == "{file:~/.config/opencode/strata.key}" {
                    Some("resolved-secret".into())
                } else {
                    Some(raw.into())
                }
            },
            None,
        );

        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].base_url, "http://192.168.1.133:8081");
        assert_eq!(targets[0].api_key.as_deref(), Some("resolved-secret"));
        assert_eq!(targets[0].engine_hint.as_deref(), Some("Strata"));
        assert_eq!(
            targets[0].expected_model.as_deref(),
            Some("qwen4-35b-a3b-balanced")
        );
    }

    #[test]
    fn parses_strata_and_llama_health_responses() {
        let strata_ok = parse_health_response(
            true,
            r#"{"status":"ok","loaded":true,"model":"qwen4-35b-a3b-balanced","service":"strata"}"#,
            None,
        );
        assert!(strata_ok.online);
        assert_eq!(strata_ok.engine.as_deref(), Some("Strata"));
        assert_eq!(strata_ok.model.as_deref(), Some("qwen4-35b-a3b-balanced"));

        let strata_unloaded = parse_health_response(
            true,
            r#"{"status":"ok","loaded":false,"service":"strata"}"#,
            None,
        );
        assert!(!strata_unloaded.online);

        let llama_ok = parse_health_response(true, r#"{"status":"ok"}"#, Some("Llama.cpp"));
        assert!(llama_ok.online);
        assert_eq!(llama_ok.engine.as_deref(), Some("Llama.cpp"));

        let llama_loading =
            parse_health_response(false, r#"{"status":"loading model"}"#, Some("Llama.cpp"));
        assert!(!llama_loading.online);
    }

    #[test]
    fn parses_strata_live_metrics_and_delta_fallback() {
        let now = Instant::now();
        let mut prev = None;

        // 1. Pendant le prefill (state = reading), utilise prefill_tok_s_mean si disponible
        let reading: Value = serde_json::from_str(
            r#"{
                "engine": {"model": "Qwen4-35B-A3B-Balanced.strata", "engine": "strata-q4-lite-serve-0"},
                "live": {"state": "reading", "generated": 0, "tok_s": null, "tok_s_mean": null, "prefill_tok_s_mean": 137.4}
            }"#,
        )
        .unwrap();
        let (tps, model, eng) = parse_json_metrics(&reading, &mut prev, now);
        assert_eq!(tps, 137.4);
        assert_eq!(model.as_deref(), Some("Qwen4-35B-A3B-Balanced.strata"));
        assert_eq!(eng.as_deref(), Some("Strata"));
        assert!(prev.is_none());

        // 2. Pendant le décodage avec live.tok_s fourni
        let decoding: Value = serde_json::from_str(
            r#"{
                "engine": {"model": "Qwen4-35B-A3B-Balanced.strata", "engine": "strata-q4-lite-serve-0"},
                "live": {"state": "generating", "generated": 100, "tok_s": 21.44, "tok_s_mean": 19.8}
            }"#,
        )
        .unwrap();
        let (tps2, _, _) = parse_json_metrics(&decoding, &mut prev, now);
        assert_eq!(tps2, 21.4);
        assert!(prev.is_some());

        // 3. Repli par delta sur live.generated si tok_s est null pendant le décodage
        let decoding_delta: Value = serde_json::from_str(
            r#"{
                "engine": {"model": "Qwen4-35B-A3B-Balanced.strata"},
                "live": {"state": "answering", "generated": 140, "tok_s": null, "tok_s_mean": 18.0}
            }"#,
        )
        .unwrap();
        let (tps3, _, _) =
            parse_json_metrics(&decoding_delta, &mut prev, now + Duration::from_secs(2));
        assert_eq!(tps3, 20.0);
    }

    #[test]
    fn supports_basalt_providers_settings_schema_health_and_metrics() {
        let cfg = r#"{
            "model": "basalt/qwen4",
            "providers": {
                "basalt": {
                    "name": "Basalt Minis-forum (Qwen4)",
                    "settings": {
                        "baseURL": "http://192.168.1.133:8090/v1",
                        "apiKey": "test-basalt-key"
                    }
                }
            }
        }"#;

        let targets = parse_opencode_config_targets(cfg, |raw| Some(raw.into()), None);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].base_url, "http://192.168.1.133:8090");
        assert_eq!(targets[0].api_key.as_deref(), Some("test-basalt-key"));
        assert_eq!(targets[0].engine_hint.as_deref(), Some("Basalt"));
        assert_eq!(targets[0].expected_model.as_deref(), Some("qwen4"));

        // Config mixte contenant à la fois `provider` et `providers`
        let mixed_cfg = r#"{
            "model": "basalt/qwen4",
            "provider": {
                "minisforum-strata": {
                    "options": { "baseURL": "http://192.168.1.133:8081/v1" }
                }
            },
            "providers": {
                "basalt": {
                    "settings": { "baseURL": "http://192.168.1.133:8090/v1" }
                }
            }
        }"#;
        let mixed_targets = parse_opencode_config_targets(mixed_cfg, |raw| Some(raw.into()), None);
        assert_eq!(mixed_targets.len(), 1);
        assert_eq!(mixed_targets[0].base_url, "http://192.168.1.133:8090");
        assert_eq!(mixed_targets[0].engine_hint.as_deref(), Some("Basalt"));

        let health_ok = parse_health_response(
            true,
            r#"{"status":"ok","loaded":true,"loading":false,"model":"qwen4","service":"basalt"}"#,
            None,
        );
        assert!(health_ok.online);
        assert_eq!(health_ok.engine.as_deref(), Some("Basalt"));
        assert_eq!(health_ok.model.as_deref(), Some("qwen4"));

        let health_loading = parse_health_response(
            true,
            r#"{"status":"ok","loaded":true,"loading":true,"model":"qwen4","service":"basalt"}"#,
            None,
        );
        assert!(!health_loading.online);

        let basalt_metrics: Value = serde_json::from_str(
            r#"{
                "engine": {"model": "qwen4", "engine": "0.11.0"},
                "live": {"state": "generating", "generated": 66, "tok_s": 79.0, "prefill_tok_s_mean": 3605.4}
            }"#,
        )
        .unwrap();
        let mut prev = None;
        let (tps, model, eng) = parse_json_metrics(&basalt_metrics, &mut prev, Instant::now());
        assert_eq!(tps, 79.0);
        assert_eq!(model.as_deref(), Some("qwen4"));
        // Ne doit pas écraser "Basalt" par le numéro de version "0.11.0"
        assert_eq!(eng, None);
    }

    #[test]
    fn parses_llama_prometheus_metrics() {
        let text =
            "# HELP llamacpp:tokens_predicted_total Total\nllamacpp:tokens_predicted_total 4215\n";
        assert_eq!(
            parse_prom_metric(text, "llamacpp:tokens_predicted_total"),
            Some(4215.0)
        );
    }
}
