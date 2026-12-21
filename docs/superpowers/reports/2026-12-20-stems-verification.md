# On-device stems — verification report

Date: 2026-12-20
Design: `docs/superpowers/specs/2026-12-20-on-device-stems-design.md`
Plan: `docs/superpowers/plans/2026-12-20-on-device-stems.md`

## Summary

Stem separation is implemented for 64-bit (arm64) Android. The C++ engine
(`jPaauwe/demucs-android`, MIT) is built with the NDK into
`crates/app/libs/arm64-v8a/libsdengine.so` and loaded at runtime; weights
(`htdemucs_6s.safetensors`, MIT, 54,885,744 bytes) download on first use and are
SHA-256 checked. A Stems panel on the song page drives separation and a Java
`AudioTrack` mixer provides live mute, solo and volume.

Host checks pass. The signed release APK builds with the engine inside. **No
Android device was connected**, so on-device separation, playback and UI use
were not tested.

## Tests

All commands run with `--release` on the host (4 cores, 7 GB RAM).

| Check | Result |
| --- | --- |
| `cargo test --release -p chordai-core --test stems --test library` | 8 + 7 passed |
| `cargo test --release -p chordai-app --lib` | 35 passed, 1 ignored |
| `cargo test --release --workspace --no-fail-fast` | Only two known pre-existing failures (below) |
| `stems_engine` non-ignored test (missing engine does not panic) | passed |
| `stems_engine` synthetic ignored test | passed (numbers below) |
| `javac` compile of `StemPlayer.java` against platform 35 | passed, no warnings |

Workspace failures (unchanged by this work, no chord detection files touched):

- `chordai-core --test analysis`: `dotted_cross_rhythm_does_not_replace_the_6_8_pulse`
  — `bpm was 103.99906` (expected 74–82).
- `chordai-core --test tune`: `worship_loops_keep_their_key_and_chords`
  — `G#m missing from ["E", "B", "G#m", "A"]` (B6 read for G#m).

Unit tests cover stereo decode with lead trim and mono duplication, model hash
and failure cleanup (local HTTP server), library delete removes stems, RAM to
threads thresholds, stem job cancel leaves no temp folder, mix save/load, UI
state round-trip, and headless draw of every Stems panel state (working, failed,
ready) at 360×780.

## Engine accuracy (host CPU, `SD_NO_GPU=1`)

Synthetic 8 s mix (110 Hz bass tone, mid tones, 16 clicks), threads = 1:

- Real time: 32.8 s for 8 s (real-time factor 0.24×). Earlier run: 29.6 s.
- Sum of the six stems vs input: correlation **0.9995**.
- 110 Hz energy highest in `bass.wav` (1.80e8 vs 1.47e5 for next stem).
- Click peaks in `drums.wav` land within ±5 ms (220 samples) of the source.
- All six files are 16-bit stereo 44.1 kHz, same length as the input.

## Desktop benchmark (host CPU only)

`benchmark_real_clip` with threads = 1, GPU off. Peak memory is `VmHWM` from
`/proc/self/status` (`/usr/bin/time` is not installed on this machine).

| Clip (30.0 s, 44.1 kHz stereo) | Time | Real-time factor | Peak RSS |
| --- | --- | --- | --- |
| `04-gratitude.m4a`, 30–60 s | 81.0 s | 0.37× (2.7× faster than real time) | 858,164 kB |
| `148-like-a-rolling-stone.m4a`, 30–60 s | 79.8 s | 0.38× (2.6× faster than real time) | 858,784 kB |

## Reference comparison (`demucs-onnx` `htdemucs_6s`, CPU)

Reference made in a throwaway `uv` env (`/tmp/ref-venv`, Python 3.12,
`demucs-onnx`, `--model htdemucs_6s --providers cpu`) on the same WAVs. SDR is
time-domain against the reference: `10 log10(||ref||² / ||ref − eng||²)`.
Both outputs have zero lag and equal length (1,323,000 frames).

Clip `148-like-a-rolling-stone`, 30–60 s (full band):

| Stem | Correlation | SDR vs reference | Reference RMS | Engine RMS |
| --- | --- | --- | --- | --- |
| drums | 0.9911 | 17.52 dB | 0.0500 | 0.0496 |
| bass | 0.8078 | 4.54 dB | 0.0236 | 0.0176 |
| other | 0.8918 | 6.84 dB | 0.0222 | 0.0208 |
| vocals | 0.9948 | 19.64 dB | 0.0775 | 0.0789 |
| guitar | 0.9771 | 13.02 dB | 0.0776 | 0.0811 |
| piano | 0.1451 | −10.69 dB | 0.0002 | 0.0005 |

Sum of stems vs mix: reference correlation 0.9953, engine 0.9954. Piano is
near silent in both (RMS < 0.0006), so its SDR is noise-level, not a routing
fault.

Clip `04-gratitude`, 30–60 s (mostly vocals and guitar): vocals 0.9991 /
27.67 dB, guitar 0.9962 / 21.08 dB, other 0.9547 / 9.63 dB. Drums, bass and
piano are near silent in both outputs (RMS ≤ 0.00013) and their SDR is not
meaningful. Sum correlation vs mix: reference 0.9984, engine 0.9985.

## Android build

Built with the same toolchain as v0.4.41 (NDK 29.0.14206865, platform 35,
build-tools 36.0.0, JDK 17, `cargo-apk2`, release key).

- Output: `target/release/apk/Chording.apk`, 18,224,143 bytes (18.2 MB).
  Previous release without the engine: 17 MB.
- Entries: `lib/arm64-v8a/libsdengine.so` (1,690,856 bytes), `lib/arm64-v8a/libchordai_app.so`,
  `lib/armeabi-v7a/libchordai_app.so` (no engine on 32-bit), `classes.dex`.
- The engine library is stripped in `scripts/build-stems-engine.sh` with NDK
  `llvm-strip --strip-unneeded` (unstripped it is 44 MB, mostly debug info).
- Signature verified with `apksigner`: v3 scheme, certificate SHA-256
  `67642d6153d036c7dab51ccaac33eab9bcb997274e0a7a4a00c7c8a38ef1dac6`
  (same release key as v0.4.41).
- Build notes for this machine: `build-stems-engine.sh android` must create both
  `crates/app/libs/arm64-v8a` and an empty `crates/app/libs/armeabi-v7a`, because
  `runtime_libs = "libs"` expects a folder per target ABI. `rquickjs-sys`
  bindgen needed `LIBCLANG_PATH` pointing at the NDK `lib/` and
  `-isystem <NDK>/toolchains/llvm/prebuilt/linux-x86_64/lib/clang/21/include`
  in `BINDGEN_EXTRA_CLANG_ARGS_*`. `apksigner` needed `java` on `PATH`.

## Not verified

- **No phone connected** (`adb devices` was empty). Not tested on hardware:
  APK install and launch, model download over phone network, separation time and
  memory, GPU (Vulkan) use or CPU fallback, audio output and clipping, live
  mute/solo/volume changes, seek, pause/resume, Original/Stems switch while
  playing, Remove stems, delete song during a job, 32-bit message.
- `StemPlayer.java` was compiled with `javac` but never executed; the desktop
  remix path in `player.rs` was compiled but not played through an audio device.
- The Stems panel was drawn headlessly at 360×780 in each state (no panic), but
  no screenshot was viewed and no touch interaction was tried.
- Expected phone speed is from the engine README (86 s song in 45.2 s on Galaxy
  S24, all six stems, GPU on, 3.34 GB peak with 6 parallel segments). This
  build selects 1–3 parallel segments by phone RAM, so expect lower peak memory
  and slower wall time than that figure.

## Licences

See `THIRD_PARTY_NOTICES.md`: demucs-android (MIT), demucs.cpp (MIT), Demucs
weights (MIT), Eigen (MPL-2.0).
