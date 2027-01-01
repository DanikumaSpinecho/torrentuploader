//! Extension du navigateur embarquée dans l'exécutable.
//!
//! L'application recopie l'extension de sa propre version dans
//! `%APPDATA%\TorrentUploader\extension`. Chargée une fois depuis ce dossier (Chrome :
//! « Charger l'extension non empaquetée »), l'extension se tient ensuite à jour toute
//! seule : quand l'application est mise à jour, ses fichiers changent sur le disque,
//! l'extension le constate et se recharge (voir `sw.js`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::paths::{data_dir, log_error};

macro_rules! embed {
    ($($p:literal),* $(,)?) => { &[$(($p, include_bytes!(concat!("../../chrome-extension/", $p)) as &[u8])),*] };
}

/// Tous les fichiers de `chrome-extension/` (un test vérifie qu'aucun n'est oublié).
pub const FILES: &[(&str, &[u8])] = embed!(
    "manifest.json", "sw.js", "popup.html", "popup.js", "options.html", "options.js", "ui.css",
    "README.md", "README.fr.md",
    "icons/icon16.png", "icons/icon32.png", "icons/icon48.png", "icons/icon128.png",
);

/// Présent seulement dans le dossier tenu par l'application : l'extension sait ainsi
/// qu'elle se mettra à jour toute seule.
pub const MARKER: &str = "geree-par-application.json";

pub fn dir() -> PathBuf {
    data_dir().join("extension")
}

/// Version de l'extension embarquée (celle de son manifeste).
pub fn bundled_version() -> String {
    FILES.iter().find(|(n, _)| *n == "manifest.json")
        .and_then(|(_, b)| serde_json::from_slice::<serde_json::Value>(b).ok())
        .and_then(|v| v["version"].as_str().map(str::to_string))
        .unwrap_or_default()
}

fn marker_content() -> String {
    serde_json::json!({
        "note": "Dossier tenu à jour par l'application Torrent Uploader : ne le modifiez pas, vos changements seraient remplacés.",
        "version": bundled_version(),
    }).to_string()
}

/// Écrit un fichier seulement s'il diffère, via un fichier temporaire (jamais de
/// fichier à moitié écrit là où le navigateur lit).
fn put(path: &Path, data: &[u8]) -> std::io::Result<bool> {
    if fs::read(path).ok().as_deref() == Some(data) {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_file_name(format!("{}.tmp", path.file_name().unwrap_or_default().to_string_lossy()));
    fs::write(&tmp, data)?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(&tmp);
        fs::write(path, data)?; // fichier momentanément verrouillé : écriture directe
    }
    Ok(true)
}

/// Rend `target` identique à l'extension embarquée. Le manifeste est écrit en dernier :
/// quand sa version change, tous les autres fichiers sont déjà en place.
/// Retourne le nombre de fichiers écrits ou supprimés.
pub fn sync_to(target: &Path) -> std::io::Result<usize> {
    fs::create_dir_all(target)?;
    let mut changed = 0;
    changed += put(&target.join(MARKER), marker_content().as_bytes())? as usize;
    for (name, data) in FILES.iter().filter(|(n, _)| *n != "manifest.json") {
        changed += put(&target.join(name), data)? as usize;
    }
    // fichiers d'une version précédente qui n'existent plus
    for sub in ["", "icons"] {
        let Ok(entries) = fs::read_dir(target.join(sub)) else { continue };
        for e in entries.flatten() {
            let rel = if sub.is_empty() { e.file_name().to_string_lossy().into_owned() } else { format!("{sub}/{}", e.file_name().to_string_lossy()) };
            let keep = rel == MARKER || rel == "icons" || FILES.iter().any(|(n, _)| *n == rel);
            if !keep && e.file_type().is_ok_and(|t| t.is_file()) && fs::remove_file(e.path()).is_ok() {
                changed += 1;
            }
        }
    }
    if let Some((_, manifest)) = FILES.iter().find(|(n, _)| *n == "manifest.json") {
        changed += put(&target.join("manifest.json"), manifest)? as usize;
    }
    Ok(changed)
}

/// Au démarrage de l'application.
pub fn sync() {
    if let Err(e) = sync_to(&dir()) {
        log_error(&format!("mise à jour du dossier de l'extension impossible : {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_embarquee_complete() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("chrome-extension");
        let mut on_disk = vec![];
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().flatten() {
                if e.file_name().to_string_lossy().starts_with('.') {
                    continue; // .gitignore : pas une partie de l'extension
                }
                if e.file_type().unwrap().is_dir() {
                    stack.push(e.path());
                } else {
                    on_disk.push(e.path().strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
        on_disk.sort();
        let mut embedded: Vec<String> = FILES.iter().map(|(n, _)| n.to_string()).collect();
        embedded.sort();
        assert_eq!(embedded, on_disk, "liste FILES à mettre à jour");
        assert_eq!(bundled_version(), env!("CARGO_PKG_VERSION"), "l'extension et l'application vont de pair");
    }

    #[test]
    fn synchronisation() {
        let t = std::env::temp_dir().join(format!("tu-ext-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        assert_eq!(sync_to(&t).unwrap(), FILES.len() + 1);
        assert_eq!(sync_to(&t).unwrap(), 0, "rien à refaire");
        fs::write(t.join("ancien.js"), "x").unwrap();
        fs::write(t.join("sw.js"), "modifié").unwrap();
        assert_eq!(sync_to(&t).unwrap(), 2);
        assert!(!t.join("ancien.js").exists() && t.join(MARKER).is_file());
        assert_eq!(fs::read(t.join("manifest.json")).unwrap(), FILES[0].1);
        let _ = fs::remove_dir_all(&t);
    }
}
