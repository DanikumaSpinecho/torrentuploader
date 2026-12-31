//! Emplacements des données de l'utilisateur et journal d'erreurs.
//!
//! Les réglages vivent dans le profil Windows (`%APPDATA%\TorrentUploader`), jamais à
//! côté du programme : l'exécutable peut être copié ou remplacé sans emporter de mot
//! de passe. Ce sont les mêmes fichiers que la version 2 (Python) : une mise à jour
//! reprend les réglages tels quels.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// Redirige toutes les données (tests, usage portable).
pub const ENV_DATA_DIR: &str = "TORRENT_UPLOADER_DATA_DIR";
const LOG_MAX_BYTES: u64 = 512 * 1024;

pub fn is_sandboxed() -> bool {
    std::env::var_os(ENV_DATA_DIR).is_some_and(|v| !v.is_empty())
}

pub fn data_dir() -> PathBuf {
    let dir = match std::env::var_os(ENV_DATA_DIR).filter(|v| !v.is_empty()) {
        Some(v) => PathBuf::from(v),
        None => dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("TorrentUploader"),
    };
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn token_path() -> PathBuf {
    data_dir().join("ipc_token.txt")
}

pub fn log_path() -> PathBuf {
    data_dir().join("erreurs.log")
}

pub fn queue_path() -> PathBuf {
    data_dir().join("file-attente.json")
}

/// Copies des .torrent de la file : la file survit à la suppression des originaux.
/// Dossier de données des tests : un seul pour tout le processus (tests parallèles).
#[cfg(test)]
pub fn test_sandbox() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let dir = std::env::temp_dir().join(format!("tu-tests-rs-{}", std::process::id()));
        std::env::set_var(ENV_DATA_DIR, dir);
    });
}

pub fn inbox_dir() -> PathBuf {
    let dir = data_dir().join("recus");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn native_host_dir() -> PathBuf {
    let dir = data_dir().join("native-host");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn exe_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.canonicalize().ok().or(Some(p)))
        .map(strip_verbatim)
        .unwrap_or_else(|| PathBuf::from("TorrentUploader.exe"))
}

/// `\\?\C:\...` (produit par canonicalize) -> `C:\...`, la forme attendue par Windows.
pub fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

/// Supprime les copies reçues il y a plus d'une semaine et qui ne sont plus en file.
pub fn purge_inbox(keep: &[PathBuf]) {
    let limit = SystemTime::now() - Duration::from_secs(7 * 86_400);
    if let Ok(entries) = fs::read_dir(inbox_dir()) {
        for e in entries.flatten() {
            let p = e.path();
            if keep.contains(&p) {
                continue;
            }
            if let Ok(meta) = e.metadata() {
                if meta.is_file() && meta.modified().map(|m| m < limit).unwrap_or(false) {
                    let _ = fs::remove_file(p);
                }
            }
        }
    }
}

/// Journalise dans un fichier : l'application n'a pas de console.
pub fn log_error(context: &str) {
    let path = log_path();
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > LOG_MAX_BYTES {
            if let Ok(data) = fs::read(&path) {
                let tail = &data[data.len() - (LOG_MAX_BYTES as usize / 2)..];
                let start = tail.windows(2).position(|w| w == b"\n[").map(|i| i + 1).unwrap_or(0);
                let _ = fs::write(&path, &tail[start..]);
            }
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "\n[{}] {}", now_string(), context);
    }
}

/// Date et heure locales, sans dépendance de fuseau horaire : JJ/MM/AAAA HH:MM.
pub fn now_string() -> String {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::SYSTEMTIME;
        use windows_sys::Win32::System::SystemInformation::GetLocalTime;
        let mut t: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut t);
        format!("{:02}/{:02}/{:04} {:02}:{:02}", t.wDay, t.wMonth, t.wYear, t.wHour, t.wMinute)
    }
    #[cfg(not(windows))]
    {
        let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        format!("{secs}")
    }
}

