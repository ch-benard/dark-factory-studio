mod commands;
mod state;
mod watchers;
mod wsl;

use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(AppState::default())
        .setup(|app| {
            watchers::start_sqlite_watcher(app.handle().clone());
            watchers::start_telemetry_watcher(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::set_project_path,
            commands::read_plan,
            commands::write_plan,
            commands::get_git_diff,
            commands::inspect_session,
            commands::run_factory,
            commands::stop_factory
        ])
        .run(tauri::generate_context!())
        .expect("Erreur au démarrage de Dark Factory Studio");
}
