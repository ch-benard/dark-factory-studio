use std::path::PathBuf;
use std::sync::Mutex;
use tokio::process::Child;

pub struct AppState {
    pub active_project: Mutex<Option<PathBuf>>,
    pub running_process: Mutex<Option<Child>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            active_project: Mutex::new(None),
            running_process: Mutex::new(None),
        }
    }
}
