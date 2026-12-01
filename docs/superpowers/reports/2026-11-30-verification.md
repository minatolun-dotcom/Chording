# Verification report — Chord ai RS

Date: 2026-12-01
Plan: `docs/superpowers/plans/2026-11-30-chordai-rust-android.md`

## Results

| Check | Command | Result |
| --- | --- | --- |
| Formatting | `cargo fmt --all -- --check` | PASS |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| Tests | `cargo test --workspace` | PASS (43 tests, 1 ignored) |
| Headless UI preview | `CHORDAI_PREVIEW_DIR=/tmp/chordai-previews cargo test -p chordai-app render_screens -- --ignored` | PASS (15 PPM screenshots) |
| Android release APK | `cargo apk2 build --release -p chordai-app --lib` | PASS |
| APK manifest | `aapt2 dump badging target/release/apk/chordai-rs.apk` | PASS |

Test suites:

| Suite | Tests |
| --- | --- |
| `chordai-app` unit tests (rows, screen smoke, settings, picker path, flat roots, chord coverage, beat snap, trailing silence) | 9 |
| `chordai-core` unit tests (detector labels, basic/precise templates, smoothing, sevenths) | 5 |
| `chordai-core::analysis` (chords, key, BPM, beat phase, complexity) | 8 |
| `chordai-core::audio` | 4 (WAV, MP3, M4A, corrupt file) |
| `chordai-core::chroma` | 2 |
| `chordai-core::dictionary` | 4 |
| `chordai-core::library` | 6 |
| `chordai-core::source` | 5 |

## UI verification

The updated phone-first UI was rendered with the CPU rasteriser in
`crates/app/src/preview.rs`, which runs the real egui code and tessellates it
without a display server. All four screens were checked at 390x844, and the
songs and song screens at 320x640, 390x1700, and 820x600, plus a tall Settings
view to check the chord-detail control. Empty library, empty analysis, filtered
chord search, the play bar, the beat grid with snap enabled, and long/unicode
titles were included. No clipping or overlap was visible in the generated
screenshots. The screenshots are written to `CHORDAI_PREVIEW_DIR` and are not
committed.

## UI review fixes

A review of the phone-first UI work found four issues, all fixed:

- **Safe-area insets.** `system_insets` now returns `None` while the Android
  decor view is unattached; `ChordaiApp` retries from `draw` instead of treating
  missing insets as zero, and the fallback reserves top and bottom bars.
- **Flat-root chords.** Roots are normalised to the sharp chips (`Bb` → `A#`),
  so all 17 spellings in the dictionary are reachable; a test checks every
  chord has a chip.
- **Download toast.** The resume inbox check skips `.part` and hidden files,
  matching the library scanner, so a download no longer triggers "inbox empty".
- **Trailing silence.** The timeline and chord cards use the last segment after
  the final chord ends instead of jumping back to the first chord.

## Decode fix (0.2.1)

A device report of `Could not decode audio: unsupported feature: core (probe):
no suitable format reader found` was reproduced locally with MP3 and M4A files.
Symphonia's default features omit MP3/MPA, AAC, ALAC and MP4, and `audio::decode`
relies on content probing with an empty `Hint`, so no reader was registered for
those containers. The fix enables `mpa`, `aac`, `alac`, `isomp4` and `aiff` and
adds committed 1-second sine fixtures plus a test that decodes both MP3 and M4A.
Opus/WebM and WMA are not supported by symphonia and are documented as such.

## Playback, beat grid and chord detail (0.3.0)

- Playback: `crates/app/src/player.rs` drives Android `MediaPlayer` through a new
  synchronised `AudioPlayer` Java helper, and rodio on desktop. The Song screen
  has Play/Pause, follows the playhead in `cursor_time`, and seeks when the
  timeline is tapped. Playback stops when leaving the song or deleting it.
- Beat grid: `tempo::detect_beat_phase` finds the strongest onset phase for the
  detected BPM and stores it in `Analysis::beat_phase` (`serde(default)`, so old
  cached analyses still load). The timeline draws beat/bar lines and can snap
  chord pills to the grid; the test uses a click track at 120 BPM.
- Chord detail: `ChordComplexity::{Basic, Precise}` selects 2 or 12 templates.
  Basic emits triads only; Precise adds sevenths, sus2/sus4, dim, aug, 6, m6 and
  m7b5. The setting is stored in `settings.json`, triggers re-analysis of the
  open song, and has tests for label behaviour and persistence.
- Removing the old runner-up margin was necessary: symmetric chords such as sus
  triads tie with their inversions, and rejecting near-ties dropped those frames
  entirely. Coverage and confidence thresholds still reject single notes/dyads.

## APK facts

- Package: `com.chordairust.app`, `versionName` 0.3.0
- `minSdkVersion` 29, `targetSdkVersion` 35
- Native ABIs: `arm64-v8a`, `armeabi-v7a`
- Activities: `android.app.NativeActivity` and `.ImportActivity` (`exported=false`)
- Permission: `android.permission.INTERNET`
- Theme `@style/Theme.Chordai` and launcher icons in all five mipmap densities
- Output: `target/release/apk/chordai-rs.apk`
- Signed with the repo-local `crates/app/debug.keystore` (local builds only)

## Post-review fixes

An independent review of `d491dda..5a6eafb` found one functional blocker and a
set of robustness gaps. They were fixed before this report was finalised:

- **Picker path agreement (blocker).** The Java picker wrote to
  `<filesDir>/inbox` while Rust scanned `<filesDir>/library/inbox`. The Rust
  inbox path is now passed to `ImportActivity` as an `inbox_path` Intent extra,
  with a matching `files/library/inbox` fallback.
- **Human titles.** Picked files are stored as `<display name>__<uuid>.<ext>`;
  `scan_inbox` strips the UUID and preserves the original name.
- **Failure-safe imports.** Downloads and picker copies write to `.part` files
  and rename on success; `.part` and hidden files are skipped by the scanner; a
  failed `save()` rolls back the in-memory entry; downloads have connect/overall
  timeouts and a 512 MB cap.
- **Corrupt index recovery.** An unreadable `library.json` is moved to
  `library.json.corrupt-<timestamp>` and the app starts with an empty library and
  a status message instead of becoming unusable.
- **Chord dictionary agreement.** The detector now emits `M7` (the dictionary's
  spelling) and a test asserts every detector label for every root exists in
  `chords_list.json`.
- **Chord scoring.** Templates require every tone to reach 20% of the strongest
  tone and a margin over the runner-up, so single notes and root+fifth dyads are
  not labelled as complete chords.
- **Temporal smoothing.** Labels are median-filtered and segments shorter than
  120 ms are folded into their neighbour.
- **Responsiveness.** Analysis, waveform rendering, and downloads run on worker
  threads with a spinner; the UI no longer freezes during them.
- **Phone layout.** The dictionary stacks the chord list above the fretboard at
  narrow widths, and the URL row wraps.
- **Toolchain.** `rust-toolchain.toml` pins 1.100.0 and the README states the real
  minimum (1.95+).

## Build notes

`innertube-rs` embeds QuickJS through `rquickjs-sys`, which ships no Android
bindings. The build enables `rquickjs-sys`'s `bindgen` feature and supplies
`BINDGEN_EXTRA_CLANG_ARGS_<target>` pointing at the NDK sysroot (see README). Both
Android targets compiled and linked successfully with this setup.

The host has both Arch `cargo` 1.100.1 and rustup's pinned 1.100.0 toolchain; only
the rustup toolchain has the Android targets installed, so `~/.cargo/bin` must come
first on `PATH` for an APK build. The host JDK is 27, whose `javac` emits class
file major version 71 and is rejected by D8. For this verification a temporary
`JAVA_HOME` shim was used: a `bin/javac` wrapper calling the real JDK 27 `javac`
with `--release 17`, plus symlinks for the other JDK tools (`jar` is also used by
cargo-apk2). With that shim the Java sources, dexing, resource linking, native
libraries, signing, and zipalign verification all completed.

## Not verified

- **No Android device was attached.** `adb install`, launching the app, the SAF
  picker round-trip, the Intent-extra path handoff, on-device analysis, and
  phone-sized layout were not run. Playback in particular was compiled into the
  APK (`AudioPlayer` is present in `classes.dex`) but no audio output was heard;
  JNI timing/MediaPlayer lifecycle bugs cannot be ruled out here.
- **No display server was available** (`DISPLAY` and `WAYLAND_DISPLAY` unset, no
  Xvfb). `cargo run -p chordai-app` compiles but cannot open a window here. The
  screens were checked with the headless rasteriser instead; real GPU rendering,
  scrolling, touch gestures, and the on-device status/navigation bar insets read
  by `android::system_insets` were not exercised.
- **Network resolvers were not exercised.** Tests cover URL classification and
  local/HTTP direct downloads. YouTube and SoundCloud resolution require live
  network access and were not called.
- **Real-music DSP quality is unmeasured.** Tests use synthetic sine mixes,
  arpeggios, impulses, and silence. Thresholds may need tuning on real recordings.
- **armv7 runtime** was compiled but not run; bindgen host-toolchain differences
  are the main risk there.
