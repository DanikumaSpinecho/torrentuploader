//! Service local : instance unique et point d'entrée des envois externes.
//!
//! Un petit serveur HTTP écoute sur la boucle locale (127.0.0.1, port 38471 par défaut) :
//! * verrou d'instance unique — un second lancement y transmet ses arguments ;
//! * relais de l'hôte de messagerie native (extension) et connexion manuelle de secours.
//! Toute requête doit présenter le jeton ; l'en-tête Host doit être local (parade au
//! « DNS rebinding ») ; seules les extensions de navigateur peuvent lire les réponses.

use base64::Engine;
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::paths::{inbox_dir, log_error, token_path};
use crate::torrent::{parse_magnet, parse_torrent, MAX_TORRENT_BYTES};

pub const MAX_BODY: usize = 16 * 1024 * 1024;
pub const MAX_ITEMS: usize = 200;

pub enum Incoming {
    Items(Vec<String>),
    /// Afficher la fenêtre ; éventuellement un panneau précis (« extension »).
    Show(Option<String>),
    /// L'extension se signale : {version, managed}.
    Extension(Value),
}

pub type Sink = Arc<dyn Fn(Incoming) + Send + Sync>;

// --------------------------------------------------------------------------- //
//  Jeton
// --------------------------------------------------------------------------- //

fn read_token(p: &Path) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string()).filter(|s| s.len() >= 16)
}

/// Secret partagé, créé au premier lancement (création exclusive : deux premiers
/// lancements simultanés aboutissent au même jeton).
pub fn get_token() -> String {
    let path = token_path();
    if let Some(t) = read_token(&path) {
        return t;
    }
    let mut raw = [0u8; 16];
    let _ = getrandom::fill(&mut raw);
    let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut f) => {
            let _ = f.write_all(token.as_bytes());
            token
        }
        Err(_) => {
            for _ in 0..25 {
                if let Some(t) = read_token(&path) {
                    return t;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = fs::write(&path, &token); // fichier durablement invalide : remplacé
            token
        }
    }
}

fn eq_ct(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// --------------------------------------------------------------------------- //
//  Validation des éléments reçus
// --------------------------------------------------------------------------- //

fn safe_name(raw: &str) -> String {
    let base = raw.replace('\\', "/");
    let base = base.rsplit('/').next().unwrap_or("recu");
    let mut name: String = base.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    while name.contains("..") || name.contains("__") {
        name = name.replace("..", ".").replace("__", "_");
    }
    let mut name = name.trim_matches(|c| c == '.' || c == '_').chars().take(80).collect::<String>();
    if name.is_empty() {
        name = "recu".into();
    }
    if !name.to_ascii_lowercase().ends_with(".torrent") {
        name.push_str(".torrent");
    }
    name
}

/// Enregistre un .torrent reçu dans le dossier « recus » après vérification.
pub fn store(raw: &[u8], name: &str) -> Result<PathBuf, String> {
    let info = parse_torrent(raw).map_err(|_| "contenu .torrent invalide".to_string())?;
    let dest = inbox_dir().join(format!("{}_{}", &info.infohash[..12], safe_name(name)));
    fs::write(&dest, raw).map_err(|e| format!("écriture impossible : {e}"))?;
    Ok(dest)
}

/// Transforme un élément reçu en lien magnet, adresse http(s) ou chemin local.
pub fn materialize(entry: &Value) -> Result<String, String> {
    if let Some(obj) = entry.as_object() {
        if let Some(b64) = obj.get("data_b64").and_then(Value::as_str) {
            let raw = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                .map_err(|_| "contenu .torrent invalide (base64)".to_string())?;
            if raw.len() > MAX_TORRENT_BYTES {
                return Err("contenu .torrent trop volumineux".into());
            }
            let name = obj.get("name").and_then(Value::as_str).unwrap_or("recu");
            return store(&raw, name).map(|p| p.to_string_lossy().into_owned());
        }
        if let Some(path) = obj.get("path").and_then(Value::as_str) {
            let consume = obj.get("consume").and_then(Value::as_bool).unwrap_or(false);
            return local_path(path, consume);
        }
        return Err("élément non reconnu".into());
    }
    let text = entry.as_str().ok_or("élément non reconnu")?.trim();
    if text.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("magnet:")) {
        parse_magnet(text).map_err(|e| e.0)?;
        return Ok(text.to_string());
    }
    let low = text.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return Ok(text.to_string());
    }
    local_path(text, false)
}

fn local_path(text: &str, consume: bool) -> Result<String, String> {
    let p = PathBuf::from(text);
    let ok = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("torrent")) && p.is_file();
    if !ok {
        return Err(format!("élément refusé : {}", text.chars().take(80).collect::<String>()));
    }
    if !consume {
        return Ok(p.to_string_lossy().into_owned());
    }
    let meta = fs::metadata(&p).map_err(|e| e.to_string())?;
    if meta.len() as usize > MAX_TORRENT_BYTES {
        return Err("fichier trop volumineux pour un .torrent".into());
    }
    let raw = fs::read(&p).map_err(|e| e.to_string())?;
    store(&raw, &p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        .map(|d| d.to_string_lossy().into_owned())
}

// --------------------------------------------------------------------------- //
//  Serveur
// --------------------------------------------------------------------------- //

fn exclusive_listener(port: u16) -> Option<TcpListener> {
    use socket2::{Domain, Socket, Type};
    let sock = Socket::new(Domain::IPV4, Type::STREAM, None).ok()?;
    #[cfg(windows)]
    unsafe {
        use std::os::windows::io::AsRawSocket;
        use windows_sys::Win32::Networking::WinSock::{setsockopt, SOL_SOCKET, SO_EXCLUSIVEADDRUSE};
        let one: i32 = 1;
        setsockopt(sock.as_raw_socket() as usize, SOL_SOCKET, SO_EXCLUSIVEADDRUSE, &one as *const i32 as *const u8, 4);
    }
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    sock.bind(&addr.into()).ok()?;
    sock.listen(64).ok()?;
    Some(sock.into())
}

/// Preuve que le service local tourne (et donc que cette instance est la seule).
pub struct Server;

/// Tente de prendre le port ; None s'il est déjà pris (autre instance, ou tiers).
pub fn start(port: u16, token: String, sink: Sink) -> Option<Server> {
    let listener = exclusive_listener(port)?;
    let token = Arc::new(token);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (token, sink) = (token.clone(), sink.clone());
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                if let Err(e) = handle(stream, &token, &sink) {
                    log_error(&format!("service local : {e}"));
                }
            });
        }
    });
    Some(Server)
}

struct Req {
    method: String,
    path: String,
    host: String,
    origin: String,
    body: Vec<u8>,
    too_big: bool,
}

fn read_request(s: &mut TcpStream) -> std::io::Result<Option<Req>> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 16384];
    let head_end = loop {
        let n = s.read(&mut tmp)?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i;
        }
        if buf.len() > 64 * 1024 {
            return Ok(None);
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split_whitespace();
    let method = first.next().unwrap_or("").to_string();
    let path = first.next().unwrap_or("").trim_end_matches('/').to_string();
    let (mut host, mut origin, mut len) = (String::new(), String::new(), 0usize);
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "host" => host = v.trim().to_string(),
                "origin" => origin = v.trim().to_string(),
                "content-length" => len = v.trim().parse().unwrap_or(0),
                _ => {}
            }
        }
    }
    if len > MAX_BODY {
        return Ok(Some(Req { method, path, host, origin, body: vec![], too_big: true }));
    }
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = s.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&tmp[..n]);
    }
    body.truncate(len);
    Ok(Some(Req { method, path, host, origin, body, too_big: false }))
}

fn respond(s: &mut TcpStream, code: u16, origin: &str, payload: Option<&Value>) -> std::io::Result<()> {
    let body = payload.map(|p| p.to_string()).unwrap_or_default();
    let reason = match code { 200 => "OK", 204 => "No Content", 400 => "Bad Request", 403 => "Forbidden", _ => "Not Found" };
    let mut head = format!("HTTP/1.1 {code} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    if payload.is_some() {
        head.push_str("Content-Type: application/json; charset=utf-8\r\n");
    }
    if origin.starts_with("chrome-extension://") {
        head.push_str(&format!("Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Headers: Content-Type\r\nAccess-Control-Allow-Methods: POST, OPTIONS\r\n"));
    }
    head.push_str("\r\n");
    s.write_all(head.as_bytes())?;
    s.write_all(body.as_bytes())?;
    s.flush()?;
    let _ = s.shutdown(Shutdown::Write);
    Ok(())
}

fn host_ok(host: &str) -> bool {
    let h = match host.rfind(':') {
        Some(i) if !host.ends_with(']') => &host[..i],
        _ => host,
    };
    matches!(h.trim_matches(|c| c == '[' || c == ']').to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "::1" | "")
}

fn handle(mut s: TcpStream, token: &str, sink: &Sink) -> std::io::Result<()> {
    let Some(req) = read_request(&mut s)? else { return Ok(()) };
    let o = req.origin.as_str();
    if req.method == "OPTIONS" {
        return respond(&mut s, 204, o, None);
    }
    if !host_ok(&req.host) {
        return respond(&mut s, 403, o, Some(&json!({"ok": false, "error": "hôte non autorisé"})));
    }
    if req.too_big || req.body.is_empty() || req.method != "POST" {
        return respond(&mut s, 400, o, Some(&json!({"ok": false, "error": "corps de requête invalide"})));
    }
    let Ok(payload) = serde_json::from_slice::<Value>(&req.body) else {
        return respond(&mut s, 400, o, Some(&json!({"ok": false, "error": "JSON invalide"})));
    };
    let given = payload.get("token").and_then(Value::as_str).unwrap_or("");
    if !eq_ct(given.as_bytes(), token.as_bytes()) {
        return respond(&mut s, 403, o, Some(&json!({"ok": false, "error": "jeton invalide"})));
    }
    match req.path.as_str() {
        "/ping" => {
            if let Some(ext) = payload.get("ext").filter(|e| e.is_object()) {
                sink(Incoming::Extension(ext.clone()));
            }
            respond(&mut s, 200, o, Some(&json!({"ok": true, "app": "Torrent Uploader", "version": env!("CARGO_PKG_VERSION"),
                                                  "extension": crate::extension::bundled_version()})))
        }
        "/show" => {
            let panel = payload.get("panel").and_then(Value::as_str).filter(|p| *p == "extension").map(str::to_string);
            sink(Incoming::Show(panel));
            respond(&mut s, 200, o, Some(&json!({"ok": true})))
        }
        "/add" => {
            let Some(items) = payload.get("items").and_then(Value::as_array).filter(|a| !a.is_empty()) else {
                return respond(&mut s, 400, o, Some(&json!({"ok": false, "error": "aucun élément"})));
            };
            let (mut accepted, mut errors) = (Vec::new(), Vec::new());
            for entry in items.iter().take(MAX_ITEMS) {
                match materialize(entry) {
                    Ok(v) => accepted.push(v),
                    Err(e) => errors.push(e),
                }
            }
            for n in MAX_ITEMS..items.len() {
                errors.push(format!("élément {} ignoré : {MAX_ITEMS} au plus par envoi", n + 1));
            }
            let count = accepted.len();
            if count > 0 {
                sink(Incoming::Items(accepted));
            }
            respond(&mut s, 200, o, Some(&json!({"ok": count > 0, "accepted": count, "errors": errors})))
        }
        _ => respond(&mut s, 404, o, Some(&json!({"ok": false, "error": "route inconnue"}))),
    }
}

// --------------------------------------------------------------------------- //
//  Client (second lancement, hôte natif)
// --------------------------------------------------------------------------- //

/// Requête sur la boucle locale avec délais bornés. Retourne (statut, corps JSON).
pub fn post_local(route: &str, payload: &Value, port: u16, timeout: Duration) -> std::io::Result<(u16, Option<Value>)> {
    let body = payload.to_string();
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut s = TcpStream::connect_timeout(&addr, timeout)?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    s.set_write_timeout(Some(Duration::from_secs(10)))?;
    write!(s, "POST {route} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
    let mut out = Vec::new();
    s.read_to_end(&mut out)?;
    let text = String::from_utf8_lossy(&out);
    let (head, content) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status: u16 = head.split_whitespace().nth(1).and_then(|c| c.parse().ok())
        .ok_or_else(|| std::io::Error::other("réponse HTTP illisible"))?;
    Ok((status, serde_json::from_str::<Value>(content).ok().filter(Value::is_object)))
}

/// Interroge l'instance ouverte ; None si personne ne répond dans le délai.
pub fn ask(route: &str, token: &str, port: u16, items: Option<&[Value]>, wait: Duration) -> Option<Value> {
    let extra = items.map(|i| json!({"items": i})).unwrap_or_else(|| json!({}));
    ask_with(route, token, port, extra, wait)
}

/// Comme `ask`, avec des champs supplémentaires dans la requête.
pub fn ask_with(route: &str, token: &str, port: u16, extra: Value, wait: Duration) -> Option<Value> {
    let mut payload = extra;
    if !payload.is_object() {
        payload = json!({});
    }
    payload["token"] = json!(token);
    let deadline = Instant::now() + wait;
    loop {
        match post_local(route, &payload, port, Duration::from_millis(600)) {
            Ok((status, body)) => {
                let Some(mut body) = body else {
                    return Some(json!({"ok": false, "status": status, "incompatible": true,
                                       "error": "un autre programme occupe le port de l'application"}));
                };
                body["status"] = json!(status);
                if status != 200 {
                    body["ok"] = json!(false);
                }
                return Some(body);
            }
            Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(150)),
            Err(_) => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn free_port() -> u16 {
        TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    #[test]
    fn service_complet() {
        crate::paths::test_sandbox();
        let port = free_port();
        let got = Arc::new(Mutex::new(Vec::<String>::new()));
        let g2 = got.clone();
        let sink: Sink = Arc::new(move |e| if let Incoming::Items(v) = e { g2.lock().unwrap().extend(v) });
        assert!(start(port, "t".repeat(32), sink.clone()).is_some());
        assert!(start(port, "t".repeat(32), sink).is_none(), "verrou d'instance unique");

        let tok = "t".repeat(32);
        let ok = ask("/ping", &tok, port, None, Duration::from_secs(2)).unwrap();
        assert_eq!(ok["status"], 200);
        assert_eq!(ask("/ping", "mauvais", port, None, Duration::from_secs(2)).unwrap()["status"], 403);

        let magnet = format!("magnet:?xt=urn:btih:{}&dn=X", "A".repeat(40));
        let r = ask("/add", &tok, port, Some(&[json!(magnet), json!("magnet:?xt=urn:btih:court"),
            json!({"name": "../../evil", "data_b64": base64::engine::general_purpose::STANDARD.encode(crate::torrent::tests::bencode_torrent("E", 5, 1))}),
            json!({"name": "x", "data_b64": "PGh0bWw+"})]), Duration::from_secs(2)).unwrap();
        assert_eq!((r["accepted"].as_u64(), r["errors"].as_array().unwrap().len()), (Some(2), 2), "{r}");
        let got = got.lock().unwrap();
        assert_eq!(got[0], magnet);
        let stored = Path::new(&got[1]);
        assert!(stored.is_file() && stored.parent().unwrap() == inbox_dir() && !got[1].contains(".."));

        // Host étranger
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let body = json!({"token": tok}).to_string();
        write!(s, "POST /ping HTTP/1.1\r\nHost: evil.example\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 403") && !out.contains("Access-Control"));
        assert!(ask("/ping", &tok, free_port(), None, Duration::from_millis(300)).is_none());
    }

    #[test]
    fn noms_assainis() {
        assert_eq!(safe_name("..\\..\\evil"), "evil.torrent");
        assert_eq!(safe_name("a/b/Mon Film (2024).torrent"), "Mon_Film_2024_.torrent");
        assert_eq!(safe_name(""), "recu.torrent");
    }
}
