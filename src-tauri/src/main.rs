//! Torrent Uploader 3 — envoi de torrents et de liens magnet vers une seedbox ruTorrent.
//!
//! Un seul exécutable :
//! * lancé normalement : l'application (fenêtre unique ; un second lancement transmet
//!   ses arguments à la fenêtre ouverte) ;
//! * lancé par le navigateur (origine `chrome-extension://` en argument) : hôte de
//!   messagerie native, sans fenêtre ;
//! * `--register`, `--unregister`, `--status`, `--version` : ligne de commande ;
//! * `--after-update=<pid>` : relancé par une mise à jour (voir `update.rs`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod config;
mod engine;
mod extension;
mod integration;
mod nativehost;
mod paths;
mod rutorrent;
mod service;
mod torrent;
mod update;
mod xmlrpc;

use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{Emitter, Manager};

use engine::Engine;
use service::{Incoming, Sink};
use update::Updater;

/// Sépare les options des cibles et recolle les liens magnet découpés par le shell
/// (Windows ne protège pas les URI : « magnet:?...&dn=Mon Film » arrive en morceaux).
pub fn parse_argv(args: &[String]) -> (Vec<String>, Vec<String>) {
    let short = |a: &str| match a {
        "-h" | "/?" => Some("--help"),
        "-v" => Some("--version"),
        _ => None,
    };
    let starts_target = |a: &str| {
        let t = a.trim().trim_matches('"').to_ascii_lowercase();
        t.starts_with("magnet:") || t.starts_with("http://") || t.starts_with("https://")
            || t.ends_with(".torrent") || std::path::Path::new(a.trim().trim_matches('"')).exists()
    };
    let (mut flags, mut targets): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for a in args {
        if a.starts_with("--") {
            flags.push(a.to_ascii_lowercase());
        } else if let Some(f) = short(&a.to_ascii_lowercase()) {
            flags.push(f.into());
        } else if targets.last().is_some_and(|t: &String| t.trim().to_ascii_lowercase().starts_with("magnet:")) && !starts_target(a) {
            let last = targets.last_mut().unwrap();
            last.push(' ');
            last.push_str(a);
        } else {
            targets.push(a.clone());
        }
    }
    (flags, targets)
}

fn absolutize(t: &str) -> String {
    let low = t.trim().to_ascii_lowercase();
    if low.starts_with("magnet:") || low.starts_with("http://") || low.starts_with("https://") {
        return t.to_string();
    }
    std::path::absolute(t.trim().trim_matches('"')).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| t.to_string())
}

#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

fn command_line(flags: &[String]) -> Option<i32> {
    let want = |f: &str| flags.iter().any(|x| x == f);
    if !["--version", "--help", "--register", "--unregister", "--status"].iter().any(|f| want(f)) {
        return None;
    }
    #[cfg(windows)]
    attach_console();
    if want("--version") {
        println!("Torrent Uploader {}", env!("CARGO_PKG_VERSION"));
        return Some(0);
    }
    if want("--help") {
        println!("Torrent Uploader {}\n\n  TorrentUploader.exe [fichier.torrent | lien magnet | adresse] ...\n  --register     active l'intégration Windows / navigateur\n  --unregister   la retire\n  --status       affiche son état\n  --version", env!("CARGO_PKG_VERSION"));
        return Some(0);
    }
    #[cfg(windows)]
    {
        let roots = integration::Roots::default();
        if want("--register") {
            match integration::register(&roots) {
                Ok(log) => log.iter().for_each(|l| println!("  + {l}")),
                Err(e) => {
                    println!("Erreur : {e}");
                    return Some(1);
                }
            }
        } else if want("--unregister") {
            integration::unregister(&roots).iter().for_each(|l| println!("  - {l}"));
        } else {
            println!("{}", integration::describe(&integration::status(&roots)));
        }
    }
    Some(0)
}

/// Tampon : le service local peut recevoir avant que la fenêtre n'existe.
#[derive(Default)]
struct Pending {
    items: Vec<String>,
    show: bool,
    engine: Option<Arc<Engine>>,
    updater: Option<Arc<Updater>>,
}

fn show_main(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

fn apply_backdrop(window: &tauri::WebviewWindow) -> &'static str {
    use tauri::window::{Effect, EffectsBuilder};
    let build = windows_build();
    let effect = if build >= 22000 { Some((Effect::Mica, "mica")) } else if build >= 17134 { Some((Effect::Acrylic, "acrylic")) } else { None };
    match effect {
        Some((e, name)) if window.set_effects(EffectsBuilder::new().effect(e).build()).is_ok() => name,
        _ => "none",
    }
}

fn windows_build() -> u32 {
    #[cfg(windows)]
    {
        use winreg::{enums::HKEY_LOCAL_MACHINE, RegKey};
        RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion").ok()
            .and_then(|k| k.get_value::<String, _>("CurrentBuildNumber").ok())
            .and_then(|s| s.parse().ok()).unwrap_or(0)
    }
    #[cfg(not(windows))]
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if nativehost::is_host_invocation(&args) {
        std::process::exit(nativehost::run());
    }
    let (flags, targets) = parse_argv(&args);
    if let Some(code) = command_line(&flags) {
        std::process::exit(code);
    }
    let targets: Vec<String> = targets.iter().map(|t| absolutize(t)).collect();
    let cfg = config::load();
    let token = service::get_token();

    // instance unique : le service local sert de verrou
    let pending = Arc::new(Mutex::new(Pending::default()));
    let app_cell: Arc<Mutex<Option<tauri::AppHandle>>> = Arc::new(Mutex::new(None));
    let sink: Sink = {
        let (pending, app_cell) = (pending.clone(), app_cell.clone());
        Arc::new(move |inc| {
            let mut p = pending.lock().unwrap();
            match (&p.engine, inc) {
                (Some(e), Incoming::Items(v)) => {
                    let e = e.clone();
                    drop(p);
                    e.receive_external(v);
                }
                (Some(_), Incoming::Show(panel)) => {
                    if let Some(app) = app_cell.lock().unwrap().as_ref() {
                        show_main(app);
                        if let Some(panel) = panel {
                            let _ = app.emit("panel", panel);
                        }
                    }
                }
                (_, Incoming::Extension(v)) => {
                    if let Some(u) = &p.updater {
                        u.extension_seen(&v);
                    }
                }
                (None, Incoming::Items(v)) => p.items.extend(v),
                (None, Incoming::Show(_)) => p.show = true,
            }
        })
    };
    // relancé par une mise à jour : l'ancienne instance doit d'abord libérer le verrou
    let after_update = flags.iter().find_map(|f| f.strip_prefix("--after-update=").and_then(|p| p.parse::<u32>().ok()));
    if let Some(pid) = after_update {
        update::wait_for_exit(pid, Duration::from_secs(20));
    }
    let mut server = service::start(cfg.ipc_port, token.clone(), sink.clone());
    for _ in 0..(if after_update.is_some() { 20 } else { 0 }) {
        if server.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        server = service::start(cfg.ipc_port, token.clone(), sink.clone());
    }
    if server.is_none() {
        let items: Vec<Value> = targets.iter().map(|t| json!(t)).collect();
        let route = if items.is_empty() { "/show" } else { "/add" };
        if let Some(a) = service::ask(route, &token, cfg.ipc_port, (!items.is_empty()).then_some(&items[..]), Duration::from_secs(2)) {
            if a["status"] == 200 && a.get("incompatible").is_none() {
                return; // transmis à la fenêtre ouverte
            }
        }
        paths::log_error(&format!("port {} occupé par un autre programme : fenêtre isolée", cfg.ipc_port));
    }
    #[cfg(windows)]
    let updated = integration::ensure_current();
    std::thread::spawn(|| {
        update::cleanup();   // restes d'une mise à jour
        extension::sync();   // extension livrée avec cette version
    });

    let server_ok = server.is_some();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let handle = app.handle().clone();
            *app_cell.lock().unwrap() = Some(handle.clone());
            let emit_handle = handle.clone();
            let show_handle = handle.clone();
            let emit: engine::Emit = Arc::new(move |name, payload| { let _ = emit_handle.emit(name, payload); });
            let engine = Engine::new(emit.clone(), Arc::new(move || show_main(&show_handle)));
            let quit_handle = handle.clone();
            let updater = Updater::new(engine.clone(), emit, Arc::new(move || quit_handle.exit(0)));
            let window = app.get_webview_window("main").expect("fenêtre principale");
            let backdrop = apply_backdrop(&window);
            // filet de sécurité : la fenêtre s'affiche même si l'interface ne signale pas qu'elle est prête
            let late = window.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                if !late.is_visible().unwrap_or(true) {
                    let _ = late.show();
                }
            });
            commands::apply_theme(&handle, &engine.config().theme);
            app.manage(commands::Ctx {
                engine: engine.clone(), updater: updater.clone(), backdrop, server_ok, token: token.clone(),
                just_updated: after_update.is_some(),
            });
            {
                let mut p = pending.lock().unwrap();
                p.engine = Some(engine.clone());
                p.updater = Some(updater.clone());
                let mut initial = targets.clone();
                initial.append(&mut p.items);
                if !initial.is_empty() {
                    engine.add_entries(&initial);
                }
            }
            engine.restart_watcher();
            updater.start_schedule();
            #[cfg(windows)]
            if !updated.is_empty() {
                paths::log_error(&format!("intégration Windows remise à niveau : {}", updated.join(" | ")));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_state, commands::app_info, commands::ready,
            commands::add_entries, commands::pick_torrents, commands::pick_folder, commands::read_clipboard,
            commands::remove_items, commands::clear_items, commands::set_destination, commands::toggle_favorite,
            commands::send_all, commands::refresh, commands::get_settings, commands::save_settings, commands::test_connection,
            commands::integration_status, commands::integration_register, commands::integration_unregister,
            commands::create_shortcut, commands::open_default_apps, commands::set_watch, commands::open_data_folder,
            commands::update_state, commands::update_check, commands::update_install,
            commands::open_release_page, commands::open_extension_folder,
        ])
        .run(tauri::generate_context!())
        .expect("démarrage de l'interface");
}

#[cfg(test)]
mod tests {
    use super::parse_argv;

    #[test]
    fn arguments() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let m = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";
        assert_eq!(parse_argv(&s(&[&format!("{m}&dn=Mon"), "Film"])).1, vec![format!("{m}&dn=Mon Film")]);
        assert_eq!(parse_argv(&s(&[m, m])).1.len(), 2);
        assert_eq!(parse_argv(&s(&[m, "x.torrent"])).1.len(), 2);
        assert_eq!(parse_argv(&s(&["-h", "--Status"])).0, vec!["--help", "--status"]);
    }
}
