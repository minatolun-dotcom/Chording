# Verification report — Chord ai RS

Date: 2026-12-01
Plan: `docs/superpowers/plans/2026-11-30-chordai-rust-android.md`

## Results

| Check | Command | Result |
| --- | --- | --- |
| Formatting | `cargo fmt --all -- --check` | PASS |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| Tests | `cargo test --workspace` | PASS (31 tests) |
| Android release APK | `cargo apk2 build --release -p chordai-app --lib` | PASS |
| APK manifest | `aapt2 dump badging target/release/apk/chordai-rs.apk` | PASS |

Test suites:

| Suite | Tests |
| --- | --- |
| `chordai-app` unit tests | 2 |
| `chordai-core` unit tests (detector labels, incomplete chords, smoothing, sevenths) | 4 |
| `chordai-core::analysis` | 5 |
| `chordai-core::audio` | 3 |
| `chordai-core::chroma` | 2 |
| `chordai-core::dictionary` | 4 |
| `chordai-core::library` | 6 |
| `chordai-core::source` | 5 |

## APK facts

- Package: `com.chordairust.app`
- `minSdkVersion` 29, `targetSdkVersion` 35
- Native ABIs: `arm64-v8a`, `armeabi-v7a`
- Activities: `android.app.NativeActivity` and `.ImportActivity` (`exported=false`)
- Permission: `android.permission.INTERNET`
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

## Not verified

- **No Android device was attached.** `adb install`, launching the app, the SAF
  picker round-trip, the Intent-extra path handoff, on-device analysis, and
  phone-sized layout were not run.
- **No display server was available** (`DISPLAY` and `WAYLAND_DISPLAY` unset, no
  Xvfb). `cargo run -p chordai-app` compiles but cannot open a window here, so the
  desktop UI was not manually smoke-tested. UI tests cover `segments_to_rows`.
- **Network resolvers were not exercised.** Tests cover URL classification and
  local/HTTP direct downloads. YouTube and SoundCloud resolution require live
  network access and were not called.
- **Real-music DSP quality is unmeasured.** Tests use synthetic sine mixes,
  arpeggios, impulses, and silence. Thresholds may need tuning on real recordings.
- **armv7 runtime** was compiled but not run; bindgen host-toolchain differences
  are the main risk there.
