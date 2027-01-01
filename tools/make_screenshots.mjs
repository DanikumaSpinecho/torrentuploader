// Captures d'écran de la notice, rendues à partir de la vraie interface (ui/) dans
// Chrome, avec un moteur simulé et des données fictives (tools/ui-mock.js).
//   node tools/make_screenshots.mjs [dossier_de_sortie]      (défaut : docs/images)
// Le fond Mica de Windows 11 n'existe pas dans Chrome : le fond de repli est montré.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { launch, sleep } from '../tests/e2e/cdp.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const OUT = resolve(process.argv[2] || join(ROOT, 'docs', 'images'));
const PAGE = pathToFileURL(join(ROOT, 'ui', 'index.html')).href;
const MOCK = readFileSync(join(ROOT, 'tools', 'ui-mock.js'), 'utf8');
const SHOTS = [
  ['principale-sombre.png', '?theme=dark'],
  ['principale-clair.png', '?theme=light'],
  ['parametres.png', '?theme=dark&dialog=btn-settings'],
  ['integration.png', '?theme=light&empty=1&dialog=btn-integration'],
  ['mise-a-jour.png', '?theme=dark&empty=1&update=1&dialog=upd-pill'],
];

mkdirSync(OUT, { recursive: true });
const browser = await launch({ headless: true });
try {
  const { targetId } = await browser.send('Target.createTarget', { url: 'about:blank' });
  const { sessionId: s } = await browser.send('Target.attachToTarget', { targetId, flatten: true });
  await browser.send('Page.enable', {}, s);
  await browser.send('Page.addScriptToEvaluateOnNewDocument', { source: MOCK }, s);
  await browser.send('Emulation.setDeviceMetricsOverride', { width: 1000, height: 740, deviceScaleFactor: 2, mobile: false }, s);
  for (const [file, query] of SHOTS) {
    const dark = query.includes('theme=dark');
    await browser.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: dark ? 'dark' : 'light' }] }, s);
    await browser.send('Page.navigate', { url: PAGE + query }, s);
    await sleep(2200);                                       // animations d'entrée terminées
    const { data } = await browser.send('Page.captureScreenshot', { format: 'png' }, s);
    writeFileSync(join(OUT, file), Buffer.from(data, 'base64'));
    console.log('capture :', file);
  }
} finally {
  await browser.close();
}
