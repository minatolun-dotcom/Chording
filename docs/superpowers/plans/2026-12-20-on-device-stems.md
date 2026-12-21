# On-device Stems Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Split a Chording library song into 6 stems on the Android phone and play them with mute/solo/volume.

**Architecture:** Rust/egui app calls a wrapped MIT C++ separation engine (`demucs-android`, `htdemucs_6s`) loaded at runtime. Audio is decoded to stereo in Rust; the model downloads on first use; stems are saved as WAVs per song. A Java `AudioTrack` mixer plays the 6 stems with live gains. A Stems panel on the song page drives it.

**Tech Stack:** Rust (core/app crates), symphonia, reqwest, sha2, libloading; C++ engine built with NDK CMake + custom C wrapper; Java `AudioTrack`; `cargo-apk2`; egui.

**Spec:** `docs/superpowers/specs/2026-12-20-on-device-stems-design.md`

## Global Constraints

- Engine pinned at `jPaauwe/demucs-android` commit `f4bc42b6c209beea2aa4a04d37c75cd06b0c90d2`; MIT; Eigen MPL-2.0.
- Weights: URL `https://huggingface.co/adefossez/HTDemucs-6s/resolve/3c5ee475be622df764938de97e4281a7b07ffa58/5c90dfd2.safetensors`, SHA-256 `d2a1745f0744721f6b8ca5bf469b67c651ea5ed1b52998cab033b2158609d411`, MIT.
- Stems are 16-bit stereo 44.1 kHz WAV, engine order and file names: `drums.wav, bass.wav, other.wav, vocals.wav, guitar.wav, piano.wav`.
- Stems live at `<library>/stems/<song_id>/`; model at `<library>/models/htdemucs_6s.safetensors`; temp work at `<library>/stems/.tmp-<song_id>/`.
- Android arm64 only for engine use; missing library must give a message, never a crash.
- No Gradle/Kotlin. No speed/jog or pitch shift in stems mode. Do not change chord detection.
- **Do not commit, push, tag, or release** unless the user asks. Leave changes uncommitted.
- Reply to the user in simple English (short sentences).

## Review Focus

1. Missing or bad model download (offline, corrupt, cancelled): clear error, no `.part` left, retry works — covered in Task 2.
2. Cancel or failure during preparing/separating: no `.tmp` dir and no half `stems/<id>` dir — covered in Task 5.
3. 32-bit phone or missing `libsdengine.so`: panel says unsupported; no crash — covered in Task 4 and Task 7.
4. Mono, 48 kHz, or short (<7.8 s) source: decodes to stereo raw and separates with matching length — covered in Task 1 and Task 4.
5. Deleting a song (or removing stems) while stems job or stems playback is active: job cancelled, files/settings cleared, playback stopped — covered in Task 2 and Task 7.

---

### Task 1: Stereo raw decode in core

**Files:**
- Modify: `crates/core/src/audio.rs`
- Test: `crates/core/tests/stems.rs` (new)

**Interfaces:**
- Consumes: existing `leading_silence(samples, sample_rate)`.
- Produces: `pub fn decode_stereo_raw(path: &Path, out: &Path) -> Result<u32, AudioError>` — decodes with symphonia at native rate, trims the same leading silence as `decode_trimmed`, writes interleaved stereo f32 (mono duplicated), returns source sample rate.

- [ ] **Step 1: Write the failing tests** in `crates/core/tests/stems.rs`

```rust
use std::path::PathBuf;
use chordai_core::audio::decode_stereo_raw;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("chordai-stems-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn stereo_decode_trims_lead_and_keeps_channels() {
    // 48 kHz stereo WAV: 1.0 s silence, then 0.5 s 440 Hz left only, 660 Hz right only.
    let wav = temp("stereo48.wav");
    let raw = temp("stereo48.raw");
    let spec = hound::WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for _ in 0..48_000 { w.write_sample(0i16).unwrap(); w.write_sample(0i16).unwrap(); }
    for i in 0..24_000 {
        let t = i as f32 / 48_000.0;
        let l = ((t * 440.0 * std::f32::consts::TAU).sin() * 16_000.0) as i16;
        let r = ((t * 660.0 * std::f32::consts::TAU).sin() * 16_000.0) as i16;
        w.write_sample(l).unwrap(); w.write_sample(r).unwrap();
    }
    w.finalize().unwrap();
    let rate = decode_stereo_raw(&wav, &raw).unwrap();
    assert_eq!(rate, 48_000);
    let bytes = std::fs::read(&raw).unwrap();
    let samples: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    assert_eq!(samples.len() % 2, 0);
    let frames = samples.len() / 2;
    assert!(frames > 25_000 && frames < 30_000, "frames {frames}");
    let left: f32 = samples.iter().step_by(2).map(|s| s * s).sum();
    let right: f32 = samples.iter().skip(1).step_by(2).map(|s| s * s).sum();
    assert!(left > 1.0 && right > 1.0, "both channels carry audio");
}

#[test]
fn mono_decode_is_duplicated_to_stereo() {
    let wav = temp("mono.wav");
    let raw = temp("mono.raw");
    let spec = hound::WavSpec { channels: 1, sample_rate: 44_100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(&wav, spec).unwrap();
    for i in 0..44_100 { w.write_sample(((i as f32 * 0.1).sin() * 8_000.0) as i16).unwrap(); }
    w.finalize().unwrap();
    assert_eq!(decode_stereo_raw(&wav, &raw).unwrap(), 44_100);
    let bytes = std::fs::read(&raw).unwrap();
    let samples: Vec<f32> = bytes.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect();
    assert!(samples.len() >= 2 * 44_000);
    for pair in samples.chunks_exact(2).take(1000) { assert!((pair[0] - pair[1]).abs() < 1e-6); }
}
```

- [ ] **Step 2: Run and confirm it fails**

Run: `cargo test -p chordai-core --test stems`
Expected: compile error, `decode_stereo_raw` not found.

- [ ] **Step 3: Implement `decode_stereo_raw` in `crates/core/src/audio.rs`**

Read packets like `decode()`, but fold to stereo: `planes.len() >= 2` uses planes 0 and 1; mono uses the plane twice. Collect `left`, `right` at source rate plus mono `(left+right)/2` for `leading_silence`. Compute `trim = leading_silence(&mono, sample_rate)`, skip `(trim * rate).round()` frames. Write interleaved `[l, r, ...]` little-endian f32 to `out` using a `BufWriter` (little-endian bytes). Return `Ok(sample_rate)`.

- [ ] **Step 4: Run and confirm it passes**

Run: `cargo test -p chordai-core --test stems`
Expected: PASS (2 tests).

---

### Task 2: Core stems module (model, gains, mix file) and library cleanup

**Files:**
- Create: `crates/core/src/stems.rs`
- Modify: `crates/core/src/lib.rs` (add `pub mod stems;`), `crates/core/src/library.rs` (`remove` also deletes `stems/<id>`), `crates/core/Cargo.toml` (add `sha2 = "0.10"`)
- Test: `crates/core/tests/stems.rs` (extend), `crates/core/tests/library.rs`

**Interfaces:**
- Consumes: `tiny_http` (dev-dep already in core).
- Produces (in `chordai_core::stems`):
  - `pub const STEM_NAMES: [&str; 6] = ["drums", "bass", "other", "vocals", "guitar", "piano"];`
  - `pub const MODEL_FILE`, `MODEL_URL`, `MODEL_SHA256`, `MODEL_BYTES: u64`
  - `pub fn sha256_file(path: &Path) -> Result<String, String>`
  - `pub fn ensure_model_with(url: &str, models_dir: &Path, expected_sha: &str, progress: &mut dyn FnMut(u64, Option<u64>), cancel: &AtomicBool) -> Result<PathBuf, String>`
  - `pub fn ensure_model(models_dir: &Path, progress: &mut dyn FnMut(u64, Option<u64>), cancel: &AtomicBool) -> Result<PathBuf, String>`
  - `pub fn effective_gains(muted: &[bool; 6], solo: Option<usize>, volumes: &[f32; 6]) -> [f32; 6]`
  - `pub fn stems_ready(stems_dir: &Path) -> bool` (all 6 WAV files exist)
  - `pub fn load_mix(stems_dir: &Path) -> StemMix` / `pub fn save_mix(stems_dir: &Path, mix: &StemMix) -> Result<(), String>`
  - `#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] pub struct StemMix { pub muted: [bool; 6], pub solo: Option<usize>, pub volumes: [f32; 6], pub enabled: bool }` with `Default` (false, None, [1.0; 6], false).
- Library: `Library::remove` removes `<root>/stems/<id>` if present.

- [ ] **Step 1: Write failing tests** (in `crates/core/tests/stems.rs` and `crates/core/tests/library.rs`)

```rust
use chordai_core::stems::{effective_gains, ensure_model_with, load_mix, save_mix, sha256_file, stems_ready, StemMix};
use std::sync::atomic::AtomicBool;

#[test]
fn sha256_matches_known_bytes() {
    let p = temp("hash.bin");
    std::fs::write(&p, b"abc").unwrap();
    assert_eq!(sha256_file(&p).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn download_verifies_hash_and_leaves_no_part_on_failure() {
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let body = b"model-bytes".to_vec();
    let handle = std::thread::spawn({ let b = body.clone(); move || { let r = server.recv().unwrap(); r.respond(tiny_http::Response::from_data(b)).unwrap(); } });
    let dir = temp("models-ok"); let _ = std::fs::remove_dir_all(&dir);
    let cancel = AtomicBool::new(false);
    let mut calls = 0;
    let path = ensure_model_with(&format!("http://127.0.0.1:{port}/m"), &dir, "4a0f2a2e5b1f6d6f4e3c8f0b0f7a1f0e4c5b6a798897a6b5c4d3e2f101112131", &mut |_, _| calls += 1, &cancel).unwrap_err();
    let _ = path;
    handle.join().unwrap();
    assert!(calls > 0);
    assert!(!dir.join("htdemucs_6s.safetensors").exists() && !dir.join("htdemucs_6s.safetensors.part").exists());
}
```
Use a real SHA-256 of `model-bytes` in the test (compute with `printf model-bytes | sha256sum`), and a second test where the hash matches → file saved, then a second call makes no request. Also tests:
```rust
#[test]
fn gains_follow_mute_and_solo() {
    let muted = [false, true, false, false, false, false];
    let vols = [1.0, 0.8, 0.5, 2.0, 0.0, 0.3];
    assert_eq!(effective_gains(&muted, None, &vols), [1.0, 0.0, 0.5, 1.0, 0.0, 0.3]);
    assert_eq!(effective_gains(&muted, Some(1), &vols), [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(effective_gains(&muted, Some(2), &vols), [0.0, 0.0, 0.5, 0.0, 0.0, 0.0]);
}

#[test]
fn mix_round_trips_and_ready_needs_all_six() {
    let dir = temp("stems-dir");
    assert!(!stems_ready(&dir));
    for name in chordai_core::stems::STEM_NAMES { std::fs::create_dir_all(&dir).unwrap(); std::fs::write(dir.join(format!("{name}.wav")), b"x").unwrap(); }
    assert!(stems_ready(&dir));
    let mix = StemMix { muted: [true, false, false, false, false, false], solo: Some(3), volumes: [0.9, 1.0, 0.5, 0.7, 0.1, 0.2], enabled: true };
    save_mix(&dir, &mix).unwrap();
    assert_eq!(load_mix(&dir), mix);
    assert_eq!(load_mix(&temp("missing-dir")), StemMix::default());
}
```
Library test: create entry + `stems/<id>/drums.wav`, call `library.remove(id)`, assert stems dir gone.

- [ ] **Step 2: Run and confirm failure**

Run: `cargo test -p chordai-core --test stems --test library`
Expected: compile errors for missing items.

- [ ] **Step 3: Implement** `crates/core/src/stems.rs`, `library.rs` cleanup, `lib.rs` module, `sha2` dependency.

Model download: `reqwest::blocking::Client` GET with `.send()`, stream chunks with `response.read` into `File` and `Sha256` hasher, checking `cancel` each chunk, reporting `(received, content_length)`. On error/cancel/bad hash remove `.part` and return `Err("...")`. On valid hash compare to `expected_sha`, then rename to `models_dir.join(MODEL_FILE)`. Existing valid file: verify sha; if valid return path without network. Use `MODEL_BYTES` from the real file size (run `stat -c %s target/stems-engine/models/htdemucs_6s.safetensors`).

- [ ] **Step 4: Run and confirm pass**

Run: `cargo test -p chordai-core --test stems --test library`
Expected: PASS.

---

### Task 3: C wrapper, engine build script, packaging metadata

**Files:**
- Create: `crates/app/native/sdengine_c.cpp`, `scripts/build-stems-engine.sh`, `THIRD_PARTY_NOTICES.md`
- Modify: `crates/app/Cargo.toml` (`runtime_libs = "libs"`), `.gitignore` (`crates/app/libs/`)

**Interfaces:**
- C exports (all return `0` ok / non-zero error, `sd_last_error` returns UTF-8 message):
  - `int sd_load_model(const char* weights)`
  - `int sd_prepare_input(const char* raw, int rate, int channels, const char* out, int (*progress)(float, const char*, void*), void* user)`
  - `int sd_separate(const char* prepared, const char* out_dir, int threads, int compute_threads, int use_gpu, int (*progress)(float, const char*, void*), void* user)`
  - `void sd_request_cancel(void)`, `int sd_was_cancelled(void)`
  - `int sd_last_error(char* out, int cap)`
- Progress callback returns non-zero to continue, 0 to cancel.
- Script: `scripts/build-stems-engine.sh <android|host|all>`; `--model` also downloads and verifies the weights into `target/stems-engine/models/`.

- [ ] **Step 1: Write the wrapper** `crates/app/native/sdengine_c.cpp`: include `engine.hpp`; thread-local `std::string` last error; wrap `sdengine::load_model`, `prepare_input`, `separate` (`SeparateOptions{threads, 0, gpu, all true}`; copy `ProgressFn` calling C callback with `user`), `request_cancel`, `model_loaded`/cancel result; mark exports `extern "C" __attribute__((visibility("default")))`.

- [ ] **Step 2: Write `scripts/build-stems-engine.sh`**
  - Clone pinned commit + `git submodule update --init` into `target/stems-engine/src` if missing; fetch Khronos Vulkan-Headers tag `v1.3.296` tarball into `target/stems-engine/vulkan-headers` if missing (host build).
  - Write `target/stems-engine/CMakeLists.txt` that `add_subdirectory(<src>)`, builds `add_library(sdengine_c SHARED <wrapper>)`, links `demucs_android::engine` (or `sdengine`), `-Wl,-z,max-page-size=16384`.
  - Host: configure with system g++/cmake, `-DSDENGINE_TOOLS=OFF -DVULKAN_HEADERS=<dir>`, copy `libsdengine.so` to `target/stems-engine/host/`.
  - Android: configure with NDK toolchain (`$ANDROID_NDK_ROOT/build/cmake/android.toolchain.cmake`, ABI `arm64-v8a`, platform 29, Release), copy to `crates/app/libs/arm64-v8a/libsdengine.so`.
  - `--model`: download the pinned weights URL, verify SHA-256, save to `target/stems-engine/models/htdemucs_6s.safetensors`.
- [ ] **Step 3: Add `runtime_libs = "libs"` under `[package.metadata.android]`, add `crates/app/libs/` to `.gitignore`, write `THIRD_PARTY_NOTICES.md` with the four licenses/links.**
- [ ] **Step 4: Build both libraries**

Run: `scripts/build-stems-engine.sh all --model`
Expected: `target/stems-engine/host/libsdengine.so` and `crates/app/libs/arm64-v8a/libsdengine.so` exist; model SHA matches.

---

### Task 4: Rust engine wrapper and accuracy tests

**Files:**
- Create: `crates/app/src/stems_engine.rs`
- Modify: `crates/app/src/lib.rs` (`pub mod stems_engine;`), `crates/app/Cargo.toml` (add `libloading = "0.8"`, dev-dep `hound = "3"`)
- Test: `crates/app/tests/stems_engine.rs` (new, `#[ignore]` for engine runs)

**Interfaces:**
- Produces:
  - `pub fn available() -> bool`
  - `pub fn load_model(path: &Path) -> Result<(), String>`
  - `pub fn prepare_input(raw: &Path, sample_rate: u32, channels: u8, out: &Path, progress: &mut dyn FnMut(f32, &str) -> bool) -> Result<(), String>`
  - `pub fn separate(prepared: &Path, out_dir: &Path, threads: u32, gpu: bool, progress: &mut dyn FnMut(f32, &str) -> bool) -> Result<bool, String>` (bool = cancelled)
  - `pub fn request_cancel()`
  - `pub fn is_cancelled() -> bool` (for tests)
- Loads `libsdengine.so` once (`OnceLock`), Android by soname, desktop from `CHORDAI_STEMS_LIB` or `<workspace>/target/stems-engine/host/libsdengine.so`. All calls serialized with a global `Mutex`. Progress trampoline catches panics and returns 0 on panic.

- [ ] **Step 1: Write failing test file** `crates/app/tests/stems_engine.rs`

```rust
use std::path::PathBuf;

fn workspace() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..") }
fn model() -> PathBuf { workspace().join("target/stems-engine/models/htdemucs_6s.safetensors") }

#[test]
fn missing_engine_does_not_panic() {
    // On a machine without the host library available() must be false, not crash.
    let _ = chordai_app::stems_engine::available();
}

#[test]
#[ignore = "runs the real Demucs engine; needs host lib and model"]
fn synthetic_mix_separates_accurately_and_keeps_timing() {
    // 8 s stereo 44.1 kHz: bass sine 110 Hz 0.25, clicks every 0.5 s (5 ms noise bursts, 0.6),
    // mid tones 440+660 Hz 0.12. Write WAV, decode_stereo_raw, prepare_input, separate (threads 1, gpu false).
    // Assert: 6 wavs, each 16-bit stereo 44.1 kHz, same frame count as prepared audio;
    // sum of stems vs input correlation >= 0.99; 110 Hz energy highest in bass.wav;
    // each drums.wav click peak within 220 samples (5 ms) of source sample.
    // Print seconds and real-time factor.
}
```
Use hound to read/write WAVs and check the above. Bass energy = Goertzel or simple DFT sum over a 0.5 s steady window at 110 Hz for each stem. Click detection = find peak absolute sample in drums around each expected index.

- [ ] **Step 2: Run to see failure** `cargo test -p chordai-app --test stems_engine` → fails to compile.
- [ ] **Step 3: Implement `stems_engine.rs`** (typed `libloading` symbols, RAII `Engine`, error buffer helper, callback context struct).
- [ ] **Step 4: Run tests with host lib**: `scripts/build-stems-engine.sh host --model` then `cargo test --release -p chordai-app --test stems_engine -- --ignored --nocapture`
  Expected: synthetic accuracy/timing test PASS; note seconds/RTF printed.

---

### Task 5: Stems job orchestration

**Files:**
- Create: `crates/app/src/stems.rs`
- Modify: `crates/app/src/lib.rs` (`pub mod stems;`)
- Test: same file `#[cfg(test)]`

**Interfaces:**
- Produces:
  - `pub enum StemsPhase { DownloadingModel, Preparing, Separating }`
  - `pub enum StemsEvent { Progress { phase: StemsPhase, fraction: f32 }, Done(Result<(), String>) }`
  - `pub fn stems_dir(root: &Path, id: &str) -> PathBuf` (`root/stems/<id>`)
  - `pub fn remove_stems(root: &Path, id: &str) -> Result<(), String>` (remove dir if present)
  - `pub fn threads_for_ram_kb(total_kb: u64) -> u32` (`< 6_500_000 → 1`, `< 11_000_000 → 2`, else `3`)
  - `pub fn total_ram_kb() -> Option<u64>` (parse `/proc/meminfo` `MemTotal:`)
  - `pub fn start(root: PathBuf, song_id: String, audio: PathBuf, sender: Sender<StemsEvent>, cancel: Arc<AtomicBool>)`

- [ ] **Step 1: Write failing tests (same file)**
```rust
#[test]
fn segments_follow_ram() {
    assert_eq!(threads_for_ram_kb(4_000_000), 1);
    assert_eq!(threads_for_ram_kb(8_000_000), 2);
    assert_eq!(threads_for_ram_kb(12_000_000), 3);
}

#[test]
fn removed_stems_are_gone_and_missing_is_ok() {
    let root = temp_root("remove");
    let dir = stems_dir(&root, "song1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("drums.wav"), b"x").unwrap();
    remove_stems(&root, "song1").unwrap();
    assert!(!dir.exists());
    remove_stems(&root, "song1").unwrap();
}

#[test]
fn pre_cancelled_job_reports_error_and_leaves_no_temp() {
    let root = temp_root("cancel");
    let audio = root.join("audio.wav"); // create a tiny valid file
    let (tx, rx) = std::sync::mpsc::channel();
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    start(root.clone(), "s1".into(), audio, tx, cancel);
    let event = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    match event { StemsEvent::Done(Err(msg)) => assert!(msg.to_lowercase().contains("cancel")), other => panic!("{other:?}") }
    assert!(!root.join("stems/.tmp-s1").exists());
}
```
Add `#[derive(Debug)]` to `StemsEvent` for the panic print.

- [ ] **Step 2: Run to see fail** `cargo test -p chordai-app --lib stems`
- [ ] **Step 3: Implement `start`**: background thread; check cancel at each step; create temp dir; phase events; `ensure_model(root/models, ...)`; `audio::decode_stereo_raw`; temp raw file `<tmp>/input.raw`; `prepare_input`; `separate`; on `Ok(false)` rename temp to stems dir (remove old first); on cancel/error remove temp dir and send `Done(Err(...))`. Use `threads_for_ram_kb(total_ram_kb().unwrap_or(0))` and `gpu = true`. Send progress mapped within each phase.
- [ ] **Step 4: Run tests** `cargo test -p chordai-app --lib stems`
  Expected: PASS.

---

### Task 6: Playback (Java mixer, Player stems mode, desktop remix)

**Files:**
- Create: `crates/app/java/com/chordairust/app/StemPlayer.java`
- Modify: `crates/app/src/player.rs`, `crates/core/src/stems.rs` (add `mix_stems_to_wav`), `crates/core/tests/stems.rs`

**Interfaces:**
- Core: `pub fn mix_stems_to_wav(stems_dir: &Path, gains: &[f32; 6], out: &Path) -> Result<(), String>` — reads the 6 PCM16 stereo WAVs, writes the weighted sum as PCM16 stereo WAV; errors if a file is missing/bad header/lengths differ.
- Player: `pub fn play_stems(&mut self, dir: &Path, from: f32, gains: [f32; 6]) -> Result<(), String>`, `pub fn set_stem_gains(&mut self, gains: [f32; 6])`.
- Java `StemPlayer` static API: `open(String dir) -> String` (null ok), `setGains(float[] gains)`, `seekTo(int ms)`, `start()`, `pause()`, `resume()`, `stop()`, `isPlaying() -> boolean`, `positionMs() -> int`.

- [ ] **Step 1: Write failing core test** in `crates/core/tests/stems.rs`: create 6 tiny PCM16 stereo WAVs (100 frames, known constants) via hound; call `mix_stems_to_wav` with gains `[1.0, 0.5, 0, 0, 0, 0]`; read output with hound; assert frames 100, stereo, sample value equals weighted sum (within 1 LSB). Also assert missing stem returns `Err`.
- [ ] **Step 2: Run** `cargo test -p chordai-core --test stems` → fails.
- [ ] **Step 3: Implement `mix_stems_to_wav`** (small RIFF PCM16 reader/writer in core; verify 44100/2ch/16-bit).
- [ ] **Step 4: Run** `cargo test -p chordai-core --test stems` → PASS.
- [ ] **Step 5: Write `StemPlayer.java`** (parse 6 WAV headers by walking RIFF chunks to `fmt ` and `data`; require PCM s16le stereo 44100; `AudioTrack` streaming with `USAGE_MEDIA`/`CONTENT_TYPE_MUSIC`, buffer 4×2048 frames; mix thread reads 2048 frames per stem, sums `sample * gain`, clamps, writes blocking; synchronized state for open/seek/stop/gains/playing; `positionMs` from `baseFrame + getPlaybackHeadPosition()`; seek restarts track and file positions; on natural EOF sets playing false).
- [ ] **Step 6: Wire `player.rs`**
  - Android backend: add `stems: bool` mode; `play()` uses `AudioPlayer` and sets `stems=false`; `play_stems()` calls `StemPlayer.open(dir)`, `setGains`, `seekTo(from_ms)` if `from>0`, `start()`, sets `stems=true`; existing `start/pause/resume/seek/stop/request_sample/set_speed` dispatch to the right class (speed ignored in stems mode); `set_stem_gains()` posts `StemPlayer.setGains`.
  - Desktop backend: store `stems_dir` + gains; `play_stems` mixes to `temp_dir()/chordai-stems-mix.wav` then loads existing path; `set_stem_gains` remixes and reloads at current position if playing; `play` (original) clears stems dir.
  - `Player::play_stems` clones the `Clock` setup of `play` (reuse a private `begin_clock(from)` helper to avoid duplication) and sets `loaded=true`.
- [ ] **Step 7: Compile check on desktop** `cargo check -p chordai-app` → PASS. (Java compiled in Task 8 APK build.)

---

### Task 7: App wiring and Stems panel UI

**Files:**
- Create: `crates/app/src/ui/stems.rs`
- Modify: `crates/app/src/ui/mod.rs` (`pub mod stems;`), `crates/app/src/ui/analysis.rs` (call `crate::ui::stems::section(app, ui)` after the practice bar/undo block), `crates/app/src/app.rs`

**Interfaces:**
- `ChordaiApp` new fields: `pub(crate) stems_flow: Option<StemsFlow>`, `pub(crate) stems_cancel: Option<Arc<AtomicBool>>`, `pub(crate) stems_ready: bool`, `pub(crate) stem_mix: StemMix`.
- `struct StemsFlow { phase: StemsPhase, fraction: f32, started: Instant, error: Option<String> }` (phase derives `Clone, Copy, PartialEq, Eq`, `Debug`).
- `Job::Stems { id: String, rx: Receiver<StemsEvent> }`.
- App methods: `pub(crate) fn stems_supported(&self) -> bool`; `pub(crate) fn separate_stems(&mut self)`; `pub(crate) fn cancel_stems(&mut self)`; `pub(crate) fn remove_stems(&mut self)`; `pub(crate) fn set_stems_enabled(&mut self, on: bool)`; `pub(crate) fn set_stem_track(&mut self, index: usize, change: StemChange)` where `enum StemChange { ToggleMute, ToggleSolo, SetVolume(f32) }`.
- UI in `ui::stems::section(app, ui)`, called on the song page.

- [ ] **Step 1: Add app state and methods** in `app.rs`:
  - On opening a song/loading analysis cache: `self.stems_ready = stems::stems_ready(&stems::stems_dir(&self.root, id)); self.stem_mix = if ready { stems::load_mix(&dir) } else { StemMix::default() };`
  - `separate_stems`: ignore if `stems_flow.is_some()` or `!stems_supported()`; take selected entry audio path; create channel + `AtomicBool`; set flow (`DownloadingModel`, 0, error None); `stems::start(...)`; push `Job::Stems`.
  - `poll_jobs`: `Job::Stems` → on Progress update flow (reset `started` on phase change); on Done: Ok → if selected, `stems_ready=true`, load mix; flow None; cancel flag drop. Err → flow.error = Some(msg), phase kept, cancel flag drop; set status.
  - `cancel_stems`: set flag, call `stems_engine::request_cancel()`.
  - `remove_stems`: stop/disable stems playback; remove dir; reset `stems_ready`, `stem_mix`, `stems_flow`.
  - Song deletion path: if the deleted id matches selected, call cancel + reset; remove stems via `Library::remove` cleanup already handles disk (and `remove_stems` for non-delete action).
  - Playback: in `toggle_play`/wherever `self.player.play(path, from)` is called (find all call sites), use a helper `fn start_playback(&mut self, from: f32)` that picks `player.play_stems(stems_dir, from, gains)` when `stem_mix.enabled && stems_ready`, else `player.play(audio_path, from)`. Jog/speed: if stems enabled, ignore rate changes (treat as seek at 1x). Toggling stems enabled while playing stops and restarts at current cursor/time in the new mode. `set_stem_track` updates mix, calls `player.set_stem_gains(effective_gains)` if enabled, saves mix (try save, ignore I/O error quietly or set status).
  - Snapshots for preview/tests: add a unit test in `app.rs` using `temp_root` that a library entry with stem WAVs loads `stems_ready == true` and mix round-trips; and `effective_gains` for UI state.

- [ ] **Step 2: Write `ui/stems.rs`** using existing theme helpers:
  - Header row: `theme::section(ui, "Stems")` or matching section header style used by analysis.rs; state controls:
    - unsupported: muted line "Stems need a 64-bit phone."
    - idle: line "Split this song into vocals, drums, bass, guitar, piano and other." + button "Separate".
    - working: phase text with percent + progress bar (thin bar like `analysis_progress` style) + `Cancel`.
    - failed: error line + `Retry`.
    - ready: `Play stems` toggle, rows in display order `[(3,"Vocals"),(0,"Drums"),(1,"Bass"),(4,"Guitar"),(5,"Piano"),(2,"Other")]`: name, M chip (muted), S chip (solo == Some(index)), volume slider 0..1; write mix through `set_stem_track`. Quiet `Remove stems` button.
  - Use theme colors/fonts (`theme::CREAM`, `theme::MUTED`, `theme::SURFACE_2`, `theme::LINE`, `theme::regular/medium/semibold`); row height ~40; repaint while working.
- [ ] **Step 3: Compile and run app tests** `cargo test -p chordai-app --lib` → PASS; `cargo test -p chordai-core` → known-existing failures only (documented in prior session: `dotted_cross_rhythm...`, `worship_loops_keep_their_key_and_chords`).

---

### Task 8: Build APK, verify on hardware, benchmark, report

**Files:**
- Modify: `README.md` (stems build/run notes), create `docs/superpowers/reports/2026-12-20-stems-verification.md`

- [ ] **Step 1: Full checks**: `cargo test --workspace` (record known pre-existing failures), `cargo test --release -p chordai-app --test stems_engine -- --ignored --nocapture`.
- [ ] **Step 2: Android build**: `scripts/build-stems-engine.sh android --model` then signed release APK build (same env as 0.4.41). Verify `unzip -l target/release/apk/Chording.apk | grep -E 'libsdengine|libchordai'` shows `lib/arm64-v8a/libsdengine.so`; APK size increase expected ~1–3 MB (no model inside).
- [ ] **Step 3: Device test if `adb devices` shows the phone**: install APK, pick a 1–2 minute song, run Separate, record time and memory (`adb shell dumpsys meminfo`), test mute/solo/volume, seek, pause, toggle orig/stems, delete/remove stems; pull `logcat` lines from `separate` for timings.
- [ ] **Step 4: Desktop benchmark + reference check**: time + peak RSS (`/usr/bin/time -v`) for the 30 s real-song clip (CPU-only host); run `demucs-onnx` htdemucs_6s reference in a throwaway uv env on the same clip and report per-stem SDR vs engine output. Save a short verification report with the numbers.
- [ ] **Step 5: Update README** with the engine build script, model download, and 64-bit note. Final `git diff --check` clean. Do not commit.
