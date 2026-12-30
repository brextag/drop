mod context_menu;
mod state;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use drop_core::fs_utils::inspect_path_summary;
use drop_core::{DropConfig, DropEngine, DropEvent, InfoResponse, PeerInfo};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tokio::sync::Mutex;

use crate::context_menu::{
    get_context_menu_status, install_context_menu, uninstall_context_menu, ContextMenuStatus,
};
use crate::state::{
    load_or_create_settings, save_settings, write_ipc_descriptor, AppState, DesktopSettings,
};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedItemPreview {
    pub path: String,
    pub name: String,
    pub is_dir: bool,
    pub file_count: usize,
    pub total_size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateSnapshot {
    pub info: InfoResponse,
    pub settings: DesktopSettings,
    pub peers: Vec<PeerInfo>,
    pub context_menu: ContextMenuStatus,
    pub qr_uri: String,
    pub staged_items: Vec<StagedItemPreview>,
}

/// Parses `--share <paths...>` or bare existing file/folder positional args from CLI argv.
pub fn parse_shared_paths_from_args(args: &[String]) -> Vec<String> {
    let mut paths = Vec::new();
    let mut after_share = false;

    for arg in args.iter().skip(1) {
        if arg == "--share" || arg == "-s" {
            after_share = true;
            continue;
        }
        if arg.starts_with('-') && !after_share {
            continue;
        }
        if arg == "--" {
            after_share = true;
            continue;
        }
        let cleaned = arg.trim_matches('"').trim().to_string();
        if !cleaned.is_empty() && (after_share || Path::new(&cleaned).exists()) {
            paths.push(cleaned);
        }
    }

    paths
}

fn build_qr_uri(info: &InfoResponse) -> String {
    let encoded_alias = url::form_urlencoded::byte_serialize(info.alias.as_bytes()).collect::<String>();
    format!(
        "drop://connect?ip={}&port={}&alias={}&id={}",
        info.ip, info.port, encoded_alias, info.id
    )
}

fn focus_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn inspect_staged_items(paths: &[String]) -> Vec<StagedItemPreview> {
    let mut out = Vec::new();
    for raw in paths {
        let p = Path::new(raw);
        if !p.exists() {
            continue;
        }
        if let Ok((name, is_dir, file_count, total_size)) = inspect_path_summary(p) {
            if file_count > 0 {
                out.push(StagedItemPreview {
                    path: raw.clone(),
                    name,
                    is_dir,
                    file_count,
                    total_size,
                });
            }
        }
    }
    out
}

async fn enqueue_shared_paths(app: &AppHandle, state: &AppState, new_paths: Vec<String>) {
    if new_paths.is_empty() {
        return;
    }
    let merged = {
        let mut pending = state.pending_shared_paths.lock().await;
        for p in new_paths {
            if !pending.contains(&p) {
                pending.push(p);
            }
        }
        pending.clone()
    };
    let previews = inspect_staged_items(&merged);
    let _ = app.emit("drop:stage-paths", previews);
    focus_main_window(app);
}

#[tauri::command]
async fn get_app_state(state: State<'_, AppState>) -> Result<AppStateSnapshot, String> {
    let info = state.engine.local_info().await;
    let settings = state.settings.lock().await.clone();
    let peers = state.engine.peers().await;
    let context_menu = get_context_menu_status();
    let qr_uri = build_qr_uri(&info);
    let pending = state.pending_shared_paths.lock().await.clone();
    let staged_items = inspect_staged_items(&pending);

    Ok(AppStateSnapshot {
        info,
        settings,
        peers,
        context_menu,
        qr_uri,
        staged_items,
    })
}

#[tauri::command]
async fn get_peers(state: State<'_, AppState>) -> Result<Vec<PeerInfo>, String> {
    Ok(state.engine.peers().await)
}

#[tauri::command]
async fn stage_paths(
    state: State<'_, AppState>,
    paths: Vec<String>,
) -> Result<Vec<StagedItemPreview>, String> {
    let mut pending = state.pending_shared_paths.lock().await;
    for p in paths {
        if !pending.contains(&p) && Path::new(&p).exists() {
            pending.push(p);
        }
    }
    Ok(inspect_staged_items(&pending))
}

#[tauri::command]
async fn remove_staged_path(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<StagedItemPreview>, String> {
    let mut pending = state.pending_shared_paths.lock().await;
    pending.retain(|p| p != &path);
    Ok(inspect_staged_items(&pending))
}

#[tauri::command]
async fn clear_staged_paths(state: State<'_, AppState>) -> Result<(), String> {
    state.pending_shared_paths.lock().await.clear();
    Ok(())
}

#[tauri::command]
async fn send_to_peer(
    state: State<'_, AppState>,
    peer_id: String,
    paths: Vec<String>,
) -> Result<String, String> {
    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    state
        .engine
        .send_paths(&peer_id, &path_bufs)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn respond_incoming(
    state: State<'_, AppState>,
    request_id: String,
    accept: bool,
) -> Result<bool, String> {
    Ok(state.engine.respond_to_request(&request_id, accept).await)
}

#[tauri::command]
async fn cancel_transfer(state: State<'_, AppState>, transfer_id: String) -> Result<bool, String> {
    Ok(state.engine.cancel_transfer(&transfer_id).await)
}

#[tauri::command]
async fn connect_manual_peer(
    state: State<'_, AppState>,
    ip: String,
    port: u16,
) -> Result<PeerInfo, String> {
    state
        .engine
        .probe_and_add_peer(ip.trim(), port)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_settings(
    state: State<'_, AppState>,
    alias: Option<String>,
    download_dir: Option<String>,
    auto_accept: Option<bool>,
    minimize_to_tray: Option<bool>,
) -> Result<DesktopSettings, String> {
    let dl_path = download_dir.as_ref().map(PathBuf::from);
    state
        .engine
        .update_settings(alias.clone(), dl_path, auto_accept)
        .await
        .map_err(|e| e.to_string())?;

    let updated = {
        let mut s = state.settings.lock().await;
        if let Some(a) = alias {
            let trimmed = a.trim();
            if !trimmed.is_empty() {
                s.alias = trimmed.to_string();
            }
        }
        if let Some(dir) = download_dir {
            s.download_dir = dir;
        }
        if let Some(aa) = auto_accept {
            s.auto_accept = aa;
        }
        if let Some(mt) = minimize_to_tray {
            s.minimize_to_tray = mt;
        }
        save_settings(&state.config_path, &s)?;
        s.clone()
    };

    Ok(updated)
}

#[tauri::command]
fn get_context_menu_status_cmd() -> ContextMenuStatus {
    get_context_menu_status()
}

#[tauri::command]
fn install_context_menu_cmd() -> Result<ContextMenuStatus, String> {
    install_context_menu()
}

#[tauri::command]
fn uninstall_context_menu_cmd() -> Result<ContextMenuStatus, String> {
    uninstall_context_menu()
}

#[tauri::command]
fn reveal_in_folder(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", p.display()))
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(p)
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let target = if p.is_file() {
            p.parent().unwrap_or(p)
        } else {
            p
        };
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[tauri::command]
async fn get_qr_payload(state: State<'_, AppState>) -> Result<String, String> {
    let info = state.engine.local_info().await;
    Ok(build_qr_uri(&info))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (settings, config_path) = load_or_create_settings();
    let initial_cli_args: Vec<String> = std::env::args().collect();
    let initial_paths = parse_shared_paths_from_args(&initial_cli_args);

    let engine_config = DropConfig::with_defaults(
        settings.device_id.clone(),
        settings.alias.clone(),
        PathBuf::from(&settings.download_dir),
    );
    let mut cfg = engine_config;
    cfg.auto_accept = settings.auto_accept;

    let rt = tokio::runtime::Runtime::new().expect("Failed to start Tokio runtime");
    let engine = rt.block_on(DropEngine::start(cfg)).expect("Failed to start Drop engine");
    let info = rt.block_on(engine.local_info());
    let token = rt.block_on(engine.local_ipc_token());
    let ipc_path = write_ipc_descriptor(info.port, &token).unwrap_or_else(|_| config_path.clone());
    let engine = Arc::new(engine);

    let app_state = AppState {
        engine: engine.clone(),
        settings: Arc::new(Mutex::new(settings)),
        pending_shared_paths: Arc::new(Mutex::new(initial_paths)),
        config_path,
        ipc_path,
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let paths = parse_shared_paths_from_args(&argv);
            if !paths.is_empty() {
                let app_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = app_handle.try_state::<AppState>() {
                        enqueue_shared_paths(&app_handle, &state, paths).await;
                    }
                });
            } else {
                focus_main_window(app);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .setup(move |app| {
            // System Tray icon & menu
            let open_item = MenuItem::with_id(app, "open", "Open Drop", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit Drop", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &quit_item])?;

            if let Some(default_icon) = app.default_window_icon().cloned() {
                let _ = TrayIconBuilder::new()
                    .icon(default_icon)
                    .tooltip("Drop — Local Wi-Fi File Transfer")
                    .menu(&tray_menu)
                    .on_menu_event(|app, event| match event.id.as_ref() {
                        "open" => focus_main_window(app),
                        "quit" => {
                            if let Some(st) = app.try_state::<AppState>() {
                                st.engine.shutdown();
                            }
                            app.exit(0);
                        }
                        _ => {}
                    })
                    .on_tray_icon_event(|tray, event| {
                        if let TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } = event
                        {
                            focus_main_window(tray.app_handle());
                        }
                    })
                    .build(app);
            }

            // Bridge drop-core events -> Tauri frontend events
            let handle = app.handle().clone();
            let mut rx = engine.subscribe_events();
            tauri::async_runtime::spawn(async move {
                while let Ok(event) = rx.recv().await {
                    match event {
                        DropEvent::PeersUpdated { peers } => {
                            let _ = handle.emit("drop:peers", peers);
                        }
                        DropEvent::IncomingRequest { request } => {
                            focus_main_window(&handle);
                            let _ = handle.emit("drop:incoming", request);
                        }
                        DropEvent::TransferProgress { progress } => {
                            let _ = handle.emit("drop:progress", progress);
                        }
                        DropEvent::LocalShareRequested { paths } => {
                            if let Some(st) = handle.try_state::<AppState>() {
                                enqueue_shared_paths(&handle, &st, paths).await;
                            }
                        }
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let handle = window.app_handle().clone();
                let hide = handle
                    .try_state::<AppState>()
                    .and_then(|st| st.settings.try_lock().ok().map(|s| s.minimize_to_tray))
                    .unwrap_or(true);
                if hide {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            get_peers,
            stage_paths,
            remove_staged_path,
            clear_staged_paths,
            send_to_peer,
            respond_incoming,
            cancel_transfer,
            connect_manual_peer,
            update_settings,
            get_context_menu_status_cmd,
            install_context_menu_cmd,
            uninstall_context_menu_cmd,
            reveal_in_folder,
            get_qr_payload
        ])
        .build(tauri::generate_context!())
        .expect("Failed to build Drop Tauri application");

    app.run(|app_handle, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = event {
            let paths: Vec<String> = urls
                .into_iter()
                .filter_map(|u| u.to_file_path().ok())
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            if !paths.is_empty() {
                let handle = app_handle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(st) = handle.try_state::<AppState>() {
                        enqueue_shared_paths(&handle, &st, paths).await;
                    }
                });
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = event;

        if let tauri::RunEvent::Exit = event {
            if let Some(st) = app_handle.try_state::<AppState>() {
                let _ = std::fs::remove_file(&st.ipc_path);
                st.engine.shutdown();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_shared_paths_handles_share_flag_and_quotes() {
        let args = vec![
            "drop-desktop".into(),
            "--share".into(),
            "\"/tmp/a.txt\"".into(),
            "/tmp/my folder".into(),
        ];
        assert_eq!(
            parse_shared_paths_from_args(&args),
            vec!["/tmp/a.txt", "/tmp/my folder"]
        );
    }

    #[test]
    fn parse_shared_paths_ignores_unknown_flags_before_share() {
        let args = vec![
            "drop-desktop".into(),
            "--minimized".into(),
            "--nonexistent-arg".into(),
        ];
        assert!(parse_shared_paths_from_args(&args).is_empty());
    }
}
