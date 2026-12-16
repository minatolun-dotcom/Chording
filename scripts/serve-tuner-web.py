#!/usr/bin/env python3
"""Serve the tuner web app locally for testing in a browser.

    python3 scripts/serve-tuner-web.py

Open http://localhost:7788/. The microphone works on localhost without HTTPS
because browsers treat localhost as a secure context. To open it from a phone
on the same network, set TUNER_HOST=0.0.0.0, but note that the microphone needs
HTTPS on a non-localhost address.

The app lives in web/tuner/ and is a copy of open-guitar-tuner (MIT licence).
"""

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

# The upstream app registers sw.js for offline use. On localhost that cache
# hides edited files from the browser, so the test server replaces sw.js with a
# worker that clears all caches, unregisters itself and reloads open pages.
# Android does not bundle sw.js, and the deployed web app keeps the real one.
REMOVE_CACHE_SW = """\
self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (event) => {
  event.waitUntil((async () => {
    const keys = await caches.keys();
    await Promise.all(keys.map((key) => caches.delete(key)));
    await self.registration.unregister();
    const windows = await self.clients.matchAll({ type: 'window' });
    await Promise.all(windows.map((client) => client.navigate(client.url).catch(() => {})));
  })());
});
"""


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
            data = REMOVE_CACHE_SW.encode()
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
