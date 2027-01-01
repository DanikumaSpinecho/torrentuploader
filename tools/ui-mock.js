// Moteur simulé pour rendre l'interface hors de l'application (captures de la notice).
// Données fictives ; jamais livré dans l'application.
(() => {
  const subs = {};
  const emit = (n, p) => (subs[n] || []).forEach((cb) => cb({ payload: p }));
  const params = new URLSearchParams(location.search);
  let id = 10;
  const st = {
    items: [
      { id: 1, kind: "file", name: "Ubuntu 24.04.1 Desktop amd64", size: 6114770944, files: 1, status: "ok", message: "" },
      { id: 2, kind: "file", name: "Big Buck Bunny (2008) 4K", size: 1394606080, files: 3, status: "sending", message: "" },
      { id: 3, kind: "magnet", name: "Debian 12.7 netinst", size: 661651456, files: 1, status: "checking", message: "" },
      { id: 4, kind: "file", name: "Sintel.2010.1080p.mkv", size: 1185021952, files: 1, status: "pending", message: "" },
      { id: 5, kind: "url", name: "archlinux-2024.12.01-x86_64.iso.torrent", size: 0, files: 0, status: "retry", message: "Seedbox injoignable (HTTP 502), nouvel essai dans 10 s" },
      { id: 6, kind: "magnet", name: "Tears of Steel", size: 0, files: 0, status: "error", message: "Identifiants refusés par la seedbox" },
    ],
    busy: true, refreshing: false, progress: [1, 4],
    link: { level: "ok", text: "connectée" }, host: "seedbox.exemple.net",
    dirs: ["/home/user/downloads/rtorrent", "/home/user/downloads/rtorrent/Documentaires", "/home/user/downloads/rtorrent/Films",
      "/home/user/downloads/rtorrent/Films/4K HDR", "/home/user/downloads/rtorrent/Linux ISO", "/home/user/downloads/rtorrent/Séries"],
    labels: ["Documentaires", "Films", "Linux", "Musique", "Séries"],
    favoriteDirs: ["/home/user/downloads/rtorrent/Films"], favoriteLabels: ["Films"],
    cacheTime: "31/12/2026 14:05",
    dest: { dir: "/home/user/downloads/rtorrent/Films", label: "Films", start: true, clear: false },
    configured: true, watch: { enabled: true, folder: "C:\\Users\\moi\\Downloads", autoSend: false },
    theme: params.get("theme") || "dark",
  };
  if (params.get("empty")) { st.items = []; st.busy = false; }
  const snap = () => JSON.parse(JSON.stringify(st));
  const settings = { url: "https://seedbox.exemple.net/rutorrent", username: "moi", password: "secret", verify_ssl: true, timeout: 30, auto_refresh: true, theme: st.theme, update_check: true };
  const newer = !!params.get("update");
  const upd = {
    phase: newer ? "available" : "uptodate", current: "3.0.2", available: newer, progress: [0, 0], error: "",
    checked: "01/01/2027 14:05", auto: true,
    latest: newer ? { version: "3.1.0", page: "https://github.com/DanikumaSpinecho/torrentuploader/releases/tag/v3.1.0", published: "",
      notes: "**New in 3.1.0**\n\n- Example\n\n---\n\n**Nouveautés de la 3.1.0 — exemple fictif.**\n\n- Envoi groupé plus rapide vers la seedbox.\n- Nouvelle option : ouvrir ruTorrent après l'envoi.\n- Corrections diverses.\n\n**Depuis la 3.0.2 — mises à jour depuis GitHub.**\n\n- L'application recherche les nouvelles versions et se met à jour en un clic." } : null,
    ext: { dir: "C:\\Users\\moi\\AppData\\Roaming\\TorrentUploader\\extension", bundled: "3.0.2", seen: { version: "3.0.2", managed: true, at: "" } },
  };
  const cmds = {
    app_info: () => ({ version: "3.0.2", backdrop: "none", serverOk: true, port: 38471, token: "demo-token", dataDir: "", exe: "" }),
    get_state: snap, ready: () => {}, get_settings: () => settings,
    add_entries: ({ entries }) => { entries.forEach((e) => st.items.push({ id: ++id, kind: e.startsWith("magnet:") ? "magnet" : "file", name: e.slice(0, 40), size: 0, files: 0, status: "pending", message: "" })); emit("state", snap()); return { added: entries.length, skipped: 0, errors: [] }; },
    remove_items: ({ ids }) => { st.items = st.items.filter((i) => !ids.includes(i.id)); emit("state", snap()); },
    clear_items: ({ onlyDone }) => { st.items = st.items.filter((i) => onlyDone && !["ok", "sent"].includes(i.status)); emit("state", snap()); },
    toggle_favorite: ({ dir, value }) => { const l = dir ? st.favoriteDirs : st.favoriteLabels; const i = l.indexOf(value); i >= 0 ? l.splice(i, 1) : l.unshift(value); emit("state", snap()); return i < 0; },
    set_destination: (a) => { Object.assign(st.dest, a); emit("state", snap()); },
    refresh: () => { st.refreshing = true; emit("state", snap()); setTimeout(() => { st.refreshing = false; emit("state", snap()); }, 1500); },
    send_all: () => {}, read_clipboard: () => "", pick_torrents: () => ({ added: 0, skipped: 0, errors: [] }),
    integration_status: () => ({ supported: true, installed: true, registered: true, foreign: false, torrent_active: true, magnet_active: true, torrent_owner: "TorrentUploader.torrent", host_browsers: ["Chrome"], host_declared: ["Chrome"], host_ok: true, up_to_date: true, summary: "Fichiers .torrent : actif · liens magnet : actif · extension de navigateur : prête" }),
    update_state: () => upd, update_check: () => {}, open_release_page: () => {}, open_extension_folder: () => {},
    update_install: () => { upd.phase = "downloading"; let got = 0; const t = setInterval(() => { got += 700000; upd.progress = [got, 4200000]; if (got >= 4200000) { clearInterval(t); upd.phase = "installing"; } emit("update", JSON.parse(JSON.stringify(upd))); }, 300); },
    test_connection: () => new Promise((r) => setTimeout(() => r("Connexion réussie : rTorrent 0.9.8, 42 torrents"), 700)),
  };
  window.__TAURI__ = {
    core: { invoke: async (c, a) => (cmds[c] ? cmds[c](a || {}) : undefined) },
    event: { listen: async (n, cb) => { (subs[n] = subs[n] || []).push(cb); return () => {}; } },
    window: { getCurrentWindow: () => ({ minimize() {}, toggleMaximize() {}, close() {} }) },
    webview: { getCurrentWebview: () => ({ onDragDropEvent() {} }) },
  };
  if (params.get("dialog")) setTimeout(() => document.getElementById(params.get("dialog")).click(), 600);
  if (params.get("combo")) setTimeout(() => document.querySelector(`#combo-${params.get("combo")} input`).focus(), 600);
})();
