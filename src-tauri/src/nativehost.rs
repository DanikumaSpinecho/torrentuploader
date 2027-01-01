//! Hôte de messagerie native : relais entre l'extension et l'application.
//!
//! Le navigateur lance l'exécutable avec l'origine de l'extension en argument et
//! dialogue sur stdin/stdout (longueur sur 4 octets, puis JSON). Messages :
//!   {"action":"ping","ext":{version,managed}} · {"action":"show","panel"?} · {"action":"add","items":[...]}
//! Si l'application est fermée, elle est lancée, puis le message lui est transmis.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::time::Duration;

use crate::config;
use crate::paths::{exe_path, log_error};
use crate::service::{ask_with, get_token};

const MAX_MESSAGE: usize = 64 * 1024 * 1024;
const LAUNCH_WAIT: Duration = Duration::from_secs(20);

pub fn is_host_invocation(args: &[String]) -> bool {
    args.iter().any(|a| a.starts_with("chrome-extension://"))
}

pub fn read_message(input: &mut impl Read) -> std::io::Result<Option<Value>> {
    let mut len = [0u8; 4];
    if input.read_exact(&mut len).is_err() {
        return Ok(None);
    }
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_MESSAGE {
        return Err(std::io::Error::other("message trop volumineux"));
    }
    let mut buf = vec![0u8; n];
    if input.read_exact(&mut buf).is_err() {
        return Ok(None);
    }
    serde_json::from_slice(&buf).map(Some).map_err(std::io::Error::other)
}

pub fn write_message(out: &mut impl Write, v: &Value) -> std::io::Result<()> {
    let data = v.to_string();
    out.write_all(&(data.len() as u32).to_le_bytes())?;
    out.write_all(data.as_bytes())?;
    out.flush()
}

/// Démarre l'application, détachée du navigateur (sinon elle mourrait avec l'hôte).
pub fn launch_app() -> bool {
    let mut cmd = std::process::Command::new(exe_path());
    cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200; // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        const BREAKAWAY: u32 = 0x0100_0000; // CREATE_BREAKAWAY_FROM_JOB
        if cmd.creation_flags(DETACHED | BREAKAWAY).spawn().is_ok() {
            return true;
        }
        cmd.creation_flags(DETACHED);
    }
    match cmd.spawn() {
        Ok(_) => true,
        Err(e) => {
            log_error(&format!("hôte natif : lancement de l'application impossible : {e}"));
            false
        }
    }
}

pub fn handle(msg: &Value) -> Value {
    let base = |v: Value| {
        let mut v = v;
        v["app"] = json!("Torrent Uploader");
        v["version"] = json!(env!("CARGO_PKG_VERSION"));
        v["extension"] = json!(crate::extension::bundled_version()); // version livrée avec l'application
        v
    };
    let cfg = config::load();
    let (token, port) = (get_token(), cfg.ipc_port);
    let action = msg.get("action").and_then(Value::as_str).unwrap_or("");
    match action {
        "ping" => match ask_with("/ping", &token, port, json!({"ext": msg.get("ext").cloned().unwrap_or(Value::Null)}), Duration::ZERO) {
            None => base(json!({"ok": true, "running": false})),
            Some(a) if a["status"] == 200 && a["ok"] == true => base(json!({"ok": true, "running": true})),
            Some(a) => base(json!({"ok": false, "running": false,
                                   "error": a["error"].as_str().unwrap_or("l'application a refusé la connexion")})),
        },
        "show" | "add" => {
            let items = msg.get("items").and_then(Value::as_array).cloned();
            if action == "add" && items.as_ref().is_none_or(|i| i.is_empty()) {
                return base(json!({"ok": false, "error": "aucun élément"}));
            }
            let route = if action == "add" { "/add" } else { "/show" };
            let extra = match &items {
                Some(i) if action == "add" => json!({"items": i}),
                _ => json!({"panel": msg.get("panel").cloned().unwrap_or(Value::Null)}),
            };
            let mut launched = false;
            let mut answer = ask_with(route, &token, port, extra.clone(), Duration::ZERO);
            if answer.is_none() {
                launched = launch_app();
                if !launched {
                    return base(json!({"ok": false, "launched": false, "error": "impossible de lancer l'application"}));
                }
                answer = ask_with(route, &token, port, extra, LAUNCH_WAIT);
            }
            let Some(a) = answer else {
                return base(json!({"ok": false, "launched": launched, "error": "l'application ne répond pas"}));
            };
            if a["status"] != 200 {
                return base(json!({"ok": false, "launched": launched,
                                   "error": a["error"].as_str().unwrap_or("requête refusée par l'application")}));
            }
            let accepted = a["accepted"].as_u64().unwrap_or(0);
            let ok = a["ok"] == true && (action == "show" || accepted > 0);
            let mut r = base(json!({"ok": ok, "launched": launched, "accepted": accepted, "errors": a["errors"].clone()}));
            if r["errors"].is_null() {
                r["errors"] = json!([]);
            }
            if !ok && r["errors"].as_array().is_none_or(|e| e.is_empty()) {
                r["error"] = json!("requête refusée par l'application");
            }
            r
        }
        _ => base(json!({"ok": false, "error": "action inconnue"})),
    }
}

pub fn run() -> i32 {
    let (mut stdin, mut stdout) = (std::io::stdin().lock(), std::io::stdout().lock());
    let reply = match read_message(&mut stdin) {
        Ok(Some(msg)) => handle(&msg),
        Ok(None) => return 0,
        Err(e) => {
            log_error(&format!("hôte natif : {e}"));
            json!({"ok": false, "error": "message illisible"})
        }
    };
    if write_message(&mut stdout, &reply).is_err() {
        return 1;
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trames() {
        let mut buf = Vec::new();
        write_message(&mut buf, &json!({"a": "é"})).unwrap();
        assert_eq!(u32::from_le_bytes(buf[..4].try_into().unwrap()) as usize, buf.len() - 4);
        assert_eq!(read_message(&mut &buf[..]).unwrap().unwrap()["a"], "é");
        assert!(read_message(&mut &buf[..3]).unwrap().is_none());
        assert!(read_message(&mut &[0xff, 0xff, 0xff, 0x7f][..]).is_err());
        assert!(is_host_invocation(&["chrome-extension://abc/".into()]));
    }
}
