# Torrent Uploader 3

*[English version](README.md)*

Application Windows qui envoie des fichiers `.torrent` et des liens **magnet** vers une seedbox
**ruTorrent / rTorrent**, en choisissant à chaque fois le dossier de destination et l'étiquette. La
version 3 est entièrement réécrite en **Rust** (Tauri 2) : un seul exécutable de 4 Mo qui démarre
instantanément, une interface translucide façon « verre liquide » posée sur le fond Mica de
Windows 11, et un moteur d'envoi pensé pour la fiabilité.

![Fenêtre principale](docs/images/principale-sombre.png)

Les torrents peuvent arriver de trois façons :

- **depuis Windows** : double-clic sur un `.torrent`, clic sur un lien magnet, glisser-déposer sur la
  fenêtre ou sur son raccourci du Bureau ;
- **depuis le navigateur** (Chrome ou Edge, avec l'extension) : un `.torrent` téléchargé part tout
  seul vers l'application, le clic droit sur un lien propose « Envoyer vers la seedbox », et la
  fenêtre de l'extension liste tous les liens magnet et `.torrent` de la page ;
- **à la main** : bouton « Ajouter » (<kbd>Ctrl</kbd> + <kbd>O</kbd>), ou <kbd>Ctrl</kbd> +
  <kbd>V</kbd> pour coller des liens.

## Sommaire

1. [Installation](#1-installation)
2. [Premier lancement](#2-premier-lancement)
3. [Utilisation courante](#3-utilisation-courante)
4. [Fiabilité](#4-fiabilité)
5. [Intégration à Windows](#5-intégration-à-windows)
6. [Extension Chrome et Edge](#6-extension-chrome-et-edge)
7. [Dossier surveillé et envoi automatique](#7-dossier-surveillé-et-envoi-automatique)
8. [Réglages](#8-réglages)
9. [Données et sécurité](#9-données-et-sécurité)
10. [Mises à jour](#10-mises-à-jour)
11. [Désinstallation](#11-désinstallation)
12. [En cas de problème](#12-en-cas-de-problème)
13. [Fonctionnement](#13-fonctionnement)
14. [Développement](#14-développement)

## 1. Installation

Téléchargez `TorrentUploader.exe` et l'archive de l'extension depuis la
[dernière version publiée](https://github.com/DanikumaSpinecho/torrentuploader/releases/latest).
Placez le `.exe` dans un dossier à lui (par exemple `Documents\Torrent Uploader`) et double-cliquez
dessus.

**Prérequis**

- Windows 10 ou 11, avec le composant **WebView2** de Microsoft Edge (intégré à Windows 11, tenu à
  jour sur Windows 10 par Windows Update). Rien d'autre à installer : ni Python, ni environnement
  d'exécution.
- Une seedbox **ruTorrent** : son adresse, votre identifiant et votre mot de passe.
- Facultatif : **Google Chrome** ou **Microsoft Edge**, pour l'extension.

Le même `.exe` sert aussi de relais à l'extension du navigateur (voir §6).

## 2. Premier lancement

Au tout premier lancement, la fenêtre des réglages s'ouvre d'elle-même :

![Réglages](docs/images/parametres.png)

1. **Adresse de ruTorrent** : l'adresse que vous ouvrez dans votre navigateur, par exemple
   `https://maseedbox.com/rutorrent`. Vous pouvez la coller telle quelle, même terminée par
   `/php/addtorrent.php`.
2. **Utilisateur** et **Mot de passe** : vos identifiants de l'interface web.
3. Cliquez sur **Tester la connexion** : le nombre de torrents, d'étiquettes et de dossiers trouvés
   s'affiche.
4. **Enregistrer**.

> **Conseil :** cliquez ensuite sur l'icône de prise dans la barre de titre (**Intégration**), puis
> sur **Activer** (voir §5). C'est ce qui permet d'ouvrir les `.torrent` et les liens magnet d'un
> clic, et ce qui fait fonctionner l'extension du navigateur.

## 3. Utilisation courante

**Ajouter des torrents**

| Comment | Ce qui se passe |
|---|---|
| Glisser-déposer des fichiers ou un dossier | Sur la fenêtre, ou sur le raccourci du Bureau. Un dossier apporte tous les `.torrent` qu'il contient. |
| « Ajouter » ou « Parcourir… » (<kbd>Ctrl</kbd> + <kbd>O</kbd>) | Choix de fichiers `.torrent` (plusieurs à la fois possible). |
| « Coller » ou <kbd>Ctrl</kbd> + <kbd>V</kbd> | Ajoute les liens magnet, adresses de `.torrent` et chemins de fichiers présents dans le presse-papiers. |
| Double-clic sur un `.torrent`, clic sur un lien magnet | Une fois l'intégration à Windows activée. |
| Depuis le navigateur | Avec l'extension : téléchargement d'un `.torrent`, clic droit sur un lien, ou liens repérés sur la page. |

Un même torrent n'entre qu'une fois dans la file, même s'il arrive une fois en fichier et une fois en
lien magnet : l'application compare leurs empreintes (info-hash). Si l'application est déjà ouverte,
les nouveautés rejoignent la fenêtre existante, qui passe au premier plan.

**Choisir la destination**

- En bas de la fenêtre, **Dossier d'enregistrement** et **Étiquette** proposent ce qui est
  réellement utilisé sur la seedbox, lu au démarrage et par le bouton d'actualisation (<kbd>F5</kbd>).
  Vous pouvez aussi saisir une valeur nouvelle ; les listes se filtrent pendant la saisie et se
  parcourent aux flèches du clavier.
- Dans la liste, un chemin trop long se raccourcit par la gauche : le nom du dossier final reste
  toujours lisible.
- L'**étoile** ★ fait de la valeur un **favori** : elle reste en tête de liste.
- Dossier vide : le torrent va dans le dossier par défaut de rTorrent.
- Les listes restent disponibles même quand la seedbox ne répond pas ; la date de leur lecture
  s'affiche en survolant le bouton d'actualisation.

**Envoyer**

Cliquez sur **Envoyer** (ou <kbd>Ctrl</kbd> + <kbd>Entrée</kbd>). Le bouton se remplit au fil de
l'envoi, et chaque ligne affiche son **état** :

| État | Signification |
|---|---|
| En attente | Pas encore envoyé. |
| Envoi… / Vérification… | En cours d'envoi, puis recherché sur la seedbox. |
| Ajouté | L'application a vérifié que le torrent est bien sur la seedbox (parfois « confirmé malgré une erreur passagère » : la seedbox a répondu par une erreur, mais le torrent est bien arrivé). |
| Transmis | Accepté par la seedbox mais non confirmé (adresse `http`, ou seedbox trop lente à le lister en 15 s). |
| Nouvel essai | Échec passager (seedbox occupée ou qui redémarre) : renvoyé automatiquement, voir §4. |
| Échec | Refus définitif ; la raison est indiquée. Cliquer de nouveau sur « Envoyer » le retente. |

Options sous la destination : **Démarrer immédiatement** (sinon le torrent est ajouté à l'arrêt) et
**Retirer après l'envoi** (la ligne quitte la file une fois le torrent ajouté). Survolez une ligne et cliquez sur × pour la retirer ; le
bouton corbeille retire les lignes déjà ajoutées (<kbd>Maj</kbd> + clic : toutes).

**Raccourcis clavier** : <kbd>Ctrl</kbd> + <kbd>O</kbd> ajouter des fichiers · <kbd>Ctrl</kbd> +
<kbd>V</kbd> coller des liens · <kbd>Ctrl</kbd> + <kbd>Entrée</kbd> envoyer · <kbd>F5</kbd>
actualiser étiquettes et dossiers · <kbd>Ctrl</kbd> + <kbd>,</kbd> réglages.

![Thème clair](docs/images/principale-clair.png)

## 4. Fiabilité

La version 3 est conçue pour qu'aucun torrent ne se perde en silence :

- **File d'attente persistante.** La file est enregistrée sur disque à chaque changement, avec une
  copie de chaque `.torrent` : fermer l'application, un plantage ou la suppression du fichier
  d'origine ne font rien perdre. Les lignes interrompues en plein envoi repartent simplement.
- **Nouveaux essais automatiques.** Au sein d'un envoi, un ajout échoué est retenté après 1 s puis
  3 s. Si la seedbox reste indisponible, la ligne passe en « Nouvel essai » et le lot entier repart
  après 10 s, 30 s puis 90 s. Les refus définitifs ne sont jamais retentés automatiquement.
- **Pas de doublon après une erreur.** Quand la seedbox répond par une erreur, l'application vérifie
  d'abord si le torrent est arrivé malgré tout avant de le renvoyer.
- **Réparation du cache de ruTorrent.** Un bogue connu de ruTorrent (corrigé en 5.3.13) corrompt son
  cache interne si une page se charge pendant un redémarrage de rTorrent : tous les ajouts échouent
  alors. L'application le détecte (rTorrent répond mais pas ruTorrent), reconstruit le cache et
  renvoie.
- **Confirmation groupée.** Tous les torrents d'un lot sont d'abord ajoutés, puis confirmés par une
  seule requête répétée pendant au plus 15 s, au lieu d'une vérification lente par torrent.
- **L'actualisation des listes** se relance seule après 15 s, 30 s, 1 min, 2 min et 5 min, et garde
  les listes connues quand rTorrent redémarre avec une liste vide.
- **Instance unique**, gardée par le service local : un second lancement confie ses éléments à la
  fenêtre ouverte en quelques millisecondes.

## 5. Intégration à Windows

Icône de prise dans la barre de titre (**Intégration**), puis **Activer**.

![Fenêtre Intégration](docs/images/integration.png)

Une fois activée :

- un double-clic sur un fichier `.torrent` l'ajoute à la file ;
- un clic sur un lien `magnet:` dans le navigateur ouvre l'application (le navigateur demande une
  confirmation la première fois : cochez « Toujours autoriser ») ;
- l'extension du navigateur peut joindre l'application, et la lancer si elle est fermée ;
- l'application apparaît dans le menu « Ouvrir avec » et dans les « Applications par défaut » de
  Windows.

**Raccourci sur le Bureau** crée une icône sur laquelle déposer des `.torrent`.

> **Aucun droit administrateur.** Tout est écrit dans votre propre profil Windows
> (`HKEY_CURRENT_USER`), et **Retirer** enlève exactement ce qui a été ajouté — sans toucher à ce
> qu'un autre programme a enregistré.

> **Un autre client torrent est installé ?** L'application ne prend jamais sa place de force : elle
> s'ajoute au menu « Ouvrir avec ». Pour en faire le programme par défaut, cliquez sur
> **Applications par défaut…** : Windows exige que ce choix soit fait par vous.

Si vous déplacez `TorrentUploader.exe`, lancez-le une fois depuis son nouvel emplacement :
l'intégration se met à jour d'elle-même. Si **une autre copie** est enregistrée (par exemple la
version 2), la fenêtre le signale et **Activer** fait de cette copie-ci celle qu'utilisent Windows et
l'extension.

## 6. Extension Chrome et Edge

L'extension fait suivre à l'application les torrents rencontrés dans le navigateur :

- **capture automatique** : dès qu'un téléchargement de `.torrent` se termine, l'application l'ajoute
  à sa file, où que vous l'ayez enregistré (chaque téléchargement ne part qu'une fois) ;
- **clic droit** sur un lien magnet ou `.torrent` → « Envoyer vers la seedbox (Torrent Uploader) ».
  Sur un tracker privé, le fichier est lu avec votre session ouverte sur ce site ;
- **liens de la page** : la fenêtre de l'extension liste les liens magnet et `.torrent` de la page
  en cours ; cochez ceux que vous voulez et cliquez sur « Envoyer » ;
- **rien ne se perd** : si l'application est injoignable, l'envoi est gardé en file d'attente (nombre
  affiché sur l'icône) et retenté automatiquement après 1, 2, 5, 10, 30 puis 60 minutes — ou tout de
  suite depuis la fenêtre de l'extension ;
- les **envois récents** sont listés dans la fenêtre de l'extension.

Elle ne demande **aucun réglage** : elle trouve l'application toute seule et **la lance si elle est
fermée** (messagerie native).

**Installation dans Chrome**

1. Dans l'application : **Intégration → Activer**. C'est indispensable : cela déclare le relais à
   Chrome.
2. Toujours dans **Intégration**, la section **Extension du navigateur** indique le dossier où
   l'application tient l'extension à jour (`%APPDATA%\TorrentUploader\extension`) : copiez son
   chemin avec le bouton prévu. Ouvrez ensuite `chrome://extensions`.
3. En haut à droite, activez le **Mode développeur**.
4. Cliquez sur **Charger l'extension non empaquetée** et choisissez ce dossier. Chargée depuis là,
   l'extension **se met à jour toute seule** avec l'application (voir §10). Le fichier
   `TorrentUploader-Extension-*.zip` des publications reste utilisable, mais sans cette mise à jour
   automatique.
5. Cliquez sur l'icône des extensions (pièce de puzzle), puis sur l'épingle à côté de « Torrent
   Uploader ».
6. Cliquez sur cette icône : un **point vert** confirme que tout est prêt.

**Edge** : mêmes étapes dans `edge://extensions` — le « Mode développeur » est en bas à gauche, puis
« Charger l'élément décompressé ».

![Fenêtre de l'extension](docs/images/extension-fenetre.png)

> **Ne déplacez pas le dossier de l'extension.** Le navigateur la lit depuis ce dossier. Pour la
> déplacer : retirez-la de `chrome://extensions`, déplacez le dossier, puis chargez-la de nouveau.
> Elle n'est pas publiée sur le Chrome Web Store, d'où le mode développeur ; Chrome peut rappeler de
> temps en temps que de telles extensions sont actives.

**Réglages de l'extension** (dans sa fenêtre, ou clic droit sur l'icône → Options)

| Réglage | Effet |
|---|---|
| Envoyer les .torrent téléchargés | Capture automatique (active par défaut). Désactivée, seuls le clic droit et la fenêtre de l'extension envoient. |
| Supprimer ensuite le fichier téléchargé | Le `.torrent` quitte votre dossier de téléchargement et l'historique dès que l'application en a sa propre copie. |
| Afficher une notification | Sans notification, le résultat reste visible sur l'icône (✓ vert, ! rouge, ou nombre d'envois en attente). |
| File d'attente et historique | Retenter ou vider les envois en attente, effacer l'historique. |
| Connexion manuelle | Secours si la messagerie native est impossible : jeton et port recopiés depuis l'application (Intégration → Connexion manuelle). L'application doit alors être ouverte. |

![Options de l'extension](docs/images/extension-options.png)

## 7. Dossier surveillé et envoi automatique

Dans la barre du bas, à droite des options d'envoi :

- **Surveiller** (suivi du chemin du dossier) : l'application surveille un dossier (Téléchargements par défaut ; cliquez
  sur le chemin pour en changer) et importe chaque nouveau `.torrent` qui y apparaît. Utile avec un
  autre navigateur que Chrome ou Edge ; inutile avec l'extension. Les fichiers déjà présents sont
  ignorés, et un fichier encore en cours d'écriture n'est pris qu'une fois complet et valide.
- **Envoyer dès réception** : les torrents reçus du navigateur, d'un double-clic ou du dossier
  surveillé partent aussitôt vers la seedbox, avec le dossier et l'étiquette choisis dans la barre.
  Sinon, ils attendent dans la file jusqu'au clic sur « Envoyer ».

## 8. Réglages

| Réglage | Usage |
|---|---|
| Vérifier le certificat SSL | À décocher uniquement pour une seedbox au certificat auto-signé. |
| Actualiser au démarrage | Lire étiquettes et dossiers au démarrage (sinon, bouton d'actualisation). |
| Délai d'attente | Temps maximal d'attente de la seedbox (60 s par défaut). |
| Apparence | Système (suit Windows), Clair ou Sombre. |
| Mises à jour automatiques | Consulter GitHub au démarrage puis toutes les 12 heures ; « Rechercher » le fait tout de suite (voir §10). |

## 9. Données et sécurité

Vos réglages sont rangés dans votre profil Windows, pas à côté du programme : le `.exe` peut être
copié, partagé ou remplacé sans jamais emporter de mot de passe.

Emplacement : `%APPDATA%\TorrentUploader` (à coller dans la barre d'adresse de l'Explorateur, ou
Intégration → Connexion manuelle → « Ouvrir le dossier de données »).

| Fichier | Contenu |
|---|---|
| `config.json` | Réglages, adresse et identifiants de la seedbox, favoris, dernières listes lues. |
| `file-attente.json` | La file d'attente (§4). |
| `recus\` | Copies des `.torrent` en file, supprimées après l'envoi (ou au bout d'une semaine). |
| `ipc_token.txt` | Clé du service local (créée automatiquement). |
| `erreurs.log` | Journal des erreurs, utile en cas de souci. |
| `native-host\` | Déclaration du relais utilisé par l'extension du navigateur. |

> **Mot de passe.** Il est stocké en clair dans `config.json`, protégé par les droits de votre
> session Windows. Ne partagez pas ce fichier.

L'application écoute sur l'interface locale (`127.0.0.1`, port 38471) pour garder une seule fenêtre
ouverte et recevoir des éléments. Ce service est injoignable depuis le réseau, refuse toute requête
sans sa clé (comparée en temps constant), n'accepte qu'un en-tête `Host` local, et une page web ne
peut ni le piloter ni lire ses réponses. Le relais de l'extension n'est utilisable que par
l'extension déclarée.

## 10. Mises à jour

**Application.** Quand une nouvelle version est publiée sur GitHub, une pastille **« Version …
disponible »** apparaît dans la barre de titre (recherche au démarrage puis toutes les 12 heures, ou
**Réglages → Rechercher**). Cliquez dessus pour lire les nouveautés, puis sur **Mettre à jour et
redémarrer** :

1. l'exécutable est téléchargé depuis la page des publications du projet ;
2. son empreinte SHA-256 est comparée à celle qu'annonce GitHub : au moindre écart, il est rejeté ;
3. l'application vérifie qu'il démarre, prend sa place (même emplacement : l'intégration à Windows
   et l'extension restent valables) et redémarre. La file d'attente et les réglages sont conservés.

Si un envoi est en cours, la mise à jour attend qu'il se termine. Si le dossier du programme est
protégé en écriture (par exemple `C:\Program Files`), installez la nouvelle version à la main depuis
la page GitHub (lien dans la fenêtre de mise à jour).

**Extension.** L'application contient l'extension de sa version et la recopie dans
`%APPDATA%\TorrentUploader\extension`. Chargée depuis ce dossier (§6), l'extension constate le
changement après une mise à jour et se recharge d'elle-même, quand sa fenêtre n'est pas ouverte
(sinon, un bouton **Recharger l'extension** s'y affiche). Chargée depuis un autre dossier, elle
signale qu'une version plus récente accompagne l'application et propose de passer au bon dossier.

![Fenêtre de mise à jour](docs/images/mise-a-jour.png)

**Depuis la version 2**

- **Vos réglages sont conservés tels quels** : la version 3 lit le même dossier
  `%APPDATA%\TorrentUploader` et le même `config.json`.
- **Intégration à Windows** : la version 2 avait enregistré le script Python. Ouvrez
  **Intégration** : la fenêtre signale qu'une autre copie est enregistrée ; cliquez sur **Activer**
  pour passer à `TorrentUploader.exe`. Si l'ancienne copie a été supprimée, la bascule se fait toute
  seule au démarrage.
- **Extension** : dans `chrome://extensions`, supprimez l'ancienne, puis chargez le dossier indiqué
  dans **Intégration → Extension du navigateur** (§6). Son identifiant ne change pas : aucun réglage
  n'est perdu.
- Python, `Torrent Uploader.pyw` et `Torrent Uploader.bat` ne sont plus nécessaires.

## 11. Désinstallation

1. Dans l'application : **Intégration → Retirer**.
2. Dans `chrome://extensions` : **Supprimer** l'extension.
3. Supprimez `TorrentUploader.exe`, le dossier de l'extension et le raccourci du Bureau.
4. Pour effacer aussi vos réglages : supprimez `%APPDATA%\TorrentUploader`.

## 12. En cas de problème

| Symptôme | Cause probable et solution |
|---|---|
| « Authentification refusée (HTTP 401) » | Identifiant ou mot de passe erroné. |
| « Page introuvable (HTTP 404) » | L'adresse ne mène pas à ruTorrent : vérifiez-la dans un navigateur. |
| Erreur SSL / certificat | Certificat auto-signé : décochez « Vérifier le certificat SSL ». |
| « Erreur interne de la seedbox (HTTP 500) » | rTorrent est occupé ou redémarre. L'application réessaie seule (§4) et garde les listes déjà connues. |
| Les envois échouent en série alors que ruTorrent fonctionne dans le navigateur | Bogue du cache de ruTorrent : l'application le répare et renvoie (§4). Vous pouvez aussi recharger ruTorrent dans le navigateur. |
| Des dossiers ou étiquettes manquent dans les listes | Bouton d'actualisation (<kbd>F5</kbd>). Les listes ne montrent que ce qu'au moins un torrent utilise ; saisissez toute autre valeur et faites-en un favori ★. |
| L'icône de l'extension indique « Liaison non activée » | Activez l'intégration dans l'application (§5), puis rouvrez la fenêtre de l'extension. |
| Un nombre sur l'icône de l'extension | Des envois attendent l'application : ouvrez-la, ou cliquez sur « Réessayer maintenant » dans la fenêtre de l'extension. |
| Un `.torrent` téléchargé n'arrive pas dans l'application | Vérifiez dans la fenêtre de l'extension que « Envoyer les .torrent téléchargés » est coché. Le nom du fichier doit se terminer par `.torrent`. |
| Rien ne se passe au double-clic sur un `.torrent` | Intégration → Activer. Si un autre client est prioritaire : « Ouvrir avec » ou « Applications par défaut… ». |
| « Le port 38471 est occupé » | Un autre programme utilise ce port. Changez-le dans `config.json` (clé `ipc_port`) ; l'extension s'adapte seule. |
| La fenêtre reste vide | Le composant WebView2 manque ou est abîmé : installez-le depuis le site de Microsoft (« Evergreen Bootstrapper »). Détails dans `erreurs.log`. |

## 13. Fonctionnement

- **Envoi** : `php/addtorrent.php` de ruTorrent (fichier en `multipart/form-data`, lien magnet ou
  adresse dans le champ `url`), avec le dossier (`dir_edit`) et l'étiquette (`label`).
  Authentification Basic, et Digest (MD5, MD5-sess) quand le serveur la demande.
- **Lecture des listes** : une requête XML-RPC directe à rTorrent par le greffon `httprpc`
  (`d.multicall2`, quatre champs par torrent), insensible au cache de ruTorrent ; repli sur
  `mode=list` au besoin.
- **Confirmation** : l'empreinte du torrent (SHA-1 de sa section `info`, ou celle du lien magnet) est
  recherchée sur la seedbox.
- **Navigateur** : l'extension parle à un hôte de messagerie native — `TorrentUploader.exe`
  lui-même, lancé par le navigateur avec l'origine de l'extension en argument — qui répond en
  quelques millisecondes, transmet à l'application, ou la lance.

**Ligne de commande**

| Commande | Effet |
|---|---|
| `TorrentUploader.exe fichier.torrent "magnet:?…"` | Ouvre l'application avec ces éléments en file |
| `TorrentUploader.exe --register` / `--unregister` | Active / retire l'intégration |
| `TorrentUploader.exe --status` | Affiche l'état de l'intégration |
| `TorrentUploader.exe --version` | Affiche la version |

## 14. Développement

| Chemin | Rôle |
|---|---|
| `src-tauri/src/main.rs` | point d'entrée : application, hôte natif ou ligne de commande ; instance unique |
| `src-tauri/src/engine.rs` | file d'attente, envoi, nouveaux essais, confirmation, listes, dossier surveillé |
| `src-tauri/src/rutorrent.rs` | client ruTorrent (Basic/Digest, XML-RPC, `mode=list`, réparation du cache) |
| `src-tauri/src/torrent.rs`, `xmlrpc.rs` | lecture des `.torrent` (bencode) et des liens magnet ; XML-RPC |
| `src-tauri/src/service.rs` | service local : instance unique, réception, jeton |
| `src-tauri/src/nativehost.rs` | relais navigateur → application (lance l'application au besoin) |
| `src-tauri/src/integration.rs` | associations Windows, hôte natif, raccourci |
| `src-tauri/src/update.rs`, `extension.rs` | mises à jour depuis GitHub ; extension embarquée et son dossier |
| `src-tauri/src/commands.rs`, `config.rs`, `paths.rs` | commandes de l'interface, réglages, emplacements |
| `ui/` | l'interface (HTML, CSS, JavaScript, sans framework) |
| `chrome-extension/` | l'extension Chrome / Edge (Manifest V3) |
| `tests/e2e/` | tests de bout en bout : vrai Chrome (extension → hôte → application) ; mises à jour (fausse publication locale, Edge pour l'extension) |
| `tools/` | icônes, captures, notice PDF, dossier de distribution |

Prérequis : [Rust](https://rustup.rs/) (stable, chaîne MSVC avec les outils de compilation C++ de
Visual Studio). Node.js et Chrome pour le test de bout en bout, les captures et la notice PDF.

```bash
cd src-tauri
cargo test                     # tests unitaires (bac à sable)
cargo build --release          # target/release/TorrentUploader.exe
cd ..
python tests/e2e/run_e2e.py --exe src-tauri/target/release/TorrentUploader.exe
node tests/e2e/update.mjs src-tauri/target/release/TorrentUploader.exe
node tools/make_screenshots.mjs
python tools/build_dist.py
```

Les tests unitaires tournent en bac à sable : données redirigées vers un dossier temporaire, faux
serveurs ruTorrent sur l'interface locale, registre limité à une clé de test supprimée ensuite. Le
test de bout en bout lance le vrai exécutable en bac à sable et pointe temporairement sur lui la clé
de registre de l'hôte natif de Chrome, puis la restaure. `tools/build_dist.py` construit
`Torrent Uploader - Distribution` à côté du projet : exécutable, extension (sans sa clé privée),
notice PDF et HTML (`docs/notice.html`) et une archive `.zip` de l'ensemble.

**Contrat avec l'extension**

- **messagerie native** — hôte `com.torrentuploader.host`, réservé à l'extension
  `ejbkdabahogcncpmabcgmenfmefokgjj` (identifiant fixé par la clé publique de son manifeste) ;
- **service HTTP local** — `127.0.0.1:38471` (clé `ipc_port`), routes `/ping`, `/show`, `/add`,
  jeton obligatoire, en-tête `Host` local exigé, CORS accordé aux seules origines
  `chrome-extension://`.

## Signature du code

Signature gratuite fournie par [SignPath.io](https://about.signpath.io/), certificat de la
[SignPath Foundation](https://signpath.org/).

- Les exécutables publiés sont construits depuis ce dépôt par GitHub Actions
  ([`release.yml`](.github/workflows/release.yml)) et signés via SignPath ; rien n'est construit ni
  signé sur une machine personnelle.
- Contributeurs et relecteurs : [DanikumaSpinecho](https://github.com/DanikumaSpinecho)
- Approbateurs (chaque demande de signature est approuvée à la main) :
  [DanikumaSpinecho](https://github.com/DanikumaSpinecho)

**Confidentialité.** Ce programme ne transmet aucune information à d'autres systèmes en réseau, sauf
demande expresse de son utilisateur. Il ne parle qu'à l'adresse de seedbox que vous configurez, et à
lui-même sur l'interface locale (`127.0.0.1`).
