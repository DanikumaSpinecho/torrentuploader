// Test de bout en bout des mises à jour, sans GitHub ni registre :
//
//  1. Extension : chargée depuis une copie marquée « tenue par l'application », elle
//     doit voir une nouvelle version apparaître sur le disque, ne pas se recharger tant
//     qu'une de ses pages est ouverte, puis se recharger. Le rechargement n'est possible
//     que pour une extension chargée normalement (--load-extension, comme « Charger
//     l'extension non empaquetée ») : Chrome n'accepte plus cette option, Edge si.
//     Une extension chargée par le débogueur est désactivée par chrome.runtime.reload().
//  2. Application : une copie de l'exécutable, dans un dossier et avec des données
//     temporaires, interroge une fausse publication locale. Une empreinte fausse doit
//     être rejetée sans rien toucher ; la bonne doit aboutir au remplacement du
//     programme et à son redémarrage.
//
//   node tests/e2e/update.mjs <TorrentUploader.exe> [--headful]

import { spawn, execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch, attachServiceWorker, evaluate, sleep } from './cdp.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..');
const EXE = resolve(process.argv[2] || join(ROOT, 'src-tauri', 'target', 'release', 'TorrentUploader.exe'));
const HEADLESS = !process.argv.includes('--headful');
const EXT_ID = 'ejbkdabahogcncpmabcgmenfmefokgjj';
const EDGE = [process.env.EDGE_PATH, 'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files/Microsoft/Edge/Application/msedge.exe'].filter(Boolean).find((p) => existsSync(p));
const VERSION = /^version = "(.+)"/m.exec(readFileSync(join(ROOT, 'src-tauri', 'Cargo.toml'), 'utf8'))[1];
const results = [];
const tmp = mkdtempSync(join(tmpdir(), 'tu-maj-'));

function check(name, ok, detail = '') {
  results.push({ name, ok: !!ok });
  const d = typeof detail === 'string' ? detail : JSON.stringify(detail);
  console.log(`${ok ? '[OK]   ' : '[ECHEC]'} ${name}${d && !ok ? '  ' + d : ''}`);
}
const sha = (b) => createHash('sha256').update(b).digest('hex');
async function poll(fn, until, timeoutMs = 20000, every = 300) {
  const end = Date.now() + timeoutMs;
  let v;
  while (Date.now() < end) {
    try { v = await fn(); if (until(v)) return v; } catch (_) { v = undefined; }
    await sleep(every);
  }
  return v;
}
function freePort() {
  return new Promise((res) => { const s = net.createServer(); s.listen(0, '127.0.0.1', () => { const p = s.address().port; s.close(() => res(p)); }); });
}
function pidListening(port) {
  const out = execFileSync('netstat', ['-ano', '-p', 'tcp'], { encoding: 'utf8' });
  const line = out.split(/\r?\n/).find((l) => l.includes(`127.0.0.1:${port} `) && l.includes('LISTENING'));
  return line ? Number(line.trim().split(/\s+/).pop()) : null;
}
const alive = (pid) => { try { process.kill(pid, 0); return true; } catch (_) { return false; } };

// ---------------------------------------------------------------------------
//  1. Extension
// ---------------------------------------------------------------------------
async function extensionPart() {
  const ext = join(tmp, 'extension');
  cpSync(join(ROOT, 'chrome-extension'), ext, { recursive: true });
  writeFileSync(join(ext, 'geree-par-application.json'), '{}');
  const browser = await launch({ headless: HEADLESS, exe: EDGE, extraArgs: [`--load-extension=${ext}`],
    prefs: { extensions: { ui: { developer_mode: true } } } });
  try {
    let id = EXT_ID;
    let sw = await attachServiceWorker(browser, id, 10000).catch(() => null);
    const normal = !!sw;   // chargée comme par l'utilisateur
    if (!sw) {
      id = (await browser.send('Extensions.loadUnpacked', { path: ext })).id;
      sw = await attachServiceWorker(browser, id);
    }
    check('extension : chargée depuis le dossier « tenu par l\'application »', id === EXT_ID, id);
    const { targetId } = await browser.send('Target.createTarget', { url: `chrome-extension://${id}/options.html` });
    const { sessionId: pg } = await browser.send('Target.attachToTarget', { targetId, flatten: true });
    await sleep(800);
    const status = () => evaluate(browser, pg, `return await chrome.runtime.sendMessage({type: 'status'});`);
    let st = await status();
    check('extension : se sait tenue à jour par l\'application', st?.self?.managed === true && st.self.disk === VERSION, st?.self);

    // une nouvelle version arrive sur le disque (comme après une mise à jour de l'application)
    writeFileSync(join(ext, 'sw.js'), readFileSync(join(ext, 'sw.js'), 'utf8') + '\nglobalThis.__tuE2E = "nouvelle";\n');
    const manifest = JSON.parse(readFileSync(join(ext, 'manifest.json'), 'utf8'));
    manifest.version = '9.9.9';
    writeFileSync(join(ext, 'manifest.json'), JSON.stringify(manifest, null, 2));
    st = await status();
    check('extension : lit la nouvelle version sur le disque', st?.self?.disk === '9.9.9' && st.self.version === VERSION, st?.self);

    // page de l'extension ouverte : pas de rechargement sous les yeux de l'utilisateur
    await evaluate(browser, sw, `await chrome.alarms.create('tu-selfcheck', {when: Date.now() + 100}); return 1;`);
    await sleep(2500);
    const still = await evaluate(browser, sw, `return chrome.runtime.getManifest().version;`).catch(() => 'rechargée');
    check('extension : attend que ses pages soient fermées', still === VERSION, still);

    // pages fermées : elle se recharge d'elle-même
    if (!normal) {
      console.log('[--]     extension : rechargement non vérifiable avec ce navigateur (installez Edge)');
      return;
    }
    await browser.send('Target.closeTarget', { targetId });
    await sleep(500);
    await evaluate(browser, sw, `await chrome.alarms.create('tu-selfcheck', {when: Date.now() + 100}); return 1;`).catch(() => 0);
    const after = await poll(async () => {
      sw = await attachServiceWorker(browser, id, 3000);
      return evaluate(browser, sw, `return [chrome.runtime.getManifest().version, globalThis.__tuE2E || '', (await chrome.storage.local.get('selfReload')).selfReload];`);
    }, (v) => Array.isArray(v) && v[0] === '9.9.9', 20000, 700);
    check('extension : rechargée d\'elle-même avec les nouveaux fichiers', after?.[0] === '9.9.9' && after[1] === 'nouvelle', after);
    check('extension : rechargement consigné (garde-fou anti-boucle)', after?.[2]?.from === VERSION && after[2].to === '9.9.9', after?.[2]);
  } finally {
    await browser.close();
  }
}

// ---------------------------------------------------------------------------
//  2. Application
// ---------------------------------------------------------------------------
async function webview(port, timeoutMs = 25000) {
  const end = Date.now() + timeoutMs;
  while (Date.now() < end) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      const t = list.find((x) => x.type === 'page' && /tauri/.test(x.url));
      if (t) {
        const ws = new WebSocket(t.webSocketDebuggerUrl);
        await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
        let n = 0;
        const pending = new Map();
        ws.onmessage = (m) => { const d = JSON.parse(m.data); if (pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); } };
        const call = (method, params) => new Promise((res, rej) => {
          const i = ++n;
          pending.set(i, res);
          ws.send(JSON.stringify({ id: i, method, params }));
          setTimeout(() => { if (pending.delete(i)) rej(new Error('délai CDP')); }, 15000);
        });
        const ev = async (expr) => {
          const r = await call('Runtime.evaluate', { expression: `(async () => { ${expr} })()`, awaitPromise: true, returnByValue: true });
          if (r.result?.exceptionDetails) throw new Error(r.result.exceptionDetails.exception?.description || 'exception');
          return r.result?.result?.value;
        };
        await poll(() => ev('return !!window.__TAURI__;'), Boolean, 10000);
        return { ev, invoke: (cmd) => ev(`return await window.__TAURI__.core.invoke(${JSON.stringify(cmd)});`), close: () => ws.close() };
      }
    } catch (_) { /* pas encore prête */ }
    await sleep(400);
  }
  throw new Error('interface de l\'application injoignable');
}

async function appPart() {
  const inst = join(tmp, 'programme');
  const data = join(tmp, 'donnees');
  mkdirSync(inst);
  mkdirSync(data);
  const target = join(inst, 'TorrentUploader.exe');
  copyFileSync(EXE, target);
  const original = sha(readFileSync(target));
  // « nouvelle version » : le même programme, marqué par des octets en fin de fichier
  const fresh = Buffer.concat([readFileSync(EXE), Buffer.from('\0TU-MISE-A-JOUR-E2E\0')]);
  let digest = '0'.repeat(64);
  let downloads = 0;
  const srv = http.createServer((req, res) => {
    if (req.url === '/latest') {
      res.setHeader('Content-Type', 'application/json');
      return res.end(JSON.stringify({
        tag_name: 'v9.9.9', body: '**New**\n\n---\n\n**Nouveautés de la 9.9.9**\n\n- essai',
        html_url: 'https://github.com/DanikumaSpinecho/torrentuploader/releases/tag/v9.9.9',
        assets: [{ name: 'TorrentUploader.exe', size: fresh.length, digest: `sha256:${digest}`,
                   browser_download_url: `http://127.0.0.1:${srv.address().port}/dl` }],
      }));
    }
    if (req.url === '/dl') {
      downloads++;
      res.setHeader('Content-Length', fresh.length);
      return res.end(fresh);
    }
    res.statusCode = 404;
    res.end();
  });
  await new Promise((r) => srv.listen(0, '127.0.0.1', r));
  const ipc = await freePort();
  const dbg = await freePort();
  writeFileSync(join(data, 'config.json'), JSON.stringify({ url: 'http://127.0.0.1:9/rutorrent', auto_refresh: false, ipc_port: ipc, update_check: false }));
  const env = {
    ...process.env,
    TORRENT_UPLOADER_DATA_DIR: data,
    TORRENT_UPLOADER_UPDATE_URL: `http://127.0.0.1:${srv.address().port}/latest`,
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${dbg}`,
    WEBVIEW2_USER_DATA_FOLDER: join(tmp, 'webview'),
  };
  const app = spawn(target, [], { env, detached: true, stdio: 'ignore' });
  let newPid = null;
  try {
    const wv = await webview(dbg);
    const state = (until, ms) => poll(() => wv.invoke('update_state'), until, ms);

    await wv.invoke('update_check');
    let s = await state((v) => v && v.phase !== 'checking');
    check('application : nouvelle version repérée', s?.available && s.latest?.version === '9.9.9', s);

    // empreinte fausse
    await wv.invoke('update_install');
    s = await state((v) => v && v.phase === 'available' && v.error, 30000);
    check('application : empreinte fausse, fichier rejeté', /somme de contrôle incorrecte/.test(s?.error || ''), s?.error);
    check('application : programme intact après le rejet', sha(readFileSync(target)) === original && !existsSync(target + '.old'));

    // bonne empreinte
    digest = sha(fresh);
    await wv.invoke('update_check');
    await state((v) => v && v.phase !== 'checking');
    await wv.invoke('update_install').catch(() => {});
    wv.close();
    const exited = await poll(() => !alive(app.pid), Boolean, 40000, 250);
    check('application : l\'ancienne instance s\'est arrêtée', exited);
    check('application : programme remplacé par la nouvelle version', sha(readFileSync(target)) === sha(fresh));
    check('application : téléchargée deux fois en tout (rejet puis succès)', downloads === 2, String(downloads));

    const token = readFileSync(join(data, 'ipc_token.txt'), 'utf8').trim();
    const ping = await poll(() => fetch(`http://127.0.0.1:${ipc}/ping`, {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ token }),
    }).then((r) => r.json()), (r) => r && r.ok, 30000, 400);
    newPid = pidListening(ipc);
    check('application : la nouvelle instance a redémarré et répond', ping?.ok && newPid && newPid !== app.pid, ping);
    check('application : ancienne copie effacée', await poll(() => !existsSync(target + '.old'), Boolean, 10000));
    check('application : téléchargements nettoyés', await poll(() => !existsSync(join(data, 'mise-a-jour')), Boolean, 10000));
    const extManifest = join(data, 'extension', 'manifest.json');
    check('application : extension recopiée dans son dossier',
      existsSync(join(data, 'extension', 'geree-par-application.json')) && existsSync(extManifest)
        && JSON.parse(readFileSync(extManifest, 'utf8')).version === VERSION);
    try {
      const wv2 = await webview(dbg, 30000);
      const info = await wv2.invoke('app_info');
      check('application : la nouvelle instance sait qu\'elle vient d\'être installée', info?.justUpdated === true, info);
      wv2.close();
    } catch (e) {
      check('application : interface de la nouvelle instance', false, e.message);
    }
  } finally {
    for (const pid of [app.pid, newPid || pidListening(ipc)]) {
      if (pid && alive(pid)) try { execFileSync('taskkill', ['/PID', String(pid), '/T', '/F'], { stdio: 'ignore' }); } catch (_) { /* déjà arrêtée */ }
    }
    srv.close();
  }
}

try {
  await extensionPart();
  await appPart();
} catch (e) {
  check('déroulement du test', false, e.stack || String(e));
} finally {
  await sleep(1500);
  for (let k = 0; k < 6; k++) {
    try { rmSync(tmp, { recursive: true, force: true }); break; } catch (_) { await sleep(700); }
  }
}
const failed = results.filter((r) => !r.ok).length;
console.log(`\n${results.length} vérifications, ${failed} échec(s)`);
process.exit(failed ? 1 : 0);
