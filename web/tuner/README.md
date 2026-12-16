# Tuner web app

This is the complete tuner app from
[open-guitar-tuner](https://github.com/brings-me-my-scarves-and-water/open-guitar-tuner)
by brings-me-my-scarves-and-water, used as the Chording tuner page.

The UI, design, functions and YIN pitch detector come from upstream. This copy
adds an instrument and tuning picker (Guitar, Bass, Ukulele and Violin) in
`public/notes.js`, `public/tuner.js`, `public/index.html` and `public/style.css`.
The YIN algorithm is unchanged; the chosen instrument only sets the detector's
pitch range and high-pass corner. The upstream project is MIT licensed; see
`LICENSE`.

On Android, the same files are bundled into the app and served to a WebView
from a local HTTPS origin (`https://appassets.androidplatform.net`) by
`crates/app/java/com/chordairust/app/TunerWeb.java`. The service worker is not
used there because every file is already local.

## Run locally

From the repository root:

```shell
python3 scripts/serve-tuner-web.py
```

Open <http://localhost:7788/>. Browsers allow microphone access on localhost
without HTTPS. A phone on another address needs HTTPS for the microphone.
The local server replaces `sw.js` with a self-removing worker that clears its
old offline cache, so a reload shows edited files. After an edit, reload twice
the first time so the old cached page is dropped.

## Test the pitch detector

```shell
cd web/tuner
node functions/detectPitch.js
```

## Files

- `public/` — the app served to the browser (`index.html`, `style.css`,
  `tuner.js`, `pitch-worklet.js`, `notes.js`, `utils.js`, icons, service worker)
- `functions/detectPitch.js` — reference YIN implementation and the test suite
- `package.json` — upstream package metadata (`npm test` runs the test suite)
- `LICENSE` — upstream MIT licence

Source: <https://github.com/brings-me-my-scarves-and-water/open-guitar-tuner>
