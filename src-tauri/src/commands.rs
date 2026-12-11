use crate::state::AppState;
use std::fs;
use std::path::PathBuf;
use tauri::State;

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
