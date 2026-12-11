use crate::state::AppState;
use crate::wsl::parse_wsl_path;
use serde::Serialize;
use std::fs;
use std::path::PathBuf;
use std::process::Stdio;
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

    let diff = run_git_cmd(&project_path, &["diff", "develop...HEAD"])
        .unwrap_or_default();

    let files_changed = diff
        .lines()
        .filter(|line| line.starts_with("diff --git "))
        .count();

    let stash_list = run_git_cmd(&project_path, &["stash", "list"])
        .unwrap_or_default();
    let stash_count = stash_list.lines().filter(|l| !l.trim().is_empty()).count();

    Ok(GitDiffPayload {
        branch,
        diff,
        files_changed,
        stash_count,
    })
}

fn build_prompt(mode: &str, spec_file: Option<&str>) -> Result<String, String> {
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
        _ => Err(format!("Mode d'exécution inconnu : {}", mode)),
    }
}

#[tauri::command]
pub async fn run_factory(
    mode: String,
    spec_file: Option<String>,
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

    let prompt = match build_prompt(&mode, spec_file.as_deref()) {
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
                "-lic",
                "exec opencode run --agent feature-architect \"$1\"",
                "--",
                &prompt,
            ]);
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
