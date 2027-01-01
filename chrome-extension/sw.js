// Torrent Uploader — service worker (Manifest V3).
//
// Rôle : faire parvenir à l'application locale les torrents rencontrés dans le
// navigateur. Trois sources :
//   1. un téléchargement de .torrent qui se termine (capture automatique) ;
//   2. le clic droit « Envoyer vers la seedbox » sur un lien ;
//   3. les liens repérés sur la page par la fenêtre de l'extension.
//
// Deux transports, essayés dans cet ordre :
//   A. la messagerie native — aucun réglage, et l'application est lancée si
//      elle est fermée ;
//   B. en secours, le service HTTP local de l'application, si un jeton a été
//      saisi dans les options.
//
// Fiabilité : si l'application est injoignable, l'envoi est mis en file d'attente
// (stockage local) et retenté automatiquement — 1, 2, 5, 10, 30 puis 60 minutes.
//
// Mise à jour : l'application recopie l'extension de sa version dans son dossier de
// données. Chargée depuis ce dossier, l'extension voit ses fichiers changer sur le
// disque et se recharge d'elle-même (jamais pendant que sa fenêtre est ouverte).
//
// Rappel MV3 : ce worker n'est pas persistant. Les écouteurs sont enregistrés au
// premier niveau du module, et tout l'état vit dans chrome.storage.

const HOST = "com.torrentuploader.host";
const DEFAULTS = {
  autoCapture: true,          // envoyer les .torrent dès la fin du téléchargement
  removeAfterImport: false,   // puis retirer le fichier du dossier de téléchargement
  notify: true,               // notifications du système
  token: "",                  // connexion manuelle (secours)
  port: 38471,
};
const MAX_TORRENT_BYTES = 8 * 1024 * 1024;
const OUTBOX_MAX = 100;
const HISTORY_MAX = 30;
const RETRY_MINUTES = [1, 2, 5, 10, 30, 60];
const ALARM = "tu-outbox";
const SELF_ALARM = "tu-selfcheck";
const MARKER = "geree-par-application.json";   // présent dans le dossier tenu par l'application

async function getCfg() {
  return { ...DEFAULTS, ...(await chrome.storage.local.get(DEFAULTS)) };
}

// --------------------------------------------------------------------------
//  Transports
// --------------------------------------------------------------------------

async function viaNative(message) {
  try {
    const reply = await chrome.runtime.sendNativeMessage(HOST, message);
    return { transport: "native", ...(reply || {}), ok: !!(reply && reply.ok) };
  } catch (err) {
    // Hôte non déclaré, interdit ou planté : la liaison automatique n'est pas disponible.
    return { transport: "native", ok: false, unavailable: true, error: String((err && err.message) || err) };
  }
}

async function viaHttp(route, payload, cfg) {
  if (!cfg.token) return null;
  const url = `http://127.0.0.1:${cfg.port}${route}`;
  try {
    const resp = await fetch(url, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token: cfg.token, ...payload }),
      signal: AbortSignal.timeout(15000),
    });
    const data = await resp.json().catch(() => ({}));
    return { transport: "http", ...data, status: resp.status, ok: resp.ok && data.ok !== false };
  } catch (err) {
    return { transport: "http", ok: false, unreachable: true, error: String((err && err.message) || err) };
  }
}

/** Envoie une demande à l'application : "ping", "show" ou "add" (avec items). */
async function request(action, items, extra) {
  const cfg = await getCfg();
  const body = { ...(extra || {}), ...(items ? { items } : {}) };
  const native = await viaNative({ action, ...body });
  if (!native.unavailable) return native;
  const http = await viaHttp("/" + action, body, cfg);
  if (http) return { ...http, nativeError: native.error };
  return native;
}

// --------------------------------------------------------------------------
//  Mise à jour de l'extension
// --------------------------------------------------------------------------

async function readOwn(file) {
  try {
    const r = await fetch(chrome.runtime.getURL(file), { cache: "no-store" });
    return r.ok ? r : null;
  } catch (_) {
    return null;                // fichier absent du dossier de l'extension
  }
}

/** Version en mémoire, version sur le disque, et dossier tenu par l'application ? */
async function selfInfo() {
  const version = chrome.runtime.getManifest().version;
  const r = await readOwn("manifest.json");
  const disk = r ? ((await r.json().catch(() => ({}))).version || version) : version;
  return { version, disk, managed: !!(await readOwn(MARKER)) };
}

/** Ping enrichi : l'application apprend quelle extension lui parle. */
async function ping() {
  const me = await selfInfo();
  const r = await request("ping", null, { ext: { version: me.version, managed: me.managed } });
  return { ...r, self: me };
}

/** Se recharge si les fichiers ont changé sur le disque. `force` : demandé par l'utilisateur. */
async function selfUpdate(force) {
  const me = await selfInfo();
  if (me.disk === me.version) return false;
  if (!force) {
    try {
      // jamais sous les yeux de l'utilisateur : la fenêtre ou les options se fermeraient
      const open = await chrome.runtime.getContexts({ contextTypes: ["POPUP", "TAB"] });
      if (open.length) return false;
    } catch (_) { /* API absente : on continue */ }
    const { selfReload } = await chrome.storage.local.get("selfReload");
    if (selfReload && selfReload.to === me.disk && Date.now() - selfReload.at < 10 * 60 * 1000) return false; // pas de boucle
  }
  await chrome.storage.local.set({ selfReload: { from: me.version, to: me.disk, at: Date.now() } });
  chrome.runtime.reload();
  return true;
}

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === SELF_ALARM) selfUpdate(false);
});

/** L'application n'a pas pu être jointe : l'envoi doit être retenté plus tard. */
function isTransient(r) {
  if (r.ok) return false;
  if (r.unavailable || r.unreachable) return true;
  return /ne répond pas|impossible de lancer/i.test(r.error || "");
}

// --------------------------------------------------------------------------
//  Libellés, historique, retour visuel
// --------------------------------------------------------------------------

function labelOf(item) {
  if (item && typeof item === "object") {
    if (item.name) return item.name;
    if (item.path) return item.path.split(/[\\/]/).pop();
  }
  const text = String(item || "");
  const dn = /[?&]dn=([^&]+)/i.exec(text);
  if (dn) {
    try { return decodeURIComponent(dn[1].replace(/\+/g, " ")); } catch (_) { return dn[1]; }
  }
  try { return decodeURIComponent(new URL(text).pathname.split("/").pop()) || text.slice(0, 60); } catch (_) { return text.slice(0, 60); }
}

async function remember(entries, state, message) {
  const { history = [] } = await chrome.storage.local.get("history");
  const at = Date.now();
  // un envoi rattrapé remplace sa ligne « en attente » au lieu de s'y ajouter
  const labels = new Set(entries.map((e) => e.label));
  const kept = history.filter((h) => !(h.state === "wait" && labels.has(h.label)));
  kept.unshift(...entries.map((e) => ({ label: e.label, state, message, at })));
  await chrome.storage.local.set({ history: kept.slice(0, HISTORY_MAX) });
}

function explain(result) {
  if (result.queued) {
    return `${result.queued > 1 ? `${result.queued} envois mis` : "Envoi mis"} en attente : l'application est injoignable, nouvel essai automatique.`;
  }
  if (result.ok) {
    const n = result.accepted || 0;
    const what = n > 1 ? `${n} torrents envoyés` : "Torrent envoyé";
    return `${what} à Torrent Uploader${result.launched ? " (application lancée)" : ""}${result.flushed ? " — envoi en attente rattrapé" : ""}.`;
  }
  if (result.transport === "native" && result.unavailable) {
    return "Liaison avec l'application introuvable. Ouvrez Torrent Uploader, bouton « Intégration », puis « Activer ».";
  }
  if (result.transport === "http" && result.unreachable) {
    return "Application injoignable : ouvrez Torrent Uploader, ou activez l'intégration pour qu'elle se lance seule.";
  }
  if (result.transport === "http" && result.status === 403) {
    return "Jeton refusé : recopiez-le depuis l'application (Intégration > Connexion manuelle).";
  }
  const detail = (result.errors && result.errors[0]) || result.error;
  return detail ? `Refusé par l'application : ${detail}` : "L'application n'a pas accepté l'envoi.";
}

async function updateBadge() {
  const { outbox = [] } = await chrome.storage.local.get("outbox");
  try {
    if (outbox.length) {
      await chrome.action.setBadgeBackgroundColor({ color: "#E08600" });
      await chrome.action.setBadgeText({ text: String(outbox.length) });
      await chrome.action.setTitle({ title: `Torrent Uploader — ${outbox.length} envoi(s) en attente` });
    } else {
      await chrome.action.setBadgeText({ text: "" });
      await chrome.action.setTitle({ title: "Torrent Uploader" });
    }
  } catch (_) { /* le badge est un confort */ }
}

async function feedback(result) {
  const ok = !!result.ok;
  const message = explain(result);
  try {
    if (!result.queued) {
      await chrome.action.setBadgeBackgroundColor({ color: ok ? "#12824C" : "#C42B1C" });
      await chrome.action.setBadgeText({ text: ok ? "✓" : "!" });
      setTimeout(() => updateBadge().catch(() => {}), ok ? 4000 : 12000);
    } else {
      await updateBadge();
    }
  } catch (_) { /* idem */ }
  await chrome.storage.session.set({ lastResult: { ok, queued: !!result.queued, message, at: Date.now() } }).catch(() => {});
  chrome.runtime.sendMessage({ type: "changed" }).catch(() => {}); // fenêtre ouverte : se mettre à jour
  const cfg = await getCfg();
  if (!cfg.notify) return;
  try {
    chrome.notifications.create("", {
      type: "basic",
      iconUrl: chrome.runtime.getURL("icons/icon128.png"),
      title: ok ? "Torrent Uploader" : result.queued ? "Torrent Uploader — en attente" : "Torrent Uploader — envoi impossible",
      message,
    }, () => void chrome.runtime.lastError);
  } catch (_) { /* notifications indisponibles : le badge suffit */ }
}

// --------------------------------------------------------------------------
//  Livraison et file d'attente
// --------------------------------------------------------------------------
//
// Une « entrée » : { item, label, downloadId?, consume? } — item est ce que reçoit
// l'application (lien, chemin, ou {name, data_b64}).

async function afterDelivery(entries, result) {
  const errors = result.errors || [];
  const state = !result.ok ? "err" : errors.length ? "partial" : "ok";
  await remember(entries, state, state === "ok" ? "" : explain(result));
  if (!result.ok) return;
  for (const e of entries) {
    if (!e.consume || typeof e.downloadId !== "number") continue;
    // L'application a fait sa propre copie : le fichier peut quitter le disque.
    try { await chrome.downloads.removeFile(e.downloadId); } catch (_) { /* déjà absent */ }
    try { await chrome.downloads.erase({ id: e.downloadId }); } catch (_) { /* sans importance */ }
  }
}

async function deliver(entries) {
  if (!entries.length) return { ok: false, error: "rien à envoyer" };
  const result = await request("add", entries.map((e) => e.item));
  if (isTransient(result)) {
    await enqueue(entries);
    await remember(entries, "wait", "en attente de l'application");
    const queued = { ...result, queued: entries.length };
    await feedback(queued);
    return queued;
  }
  await afterDelivery(entries, result);
  await feedback(result);
  flushOutbox().catch(() => {}); // l'application répond : rattraper la file au passage
  return result;
}

async function enqueue(entries) {
  const { outbox = [] } = await chrome.storage.local.get("outbox");
  const known = new Set(outbox.map((e) => JSON.stringify(e.item)));
  for (const e of entries) {
    const key = JSON.stringify(e.item);
    if (!known.has(key)) { outbox.push({ ...e, at: Date.now(), tries: 0 }); known.add(key); }
  }
  await chrome.storage.local.set({ outbox: outbox.slice(-OUTBOX_MAX) });
  await schedule(0);
  await updateBadge();
}

async function schedule(tries) {
  const delayInMinutes = RETRY_MINUTES[Math.min(tries, RETRY_MINUTES.length - 1)];
  await chrome.alarms.create(ALARM, { delayInMinutes });
}

let flushing = null;
function flushOutbox() {
  if (!flushing) flushing = doFlush().finally(() => { flushing = null; });
  return flushing;
}

async function doFlush() {
  const { outbox = [] } = await chrome.storage.local.get("outbox");
  if (!outbox.length) {
    await chrome.alarms.clear(ALARM);
    await updateBadge();
    return { ok: true, empty: true };
  }
  const result = await request("add", outbox.map((e) => e.item));
  if (isTransient(result)) {
    const tries = Math.max(...outbox.map((e) => e.tries || 0)) + 1;
    await chrome.storage.local.set({ outbox: outbox.map((e) => ({ ...e, tries })) });
    await schedule(tries);
    return result;
  }
  // L'application a répondu : chaque élément est accepté ou refusé pour de bon.
  const { outbox: now = [] } = await chrome.storage.local.get("outbox");
  const sent = new Set(outbox.map((e) => JSON.stringify(e.item)));
  await chrome.storage.local.set({ outbox: now.filter((e) => !sent.has(JSON.stringify(e.item))) });
  await chrome.alarms.clear(ALARM);
  await afterDelivery(outbox, result);
  await feedback({ ...result, flushed: true });
  return result;
}

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === ALARM) flushOutbox();
});
chrome.runtime.onStartup.addListener(() => {
  updateBadge();
  chrome.alarms.create(SELF_ALARM, { periodInMinutes: 30 });
  selfUpdate(false).then((reloading) => reloading || flushOutbox());
});

// --------------------------------------------------------------------------
//  1. Capture des téléchargements
// --------------------------------------------------------------------------
//
// À la fin d'un téléchargement, Chrome connaît le chemin complet du fichier,
// où que l'utilisateur ait choisi de l'enregistrer. On transmet ce chemin :
// l'application lit le fichier elle-même. Pas de second téléchargement, donc
// aucun problème de cookies, de jeton à usage unique ou de tracker privé.

async function firstTime(downloadId) {
  // un même téléchargement ne part qu'une fois, même si le worker redémarre entre-temps
  const { handled = [] } = await chrome.storage.session.get("handled");
  if (handled.includes(downloadId)) return false;
  handled.push(downloadId);
  await chrome.storage.session.set({ handled: handled.slice(-300) });
  return true;
}

chrome.downloads.onChanged.addListener(async (delta) => {
  if (!delta.state || delta.state.current !== "complete") return;
  const [item] = await chrome.downloads.search({ id: delta.id });
  if (!item || !/\.torrent$/i.test(item.filename || "")) return;

  const cfg = await getCfg();
  const ours = item.byExtensionId === chrome.runtime.id;   // lancé par notre menu contextuel
  if (!cfg.autoCapture && !ours) return;
  if (!(await firstTime(item.id))) return;

  const consume = !!cfg.removeAfterImport;
  await deliver([{ item: { path: item.filename, consume }, label: labelOf({ path: item.filename }), downloadId: item.id, consume }]);
});

// --------------------------------------------------------------------------
//  2. Menu contextuel
// --------------------------------------------------------------------------

chrome.runtime.onInstalled.addListener(async (details) => {
  updateBadge();
  chrome.alarms.create(SELF_ALARM, { periodInMinutes: 30 });
  const version = chrome.runtime.getManifest().version;
  if (details.reason === "update" && details.previousVersion && details.previousVersion !== version) {
    const cfg = await getCfg();
    if (cfg.notify) {
      try {
        chrome.notifications.create("", {
          type: "basic", iconUrl: chrome.runtime.getURL("icons/icon128.png"), title: "Torrent Uploader",
          message: `Extension mise à jour : version ${version}.`,
        }, () => void chrome.runtime.lastError);
      } catch (_) { /* notifications indisponibles */ }
    }
    flushOutbox().catch(() => {});
  }
  chrome.contextMenus.removeAll(() => {
    // « magnet:* » n'est pas un motif de correspondance valide : l'entrée est
    // proposée sur tous les liens, et le tri se fait au clic.
    chrome.contextMenus.create({
      id: "tu-link",
      title: "Envoyer vers la seedbox (Torrent Uploader)",
      contexts: ["link"],
    });
    chrome.contextMenus.create({
      id: "tu-selection",
      title: "Envoyer le lien sélectionné vers la seedbox",
      contexts: ["selection"],
    });
  });
});

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const target = (info.menuItemId === "tu-link" ? info.linkUrl : info.selectionText || "").trim();
  if (!target) return;

  if (/^magnet:\?/i.test(target)) {
    await deliver([{ item: target, label: labelOf(target) }]);
    return;
  }
  if (!/^https?:\/\//i.test(target)) {
    await feedback({ ok: false, error: "ce lien n'est ni un lien magnet ni une adresse http(s)" });
    return;
  }

  // a) Lire le fichier depuis la page : la requête part avec la session du site,
  //    ce qui est indispensable sur un tracker privé.
  const read = await readInPage(target, tab, info.frameId);
  if (read && read.ok) {
    await deliver([{ item: { name: read.name, data_b64: read.data_b64 }, label: read.name }]);
    return;
  }
  if (read && read.reason === "not-torrent") {
    await feedback({ ok: false, error: "ce lien ne mène pas à un fichier .torrent" });
    return;
  }
  // b) Sinon, laisser le navigateur le télécharger : la capture ci-dessus prendra le relais.
  try {
    await chrome.downloads.download({ url: target, saveAs: false });
  } catch (_) {
    // c) Dernier recours : transmettre l'adresse, la seedbox ira chercher le fichier.
    await deliver([{ item: target, label: labelOf(target) }]);
  }
});

async function readInPage(url, tab, frameId) {
  if (!tab || typeof tab.id !== "number" || tab.id < 0) return null;
  try {
    const [injection] = await chrome.scripting.executeScript({
      target: { tabId: tab.id, frameIds: [typeof frameId === "number" ? frameId : 0] },
      func: fetchTorrentInPage,
      args: [url, MAX_TORRENT_BYTES],
    });
    return (injection && injection.result) || null;
  } catch (_) {
    return null;                // page protégée, cadre d'une autre origine...
  }
}

/** Exécutée DANS la page : doit rester autonome (aucune variable extérieure). */
async function fetchTorrentInPage(url, maxBytes) {
  try {
    const resp = await fetch(url, { credentials: "include" });
    if (!resp.ok) return null;
    const bytes = new Uint8Array(await resp.arrayBuffer());
    if (!bytes.length || bytes.length > maxBytes) return null;
    if (bytes[0] !== 0x64) return { ok: false, reason: "not-torrent" };   // bencode commence par « d »

    let name = "";
    const disposition = resp.headers.get("content-disposition") || "";
    const star = /filename\*\s*=\s*(?:UTF-8'')?([^;]+)/i.exec(disposition);
    const plain = /filename\s*=\s*"?([^";]+)"?/i.exec(disposition);
    try {
      if (star) name = decodeURIComponent(star[1].trim().replace(/^"|"$/g, ""));
      else if (plain) name = plain[1].trim();
      else name = decodeURIComponent(new URL(url, location.href).pathname.split("/").pop() || "");
    } catch (_) { /* nom par défaut ci-dessous */ }

    let binary = "";
    const CHUNK = 0x8000;
    for (let i = 0; i < bytes.length; i += CHUNK) {
      binary += String.fromCharCode.apply(null, bytes.subarray(i, i + CHUNK));
    }
    return { ok: true, name: name || "telechargement.torrent", data_b64: btoa(binary) };
  } catch (_) {
    return null;                // autre origine sans CORS, réseau coupé...
  }
}

// --------------------------------------------------------------------------
//  3. Liens repérés sur la page (fenêtre de l'extension)
// --------------------------------------------------------------------------

async function sendLinks(tabId, links) {
  const tab = { id: tabId };
  const entries = [];
  let skipped = 0;
  for (const url of links) {
    if (/^magnet:\?/i.test(url)) {
      entries.push({ item: url, label: labelOf(url) });
      continue;
    }
    const read = await readInPage(url, tab, 0);
    if (read && read.ok) entries.push({ item: { name: read.name, data_b64: read.data_b64 }, label: read.name });
    else if (read && read.reason === "not-torrent") skipped++;
    else entries.push({ item: url, label: labelOf(url) });   // la seedbox ira chercher le fichier
  }
  if (!entries.length) {
    const r = { ok: false, error: skipped ? "ces liens ne mènent pas à des fichiers .torrent" : "rien à envoyer" };
    await feedback(r);
    return { ...r, message: explain(r) };
  }
  const result = await deliver(entries);
  return { ...result, skipped, message: explain(result) };
}

// --------------------------------------------------------------------------
//  Messages de la fenêtre de l'extension et de la page d'options
// --------------------------------------------------------------------------

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  const type = message && message.type;
  const reply = (promise) => { promise.then(sendResponse, (e) => sendResponse({ ok: false, error: String(e) })); return true; };
  if (type === "status") return reply(ping());
  if (type === "show") return reply(request("show", null, message.panel ? { panel: message.panel } : null));
  if (type === "reloadSelf") return reply(selfUpdate(true).then((r) => ({ ok: true, reloading: r })));
  if (type === "sendLinks") return reply(sendLinks(message.tabId, message.links || []));
  if (type === "flush") return reply(flushOutbox().then((r) => ({ ...r, message: explain(r) })));
  if (type === "clearOutbox") return reply(chrome.storage.local.set({ outbox: [] }).then(() => chrome.alarms.clear(ALARM)).then(updateBadge).then(() => ({ ok: true })));
  if (type === "clearHistory") return reply(chrome.storage.local.set({ history: [] }).then(() => ({ ok: true })));
  if (type === "diagnose") {
    return reply((async () => {
      const cfg = await getCfg();
      const me = await selfInfo();
      const ext = { version: me.version, managed: me.managed };
      return { self: me, native: await viaNative({ action: "ping", ext }), http: await viaHttp("/ping", { ext }, cfg) };
    })());
  }
  return false;
});
