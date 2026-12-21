# On-device stem separation — design

Date: 2026-12-20
Status: approved

## Intent and why

Chording analyses songs and shows chords. Players also want to practise parts. The user
asked to add stem separation like Stemdeck's core: split a song into vocals, drums, bass,
guitar, piano and other, on the phone, offline, with mute/solo controls. It must be
accurate and fast, and fit the app like the tuner does.

## Goals

1. Split a library song into 6 stems on the phone (arm64) with no server and no account.
2. Match Demucs quality and timing with a small download (55 MB weights, not in the APK).
3. Fast enough for daily use: target about half the song length on a Galaxy S24-class phone.
4. A Stems panel on the song page to separate, then mute/solo/volume each track while
   playing. Instant mix changes. Works with the existing playhead/seek.
5. Verified accuracy (sum, routing, timing) and measured speed, on desktop and phone.

## Non-goals / anti-goals

- No Stemdeck server, no HTTP API, no network separation, no account.
- No pitch/time stretching, speed/jog or karaoke lyrics in stems mode in this version.
  Playback in stems mode is 1x.
- Stems do not change chord detection yet. That is a later step with its own benchmark.
- No 32-bit (armeabi-v7a) separation; those phones keep the current app and show a short
  message in the panel.
- No model training or fine-tuning. No model switches. One pinned model.

## Constraints

- Engine: `jPaauwe/demucs-android` pinned at commit
  `f4bc42b6c209beea2aa4a04d37c75cd06b0c90d2`, MIT. Built from source by a script; source
  and Eigen stay out of git under `target/stems-engine/`.
- Weights: Demucs v4.1.0 `htdemucs_6s` safetensors from the URL in the repo README,
  ~55 MB, MIT, SHA-256 `d2a1745f0744721f6b8ca5bf469b67c651ea5ed1b52998cab033b2158609d411`.
- App is Rust (eframe/egui) + small Java helpers; Android packaging is `cargo-apk2`.
  Extra shared libraries are shipped with `runtime_libs = "libs"` as `<abi>/*.so`.
- No new Gradle or Kotlin. Desktop is dev-only but tests must run there.
- No commits, pushes, tags or releases unless the user asks.
- Existing audio decode is symphonia, mono 44.1 kHz. Stems need stereo decode.

## Approaches considered

1. **Rust + ONNX Runtime + exported Demucs ONNX.** Pure Rust, but needs a 136–258 MB model,
   a bundled ONNX Runtime library (mostly arm64 prebuilts), 2–3.4 GB RAM, and phone speed is
   unproven. Rejected.
2. **C++ `demucs-android` engine (chosen).** MIT, 55 MB weights, parity CI against upstream
   Demucs, measured 3.32x real-time for all 6 stems on a Galaxy S24 (3.34 GB peak with 6
   parallel segments). Needs one CMake/NDK build and one extra `.so`, arm64 only.
3. Server/Stemdeck API (previously considered). Rejected: needs a computer, not offline.

## Design

### Build and packaging

- `scripts/build-stems-engine.sh [android|host|all]` clones the pinned engine with its Eigen
  submodule into `target/stems-engine/src`, compiles `crates/app/native/sdengine_c.cpp`
  (C wrapper over `sdengine::`) into `libsdengine.so`, and copies:
  - Android: `crates/app/libs/arm64-v8a/libsdengine.so` (NDK cmake toolchain, API 29, 16 KB
    page alignment).
  - Host: `target/stems-engine/host/libsdengine.so` for desktop tests (Vulkan headers fetched
    to `target/stems-engine/vulkan-headers` if missing). Host runs CPU-only via env
    `SD_NO_GPU=1`.
  - `crates/app/libs/` is gitignored. `[package.metadata.android] runtime_libs = "libs"`.
- C wrapper exports: `sd_load_model`, `sd_prepare_input`, `sd_separate`, `sd_request_cancel`,
  `sd_was_cancelled`, `sd_last_error`. It returns 0 on success, non-zero on error; errors go
  to a thread-local message. Progress callback `int (*)(float, const char*, void*)`; return
  0 to cancel. The engine compiles hidden; wrapper functions are default visibility.
- Rust loads the library at runtime with `libloading` (name `libsdengine.so` on Android; host
  path from `CHORDAI_STEMS_LIB` or `target/stems-engine/host/libsdengine.so`). Missing library
  = "Stems are not supported on this phone", no crash. All engine calls go through one mutex.
- `THIRD_PARTY_NOTICES.md` lists demucs-android (MIT), demucs.cpp (MIT), Demucs weights
  (MIT), Eigen (MPL-2.0).

### Audio in

- Core adds `audio::decode_stereo_raw(path, out_raw) -> Result<u32, AudioError>`: symphonia
  decodes to native-rate interleaved stereo f32, trims the same leading silence as
  `decode_trimmed` using `leading_silence`, writes raw f32, and returns the source sample
  rate. Mono is duplicated to stereo. `prepare_input` resamples to 44.1 kHz stereo.
- Stems inherit the trimmed timeline, so they line up with the existing waveform and chords.

### Model

- First use downloads to `<library>/models/htdemucs_6s.safetensors.part`, verifies SHA-256,
  then renames. Progress reports bytes/total. Existing valid file skips the download.
  Errors (offline, bad hash, cancelled) leave no part file. Cancel stops the stream.
- Re-download works after any failure. Model is shared by all songs.

### Separation job

- Runs on a background thread, one job at a time. Phases (each with its own progress 0..1):
  1. `DownloadingModel` (skipped if present)
  2. `Preparing` (decode stereo + `prepare_input`)
  3. `Separating` (engine `separate`)
- Temp files live under `<library>/stems/.tmp-<song_id>/`. Outputs are 6 WAVs (16-bit stereo
  44.1 kHz): `drums.wav, bass.wav, other.wav, vocals.wav, guitar.wav, piano.wav`. On success
  the temp dir is renamed to `<library>/stems/<song_id>/`.
- Cancel: sets a flag (also `sd_request_cancel`); partial/temp files are removed; no stems
  dir is left behind. A failed job reports a clear message and keeps no temp files.
- Parallel segments (`threads`) by total RAM from `/proc/meminfo`: under 6.5 GB → 1,
  6.5–11 GB → 2, 11 GB+ → 3. Compute threads = all cores (0). GPU on (`use_gpu = true`);
  engine falls back to CPU itself when no Vulkan.
- `mix.json` next to the stems stores `StemMix { muted: [bool; 6], solo: Option<usize>,
  volumes: [f32; 6], enabled: bool }` in engine order (drums, bass, other, vocals, guitar,
  piano). Defaults: not muted, no solo, volumes 1.0, enabled false.
- Deleting a song deletes `<library>/stems/<id>`; a `Remove stems` action in the UI does the
  same without deleting the song.

### Mix logic

- `effective_gains(muted, solo, volumes) -> [f32; 6]`:
  - With `solo = Some(i)`: gain of `i` is `0.0` if it is muted, else `volumes[i]` clamped
    0..1; all others 0.
  - Without solo: muted tracks 0, others `volumes[i]` clamped 0..1.

### Playback

- Android: new Java `StemPlayer` (static methods, like `AudioPlayer`) with `AudioTrack`
  (streaming, PCM 16-bit, 44100 Hz stereo, media/music usage). Worker thread reads 2048-frame
  blocks from the 6 WAVs, multiplies by the latest six gains, sums and clamps, writes to the
  track. `open(dir)`, `setGains(float[6])`, `seekTo(ms)`, `start()`, `pause()`, `resume()`,
  `stop()`, `isPlaying()`, `positionMs()`. Gain changes apply at the next block. Seek resets
  the track and file positions. Position = seek base frame + playback head frames.
- `Player` gains `play_stems(dir, from, gains)` and `set_stem_gains(gains)`. The Android
  backend dispatches the existing play/pause/seek/stop/sample calls to `AudioPlayer` or
  `StemPlayer` by current mode. `set_speed` is ignored in stems mode. The existing clock
  logic is reused unchanged.
- Desktop (dev): mixing writes a temp stereo WAV with the current gains and loads it through
  the existing rodio path; gain changes remix and reload at the current position.
- App: toggling stems playback while playing stops and restarts at the current time in the
  new mode. Mix changes while playing call `set_stem_gains`; mix changes are saved to
  `mix.json`. Seek/jog UI stays; speed changes are ignored in stems mode.

### UI

- A `Stems` section at the bottom of the song page, styled with existing theme helpers and
  palette. States:
  - Unsupported (no engine / 32-bit): one line "Stems need a 64-bit phone."
  - Idle: short line + `Separate` pill button.
  - Working: phase text (`Downloading model 35%`, `Preparing audio…`, `Separating… 42%`),
    progress bar, `Cancel`.
  - Failed: message + `Retry`.
  - Ready: a `Play stems` toggle, 6 track rows in display order Vocals, Drums, Bass, Guitar,
    Piano, Other with `M` (mute) and `S` (solo) toggle chips and a 0–100% volume slider, plus
    a quiet `Remove stems` action.
- Panel updates every frame while a job runs; job keeps running when leaving the song page.

### Accuracy and performance checks

- Unit tests: decode stereo raw (lead silence trimmed, stereo kept, mono duplicated);
  `effective_gains`; model hash verify and download failure cleanup (local HTTP server);
  library delete removes stems; RAM → threads thresholds.
- Engine tests (host, `#[ignore]`, run with `--ignored` once the host lib and model exist):
  - Synthetic 8 s stereo mix with an isolated bass tone and click track at known samples:
    all 6 files exist at matching length; sum of stems matches input (correlation ≥ 0.99);
    bass energy is highest in `bass.wav`; click peaks in `drums.wav` land within ±5 ms of
    the source positions.
  - Short real-song clip: sum reconstruction SNR printed; reference check against
    `demucs-onnx` (htdemucs_6s) done once in a throwaway env; report SDR per stem.
- Benchmark: host real-time factor and peak RSS for a 30 s clip (GPU off); on phone, timed
  separation of a 1–2 minute song (log and UI show seconds), memory from logcat, GPU vs CPU
  once (`use_gpu` false via env override for test). Record numbers in the plan report.

## What is left to the builder

- Exact C wrapper bodies and `libloading` symbol types.
- `StemPlayer` Java internals (WAV header parsing, buffering sizes, lock granularity).
- Desktop remix helper details.
- Exact UI layout inside the theme (row height, chip drawing) following existing screens.
- Build script details for fetching Eigen and Vulkan headers.
