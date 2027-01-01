"use strict";
/* Torrent Uploader 3 — interface.
 * Le moteur (Rust) détient l'état et publie un instantané à chaque changement ;
 * l'interface le reflète sans tout reconstruire, pour rester fluide pendant les envois. */

const T = window.__TAURI__;
const invoke = (cmd, args) => T.core.invoke(cmd, args);
const $ = (id) => document.getElementById(id);
const icon = (name) => `<svg><use href="#i-${name}"/></svg>`;
const esc = (s) => String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
function el(tag, cls, html) {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (html != null) e.innerHTML = html;
  return e;
}

let S = null;      // dernier état publié par le moteur
let info = {};
const rows = new Map();

const STATUS = {
  pending: "En attente", sending: "Envoi…", checking: "Vérification…",
  ok: "Ajouté", sent: "Transmis", retry: "Nouvel essai", error: "Échec",
};
const TODO = new Set(["pending", "retry", "error"]);

function human(n) {
  if (!n) return "";
  const u = ["o", "Ko", "Mo", "Go", "To"];
  let i = 0, v = n;
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++; }
  return `${v.toFixed(v < 10 && i ? 1 : 0).replace(".", ",")} ${u[i]}`;
}

// -- thème -------------------------------------------------------------------- //
const mq = matchMedia("(prefers-color-scheme: dark)");
let themePref = "system";
function applyTheme(pref) {
  themePref = pref || "system";
  const dark = themePref === "dark" || (themePref === "system" && mq.matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}
mq.addEventListener("change", () => applyTheme(themePref));

// -- notifications ------------------------------------------------------------ //
function toast(level, text, ms = 4200) {
  const box = $("toasts");
  const t = el("div", "toast glass", "<i></i><span></span>");
  t.dataset.level = level;
  t.lastChild.textContent = text;
  box.append(t);
  while (box.children.length > 4) box.firstElementChild.remove();
  const bye = () => {
    t.classList.add("out");
    t.addEventListener("animationend", () => t.remove(), { once: true });
  };
  t.addEventListener("click", bye);
  setTimeout(bye, ms);
}

// -- rendu --------------------------------------------------------------------- //
function render(st) {
  const before = S ? S.items.length : 0;
  S = st;
  if (!$("dlg-settings").open) applyTheme(st.theme);
  renderLink();
  renderList(before);
  renderDest();
  renderSend();
  renderWatch();
}

function renderLink() {
  const p = $("link");
  if (!S.configured) {
    p.dataset.level = "idle";
    $("link-host").textContent = "";
    $("link-text").textContent = "Configurer la seedbox";
    p.title = "Ouvrir les réglages";
    return;
  }
  p.dataset.level = S.refreshing ? "busy" : S.link.level || "idle";
  $("link-host").textContent = S.host;
  $("link-text").textContent = S.refreshing ? "connexion…" : S.link.text || "en attente";
  p.title = "Actualiser la connexion (F5)";
}

let emptyTimer = 0;
function renderList(before) {
  const list = $("list");
  const seen = new Set();
  let prev = null;
  for (const it of S.items) {
    seen.add(it.id);
    let row = rows.get(it.id);
    if (!row) {
      row = makeRow(it);
      rows.set(it.id, row);
    }
    updateRow(row, it);
    const want = prev ? prev.nextElementSibling : list.firstElementChild;
    if (want !== row) list.insertBefore(row, want);
    prev = row;
  }
  for (const [id, row] of rows) {
    if (seen.has(id)) continue;
    rows.delete(id);
    row.classList.add("out");
    const gone = () => row.remove();
    row.addEventListener("animationend", gone, { once: true });
    setTimeout(gone, 500);
  }
  const count = $("count");
  count.textContent = S.items.length;
  if (S.items.length > before) {
    count.classList.remove("bump");
    void count.offsetWidth;
    count.classList.add("bump");
  }
  clearTimeout(emptyTimer);
  if (S.items.length) $("empty").classList.remove("show");
  else emptyTimer = setTimeout(() => $("empty").classList.add("show"), list.children.length ? 330 : 0);
}

function makeRow(it) {
  const r = el("div", "item");
  r.dataset.kind = it.kind;
  const ic = it.kind === "file" ? "file" : it.kind === "magnet" ? "magnet" : "globe";
  r.innerHTML = `<div class="ic">${icon(ic)}</div>
    <div class="txt"><div class="name"></div><div class="meta"></div></div>
    <div class="chip"><i></i><span></span></div>
    <button class="x" title="Retirer de la liste">${icon("x")}</button>`;
  r.querySelector(".x").addEventListener("click", () => invoke("remove_items", { ids: [it.id] }));
  return r;
}

function updateRow(r, it) {
  const name = r.querySelector(".name");
  if (name.textContent !== it.name) {
    name.textContent = it.name;
    name.title = it.name;
  }
  const bits = [];
  if (it.kind === "file") {
    if (it.size) bits.push(human(it.size));
    if (it.files > 1) bits.push(`${it.files} fichiers`);
  } else if (it.kind === "magnet") {
    bits.push("Lien magnet");
    if (it.size) bits.push(human(it.size));
  } else bits.push("Adresse web");
  const meta = esc(bits.join(" · ")) + (it.message ? `<span class="msg"> · ${esc(it.message)}</span>` : "");
  if (r._meta !== meta) {
    r._meta = meta;
    const m = r.querySelector(".meta");
    m.innerHTML = meta;
    m.title = it.message || "";
  }
  if (r.dataset.s !== it.status) {
    const first = !r.dataset.s;
    r.dataset.s = it.status;
    r.querySelector(".chip span").textContent = STATUS[it.status] || it.status;
    if (!first) {
      const c = r.querySelector(".chip");
      c.classList.remove("pop");
      void c.offsetWidth;
      c.classList.add("pop");
    }
  }
}

function renderSend() {
  const b = $("btn-send");
  const n = S.items.filter((i) => TODO.has(i.status)).length;
  const [done, total] = S.progress;
  b.classList.toggle("busy", S.busy);
  if (S.busy) {
    $("send-text").textContent = total && done < total ? `Envoi… ${done + 1}/${total}` : "Vérification…";
    $("send-fill").style.width = total ? `${(done / total) * 100}%` : "100%";
  } else {
    $("send-text").textContent = n > 1 ? `Envoyer les ${n}` : "Envoyer";
    $("send-fill").style.width = "0";
  }
  b.disabled = !S.busy && !n;
}

function renderDest() {
  comboDir.setOptions(S.dirs, S.favoriteDirs);
  comboLabel.setOptions(S.labels, S.favoriteLabels);
  comboDir.setValue(S.dest.dir);
  comboLabel.setValue(S.dest.label);
  $("opt-start").checked = S.dest.start;
  $("opt-clear").checked = S.dest.clear;
  const when = !S.configured ? ""
    : S.refreshing ? "Actualisation des listes…"
    : S.cacheTime ? `Listes actualisées le ${S.cacheTime}` : "Listes pas encore actualisées";
  const rb = $("btn-refresh");
  rb.title = `Actualiser les dossiers et étiquettes (F5)${when ? `\n${when}` : ""}`;
  rb.classList.toggle("spinning", S.refreshing);
}

function renderWatch() {
  const w = S.watch;
  $("watch-on").checked = w.enabled;
  $("watch-auto").checked = w.autoSend;
  document.querySelector(".watch").classList.toggle("on", w.enabled);
  const p = $("watch-path");
  p.textContent = w.folder || "Téléchargements";
  p.title = `${w.folder}\nCliquer pour changer de dossier`;
}

// -- liste déroulante de verre, avec favoris -------------------------------------- //
class Combo {
  constructor(root, isDir, placeholder) {
    this.root = root;
    this.isDir = isDir;
    this.options = [];
    this.favs = [];
    this.value = "";
    this.visible = [];
    this.active = -1;
    this.filtering = false;
    root.innerHTML = `<div class="box"><input spellcheck="false" placeholder="${esc(placeholder)}">
      <button class="star" type="button">${icon("star")}</button>
      <button class="chev" type="button" tabindex="-1" title="Afficher la liste">${icon("chev")}</button></div>
      <div class="pop glass"></div>`;
    this.input = root.querySelector("input");
    this.pop = root.querySelector(".pop");
    this.star = root.querySelector(".star");
    this.input.addEventListener("focus", () => this.open(false));
    this.input.addEventListener("click", () => this.isOpen() || this.open(false));
    this.input.addEventListener("input", () => { this.open(true); this.updateStar(); });
    this.input.addEventListener("keydown", (e) => this.key(e));
    this.input.addEventListener("blur", () => setTimeout(() => {
      if (this.root.contains(document.activeElement)) return;
      this.close();
      this.commit(this.input.value);
      this.showEnd();
    }, 100));
    root.querySelector(".chev").addEventListener("mousedown", (e) => {
      e.preventDefault();
      if (this.isOpen()) this.close();
      else { this.input.focus(); this.open(false); }
    });
    this.star.addEventListener("mousedown", (e) => e.preventDefault());
    this.star.addEventListener("click", () => this.toggleFav(this.input.value));
    this.pop.addEventListener("mousedown", (e) => e.preventDefault()); // le focus reste dans le champ
  }
  isOpen() { return this.root.classList.contains("open"); }
  setOptions(options, favs) {
    const key = JSON.stringify([options, favs]);
    if (key === this.key_) return;
    this.key_ = key;
    this.options = options;
    this.favs = favs;
    this.updateStar();
    if (this.isOpen()) this.open(this.filtering);
  }
  setValue(v) {
    this.value = v;
    if (document.activeElement !== this.input) this.input.value = v;
    this.updateStar();
    this.showEnd();
  }
  open(filter) {
    this.filtering = filter;
    const q = filter ? this.input.value.trim().toLowerCase() : "";
    const match = (v) => !q || v.toLowerCase().includes(q);
    const favs = this.favs.filter(match);
    const rest = this.options.filter((v) => !this.favs.includes(v) && match(v));
    this.visible = [...favs, ...rest];
    this.optEls = [];
    this.pop.replaceChildren();
    if (!this.visible.length) {
      const msg = this.options.length ? "Aucune correspondance : la valeur saisie sera utilisée"
        : this.isDir ? "Aucun dossier connu : actualisez ou saisissez un chemin"
        : "Aucune étiquette connue : saisissez-en une";
      this.pop.append(el("div", "none", esc(msg)));
    }
    this.visible.forEach((v, i) => {
      if (i === favs.length && favs.length && rest.length) this.pop.append(el("div", "sep-line"));
      const o = el("div", "opt", `<span></span><button class="fav" type="button" tabindex="-1">${icon("star")}</button>`);
      this.label(o.firstChild, v);
      o.title = v;
      const f = o.querySelector(".fav");
      const on = this.favs.includes(v);
      f.classList.toggle("on", on);
      f.title = on ? "Retirer des favoris" : "Ajouter aux favoris";
      o.addEventListener("click", (e) => (e.target.closest(".fav") ? this.toggleFav(v) : this.pick(v)));
      o.addEventListener("mousemove", () => this.setActive(i, false));
      this.pop.append(o);
      this.optEls.push(o);
    });
    this.setActive(this.visible.indexOf(this.input.value.trim()), true);
    this.root.classList.add("open");
  }
  // Un chemin long se raccourcit par la gauche : le dossier final reste toujours lisible.
  label(span, v) {
    const cut = this.isDir ? v.replace(/\/+$/, "").lastIndexOf("/") : -1;
    if (cut <= 0) { span.textContent = v || "(aucune)"; return; }
    const parent = el("i", "parent");
    parent.textContent = `\u200e${v.slice(0, cut + 1)}\u200e`; // marques LTR : les « / » restent en place malgré direction:rtl
    const leaf = el("b", "leaf");
    leaf.textContent = v.slice(cut + 1);
    span.replaceChildren(parent, leaf);
  }
  // Champ au repos : on montre la fin du chemin, la partie qui distingue les dossiers.
  showEnd() {
    if (document.activeElement !== this.input) this.input.scrollLeft = this.input.scrollWidth;
  }
  close() { this.root.classList.remove("open"); }
  setActive(i, scroll) {
    this.active = i;
    this.optEls.forEach((o, j) => o.classList.toggle("active", j === i));
    if (scroll && this.optEls[i]) this.optEls[i].scrollIntoView({ block: "nearest" });
  }
  key(e) {
    const n = this.visible.length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!this.isOpen()) return this.open(false);
      if (!n) return;
      const d = e.key === "ArrowDown" ? 1 : -1;
      this.setActive(this.active < 0 ? (d > 0 ? 0 : n - 1) : (this.active + d + n) % n, true);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (this.isOpen() && this.active >= 0) this.pick(this.visible[this.active]);
      else { this.close(); this.commit(this.input.value); this.input.blur(); }
    } else if (e.key === "Escape") {
      if (this.isOpen()) { e.preventDefault(); e.stopPropagation(); this.close(); }
      this.input.value = this.value;
      this.updateStar();
    } else if (e.key === "Tab") this.close();
  }
  pick(v) {
    this.input.value = v;
    this.close();
    this.commit(v);
    this.input.blur();
    this.showEnd();
  }
  commit(v) {
    v = v.trim();
    this.input.value = v;
    if (v !== this.value) {
      this.value = v;
      saveDest();
    }
    this.updateStar();
  }
  updateStar() {
    const v = this.input.value.trim();
    const on = !!v && this.favs.includes(v);
    this.star.classList.toggle("on", on);
    this.star.disabled = !v;
    this.star.title = on ? "Retirer des favoris" : "Ajouter aux favoris";
  }
  async toggleFav(v) {
    v = v.trim();
    if (!v) return;
    const on = await invoke("toggle_favorite", { dir: this.isDir, value: v });
    const s = this.star;
    s.classList.remove("pop");
    void s.offsetWidth;
    if (on) toast("ok", `« ${v} » ajouté aux favoris`, 2200);
  }
}

const comboDir = new Combo($("combo-dir"), true, "Dossier par défaut de la seedbox");
const comboLabel = new Combo($("combo-label"), false, "Sans étiquette");

function saveDest() {
  invoke("set_destination", {
    dir: comboDir.value, label: comboLabel.value,
    start: $("opt-start").checked, clear: $("opt-clear").checked,
  });
}
$("opt-start").addEventListener("change", saveDest);
$("opt-clear").addEventListener("change", saveDest);

// -- actions -------------------------------------------------------------------- //
function reportAdd(r) {
  if (!r) return;
  if (r.errors.length) {
    toast("warn", r.errors.length === 1 ? r.errors[0] : `${r.errors[0]} (+${r.errors.length - 1} autre(s))`, 6000);
  } else if (!r.added && r.skipped) {
    toast("info", r.skipped > 1 ? `Ces ${r.skipped} éléments sont déjà dans la liste` : "Déjà dans la liste");
  } else if (!r.added) {
    toast("info", "Aucun fichier .torrent ni lien magnet trouvé");
  }
}

async function addEntries(entries) {
  if (entries.length) reportAdd(await invoke("add_entries", { entries }));
}

function extractLinks(text) {
  return (text || "").split(/\r?\n/)
    .flatMap((line) => line.trim().split(/\s+(?=magnet:|https?:\/\/)/i))
    .map((s) => s.trim().replace(/^"|"$/g, ""))
    .filter((s) => /^(magnet:\?|https?:\/\/)/i.test(s) || /\.torrent$/i.test(s));
}

async function pasteLinks(text) {
  const links = extractLinks(text);
  if (links.length) await addEntries(links);
  else toast("info", "Le presse-papiers ne contient aucun lien magnet");
}

const pickTorrents = async () => reportAdd(await invoke("pick_torrents"));

function refresh() {
  if (!S.configured) openSettings(true);
  else invoke("refresh");
}

function sendAll() {
  if (!S.configured) return openSettings(true);
  if (!S.busy && S.items.some((i) => TODO.has(i.status))) invoke("send_all");
}

$("btn-add").addEventListener("click", pickTorrents);
$("btn-browse").addEventListener("click", pickTorrents);
$("btn-paste").addEventListener("click", async () => pasteLinks(await invoke("read_clipboard")));
$("btn-clear").addEventListener("click", (e) => {
  const done = S.items.some((i) => i.status === "ok" || i.status === "sent");
  if (e.shiftKey) invoke("clear_items", { onlyDone: false });
  else if (done) invoke("clear_items", { onlyDone: true });
  else if (S.items.length) toast("info", "Aucun élément envoyé à retirer · Maj+clic pour tout retirer", 3500);
});
$("btn-send").addEventListener("click", sendAll);
$("btn-refresh").addEventListener("click", refresh);
$("link").addEventListener("click", refresh);

$("watch-on").addEventListener("change", () => saveWatch());
$("watch-auto").addEventListener("change", () => saveWatch());
$("watch-path").addEventListener("click", async (e) => {
  e.preventDefault();
  const folder = await invoke("pick_folder");
  if (folder) saveWatch(folder);
});
function saveWatch(folder) {
  invoke("set_watch", { enabled: $("watch-on").checked, folder: folder ?? S.watch.folder, autoSend: $("watch-auto").checked });
}

// -- réglages ---------------------------------------------------------------------- //
const form = $("form-settings");
const seg = $("theme-seg");
function moveLens() {
  const radios = [...seg.querySelectorAll("input")];
  seg.style.setProperty("--i", Math.max(0, radios.findIndex((r) => r.checked)));
}
seg.addEventListener("change", () => {
  moveLens();
  applyTheme(form.querySelector("input[name=theme]:checked").value); // aperçu immédiat
});

async function openSettings(first) {
  const dlg = $("dlg-settings");
  if (dlg.open) return;
  const s = await invoke("get_settings");
  form.url.value = s.url;
  form.username.value = s.username;
  form.password.value = s.password;
  form.password.type = "password";
  $("reveal").classList.remove("on");
  form.verify_ssl.checked = s.verify_ssl;
  form.auto_refresh.checked = s.auto_refresh;
  form.timeout.value = s.timeout;
  form.update_check.checked = s.update_check;
  (form.querySelector(`input[name=theme][value="${s.theme}"]`) || form.querySelector("input[name=theme]")).checked = true;
  moveLens();
  $("settings-intro").hidden = !first;
  setResult("", "");
  closeDialogs();
  dlg.showModal();
  if (first || !s.url) form.url.focus();
}

function readSettings() {
  return {
    url: form.url.value.trim(),
    username: form.username.value.trim(),
    password: form.password.value,
    verify_ssl: form.verify_ssl.checked,
    auto_refresh: form.auto_refresh.checked,
    timeout: parseInt(form.timeout.value, 10) || 30,
    theme: form.querySelector("input[name=theme]:checked")?.value || "system",
    update_check: form.update_check.checked,
  };
}

function setResult(kind, text) {
  const r = $("settings-result");
  r.className = `result ${kind}`;
  r.textContent = text;
}

$("reveal").addEventListener("click", () => {
  const show = form.password.type === "password";
  form.password.type = show ? "text" : "password";
  $("reveal").classList.toggle("on", show);
});

$("btn-test").addEventListener("click", async () => {
  const s = readSettings();
  if (!s.url) return setResult("err", "Indiquez l'adresse de ruTorrent.");
  const b = $("btn-test");
  b.classList.add("spin");
  setResult("", "Connexion à la seedbox…");
  try {
    setResult("ok", `✓  ${await invoke("test_connection", { s })}`);
  } catch (e) {
    setResult("err", String(e));
  } finally {
    b.classList.remove("spin");
  }
});

form.addEventListener("submit", async (e) => {
  if (e.submitter?.value !== "save") return; // fermeture
  e.preventDefault();
  const s = readSettings();
  if (!s.url) return setResult("err", "L'adresse de ruTorrent est obligatoire.");
  try {
    await invoke("save_settings", { s });
    $("dlg-settings").close("save");
    toast("ok", "Réglages enregistrés");
  } catch (err) {
    setResult("err", String(err));
  }
});
$("dlg-settings").addEventListener("close", () => S && applyTheme(S.theme));

// -- intégration ---------------------------------------------------------------------- //
function stat(id, cls, text) {
  const s = $(id);
  s.className = `stat ${cls}`;
  s.querySelector("em").textContent = text;
}

async function renderIntegration() {
  const st = await invoke("integration_status");
  $("int-summary").textContent = st.summary;
  const other = st.torrent_owner && st.torrent_owner !== "TorrentUploader.torrent";
  stat("st-torrent", st.torrent_active ? "on" : st.registered ? "partial" : "",
    st.torrent_active ? "Actif" : st.registered && other ? "Autre programme" : "Inactif");
  stat("st-magnet", st.magnet_active ? "on" : st.registered ? "partial" : "", st.magnet_active ? "Actif" : "Inactif");
  stat("st-host", st.host_ok ? "on" : st.host_declared.length ? "partial" : "",
    st.host_ok ? "Prête" : st.host_browsers.length ? "À activer" : "Aucun navigateur");
  const note = $("int-foreign");
  note.hidden = !st.foreign;
  if (st.foreign) note.textContent = `Une autre copie de Torrent Uploader est enregistrée (${st.foreign_program}). « Activer » fera de cette copie-ci celle qu'utilisent Windows et l'extension.`;
  $("int-register").textContent = st.registered && st.up_to_date ? "Réactiver" : "Activer";
  $("int-unregister").disabled = !st.installed;
  for (const id of ["int-register", "int-unregister", "int-defaults"]) if (!st.supported) $(id).disabled = true;
}

function showLog(lines, err) {
  const log = $("int-log");
  log.replaceChildren(...lines.map((l, i) => {
    const li = el("li", err ? "err" : "");
    li.textContent = l;
    li.style.animationDelay = `${i * 40}ms`;
    return li;
  }));
}

async function openIntegration(focusExtension) {
  closeDialogs();
  showLog([]);
  $("int-token").textContent = "••••••••••••••••";
  await renderIntegration();
  if (U) renderExt(U.ext);
  $("dlg-integration").showModal();
  if (focusExtension === true) {
    const box = $("ext-box");
    box.scrollIntoView({ block: "center", behavior: "smooth" });
    box.classList.remove("flash");
    void box.offsetWidth;
    box.classList.add("flash");
  }
}

function renderExt(ext) {
  if (!ext) return;
  $("ext-dir").textContent = ext.dir;
  $("ext-dir").title = ext.dir;
  const seen = ext.seen;
  const badge = $("ext-badge");
  let state, cls = "", label = "", steps = true;
  if (!seen) {
    state = "Aucune extension ne s'est encore signalée. Pour l'installer, chargez ce dossier dans le navigateur :";
  } else if (seen.managed) {
    [cls, label, steps] = ["on", "Mise à jour automatique", false];
    state = seen.version === ext.bundled
      ? `Extension ${seen.version} chargée depuis ce dossier : elle suit les mises à jour de l'application.`
      : `Extension ${seen.version} chargée depuis ce dossier : elle passera d'elle-même à la version ${ext.bundled}.`;
  } else {
    [cls, label] = ["partial", "Autre dossier"];
    state = `Extension ${seen.version} chargée depuis un autre dossier : elle ne se mettra pas à jour toute seule. Chargez plutôt celui-ci :`;
  }
  $("ext-state").textContent = state;
  badge.className = cls;
  badge.textContent = label;
  $("ext-steps").hidden = !steps;
}
$("ext-copy").addEventListener("click", async () => {
  if (!U) return;
  await navigator.clipboard.writeText(U.ext.dir);
  toast("ok", "Chemin du dossier copié", 2000);
});
$("ext-open").addEventListener("click", () => invoke("open_extension_folder"));

$("int-register").addEventListener("click", async (e) => {
  const b = e.currentTarget;
  b.classList.add("spin");
  try {
    showLog(await invoke("integration_register"));
    toast("ok", "Intégration activée");
  } catch (err) {
    showLog([String(err)], true);
  } finally {
    b.classList.remove("spin");
    renderIntegration();
  }
});

let confirmTimer = 0;
$("int-unregister").addEventListener("click", async (e) => {
  const b = e.currentTarget;
  if (!b.classList.contains("confirm")) {
    b.classList.add("confirm");
    b.textContent = "Confirmer le retrait";
    confirmTimer = setTimeout(() => { b.classList.remove("confirm"); b.textContent = "Retirer"; }, 4000);
    return;
  }
  clearTimeout(confirmTimer);
  b.classList.remove("confirm");
  b.textContent = "Retirer";
  showLog(await invoke("integration_unregister"));
  renderIntegration();
});
$("int-defaults").addEventListener("click", () => invoke("open_default_apps"));
$("int-shortcut").addEventListener("click", async () => {
  try {
    await invoke("create_shortcut");
    toast("ok", "Raccourci créé sur le Bureau : vous pouvez y déposer des .torrent");
  } catch (err) {
    toast("error", String(err), 6000);
  }
});
$("int-token").addEventListener("click", () => { $("int-token").textContent = info.token; });
$("int-copy").addEventListener("click", async () => {
  await navigator.clipboard.writeText(info.token);
  toast("ok", "Jeton copié", 2000);
});
$("int-data").addEventListener("click", () => invoke("open_data_folder"));

// -- mises à jour ------------------------------------------------------------------------ //
let U = null;            // état publié par le module de mise à jour
let wantResult = false;  // recherche lancée depuis les réglages : ouvrir la fenêtre si trouvée
let notesFor = "";

const updBusy = (u) => u.phase === "downloading" || u.phase === "installing";
const updPct = (u) => (u.progress[1] ? Math.min(100, Math.floor((u.progress[0] * 100) / u.progress[1])) : 0);

function renderUpdate(u) {
  U = u;
  const busy = updBusy(u);
  $("upd-pill").hidden = !(u.available || busy);
  $("upd-pill-text").textContent = u.phase === "installing" ? "Installation…"
    : busy ? `Téléchargement ${updPct(u)} %` : `Version ${u.latest?.version} disponible`;
  $("set-upd-status").textContent = u.phase === "checking" ? "Recherche…"
    : u.available ? `Version ${u.latest.version} disponible`
    : u.phase === "uptodate" ? `À jour (${u.current})`
    : u.error ? "Vérification impossible" : `Version ${u.current}`;
  $("set-upd-status").title = u.error || (u.checked ? `Dernière vérification : ${u.checked}` : "");
  $("btn-upd-check").classList.toggle("spin", u.phase === "checking");
  if ($("dlg-update").open) fillUpdate();
  if ($("dlg-integration").open) renderExt(u.ext);
  if (wantResult && u.phase !== "checking") {
    wantResult = false;
    if (u.available) openUpdate();
    else if (u.phase === "uptodate") toast("ok", `Vous avez la dernière version (${u.current}).`, 3000);
  }
}

/** Notes de version (Markdown de GitHub) : la partie française, en HTML simple. */
function renderNotes(md) {
  const parts = String(md || "").split(/^\s*---\s*$/m);
  const text = (parts.length > 1 ? parts[parts.length - 1] : parts[0]).trim();
  const inline = (s) => esc(s)
    .replace(/\*\*(.+?)\*\*/g, "<b>$1</b>").replace(/\*([^*]+)\*/g, "<i>$1</i>")
    .replace(/`([^`]+)`/g, "<code>$1</code>").replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");
  const out = [];
  let list = null, para = null;
  const flush = () => {
    if (list) out.push(`<ul>${list.map((x) => `<li>${x}</li>`).join("")}</ul>`);
    if (para) out.push(`<p>${para.join(" ")}</p>`);
    list = para = null;
  };
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trimEnd();
    if (/^\s*\|/.test(line)) { flush(); continue; }           // tableaux : omis
    const li = /^\s*[-*]\s+(.*)$/.exec(line);
    if (li) { if (para) flush(); (list = list || []).push(inline(li[1])); continue; }
    if (list && /^\s{2,}\S/.test(line)) { list[list.length - 1] += " " + inline(line.trim()); continue; }
    if (!line.trim()) { flush(); continue; }
    const h = /^#{1,6}\s+(.*)$/.exec(line);
    if (h) { flush(); out.push(`<h4>${inline(h[1])}</h4>`); continue; }
    if (list) flush();
    (para = para || []).push(inline(line.trim()));
  }
  flush();
  return out.join("");
}

function fillUpdate() {
  const u = U;
  if (!u) return;
  const busy = updBusy(u);
  $("upd-title").textContent = u.available ? `Torrent Uploader ${u.latest.version}` : "Mise à jour";
  $("upd-intro").textContent = u.available
    ? `Une nouvelle version est disponible (vous avez la ${u.current}). L'application la télécharge depuis GitHub, vérifie son empreinte puis redémarre : la file d'attente et les réglages sont conservés, et l'extension suit.`
    : u.phase === "checking" ? "Recherche d'une nouvelle version…"
    : u.phase === "uptodate" ? `Vous avez la dernière version (${u.current}).` : `Version installée : ${u.current}.`;
  const version = u.available ? u.latest.version : "";
  if (notesFor !== version) {
    notesFor = version;
    $("upd-notes").innerHTML = version ? renderNotes(u.latest.notes) : "";
  }
  $("upd-bar").hidden = !busy;
  $("upd-fill").style.width = `${u.phase === "installing" ? 100 : updPct(u)}%`;
  const r = $("upd-result");
  r.className = `result ${u.error ? "err" : ""}`;
  r.textContent = u.error ? u.error.charAt(0).toUpperCase() + u.error.slice(1)
    : u.phase === "installing" ? "Vérification et installation… l'application va redémarrer."
    : busy ? `Téléchargement… ${updPct(u)} %`
    : u.checked ? `Dernière vérification : ${u.checked}` : "";
  $("upd-go").hidden = !u.available;
  $("upd-go").disabled = busy;
  $("upd-go").classList.toggle("spin", busy);
  $("upd-recheck").hidden = u.available;
  $("upd-recheck").classList.toggle("spin", u.phase === "checking");
  $("upd-page").hidden = !(u.latest && u.latest.page);
}

function openUpdate() {
  closeDialogs();
  fillUpdate();
  $("dlg-update").showModal();
}
$("upd-pill").addEventListener("click", openUpdate);
$("upd-go").addEventListener("click", () => {
  invoke("update_install").catch((e) => toast("warn", String(e), 6000));
});
$("upd-recheck").addEventListener("click", () => invoke("update_check"));
$("upd-page").addEventListener("click", () => invoke("open_release_page", { url: U?.latest?.page || null }));
$("btn-upd-check").addEventListener("click", () => {
  wantResult = true;
  invoke("update_check");
});

function closeDialogs() {
  document.querySelectorAll("dialog[open]").forEach((d) => d.close());
}
$("btn-settings").addEventListener("click", () => openSettings(false));
$("btn-integration").addEventListener("click", openIntegration);

// -- fenêtre, clavier, dépôt ----------------------------------------------------------- //
const W = T.window.getCurrentWindow();
$("win-min").addEventListener("click", () => W.minimize());
$("win-max").addEventListener("click", () => W.toggleMaximize());
$("win-close").addEventListener("click", () => W.close());

document.addEventListener("keydown", (e) => {
  const dlg = document.querySelector("dialog[open]");
  const k = e.key.toLowerCase();
  if (e.key === "F5" || (e.ctrlKey && k === "r")) { e.preventDefault(); if (!dlg) refresh(); }
  else if (e.ctrlKey && k === "o") { e.preventDefault(); if (!dlg) pickTorrents(); }
  else if (e.ctrlKey && e.key === "Enter") { e.preventDefault(); if (!dlg) sendAll(); }
  else if (e.ctrlKey && e.key === ",") { e.preventDefault(); openSettings(false); }
  else if (e.ctrlKey && (k === "p" || k === "f" || k === "u" || k === "j")) e.preventDefault();
});

document.addEventListener("paste", (e) => {
  if (e.target.closest("input, textarea") || document.querySelector("dialog[open]")) return;
  e.preventDefault();
  pasteLinks(e.clipboardData.getData("text"));
});

document.addEventListener("contextmenu", (e) => {
  if (!e.target.closest("input")) e.preventDefault();
});

document.addEventListener("pointermove", (e) => { // reflet qui suit le pointeur
  const b = e.target.closest?.(".btn, .send");
  if (!b) return;
  const r = b.getBoundingClientRect();
  b.style.setProperty("--mx", `${e.clientX - r.left}px`);
  b.style.setProperty("--my", `${e.clientY - r.top}px`);
}, { passive: true });

function showDrop(on) {
  $("drop").classList.toggle("show", on);
}
T.webview.getCurrentWebview().onDragDropEvent(({ payload: p }) => {
  if (p.type === "enter" || p.type === "over") showDrop(true);
  else if (p.type === "drop") {
    showDrop(false);
    if (p.paths?.length) addEntries(p.paths);
  } else showDrop(false);
});

// -- démarrage ---------------------------------------------------------------------------- //
async function boot() {
  const root = document.documentElement;
  root.classList.add("boot");
  const [i, st] = await Promise.all([invoke("app_info"), invoke("get_state")]);
  info = i;
  if (info.backdrop === "none") root.classList.add("solid");
  $("ver").textContent = `Torrent Uploader ${info.version}`;
  $("int-port").textContent = info.port;
  await T.event.listen("state", (e) => render(e.payload));
  await T.event.listen("toast", (e) => toast(e.payload.level, e.payload.text));
  await T.event.listen("update", (e) => renderUpdate(e.payload));
  await T.event.listen("panel", (e) => { if (e.payload === "extension") openIntegration(true); });
  render(st);
  renderUpdate(await invoke("update_state"));
  if (info.justUpdated) setTimeout(() => toast("ok", `Torrent Uploader ${info.version} est installé.`, 6000), 600);
  requestAnimationFrame(() => requestAnimationFrame(() => {
    root.classList.remove("boot");
    invoke("ready");
  }));
  if (!info.serverOk) {
    toast("warn", `Le port ${info.port} est occupé par un autre programme : l'extension et le double-clic ne joindront pas cette fenêtre.`, 9000);
  }
  if (!st.configured) setTimeout(() => openSettings(true), 400);
}

boot().catch((e) => {
  console.error(e);
  invoke("ready").catch(() => {});
});
