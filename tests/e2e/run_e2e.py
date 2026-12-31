# -*- coding: utf-8 -*-
"""Test de bout en bout : extension Chrome -> hôte natif -> application (Rust).

    python tests/e2e/run_e2e.py --exe <TorrentUploader.exe> [--extension <dossier>] [--headful]

Nécessite Node.js et Google Chrome. Tout se passe dans un bac à sable :

* données de l'application dans un dossier temporaire (variable
  TORRENT_UPLOADER_DATA_DIR, héritée par Chrome, l'hôte natif et l'application) ;
* Chrome lancé avec un profil temporaire ;
* faux trackers sur la boucle locale ; aucune seedbox contactée.

Une seule écriture hors du bac à sable, inévitable : Chrome ne trouve les hôtes
natifs que par le registre. La clé
    HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.torrentuploader.host
est donc pointée sur un manifeste de test le temps du test, puis RESTAURÉE à
l'identique (ou supprimée si elle n'existait pas). L'application de test ouvre
brièvement une vraie fenêtre, fermée ensuite automatiquement.
"""

from __future__ import annotations

import argparse
import json
import os
import socket
import subprocess
import sys
import tempfile
import threading
import time
import winreg
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from socketserver import ThreadingMixIn

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SANDBOX = Path(tempfile.mkdtemp(prefix="tu-e2e-"))
os.environ["TORRENT_UPLOADER_DATA_DIR"] = str(SANDBOX)

HOST_NAME = "com.torrentuploader.host"
EXTENSION_ID = "ejbkdabahogcncpmabcgmenfmefokgjj"
CHROME_KEY = r"Software\Google\Chrome\NativeMessagingHosts" + "\\" + HOST_NAME


def bencode(v) -> bytes:
    if isinstance(v, int):
        return b"i%de" % v
    if isinstance(v, bytes):
        return b"%d:%s" % (len(v), v)
    if isinstance(v, str):
        return bencode(v.encode("utf-8"))
    if isinstance(v, list):
        return b"l" + b"".join(bencode(x) for x in v) + b"e"
    return b"d" + b"".join(bencode(k) + bencode(v[k]) for k in sorted(v)) + b"e"


def torrent_bytes(name: str) -> bytes:
    info = {b"name": name.encode("utf-8"), b"piece length": 262144, b"pieces": b"\0" * 20, b"length": 3_145_728}
    return b"d8:announce23:http://tracker.test/ann4:info" + bencode(info) + b"e"


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


# --------------------------------------------------------------------------- #
#  Faux tracker : téléchargements publics et privés (cookie de session)
# --------------------------------------------------------------------------- #

PAGE = (b'<a href="/private/prive.torrent">t</a> '
        b'<a href="magnet:?xt=urn:btih:D12FE1C06BBA254A9DC9F519B335AA7C1367A88A&amp;dn=Page%20Magnet">m</a> '
        b'<a href="/forum">forum</a>')


def tracker(host: str):
    files = {
        "/dl/capture-simple.torrent": ("Capture Simple.torrent", "Capture Simple"),
        "/dl/capture-supprimee.torrent": ("Capture Supprimee.torrent", "Capture Supprimee"),
        "/dl/non-capture.torrent": ("Non Capture.torrent", "Non Capture"),
        "/private/prive.torrent": ("Prive.torrent", "Torrent Prive"),
        "/private/repli.torrent": ("Repli.torrent", "Torrent Repli"),
    }

    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *a):
            pass

        def _send(self, code, body, ctype, extra=None):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            for k, v in (extra or {}).items():
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            path = self.path.split("?")[0]
            if path == "/login":
                return self._send(200, b"<p>connecte</p>", "text/html", {"Set-Cookie": "session=ok; Path=/"})
            if path == "/page":
                return self._send(200, PAGE, "text/html")
            if path == "/dl/document.pdf":
                return self._send(200, b"%PDF-1.4 faux", "application/pdf",
                                  {"Content-Disposition": 'attachment; filename="document.pdf"'})
            if path in files:
                if path.startswith("/private/") and "session=ok" not in (self.headers.get("Cookie") or ""):
                    return self._send(403, b"<html>connectez-vous</html>", "text/html")
                filename, name = files[path]
                return self._send(200, torrent_bytes(name), "application/x-bittorrent",
                                  {"Content-Disposition": 'attachment; filename="%s"' % filename})
            self._send(404, b"", "text/html")

    class Server(ThreadingMixIn, HTTPServer):
        daemon_threads = True

    srv = Server((host, 0), Handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, "http://%s:%d" % (host, srv.server_port)


# --------------------------------------------------------------------------- #

def read_key():
    try:
        key = winreg.OpenKey(winreg.HKEY_CURRENT_USER, CHROME_KEY)
    except OSError:
        return None
    try:
        return winreg.QueryValueEx(key, "")[0]
    except OSError:
        return None
    finally:
        winreg.CloseKey(key)


def write_key(value):
    if value is None:
        try:
            winreg.DeleteKey(winreg.HKEY_CURRENT_USER, CHROME_KEY)
        except OSError:
            pass
    else:
        key = winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, CHROME_KEY)
        winreg.SetValueEx(key, "", 0, winreg.REG_SZ, value)
        winreg.CloseKey(key)


def pid_listening(port: int):
    out = subprocess.run(["netstat", "-ano", "-p", "TCP"], capture_output=True,
                         encoding="oem", errors="replace").stdout or ""
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 5 and parts[1] == "127.0.0.1:%d" % port and parts[3] == "LISTENING":
            return int(parts[4])
    return None


def wait_listening(port: int, timeout: float = 20):
    end = time.time() + timeout
    while time.time() < end:
        pid = pid_listening(port)
        if pid:
            return pid
        time.sleep(0.3)
    return None


def queue_names():
    try:
        return [i["name"] for i in json.loads((SANDBOX / "file-attente.json").read_text(encoding="utf-8"))]
    except (OSError, ValueError):
        return []


def run_node(scenario: str, env: dict, headful: bool) -> list:
    out = SANDBOX / ("resultats-%s.json" % scenario)
    cmd = ["node", str(HERE / "extension.mjs")] + (["--headful"] if headful else [])
    subprocess.run(cmd, env={**os.environ, **env, "SCENARIO": scenario, "OUT": str(out)}, timeout=300)
    return json.loads(out.read_text(encoding="utf-8")) if out.exists() else [
        {"name": "scénario %s" % scenario, "ok": False, "detail": "aucun résultat"}]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", default=str(ROOT / "src-tauri" / "target" / "release" / "TorrentUploader.exe"))
    ap.add_argument("--extension", default=str(ROOT / "chrome-extension"))
    ap.add_argument("--headful", action="store_true")
    ap.add_argument("--screenshots", help="dossier où enregistrer les captures de la notice")
    args = ap.parse_args()
    exe = Path(args.exe).resolve()
    if not exe.is_file():
        print("exécutable introuvable :", exe)
        return 2

    port = free_port()
    (SANDBOX / "config.json").write_text(json.dumps({
        "url": "http://127.0.0.1:9/rutorrent", "auto_refresh": False, "ipc_port": port}), encoding="utf-8")
    manifest = SANDBOX / (HOST_NAME + ".json")
    manifest.write_text(json.dumps({
        "name": HOST_NAME, "description": "test", "path": str(exe), "type": "stdio",
        "allowed_origins": ["chrome-extension://%s/" % EXTENSION_ID]}), encoding="utf-8")
    trk1, url1 = tracker("127.0.0.1")
    trk2, url2 = tracker("127.0.0.2")          # hors des permissions de l'extension
    dl_dir = SANDBOX / "telechargements"
    dl_dir.mkdir()
    env = {"EXT_DIR": str(Path(args.extension).resolve()), "EXT_ID": EXTENSION_ID,
           "TRK1": url1, "TRK2": url2, "DL_DIR": str(dl_dir),
           "MANIFEST": str(manifest), "MISSING": str(SANDBOX / "absent.json"), "CHROME_KEY": CHROME_KEY}
    if args.screenshots:
        Path(args.screenshots).mkdir(parents=True, exist_ok=True)
        env["SHOTS"] = str(Path(args.screenshots).resolve())

    previous = read_key()
    results = []
    app = None
    try:
        write_key(str(manifest))

        # ---- scénario 1 : application ouverte -------------------------------
        app = subprocess.Popen([str(exe)])
        results.append({"name": "application de test démarrée", "ok": wait_listening(port) is not None, "detail": ""})
        results += run_node("running", env, args.headful)
        time.sleep(1)
        names = queue_names()
        results.append({"name": "application : file d'attente", "ok": True, "detail": json.dumps(names, ensure_ascii=False)})
        expected = ["Capture Simple", "Capture Supprimee", "Torrent Prive", "Torrent Repli", "Essai E2E",
                    "Page Magnet", "Attente E2E"]
        for name in expected:
            results.append({"name": "application : « %s » reçu" % name, "ok": name in names, "detail": ""})
        results.append({"name": "application : rien de plus que prévu (doublons écartés)",
                        "ok": len(names) == len(expected), "detail": json.dumps(names, ensure_ascii=False)})
        copies = list((SANDBOX / "recus").glob("*.torrent"))
        results.append({"name": "application : chaque .torrent copié dans « recus »",
                        "ok": len(copies) >= 4, "detail": str(len(copies))})
        app.kill()
        app.wait(10)
        app = None
        (SANDBOX / "file-attente.json").unlink(missing_ok=True)

        # ---- scénario 2 : application fermée --------------------------------
        results += run_node("closed", env, args.headful)
        pid = pid_listening(port)
        results.append({"name": "l'application lancée par l'hôte écoute bien", "ok": pid is not None,
                        "detail": "pid %s" % pid})
        results.append({"name": "l'application lancée reçoit le magnet", "ok": "Essai E2E" in queue_names(), "detail": ""})
        if pid:
            subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True)
    finally:
        if app:
            app.kill()
        write_key(previous)
        trk1.shutdown()
        trk2.shutdown()

    restored = read_key() == previous
    results.append({"name": "registre restauré à l'identique", "ok": restored,
                    "detail": "absent" if previous is None else "valeur d'origine"})
    print()
    failed = [r for r in results if not r["ok"]]
    for r in results:
        print("%s %s%s" % ("[OK]   " if r["ok"] else "[ECHEC]", r["name"],
                           ("  " + r["detail"]) if r.get("detail") and not r["ok"] else ""))
    print("\n%d vérifications, %d échec(s)" % (len(results), len(failed)))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
