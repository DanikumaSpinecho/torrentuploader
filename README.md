# Torrent Uploader 3

*[Version française](README.fr.md)*

A Windows application that sends `.torrent` files and **magnet** links to a **ruTorrent / rTorrent**
seedbox, letting you pick the destination folder and the label each time. Version 3 is a complete
rewrite in **Rust** (Tauri 2): a single 4 MB executable that starts instantly, with a translucent
"liquid glass" interface on a Windows 11 Mica backdrop, and a send engine built for reliability.

![Main window](docs/images/principale-sombre.png)

> The user interface is in French; the screenshots show it as it is.

Torrents can come in three ways:

- **from Windows**: double-click a `.torrent`, click a magnet link, or drag and drop onto the window
  or its desktop shortcut;
- **from the browser** (Chrome or Edge, with the companion extension): a downloaded `.torrent` is
  sent to the application automatically, right-clicking a link offers "Envoyer vers la seedbox", and
  the extension popup lists every magnet and `.torrent` link of the current page;
- **by hand**: the "Ajouter" button (<kbd>Ctrl</kbd> + <kbd>O</kbd>), or <kbd>Ctrl</kbd> +
  <kbd>V</kbd> to paste links.

## Contents

1. [Installation](#1-installation)
2. [First launch](#2-first-launch)
3. [Everyday use](#3-everyday-use)
4. [Reliability](#4-reliability)
5. [Windows integration](#5-windows-integration)
6. [Chrome and Edge extension](#6-chrome-and-edge-extension)
7. [Watched folder and automatic sending](#7-watched-folder-and-automatic-sending)
8. [Settings](#8-settings)
9. [Data and security](#9-data-and-security)
10. [Updates](#10-updates)
11. [Uninstalling](#11-uninstalling)
12. [Troubleshooting](#12-troubleshooting)
13. [How it works](#13-how-it-works)
14. [Development](#14-development)

## 1. Installation

Download `TorrentUploader.exe` and the extension zip from the
[latest release](https://github.com/DanikumaSpinecho/torrentuploader/releases/latest). Put the `.exe`
in a folder of its own (for example `Documents\Torrent Uploader`) and double-click it.

**Requirements**

- Windows 10 or 11, with the Microsoft Edge **WebView2** runtime (built into Windows 11 and kept up to
  date on Windows 10 by Windows Update). Nothing else to install: no Python, no runtime.
- A **ruTorrent** seedbox: its address, your user name and password.
- Optional: **Google Chrome** or **Microsoft Edge**, for the extension.

The same `.exe` is also the browser extension's relay (see §6).

## 2. First launch

On the very first launch the settings window opens by itself:

![Settings](docs/images/parametres.png)

1. **Adresse de ruTorrent**: the address you open in your browser, e.g.
   `https://myseedbox.com/rutorrent`. You can paste it as is, even ending with `/php/addtorrent.php`.
2. **Utilisateur** and **Mot de passe**: your web interface credentials.
3. Click **Tester la connexion**: the number of torrents, labels and folders found is displayed.
4. **Enregistrer**.

> **Tip:** then click the plug icon in the title bar (**Intégration**) and **Activer** (see §5). That
> is what lets `.torrent` files and magnet links open with a single click, and what makes the browser
> extension work.

## 3. Everyday use

**Adding torrents**

| How | What happens |
|---|---|
| Drag and drop files or a folder | Onto the window, or onto the desktop shortcut. A folder brings all the `.torrent` files it contains. |
| "Ajouter" or "Parcourir…" (<kbd>Ctrl</kbd> + <kbd>O</kbd>) | Pick `.torrent` files (several at once allowed). |
| "Coller" or <kbd>Ctrl</kbd> + <kbd>V</kbd> | Adds the magnet links, `.torrent` addresses and file paths found in the clipboard. |
| Double-click a `.torrent`, click a magnet link | Once the Windows integration is enabled. |
| From the browser | With the extension: a `.torrent` download, a right-click on a link, or the links found on the page. |

The same torrent enters the queue only once, even if it arrives once as a file and once as a magnet
link: the application compares their info-hashes. If the application is already open, anything new
joins the existing window, which comes to the front.

**Choosing the destination**

- At the bottom of the window, **Dossier d'enregistrement** (save folder) and **Étiquette** (label)
  offer what is actually used on the seedbox, read at start-up and with the refresh button
  (<kbd>F5</kbd>). You can also type a new value; the lists filter as you type and can be driven with
  the arrow keys.
- In the list, a long path is shortened from the left, so the final folder name always shows.
- The **star** ★ makes the value a **favourite**: it stays at the top of the list.
- Empty folder: the torrent goes to rTorrent's default folder.
- The lists stay available even when the seedbox does not answer; hover the refresh button to see
  when they were read.

**Sending**

Click **Envoyer** (or <kbd>Ctrl</kbd> + <kbd>Enter</kbd>). The button fills up as the queue goes, and
each row shows its **state**:

| State | Meaning |
|---|---|
| En attente | Waiting to be sent. |
| Envoi… / Vérification… | Being sent, then looked up on the seedbox. |
| Ajouté | The application checked that the torrent is on the seedbox (sometimes "confirmé malgré une erreur passagère": the seedbox answered with an error, but the torrent did arrive). |
| Transmis | Accepted by the seedbox but not confirmed (an `http` address, or a seedbox too slow to list it within 15 s). |
| Nouvel essai | Temporary failure (seedbox busy or restarting): sent again automatically, see §4. |
| Échec | Refused for good; the reason is given. Clicking "Envoyer" again retries it. |

Options under the destination: **Démarrer immédiatement** (otherwise the torrent is added stopped)
and **Retirer après l'envoi** (the row leaves the queue once the torrent is added). Hover a row and click × to remove it; the bin button
removes the rows already added (<kbd>Shift</kbd> + click: everything).

**Keyboard shortcuts**: <kbd>Ctrl</kbd> + <kbd>O</kbd> add files · <kbd>Ctrl</kbd> + <kbd>V</kbd>
paste links · <kbd>Ctrl</kbd> + <kbd>Enter</kbd> send · <kbd>F5</kbd> refresh labels and folders ·
<kbd>Ctrl</kbd> + <kbd>,</kbd> settings.

![Light theme](docs/images/principale-clair.png)

## 4. Reliability

Version 3 is designed so that a torrent is never silently lost:

- **Persistent queue.** The queue is saved to disk on every change, together with a copy of each
  `.torrent`: closing the application, a crash or deleting the original file loses nothing. Rows
  interrupted mid-send are simply sent again.
- **Automatic retries.** Inside a send, a failed add is retried after 1 s and 3 s. If the seedbox is
  still unavailable, the row goes to "Nouvel essai" and the whole batch is retried after 10 s, 30 s
  and 90 s. Permanent refusals are never retried automatically.
- **No duplicates after an error.** When the seedbox answers with an error, the application first
  checks whether the torrent arrived anyway before sending it again.
- **ruTorrent cache repair.** A known ruTorrent bug (fixed in 5.3.13) corrupts its internal cache when
  a page loads while rTorrent restarts, making every add fail. The application detects it (rTorrent
  answers but ruTorrent does not), rebuilds the cache and resends.
- **Grouped confirmation.** All torrents of a batch are added first, then confirmed with a single
  request polled for up to 15 s, instead of one slow check per torrent.
- **Refreshing the lists** retries on its own after 15 s, 30 s, 1 min, 2 min and 5 min, and keeps the
  lists it already knows when rTorrent restarts with an empty list.
- **Single instance**, guarded by the local service: a second launch hands its items to the open
  window in a few milliseconds.

## 5. Windows integration

Plug icon in the title bar (**Intégration**), then **Activer**.

![Integration window](docs/images/integration.png)

Once enabled:

- double-clicking a `.torrent` file adds it to the queue;
- clicking a `magnet:` link in the browser opens the application (the browser asks for confirmation
  the first time: tick "Always allow");
- the browser extension can reach the application, and start it if it is closed;
- the application appears in the "Open with" menu and in Windows "Default apps".

**Raccourci sur le Bureau** creates a desktop icon you can drop `.torrent` files onto.

> **No administrator rights.** Everything is written to your own Windows profile
> (`HKEY_CURRENT_USER`), and **Retirer** removes exactly what was added — without touching anything
> another program registered.

> **Another torrent client installed?** The application never takes its place by force: it adds
> itself to the "Open with" menu. To make it the default, click **Applications par défaut…**: Windows
> requires you to make that choice yourself.

If you move `TorrentUploader.exe`, just launch it once from its new place: the integration updates
itself. If **another copy** is registered (for example version 2), the window says so and **Activer**
makes this copy the one Windows and the extension use.

## 6. Chrome and Edge extension

The extension forwards the torrents you meet in the browser to the application:

- **automatic capture**: as soon as a `.torrent` download finishes, the application adds it to its
  queue, wherever you saved it (each download is sent only once);
- **right-click** on a magnet or `.torrent` link → "Envoyer vers la seedbox (Torrent Uploader)". On a
  private tracker the file is read with your logged-in session on that site;
- **links on the page**: the popup lists the magnet and `.torrent` links of the current page; tick
  the ones you want and click "Envoyer";
- **never lost**: if the application cannot be reached, the send is kept in a queue (number shown on
  the icon) and retried automatically after 1, 2, 5, 10, 30 then 60 minutes — or right away from the
  popup;
- **recent sends** are listed in the popup.

It needs **no configuration**: it finds the application on its own and **starts it if it is closed**
(native messaging).

**Installing in Chrome**

1. In the application: **Intégration → Activer**. This is required: it declares the relay to Chrome.
2. Still in **Intégration**, the **Extension du navigateur** section shows the folder where the
   application keeps the extension up to date (`%APPDATA%\TorrentUploader\extension`): copy its path
   with the button. Then open `chrome://extensions`.
3. Top right, turn on **Developer mode**.
4. Click **Load unpacked** and choose that folder. Loaded from there, the extension **updates itself**
   along with the application (see §10). The `TorrentUploader-Extension-*.zip` file of the releases
   still works, but without that automatic update.
5. Click the extensions icon (puzzle piece), then the pin next to "Torrent Uploader".
6. Click that icon: a **green dot** confirms everything is ready.

**Edge**: same steps at `edge://extensions` — "Developer mode" is at the bottom left, then "Load
unpacked".

![Extension popup](docs/images/extension-fenetre.png)

> **Do not move the extension folder.** The browser reads the extension from it. To move it: remove
> it from `chrome://extensions`, move the folder, then load it again. It is not published on the
> Chrome Web Store, hence developer mode; Chrome may remind you from time to time that such
> extensions are active.

**Extension settings** (in its popup, or right-click the icon → Options)

| Setting | Effect |
|---|---|
| Envoyer les .torrent téléchargés | Automatic capture (on by default). When off, only the right-click and the popup send. |
| Supprimer ensuite le fichier téléchargé | The `.torrent` leaves your download folder and history once the application has its own copy. |
| Afficher une notification | Without notifications, the result is still shown on the icon (green ✓, red !, or the number of queued sends). |
| File d'attente et historique | Retry or clear the queued sends, clear the history. |
| Connexion manuelle | Fallback when native messaging is impossible: token and port copied from the application (Intégration → Connexion manuelle). The application must then be open. |

![Extension options](docs/images/extension-options.png)

## 7. Watched folder and automatic sending

In the bottom bar, right of the sending options:

- **Surveiller** (followed by the folder path): the application watches a folder (Downloads by default; click the path to
  change it) and imports each new `.torrent` that appears there. Useful with a browser other than
  Chrome or Edge; pointless with the extension. Files already there are ignored, and a file still
  being written is only taken once complete and valid.
- **Envoyer dès réception**: torrents received from the browser, from a double-click or from the
  watched folder are sent to the seedbox straight away, with the folder and label chosen in the bar.
  Otherwise they wait in the queue until you click "Envoyer".

## 8. Settings

| Setting | Use |
|---|---|
| Vérifier le certificat SSL | Untick only for a seedbox with a self-signed certificate. |
| Actualiser au démarrage | Read the labels and folders at start-up (otherwise use the refresh button). |
| Délai d'attente | Maximum time to wait for the seedbox (60 s by default). |
| Apparence | Système (follows Windows), Clair or Sombre. |
| Mises à jour automatiques | Check GitHub at start-up then every 12 hours; "Rechercher" checks right away (see §10). |

## 9. Data and security

Your settings are stored in your Windows profile, not next to the program: the `.exe` can be copied,
shared or replaced without ever carrying a password.

Location: `%APPDATA%\TorrentUploader` (paste it into the Explorer address bar, or Intégration →
Connexion manuelle → "Ouvrir le dossier de données").

| File | Contents |
|---|---|
| `config.json` | Settings, seedbox address and credentials, favourites, last lists read. |
| `file-attente.json` | The queue (§4). |
| `recus\` | Copies of the queued `.torrent` files, deleted once sent (or after a week). |
| `ipc_token.txt` | Local service key (created automatically). |
| `erreurs.log` | Error log, useful when something goes wrong. |
| `native-host\` | Declaration of the relay used by the browser extension. |

> **Password.** It is stored in plain text in `config.json`, protected by your Windows session
> permissions. Do not share that file.

The application listens on the loopback interface (`127.0.0.1`, port 38471) to keep a single window
open and receive items. This service is unreachable from the network, rejects any request without
its key (compared in constant time), only accepts a local `Host` header, and a web page can neither
drive it nor read its answers. The extension relay can only be used by the declared extension.

## 10. Updates

**Application.** When a new version is published on GitHub, a **"Version … disponible"** pill appears
in the title bar (checked at start-up then every 12 hours, or **Réglages → Rechercher**). Click it to
read what is new, then **Mettre à jour et redémarrer**:

1. the executable is downloaded from the project's releases page;
2. its SHA-256 fingerprint is compared with the one GitHub announces: on any mismatch it is rejected;
3. the application checks that it starts, puts it in its own place (same location: the Windows
   integration and the extension stay valid) and restarts. The queue and the settings are kept.

If a send is in progress, the update waits for it to finish. If the program folder is write-protected
(for example `C:\Program Files`), install the new version by hand from the GitHub page (link in the
update window).

**Extension.** The application carries the extension of its own version and copies it to
`%APPDATA%\TorrentUploader\extension`. Loaded from that folder (§6), the extension notices the change
after an update and reloads itself while its popup is closed (otherwise a **Recharger l'extension**
button shows there). Loaded from another folder, it reports that a newer version comes with the
application and offers to switch to the right folder.

![Update window](docs/images/mise-a-jour.png)

**Upgrading from version 2**

- **Your settings are kept as they are**: version 3 reads the same `%APPDATA%\TorrentUploader`
  folder and the same `config.json`.
- **Windows integration**: version 2 registered the Python script. Open **Intégration**: the window
  reports "another copy is registered"; click **Activer** to switch to `TorrentUploader.exe`. If the
  old copy has been deleted, the switch happens on its own at start-up.
- **Extension**: in `chrome://extensions`, remove the old one, then load the folder shown in
  **Intégration → Extension du navigateur** (§6). Its identifier does not change: no setting is lost.
- Python, `Torrent Uploader.pyw` and `Torrent Uploader.bat` are no longer needed.

## 11. Uninstalling

1. In the application: **Intégration → Retirer**.
2. In `chrome://extensions`: **Remove** the extension.
3. Delete `TorrentUploader.exe`, the extension folder and the desktop shortcut.
4. To erase your settings too: delete `%APPDATA%\TorrentUploader`.

## 12. Troubleshooting

| Symptom | Likely cause and fix |
|---|---|
| "Authentification refusée (HTTP 401)" | Wrong user name or password. |
| "Page introuvable (HTTP 404)" | The address does not point to ruTorrent: check it in a browser. |
| SSL / certificate error | Self-signed certificate: untick "Vérifier le certificat SSL". |
| "Erreur interne de la seedbox (HTTP 500)" | rTorrent is busy or restarting. The application retries on its own (§4) and keeps the lists it already knows. |
| Sends fail repeatedly while ruTorrent works in the browser | ruTorrent cache bug: the application repairs it and resends (§4). You can also reload ruTorrent in the browser. |
| Folders or labels missing from the lists | Click refresh (<kbd>F5</kbd>). The lists only show what at least one torrent uses; type any other value and make it a favourite ★. |
| The extension icon says "Liaison non activée" | Enable the integration in the application (§5), then reopen the extension popup. |
| A number on the extension icon | Sends waiting for the application: open it, or click "Réessayer maintenant" in the popup. |
| A downloaded `.torrent` does not reach the application | Check in the extension popup that "Envoyer les .torrent téléchargés" is ticked. The file name must end with `.torrent`. |
| Nothing happens when double-clicking a `.torrent` | Intégration → Activer. If another client has priority, use "Open with" or "Applications par défaut…". |
| "Le port 38471 est occupé" | Another program uses that port. Change it in `config.json` (`ipc_port` key); the extension adapts by itself. |
| The window stays blank | The WebView2 runtime is missing or broken: install it from Microsoft ("Evergreen Bootstrapper"). Details in `erreurs.log`. |

## 13. How it works

- **Sending**: ruTorrent's `php/addtorrent.php` (file as `multipart/form-data`, magnet link or address
  in the `url` field), with the folder (`dir_edit`) and the label (`label`). Basic authentication,
  with Digest (MD5, MD5-sess) when the server asks for it.
- **Reading the lists**: a direct XML-RPC request to rTorrent through the `httprpc` plugin
  (`d.multicall2`, four fields per torrent), immune to ruTorrent's cache; falls back to `mode=list`
  when needed.
- **Confirmation**: the torrent's info-hash (SHA-1 of its `info` section, or the magnet's) is looked
  up on the seedbox.
- **Browser**: the extension talks to a native messaging host — `TorrentUploader.exe` itself, started
  by the browser with the extension's origin as argument — which answers in a few milliseconds,
  forwards to the application, or starts it.

**Command line**

| Command | Effect |
|---|---|
| `TorrentUploader.exe file.torrent "magnet:?…"` | Opens the application with these items queued |
| `TorrentUploader.exe --register` / `--unregister` | Enables / removes the integration |
| `TorrentUploader.exe --status` | Shows the integration state |
| `TorrentUploader.exe --version` | Shows the version |

## 14. Development

| Path | Role |
|---|---|
| `src-tauri/src/main.rs` | entry point: application, native host or command line; single instance |
| `src-tauri/src/engine.rs` | queue, sending, retries, confirmation, lists, watched folder |
| `src-tauri/src/rutorrent.rs` | ruTorrent client (Basic/Digest, XML-RPC, `mode=list`, cache repair) |
| `src-tauri/src/torrent.rs`, `xmlrpc.rs` | `.torrent` (bencode) and magnet parsing; XML-RPC |
| `src-tauri/src/service.rs` | local service: single instance, receiving items, token |
| `src-tauri/src/nativehost.rs` | browser → application relay (starts the app if needed) |
| `src-tauri/src/integration.rs` | Windows associations, native host, shortcut |
| `src-tauri/src/update.rs`, `extension.rs` | updates from GitHub; bundled extension and its folder |
| `src-tauri/src/commands.rs`, `config.rs`, `paths.rs` | interface commands, settings, data locations |
| `ui/` | the interface (HTML, CSS, JavaScript, no framework) |
| `chrome-extension/` | the Chrome / Edge extension (Manifest V3) |
| `tests/e2e/` | end-to-end tests: real Chrome (extension → host → application); updates (fake local release, Edge for the extension) |
| `tools/` | icons, screenshots, PDF manual, distribution build |

Requirements: [Rust](https://rustup.rs/) (stable, MSVC toolchain with the Visual Studio C++ build
tools). Node.js and Chrome for the end-to-end test, the screenshots and the PDF manual.

```bash
cd src-tauri
cargo test                     # unit tests (sandboxed)
cargo build --release          # target/release/TorrentUploader.exe
cd ..
python tests/e2e/run_e2e.py --exe src-tauri/target/release/TorrentUploader.exe
node tests/e2e/update.mjs src-tauri/target/release/TorrentUploader.exe
node tools/make_screenshots.mjs
python tools/build_dist.py
```

The unit tests run in a sandbox: data redirected to a temporary folder, fake ruTorrent servers on the
loopback interface, registry limited to a test key deleted afterwards. The end-to-end test runs the
real executable in a sandbox and temporarily points Chrome's native host registry key at it, then
restores it. `tools/build_dist.py` builds `Torrent Uploader - Distribution` next to the project:
executable, extension (without its private key), PDF and HTML manual (`docs/notice.html`, in French)
and a `.zip` of everything.

**Contract with the extension**

- **native messaging** — host `com.torrentuploader.host`, restricted to the extension
  `ejbkdabahogcncpmabcgmenfmefokgjj` (ID fixed by the public key in its manifest);
- **local HTTP service** — `127.0.0.1:38471` (`ipc_port` key), routes `/ping`, `/show`, `/add`,
  token required, local `Host` header enforced, CORS granted only to `chrome-extension://` origins.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by
[SignPath Foundation](https://signpath.org/).

- Release executables are built from this repository by GitHub Actions
  ([`release.yml`](.github/workflows/release.yml)) and signed through SignPath; nothing is built or
  signed on a personal machine.
- Committers and reviewers: [DanikumaSpinecho](https://github.com/DanikumaSpinecho)
- Approvers (each signing request is approved manually): [DanikumaSpinecho](https://github.com/DanikumaSpinecho)

**Privacy policy.** This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or operating it. It only talks
to the seedbox address you configure, and to itself on the loopback interface (`127.0.0.1`).
