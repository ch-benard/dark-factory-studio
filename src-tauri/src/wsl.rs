use std::path::Path;

#[derive(Debug, Clone)]
pub struct WslContext {
    pub distro: String,
    pub linux_path: String,
}

pub fn parse_wsl_path(path: &Path) -> Option<WslContext> {
    let raw = path.to_string_lossy().replace('/', "\\");

    let rest = raw
        .strip_prefix("\\\\wsl.localhost\\")
        .or_else(|| raw.strip_prefix("\\\\wsl$\\"))?;

    let mut parts = rest.splitn(2, '\\');
    let distro = parts.next()?.to_string();
    let sub_path = parts.next().unwrap_or("");

    let linux_path = format!("/{}", sub_path.replace('\\', "/"));
    Some(WslContext { distro, linux_path })
}
