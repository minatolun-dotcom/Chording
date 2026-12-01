# Verification report — Chord ai RS

Date: 2026-12-01
Plan: `docs/superpowers/plans/2026-11-30-chordai-rust-android.md`

## Results

| Check | Command | Result |
| --- | --- | --- |
| Formatting | `cargo fmt --all -- --check` | PASS |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` | PASS |
| Tests | `cargo test --workspace` | PASS (24 tests) |
| Android release APK | `cargo apk2 build --release -p chordai-app --lib` | PASS |
| APK manifest | `aapt2 dump badging target/release/apk/chordai-rs.apk` | PASS |

Test suites:

| Suite | Tests |
| --- | --- |
| `chordai-app` unit tests | 2 |
| `chordai-core::analysis` | 5 |
| `chordai-core::audio` | 3 |
| `chordai-core::chroma` | 2 |
| `chordai-core::dictionary` | 4 |
| `chordai-core::library` | 4 |
| `chordai-core::source` | 4 |

## APK facts

- Package: `com.chordairust.app`
- `minSdkVersion` 29, `targetSdkVersion` 35
- Native ABIs: `arm64-v8a`, `armeabi-v7a`
- Activities: `android.app.NativeActivity` and `.ImportActivity` (`exported=false`)
- Permission: `android.permission.INTERNET`
- Output: `target/release/apk/chordai-rs.apk`
- Signed with the repo-local `crates/app/debug.keystore` (local builds only)

## Build notes

`innertube-rs` embeds QuickJS through `rquickjs-sys`, which ships no Android
bindings. The build enables `rquickjs-sys`'s `bindgen` feature and supplies
`BINDGEN_EXTRA_CLANG_ARGS_<target>` pointing at the NDK sysroot (see README). Both
Android targets compiled and linked successfully with this setup.

## Not verified

- **No Android device was attached.** `adb install`, launching the app, the SAF
  picker round-trip, on-device analysis, and phone-sized layout were not run.
- **No display server was available** (`DISPLAY` and `WAYLAND_DISPLAY` unset, no
  Xvfb). `cargo run -p chordai-app` compiles but cannot open a window here, so the
  desktop UI was not manually smoke-tested. The UI test only covers
  `segments_to_rows`.
- **Network resolvers were not exercised.** Tests cover URL classification and a
  local direct-file download. YouTube and SoundCloud resolution require live
  network access and were not called.
- **Real-music DSP quality is unmeasured.** Tests use synthetic sine mixes,
  arpeggios, impulses, and silence. Thresholds may need tuning on real recordings.
- **armv7 runtime** was compiled but not run; bindgen host-toolchain differences
  are the main risk there.
