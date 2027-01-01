Send `.torrent` files and magnet links to a ruTorrent / rTorrent seedbox. *Version française ci-dessous.*

**New in 3.0.2 — updates straight from GitHub.**

- The application checks GitHub for new versions (at start-up, every 12 hours, or on demand). One
  click downloads the new executable, verifies its SHA-256 fingerprint, swaps it in place and
  restarts — queue and settings kept.
- The extension now comes with the application, which keeps it in
  `%APPDATA%\TorrentUploader\extension`. Loaded from there, it reloads itself after each update.
  The **Intégration** window shows that folder and whether your extension updates automatically.
- Releases include a `SHA256SUMS.txt` file.

**From 3.0.1 — a calmer interface.**

- The destination (save folder and label) is back at the bottom of the window, across its full
  width: long paths are readable again. In the list, a long path is shortened from the left so the
  final folder name always shows.
- Shades of grey: light greys in the light theme, dark greys in the dark theme. Colour is kept for
  states only (added, retry, failure).
- The folder list opens upwards and is fully opaque; notifications now drop from the top.
- The browser extension uses the same grey palette.

**Version 3 — rewritten in Rust.** A single 4 MB executable that starts instantly, a new translucent
"liquid glass" interface on the Windows 11 Mica backdrop, and a send engine built so that nothing is
ever lost:

- persistent queue (survives closing the app), with a copy of every `.torrent`;
- automatic retries of temporary failures, without duplicates, and automatic repair of the known
  ruTorrent cache bug;
- grouped confirmation of each batch on the seedbox;
- browser relay answering in a few milliseconds (it was a Python script);
- extension: queue of pending sends with automatic retry, links of the current page sent in one click,
  recent sends history.

| File | What it is |
|---|---|
| `TorrentUploader.exe` | The application — standalone. Put it in a folder of its own and double-click it. |
| `TorrentUploader-Extension-*.zip` | Chrome / Edge extension: unzip, then `chrome://extensions` → Developer mode → Load unpacked. |
| `Notice-Torrent-Uploader-*.pdf` | User manual (French). |
| `TorrentUploader-*-complet.zip` | Everything: executable, extension, manual. |

**Upgrading from 2.x**: your settings are kept. Open **Intégration** and click **Activer** to switch
the Windows integration to the new executable, then reload the extension (same identifier). See the
[README](https://github.com/DanikumaSpinecho/torrentuploader#readme) for details.

---

**Nouveautés de la 3.0.2 — mises à jour depuis GitHub.**

- L'application recherche les nouvelles versions sur GitHub (au démarrage, toutes les 12 heures ou à
  la demande). Un clic télécharge le nouvel exécutable, vérifie son empreinte SHA-256, le met en
  place et redémarre : file d'attente et réglages conservés.
- L'extension est désormais fournie par l'application, qui la tient dans
  `%APPDATA%\TorrentUploader\extension`. Chargée depuis ce dossier, elle se recharge d'elle-même
  après chaque mise à jour. La fenêtre **Intégration** indique ce dossier et si votre extension se
  met à jour toute seule.
- Les publications comprennent un fichier `SHA256SUMS.txt`.

**Depuis la 3.0.1 — une interface plus sobre.**

- La destination (dossier d'enregistrement et étiquette) revient en bas de la fenêtre, sur toute sa
  largeur : les chemins longs sont de nouveau lisibles. Dans la liste, un chemin trop long se
  raccourcit par la gauche, le nom du dossier final reste toujours visible.
- Nuances de gris : gris clairs en thème clair, gris foncés en thème sombre. La couleur est réservée
  aux états (ajouté, nouvel essai, échec).
- La liste des dossiers s'ouvre vers le haut et est entièrement opaque ; les notifications
  descendent désormais du haut.
- L'extension du navigateur adopte la même palette grise.

**Version 3 — réécrite en Rust.** Un seul exécutable de 4 Mo qui démarre instantanément, une nouvelle
interface translucide façon « verre liquide » sur le fond Mica de Windows 11, et un moteur d'envoi
conçu pour ne jamais rien perdre :

- file d'attente persistante (survit à la fermeture), avec une copie de chaque `.torrent` ;
- nouveaux essais automatiques en cas d'échec passager, sans doublon, et réparation automatique du
  bogue de cache connu de ruTorrent ;
- confirmation groupée de chaque lot sur la seedbox ;
- relais du navigateur qui répond en quelques millisecondes (c'était un script Python) ;
- extension : file des envois en attente retentés automatiquement, liens de la page envoyés d'un
  clic, historique des envois récents.

| Fichier | Contenu |
|---|---|
| `TorrentUploader.exe` | L'application, autonome. Placez-la dans un dossier à elle et double-cliquez. |
| `TorrentUploader-Extension-*.zip` | Extension Chrome / Edge : décompressez, puis `chrome://extensions` → Mode développeur → Charger l'extension non empaquetée. |
| `Notice-Torrent-Uploader-*.pdf` | Notice d'utilisation. |
| `TorrentUploader-*-complet.zip` | Tout : exécutable, extension, notice. |

**Depuis la 2.x** : vos réglages sont conservés. Ouvrez **Intégration** et cliquez sur **Activer**
pour que Windows utilise le nouvel exécutable, puis rechargez l'extension (même identifiant).
