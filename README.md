# Chording

A forkable, all-Rust re-creation of the [Chordai](https://chordai.net) Android app.
It imports audio, detects a chord timeline plus key and BPM, and shows chord
diagrams from a bundled dictionary. The UI runs on `eframe`/`egui`; every line of
application logic is Rust except a few small Java helpers for Android's file
picker, audio playback and microphone capture.

The reference APK (`Chordai.apk`) is only used as a source for data files and
behaviour. Nothing from it is loaded at runtime.

## What is included

- Beat-width chord timeline that scrolls smoothly during playback, with chord
  names overlaid exactly where each chord enters the waveform
- Simple media controls: play/pause, back and forward ten seconds, and a seek bar
- Key and BPM detection, with an estimated beat phase for the timeline grid
- Transpose and capo on the song screen; chord names and diagrams change
  without re-analysing the audio
- Tap a beat to correct its chord, saved with the song, with undo
- Generated guitar fingerings and fretboard diagrams for the previous, current
  and next chord, using the reference app's basic chord list
- URL import: direct audio URLs, YouTube, and SoundCloud
- Local and downloaded audio in MP3, M4A/AAC, WAV, FLAC, OGG and AIFF
- Android file picker (SAF) and a desktop file picker
- A native tuner with the look of
  [open-guitar-tuner](https://github.com/brings-me-my-scarves-and-water/open-guitar-tuner):
  a case-green readout, a ±50 cent meter and seven guitar tunings. A separate
  browser copy of the open-guitar-tuner web app (with bass, ukulele and violin
  choices) runs from `web/tuner/` with `python3 scripts/serve-tuner-web.py`
- Stems tab on 64-bit Android phones: split a song into six tracks
  (Standard or High quality) or into two Karaoke tracks (vocals and
  instrumental), mix them, play the mix and export it as a WAV file
- A persistent library (`library.json`, `audio/`, `analyses/`)
- A dark navy / cream mobile UI modelled on Chordai: bottom tabs, a waveform
  timeline with cream chord pills, and a tuner headstock. Figtree is
  bundled, so the typography does not depend on system fonts.

## Look and feel

The app is designed as a phone app first:

- **Chords** - an import card, generated cover tiles, and a library list.
  Adding audio opens the chord screen and analyses it automatically.
- **Song** - a borderless page that fits one phone screen: key, tempo with a
  one-BPM trim and Reset, and length, with the progression in roman numerals
  underneath. The key badge follows transpose and capo, so it always agrees with
  the chord names. Transpose and capo each take half of one row; then a
  horizontally scrolling, beat-width timeline
  with chord names at their entry point, an optional beat grid and a playhead,
  icon media controls and a draggable seek bar. Dragging the waveform jogs
  playback; tapping a beat opens the chord correction sheet. Three compact
  guitar diagrams below the timeline share one baseline and show the previous,
  current and next chord as playback moves.
- **Tuner** - the native tuner: a case-green readout, a ±50 cent meter with a
  ±5 cent target band, string rows and Auto / Start tuning controls. A pill in
  the top bar opens the tuning menu (Standard, Drop D, Half Step Down, Whole
  Step Down, Open G, Open D, DADGAD). Tapping a string plays its reference
  pitch. The microphone is opened only while tuning, and Android's RECORD_AUDIO
  permission is requested the first time it is needed.

Navigation is a bottom bar with an active pill. The bar is hidden on the song
screen, which uses a back arrow and a Re-analyse action instead. The Android
build supplies a matching dark theme and launcher icon in `crates/app/res/`, and
handles Android 15 edge-to-edge insets from Rust.

Design rule: do not add hint text for obvious controls. Do not explain simple
controls in the UI (for example, "M mute · S solo" or "Muted tracks stay out").
Keep text for errors, results and confirmations only. Users figure out the
controls. Use this rule for every new page and design change.

## What was intentionally left out

- Lyrics and Whisper transcription
- MIDI export
- Pixel-perfect Chordai branding
- Exact ML parity with Chordai

Analysis is deterministic DSP only: a 4096-point FFT chromagram, triad/seventh
template matching, Krumhansl–Schmuckler key correlation, and onset autocorrelation
for tempo. The analysis itself uses no ML models. Stems and Karaoke use the
on-device models described below.

## Repository layout

```
scripts/             Fetch helpers for the real-recording benchmark and the tuner web server
web/tuner/           open-guitar-tuner web app (MIT), separate browser copy
crates/core/         Pure Rust engine (no Android dependencies)
  src/audio.rs      Symphonia decoding to mono 44.1 kHz PCM
  src/analysis/     Chroma, chords, key, tempo, top-level analyze()
  src/dictionary.rs Embedded chord/tuning data and fingering generation
  src/source.rs     URL classification, download, local copy
  src/library.rs    JSON-backed persistent library
  data/             JSON extracted from the reference APK
crates/app/         eframe UI and Android entry point
  src/app.rs        App state, navigation, jobs, auto-analysis, segments_to_rows()
  src/ui/theme.rs   Palette, Figtree fonts, cards, chips, fretboard painting
  src/ui/           Chords, song, Stems and tuner screens
  src/tuner.rs      Tuner state, smoothing and microphone lifecycle
  src/android.rs    JNI bridge for the picker, microphone and window insets
  src/preview.rs    Test-only CPU renderer that writes phone-layout screenshots
  assets/           Figtree TTFs and the OFL licence
  res/              Android theme colours/styles and launcher icon
  java/             File picker, audio player, microphone, tone and haptic helpers
docs/               Design, plan, and verification notes
```

## Toolchain

- Rust 1.95+ with the Android targets
  (`armv7-linux-androideabi`, `aarch64-linux-android`). This was verified with
  Rust 1.100.0, which `rust-toolchain.toml` pins.
- Android SDK with platform 35 and build-tools 36.
- Android NDK 29.0.14206865.
- A JDK 17-compatible `javac` for D8. Newer JDKs work if `javac --release 17` is
  forced.
- [`cargo-apk2`](https://crates.io/crates/cargo-apk2) 1.5+.

`innertube-rs` embeds QuickJS for YouTube signature handling. Its `rquickjs-sys`
crate does not ship Android bindings, so the build enables its `bindgen` feature
and points bindgen at the NDK sysroot for each target. Export these variables
before an Android build (adjust paths):

```bash
export ANDROID_HOME="$HOME/tools/android"
export ANDROID_NDK_ROOT="$ANDROID_HOME/ndk/29.0.14206865"
export JAVA_HOME="/path/to/jdk-17"
export PATH="$HOME/.cargo/bin:$ANDROID_HOME/cmdline-tools/latest/bin:$ANDROID_HOME/build-tools/36.0.0:$PATH"

SYSROOT="$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/sysroot"
export BINDGEN_EXTRA_CLANG_ARGS_armv7_linux_androideabi="--target=armv7a-linux-androideabi29 --sysroot=$SYSROOT -isystem $SYSROOT/usr/include -isystem $SYSROOT/usr/include/arm-linux-androideabi -D__ANDROID_API__=29"
export BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android="--target=aarch64-linux-android29 --sysroot=$SYSROOT -isystem $SYSROOT/usr/include -isystem $SYSROOT/usr/include/aarch64-linux-android -D__ANDROID_API__=29"
```

If the host JDK is newer than 17, `javac` may emit class files that D8 cannot read
(`Unsupported class file major version 71` with JDK 27). Point `JAVA_HOME` at a
small shim directory whose `bin/javac` runs the real compiler with `--release 17`
and whose other tools (`jar` in particular) are symlinks to the real JDK `bin/`.

Also make sure the rustup toolchain from `rust-toolchain.toml` is on `PATH`
(`$HOME/.cargo/bin` first): a system `cargo` without the Android targets will fail
with `can't find crate for core`.

If your `/tmp` is small, also set `TMPDIR` and
`JAVA_TOOL_OPTIONS=-Djava.io.tmpdir=<a roomy directory>`.

## Build and run

Desktop:

```bash
cargo test --workspace
cargo run -p chordai-app
```

Desktop data lives in `~/.local/share/chordai-rs` by default. Override it with
`CHORDAI_DATA_DIR=/some/dir`.

Real-recording benchmark (key and tempo regression on ten worship tracks):

```bash
scripts/fetch-real-recordings.sh   # downloads into the gitignored tests/data/real
cargo test -p chordai-core --test real_world -- --ignored --nocapture
```

The audio is not checked in. Tempo passes at half or double time; key must
match. Set `CHORDAI_REAL_DIR` to use recordings from another folder.

Cross-genre, cross-era catalog (490 real recordings from 1942 to 2024,
including Christmas and Gospel; key is advisory, chord coverage is gated):

```bash
cargo test -p chordai-core --release --test genres -- --ignored --nocapture
```

Unattended overnight tuning (runs locally, no AI or network needed after the
recordings are present):

```bash
scripts/overnight-optimize.sh --hours 8 --apply
```

It caches the audio features once under `target/overnight-cache`, then searches
key, tempo and chord settings against the 490-song catalog and the 10 strict
worship tracks. The score combines key hits, tempo hits, chord coverage, strict
worship passes and chord-change timing on synthetic mixes. A held-out group of
songs guards against overfitting. It writes a report to
`target/overnight/report.md`; with `--apply`, better defaults are written into
`crates/core/src/analysis/tuning.rs` only after the core tests pass.

To render the phone layout without a display server (the test writes PPM files):

```bash
CHORDAI_PREVIEW_DIR=/tmp/chordai-previews \
  cargo test -p chordai-app render_screens -- --ignored
```

Android release APK:

```bash
cargo apk2 build --release -p chordai-app --lib
# output: target/release/apk/Chording.apk
adb install -r target/release/apk/Chording.apk
```

Release builds use a private signing key that is not in git. `cargo-apk2` reads
the key path and password from two environment variables:

```bash
source crates/app/release-signing.env   # local secrets, gitignored
cargo apk2 build --release -p chordai-app --lib
```

For CI, set `CARGO_APK_RELEASE_KEYSTORE` and
`CARGO_APK_RELEASE_KEYSTORE_PASSWORD` as repository secrets. Back up the
keystore and password: every release must use the same key, or Android will not
install it as an update. The checked-in `crates/app/debug.keystore` (password
`android`) is for local testing only and is not used to sign releases.

## Stem separation

On 64-bit (arm64) Android phones, a song can be split into six stems: vocals,
drums, bass, guitar, piano and other. Standard takes one pass and High quality
averages two passes. The 55 MB model downloads on first use. The Karaoke choice
uses a smaller 2-stem Spleeter model (38 MB) and keeps only vocals and
instrumental, so it is much faster. 32-bit phones show "Stems need a 64-bit
phone." and keep the rest of the app.

The Stems tab in the bottom navigation is a separate feature with its own song
list (`stems_library/`) and audio files, not shared with the Chords library. Add
a song from the device on the Stems page, separate it, mix the tracks with mute,
solo and volume, play the mix, and export it as a 16-bit stereo 44.1 kHz WAV.
The mix is saved per song beside the stem files. On Android exports go to
`Downloads/Chording` (`StemExport.java`); on desktop they go to
`<library>/exports`.

The separation engine (`jPaauwe/demucs-android`, MIT) is built from source into
`crates/app/libs/arm64-v8a/libsdengine.so` before an Android build. Engine
source and build output stay out of git under `target/stems-engine/`:

```bash
scripts/build-stems-engine.sh android --model  # Android library, plus model
scripts/build-stems-engine.sh host --model     # host library for desktop tests
```

`--model` downloads `htdemucs_6s.safetensors` into
`target/stems-engine/models/` and checks its SHA-256. The script also fetches
the sherpa-onnx C API and ONNX Runtime libraries for Karaoke mode.
`crates/app/libs/` is gitignored; `[package.metadata.android] runtime_libs =
"libs"` ships it in the APK. The weights are MIT; see `THIRD_PARTY_NOTICES.md`
for all licences.

Engine accuracy test on the host CPU (needs the host library and model):

```bash
cargo test --release -p chordai-app --test stems_engine -- --ignored --nocapture
```

Set `CHORDAI_STEMS_CLIP` and `CHORDAI_STEMS_OUT` to time a real clip with the
same command and `benchmark_real_clip`.

## Where to fork

- **DSP / analysis**: `crates/core/src/analysis/`. `mod.rs::analyze` is the entry
  point; thresholds live in `chords.rs`, key profiles in `key.rs`, and the tempo
  search range in `tempo.rs`.
- **Chord and tuning data**: `crates/core/data/*.json` and
  `crates/core/src/dictionary.rs`. Fingerings are generated, not stored.
- **URL handling**: `crates/core/src/source.rs`. `classify_url` is the routing
  point; `download` streams direct URLs and resolves YouTube/SoundCloud.
- **Library format**: `crates/core/src/library.rs`. It is plain JSON plus files,
  so it is easy to migrate or replace with SQLite.
- **Screens and flow**: `crates/app/src/app.rs` and `crates/app/src/ui/`. To drop
  a feature, remove its tab or hide its controls; the core is independent of the UI.
- **Android picker**: `crates/app/java/com/chordairust/app/ImportActivity.java`
  and `crates/app/src/android.rs`.
- **Playback**: `crates/app/src/player.rs` (JNI/MediaPlayer on Android, rodio on
  desktop), `crates/app/java/com/chordairust/app/AudioPlayer.java` and
  `StemPlayer.java`.
- **Stem separation**: `crates/app/src/stems_engine.rs` (library wrapper),
  `crates/app/src/stems.rs` (job), `crates/core/src/stems.rs` (model, mix,
  WAV helpers), `crates/app/src/ui/stems.rs` (Stems page) and
  `crates/app/java/com/chordairust/app/StemExport.java` (export to Downloads).

## Known limitations

- Analysis is tuned for synthetic tests and short clips; real-music thresholds may
  need adjustment.
- Opus/WebM and WMA are not supported by symphonia; convert them to MP3 or M4A
  before importing.
- YouTube and SoundCloud resolution depends on those services and on network
  access. A direct audio URL is the reliable fallback.
- Android target 35 blocks cleartext HTTP, so use `https://` direct URLs (the
  manifest does not opt into cleartext traffic).
- Figtree covers Latin text. CJK titles are stored correctly but may render as
  boxes; add a fallback font in `theme::install` before relying on them visually.
- Downloads, decoding, waveform rendering, and analysis run on background threads;
  the UI shows a spinner and disables duplicate actions while they run. There is
  no cancellation yet.
- The beat phase is estimated from onsets, so the grid can be off by a beat on
  syncopated music. Playback has no gapless transition, looping or background
  service, and desktop playback needs a working output device.
- The UI was checked with the headless renderer at 320x640, 390x844, 390x1700,
  and 820x600, not on a physical phone. No Android device was available during
  development, so on-device install, picker behaviour, and real touch feel remain
  unverified.
