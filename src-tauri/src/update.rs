//! Mises à jour depuis GitHub.
//!
//! La dernière publication du dépôt est consultée au démarrage, toutes les 12 heures
//! et à la demande. Pour installer :
//! 1. l'exécutable publié est téléchargé et sa somme SHA-256 comparée à celle que
//!    GitHub annonce (propriété `digest` de la pièce jointe, ou `SHA256SUMS.txt`) ;
//! 2. on vérifie qu'il démarre (`--version`) ;
//! 3. Windows interdit d'écraser un programme en cours, mais permet de le renommer :
//!    l'exécutable actuel devient `TorrentUploader.exe.old`, le nouveau prend sa place
//!    (même chemin : associations de fichiers et hôte du navigateur restent valables) ;
//! 4. le nouveau est lancé avec `--after-update=<pid>` : il attend la fin de l'ancien
//!    avant de prendre le verrou d'instance unique, puis efface l'ancienne copie.
//!
//! L'extension suit : l'exécutable embarque la sienne (voir `extension.rs`).

use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::engine::{Emit, Engine};
use crate::paths::{data_dir, exe_path, log_error, now_string};

pub const REPO: &str = "DanikumaSpinecho/torrentuploader";
const EXE_ASSET: &str = "TorrentUploader.exe";
const SUMS_ASSET: &str = "SHA256SUMS.txt";
/// Adresse de l'API des publications, remplaçable pour les tests (fausse publication locale).
pub const ENV_UPDATE_URL: &str = "TORRENT_UPLOADER_UPDATE_URL";
const CHECK_EVERY: Duration = Duration::from_secs(12 * 3600);
const MAX_EXE_BYTES: u64 = 200 * 1024 * 1024;

pub fn current() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn api_url() -> String {
    std::env::var(ENV_UPDATE_URL).ok().filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"))
}

pub fn download_dir() -> PathBuf {
    data_dir().join("mise-a-jour")
}

// --------------------------------------------------------------------------- //
//  Versions et publication
// --------------------------------------------------------------------------- //

/// « v3.0.2 », « 3.0 », « 3.1.0-beta » → (majeur, mineur, correctif).
pub fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let core = s.trim().trim_start_matches(['v', 'V']).split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let mut num = |required: bool| match parts.next() {
        Some(p) => p.parse::<u64>().ok(),
        None if !required => Some(0),
        None => None,
    };
    let v = (num(true)?, num(false)?, num(false)?);
    parts.next().is_none().then_some(v)
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    matches!((parse_version(remote), parse_version(local)), (Some(r), Some(l)) if r > l)
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub page: String,
    pub published: String,
    #[serde(skip)]
    pub exe_url: String,
    #[serde(skip)]
    pub exe_size: u64,
    /// SHA-256 annoncé par GitHub pour l'exécutable (hexadécimal minuscule).
    #[serde(skip)]
    pub digest: Option<String>,
    #[serde(skip)]
    pub sums_url: Option<String>,
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parse_release(v: &Value) -> Result<Release, String> {
    let tag = v["tag_name"].as_str().ok_or("publication sans numéro de version")?;
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    parse_version(&version).ok_or_else(|| format!("numéro de version illisible : {tag}"))?;
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let find = |name: &str| assets.iter().find(|a| a["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))).cloned();
    let exe = find(EXE_ASSET).ok_or("cette publication ne contient pas TorrentUploader.exe")?;
    Ok(Release {
        version,
        notes: v["body"].as_str().unwrap_or("").to_string(),
        page: v["html_url"].as_str().unwrap_or("").to_string(),
        published: v["published_at"].as_str().unwrap_or("").to_string(),
        exe_url: exe["browser_download_url"].as_str().ok_or("adresse de téléchargement absente")?.to_string(),
        exe_size: exe["size"].as_u64().unwrap_or(0),
        digest: exe["digest"].as_str().and_then(|d| d.strip_prefix("sha256:"))
            .map(str::to_ascii_lowercase).filter(|h| is_hex64(h)),
        sums_url: find(SUMS_ASSET).and_then(|a| a["browser_download_url"].as_str().map(str::to_string)),
    })
}

/// Somme d'un fichier dans un `SHA256SUMS.txt` (format de `sha256sum`).
pub fn sum_for(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let mut parts = l.split_whitespace();
        let (hash, file) = (parts.next()?, parts.next()?.trim_start_matches('*'));
        (file.eq_ignore_ascii_case(name) && is_hex64(hash)).then(|| hash.to_ascii_lowercase())
    })
}

// --------------------------------------------------------------------------- //
//  Réseau
// --------------------------------------------------------------------------- //

fn http() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("TorrentUploader/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| format!("client HTTP : {e}"))
}

fn net_error(e: &reqwest::Error) -> String {
    if e.is_timeout() { "délai dépassé".into() } else if e.is_connect() { "connexion impossible".into() } else { "erreur réseau".into() }
}

pub async fn fetch_latest() -> Result<Release, String> {
    let resp = http()?.get(api_url())
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .timeout(Duration::from_secs(20))
        .send().await
        .map_err(|e| format!("GitHub injoignable ({})", net_error(&e)))?;
    match resp.status().as_u16() {
        200 => {}
        404 => return Err("aucune version publiée pour l'instant".into()),
        403 | 429 => return Err("GitHub limite les requêtes : réessayez dans une heure".into()),
        s => return Err(format!("réponse inattendue de GitHub (HTTP {s})")),
    }
    let body = resp.bytes().await.map_err(|e| format!("réponse de GitHub incomplète ({})", net_error(&e)))?;
    let v: Value = serde_json::from_slice(&body).map_err(|_| "réponse de GitHub illisible".to_string())?;
    parse_release(&v)
}

async fn expected_sum(rel: &Release) -> Result<String, String> {
    if let Some(d) = &rel.digest {
        return Ok(d.clone());
    }
    let url = rel.sums_url.as_ref()
        .ok_or("cette publication n'indique pas de somme de contrôle : installez-la depuis la page GitHub")?;
    let text = http()?.get(url).timeout(Duration::from_secs(60)).send().await
        .map_err(|e| format!("somme de contrôle inaccessible ({})", net_error(&e)))?
        .bytes().await.map_err(|e| format!("somme de contrôle inaccessible ({})", net_error(&e)))?;
    sum_for(&String::from_utf8_lossy(&text), EXE_ASSET).ok_or_else(|| "somme de contrôle introuvable dans SHA256SUMS.txt".into())
}

/// Télécharge l'exécutable et vérifie son intégrité. `progress(reçu, total)`.
pub async fn download(rel: &Release, dir: &Path, progress: impl Fn(u64, u64)) -> Result<PathBuf, String> {
    let expected = expected_sum(rel).await?;
    fs::create_dir_all(dir).map_err(|e| format!("dossier de téléchargement : {e}"))?;
    let part = dir.join(format!("TorrentUploader-{}.exe.part", rel.version));
    let mut resp = http()?.get(&rel.exe_url).send().await
        .map_err(|e| format!("téléchargement impossible ({})", net_error(&e)))?;
    if !resp.status().is_success() {
        return Err(format!("téléchargement refusé (HTTP {})", resp.status().as_u16()));
    }
    let total = resp.content_length().filter(|n| *n > 0).unwrap_or(rel.exe_size);
    if total > MAX_EXE_BYTES {
        return Err("fichier anormalement volumineux : refusé".into());
    }
    let mut file = fs::File::create(&part).map_err(|e| format!("écriture impossible : {e}"))?;
    let mut hasher = Sha256::new();
    let mut got = 0u64;
    let result: Result<(), String> = async {
        while let Some(chunk) = resp.chunk().await.map_err(|e| format!("téléchargement interrompu ({})", net_error(&e)))? {
            got += chunk.len() as u64;
            if got > MAX_EXE_BYTES {
                return Err("fichier anormalement volumineux : refusé".into());
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(|e| format!("écriture impossible : {e}"))?;
            progress(got, total);
        }
        file.sync_all().map_err(|e| format!("écriture impossible : {e}"))
    }.await;
    drop(file);
    let fail = |msg: String| {
        let _ = fs::remove_file(&part);
        Err(msg)
    };
    if let Err(e) = result {
        return fail(e);
    }
    if rel.exe_size > 0 && got != rel.exe_size {
        return fail(format!("téléchargement incomplet ({got} octets sur {})", rel.exe_size));
    }
    let hash: String = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hash != expected {
        return fail("somme de contrôle incorrecte : fichier rejeté".into());
    }
    if fs::read(&part).ok().and_then(|b| b.get(..2).map(|m| m == b"MZ")) != Some(true) {
        return fail("le fichier reçu n'est pas un programme Windows".into());
    }
    let done = dir.join(format!("TorrentUploader-{}.exe", rel.version));
    let _ = fs::remove_file(&done);
    fs::rename(&part, &done).map_err(|e| format!("écriture impossible : {e}"))?;
    Ok(done)
}

// --------------------------------------------------------------------------- //
//  Remplacement de l'exécutable
// --------------------------------------------------------------------------- //

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Le programme téléchargé doit démarrer et se présenter comme Torrent Uploader.
pub fn verify_runs(exe: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--version").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("le nouveau programme ne démarre pas : {e}"))?;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut out = String::new();
                if let Some(mut so) = child.stdout.take() {
                    use std::io::Read;
                    let _ = so.read_to_string(&mut out);
                }
                return if status.success() && out.contains("Torrent Uploader") { Ok(()) } else {
                    Err("le nouveau programme ne répond pas comme prévu : mise à jour annulée".into())
                };
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                return Err("le nouveau programme ne répond pas : mise à jour annulée".into());
            }
        }
    }
}

fn sibling(exe: &Path, suffix: &str) -> PathBuf {
    exe.with_file_name(format!("{}{suffix}", exe.file_name().unwrap_or_default().to_string_lossy()))
}

/// Met `new_exe` à la place de `target` ; l'ancien devient `target.old`.
pub fn swap(new_exe: &Path, target: &Path) -> Result<(), String> {
    let staged = sibling(target, ".new");
    let old = sibling(target, ".old");
    let dir = target.parent().map(|d| d.display().to_string()).unwrap_or_default();
    fs::copy(new_exe, &staged).map_err(|e| format!("le dossier du programme ({dir}) n'accepte pas l'écriture : {e}"))?;
    let _ = fs::remove_file(&old);
    if let Err(e) = fs::rename(target, &old) {
        let _ = fs::remove_file(&staged);
        return Err(format!("remplacement impossible : {e}"));
    }
    if let Err(e) = fs::rename(&staged, target) {
        let _ = fs::rename(&old, target); // l'ancien reprend sa place
        let _ = fs::remove_file(&staged);
        return Err(format!("remplacement impossible : {e}"));
    }
    Ok(())
}

/// Annule `swap` (le nouveau programme n'a pas pu être lancé).
fn unswap(target: &Path) {
    let old = sibling(target, ".old");
    if old.is_file() {
        let _ = fs::remove_file(target);
        let _ = fs::rename(&old, target);
    }
}

fn relaunch(exe: &Path) -> Result<(), String> {
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(format!("--after-update={}", std::process::id()))
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008 | 0x0000_0200; // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        const BREAKAWAY: u32 = 0x0100_0000; // CREATE_BREAKAWAY_FROM_JOB
        if cmd.creation_flags(DETACHED | BREAKAWAY).spawn().is_ok() {
            return Ok(());
        }
        cmd.creation_flags(DETACHED);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("redémarrage impossible : {e}"))
}

pub fn install_and_relaunch(new_exe: &Path) -> Result<(), String> {
    verify_runs(new_exe)?;
    let target = exe_path();
    swap(new_exe, &target)?;
    if let Err(e) = relaunch(&target) {
        unswap(&target);
        return Err(e);
    }
    Ok(())
}

/// Lancé avec `--after-update=<pid>` : attendre la fin de l'ancienne instance.
pub fn wait_for_exit(pid: u32, timeout: Duration) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, timeout.as_millis().min(u32::MAX as u128) as u32);
            CloseHandle(h);
        }
    }
    #[cfg(not(windows))]
    let _ = (pid, timeout);
}

/// Restes d'une mise à jour : ancienne copie du programme, téléchargements.
pub fn cleanup() {
    let exe = exe_path();
    for suffix in [".old", ".new"] {
        let p = sibling(&exe, suffix);
        for _ in 0..20 {
            if !p.exists() || fs::remove_file(&p).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    let _ = fs::remove_dir_all(download_dir());
}

// --------------------------------------------------------------------------- //
//  État présenté à l'interface
// --------------------------------------------------------------------------- //

#[derive(Default)]
struct State {
    /// idle · checking · uptodate · available · downloading · installing
    phase: &'static str,
    latest: Option<Release>,
    progress: (u64, u64),
    error: String,
    checked: String,
    /// Dernière extension qui s'est signalée : {version, managed, at}.
    seen: Option<Value>,
}

pub type Quit = Arc<dyn Fn() + Send + Sync>;

pub struct Updater {
    st: Mutex<State>,
    emit: Emit,
    quit: Quit,
    engine: Arc<Engine>,
    last_progress: Mutex<Option<Instant>>,
}

impl Updater {
    pub fn new(engine: Arc<Engine>, emit: Emit, quit: Quit) -> Arc<Updater> {
        Arc::new(Updater { st: Mutex::new(State { phase: "idle", ..Default::default() }), emit, quit, engine, last_progress: Mutex::new(None) })
    }

    pub fn snapshot(&self) -> Value {
        let st = self.st.lock().unwrap();
        let available = st.latest.as_ref().is_some_and(|r| is_newer(&r.version, current()));
        json!({
            "phase": st.phase,
            "current": current(),
            "latest": st.latest,
            "available": available,
            "progress": [st.progress.0, st.progress.1],
            "error": st.error,
            "checked": st.checked,
            "auto": self.engine.config().update_check,
            "ext": {
                "dir": crate::extension::dir().to_string_lossy(),
                "bundled": crate::extension::bundled_version(),
                "seen": st.seen,
            },
        })
    }

    fn set(&self, f: impl FnOnce(&mut State)) {
        f(&mut self.st.lock().unwrap());
        (self.emit)("update", self.snapshot());
    }

    /// Recherche une nouvelle version. `manual` : l'utilisateur l'a demandée.
    pub fn check(self: &Arc<Self>, manual: bool) {
        {
            let mut st = self.st.lock().unwrap();
            if matches!(st.phase, "checking" | "downloading" | "installing") {
                return;
            }
            st.phase = "checking";
            st.error.clear();
        }
        (self.emit)("update", self.snapshot());
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let r = fetch_latest().await;
            let available = r.as_ref().is_ok_and(|rel| is_newer(&rel.version, current()));
            let newly = available && {
                let st = me.st.lock().unwrap();
                st.latest.as_ref().map(|l| l.version.clone()) != r.as_ref().ok().map(|rel| rel.version.clone())
            };
            me.set(|st| {
                st.checked = now_string();
                match &r {
                    Ok(rel) => {
                        st.phase = if available { "available" } else { "uptodate" };
                        st.latest = Some(rel.clone());
                    }
                    Err(e) => {
                        st.phase = if st.latest.as_ref().is_some_and(|l| is_newer(&l.version, current())) { "available" } else { "idle" };
                        st.error = e.clone();
                    }
                }
            });
            match r {
                Ok(rel) if newly => me.engine.toast("info", format!("Torrent Uploader {} est disponible : cliquez sur « Mise à jour » en haut de la fenêtre.", rel.version)),
                Err(e) if manual => me.engine.toast("warn", format!("Recherche de mise à jour impossible : {e}.")),
                Err(e) => log_error(&format!("recherche de mise à jour : {e}")),
                _ => {}
            }
        });
    }

    /// Recherches automatiques : peu après le démarrage, puis toutes les 12 heures.
    pub fn start_schedule(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(6));
            loop {
                if me.engine.config().update_check {
                    me.check(false);
                }
                std::thread::sleep(CHECK_EVERY);
            }
        });
    }

    fn progress(&self, got: u64, total: u64) {
        let mut last = self.last_progress.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < Duration::from_millis(120)) && got < total {
            return;
        }
        *last = Some(Instant::now());
        drop(last);
        self.set(|st| st.progress = (got, total));
    }

    /// Télécharge, vérifie, remplace et redémarre.
    pub fn install(self: &Arc<Self>) -> Result<(), String> {
        if self.engine.is_busy() {
            return Err("Un envoi est en cours : relancez la mise à jour quand il sera terminé.".into());
        }
        let rel = {
            let mut st = self.st.lock().unwrap();
            if matches!(st.phase, "downloading" | "installing") {
                return Err("La mise à jour est déjà en cours.".into());
            }
            let rel = st.latest.clone().filter(|r| is_newer(&r.version, current()))
                .ok_or("Aucune nouvelle version à installer.")?;
            st.phase = "downloading";
            st.progress = (0, rel.exe_size);
            st.error.clear();
            rel
        };
        (self.emit)("update", self.snapshot());
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let r = async {
                let file = download(&rel, &download_dir(), |got, total| me.progress(got, total)).await?;
                me.set(|st| st.phase = "installing");
                tauri::async_runtime::spawn_blocking(move || install_and_relaunch(&file)).await
                    .map_err(|e| format!("installation interrompue : {e}"))?
            }.await;
            match r {
                Ok(()) => (me.quit)(),
                Err(e) => {
                    log_error(&format!("mise à jour vers {} : {e}", rel.version));
                    me.set(|st| {
                        st.phase = "available";
                        st.error = e;
                    });
                }
            }
        });
        Ok(())
    }

    /// L'extension s'est signalée (via l'hôte natif ou la connexion manuelle).
    pub fn extension_seen(&self, ext: &Value) {
        let version = ext["version"].as_str().unwrap_or("").chars().take(20).collect::<String>();
        if version.is_empty() {
            return;
        }
        let managed = ext["managed"].as_bool().unwrap_or(false);
        self.set(|st| st.seen = Some(json!({"version": version, "managed": managed, "at": now_string()})));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse_version("v3.0.2"), Some((3, 0, 2)));
        assert_eq!(parse_version("3.1"), Some((3, 1, 0)));
        assert_eq!(parse_version("3.1.0-beta.2"), Some((3, 1, 0)));
        assert_eq!(parse_version("3.x"), None);
        assert_eq!(parse_version("1.2.3.4"), None);
        assert!(is_newer("v3.0.10", "3.0.9") && !is_newer("3.0.1", "3.0.1") && !is_newer("2.9.9", "3.0.0"));
        assert!(!is_newer("n'importe quoi", "3.0.0"));
    }

    #[test]
    fn publication_github() {
        let h = "ab".repeat(32);
        let v = json!({"tag_name": "v3.0.2", "body": "notes", "html_url": "https://github.com/x/y/releases/tag/v3.0.2",
            "assets": [{"name": "TorrentUploader.exe", "size": 42, "digest": format!("sha256:{}", h.to_uppercase()),
                        "browser_download_url": "https://github.com/x/y/releases/download/v3.0.2/TorrentUploader.exe"},
                       {"name": "SHA256SUMS.txt", "browser_download_url": "https://e/s"}]});
        let r = parse_release(&v).unwrap();
        assert_eq!((r.version.as_str(), r.exe_size, r.digest.as_deref()), ("3.0.2", 42, Some(h.as_str())));
        assert_eq!(r.sums_url.as_deref(), Some("https://e/s"));
        assert!(parse_release(&json!({"tag_name": "v3.0.2", "assets": []})).is_err());
        let sums = format!("{h}  TorrentUploader-Extension-3.0.2.zip\n{}  *TorrentUploader.exe\n", "cd".repeat(32));
        assert_eq!(sum_for(&sums, "TorrentUploader.exe"), Some("cd".repeat(32)));
        assert_eq!(sum_for("zz  TorrentUploader.exe", "TorrentUploader.exe"), None);
    }

    #[test]
    fn remplacement_du_programme() {
        let d = std::env::temp_dir().join(format!("tu-swap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let (target, new) = (d.join("TorrentUploader.exe"), d.join("neuf.exe"));
        fs::write(&target, "ancien").unwrap();
        fs::write(&new, "nouveau").unwrap();
        swap(&new, &target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "nouveau");
        assert_eq!(fs::read_to_string(sibling(&target, ".old")).unwrap(), "ancien");
        unswap(&target);
        assert_eq!(fs::read_to_string(&target).unwrap(), "ancien");
        assert!(swap(&d.join("absent.exe"), &target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "ancien", "échec sans dégât");
        let _ = fs::remove_dir_all(&d);
    }
}
