# Comparison with `Chordai.apk` (2026-12-01)

Static inspection only; the APK was never executed. REA's Android providers were
unavailable in this environment (no configured JADX MCP JAR or apktool launcher),
so the equivalent CLI tools were used: `apktool d -s` for the manifest/resources
and `jadx --single-class` for the app's own classes. File identities were not
verified as signatures; this is a behaviour comparison, not an authenticity check.

## Evidence and what it means

| Observation (APK) | Evidence | Consequence in Chording |
| --- | --- | --- |
| App label is `Chord ai`; package is `com.chordai` | `res/values/strings.xml` `app_name`; `AndroidManifest.xml` | The displayed app name is now `Chording` (`application.label`, app bar). The package id and JNI class path stay `com.chordairust.app` so installed apps and native class lookups remain valid. |
| A persisted preference key named `use_basic`, plus string resources `basic` = "Basic" and `all` = "Precise" | `com.chordai.PrefManager` field `h = "use_basic"`; `strings.xml` | Chording keeps the same Basic vocabulary but no longer exposes a switch: the Settings tab, chord-detail control and `settings.json` persistence are gone, so every song is analysed with `CHORD_DETAIL = Basic`. |
| `basic_list` = "A, Am, A7, AM7, Adim, Aaug, Asus, Am7b5" | `strings.xml` | `BASIC_TEMPLATES` in `chords.rs` now uses exactly that vocabulary (with `sus4` as the dictionary spelling of `Asus`). A `Precise` set with sus2, sixths and minor sevenths still exists for tests, but the app does not offer it. |
| A `time_line_speed` preference exists, and playback UI lives under `ui/audio_ui` and `media_manager` | `PrefManager` field `k = "time_line_speed"`; `com/chordai/ui/audio_ui/*`, `com/chordai/media_manager/*` | The old timeline stretched the whole song to fit, so its speed changed with song length. Timeline width is now one fixed pixel width per beat, and the scroll follows the playhead uniformly during playback while preserving manual swipes. |
| Imported audio is copied into app storage before analysis; playback goes through platform/media libraries | `com.chordai.media_manager.c` uses `ACTION_GET_CONTENT` and a `MediaManager` inbox; native libs include FFmpeg/ExoPlayer-family components | Chording copies picked files into its own inbox too. Adding audio now opens the new song's analysis page and analyses it without a second tap. The Android `MediaPlayer` bridge was repaired (see below). |
| No matching code path exists in the APK for Chording's Rust JNI bridge | The APK has no `com.chordairust.app.AudioPlayer` | The "could not open that audio file" message is Chording's own generic error, not a Chordai string. Its causes were local: see next section. |

## Android playback failure — root causes found and fixed

1. `FindClass` from a thread merely attached with `AttachCurrentThread` uses the
   system class loader and cannot see `com.chordairust.app.AudioPlayer`. Every JNI
   call now runs via `AndroidApp::run_on_java_main_thread`, where the app class
   loader is active, and waits for the result with a bounded timeout.
2. The in-progress fix did not compile for Android (host builds skip that module):
   `JString::from_raw` needs an `Env`, a cloned `AndroidApp` was moved while
   borrowed, and the `seekTo` closure captured a local by reference. All three
   are corrected; both Android ABIs now pass `cargo check`.
3. `AudioPlayer.java` only released a `MediaPlayer` when it was playing, leaked a
   paused instance, and hid the real decode error. It now releases unconditionally,
   validates the file, and returns a short reason for the UI to display. Pending
   JNI exceptions are described and cleared after a failed call.

## Limits

Chording's bottom bar now has two tabs, Songs and Tuner. Chordai's tab set and
the removed Chording Dictionary/Settings pages are not compared here.

Chordai's recognition uses on-device models; Chording uses deterministic DSP. No
claim of output parity is made. The APK's exact timeline gesture behaviour and the
audio playback path could not be observed on a device (no device attached), so
those comparisons are based on declarations, resources and decompiled symbols
only.
