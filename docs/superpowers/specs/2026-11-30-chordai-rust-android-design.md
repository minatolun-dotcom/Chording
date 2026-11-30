# Chordai in Rust (Android) — design

Date: 2026-11-30
Status: final, awaiting approval

## Intent and why

The user wants their own forkable version of Chordai (chordai.net), written in Rust, so
they can strip features they don't want and add their own later. They chose a **native
Android app**, not desktop or CLI. This is a re-creation of the product experience and a
useful subset of its features, not a byte-for-byte clone of the shipped APK.

## Goals

1. An installable Android APK whose UI and analysis engine are entirely Rust.
2. First version includes:
   - **Chord timeline + key + BPM**: load a local audio file, see detected chords over
     time with a waveform, plus inferred key and tempo.
   - **Chord diagrams / dictionary**: browse chord shapes for guitar and ukulele.
   - **URL import**: paste a URL and analyse it (direct audio URLs, YouTube, SoundCloud).
3. A clean `chordai-core` library that can be reused and extended without touching UI code.
4. Buildable and testable from this workspace: `cargo test` for the engine,
   `cargo apk build --release` for the APK.

## Non-goals / deliberately stripped

- Microphone / real-time chord recognition.
- Lyrics transcription (Whisper), stem separation, MIDI export.
- Exact ML-model parity with the original APK.
- Pixel-perfect copying of Chordai's screens and branding.

## Constraints and findings

- `Chordai.apk` (327 MB) is the reference artifact: Kotlin + Jetpack Compose outside,
  Python via Chaquopy + TensorFlow Lite inside. Only one standalone model is exposed
  (`assets/whisper/whisper_base_opt-default.tflite`, 76 MB); chord/beat models live inside
  Chaquopy Python archives. Reusing them from Rust is out of scope for v1.
- Reusable data is available as JSON in the APK: `chords_list.json` (2.8 MB, chord name →
  notes and MIREX symbols), `keys_list.json`, `notes_list.json`, `tunings_list.json`,
  `color_list.json`.
- The `.tng` chord-shape files are AES-encrypted ZIPs (unsupported by standard unzip), so
  their diagram data cannot be reused. Diagrams will be generated in Rust from chord note
  data and tunings instead.
- No Android SDK/NDK is installed here; they must be downloaded before an APK can be built.
  Rust 1.100, cargo, ffmpeg and Java 27 are present; network access works.
- `eframe` supports Android through the `android-native-activity` feature (egui's
  `hello_android` example), and `cargo-apk` packages a `cdylib` into an APK without Gradle.

## Approaches considered

1. **All-Rust eframe app + cargo-apk (chosen).** One Rust codebase for UI and engine;
   APK built directly from cargo. Trade-off: egui's look won't match Material/Compose
   exactly, and all UI code is custom.
2. **Kotlin/Compose shell + Rust JNI engine.** Closer to the original UI, but splits the
   project into two languages and needs Gradle; rejected because the user wants a Rust
   codebase they can fork.
3. **Desktop GUI.** Easiest to build, but the user chose Android; rejected.

## Design

### Crates

- `chordai-core` (library, no UI dependencies)
  - `audio`: decode MP3/WAV/M4A/FLAC/OGG to mono PCM with `symphonia`.
  - `analysis`: STFT with `rustfft`, log-spaced chroma features, chord template matching
    (12 roots × major/minor, with 7th variants), temporal smoothing and segmentation into
    a `ChordTimeline`; key inference with a Krumhansl–Schmuckler profile; BPM from an onset
    strength envelope and autocorrelation.
  - `theory`: `Chord`, `Key`, `Note`, `Timeline` types; chord/tuning dictionaries loaded
    with `serde_json`.
  - `source`: filesystem paths plus URL import — `reqwest` for direct HTTP(S) audio,
    `innertube-rs` for YouTube stream resolution, `rsoundcloud` for SoundCloud. Failures
    produce a clear error and let the user paste a direct audio URL instead.
  - `library`: persistent index of imports and analyses, stored as JSON under the app's
    private files directory. Imported audio is copied in (from a content URI or URL) so it
    survives URI expiry; timelines are cached alongside it. Users can delete entries.
  - All analysis is deterministic DSP — no ML models in v1. Accuracy is "useful, not
    perfect"; the module boundary makes a model-backed detector a later swap-in.

- `chordai-app` (eframe UI, `cdylib` for Android, binary for desktop dev)
  - Screens: **Library/Import** (file picker or URL), **Analysis** (waveform + scrolling
    chord timeline, key and BPM readouts), **Dictionary** (browse chord shapes for
    guitar/ukulele), **About**.
  - Android entry point is `android_main` (winit's `AndroidApp` passed to eframe);
    a `main.rs` under a non-Android cfg allows running the same UI on the host for fast
    iteration.
  - File import uses Android's Storage Access Framework (`ACTION_OPEN_DOCUMENT`) through a
    small compiled Java helper reached over JNI; the picked content URI is copied into app-
    private storage, after which the Rust core works with ordinary paths.
  - Chord JSON is embedded at compile time with `include_str!` — no Android asset pipeline.
  - Android permissions: `INTERNET` for URL import. SAF needs no broad storage permission.

### Build and verification

1. Install Android SDK command-line tools, platform (API 35), build-tools and NDK (r27+),
   plus the `aarch64-linux-android` and `armv7-linux-androideabi` Rust targets and
   `cargo-apk`.
2. `cargo test` — core tests use synthetic audio (generated sine/chord WAV buffers) to
   assert chord, key and BPM detection on known inputs, plus dictionary parsing.
3. `cargo run` on the host for a quick UI smoke test.
4. `cargo apk build --release` — produce `chordai-rs.apk`; install on a device only if one
   is connected (none is available in this environment, so installation cannot be verified
   here).
5. Visual comparison against the original is limited: `rebuild_check` can compare a
   running build against a captured target, but no running Chordai instance is available;
   the comparison will be qualitative against screenshots from chordai.net.

### Outstanding risks

- SDK/NDK download size and build time; on-device analysis speed on low-end phones.
- YouTube/SoundCloud resolvers depend on third-party APIs and may drift; direct URLs
  remain the reliable fallback.
- DSP-only chord recognition is approximate; no claim of matching Chordai's accuracy.

## What is left to the builder

All implementation details not fixed above (crate versions, colour palette, widget
layout, test fixtures, ABIs shipped) are the builder's call.
