//! Commandes appelées par l'interface.

use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use tauri::{Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::engine::{AddReport, Engine};
use crate::rutorrent::Client;
use crate::update::Updater;

pub struct Ctx {
    pub engine: Arc<Engine>,
    pub updater: Arc<Updater>,
    pub backdrop: &'static str,
    pub server_ok: bool,
    pub token: String,
    /// Cette instance vient d'être installée par une mise à jour.
    pub just_updated: bool,
}

type Res<T> = Result<T, String>;

#[tauri::command]
pub fn get_state(ctx: State<Ctx>) -> Value {
    ctx.engine.snapshot()
}

#[tauri::command]
pub fn app_info(ctx: State<Ctx>) -> Value {
    let c = ctx.engine.config();
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "backdrop": ctx.backdrop,
        "serverOk": ctx.server_ok,
        "port": c.ipc_port,
        "token": ctx.token,
        "dataDir": crate::paths::data_dir().to_string_lossy(),
        "exe": crate::paths::exe_path().to_string_lossy(),
        "justUpdated": ctx.just_updated,
    })
}

/// L'interface est prête : la fenêtre s'affiche (évite un flash blanc au démarrage).
#[tauri::command]
pub fn ready(app: tauri::AppHandle, ctx: State<Ctx>) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
    if ctx.engine.config().auto_refresh {
        ctx.engine.refresh(false);
    }
}

#[tauri::command]
pub fn add_entries(ctx: State<Ctx>, entries: Vec<String>) -> AddReport {
    ctx.engine.add_entries(&entries)
}

#[tauri::command]
pub async fn pick_torrents(app: tauri::AppHandle, ctx: State<'_, Ctx>) -> Res<AddReport> {
    let picked = app.dialog().file().set_title("Choisir des fichiers .torrent")
        .add_filter("Fichiers torrent", &["torrent"]).blocking_pick_files();
    let paths: Vec<String> = picked.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned()).collect();
    Ok(ctx.engine.add_entries(&paths))
}

#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle) -> Option<String> {
    app.dialog().file().set_title("Dossier à surveiller").blocking_pick_folder()
        .and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn read_clipboard() -> String {
    clipboard_text().unwrap_or_default()
}

#[cfg(windows)]
fn clipboard_text() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let mut out = None;
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let mut len = 0;
                while *p.add(len) != 0 && len < 4 * 1024 * 1024 {
                    len += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}

#[cfg(not(windows))]
fn clipboard_text() -> Option<String> { None }

#[tauri::command]
pub fn remove_items(ctx: State<Ctx>, ids: Vec<u64>) {
    ctx.engine.remove(&ids);
}

#[tauri::command]
pub fn clear_items(ctx: State<Ctx>, only_done: bool) {
    ctx.engine.clear(only_done);
}

#[tauri::command]
pub fn set_destination(ctx: State<Ctx>, dir: String, label: String, start: bool, clear: bool) {
    ctx.engine.update_config(|c| {
        c.last_dir = dir.trim().to_string();
        c.last_label = label.trim().to_string();
        c.start_torrents = start;
        c.clear_after_upload = clear;
    });
}

#[tauri::command]
pub fn toggle_favorite(ctx: State<Ctx>, dir: bool, value: String) -> bool {
    ctx.engine.toggle_favorite(dir, &value)
}

#[tauri::command]
pub fn send_all(ctx: State<Ctx>) {
    ctx.engine.clone().send_all(true);
}

#[tauri::command]
pub fn refresh(ctx: State<Ctx>) {
    ctx.engine.refresh(true);
}

#[derive(Deserialize)]
pub struct Settings {
    url: String,
    username: String,
    password: String,
    verify_ssl: bool,
    timeout: u64,
    auto_refresh: bool,
    theme: String,
    #[serde(default = "yes")]
    update_check: bool,
}

fn yes() -> bool {
    true
}

#[tauri::command]
pub fn get_settings(ctx: State<Ctx>) -> Value {
    let c = ctx.engine.config();
    json!({"url": c.url, "username": c.username, "password": c.password, "verify_ssl": c.verify_ssl,
           "timeout": c.timeout, "auto_refresh": c.auto_refresh, "theme": c.theme, "update_check": c.update_check})
}

#[tauri::command]
pub fn save_settings(app: tauri::AppHandle, ctx: State<Ctx>, s: Settings) -> Res<()> {
    if s.url.trim().is_empty() {
        return Err("L'adresse de ruTorrent est obligatoire.".into());
    }
    ctx.engine.update_config(|c| {
        c.url = s.url.trim().to_string();
        c.username = s.username.trim().to_string();
        c.password = s.password.clone();
        c.verify_ssl = s.verify_ssl;
        c.timeout = s.timeout.clamp(10, 600);
        c.auto_refresh = s.auto_refresh;
        c.theme = s.theme.clone();
        c.update_check = s.update_check;
    });
    apply_theme(&app, &s.theme);
    ctx.engine.refresh(true);
    Ok(())
}

pub fn apply_theme(app: &tauri::AppHandle, theme: &str) {
    if let Some(w) = app.get_webview_window("main") {
        let t = match theme {
            "light" => Some(tauri::Theme::Light),
            "dark" => Some(tauri::Theme::Dark),
            _ => None,
        };
        let _ = w.set_theme(t);
    }
}

#[tauri::command]
pub async fn test_connection(s: Settings) -> Res<String> {
    let client = Client::new(&s.url, &s.username, &s.password, s.verify_ssl, s.timeout);
    client.test_connection().await.map_err(|e| {
        let mut c = e.msg.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    })
}

#[tauri::command]
pub fn integration_status() -> Value {
    let st = crate::integration::status(&Default::default());
    let mut v = serde_json::to_value(&st).unwrap_or(Value::Null);
    v["summary"] = json!(crate::integration::describe(&st));
    v
}

#[tauri::command]
pub fn integration_register() -> Res<Vec<String>> {
    #[cfg(windows)]
    return crate::integration::register(&Default::default());
    #[cfg(not(windows))]
    Err("Disponible uniquement sous Windows.".into())
}

#[tauri::command]
pub fn integration_unregister() -> Vec<String> {
    #[cfg(windows)]
    return crate::integration::unregister(&Default::default());
    #[cfg(not(windows))]
    vec![]
}

#[tauri::command]
pub fn create_shortcut() -> Res<String> {
    #[cfg(windows)]
    return crate::integration::create_desktop_shortcut().map(|p| p.to_string_lossy().into_owned());
    #[cfg(not(windows))]
    Err("Disponible uniquement sous Windows.".into())
}

#[tauri::command]
pub fn open_default_apps() {
    #[cfg(windows)]
    crate::integration::open_default_apps();
}

#[tauri::command]
pub fn set_watch(ctx: State<Ctx>, enabled: bool, folder: String, auto_send: bool) {
    let default = crate::engine::watch_folder(&Default::default());
    ctx.engine.update_config(|c| {
        c.watch_downloads = enabled;
        c.watch_auto_send = auto_send;
        c.watch_folder = if folder.trim() == default { String::new() } else { folder.trim().to_string() };
    });
    ctx.engine.restart_watcher();
}

#[tauri::command]
pub fn open_data_folder() {
    let _ = std::process::Command::new("explorer").arg(crate::paths::data_dir()).spawn();
}

// -- mises à jour ------------------------------------------------------------ //

#[tauri::command]
pub fn update_state(ctx: State<Ctx>) -> Value {
    ctx.updater.snapshot()
}

#[tauri::command]
pub fn update_check(ctx: State<Ctx>) {
    ctx.updater.check(true);
}

#[tauri::command]
pub fn update_install(ctx: State<Ctx>) -> Res<()> {
    ctx.updater.install()
}

/// Page des publications sur GitHub, dans le navigateur par défaut.
#[tauri::command]
pub fn open_release_page(url: Option<String>) {
    let fallback = format!("https://github.com/{}/releases/latest", crate::update::REPO);
    let prefix = format!("https://github.com/{}/", crate::update::REPO);
    let url = url.filter(|u| u.starts_with(&prefix) && !u.contains(['"', ' '])).unwrap_or(fallback);
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();
}

#[tauri::command]
pub fn open_extension_folder() {
    crate::extension::sync();
    let _ = std::process::Command::new("explorer").arg(crate::extension::dir()).spawn();
}
