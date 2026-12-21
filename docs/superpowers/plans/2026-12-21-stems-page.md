# Stems Page Implementation Plan

> **For agentic workers:** Use the `executing-plans` skill to work through the
> tasks. Steps use `- [ ]` checkboxes.

**Goal:** Move stem separation into its own `Stems` tab with a dedicated mixer
page and mix export to WAV.

**Architecture:** `Screen::Stems` with its own song (`stems_song`) and mix
state; existing `Player`/`StemPlayer` plays the mix on that tab; export uses
`chordai_core::stems::mix_stems_to_wav` in a background job and copies to
MediaStore Downloads through `StemExport.java` on Android.

**Tech Stack:** Rust (chordai-core, chordai-app), eframe/egui custom-painted
controls, JNI, Java MediaStore helper, `cargo-apk2`.

**Spec:** `docs/superpowers/specs/2026-12-21-stems-page-design.md`

## Constraints

- No commits, pushes, tags or releases. Leave work uncommitted.
- No Gradle/Kotlin. No speed/jog or pitch shift in stems mode.
- Missing engine or 32-bit phones show a message and never crash.
- Reply in simple English, short sentences.

## Tasks

### Task 1: Core helpers

- [x] `crates/core/src/stems.rs`: `wav_duration_seconds(path)` reading the
  header only, and `stems_duration(stems_dir)` using `drums.wav`.
- [x] Test in `crates/core/tests/stems.rs`: a 1.0 s WAV reports 1.0 s; a
  missing file gives `None`.

### Task 2: App state and navigation

- [x] `Screen::Stems`; bottom nav 4 tabs (Songs, Stems, Tuner, History);
  switching tabs stops playback and clears the cursor.
- [x] Fields `stems_song`, `stems_duration`, `stems_picker_open`,
  `confirm_remove_stems`, `export_flow`; remove `set_stems_enabled` and UI
  toggle; `stems_mode()` = Stems tab with ready stems.
- [x] `ensure_stems_song`, `select_stems_song`; `load_stems_state` sets
  duration; separation, mix changes, removal and deletion use `stems_song`.
- [x] Playback for the Stems tab: shared `Player`, trim 0, clock clamped by
  `stems_duration`; `seek_stems_to`; scrub flag; song page always plays the
  original.
- [x] `draw()`: nav and scroll area include Stems; playhead updates for
  Analysis and Stems; `back_navigable` unchanged.
- [x] Remove `stems::section` from `ui/analysis.rs`.

### Task 3: Export

- [x] `Job::Export`; `export_stems` builds gains, skips silent mixes, writes
  WAV on a worker; `export_file_name` sanitises the title.
- [x] `crates/app/java/com/chordairust/app/StemExport.java` saves to
  `Download/Chording` through MediaStore Downloads.
- [x] `crates/app/src/android.rs`: `save_export(app, source, display_name)`
  returning a result channel.
- [x] Desktop writes `<library>/exports/<name>`.

### Task 4: Stems page UI

- [x] Rewrite `crates/app/src/ui/stems.rs`: header, song card with inline
  picker, all states, transport card with custom seek bar, custom mixer rows
  with icons, `M`/`S` circles and volume slider, export button/result,
  remove confirmation.
- [x] `theme.rs`: new icons (`Stems`, `Vocals`, `Drums`, `Bass`, `Guitar`,
  `Piano`, `Other`) and `pub(crate) source_label` in `ui/mod.rs`.
- [x] Preview captures for every Stems state at 390, 320 and wide; view the
  renders and fix spacing/alignment issues.

### Task 5: Tests

- [x] Update the stems state test for `stems_song`; add desktop export test
  that reads the exported WAV and checks the mix; update the render smoke test
  with Stems page states and picker/confirm/export result.
- [x] Add a test that opening Stems picks a song and that switching tabs
  stops playback.
- [x] Run `cargo fmt --all -- --check`, `cargo check -p chordai-app --lib`,
  `cargo test --release -p chordai-core --test stems --test library`, and
  `cargo test --release -p chordai-app --lib`.

### Task 6: Phone verification

- [x] Build the signed APK, install on the connected Galaxy S24.
- [x] Verify tab, picker, mixer states, persistence, playback in Stems mode,
  seek, pause, export to Downloads, remove stems, cancel, and that the song
  page no longer shows Stems. Capture screenshots and logcat.
- [x] Write the verification report and update README.
