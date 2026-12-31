// Fenêtre de l'extension : état de la liaison, liens de la page, file d'attente, récents.

const DEFAULTS = { autoCapture: true, removeAfterImport: false };
const $ = (id) => document.getElementById(id);
let tabId = null;
let found = [];

function show(level, state, detail) {
  $("dot").className = "dot " + level;
  $("state").textContent = state;
  $("detail").textContent = detail || "";
}

function describe(result) {
  if (!result) {
    return show("err", "Extension en erreur", "Rechargez l'extension depuis chrome://extensions.");
  }
  if (result.ok && result.transport === "native") {
    return result.running
      ? show("ok", "Application connectée", `Torrent Uploader ${result.version || ""} est ouvert.`)
      : show("ok", "Prête", "L'application est fermée : elle se lancera toute seule au premier envoi.");
  }
  if (result.ok && result.transport === "http") {
    return show("ok", "Application connectée", "Connexion manuelle (l'application doit rester ouverte).");
  }
  if (result.transport === "http") {
    return show("warn", "Application fermée", "Connexion manuelle : ouvrez Torrent Uploader pour recevoir les envois.");
  }
  return show("err", "Liaison non activée",
    "Dans Torrent Uploader : bouton « Intégration », puis « Activer ». Aucun autre réglage n'est nécessaire.");
}

function ago(at) {
  const s = Math.round((Date.now() - at) / 1000);
  if (s < 60) return "à l'instant";
  if (s < 3600) return `il y a ${Math.round(s / 60)} min`;
  if (s < 86400) return `il y a ${Math.round(s / 3600)} h`;
  return new Date(at).toLocaleDateString("fr-FR");
}

async function status() {
  try {
    describe(await chrome.runtime.sendMessage({ type: "status" }));
  } catch (_) {
    describe(null);
  }
}

async function stores() {
  const { lastResult } = await chrome.storage.session.get("lastResult").catch(() => ({}));
  if (lastResult && Date.now() - lastResult.at < 10 * 60 * 1000) {
    $("last").textContent = lastResult.message;
    $("last").className = "msg " + (lastResult.ok ? "ok" : lastResult.queued ? "warn" : "err");
  }
  const { outbox = [], history = [] } = await chrome.storage.local.get(["outbox", "history"]);
  $("outbox-card").hidden = !outbox.length;
  $("outbox-count").textContent = outbox.length;
  $("hist-card").hidden = !history.length;
  const icons = { ok: ["", "✓"], partial: ["wait", "!"], wait: ["wait", "…"], err: ["err", "✕"] };
  $("hist-list").replaceChildren(...history.slice(0, 5).map((h) => {
    const row = document.createElement("div");
    row.className = "hist";
    const [cls, sym] = icons[h.state] || icons.ok;
    row.innerHTML = `<i class="${cls}">${sym}</i><span class="n"></span><time></time>`;
    row.querySelector(".n").textContent = h.label;
    row.title = h.message || h.label;
    row.querySelector("time").textContent = ago(h.at);
    return row;
  }));
}

/** Exécutée DANS la page : repère les liens magnet et .torrent (autonome). */
function scanLinks() {
  const out = new Map();
  for (const a of document.querySelectorAll("a[href]")) {
    const href = a.href;
    const text = (a.textContent || a.title || "").trim().replace(/\s+/g, " ");
    let kind = null;
    if (/^magnet:\?/i.test(href)) kind = "magnet";
    else if (/^https?:/i.test(href) && (/\.torrent($|[?#])/i.test(href)
      || (/download/i.test(href) && /torrent/i.test(href + " " + text + " " + (a.getAttribute("title") || ""))))) kind = "torrent";
    if (!kind || out.has(href)) continue;
    let name = "";
    if (kind === "magnet") {
      const m = /[?&]dn=([^&]+)/i.exec(href);
      try { name = m ? decodeURIComponent(m[1].replace(/\+/g, " ")) : ""; } catch (_) { name = m ? m[1] : ""; }
    }
    if (!name && text.length > 2) name = text.slice(0, 140);
    if (!name) {
      try { name = decodeURIComponent(new URL(href).pathname.split("/").pop()); } catch (_) { name = ""; }
    }
    out.set(href, { href, kind, name: name || href.slice(0, 90) });
    if (out.size >= 200) break;
  }
  return [...out.values()];
}

async function scan() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  const empty = (text) => {
    $("page-count").textContent = "0";
    $("page-empty").textContent = text;
    $("page-empty").hidden = false;
  };
  if (!tab || !/^https?:/i.test(tab.url || "")) return empty("Rien à repérer sur cette page.");
  tabId = tab.id;
  try {
    const results = await chrome.scripting.executeScript({ target: { tabId, allFrames: true }, func: scanLinks });
    const seen = new Set();
    found = results.flatMap((r) => r.result || []).filter((l) => !seen.has(l.href) && seen.add(l.href));
  } catch (_) {
    return empty("Cette page ne peut pas être analysée.");
  }
  $("page-count").textContent = found.length;
  if (!found.length) return empty("Aucun lien magnet ni .torrent sur cette page.");
  $("page-list").replaceChildren(...found.map((l, i) => {
    const row = document.createElement("label");
    row.className = "link-row";
    row.title = l.href.startsWith("magnet:") ? l.name : l.href;
    row.innerHTML = `<input type="checkbox" checked data-i="${i}"><span class="k ${l.kind}">${l.kind === "magnet" ? "MAGNET" : "TORRENT"}</span><span class="n"></span>`;
    row.querySelector(".n").textContent = l.name;
    return row;
  }));
  $("page-actions").hidden = false;
  updateSend();
}

function picked() {
  return [...$("page-list").querySelectorAll("input:checked")].map((c) => found[+c.dataset.i].href);
}

function updateSend() {
  const n = picked().length;
  $("page-send").textContent = n > 1 ? `Envoyer les ${n}` : "Envoyer";
  $("page-send").disabled = !n;
  $("page-all").textContent = n === found.length ? "Tout décocher" : "Tout cocher";
}

async function load() {
  const cfg = await chrome.storage.local.get(DEFAULTS);
  for (const key of Object.keys(DEFAULTS)) {
    $(key).checked = !!cfg[key];
    $(key).addEventListener("change", () => chrome.storage.local.set({ [key]: $(key).checked }));
  }
  $("open").addEventListener("click", async () => {
    $("open").disabled = true;
    show("busy", "Ouverture…", "");
    try { await chrome.runtime.sendMessage({ type: "show" }); } catch (_) { /* l'état dira ce qu'il en est */ }
    $("open").disabled = false;
    status();
  });
  $("page-list").addEventListener("change", updateSend);
  $("page-all").addEventListener("click", () => {
    const all = picked().length !== found.length;
    $("page-list").querySelectorAll("input").forEach((c) => { c.checked = all; });
    updateSend();
  });
  $("page-send").addEventListener("click", async () => {
    const links = picked();
    $("page-send").disabled = true;
    $("page-send").textContent = "Envoi…";
    const r = await chrome.runtime.sendMessage({ type: "sendLinks", tabId, links }).catch(() => null);
    $("last").textContent = (r && r.message) || "Envoi impossible.";
    $("last").className = "msg " + (r && r.ok ? "ok" : r && r.queued ? "warn" : "err");
    updateSend();
    stores();
  });
  $("outbox-retry").addEventListener("click", async () => {
    $("outbox-retry").disabled = true;
    const r = await chrome.runtime.sendMessage({ type: "flush" }).catch(() => null);
    $("outbox-retry").disabled = false;
    if (r && r.message) {
      $("last").textContent = r.message;
      $("last").className = "msg " + (r.ok ? "ok" : "warn");
    }
    stores();
  });
  $("outbox-clear").addEventListener("click", async () => {
    await chrome.runtime.sendMessage({ type: "clearOutbox" }).catch(() => null);
    stores();
  });
  $("options").addEventListener("click", (event) => {
    event.preventDefault();
    chrome.runtime.openOptionsPage();
  });
  chrome.runtime.onMessage.addListener((m) => { if (m && m.type === "changed") stores(); });
  stores();
  status();
  scan();
}

load();
