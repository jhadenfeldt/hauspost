"""Builds hauspost.hadenfeldt.dev: python3 site/build.py FOLDER. Needs the package Markdown."""

import re
import shutil
import sys
from pathlib import Path

import markdown

HERE = Path(__file__).parent
ROOT = HERE.parent
ABOUT = "An open source mail app for Android. All your accounts in one quiet inbox, and no server in between."


def mark():
    """The logo, from the app's own icon."""
    icon = (ROOT / "android/app/src/main/res/drawable/ic_foreground.xml").read_text()
    return "".join(f'<path d="{d}"/>' for d in re.findall(r'pathData="([^"]+)"', icon))


def phone(found):
    name, alt = found.groups()
    return (f'<picture class="phone"><source srcset="/img/{name}-dark.webp" media="(prefers-color-scheme: dark)">'
            f'<img src="/img/{name}-light.webp" width="780" height="1688" alt="{alt}"></picture>')


def write(folder, path, title, page):
    html = (HERE / "frame.html").read_text()
    page = re.sub(r"\{\{phone (\w+) ([^}]+)\}\}", phone, page)
    for name, value in {"title": title, "about": ABOUT, "path": path, "mark": mark(), "page": page}.items():
        html = html.replace("{{" + name + "}}", value)
    assert "{{" not in html
    to = folder / path.strip("/") / "index.html"
    to.parent.mkdir(parents=True, exist_ok=True)
    to.write_text(html)


def build(folder):
    shutil.copytree(HERE / "img", folder / "img", dirs_exist_ok=True)
    for name in ("style.css", "geist.woff2"):
        shutil.copy(HERE / name, folder)
    (folder / "icon.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="22 22 64 64"><rect x="22" y="22" width="64" height="64" rx="15" fill="#131518"/>'
        f'<g fill="#8AB4F8">{mark()}</g></svg>')
    write(folder, "/", "Hauspost: all your mail in one quiet inbox", (HERE / "index.html").read_text())
    policy = markdown.markdown((ROOT / "PRIVACY.md").read_text(), extensions=["sane_lists"])
    write(folder, "/privacy/", "Privacy policy of Hauspost", f'<main class="text">{policy}</main>')


if __name__ == "__main__":
    build(Path(sys.argv[1]))
