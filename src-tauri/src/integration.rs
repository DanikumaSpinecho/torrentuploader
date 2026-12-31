//! Intégration à Windows et aux navigateurs, entièrement dans HKEY_CURRENT_USER.
//!
//! * .torrent et magnet: s'ouvrent avec l'application ;
//! * l'application apparaît dans « Applications par défaut » et « Ouvrir avec » ;
//! * l'hôte de messagerie native permet à l'extension de joindre l'application et de la
//!   lancer si elle est fermée — c'est l'exécutable lui-même qui sert d'hôte.
//! Tout ce que `register` écrit, `unregister` le retire, et rien d'autre.

use serde::Serialize;
use serde_json::json;
use std::path::{Path, PathBuf};

use crate::paths::{exe_path, native_host_dir};

pub const PROGID_FILE: &str = "TorrentUploader.torrent";
pub const PROGID_MAGNET: &str = "TorrentUploader.magnet";
pub const HOST_NAME: &str = "com.torrentuploader.host";
pub const EXTENSION_IDS: &[&str] = &["ejbkdabahogcncpmabcgmenfmefokgjj"];
const REGISTERED_NAME: &str = "TorrentUploader";
const BROWSERS: &[(&str, &str)] = &[
    ("Chrome", r"Software\Google\Chrome"),
    ("Edge", r"Software\Microsoft\Edge"),
    ("Brave", r"Software\BraveSoftware\Brave-Browser"),
    ("Chromium", r"Software\Chromium"),
];
const USERCHOICE_FILE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.torrent\UserChoice";
const USERCHOICE_MAGNET: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\magnet\UserChoice";

/// Racines du registre (paramétrables pour les tests en bac à sable).
#[derive(Clone)]
pub struct Roots {
    pub classes: String,
    pub app_key: String,
    pub registered_apps: String,
    /// None = navigateurs réellement installés.
    pub native: Option<Vec<(String, String)>>,
}

impl Default for Roots {
    fn default() -> Self {
        Roots {
            classes: r"Software\Classes".into(),
            app_key: r"Software\TorrentUploader".into(),
            registered_apps: r"Software\RegisteredApplications".into(),
            native: None,
        }
    }
}

#[derive(Serialize, Default, Debug)]
pub struct Status {
    pub supported: bool,
    pub installed: bool,
    pub registered: bool,
    pub foreign: bool,
    pub foreign_program: String,
    pub stale: bool,
    pub torrent_active: bool,
    pub magnet_active: bool,
    pub torrent_owner: String,
    pub host_browsers: Vec<String>,
    pub host_declared: Vec<String>,
    pub host_ok: bool,
    pub up_to_date: bool,
    pub exe: String,
}

pub fn commands() -> (String, String) {
    let exe = exe_path().to_string_lossy().into_owned();
    (format!("\"{exe}\" \"%L\""), format!("\"{exe}\" \"%1\""))
}

/// Programme qui identifie l'installation dans une commande enregistrée :
/// « "pythonw.exe" "script.py" "%L" » -> le script ; « "App.exe" "%L" » -> le .exe.
pub fn program_in_command(command: &str) -> String {
    let parts: Vec<&str> = command.split('"').skip(1).step_by(2).filter(|p| !p.starts_with('%')).collect();
    if parts.len() >= 2 {
        return parts[1].to_string();
    }
    if let [one] = parts.as_slice() {
        let base = Path::new(one).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if base.ends_with(".exe") && !base.starts_with("python") {
            return one.to_string();
        }
    }
    String::new()
}

fn is_our_command(command: &str) -> bool {
    let p = program_in_command(command);
    let base = Path::new(&p).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    base == "torrent_uploader.py" || base == "torrentuploader.exe"
        || (!p.is_empty() && p.eq_ignore_ascii_case(&exe_path().to_string_lossy()))
}

fn host_manifest_path() -> PathBuf {
    native_host_dir().join(format!("{HOST_NAME}.json"))
}

fn host_manifest() -> serde_json::Value {
    json!({
        "name": HOST_NAME,
        "description": "Torrent Uploader - relais entre le navigateur et l'application",
        "path": exe_path().to_string_lossy(),
        "type": "stdio",
        "allowed_origins": EXTENSION_IDS.iter().map(|id| format!("chrome-extension://{id}/")).collect::<Vec<_>>(),
    })
}

#[cfg(windows)]
mod reg {
    use winreg::enums::*;
    use winreg::RegKey;

    fn hkcu() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }
    pub fn set(path: &str, name: &str, value: &str) -> std::io::Result<()> {
        let (k, _) = hkcu().create_subkey_with_flags(path, KEY_READ | KEY_WRITE)?;
        k.set_value(name, &value.to_string())
    }
    pub fn get(path: &str, name: &str) -> Option<String> {
        hkcu().open_subkey(path).ok()?.get_value::<String, _>(name).ok()
    }
    pub fn exists(path: &str) -> bool {
        hkcu().open_subkey(path).is_ok()
    }
    pub fn delete_value(path: &str, name: &str) -> bool {
        hkcu().open_subkey_with_flags(path, KEY_SET_VALUE).and_then(|k| k.delete_value(name)).is_ok()
    }
    pub fn delete_tree(path: &str) -> bool {
        hkcu().delete_subkey_all(path).is_ok()
    }
    fn is_empty(path: &str) -> bool {
        hkcu().open_subkey(path).ok().and_then(|k| k.query_info().ok())
            .map(|i| i.sub_keys == 0 && i.values == 0).unwrap_or(false)
    }
    pub fn has_subkeys(path: &str) -> bool {
        hkcu().open_subkey(path).ok().and_then(|k| k.query_info().ok()).map(|i| i.sub_keys > 0).unwrap_or(false)
    }
    /// Supprime `path` puis ses parents tant qu'ils sont vides, sans dépasser `stop`.
    pub fn prune(mut path: String, stop: &str) {
        while path.len() > stop.len() && path.to_lowercase().starts_with(&stop.to_lowercase()) {
            if !is_empty(&path) || hkcu().delete_subkey(&path).is_err() {
                return;
            }
            match path.rfind('\\') {
                Some(i) => path.truncate(i),
                None => return,
            }
        }
    }
    pub fn delete_value_if(path: &str, name: &str, expected: &str) -> bool {
        get(path, name).as_deref() == Some(expected) && delete_value(path, name)
    }
}

#[cfg(windows)]
fn notify_shell() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null()) };
}

#[cfg(windows)]
fn host_roots(roots: &Roots, force_all: bool) -> Vec<(String, String)> {
    if let Some(n) = &roots.native {
        return n.clone();
    }
    BROWSERS.iter()
        .filter(|(_, base)| force_all || reg::exists(base))
        .map(|(name, base)| (name.to_string(), format!(r"{base}\NativeMessagingHosts\{HOST_NAME}")))
        .collect()
}

#[cfg(windows)]
pub fn register(roots: &Roots) -> Result<Vec<String>, String> {
    let e = |r: std::io::Result<()>| r.map_err(|e| format!("écriture du registre impossible : {e}"));
    let (cmd_file, cmd_uri) = commands();
    let exe = exe_path().to_string_lossy().into_owned();
    let icon = format!("\"{exe}\",0");
    let c = &roots.classes;
    let mut log = Vec::new();

    let progid = format!(r"{c}\{PROGID_FILE}");
    e(reg::set(&progid, "", "Fichier torrent"))?;
    e(reg::set(&format!(r"{progid}\shell\open\command"), "", &cmd_file))?;
    e(reg::set(&format!(r"{progid}\DefaultIcon"), "", &icon))?;
    log.push("Fichiers .torrent : commande d'ouverture enregistrée".to_string());

    let ext = format!(r"{c}\.torrent");
    match reg::get(&ext, "") {
        Some(cur) if !cur.is_empty() && cur != PROGID_FILE => log.push(format!(
            "Fichiers .torrent : déjà gérés par « {cur} », association par défaut non modifiée (utilisez « Ouvrir avec »)")),
        _ => {
            e(reg::set(&ext, "", PROGID_FILE))?;
            log.push("Fichiers .torrent : associés à Torrent Uploader".into());
        }
    }
    e(reg::set(&format!(r"{ext}\OpenWithProgids"), PROGID_FILE, ""))?;

    for key in [format!(r"{c}\magnet"), format!(r"{c}\{PROGID_MAGNET}")] {
        e(reg::set(&key, "", "URL:Magnet Link"))?;
        e(reg::set(&key, "URL Protocol", ""))?;
        e(reg::set(&format!(r"{key}\shell\open\command"), "", &cmd_uri))?;
        e(reg::set(&format!(r"{key}\DefaultIcon"), "", &icon))?;
    }
    log.push("Liens magnet : associés à Torrent Uploader".into());

    let cap = format!(r"{}\Capabilities", roots.app_key);
    e(reg::set(&cap, "ApplicationName", "Torrent Uploader"))?;
    e(reg::set(&cap, "ApplicationDescription", "Envoie les torrents et les liens magnet vers une seedbox ruTorrent."))?;
    e(reg::set(&cap, "ApplicationIcon", &icon))?;
    e(reg::set(&format!(r"{cap}\FileAssociations"), ".torrent", PROGID_FILE))?;
    e(reg::set(&format!(r"{cap}\UrlAssociations"), "magnet", PROGID_MAGNET))?;
    e(reg::set(&roots.registered_apps, REGISTERED_NAME, &cap))?;
    log.push("Application déclarée dans les « Applications par défaut » de Windows".into());

    let manifest = host_manifest_path();
    let _ = std::fs::remove_file(native_host_dir().join("torrent-uploader-host.bat")); // relais de la v2
    std::fs::write(&manifest, serde_json::to_string_pretty(&host_manifest()).unwrap())
        .map_err(|err| format!("écriture du manifeste de l'hôte impossible : {err}"))?;
    let targets = host_roots(roots, false);
    for (name, key) in &targets {
        e(reg::set(key, "", &manifest.to_string_lossy()))?;
        log.push(format!("Extension de navigateur : hôte déclaré pour {name}"));
    }
    if targets.is_empty() {
        log.push("Extension de navigateur : aucun navigateur compatible détecté".into());
    }
    notify_shell();
    Ok(log)
}

#[cfg(windows)]
pub fn unregister(roots: &Roots) -> Vec<String> {
    let c = &roots.classes;
    let mut log = Vec::new();
    let ext = format!(r"{c}\.torrent");
    let owned = reg::delete_value_if(&ext, "", PROGID_FILE);
    let listed = reg::delete_value(&format!(r"{ext}\OpenWithProgids"), PROGID_FILE);
    if owned {
        log.push("Association des fichiers .torrent retirée".to_string());
    } else if listed {
        log.push("Retirée de la liste « Ouvrir avec »".to_string());
    }
    reg::prune(format!(r"{ext}\OpenWithProgids"), c);
    reg::prune(ext, c);
    reg::delete_tree(&format!(r"{c}\{PROGID_FILE}"));
    reg::delete_tree(&format!(r"{c}\{PROGID_MAGNET}"));

    let magnet = format!(r"{c}\magnet");
    if reg::get(&format!(r"{magnet}\shell\open\command"), "").is_some_and(|cmd| is_our_command(&cmd)) {
        reg::delete_value(&format!(r"{magnet}\shell\open\command"), "");
        reg::prune(format!(r"{magnet}\shell\open\command"), &magnet);
        let icon = format!("\"{}\",0", exe_path().to_string_lossy());
        reg::delete_value_if(&format!(r"{magnet}\DefaultIcon"), "", &icon);
        reg::prune(format!(r"{magnet}\DefaultIcon"), &magnet);
        if !reg::has_subkeys(&magnet) {
            reg::delete_value_if(&magnet, "", "URL:Magnet Link");
            reg::delete_value_if(&magnet, "URL Protocol", "");
            reg::prune(magnet, c);
        }
        log.push("Association des liens magnet retirée".into());
    }
    reg::delete_value(&roots.registered_apps, REGISTERED_NAME);
    reg::delete_tree(&roots.app_key);
    log.push("Déclaration « Applications par défaut » retirée".into());
    for (name, key) in host_roots(roots, true) {
        if reg::get(&key, "").is_some() && reg::delete_tree(&key) {
            log.push(format!("Hôte de l'extension retiré pour {name}"));
        }
    }
    let _ = std::fs::remove_file(host_manifest_path());
    notify_shell();
    log
}

#[cfg(windows)]
pub fn status(roots: &Roots) -> Status {
    let c = &roots.classes;
    let (cmd_file, cmd_uri) = commands();
    let ours = reg::get(&format!(r"{c}\{PROGID_FILE}\shell\open\command"), "");
    let owner = reg::get(&format!(r"{c}\.torrent"), "").unwrap_or_default();
    let magnet_cmd = reg::get(&format!(r"{c}\magnet\shell\open\command"), "").unwrap_or_default();
    let uc_file = reg::get(USERCHOICE_FILE, "ProgId").unwrap_or_default();
    let uc_magnet = reg::get(USERCHOICE_MAGNET, "ProgId").unwrap_or_default();
    let installed = ours.is_some();
    let ours = ours.unwrap_or_default();
    let registered = installed && ours.eq_ignore_ascii_case(&cmd_file);
    let other = program_in_command(&ours);
    let me = exe_path();
    let foreign = installed && !registered && !other.is_empty()
        && !Path::new(&other).eq(&me) && Path::new(&other).is_file();

    let torrent_active = registered && if uc_file.is_empty() { owner == PROGID_FILE } else { uc_file == PROGID_FILE };
    let magnet_active = registered && if uc_magnet.is_empty() { magnet_cmd.eq_ignore_ascii_case(&cmd_uri) }
        else { uc_magnet == PROGID_MAGNET || (uc_magnet == "magnet" && magnet_cmd.eq_ignore_ascii_case(&cmd_uri)) };

    let targets = host_roots(roots, false);
    let manifest = host_manifest_path();
    let declared: Vec<String> = targets.iter()
        .filter(|(_, k)| reg::get(k, "").as_deref() == Some(&*manifest.to_string_lossy()))
        .map(|(n, _)| n.clone()).collect();
    let files_ok = std::fs::read(&manifest).ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|v| v == host_manifest());
    let host_ok = !targets.is_empty() && declared.len() == targets.len() && files_ok;
    let up_to_date = registered && (host_ok || targets.is_empty())
        && (magnet_cmd.eq_ignore_ascii_case(&cmd_uri) || !uc_magnet.is_empty());
    Status {
        supported: true,
        installed,
        registered,
        foreign,
        foreign_program: if foreign { other.clone() } else { String::new() },
        stale: installed && !registered && !foreign,
        torrent_active,
        magnet_active,
        torrent_owner: if !uc_file.is_empty() { uc_file } else { owner },
        host_browsers: targets.iter().map(|(n, _)| n.clone()).collect(),
        host_declared: declared,
        host_ok,
        up_to_date,
        exe: me.to_string_lossy().into_owned(),
    }
}

/// Remet l'enregistrement à niveau si l'utilisateur l'avait activé (exécutable déplacé,
/// mise à jour) ; ne fait rien si une autre copie, encore présente, le détient.
#[cfg(windows)]
pub fn ensure_current() -> Vec<String> {
    if crate::paths::is_sandboxed() {
        return vec![];
    }
    let st = status(&Roots::default());
    if !st.installed || st.foreign || st.up_to_date {
        return vec![];
    }
    register(&Roots::default()).unwrap_or_default()
}

pub fn describe(st: &Status) -> String {
    if !st.supported {
        return "Intégration disponible uniquement sous Windows.".into();
    }
    if st.foreign {
        return format!("Une autre copie de l'application est enregistrée ({}).", st.foreign_program);
    }
    if !st.installed {
        return "Non activée.".into();
    }
    if st.stale {
        return "Enregistrement à mettre à jour : cliquez sur « Activer ».".into();
    }
    let owner = if st.torrent_owner.is_empty() || st.torrent_owner == PROGID_FILE { String::new() } else { st.torrent_owner.clone() };
    let mut parts = vec![
        format!("Fichiers .torrent : {}", if st.torrent_active { "actif".to_string() }
            else if owner.is_empty() { "inactif (aucun programme associé)".into() } else { format!("inactif (géré par « {owner} »)") }),
        format!("liens magnet : {}", if st.magnet_active { "actif" } else { "inactif" }),
    ];
    if !st.host_browsers.is_empty() {
        parts.push(format!("extension de navigateur : {}", if st.host_ok { "prête" } else { "à activer" }));
    }
    parts.join(" · ")
}

#[cfg(windows)]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

#[cfg(windows)]
pub fn open_default_apps() {
    let _ = hidden(std::process::Command::new("cmd").args(["/C", "start", "", "ms-settings:defaultapps?registeredAppUser=TorrentUploader"])).spawn();
}

/// Crée « Torrent Uploader » sur le Bureau ; on peut y déposer des .torrent.
#[cfg(windows)]
pub fn create_desktop_shortcut() -> Result<PathBuf, String> {
    let desktop = dirs::desktop_dir().ok_or("Bureau introuvable")?;
    let link = desktop.join("Torrent Uploader.lnk");
    let exe = exe_path();
    let q = |p: &Path| format!("'{}'", p.to_string_lossy().replace('\'', "''"));
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut({});$s.TargetPath={};$s.WorkingDirectory={};$s.IconLocation={};$s.Description='Envoyer des torrents vers la seedbox';$s.Save()",
        q(&link), q(&exe), q(exe.parent().unwrap_or(Path::new("."))), q(&exe));
    let out = hidden(std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]))
        .output().map_err(|e| e.to_string())?;
    if !out.status.success() || !link.exists() {
        return Err(format!("Impossible de créer le raccourci : {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(link)
}

#[cfg(not(windows))]
pub fn status(_: &Roots) -> Status { Status::default() }

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const SB: &str = r"Software\TorrentUploaderSelfTest_rs";

    fn roots() -> Roots {
        Roots {
            classes: format!(r"{SB}\Classes"),
            app_key: format!(r"{SB}\App"),
            registered_apps: format!(r"{SB}\RegisteredApplications"),
            native: Some(vec![("Chrome".into(), format!(r"{SB}\Chrome\NativeMessagingHosts\{HOST_NAME}"))]),
        }
    }

    #[test]
    fn cycle_complet_en_bac_a_sable() {
        crate::paths::test_sandbox();
        let real_before = status(&Roots::default()).registered;
        reg::delete_tree(SB);
        let r = roots();
        let c = &r.classes;
        // un concurrent possède déjà .torrent, et un tiers a ses entrées
        reg::set(&format!(r"{c}\.torrent"), "", "qBittorrent.File").unwrap();
        reg::set(&format!(r"{c}\.torrent"), "Content Type", "application/x-bittorrent").unwrap();
        register(&r).unwrap();
        register(&r).unwrap(); // idempotent
        assert_eq!(reg::get(&format!(r"{c}\.torrent"), "").as_deref(), Some("qBittorrent.File"));
        assert_eq!(reg::get(&format!(r"{c}\magnet"), "URL Protocol").as_deref(), Some(""));
        assert!(reg::get(&format!(r"{c}\{PROGID_FILE}\shell\open\command"), "").unwrap().ends_with("\"%L\""));
        let st = status(&r);
        assert!(st.registered && st.host_ok && !st.torrent_active && st.magnet_active, "{st:?}");
        unregister(&r);
        assert_eq!(reg::get(&format!(r"{c}\.torrent"), "").as_deref(), Some("qBittorrent.File"));
        assert_eq!(reg::get(&format!(r"{c}\.torrent"), "Content Type").as_deref(), Some("application/x-bittorrent"));
        assert!(!reg::exists(&format!(r"{c}\{PROGID_FILE}")) && !reg::exists(&format!(r"{c}\magnet")));
        assert!(!status(&r).installed);
        reg::delete_tree(SB);
        assert_eq!(status(&Roots::default()).registered, real_before, "registre réel inchangé");
    }

    #[test]
    fn programme_dans_commande() {
        assert_eq!(program_in_command(r#""C:\Py\pythonw.exe" "D:\a\torrent_uploader.py" "%L""#), r"D:\a\torrent_uploader.py");
        assert_eq!(program_in_command(r#""C:\a\TorrentUploader.exe" "%1""#), r"C:\a\TorrentUploader.exe");
        assert_eq!(program_in_command(r#""C:\Py\pythonw.exe" "%1""#), "");
        assert!(is_our_command(r#""C:\x\TorrentUploader.exe" "%1""#) && !is_our_command(r#""C:\q\qbittorrent.exe" "%1""#));
    }
}
