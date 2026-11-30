# Chordai in Rust (Android) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a forkable, all-Rust native Android app that analyses audio into a chord timeline with key and BPM, browses generated chord diagrams, imports from files and URLs, and keeps a persistent library.

**Architecture:** A Cargo workspace with a UI-free `chordai-core` (decode → chroma → chord/key/tempo, chord theory, URL resolution, JSON-backed library) and `chordai-app`, an `eframe` UI using Android's native activity. Android packaging uses `cargo-apk2`, which compiles a small Java `ImportActivity` for the Storage Access Framework picker; the picked file is copied into app-private storage and the Rust core then works with normal paths. Chord detection is deterministic DSP, not ML.

**Tech Stack:** Rust 1.100, eframe/egui (glow, `android-native-activity`), winit, `jni` 0.22, symphonia, rustfft, serde/serde_json, reqwest, `innertube-rs`, `rsoundcloud`, cargo-apk2, Android SDK 35 / NDK 29.

**Spec:** `docs/superpowers/specs/2026-11-30-chordai-rust-android-design.md`

## Global Constraints

- Workspace at `/home/popsickle/project/Chording`; not currently a git repo — Task 1 runs `git init` and commits thereafter.
- All application code in Rust; the only Java is `ImportActivity` for the SAF file picker.
- Kept features: chord timeline + key + BPM, chord diagrams/dictionary, URL import, file picker, persistent library. Stripped: mic realtime, lyrics, stems, MIDI.
- No ML models; analysis is deterministic DSP. Accuracy is "useful, not perfect".
- Chord/key/tuning/note/color JSON comes from `Chordai.apk` and is embedded with `include_str!`. The `.tng` files are AES-encrypted ZIPs and are not used; fingerings are generated from note sets and tunings.
- Android package `com.chordairust.app`; min SDK 29, target SDK 35; ABIs `aarch64-linux-android` and `armv7-linux-androideabi`.
- Environment variables required for every `cargo apk2` command: `ANDROID_HOME`, `ANDROID_NDK_ROOT`, `PATH` including NDK/build-tools/cmdline-tools. Tasks that build the APK must set them as shown in Task 1.
- No device is attached; installing and running the APK cannot be verified here. Verification stops at a successful `cargo apk2 build`.

## Review Focus

1. Silent or sub-second audio must produce an empty timeline, no BPM and no panic — `tests/analysis.rs::silent_audio_is_empty` (Task 5) and `::short_audio_is_handled` (Task 5).
2. Corrupt files, unsupported formats and dead URLs must return an error and leave the library usable — `tests/source.rs::corrupt_and_bad_url_are_errors` (Task 6).
3. A picked file must survive an app restart: audio copied into app-private storage and the index reloaded — `tests/library.rs::reopen_keeps_imports` (Task 7).
4. Odd chord names, enharmonic keys and unicode titles in the APK JSON and library must parse and render without panicking — `tests/dictionary.rs::apk_data_parses` (Task 2) and `tests/library.rs::unicode_title_roundtrip` (Task 7).
5. Duplicate imports and deletes must not corrupt the index or leave orphan audio/analysis files — `tests/library.rs::duplicate_import_and_delete` (Task 7).

## File Structure

- `Cargo.toml` — workspace root, members `crates/core`, `crates/app`.
- `crates/core/src/lib.rs` — re-exports modules.
- `crates/core/src/theory.rs` — `Chord`, `KeyInfo`, `Tuning`, `ChordSegment`, `Analysis` value types.
- `crates/core/src/dictionary.rs` — embedded JSON parsing and fingering generation.
- `crates/core/data/*.json` — data extracted from `Chordai.apk`.
- `crates/core/src/audio.rs` — decode to mono f32 PCM.
- `crates/core/src/analysis/mod.rs`, `chroma.rs`, `chords.rs`, `key.rs`, `tempo.rs` — DSP pipeline.
- `crates/core/src/source.rs` — URL classification/download, local copy.
- `crates/core/src/library.rs` — persistent index and file management.
- `crates/core/tests/*.rs` — integration tests named in Review Focus.
- `crates/app/Cargo.toml` — eframe deps, cargo-apk2 metadata, permissions, activities.
- `crates/app/src/lib.rs`, `app.rs`, `main.rs` — Android entry point, UI state, desktop entry point.
- `crates/app/src/ui/library.rs`, `analysis.rs`, `dictionary.rs` — one screen per file.
- `crates/app/src/android.rs` — JNI bridge to `ImportActivity`, inbox scan.
- `crates/app/java/com/chordairust/app/ImportActivity.java` — SAF picker and copy helper.
- `README.md` — build, install and fork instructions.

---

### Task 1: Workspace, toolchain and Android build smoke test

**Files:** Create `Cargo.toml`, `crates/core/Cargo.toml`, `crates/core/src/lib.rs`, `crates/app/Cargo.toml`, `crates/app/src/lib.rs`, `crates/app/src/main.rs`, `crates/app/java/com/chordairust/app/ImportActivity.java` (placeholder), `README.md`.

**Interfaces:**
- Produces: workspace builds; `cargo apk2 build --release -p chordai-app --lib` produces an APK containing a minimal eframe window.

- [ ] **Step 1: Install the Android SDK/NDK and build tool**

```bash
export ANDROID_HOME="$HOME/tools/android"
mkdir -p "$ANDROID_HOME/cmdline-tools"
curl -sLo /tmp/opencode/clt.zip https://dl.google.com/android/repository/commandlinetools-linux-14742923_latest.zip
unzip -q -o /tmp/opencode/clt.zip -d "$ANDROID_HOME/cmdline-tools"
mv "$ANDROID_HOME/cmdline-tools/cmdline-tools" "$ANDROID_HOME/cmdline-tools/latest"
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" --sdk_root="$ANDROID_HOME" \
  --install "platforms;android-35" "build-tools;36.0.0" "ndk;29.0.14206865"
export ANDROID_NDK_ROOT="$ANDROID_HOME/ndk/29.0.14206865"
export PATH="$PATH:$ANDROID_NDK_ROOT:$ANDROID_HOME/build-tools/36.0.0:$ANDROID_HOME/cmdline-tools/latest/bin"
rustup target add aarch64-linux-android armv7-linux-androideabi
cargo install cargo-apk2
```
Accept licenses if prompted. Keep these exports in every later task that builds an APK.

- [ ] **Step 2: Create the workspace and a minimal eframe app**

`Cargo.toml`: `[workspace] members = ["crates/core", "crates/app"]`, resolver `"3"`.
`crates/app/Cargo.toml`: edition 2024, `[lib] crate-type = ["cdylib", "lib"]`, deps `eframe` (default-features = false, features `["default_fonts", "glow", "android-native-activity"]`), `winit`, `log`, `android_logger` (target cfg only), `jni` (target cfg only); cargo-apk2 metadata from Global Constraints with `java_sources = "java"`, `use_aapt2 = true`, `application.has_code = true`, `uses_permission` INTERNET, activities `android.app.NativeActivity` (meta-data `android.app.lib_name` = `chordai_app`, MAIN/LAUNCHER intent filter) and `.ImportActivity`.
`crates/app/src/lib.rs`: copy the structure of egui's `hello_android` example — `#[no_mangle] fn android_main(app: AndroidApp)` that clones the app into state, initialises `android_logger`, and calls `eframe::run_native` with `android_app: Some(app)`.
`crates/app/src/main.rs`: `#[cfg(not(target_os = "android"))] fn main()` running the same UI on the host.

- [ ] **Step 3: Verify both builds**

Run: `cargo test --workspace` (expect PASS), then the APK build command from the Interfaces line with the Task 1 exports.
Expected: PASS, and an `.apk` file in cargo-apk2's output directory (typically `target/android-artifacts/release/apks/`) that `aapt2 dump badging` reports with package `com.chordairust.app`.

- [ ] **Step 4: Commit**

```bash
git init && git add . && git commit -m "feat: Rust workspace with Android eframe smoke app"
```

---

### Task 2: Theory types and embedded chord dictionary

**Files:** Create `crates/core/data/{chords_list,keys_list,notes_list,tunings_list,color_list}.json`, `crates/core/src/theory.rs`, `crates/core/src/dictionary.rs`, `crates/core/tests/dictionary.rs`.

**Interfaces:**
- Consumes: nothing beyond Task 1's workspace.
- Produces: `theory::{Chord, KeyInfo, Tuning, ChordSegment, Analysis}`; `dictionary::{chords() -> &'static [Chord], keys() -> &'static [KeyInfo], tunings() -> &'static [Tuning], fingering(chord_name: &str, instrument: &str) -> Option<Fingering>}`; `Fingering { frets: Vec<Option<u8>> }` where `None` means muted.

- [ ] **Step 1: Write the failing test** in `crates/core/tests/dictionary.rs`

```rust
#[test]
fn apk_data_parses() {
    assert!(chordai_core::dictionary::chords().len() > 100);
    assert!(chordai_core::dictionary::keys().len() >= 12);
    assert!(chordai_core::dictionary::tunings().iter().any(|t| t.instrument == "guitar"));
}

#[test]
fn generated_fingering_is_valid() {
    let f = chordai_core::dictionary::fingering("C", "guitar").unwrap();
    assert_eq!(f.frets.len(), 6);
    assert!(f.frets.iter().flatten().all(|fret| *fret <= 12));
    assert!(f.frets.iter().flatten().count() >= 3);
}
```
Also add a test that an unknown chord name returns `None` and that a key label containing a sharp (`F#`) parses.

- [ ] **Step 2: Run the test** — `cargo test -p chordai-core --test dictionary`; expect FAIL (module missing).

- [ ] **Step 3: Extract the data and implement**

```bash
unzip -p Chordai.apk assets/MusicTheory/DataFiles/chords_list.json > crates/core/data/chords_list.json
unzip -p Chordai.apk assets/MusicTheory/DataFiles/keys_list.json > crates/core/data/keys_list.json
unzip -p Chordai.apk assets/MusicTheory/DataFiles/notes_list.json > crates/core/data/notes_list.json
unzip -p Chordai.apk assets/MusicTheory/DataFiles/tunings_list.json > crates/core/data/tunings_list.json
unzip -p Chordai.apk assets/MusicTheory/DataFiles/color_list.json > crates/core/data/color_list.json
```
Define the value types with `serde::Deserialize`; `chords()`, `keys()`, `tunings()` use `OnceLock` + `serde_json::from_str(include_str!(...))`. Implement `fingering` by mapping each open-string note plus frets 0..12 to a pitch class, choosing the lowest fret in the chord's note set for each string, muting a string when no fret ≤ 12 matches, and returning `None` when fewer than three strings are fretted.

- [ ] **Step 4: Run the test** — expect PASS.

- [ ] **Step 5: Commit** — `git add crates/core && git commit -m "feat: embedded chord dictionary and theory types"`.

---

### Task 3: Audio decoding

**Files:** Create `crates/core/src/audio.rs`, `crates/core/tests/audio.rs`.

**Interfaces:**
- Consumes: nothing new.
- Produces: `audio::{Audio, decode(path: &Path) -> Result<Audio, AudioError>, from_pcm(samples: Vec<f32>, sample_rate: u32) -> Audio}`; `Audio { samples: Vec<f32>, sample_rate: u32, duration: f32 }`.

- [ ] **Step 1: Write the failing test** in `crates/core/tests/audio.rs`: generate a 1-second 440 Hz mono WAV with `hound` (dev-dependency), decode it, assert sample rate 44100, ~44100 samples, `duration` within 0.01 of 1.0; assert decoding a file of random bytes returns `Err`.

- [ ] **Step 2: Run** `cargo test -p chordai-core --test audio`; expect FAIL.

- [ ] **Step 3: Implement** `decode` with symphonia: probe the format, select the first audio track, decode packets, mix to mono, resample to 44.1 kHz if needed via a simple linear interpolation (no external resampler). Define `AudioError` with `Display`.

- [ ] **Step 4: Run** — expect PASS.

- [ ] **Step 5: Commit** — `git add crates/core && git commit -m "feat: audio decoding to mono PCM"`.

---

### Task 4: Chroma features

**Files:** Create `crates/core/src/analysis/mod.rs`, `crates/core/src/analysis/chroma.rs`, `crates/core/tests/chroma.rs`.

**Interfaces:**
- Consumes: `audio::Audio` (Task 3).
- Produces: `analysis::chroma::{Chroma, compute(audio: &Audio) -> Chroma}`; `Chroma { frames: Vec<[f32; 12]>, hop_seconds: f32 }`.

- [ ] **Step 1: Write the failing test**: a 2-second 261.63 Hz sine (C4) at 44100 Hz must have a `frames` entry whose maximum bin is index 0 (C) and whose energy is above 0.5; silence must yield all-zero bins.

- [ ] **Step 2: Run** `cargo test -p chordai-core --test chroma`; expect FAIL.

- [ ] **Step 3: Implement** `compute` with rustfft: 4096-sample Hann-window FFT, hop 1024, map each bin's magnitude into the nearest semitone class by MIDI number, sum per class, then L2-normalise each frame.

- [ ] **Step 4: Run** — expect PASS.

- [ ] **Step 5: Commit** — `git add crates/core && git commit -m "feat: chroma feature extraction"`.

---

### Task 5: Chord, key and tempo detection

**Files:** Create `crates/core/src/analysis/chords.rs`, `crates/core/src/analysis/key.rs`, `crates/core/src/analysis/tempo.rs`, modify `crates/core/src/analysis/mod.rs`, create `crates/core/tests/analysis.rs`.

**Interfaces:**
- Consumes: `Chroma` (Task 4), `Audio` (Task 3), `ChordSegment`/`Analysis` (Task 2).
- Produces: `analysis::analyze(audio: &Audio) -> Analysis`; `chords::detect(chroma: &Chroma) -> Vec<ChordSegment>`, `key::detect(chroma: &Chroma) -> Option<String>`, `tempo::detect_bpm(audio: &Audio) -> Option<f32>`.

- [ ] **Step 1: Write the failing tests** in `crates/core/tests/analysis.rs`:
  - `synthetic_major_chord_is_detected`: mix sines at 261.63/329.63/392.00 Hz for 3 s; `analyze` yields at least one segment with `chord == "C"`.
  - `silent_audio_is_empty`: zero samples → `segments.is_empty()`, `key.is_none()`, `bpm.is_none()`.
  - `short_audio_is_handled`: 100 samples → no panic, empty analysis.
  - `major_key_inference`: chroma from a C-major arpeggio → `key::detect` returns `"C"`.
  - `tempo_at_120_bpm`: impulses every 0.5 s for 8 s → `detect_bpm` within 115..125.

- [ ] **Step 2: Run** `cargo test -p chordai-core --test analysis`; expect FAIL.

- [ ] **Step 3: Implement**: template matching of each chroma frame against major/minor triad and seventh templates from all 12 roots, keep the best label per frame above a confidence threshold, merge consecutive equal labels into `ChordSegment`s with `start`/`end` in seconds; Krumhansl–Schmuckler correlation for key; onset-strength envelope plus autocorrelation with a 60–180 BPM search range for tempo. Return `None` when energy is negligible.

- [ ] **Step 4: Run** — expect PASS.

- [ ] **Step 5: Commit** — `git add crates/core && git commit -m "feat: chord, key and BPM detection"`.

---

### Task 6: URL and local source handling

**Files:** Create `crates/core/src/source.rs`, `crates/core/tests/source.rs`.

**Interfaces:**
- Consumes: `theory`/`audio` value types.
- Produces: `source::{UrlKind, classify_url(&str) -> UrlKind, download(url: &str, dest: &Path) -> Result<(), SourceError>, copy_local(from: &Path, to: &Path) -> Result<(), SourceError>}`; `UrlKind { Direct, YouTube, SoundCloud, Unsupported }`.

- [ ] **Step 1: Write the failing test** in `crates/core/tests/source.rs`: `classify_url` maps `https://example.com/song.mp3` → `Direct`, a `youtube.com/watch?v=...` URL → `YouTube`, a `soundcloud.com/...` URL → `SoundCloud`, `ftp://...` → `Unsupported`; `corrupt_and_bad_url_are_errors` asserts `download("not a url", ...)` is `Err` and `copy_local` from a missing path is `Err`. Add a test that downloads from a `tiny_http` dev-dependency server into a temp dir and checks the bytes match.

- [ ] **Step 2: Run** `cargo test -p chordai-core --test source`; expect FAIL.

- [ ] **Step 3: Implement** `classify_url` by host matching; `download` with reqwest: for `Direct` stream bytes to `dest`; for `YouTube` resolve an audio-only stream URL via `innertube-rs`, then stream it; for `SoundCloud` use `rsoundcloud` to resolve the track's stream URL, then stream it; any resolver or HTTP failure returns `SourceError` with the reason. `copy_local` uses `std::fs::copy` with parent-dir creation.

- [ ] **Step 4: Run** — expect PASS (network-dependent resolvers are not exercised by tests; only classification and direct download are).

- [ ] **Step 5: Commit** — `git add crates/core && git commit -m "feat: URL classification and audio download"`.

---

### Task 7: Persistent library

**Files:** Create `crates/core/src/library.rs`, `crates/core/tests/library.rs`.

**Interfaces:**
- Consumes: `analysis::Analysis` (Task 5), `audio`/`source` copy helpers (Tasks 3, 6).
- Produces: `library::{Library, LibraryEntry, LibraryError}`; `Library::open(root: &Path) -> Result<Library, LibraryError>`, `add(&mut self, title: &str, source_path: &Path, origin: &str) -> Result<String, LibraryError>`, `set_analysis(&mut self, id: &str, analysis: &Analysis) -> Result<(), LibraryError>`, `remove(&mut self, id: &str) -> Result<(), LibraryError>`, `scan_inbox(&mut self, inbox: &Path) -> Result<usize, LibraryError>`, `save(&self) -> Result<(), LibraryError>`; `LibraryEntry { id, title, audio_file, analysis_file: Option<String>, origin, created }`.

- [ ] **Step 1: Write the failing tests** in `crates/core/tests/library.rs` using a temp dir:
  - `reopen_keeps_imports`: add an entry, save, drop, `Library::open` the same root, assert the entry and its audio file still exist.
  - `unicode_title_roundtrip`: title `"東京 — ライブ"` survives save/reload.
  - `duplicate_import_and_delete`: adding the same path twice yields two distinct ids; removing one deletes only that entry's audio/analysis files and leaves the other intact.
  - `inbox_scan_imports_once`: put a file in `inbox/`, `scan_inbox` imports it once and a second scan imports zero.

- [ ] **Step 2: Run** `cargo test -p chordai-core --test library`; expect FAIL.

- [ ] **Step 3: Implement**: layout `root/library.json`, `root/audio/<id>.<ext>`, `root/analyses/<id>.json`. `add` copies the source into `audio/`, assigns a UUID id, appends the entry and saves; `set_analysis` writes the analysis JSON; `remove` deletes both files and rewrites the index; `scan_inbox` ingests new files from the inbox and renames them out of it. All operations are atomic through write-then-rename for `library.json`.

- [ ] **Step 4: Run** — expect PASS.

- [ ] **Step 5: Commit** — `git add crates/core && git commit -m "feat: persistent audio library"`.

---

### Task 8: UI screens (desktop-verifiable)

**Files:** Create `crates/app/src/app.rs`, `crates/app/src/ui/mod.rs`, `crates/app/src/ui/library.rs`, `crates/app/src/ui/analysis.rs`, `crates/app/src/ui/dictionary.rs`; modify `crates/app/src/lib.rs`, `crates/app/src/main.rs`.

**Interfaces:**
- Consumes: `chordai_core::{library::Library, analysis::{Analysis, analyze}, audio::decode, source::{classify_url, download}, dictionary}` (Tasks 2–7).
- Produces: `app::ChordaiApp` implementing `eframe::App`, with a pure helper `app::segments_to_rows(&Analysis) -> Vec<(String, String, String)>` used by the analysis screen and unit-tested.

- [ ] **Step 1: Write the failing test** in `crates/app/src/app.rs` (`#[cfg(test)]` mod): `segments_to_rows` formats start/end as `m:ss` and chord labels as-is for two synthetic segments, including one label with `#`.

- [ ] **Step 2: Run** `cargo test -p chordai-app`; expect FAIL.

- [ ] **Step 3: Implement** the app state (`library`, `selected_id`, `analysis`, `screen`, `url_input`, `status`) and four screens: Library (list, delete, "Pick file"/"Add URL" buttons), Analysis (waveform as a simple egui paint of downsampled samples, chord timeline rows, key/BPM labels, "Analyse" button), Dictionary (instrument selector, chord search, generated fretboard diagram drawn with egui shapes), About. Desktop file picking may use `rfd` behind `#[cfg(not(target_os = "android"))]`; Android picking is Task 9.

- [ ] **Step 4: Run** `cargo test -p chordai-app` — expect PASS; then `cargo run -p chordai-app` and confirm the window opens with all four tabs (manual smoke test).

- [ ] **Step 5: Commit** — `git add crates/app && git commit -m "feat: library, analysis, dictionary and about screens"`.

---

### Task 9: Android file picker bridge and final APK

**Files:** Modify `crates/app/java/com/chordairust/app/ImportActivity.java`, `crates/app/src/android.rs`, `crates/app/src/app.rs`, `crates/app/Cargo.toml`; create `crates/core/tests/inbox.rs` if needed.

**Interfaces:**
- Consumes: `AndroidApp` (Task 1), `Library::scan_inbox` (Task 7), `ChordaiApp` (Task 8).
- Produces: `android::launch_picker(app: &AndroidApp) -> Result<(), String>`; `ImportActivity` writes picked audio to `<filesDir>/inbox/<uuid>.<ext>` and finishes; the UI calls `scan_inbox` on each frame while the Library screen is visible.

- [ ] **Step 1: Write the failing test**: a pure helper `android::inbox_path(root: &Path) -> PathBuf` returns `root.join("inbox")`; test it in `crates/app/src/android.rs` under `#[cfg(test)]`. Android-specific JNI code is cfg-gated and not unit-tested here.

- [ ] **Step 2: Run** `cargo test -p chordai-app`; expect FAIL.

- [ ] **Step 3: Implement `ImportActivity`** in the Java file: in `onCreate`, launch `Intent.ACTION_OPEN_DOCUMENT` with `CATEGORY_OPENABLE`, type `audio/*`, `FLAG_GRANT_PERSISTABLE_URI_PERMISSION`; in `onActivityResult` copy the returned content URI's input stream into `getFilesDir()/inbox/<UUID>.<ext>` and `finish()`. Declare the activity in cargo-apk2 metadata with a translucent theme and `exported = false`.

- [ ] **Step 4: Implement the JNI bridge** in `crates/app/src/android.rs`: `launch_picker` uses `app.run_on_java_main_thread` plus `jni` with `app.vm_as_ptr()` / `app.activity_as_ptr()` to start `.ImportActivity`. Wire the Library screen's "Pick file" button to `launch_picker` on Android and `rfd` on desktop.

- [ ] **Step 5: Run** `cargo test -p chordai-app` (PASS), then the APK build from Task 1 with the environment exports; verify with `aapt2 dump badging` that the APK declares both activities and INTERNET permission.

- [ ] **Step 6: Commit** — `git add crates/app && git commit -m "feat: Android SAF file picker and release APK"`.

---

### Task 10: Documentation and final verification

**Files:** Modify `README.md`; create `docs/superpowers/reports/2026-11-30-verification.md` if a written report is wanted.

**Interfaces:**
- Consumes: everything above.
- Produces: a documented build and fork workflow; a recorded verification result.

- [ ] **Step 1: Write README sections**: what the app does, which Chordai features were stripped, SDK/NDK setup, `cargo test --workspace`, `cargo run -p chordai-app`, `cargo apk2 build --release -p chordai-app --lib`, how to install with `adb install` (not verifiable here), and where to change the DSP/dictionary/URL code to fork the feature set.

- [ ] **Step 2: Run full verification** with the Task 1 exports: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo apk2 build --release -p chordai-app --lib`. Fix any failure and re-run.

- [ ] **Step 3: Record what could not be verified**: no device attached, so install/on-device analysis and UI layout on a phone are untested; note this explicitly in the final report and in the reply to the user.

- [ ] **Step 4: Commit** — `git add . && git commit -m "docs: build and fork instructions; verification"`.
