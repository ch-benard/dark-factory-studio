use std::path::PathBuf;
use std::sync::Mutex;

pub struct AppState {
    pub active_project: Mutex<Option<PathBuf>>,
    pub is_running: Mutex<bool>,
    pub stop_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            active_project: Mutex::new(None),
            is_running: Mutex::new(false),
            stop_tx: Mutex::new(None),
        }
    }
}
