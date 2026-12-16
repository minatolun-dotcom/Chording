#!/usr/bin/env python3
"""Serve the tuner web app locally for testing in a browser.

    python3 scripts/serve-tuner-web.py

Open http://localhost:7788/. The microphone works on localhost without HTTPS
because browsers treat localhost as a secure context. To open it from a phone
on the same network, set TUNER_HOST=0.0.0.0, but note that the microphone needs
HTTPS on a non-localhost address.

The app lives in web/tuner/ and is a copy of open-guitar-tuner (MIT licence).
"""

import hashlib
import http.server
import os
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PUBLIC = ROOT / "web" / "tuner" / "public"
HOST = os.environ.get("TUNER_HOST", "127.0.0.1")
PORT = int(os.environ.get("TUNER_PORT", "7788"))

CONTENT_TYPES = {
    ".html": "text/html; charset=utf-8",
    ".js": "application/javascript; charset=utf-8",
    ".mjs": "application/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".json": "application/json; charset=utf-8",
    ".svg": "image/svg+xml",
    ".ico": "image/x-icon",
    ".png": "image/png",
    ".webmanifest": "application/manifest+json",
    ".txt": "text/plain; charset=utf-8",
}

SHELL_FILES = [
    "index.html",
    "style.css",
    "tuner.js",
    "notes.js",
    "utils.js",
    "pitch-worklet.js",
    "manifest.webmanifest",
]


def build_id() -> str:
    digest = hashlib.sha256()
    for name in SHELL_FILES:
        path = PUBLIC / name
        if path.exists():
            digest.update(path.read_bytes())
    return digest.hexdigest()[:12]


class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(PUBLIC), **kwargs)

    def guess_type(self, path):
        suffix = Path(path).suffix.lower()
        if suffix in CONTENT_TYPES:
            return CONTENT_TYPES[suffix]
        return super().guess_type(path)

    def do_GET(self):
        route = self.path.split("?", 1)[0]
        if route == "/sw.js":
            # Stamp the cache name like deploy.sh does, so a content change
            # makes a new offline cache instead of serving the old files.
            body = (PUBLIC / "sw.js").read_text().replace("__BUILD_ID__", build_id())
            data = body.encode()
            self.send_response(200)
            self.send_header("Content-Type", CONTENT_TYPES[".js"])
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(data)
            return
        super().do_GET()

    def end_headers(self):
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        super().end_headers()

    def log_message(self, *args):
        pass


if __name__ == "__main__":
    if not PUBLIC.is_dir():
        raise SystemExit(f"Missing web app directory: {PUBLIC}")
    server = http.server.ThreadingHTTPServer((HOST, PORT), Handler)
    print(f"Tuner web app: http://localhost:{PORT}/")
    if HOST == "0.0.0.0":
        print("On this network: use the machine's LAN address with the same port.")
        print("A phone needs HTTPS before the microphone will work.")
    print("Ctrl-C to stop.")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
