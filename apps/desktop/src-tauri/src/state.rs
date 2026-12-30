use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use drop_core::DropEngine;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSettings {
    pub device_id: String,
    pub alias: String,
    pub download_dir: String,
    pub auto_accept: bool,
    pub minimize_to_tray: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcDescriptor {
    pub port: u16,
    pub token: String,
    pub exe_path: String,
}

pub struct AppState {
    pub engine: Arc<DropEngine>,
    pub settings: Arc<Mutex<DesktopSettings>>,
    pub pending_shared_paths: Arc<Mutex<Vec<String>>>,
    pub config_path: PathBuf,
    pub ipc_path: PathBuf,
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("drop")
}

pub fn default_download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Drop")
}

fn default_alias() -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty());
    if let Some(h) = host {
        return h;
    }
    #[cfg(target_os = "macos")]
    return "My Mac".to_string();
    #[cfg(target_os = "windows")]
    return "My PC".to_string();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return "Drop Desktop".to_string();
}

pub fn load_or_create_settings() -> (DesktopSettings, PathBuf) {
    let dir = config_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("settings.json");

    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(parsed) = serde_json::from_str::<DesktopSettings>(&raw) {
            return (parsed, path);
        }
    }

    let settings = DesktopSettings {
        device_id: Uuid::new_v4().to_string(),
        alias: default_alias(),
        download_dir: default_download_dir().to_string_lossy().to_string(),
        auto_accept: false,
        minimize_to_tray: true,
    };
    let _ = save_settings(&path, &settings);
    (settings, path)
}

pub fn save_settings(path: &PathBuf, settings: &DesktopSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(path, json).map_err(|e| e.to_string())
}

pub fn write_ipc_descriptor(port: u16, token: &str) -> Result<PathBuf, String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("ipc.json");
    let exe_path = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let desc = IpcDescriptor {
        port,
        token: token.to_string(),
        exe_path,
    };
    let json = serde_json::to_string_pretty(&desc).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }

    Ok(path)
}
