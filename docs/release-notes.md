Send `.torrent` files and magnet links to a ruTorrent / rTorrent seedbox. *Version française ci-dessous.*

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
