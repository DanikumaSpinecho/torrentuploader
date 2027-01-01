//! Configuration de l'utilisateur (`config.json`).
//!
//! Lecture tolérante : une clé absente, inconnue ou de mauvais type prend sa valeur par
//! défaut sans invalider les autres (un fichier modifié à la main reste utilisable).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;

use crate::paths::{config_path, log_error};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Config {
    pub url: String,
    pub username: String,
    pub password: String,
    pub verify_ssl: bool,
    pub timeout: u64,
    pub last_dir: String,
    pub last_label: String,
    pub start_torrents: bool,
    pub favorite_dirs: Vec<String>,
    pub favorite_labels: Vec<String>,
    pub auto_refresh: bool,
    pub clear_after_upload: bool,
    pub watch_downloads: bool,
    pub watch_folder: String,
    pub watch_auto_send: bool,
    pub watch_interval: u64,
    pub ipc_port: u16,
    pub theme: String,
    pub cache_labels: Vec<String>,
    pub cache_dirs: Vec<String>,
    pub cache_time: String,
    /// Recherche automatique des nouvelles versions sur GitHub.
    pub update_check: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            url: String::new(),
            username: String::new(),
            password: String::new(),
            verify_ssl: true,
            timeout: 60,
            last_dir: String::new(),
            last_label: String::new(),
            start_torrents: true,
            favorite_dirs: vec![],
            favorite_labels: vec![],
            auto_refresh: true,
            clear_after_upload: false,
            watch_downloads: false,
            watch_folder: String::new(),
            watch_auto_send: false,
            watch_interval: 3,
            ipc_port: 38471,
            theme: "system".into(),
            cache_labels: vec![],
            cache_dirs: vec![],
            cache_time: String::new(),
            update_check: true,
        }
    }
}

impl Config {
    pub fn from_value(v: &Value) -> Config {
        let mut cfg = Config::default();
        let Some(map) = v.as_object() else { return cfg };
        let s = |k: &str, d: &mut String| {
            if let Some(x) = map.get(k).and_then(Value::as_str) {
                *d = x.to_string();
            }
        };
        let b = |k: &str, d: &mut bool| {
            if let Some(x) = map.get(k).and_then(Value::as_bool) {
                *d = x;
            }
        };
        let l = |k: &str, d: &mut Vec<String>| {
            if let Some(arr) = map.get(k).and_then(Value::as_array) {
                if arr.iter().all(Value::is_string) {
                    *d = arr.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
                }
            }
        };
        s("url", &mut cfg.url);
        s("username", &mut cfg.username);
        s("password", &mut cfg.password);
        b("verify_ssl", &mut cfg.verify_ssl);
        if let Some(t) = map.get("timeout").and_then(as_u64) {
            cfg.timeout = t.clamp(5, 600);
        }
        s("last_dir", &mut cfg.last_dir);
        s("last_label", &mut cfg.last_label);
        b("start_torrents", &mut cfg.start_torrents);
        l("favorite_dirs", &mut cfg.favorite_dirs);
        l("favorite_labels", &mut cfg.favorite_labels);
        b("auto_refresh", &mut cfg.auto_refresh);
        b("clear_after_upload", &mut cfg.clear_after_upload);
        b("watch_downloads", &mut cfg.watch_downloads);
        s("watch_folder", &mut cfg.watch_folder);
        b("watch_auto_send", &mut cfg.watch_auto_send);
        if let Some(t) = map.get("watch_interval").and_then(as_u64) {
            cfg.watch_interval = t.clamp(1, 60);
        }
        if let Some(p) = map.get("ipc_port").and_then(as_u64) {
            if (1024..=65535).contains(&p) {
                cfg.ipc_port = p as u16;
            }
        }
        s("theme", &mut cfg.theme);
        l("cache_labels", &mut cfg.cache_labels);
        l("cache_dirs", &mut cfg.cache_dirs);
        s("cache_time", &mut cfg.cache_time);
        b("update_check", &mut cfg.update_check);
        cfg
    }
}

fn as_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_f64().filter(|f| f.is_finite() && *f >= 0.0).map(|f| f as u64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

pub fn load() -> Config {
    let path = config_path();
    let Ok(bytes) = fs::read(&path) else { return Config::default() };
    // BOM UTF-8 éventuel (fichier enregistré avec le Bloc-notes)
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    match serde_json::from_slice::<Value>(bytes) {
        Ok(v) => Config::from_value(&v),
        Err(e) => {
            log_error(&format!("config.json illisible, valeurs par défaut utilisées : {e}"));
            Config::default()
        }
    }
}

/// Écriture atomique ; les clés inconnues déjà présentes dans le fichier sont conservées.
pub fn save(cfg: &Config) {
    let path = config_path();
    let mut map: Map<String, Value> = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    if let Value::Object(ours) = serde_json::to_value(cfg).unwrap_or(Value::Null) {
        map.extend(ours);
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default();
    if fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, &path)).is_err() {
        log_error("enregistrement de la configuration impossible");
        let _ = fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn valeurs_par_defaut_et_types_errones() {
        let c = Config::from_value(&json!({
            "url": "https://x/rutorrent", "timeout": "30", "favorite_dirs": null,
            "verify_ssl": "oui", "ipc_port": 80, "cache_labels": ["a", 3], "inconnue": 1
        }));
        assert_eq!(c.url, "https://x/rutorrent");
        assert_eq!(c.timeout, 30);
        assert!(c.favorite_dirs.is_empty());
        assert!(c.verify_ssl);
        assert_eq!(c.ipc_port, 38471);
        assert!(c.cache_labels.is_empty());
    }

    #[test]
    fn config_v2_reprise_a_l_identique() {
        let v2 = json!({"url": "u", "username": "n", "password": "p", "verify_ssl": false, "timeout": 15,
            "last_dir": "/d", "last_label": "L", "start_torrents": false, "favorite_dirs": ["/f"],
            "favorite_labels": ["F"], "auto_refresh": false, "clear_after_upload": true,
            "watch_downloads": true, "watch_folder": "C:\\w", "watch_auto_send": true,
            "watch_interval": 5, "ipc_port": 40000, "theme": "dark", "cache_labels": ["a"],
            "cache_dirs": ["/b"], "cache_time": "01/01/2026 10:00"});
        let c = Config::from_value(&v2);
        let back = serde_json::to_value(&c).unwrap();
        for (k, v) in v2.as_object().unwrap() {
            assert_eq!(&back[k], v, "clé {k}");
        }
        assert!(c.update_check, "nouvelle clé : valeur par défaut");
    }
}
