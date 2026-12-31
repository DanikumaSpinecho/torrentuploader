# -*- coding: utf-8 -*-
"""Génère la notice d'utilisation (docs/notice.html) à partir de README.fr.md.

    python tools/make_notice.py

La notice reprend les sections destinées aux utilisateurs (jusqu'à « Fonctionnement »
inclus) ; elle sert aussi à produire le PDF (tools/notice_pdf.mjs). Ne modifiez donc
pas docs/notice.html à la main : modifiez README.fr.md, puis relancez cet outil.
"""

from __future__ import annotations

import html
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
STOP = "## 14."                      # la suite (développement, signature) ne concerne pas l'utilisateur


def slug(title: str) -> str:
    """Ancre à la manière de GitHub, pour que le sommaire du README fonctionne tel quel."""
    s = title.strip().lower()
    s = re.sub(r"[^\w\- ]", "", s, flags=re.UNICODE)
    return s.replace(" ", "-")


def inline(text: str) -> str:
    keep = []

    def stash(m):
        keep.append(m.group(0))
        return "\0%d\0" % (len(keep) - 1)

    text = re.sub(r"<kbd>.*?</kbd>", stash, text)
    text = html.escape(text, quote=False)
    text = re.sub(r"`([^`]+)`", lambda m: "<code>%s</code>" % m.group(1), text)
    text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)
    text = re.sub(r"(?<![\w*])\*(?!\s)(.+?)(?<!\s)\*(?![\w*])", r"<em>\1</em>", text)
    text = re.sub(r"\[([^\]]+)\]\(#([^)]+)\)", r'<a href="#\2">\1</a>', text)
    text = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r'<a href="\2">\1</a>', text)
    return re.sub(r"\0(\d+)\0", lambda m: keep[int(m.group(1))], text)


def convert(md: str) -> tuple[str, str]:
    lines = md.split(STOP)[0].splitlines()
    title = lines[0].lstrip("# ").strip()
    out, i = [], 1
    while i < len(lines):
        line = lines[i]
        if not line.strip() or line.startswith("*[English"):
            i += 1
        elif line.startswith("## "):
            text = line[3:].strip()
            out.append('<h2 id="%s">%s</h2>' % (slug(text), inline(text)))
            i += 1
        elif m := re.match(r"!\[([^\]]*)\]\(docs/([^)]+)\)", line):
            out.append('<figure><img src="%s" alt="%s"><figcaption>%s</figcaption></figure>'
                       % (m.group(2), html.escape(m.group(1)), html.escape(m.group(1))))
            i += 1
        elif line.startswith("|"):
            rows = []
            while i < len(lines) and lines[i].startswith("|"):
                cells = [c.strip() for c in lines[i].strip().strip("|").split("|")]
                if not all(re.fullmatch(r":?-+:?", c) for c in cells):
                    rows.append(cells)
                i += 1
            head = "".join("<th>%s</th>" % inline(c) for c in rows[0])
            body = "".join("<tr>%s</tr>" % "".join("<td>%s</td>" % inline(c) for c in r) for r in rows[1:])
            out.append("<table><tr>%s</tr>%s</table>" % (head, body))
        elif line.startswith(">"):
            block = []
            while i < len(lines) and lines[i].startswith(">"):
                block.append(lines[i].lstrip("> ").rstrip())
                i += 1
            out.append('<div class="note">%s</div>' % inline(" ".join(block)))
        elif re.match(r"(\d+\.|-) ", line):
            ordered = line[0].isdigit()
            items = []
            while i < len(lines) and (re.match(r"(\d+\.|-) ", lines[i]) or (lines[i].startswith("  ") and items)):
                if re.match(r"(\d+\.|-) ", lines[i]):
                    items.append(re.sub(r"^(\d+\.|-) ", "", lines[i]).strip())
                else:
                    items[-1] += " " + lines[i].strip()
                i += 1
            tag = 'ol class="steps"' if ordered else "ul"
            out.append("<%s>%s</%s>" % (tag, "".join("<li>%s</li>" % inline(t) for t in items), tag.split()[0]))
        else:
            para = []
            while i < len(lines) and lines[i].strip() and not re.match(r"(#|\||>|!\[|(\d+\.|-) )", lines[i]):
                para.append(lines[i].strip())
                i += 1
            out.append("<p>%s</p>" % inline(" ".join(para)))
    return title, "\n".join(out)


def main():
    md = (ROOT / "README.fr.md").read_text(encoding="utf-8")
    version = re.search(r'^version = "([^"]+)"', (ROOT / "src-tauri" / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1)
    title, body = convert(md)
    body = body.replace('<ol class="steps"><li><a href="#1-', '<ol class="toc"><li><a href="#1-', 1)
    body = re.sub(r'<li><a href="#14-[^"]*">.*?</a></li>', "", body)          # section absente de la notice
    body = body.replace('<h2 id="sommaire">Sommaire</h2>', "<h3>Sommaire</h3>")
    css = (ROOT / "tools" / "notice.css").read_text(encoding="utf-8")
    page = f"""<!DOCTYPE html>
<html lang="fr">
<head>
<meta charset="utf-8">
<title>{title} — Notice d'utilisation</title>
<style>
{css}</style>
</head>
<body>
<div class="page">
<div class="cover">
  <img src="images/icone.png" alt="">
  <div>
    <h1>{title}</h1>
    <p>Notice d'utilisation</p>
  </div>
</div>
<!-- Généré par tools/make_notice.py à partir de README.fr.md : ne pas modifier à la main. -->
{body}
<p class="small" style="margin-top:30px">Torrent Uploader {version} — notice générée à partir du dépôt.</p>
</div>
</body>
</html>
"""
    (ROOT / "docs" / "notice.html").write_text(page, encoding="utf-8")
    print("notice écrite : docs/notice.html")


if __name__ == "__main__":
    main()
