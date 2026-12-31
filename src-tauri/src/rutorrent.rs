//! Client ruTorrent : ajout de torrents, lecture des étiquettes et des dossiers.
//!
//! Fiabilité :
//! * un seul appel à la fois vers la seedbox (rTorrent traite les requêtes une par une) ;
//! * nouvelles tentatives espacées sur les incidents passagers (5xx, délai, coupure) ;
//! * lecture des listes par XML-RPC direct, insensible au cache de ruTorrent qui se
//!   corrompt parfois (versions < 5.3.13), avec repli sur `mode=list` ;
//! * réparation du cache comme le ferait un navigateur (`php/getplugins.php`).

use md5::{Digest as _, Md5};
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::sync::Mutex as StdMutex;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::Mutex;

use crate::paths::log_error;
use crate::xmlrpc::{self, XmlRpcError, Xv};

const HTTPRPC: &str = "/plugins/httprpc/action.php";
const ADDTORRENT: &str = "/php/addtorrent.php";
const FIELD_NAME: usize = 4;
const FIELD_LABEL: usize = 14;
const FIELD_BASE_PATH: usize = 25;

static SEEDBOX_LOCK: Mutex<()> = Mutex::const_new(());
static RAW_UNSUPPORTED: OnceLock<StdMutex<HashSet<String>>> = OnceLock::new();

fn raw_unsupported() -> &'static StdMutex<HashSet<String>> {
    RAW_UNSUPPORTED.get_or_init(|| StdMutex::new(HashSet::new()))
}

#[derive(Debug, Clone, PartialEq)]
pub struct RtError {
    pub msg: String,
    /// Incident passager : un nouvel essai a de bonnes chances de réussir.
    pub transient: bool,
    pub status: Option<u16>,
    /// C'est le mode XML-RPC direct qui est refusé (et non l'accès à la seedbox).
    pub raw_unsupported: bool,
}

impl RtError {
    fn new(msg: impl Into<String>) -> Self {
        RtError { msg: msg.into(), transient: false, status: None, raw_unsupported: false }
    }
    fn transient(msg: impl Into<String>) -> Self {
        RtError { transient: true, ..RtError::new(msg) }
    }
    fn raw(msg: impl Into<String>) -> Self {
        RtError { raw_unsupported: true, ..RtError::new(msg) }
    }
}

impl std::fmt::Display for RtError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.msg)
    }
}

type R<T> = Result<T, RtError>;

pub struct Client {
    pub base_url: String,
    username: String,
    password: String,
    http: reqwest::Client,
    pub retry_delays: Vec<Duration>,
}

const FORM: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'~');

fn form(fields: &[(&str, &str)]) -> Vec<u8> {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", utf8_percent_encode(k, FORM), utf8_percent_encode(v, FORM)))
        .collect::<Vec<_>>()
        .join("&")
        .into_bytes()
}

pub fn normalize(url: &str) -> String {
    let mut url = url.trim().to_string();
    if url.is_empty() {
        return url;
    }
    if !url.to_ascii_lowercase().starts_with("http://") && !url.to_ascii_lowercase().starts_with("https://") {
        url = format!("https://{url}");
    }
    let mut url = url.trim_end_matches('/').to_string();
    for suffix in [ADDTORRENT, HTTPRPC, "/index.html"] {
        if url.to_ascii_lowercase().ends_with(suffix) {
            url.truncate(url.len() - suffix.len());
        }
    }
    url.trim_end_matches('/').to_string()
}

pub fn clean_html(raw: &str) -> String {
    let mut s = String::with_capacity(raw.len());
    let lower = raw.to_ascii_lowercase();
    let mut i = 0;
    while i < raw.len() {
        if lower[i..].starts_with("<script") || lower[i..].starts_with("<style") {
            let close = if lower[i..].starts_with("<script") { "</script>" } else { "</style>" };
            i = lower[i..].find(close).map(|j| i + j + close.len()).unwrap_or(raw.len());
            s.push(' ');
        } else if raw.as_bytes()[i] == b'<' {
            i = raw[i..].find('>').map(|j| i + j + 1).unwrap_or(raw.len());
            s.push(' ');
        } else {
            let ch = raw[i..].chars().next().unwrap();
            s.push(ch);
            i += ch.len_utf8();
        }
    }
    let s = s
        .replace("&nbsp;", " ").replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">")
        .replace("&quot;", "\"").replace("&#39;", "'").replace('\u{a0}', " ");
    let out = s.split_whitespace().collect::<Vec<_>>().join(" ");
    out.chars().take(400).collect()
}

fn md5_hex(s: &str) -> String {
    Md5::digest(s.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn auth_params(header: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = header.trim();
    while !rest.is_empty() {
        let Some(eq) = rest.find('=') else { break };
        let key = rest[..eq].trim().trim_start_matches(',').trim().to_ascii_lowercase();
        rest = &rest[eq + 1..];
        let value;
        if let Some(stripped) = rest.strip_prefix('"') {
            let end = stripped.find('"').unwrap_or(stripped.len());
            value = stripped[..end].to_string();
            rest = stripped.get(end + 1..).unwrap_or("");
        } else {
            let end = rest.find(',').unwrap_or(rest.len());
            value = rest[..end].trim().to_string();
            rest = &rest[end..];
        }
        rest = rest.trim_start_matches(',').trim_start();
        out.push((key, value));
    }
    out
}

impl Client {
    pub fn new(url: &str, username: &str, password: &str, verify_ssl: bool, timeout: u64) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("TorrentUploader/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(timeout.clamp(5, 600)))
            .connect_timeout(Duration::from_secs(15))
            .cookie_store(true)
            .tls_danger_accept_invalid_certs(!verify_ssl)
            .build()
            .expect("client HTTP");
        Client {
            base_url: normalize(url),
            username: username.trim().to_string(),
            password: password.to_string(),
            http,
            retry_delays: vec![Duration::from_millis(1000), Duration::from_millis(2500), Duration::from_millis(5000)],
        }
    }

    fn basic(&self) -> String {
        use base64::Engine;
        format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", self.username, self.password)))
    }

    fn digest(&self, challenge: &str, method: &str, url: &reqwest::Url) -> String {
        let p = auth_params(challenge.trim_start_matches(|c: char| c.is_ascii_alphabetic()).trim());
        let get = |k: &str| p.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()).unwrap_or_default();
        let (realm, nonce, opaque) = (get("realm"), get("nonce"), get("opaque"));
        let algorithm = get("algorithm");
        let qop = get("qop").split(',').map(str::trim).find(|q| *q == "auth").map(str::to_string);
        let uri = match url.query() {
            Some(q) => format!("{}?{q}", url.path()),
            None => url.path().to_string(),
        };
        let mut rnd = [0u8; 8];
        let _ = getrandom::fill(&mut rnd);
        let cnonce: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
        let nc = "00000001";
        let mut ha1 = md5_hex(&format!("{}:{realm}:{}", self.username, self.password));
        if algorithm.eq_ignore_ascii_case("MD5-sess") {
            ha1 = md5_hex(&format!("{ha1}:{nonce}:{cnonce}"));
        }
        let ha2 = md5_hex(&format!("{method}:{uri}"));
        let response = match &qop {
            Some(q) => md5_hex(&format!("{ha1}:{nonce}:{nc}:{cnonce}:{q}:{ha2}")),
            None => md5_hex(&format!("{ha1}:{nonce}:{ha2}")),
        };
        let mut h = format!(r#"Digest username="{}", realm="{realm}", nonce="{nonce}", uri="{uri}", response="{response}""#, self.username);
        if let Some(q) = qop {
            h.push_str(&format!(r#", qop={q}, nc={nc}, cnonce="{cnonce}""#));
        }
        if !opaque.is_empty() {
            h.push_str(&format!(r#", opaque="{opaque}""#));
        }
        if !algorithm.is_empty() {
            h.push_str(&format!(", algorithm={algorithm}"));
        }
        h
    }

    /// Requête vers la seedbox (POST si `body`, GET sinon). Un seul appel à la fois.
    pub async fn request(&self, endpoint: &str, body: Option<Vec<u8>>, content_type: &str) -> R<String> {
        if self.base_url.is_empty() {
            return Err(RtError::new("Aucune adresse de seedbox configurée."));
        }
        let url = reqwest::Url::parse(&format!("{}{endpoint}", self.base_url))
            .map_err(|e| RtError::new(format!("Adresse de la seedbox invalide ({e}). Vérifiez-la dans les paramètres.")))?;
        let _guard = SEEDBOX_LOCK.lock().await;
        let method = if body.is_some() { "POST" } else { "GET" };
        let mut auth = if self.username.is_empty() { None } else { Some(self.basic()) };
        for attempt in 0..2 {
            let mut req = if body.is_some() { self.http.post(url.clone()) } else { self.http.get(url.clone()) };
            req = req.header("Accept", "*/*");
            if !content_type.is_empty() {
                req = req.header("Content-Type", content_type);
            }
            if content_type == "text/xml" {
                req = req.header("Accept-Encoding", "identity");
            }
            if let Some(a) = &auth {
                req = req.header("Authorization", a);
            }
            if let Some(b) = &body {
                req = req.body(b.clone());
            }
            let resp = req.send().await.map_err(|e| self.map_send_error(e))?;
            let status = resp.status().as_u16();
            if status == 401 && attempt == 0 && !self.username.is_empty() {
                let challenge = resp.headers().get_all("www-authenticate").iter()
                    .filter_map(|v| v.to_str().ok())
                    .find(|v| v.trim_start().to_ascii_lowercase().starts_with("digest"))
                    .map(str::to_string);
                if let Some(ch) = challenge {
                    auth = Some(self.digest(&ch, method, &url));
                    continue;
                }
            }
            let text = resp.text().await.map_err(|e| RtError::transient(format!("Connexion interrompue par la seedbox ({e}).")))?;
            return match status {
                200..=299 => Ok(text),
                401 | 403 => Err(RtError { status: Some(status), ..RtError::new(format!(
                    "Authentification refusée (HTTP {status}). Vérifiez l'identifiant et le mot de passe.")) }),
                404 => Err(RtError { status: Some(404), ..RtError::new(format!(
                    "Page introuvable (HTTP 404) : {endpoint} — l'adresse de ruTorrent est probablement incorrecte.")) }),
                500..=599 => {
                    log_error(&format!("HTTP {status} sur {endpoint} : {}", clean_html(&text).chars().take(300).collect::<String>()));
                    Err(RtError { status: Some(status), ..RtError::transient(format!(
                        "erreur interne de la seedbox (HTTP {status}) — rTorrent est probablement occupé ou en train de redémarrer")) })
                }
                _ => Err(RtError { status: Some(status), ..RtError::new(format!("Erreur HTTP {status}. {}", clean_html(&text).chars().take(120).collect::<String>())) }),
            };
        }
        Err(RtError::new("Authentification refusée (HTTP 401). Vérifiez l'identifiant et le mot de passe."))
    }

    fn map_send_error(&self, e: reqwest::Error) -> RtError {
        let mut chain = e.to_string();
        let mut src: Option<&dyn std::error::Error> = std::error::Error::source(&e);
        while let Some(s) = src {
            chain.push_str(" | ");
            chain.push_str(&s.to_string());
            src = s.source();
        }
        let low = chain.to_ascii_lowercase();
        if low.contains("certificate") || low.contains("unknownissuer") || low.contains("invalidcertificate") {
            return RtError::new("Erreur SSL : certificat refusé — décochez « Vérifier le certificat SSL » si votre seedbox utilise un certificat auto-signé.");
        }
        if e.is_timeout() {
            return RtError::transient("Délai d'attente dépassé.");
        }
        if e.is_builder() {
            return RtError::new(format!("Adresse de la seedbox invalide ({e})."));
        }
        if e.is_connect() {
            return RtError::transient(format!("Connexion impossible : {}", chain.split(" | ").last().unwrap_or("")));
        }
        RtError::transient(format!("Connexion interrompue par la seedbox ({e})."))
    }

    // -- ajout ------------------------------------------------------------- //

    fn dest_fields<'a>(directory: &'a str, label: &'a str, start: bool) -> Vec<(&'static str, &'a str)> {
        let mut f = Vec::new();
        if !directory.trim().is_empty() {
            f.push(("dir_edit", directory.trim()));
        }
        if !label.trim().is_empty() {
            f.push(("label", label.trim()));
        }
        if !start {
            f.push(("torrents_start_stopped", "on"));
        }
        f
    }

    pub async fn add_torrent(&self, data: &[u8], filename: &str, directory: &str, label: &str, start: bool) -> R<()> {
        let mut rnd = [0u8; 12];
        let _ = getrandom::fill(&mut rnd);
        let boundary: String = format!("----TorrentUploader{}", rnd.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let mut body = Vec::new();
        for (k, v) in Self::dest_fields(directory, label, start) {
            body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").bytes());
        }
        let safe = filename.replace(['"', '\r', '\n'], "_");
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"torrent_file\"; filename=\"{safe}\"\r\nContent-Type: application/x-bittorrent\r\n\r\n").bytes());
        body.extend_from_slice(data);
        body.extend(format!("\r\n--{boundary}--\r\n").bytes());
        let raw = self.request(ADDTORRENT, Some(body), &format!("multipart/form-data; boundary={boundary}")).await?;
        check_add(&raw)
    }

    pub async fn add_url(&self, uri: &str, directory: &str, label: &str, start: bool) -> R<()> {
        let mut fields = vec![("url", uri)];
        fields.extend(Self::dest_fields(directory, label, start));
        let raw = self.request(ADDTORRENT, Some(form(&fields)), "application/x-www-form-urlencoded; charset=UTF-8").await?;
        check_add(&raw)
    }

    // -- XML-RPC direct ---------------------------------------------------- //

    pub async fn xmlrpc(&self, method: &str, params: &[&str]) -> R<Xv> {
        let raw = self.request(HTTPRPC, Some(xmlrpc::call(method, params).into_bytes()), "text/xml").await?;
        let text = raw.trim();
        if matches!(text, "false" | "\"\"" | "null" | "") {
            return Err(RtError::transient("rTorrent ne répond pas"));
        }
        if !(text.starts_with("<?xml") || text.starts_with("<methodResponse")) {
            if text.starts_with('<') {
                log_error(&format!("XML-RPC {method} : page HTML reçue : {}", clean_html(text)));
                return Err(RtError::transient("réponse illisible de la seedbox"));
            }
            return Err(RtError::raw("mode XML-RPC direct indisponible sur cette seedbox"));
        }
        xmlrpc::parse_response(text).map_err(|e| match e {
            XmlRpcError::Fault(m) => RtError::raw(format!("rTorrent a refusé {method} : {m}")),
            XmlRpcError::Malformed(m) => RtError::raw(format!("réponse XML-RPC illisible ({m})")),
        })
    }

    async fn with_retry<T, F, Fut>(&self, retry: bool, mut f: F) -> R<T>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = R<T>>,
    {
        let delays: Vec<Duration> = if retry { self.retry_delays.clone() } else { vec![] };
        let mut last = None;
        for d in std::iter::once(Duration::ZERO).chain(delays) {
            if !d.is_zero() {
                tokio::time::sleep(d).await;
            }
            match f().await {
                Ok(v) => return Ok(v),
                Err(e) if e.transient => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or_else(|| RtError::transient("échec")))
    }

    fn raw_ok(&self) -> bool {
        !raw_unsupported().lock().unwrap().contains(&self.base_url)
    }

    fn mark_raw_unsupported(&self, e: &RtError) {
        log_error(&format!("mode direct indisponible, repli sur mode=list : {}", e.msg));
        raw_unsupported().lock().unwrap().insert(self.base_url.clone());
    }

    async fn labels_dirs_raw(&self) -> R<(BTreeSet<String>, BTreeSet<String>, usize)> {
        let rows = self.xmlrpc("d.multicall2", &["", "main", "d.custom1=", "d.directory=", "d.name=", "d.is_multi_file="]).await?;
        let rows = rows.as_array().ok_or_else(|| RtError::raw("réponse XML-RPC inattendue"))?;
        let (mut labels, mut dirs) = (BTreeSet::new(), BTreeSet::new());
        for r in rows {
            let Some(r) = r.as_array().filter(|r| r.len() >= 4) else { continue };
            let label = percent_decode_str(&r[0].as_str()).decode_utf8_lossy().trim().to_string();
            if !label.is_empty() {
                labels.insert(label);
            }
            let d = dir_from(&r[1].as_str(), &r[2].as_str(), &r[3].as_str());
            if !d.is_empty() {
                dirs.insert(d);
            }
        }
        Ok((labels, dirs, rows.len()))
    }

    /// Dossier de téléchargement par défaut de rTorrent, en chemin absolu.
    pub async fn default_directory(&self, known: &BTreeSet<String>) -> Option<String> {
        let v = self.xmlrpc("directory.default", &[]).await.ok()?.as_str();
        let v = v.trim().trim_end_matches('/');
        if v.starts_with('/') {
            return Some(v.to_string());
        }
        let tail = v.strip_prefix('~')?;
        if !tail.starts_with('/') {
            return None;
        }
        known.iter().find_map(|d| {
            let probe = format!("{d}/");
            probe.find(&format!("{tail}/")).filter(|i| *i > 0).map(|i| format!("{}{tail}", &d[..i]))
        })
    }

    pub async fn rtorrent_alive(&self) -> bool {
        self.xmlrpc("system.client_version", &[]).await.is_ok()
    }

    /// Reconstruit le cache de ruTorrent comme le ferait un chargement de page.
    pub async fn repair_settings_cache(&self) -> bool {
        match self.request("/php/getplugins.php", None, "").await {
            Ok(_) => {
                log_error("cache ruTorrent reconstruit (php/getplugins.php)");
                true
            }
            Err(e) => {
                log_error(&format!("reconstruction du cache ruTorrent impossible : {e}"));
                false
            }
        }
    }

    // -- mode=list (repli) ------------------------------------------------- //

    async fn list_once(&self, extra: &[&str]) -> R<Vec<(String, Vec<Value>)>> {
        let mut fields = vec![("mode", "list")];
        fields.extend(extra.iter().map(|c| ("cmd", *c)));
        let raw = self.request(HTTPRPC, Some(form(&fields)), "application/x-www-form-urlencoded; charset=UTF-8").await?;
        let v: Value = serde_json::from_str(&raw).map_err(|_| {
            log_error(&format!("liste illisible : {}", clean_html(&raw)));
            RtError::transient("réponse illisible de la seedbox (maintenance en cours, ou plugin httprpc désactivé ?)")
        })?;
        let mut out = Vec::new();
        if let Some(t) = v.get("t").and_then(Value::as_object) {
            for (h, row) in t {
                if let Some(r) = row.as_array() {
                    out.push((h.to_ascii_uppercase(), r.clone()));
                }
            }
        }
        Ok(out)
    }

    async fn labels_dirs_list(&self) -> R<(BTreeSet<String>, BTreeSet<String>, usize)> {
        let rows = self.with_retry(true, || self.list_once(&["d.is_multi_file=", "d.directory="])).await?;
        let (mut labels, mut dirs) = (BTreeSet::new(), BTreeSet::new());
        let s = |v: &Value| unescape(v.as_str().unwrap_or(""));
        for (_, r) in &rows {
            if let Some(l) = r.get(FIELD_LABEL) {
                let l = percent_decode_str(&s(l)).decode_utf8_lossy().trim().to_string();
                if !l.is_empty() {
                    labels.insert(l);
                }
            }
            let n = r.len();
            let mut d = String::new();
            if n >= 2 {
                let multi = s(&r[n - 2]);
                if multi == "0" || multi == "1" {
                    d = dir_from(&s(&r[n - 1]), &r.get(FIELD_NAME).map(s).unwrap_or_default(), &multi);
                }
            }
            if d.is_empty() {
                if let Some(bp) = r.get(FIELD_BASE_PATH).map(s) {
                    let bp = bp.trim_end_matches('/');
                    if let Some(i) = bp.rfind('/') {
                        d = bp[..i].to_string();
                    }
                }
            }
            if !d.is_empty() {
                dirs.insert(d);
            }
        }
        Ok((labels, dirs, rows.len()))
    }

    /// Étiquettes et dossiers en usage sur la seedbox.
    pub async fn fetch_labels_and_dirs(&self) -> R<(Vec<String>, Vec<String>, usize)> {
        if self.raw_ok() {
            match self.with_retry(true, || self.labels_dirs_raw()).await {
                Ok((labels, mut dirs, count)) => {
                    if let Some(d) = self.default_directory(&dirs).await {
                        dirs.insert(d);
                    }
                    return Ok((sorted_ci(labels), sorted_ci(dirs), count));
                }
                Err(e) if e.raw_unsupported => self.mark_raw_unsupported(&e),
                Err(e) => return Err(e),
            }
        }
        let (labels, dirs, count) = self.labels_dirs_list().await?;
        Ok((sorted_ci(labels), sorted_ci(dirs), count))
    }

    /// Empreintes de tous les torrents présents (un seul champ par torrent).
    pub async fn known_hashes(&self, retry: bool) -> R<HashSet<String>> {
        if self.raw_ok() {
            let r = self.with_retry(retry, || async {
                let rows = self.xmlrpc("d.multicall2", &["", "main", "d.hash="]).await?;
                let rows = rows.as_array().ok_or_else(|| RtError::raw("réponse XML-RPC inattendue"))?;
                Ok(rows.iter().filter_map(|r| r.as_array().and_then(|a| a.first()).map(|h| h.as_str().to_ascii_uppercase())).collect())
            }).await;
            match r {
                Err(e) if e.raw_unsupported => self.mark_raw_unsupported(&e),
                other => return other,
            }
        }
        let rows = self.with_retry(retry, || self.list_once(&[])).await?;
        Ok(rows.into_iter().map(|(h, _)| h).collect())
    }

    pub async fn test_connection(&self) -> R<String> {
        let (l, d, n) = self.fetch_labels_and_dirs().await?;
        Ok(format!("Connexion réussie : {n} torrent(s), {} étiquette(s), {} dossier(s) détecté(s).", l.len(), d.len()))
    }
}

fn check_add(raw: &str) -> R<()> {
    let low = raw.to_ascii_lowercase();
    for marker in ["showerror", "addtorrentfailed", "bad torrent", "not a valid", "failed to add",
                   "torrent file is invalid", "no such file", "bad link", "invalid url"] {
        if low.contains(marker) {
            let txt = clean_html(raw);
            let friendly = if marker.contains("link") || marker.contains("url") {
                "lien refusé par la seedbox"
            } else {
                "la seedbox a refusé ce torrent (fichier invalide ou incomplet ?)"
            };
            // ruTorrent répond souvent par un script (« noty('addTorrentFailed') ») : rien de lisible
            let readable = !txt.is_empty() && txt.len() <= 200 && !txt.to_ascii_lowercase().contains(marker);
            return Err(RtError::new(if readable { txt } else { friendly.to_string() }));
        }
    }
    Ok(())
}

/// Retire l'échappement que ruTorrent ajoute aux valeurs de `mode=list`.
fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(n) = it.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Dossier à proposer à partir de d.directory (multi-fichiers : on remonte d'un cran).
pub fn dir_from(directory: &str, name: &str, multi: &str) -> String {
    let d = directory.trim_end_matches('/');
    if !d.starts_with('/') {
        return String::new();
    }
    if multi == "1" && !name.is_empty() {
        if let Some(parent) = d.strip_suffix(&format!("/{name}")) {
            return parent.to_string();
        }
    }
    d.to_string()
}

fn sorted_ci(set: BTreeSet<String>) -> Vec<String> {
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort_by_key(|s| s.to_lowercase());
    v
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex as M};

    pub type Handler = Arc<dyn Fn(&str, &str, &[u8]) -> (u16, String, String) + Send + Sync>;

    /// Faux serveur ruTorrent : (requête, en-têtes, corps) -> (statut, en-têtes, corps).
    pub fn fake(handler: Handler) -> (String, Arc<M<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}/rutorrent", l.local_addr().unwrap().port());
        let log = Arc::new(M::new(Vec::new()));
        let log2 = log.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (h, log) = (handler.clone(), log2.clone());
                std::thread::spawn(move || {
                    let mut s = s;
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 8192];
                    let (head, body) = loop {
                        let n = s.read(&mut tmp).unwrap_or(0);
                        if n == 0 { return; }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..i]).to_string();
                            let len = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            while buf.len() < i + 4 + len {
                                let n = s.read(&mut tmp).unwrap_or(0);
                                if n == 0 { break; }
                                buf.extend_from_slice(&tmp[..n]);
                            }
                            break (head, buf[i + 4..].to_vec());
                        }
                    };
                    let line = head.lines().next().unwrap_or("").to_string();
                    let kind = if body.starts_with(b"<?xml") {
                        let t = String::from_utf8_lossy(&body);
                        format!("raw:{}", t.split("<methodName>").nth(1).and_then(|x| x.split('<').next()).unwrap_or(""))
                    } else if line.contains("addtorrent") { "add".into() }
                    else if line.contains("getplugins") { "getplugins".into() }
                    else { "list".into() };
                    log.lock().unwrap().push(kind.clone());
                    let (st, hdrs, b) = h(&kind, &head, &body);
                    let _ = write!(s, "HTTP/1.1 {st} X\r\nContent-Length: {}\r\nConnection: close\r\n{hdrs}\r\n{b}", b.len());
                });
            }
        });
        (url, log)
    }

    pub fn xml(v: &str) -> String {
        format!("<?xml version='1.0'?><methodResponse><params><param><value>{v}</value></param></params></methodResponse>")
    }

    pub fn rows_xml() -> String {
        xml("<array><data>\
            <value><array><data><value><string>S%C3%A9ries</string></value><value><string>/home/u/dl/series/Show</string></value><value><string>Show</string></value><value><i8>1</i8></value></data></array></value>\
            <value><array><data><value><string>Films</string></value><value><string>/home/u/dl/films</string></value><value><string>f.mkv</string></value><value><i8>0</i8></value></data></array></value>\
            </data></array>")
    }

    fn client(url: &str) -> Client {
        let mut c = Client::new(url, "u", "p", true, 10);
        c.retry_delays = vec![Duration::from_millis(10); 3];
        c
    }

    #[tokio::test]
    async fn listes_en_mode_direct_avec_dossier_par_defaut() {
        let (url, log) = fake(Arc::new(|k, _, _| match k {
            "raw:d.multicall2" => (200, String::new(), rows_xml()),
            "raw:directory.default" => (200, String::new(), xml("<string>~/dl</string>")),
            _ => (500, String::new(), String::new()),
        }));
        let (labels, dirs, n) = client(&url).fetch_labels_and_dirs().await.unwrap();
        assert_eq!(labels, vec!["Films", "Séries"]);
        assert_eq!(dirs, vec!["/home/u/dl", "/home/u/dl/films", "/home/u/dl/series"]);
        assert_eq!(n, 2);
        assert!(!log.lock().unwrap().contains(&"list".to_string()));
    }

    #[tokio::test]
    async fn incident_passager_reessaye_puis_reussit() {
        let count = Arc::new(M::new(0));
        let c2 = count.clone();
        let (url, _) = fake(Arc::new(move |k, _, _| {
            if k == "raw:d.multicall2" {
                let mut n = c2.lock().unwrap();
                *n += 1;
                if *n <= 2 { return (500, String::new(), "<html>Seedbox</html>".into()); }
                return (200, String::new(), rows_xml());
            }
            (200, String::new(), xml("<string>/x</string>"))
        }));
        assert_eq!(client(&url).fetch_labels_and_dirs().await.unwrap().2, 2);
        assert_eq!(*count.lock().unwrap(), 3);
    }

    #[tokio::test]
    async fn erreur_500_persistante_lisible_et_passagere() {
        let (url, _) = fake(Arc::new(|_, _, _| (500, String::new(), "<html><title>Error 500 | Seedbox</title></html>".into())));
        let e = client(&url).fetch_labels_and_dirs().await.unwrap_err();
        assert!(e.transient && !e.msg.contains('<') && !e.msg.contains("Ultra"));
    }

    #[tokio::test]
    async fn repli_mode_list_si_mode_direct_absent() {
        let (url, log) = fake(Arc::new(|k, _, _| match k {
            "list" => (200, String::new(), r#"{"t":{"aa":["0","0","0","0","n","0","0","0","0","0","0","0","0","0","Films","0","0","0","0","0","0","0","0","0","0","/d/f/n","0","1","/d/f/n"]}}"#.into()),
            _ => (200, String::new(), r#"{"t":[]}"#.into()),
        }));
        let c = client(&url);
        let (labels, dirs, _) = c.fetch_labels_and_dirs().await.unwrap();
        assert_eq!((labels, dirs), (vec!["Films".to_string()], vec!["/d/f".to_string()]));
        assert!(log.lock().unwrap().contains(&"list".to_string()));
    }

    #[tokio::test]
    async fn authentification_digest() {
        let (url, _) = fake(Arc::new(|k, head, _| {
            if head.contains("Authorization: Digest") || head.contains("authorization: Digest") {
                assert!(head.contains("username=\"u\"") && head.contains("realm=\"seedbox\""));
                return (200, String::new(), if k.starts_with("raw") { xml("<string>0.9.8</string>") } else { String::new() });
            }
            (401, "WWW-Authenticate: Digest realm=\"seedbox\", nonce=\"n0\", qop=\"auth\"\r\n".into(), "non".into())
        }));
        assert!(client(&url).rtorrent_alive().await);
    }

    #[tokio::test]
    async fn ajout_multipart_et_erreur_rutorrent() {
        let (url, _) = fake(Arc::new(|_, head, body| {
            let b = String::from_utf8_lossy(body);
            assert!(head.to_lowercase().contains("multipart/form-data") && b.contains("name=\"dir_edit\"") && b.contains("/dl"));
            if b.contains("mauvais") {
                return (200, String::new(), "<script>theWebUI.showError('Bad torrent');</script>".into());
            }
            (200, String::new(), "ok".into())
        }));
        let c = client(&url);
        assert!(c.add_torrent(b"d4:infodee", "a.torrent", "/dl", "L", true).await.is_ok());
        assert!(!c.add_torrent(b"mauvais", "a.torrent", "/dl", "", true).await.unwrap_err().transient);
    }

    #[test]
    fn utilitaires() {
        assert_eq!(normalize("seedbox.net/rutorrent/php/addtorrent.php/"), "https://seedbox.net/rutorrent");
        assert_eq!(dir_from("/d/s/Show/", "Show", "1"), "/d/s");
        assert_eq!(dir_from("relatif", "x", "0"), "");
        assert_eq!(clean_html("<script>x</script><b>Erreur&nbsp;500</b>  &amp; fin"), "Erreur 500 & fin");
        assert_eq!(unescape(r#"a\"b\\c"#), r#"a"b\c"#);
    }
}
