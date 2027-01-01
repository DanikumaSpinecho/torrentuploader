// Page d'options : comportement de la capture et connexion manuelle de secours.

const DEFAULTS = { autoCapture: true, removeAfterImport: false, notify: true, token: "", port: 38471 };
const TOGGLES = ["autoCapture", "removeAfterImport", "notify"];
const $ = (id) => document.getElementById(id);

/** a plus récente que b ? (« 3.0.10 » > « 3.0.9 ») */
function newer(a, b) {
  const p = (v) => String(v || "").split(".").map((x) => parseInt(x, 10) || 0);
  const [x, y] = [p(a), p(b)];
  for (let i = 0; i < 3; i++) if ((x[i] || 0) !== (y[i] || 0)) return (x[i] || 0) > (y[i] || 0);
  return false;
}

/** Conseil de mise à jour : { text, action: "reload" | "howto" | null, label, urgent }. */
function advice(self, bundled) {
  if (!self) return null;
  if (self.disk && self.disk !== self.version) {
    return { text: `La version ${self.disk} de l'extension est installée : rechargez-la pour l'utiliser.`,
      action: "reload", label: "Recharger l'extension", urgent: true };
  }
  if (self.managed) {
    return { text: `Version ${self.version}. L'extension se met à jour toute seule, en même temps que l'application.`, action: null };
  }
  if (bundled && newer(bundled, self.version)) {
    return { text: `L'application fournit la version ${bundled}. Chargez l'extension depuis le dossier de l'application : elle se mettra ensuite à jour toute seule.`,
      action: "howto", label: "Voir comment", urgent: true };
  }
  return { text: `Version ${self.version}, chargée depuis un dossier que l'application ne gère pas : elle ne se mettra pas à jour toute seule.`,
    action: "howto", label: "Voir comment" };
}

async function adviceAction(kind) {
  if (kind === "reload") await chrome.runtime.sendMessage({ type: "reloadSelf" }).catch(() => null);
  else await chrome.runtime.sendMessage({ type: "show", panel: "extension" }).catch(() => null);
}

function show(level, state, detail) {
  $("dot").className = "dot " + level;
  $("state").textContent = state;
  $("detail").textContent = detail || "";
}

async function diagnose() {
  show("", "Vérification…", "");
  let report;
  try {
    report = await chrome.runtime.sendMessage({ type: "diagnose" });
  } catch (_) {
    return show("err", "Extension en erreur", "Rechargez l'extension depuis chrome://extensions.");
  }
  const { native, http, self } = report || {};
  const a = advice(self, (native && native.extension) || (http && http.extension));
  if (a) {
    $("upd-text").textContent = a.text;
    $("upd-row").hidden = !a.action;
    $("upd-action").textContent = a.label || "";
    $("upd-action").dataset.kind = a.action || "";
  }
  if (native && native.ok) {
    return show("ok", "Liaison automatique active",
      native.running
        ? `Torrent Uploader ${native.version || ""} est ouvert.`
        : "L'application est fermée : elle se lancera toute seule au premier envoi.");
  }
  if (http && http.ok) {
    return show("ok", "Connexion manuelle active", "L'application répond avec le jeton saisi.");
  }
  if (http && http.status === 403) {
    return show("err", "Jeton refusé", "Recopiez le jeton affiché par l'application.");
  }
  if (http) {
    return show("warn", "Application fermée",
      "Connexion manuelle : ouvrez Torrent Uploader. La liaison automatique n'est pas activée ("
      + ((native && native.error) || "hôte introuvable") + ").");
  }
  show("err", "Liaison non activée",
    "Activez l'intégration dans l'application (détail : " + ((native && native.error) || "hôte introuvable") + ").");
}

async function load() {
  const cfg = await chrome.storage.local.get(DEFAULTS);
  for (const key of TOGGLES) {
    $(key).checked = !!cfg[key];
    $(key).addEventListener("change", () => chrome.storage.local.set({ [key]: $(key).checked }));
  }
  $("token").value = cfg.token || "";
  $("port").value = cfg.port || DEFAULTS.port;
  $("test").addEventListener("click", diagnose);
  $("upd-action").addEventListener("click", () => adviceAction($("upd-action").dataset.kind));
  $("retry").addEventListener("click", () => queueAction("flush"));
  $("clear-outbox").addEventListener("click", () => queueAction("clearOutbox"));
  $("clear-hist").addEventListener("click", () => queueAction("clearHistory"));
  chrome.storage.onChanged.addListener(counts);
  counts();
  $("save").addEventListener("click", save);
  diagnose();
}

async function save() {
  const port = parseInt($("port").value, 10);
  const message = $("saved");
  if (!Number.isInteger(port) || port < 1024 || port > 65535) {
    message.textContent = "Port invalide (1024 à 65535).";
    message.className = "msg err";
    return;
  }
  await chrome.storage.local.set({ token: $("token").value.trim(), port });
  message.textContent = "Enregistré.";
  message.className = "msg ok";
  diagnose();
}

async function counts() {
  const { outbox = [], history = [] } = await chrome.storage.local.get(["outbox", "history"]);
  $("outbox-count").textContent = outbox.length;
  $("hist-count").textContent = history.length;
  $("retry").disabled = $("clear-outbox").disabled = !outbox.length;
  $("clear-hist").disabled = !history.length;
}

async function queueAction(type) {
  const r = await chrome.runtime.sendMessage({ type }).catch(() => null);
  const m = $("queue-msg");
  m.textContent = (r && r.message) || (r && r.ok ? "Fait." : "Action impossible.");
  m.className = "msg " + (r && r.ok ? "ok" : "warn");
  counts();
}

load();
