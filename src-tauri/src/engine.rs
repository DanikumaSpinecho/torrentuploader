//! Moteur : file d'attente, envois, listes de la seedbox, dossier surveillé.
//!
//! Indépendant de l'interface : il publie son état par un émetteur (`state`, `toast`).
//! Fiabilité :
//! * la file est enregistrée sur disque à chaque changement, avec une copie de chaque
//!   .torrent : rien n'est perdu si l'application se ferme ou si l'original disparaît ;
//! * un incident passager remet l'élément en « nouvel essai » automatique (10 s, 30 s,
//!   90 s) au lieu de l'abandonner ;
//! * les ajouts sont confirmés en une seule interrogation groupée de la seedbox.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::config::{self, Config};
use crate::paths::{inbox_dir, log_error, now_string, queue_path};
use crate::rutorrent::{Client, RtError};
use crate::torrent::{parse_magnet, parse_torrent, MAX_TORRENT_BYTES};

const AUTO_RETRY: [u64; 3] = [10, 30, 90];
const REFRESH_RETRY: [u64; 5] = [15, 30, 60, 120, 300];
const CONFIRM_BUDGET: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Magnet,
    Url,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum St {
    Pending,
    Sending,
    Checking,
    Ok,
    Sent,
    Retry,
    Error,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    pub size: u64,
    pub files: u32,
    pub infohash: String,
    /// Copie du .torrent dans le dossier « recus » (fichiers seulement).
    pub path: Option<String>,
    pub uri: Option<String>,
    pub status: St,
    pub message: String,
    pub attempts: u32,
    #[serde(default)]
    pub repaired: bool,
}

#[derive(Serialize, Clone, Default)]
pub struct Link {
    pub level: String, // idle | busy | ok | warn | error
    pub text: String,
}

#[derive(Default)]
struct State {
    cfg: Config,
    items: Vec<Item>,
    next_id: u64,
    busy: bool,
    refreshing: bool,
    /// Envoi demandé pendant un envoi en cours ; Some(true) si demandé par l'utilisateur.
    send_again: Option<bool>,
    link: Link,
    progress: (usize, usize),
}

pub type Emit = Arc<dyn Fn(&str, Value) + Send + Sync>;
pub type Show = Arc<dyn Fn() + Send + Sync>;

pub struct Engine {
    st: Mutex<State>,
    emit: Emit,
    show: Show,
    refresh_gen: AtomicU64,
    retry_gen: AtomicU64,
    watch_gen: Arc<AtomicU64>,
}

#[derive(Debug, Default, Serialize)]
pub struct AddReport {
    pub added: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

fn spawn<F: std::future::Future<Output = ()> + Send + 'static>(f: F) {
    tauri::async_runtime::spawn(f);
}

impl Engine {
    pub fn new(emit: Emit, show: Show) -> Arc<Engine> {
        let cfg = config::load();
        let mut items: Vec<Item> = fs::read(queue_path()).ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        // un envoi interrompu par la fermeture repart de zéro
        for it in &mut items {
            if matches!(it.status, St::Sending | St::Checking | St::Retry) {
                it.status = St::Pending;
                it.message.clear();
            }
        }
        items.retain(|it| it.kind != Kind::File || it.path.as_deref().is_some_and(|p| Path::new(p).is_file()));
        let next_id = items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        let keep: Vec<PathBuf> = items.iter().filter_map(|i| i.path.as_ref().map(PathBuf::from)).collect();
        crate::paths::purge_inbox(&keep);
        let link = if cfg.url.is_empty() { Link { level: "idle".into(), text: "non configurée".into() } } else { Link::default() };
        Arc::new(Engine {
            st: Mutex::new(State { cfg, items, next_id, link, ..Default::default() }),
            emit,
            show,
            refresh_gen: AtomicU64::new(0),
            retry_gen: AtomicU64::new(0),
            watch_gen: Arc::new(AtomicU64::new(0)),
        })
    }

    // -- état --------------------------------------------------------------- //

    pub fn snapshot(&self) -> Value {
        let st = self.st.lock().unwrap();
        let c = &st.cfg;
        let mut dirs = c.favorite_dirs.clone();
        dirs.extend(c.cache_dirs.iter().filter(|d| !c.favorite_dirs.contains(d)).cloned());
        let mut labels = c.favorite_labels.clone();
        labels.extend(c.cache_labels.iter().filter(|d| !c.favorite_labels.contains(d)).cloned());
        json!({
            "items": st.items,
            "busy": st.busy,
            "refreshing": st.refreshing,
            "progress": [st.progress.0, st.progress.1],
            "link": st.link,
            "host": host_of(&c.url),
            "dirs": dirs, "labels": labels,
            "favoriteDirs": c.favorite_dirs, "favoriteLabels": c.favorite_labels,
            "cacheTime": c.cache_time,
            "dest": {"dir": c.last_dir, "label": c.last_label, "start": c.start_torrents, "clear": c.clear_after_upload},
            "configured": !c.url.is_empty(),
            "watch": {"enabled": c.watch_downloads, "folder": watch_folder(c), "autoSend": c.watch_auto_send},
            "theme": c.theme,
        })
    }

    fn changed(&self) {
        {
            let st = self.st.lock().unwrap();
            if let Ok(text) = serde_json::to_vec(&st.items) {
                let tmp = queue_path().with_extension("json.tmp");
                if fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, queue_path())).is_err() {
                    log_error("enregistrement de la file d'attente impossible");
                }
            }
        }
        (self.emit)("state", self.snapshot());
    }

    pub fn toast(&self, level: &str, text: impl Into<String>) {
        (self.emit)("toast", json!({"level": level, "text": text.into()}));
    }

    pub fn config(&self) -> Config {
        self.st.lock().unwrap().cfg.clone()
    }

    /// Un envoi est en cours (la mise à jour attend qu'il se termine).
    pub fn is_busy(&self) -> bool {
        self.st.lock().unwrap().busy
    }

    fn client(&self) -> Client {
        let c = self.config();
        Client::new(&c.url, &c.username, &c.password, c.verify_ssl, c.timeout)
    }

    fn set_item(&self, id: u64, f: impl FnOnce(&mut Item)) {
        {
            let mut st = self.st.lock().unwrap();
            if let Some(it) = st.items.iter_mut().find(|i| i.id == id) {
                f(it);
            }
        }
        self.changed();
    }

    // -- ajout ------------------------------------------------------------- //

    /// Point d'entrée unique : chemins, dossiers, liens magnet et adresses mélangés.
    pub fn add_entries(&self, entries: &[String]) -> AddReport {
        let mut rep = AddReport::default();
        for raw in entries {
            let text = raw.trim().trim_matches('"');
            if text.is_empty() {
                continue;
            }
            let low = text.to_ascii_lowercase();
            if low.starts_with("magnet:") {
                match parse_magnet(text) {
                    Ok(info) => self.push(Kind::Magnet, info, None, Some(text.to_string()), &mut rep),
                    Err(e) => rep.errors.push(format!("lien magnet ignoré : {e}")),
                }
            } else if low.starts_with("http://") || low.starts_with("https://") {
                let name = percent_encoding::percent_decode_str(text.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or(""))
                    .decode_utf8_lossy().into_owned();
                let info = crate::torrent::TorrentInfo {
                    name: if name.is_empty() { text.chars().take(60).collect() } else { name },
                    size: 0, files: 0, infohash: String::new(),
                };
                self.push(Kind::Url, info, None, Some(text.to_string()), &mut rep);
            } else {
                let p = PathBuf::from(text);
                if p.is_dir() {
                    let mut found: Vec<PathBuf> = fs::read_dir(&p).map(|d| d.flatten().map(|e| e.path())
                        .filter(|f| is_torrent_path(f)).collect()).unwrap_or_default();
                    found.sort();
                    for f in found {
                        self.add_file(&f, &mut rep);
                    }
                } else {
                    self.add_file(&p, &mut rep);
                }
            }
        }
        if rep.added > 0 {
            self.changed();
        }
        rep
    }

    fn add_file(&self, p: &Path, rep: &mut AddReport) {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !is_torrent_path(p) {
            return;
        }
        let data = match fs::metadata(p) {
            Ok(m) if m.len() as usize > MAX_TORRENT_BYTES => return rep.errors.push(format!("{name} : fichier trop volumineux")),
            Ok(_) => fs::read(p),
            Err(_) => return rep.errors.push(format!("{name} : introuvable")),
        };
        let data = match data {
            Ok(d) => d,
            Err(e) => return rep.errors.push(format!("{name} : {e}")),
        };
        let info = match parse_torrent(&data) {
            Ok(i) => i,
            Err(e) => return rep.errors.push(format!("{name} : {e}")),
        };
        // copie dans « recus » : la file survit à la suppression de l'original
        let inbox = inbox_dir();
        let path = if p.parent().is_some_and(|d| same_dir(d, &inbox)) {
            p.to_path_buf()
        } else {
            let dest = inbox.join(format!("{}.torrent", info.infohash));
            if let Err(e) = fs::write(&dest, &data) {
                return rep.errors.push(format!("{name} : copie impossible ({e})"));
            }
            dest
        };
        self.push(Kind::File, info, Some(path.to_string_lossy().into_owned()), None, rep);
    }

    fn push(&self, kind: Kind, info: crate::torrent::TorrentInfo, path: Option<String>, uri: Option<String>, rep: &mut AddReport) {
        let mut st = self.st.lock().unwrap();
        let dup = st.items.iter().any(|it| {
            (!info.infohash.is_empty() && it.infohash == info.infohash) || (uri.is_some() && it.uri == uri)
        });
        if dup {
            rep.skipped += 1;
            return;
        }
        let id = st.next_id;
        st.next_id += 1;
        st.items.push(Item {
            id, kind, name: info.name, size: info.size, files: info.files, infohash: info.infohash,
            path, uri, status: St::Pending, message: String::new(), attempts: 0, repaired: false,
        });
        rep.added += 1;
    }

    pub fn remove(&self, ids: &[u64]) {
        let removed: Vec<Item> = {
            let mut st = self.st.lock().unwrap();
            let (gone, keep): (Vec<Item>, Vec<Item>) = std::mem::take(&mut st.items).into_iter()
                .partition(|i| ids.contains(&i.id) && i.status != St::Sending && i.status != St::Checking);
            st.items = keep;
            gone
        };
        discard_copies(&removed);
        self.changed();
    }

    pub fn clear(&self, only_done: bool) {
        let removed: Vec<Item> = {
            let mut st = self.st.lock().unwrap();
            let (gone, keep): (Vec<Item>, Vec<Item>) = std::mem::take(&mut st.items).into_iter().partition(|i| {
                let active = matches!(i.status, St::Sending | St::Checking);
                !active && (!only_done || matches!(i.status, St::Ok | St::Sent))
            });
            st.items = keep;
            gone
        };
        discard_copies(&removed);
        self.changed();
    }

    /// Éléments venus d'une autre instance, de l'extension ou du dossier surveillé.
    pub fn receive_external(self: &Arc<Self>, entries: Vec<String>) {
        let rep = self.add_entries(&entries);
        (self.show)();
        if rep.added > 0 {
            self.toast("ok", format!("{} élément(s) reçu(s)", rep.added));
            if self.config().watch_auto_send {
                self.clone().send_all(false);
            }
        } else if let Some(e) = rep.errors.first() {
            self.toast("warn", e.clone());
        }
    }

    // -- réglages ----------------------------------------------------------- //

    pub fn update_config(&self, f: impl FnOnce(&mut Config)) {
        {
            let mut st = self.st.lock().unwrap();
            let before_url = st.cfg.url.clone();
            f(&mut st.cfg);
            if st.cfg.url != before_url {
                st.cfg.cache_dirs.clear();
                st.cfg.cache_labels.clear();
                st.cfg.cache_time.clear();
                st.link = if st.cfg.url.is_empty() { Link { level: "idle".into(), text: "non configurée".into() } } else { Link::default() };
            }
            config::save(&st.cfg);
        }
        self.changed();
    }

    pub fn toggle_favorite(&self, dir: bool, value: &str) -> bool {
        let value = value.trim().to_string();
        if value.is_empty() {
            return false;
        }
        let mut on = false;
        self.update_config(|c| {
            let list = if dir { &mut c.favorite_dirs } else { &mut c.favorite_labels };
            if let Some(i) = list.iter().position(|v| *v == value) {
                list.remove(i);
            } else {
                list.insert(0, value.clone());
                on = true;
            }
        });
        on
    }

    // -- listes de la seedbox ----------------------------------------------- //

    pub fn refresh(self: &Arc<Self>, manual: bool) {
        {
            let mut st = self.st.lock().unwrap();
            if st.cfg.url.is_empty() || st.refreshing {
                return;
            }
            st.refreshing = true;
            st.link = Link { level: "busy".into(), text: "connexion…".into() };
        }
        if manual {
            self.refresh_gen.fetch_add(1, Ordering::SeqCst);
        }
        self.changed();
        let me = self.clone();
        spawn(async move { me.refresh_task(0).await });
    }

    async fn refresh_task(self: Arc<Self>, attempt: usize) {
        let gen = self.refresh_gen.load(Ordering::SeqCst);
        let res = self.client().fetch_labels_and_dirs().await;
        let mut retry_in = None;
        {
            let mut st = self.st.lock().unwrap();
            st.refreshing = false;
            match res {
                Ok((labels, dirs, count)) => {
                    st.link = Link { level: "ok".into(), text: "connectée".into() };
                    let have = !st.cfg.cache_dirs.is_empty() || !st.cfg.cache_labels.is_empty();
                    // rTorrent qui redémarre liste 0 torrent : on garde les listes connues
                    if count > 0 || !have {
                        st.cfg.cache_labels = labels;
                        st.cfg.cache_dirs = dirs;
                        st.cfg.cache_time = now_string();
                        config::save(&st.cfg);
                    }
                }
                Err(e) => {
                    st.link = if e.transient {
                        Link { level: "warn".into(), text: "ne répond pas".into() }
                    } else {
                        Link { level: "error".into(), text: first_upper(&e.msg) }
                    };
                    if e.transient && attempt < REFRESH_RETRY.len() {
                        retry_in = Some(REFRESH_RETRY[attempt]);
                    }
                }
            }
        }
        self.changed();
        if let Some(secs) = retry_in {
            tokio::time::sleep(Duration::from_secs(secs)).await;
            if self.refresh_gen.load(Ordering::SeqCst) == gen {
                {
                    let mut st = self.st.lock().unwrap();
                    if st.refreshing {
                        return;
                    }
                    st.refreshing = true;
                    st.link = Link { level: "busy".into(), text: "nouvel essai…".into() };
                }
                self.changed();
                Box::pin(self.refresh_task(attempt + 1)).await;
            }
        }
    }

    // -- envoi --------------------------------------------------------------- //

    /// `manual` : demandé par l'utilisateur, qui renvoie aussi les échecs définitifs ;
    /// sinon (nouvel essai automatique, envoi automatique) seuls les éléments en attente
    /// ou en nouvel essai partent.
    pub fn send_all(self: Arc<Self>, manual: bool) {
        let ids: Vec<u64> = {
            let mut st = self.st.lock().unwrap();
            if st.cfg.url.is_empty() {
                drop(st);
                self.toast("warn", "Configurez d'abord l'accès à votre seedbox.");
                return;
            }
            if st.busy {
                st.send_again = Some(manual || st.send_again == Some(true));
                return;
            }
            let ids: Vec<u64> = st.items.iter()
                .filter(|i| matches!(i.status, St::Pending | St::Retry) || (manual && i.status == St::Error))
                .map(|i| i.id).collect();
            if ids.is_empty() {
                return;
            }
            st.busy = true;
            st.send_again = None;
            st.progress = (0, ids.len());
            for it in st.items.iter_mut().filter(|i| ids.contains(&i.id)) {
                it.status = St::Pending;
                it.message.clear();
            }
            ids
        };
        self.retry_gen.fetch_add(1, Ordering::SeqCst);
        self.changed();
        spawn(async move { self.send_task(ids).await });
    }

    async fn send_task(self: Arc<Self>, ids: Vec<u64>) {
        let client = self.client();
        let cfg = self.config();
        let (dir, label, start) = (cfg.last_dir.clone(), cfg.last_label.clone(), cfg.start_torrents);
        let mut to_confirm: Vec<u64> = Vec::new();
        let total = ids.len();

        for (n, id) in ids.iter().enumerate() {
            let Some(item) = self.st.lock().unwrap().items.iter().find(|i| i.id == *id).cloned() else { continue };
            self.set_item(*id, |it| { it.status = St::Sending; it.message.clear(); });
            match self.send_one(&client, &item, &dir, &label, start).await {
                Ok(landed) => {
                    self.set_item(*id, |it| {
                        it.status = if landed { St::Ok } else { St::Checking };
                        it.message = if landed { "confirmé malgré une erreur passagère".into() } else { String::new() };
                        it.attempts = 0;
                    });
                    if !landed {
                        to_confirm.push(*id);
                    }
                }
                Err(e) => self.set_item(*id, |it| {
                    it.attempts += 1;
                    let auto = e.transient && (it.attempts as usize) <= AUTO_RETRY.len();
                    it.status = if auto { St::Retry } else { St::Error };
                    it.message = first_upper(&e.msg);
                }),
            }
            self.st.lock().unwrap().progress = (n + 1, total);
            self.changed();
        }

        // confirmation groupée : une seule interrogation de la seedbox par tour
        let pending_hash: Vec<(u64, String)> = {
            let st = self.st.lock().unwrap();
            to_confirm.iter().filter_map(|id| st.items.iter().find(|i| i.id == *id)).map(|i| (i.id, i.infohash.clone())).collect()
        };
        let mut waiting: Vec<(u64, String)> = pending_hash.iter().filter(|(_, h)| !h.is_empty()).cloned().collect();
        for (id, h) in &pending_hash {
            if h.is_empty() {
                self.set_item(*id, |it| { it.status = St::Sent; it.message = "adresse transmise à la seedbox".into(); });
            }
        }
        let deadline = Instant::now() + CONFIRM_BUDGET;
        while !waiting.is_empty() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            match client.known_hashes(false).await {
                Ok(known) => {
                    let (found, rest): (Vec<_>, Vec<_>) = waiting.into_iter().partition(|(_, h)| known.contains(h));
                    for (id, _) in found {
                        self.set_item(id, |it| { it.status = St::Ok; it.message.clear(); });
                    }
                    waiting = rest;
                }
                Err(e) if !e.transient => break,
                Err(_) => {}
            }
        }
        for (id, _) in waiting {
            self.set_item(id, |it| { it.status = St::Sent; it.message = "non confirmé par la seedbox".into(); });
        }
        self.finish(&ids, &dir, &label);
    }

    /// Envoie un élément. Ok(true) = confirmé présent malgré une erreur passagère.
    async fn send_one(&self, client: &Client, item: &Item, dir: &str, label: &str, start: bool) -> Result<bool, RtError> {
        let add = || async {
            match item.kind {
                Kind::File => {
                    let path = item.path.as_deref().unwrap_or_default();
                    let data = fs::read(path).map_err(|e| RtError { msg: format!("copie du .torrent illisible ({e})"), transient: false, status: None, raw_unsupported: false })?;
                    let fname = format!("{}.torrent", item.name.replace(['/', '\\'], "_"));
                    client.add_torrent(&data, &fname, dir, label, start).await
                }
                _ => client.add_url(item.uri.as_deref().unwrap_or_default(), dir, label, start).await,
            }
        };
        let mut last = None;
        for (i, delay) in [0u64, 1000, 3000].iter().enumerate() {
            if *delay > 0 {
                tokio::time::sleep(Duration::from_millis(*delay)).await;
            }
            match add().await {
                Ok(()) => return Ok(false),
                Err(e) if !e.transient => return Err(e),
                Err(e) => {
                    // 1. la seedbox a peut-être pris le torrent avant de répondre en erreur
                    if !item.infohash.is_empty() {
                        if let Ok(known) = client.known_hashes(false).await {
                            if known.contains(&item.infohash) {
                                return Ok(true);
                            }
                        }
                    }
                    // 2. rTorrent répond mais ruTorrent échoue : cache corrompu, on le répare
                    if i == 0 && client.rtorrent_alive().await && client.repair_settings_cache().await {
                        self.set_item(item.id, |it| it.repaired = true);
                    }
                    last = Some(e);
                }
            }
        }
        Err(last.unwrap())
    }

    fn finish(self: &Arc<Self>, ids: &[u64], dir: &str, label: &str) {
        let (ok, sent, failed, retry_attempt, again, clear) = {
            let mut st = self.st.lock().unwrap();
            st.busy = false;
            st.progress = (0, 0);
            let batch: Vec<&Item> = st.items.iter().filter(|i| ids.contains(&i.id)).collect();
            let ok = batch.iter().filter(|i| i.status == St::Ok).count();
            let sent = batch.iter().filter(|i| i.status == St::Sent).count();
            let failed = batch.iter().filter(|i| matches!(i.status, St::Error | St::Retry)).count();
            let retry_attempt = batch.iter().filter(|i| i.status == St::Retry).map(|i| i.attempts).min();
            if ok + sent > 0 {
                let c = &mut st.cfg;
                if !dir.is_empty() && !c.cache_dirs.iter().any(|d| d == dir) {
                    c.cache_dirs.push(dir.to_string());
                }
                if !label.is_empty() && !c.cache_labels.iter().any(|d| d == label) {
                    c.cache_labels.push(label.to_string());
                }
                config::save(&st.cfg);
            }
            let again = std::mem::take(&mut st.send_again);
            (ok, sent, failed, retry_attempt, again, st.cfg.clear_after_upload)
        };
        // copies devenues inutiles
        let done: Vec<Item> = {
            let st = self.st.lock().unwrap();
            st.items.iter().filter(|i| ids.contains(&i.id) && matches!(i.status, St::Ok | St::Sent)).cloned().collect()
        };
        discard_copies(&done);
        if clear && failed == 0 {
            let done_ids: Vec<u64> = done.iter().map(|i| i.id).collect();
            self.st.lock().unwrap().items.retain(|i| !done_ids.contains(&i.id));
        }
        self.changed();
        let added = ok + sent;
        let mut summary = match added {
            0 => "Aucun torrent ajouté".to_string(),
            1 => "1 torrent ajouté".to_string(),
            n => format!("{n} torrents ajoutés"),
        };
        if sent > 0 {
            summary += &format!(" ({sent} non confirmé{})", if sent > 1 { "s" } else { "" });
        }
        if failed > 0 {
            summary += &format!(" · {failed} en échec");
        }
        self.toast(if failed > 0 { "warn" } else { "ok" }, summary);

        if let Some(a) = retry_attempt {
            let secs = AUTO_RETRY[(a as usize).saturating_sub(1).min(AUTO_RETRY.len() - 1)];
            let gen = self.retry_gen.load(Ordering::SeqCst);
            let me = self.clone();
            spawn(async move {
                tokio::time::sleep(Duration::from_secs(secs)).await;
                if me.retry_gen.load(Ordering::SeqCst) == gen {
                    me.send_all(false);
                }
            });
        }
        if let Some(manual) = again {
            self.clone().send_all(manual);
        }
    }

    // -- dossier surveillé ---------------------------------------------------- //

    pub fn restart_watcher(self: &Arc<Self>) {
        let gen = self.watch_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let cfg = self.config();
        if !cfg.watch_downloads {
            return;
        }
        let folder = PathBuf::from(watch_folder(&cfg));
        if !folder.is_dir() {
            self.toast("warn", format!("Dossier surveillé introuvable : {}", folder.display()));
            return;
        }
        let interval = Duration::from_secs(cfg.watch_interval.max(1));
        let me = Arc::downgrade(self);
        let watch_gen = self.watch_gen.clone();
        std::thread::spawn(move || {
            let list = |f: &Path| -> HashSet<PathBuf> {
                fs::read_dir(f).map(|d| d.flatten().map(|e| e.path()).filter(|p| is_torrent_path(p)).collect()).unwrap_or_default()
            };
            let mut seen = list(&folder); // l'existant est ignoré : seules les nouveautés comptent
            loop {
                std::thread::sleep(interval);
                if watch_gen.load(Ordering::SeqCst) != gen {
                    return;
                }
                let Some(engine) = me.upgrade() else { return };
                let now = list(&folder);
                seen.retain(|p| now.contains(p)); // un fichier recréé plus tard sera repris
                let fresh: Vec<String> = now.iter().filter(|p| !seen.contains(*p) && torrent_is_ready(p))
                    .map(|p| p.to_string_lossy().into_owned()).collect();
                if !fresh.is_empty() {
                    seen.extend(fresh.iter().map(PathBuf::from));
                    engine.receive_external(fresh);
                }
            }
        });
    }
}

pub fn watch_folder(c: &Config) -> String {
    if !c.watch_folder.trim().is_empty() {
        return c.watch_folder.clone();
    }
    dirs::download_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default()
}

fn is_torrent_path(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("torrent")) && p.is_file()
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Fichier complet, déverrouillé et décodable (un téléchargement peut être en cours).
fn torrent_is_ready(p: &Path) -> bool {
    let Ok(m) = fs::metadata(p) else { return false };
    let fresh = m.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_none_or(|d| d < Duration::from_millis(400));
    m.len() > 0 && !fresh && fs::read(p).ok().is_some_and(|d| parse_torrent(&d).is_ok())
}

fn discard_copies(items: &[Item]) {
    let inbox = inbox_dir();
    for it in items {
        if let Some(p) = &it.path {
            let p = Path::new(p);
            if p.parent().is_some_and(|d| same_dir(d, &inbox)) {
                let _ = fs::remove_file(p);
            }
        }
    }
}

fn host_of(url: &str) -> String {
    let u = crate::rutorrent::normalize(url);
    reqwest::Url::parse(&u).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default()
}

fn first_upper(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}
