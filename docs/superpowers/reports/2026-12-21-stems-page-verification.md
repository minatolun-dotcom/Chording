# Stems Page Verification (2026-12-21)

Scope: `docs/superpowers/specs/2026-12-21-stems-page-design.md` and
`docs/superpowers/plans/2026-12-21-stems-page.md`: a separate **Stems** tab,
new page design, mix playback and WAV export. Work is uncommitted on top of
`6d70ff6`.

## Build

- Signed release APK: `target/release/apk/Chording.apk`, 18,215,951 bytes
  (final rebuild after the clippy fix below).
- `apksigner verify --print-certs`: signed with the release key
  `CN=Chording, OU=Mobile, O=Chording, C=US`, SHA-256
  `67642d6153d036c7dab51ccaac33eab9bcb997274e0a7a4a00c7c8a38ef1dac6`.
- APK contains `classes.dex`, `lib/arm64-v8a/libsdengine.so`,
  `lib/arm64-v8a/libchordai_app.so` and `lib/armeabi-v7a/libchordai_app.so`.
- `cargo fmt --all -- --check`: clean.
- `cargo clippy -p chordai-app --lib -- -D warnings`: one pre-existing lint in
  `crates/core/src/analysis/tempo.rs` (loop-variable indexing). No lint from the
  new stems code (fixed `chunks_exact(2)` to `as_chunks::<2>()` in
  `crates/core/src/stems.rs`).

## Automated tests

- `cargo test --release -p chordai-core --test stems --test library`:
  9 passed (`stems`) and 7 passed (`library`). Includes
  `duration_reads_the_stem_header`.
- `cargo test --release -p chordai-app --lib`: 38 passed, 1 ignored (preview
  render test). Covers `stems_page_loads_the_song_state_and_saves_its_mix`,
  `stems_page_picks_newest_separated_song_first`,
  `export_writes_the_mix_with_current_gains`, `stems_mode_is_only_on_the_stems_page`
  and `every_screen_renders_without_panicking` with Stems states.
- `render_screens` (ignored test, run with `CHORDAI_PREVIEW_DIR`): renders every
  Stems state (idle, working, failed, picker, ready at 390/320/tall/wide,
  exported, export error, remove confirm, busy-other, empty). Renders were
  viewed and spacing/alignment fixed (full-width cards for failed/empty/
  unsupported/other-job states; picker chip reads "Done").

## Phone results

Device: Galaxy S24 (SM-S921B), Android 17, arm64-v8a, 1080x2340 px, 7.4 GB RAM.
`adb install -r` of the signed release APK. Screenshots are in `/tmp/phonetest`
(not committed).

| Check | Result |
| --- | --- |
| Bottom nav has 4 tabs (Songs, Stems, Tuner, History); Stems tab opens the new page | Pass |
| Stems page auto-selects first song and loads the mix saved by the earlier build | Pass (Vocals and Guitar muted, Drums 36%) |
| Playback: play, pause, resume, seek by tapping the seek bar (to 2:07), resume from 2:10 | Pass (`StemPlayer` thread and stereo 44.1 kHz `AudioTrack` start/stop as expected; times advance) |
| Mixer: Bass solo dims other rows; unsolo; mute Guitar; drag Drums volume to ~36% | Pass; playback continues while the mix changes |
| Mix survives tab switch and song switch (picker -> first song reloads from `mix.json`) | Pass |
| Mix survives app kill: slider change -> force-stop -> reopen (both directions) | Pass |
| Inline picker ("Change" -> list, "Stems" chip on separated songs, "Done") | Pass |
| Selecting the second song stops playback and shows the idle state | Pass |
| Separate: model already on phone, progress card and "Cancel" returns to idle | Pass |
| Full separation of second song ("KON MUANG VEVE Lianding Guite", 5:34) | Pass; log "Separating stems..." 08:19:59 -> "Stems are ready." 08:23:22 = 203 s (0.61x real time); peak native heap PSS ~1.40 GB (RSS 1.44 GB) |
| Ready state shows 0:00 of 5:34 with six tracks | Pass |
| Export (first song, saved mix Vocals/Guitar muted, Drums 36%, then restored mix) | Pass; saved to `Downloads/Chording/KA ITTE AWMNA - H. Biakson Lyrics - stems mix.wav`, 43,645,580 bytes; `ffprobe`: pcm_s16le, 44.1 kHz, 2 ch, 247.42 s; left RMS 3844, peak 25,974 (not silent); page shows "Saved to Downloads/Chording/..." |
| All tracks muted: Export button disabled with "All tracks are muted. Turn one on to export." | Pass |
| Remove stems: inline confirm -> Remove -> "Stems removed." in log, page back to idle, picker no longer marks the second song | Pass |
| Song page no longer shows the Stems section (scrolled to bottom; Reset is last) | Pass |
| Song page still plays the original (no `StemPlayer` thread) | Pass |
| Android Back from Stems returns to Songs | Pass |
| No Rust panic or FATAL in logcat during the session | Pass (benign MediaProvider warnings during export) |

Test artifacts were cleaned up: the exported WAV was removed from
`Downloads/Chording` and the second song's stems were removed. The first song's
stems remain on the phone.

## Persistence check

- Set all tracks unmuted at full volume, force-stop, open Stems: all at 100%.
- Tap Vocals to ~49% and mute Bass, force-stop, reopen: Vocals ~49% and Bass
  muted at ~37% come back (screenshot `p1`).
- Set all tracks back to 100% and unmuted, force-stop, reopen: all 100%
  (screenshots `p2`, `p3`).

## Note on an earlier mix change

After the final reinstall the first song opened with Vocals ~57% and Bass ~37%,
not the 100% set before the reinstall. The clean save/restart checks above then
passed in both directions, so save and load work. The likely cause is a stray
touch while the phone was handled during an incoming call or the USB drop; the
cause was not observed directly. The phone was left on the Stems page with all
tracks at full volume and no mutes.

Related note: during the incremental reinstall, the new process kept a dead
activity and stayed on the splash screen until `am force-stop`; a normal start
after force-stop worked.

## Not verified on device

- 32-bit phone / missing engine message path (no such device; code path and
  preview render only).
- "Another song is still separating." state on the page (render test only).
- Dragging the seek knob (tap-to-seek verified; drag-to-scrub and seek on
  release were rendered/tested by code path only).
- Export error and interrupted-export states on device.
- Font scale, tablets and other screen sizes (renders checked at 390, 320,
  tall and wide; device is 1080x2340 only).

## Follow-up changes (2026-12-21 review)

Requested changes to the Stems page:

1. The track icons in the mixer rows and in the idle preview have no square
   background tile.
2. The M and S toggles are drawn icons (`Icon::Mute` speaker, `Icon::Solo`
   headphones). An off toggle shows the icon with a slash across it; an on
   toggle is the cream circle with the navy icon.
3. Hint text is gone: the mixer header has only "Mix"; the export card has no
   helper captions (the disabled export button, running label and the result
   and error lines stay). Hint text is also gone from the separating card.
   The design rule is written in the README ("Look and feel").
4. Separation progress shows the time left ("32 s left", "2 min left") under
   the bar, from a smoothed total-time estimate (`estimated_total` on
   `StemsFlow`, `update_total_estimate`); the title row shows the percent.
5. The Stems scroll area sets `spacing.scroll.kinetic.rubber_band = false`, so
   a pull past the top or bottom edge stops at the edge instead of bouncing.

Checks after these changes:

- `cargo fmt --all -- --check` clean; clippy on `chordai-app --lib` shows only
  the pre-existing `crates/core/src/analysis/tempo.rs` loop lint.
- `cargo test --release -p chordai-app --lib`: 39 passed, 1 ignored (includes a
  new `separation_eta_needs_progress_and_smooths_estimates` test). Core stems
  and library tests: 9 + 7 passed.
- Headless previews rendered and viewed: `stems-ready` (390), `stems-ready-`
  `small` (320), `stems-idle`, `stems-idle-small`, `stems-picker`,
  `stems-working`, `stems-working-small` (new, 320), `stems-exported`, `stems-`
  `export-error`, `stems-exported-tall`, `stems-remove-tall`, `stems-ready-`
  `wide`. Icon tiles are gone, toggles show the slashed icons, no hint text
  shows, and the ETA line fits at 320 and 390.
- Signed release APK rebuilt: `target/release/apk/Chording.apk`, 18,207,759
  bytes, signer `CN=Chording` SHA-256
  `67642d6153d036c7dab51ccaac33eab9bcb997274e0a7a4a00c7c8a38ef1dac6`.

Phone check (Galaxy S24, Android 17, 1080x2340, new APK installed):

- Stems page opened: track icons have no square tile; the mixer header is
  "Mix" only; the toggle icons show the slash when off (screens `s2`, `s5`,
  `s6`).
- Pull down while the finger is held (DOWN at y=800, MOVE to y=1900): the
  screenshot matched the resting page except the status bar, so the page does
  not move past the top edge. After UP the page was unchanged.
- Tap Vocals M: cream circle with navy speaker, row dimmed. Tap again, then
  tap Vocals S: cream circle with navy headphones, all other rows dimmed.
  Un-solo restored the page.
- ETA: on the second song, "Preparing the audio 66%" showed "Decoding the song
  into stereo."; "Separating the tracks 10%" showed "2 min left" and "21%"
  showed "2 min left". Cancel returned to the idle card. Before the rounding
  tweak, the first build showed "3 min left" at 14% and 28%; the label now
  rounds to the nearest minute (`w1`-`w3`, `e0`-`e3`).
- Header removal: rebuilt and installed; the Stems page now starts with the
  song card (no "Stems" title, no "6 tracks"), checked on the phone (`h1`).
- No panics or FATAL in logcat. The phone was left on the Stems page with the
  first song ready at 100%.

## Separate Stems and Chords (after review)

- The `Songs` tab is renamed `Chords`.
- Stems has its own song list (`stems_library/`), audio files and import
  (`stems_inbox/`), separate from the Chords library. A song in one list does
  not appear in the other.
- Stems import uses the device audio picker: `Add song` in the empty state and
  an `Add song` row at the end of the open picker list. Picked files are added
  to the Stems list and selected.
- One-time migration: on the first run after the split, chord songs that
  already have stems move into the Stems list; their stems folders move to the
  new ids. The Chords list keeps its own copies.
- Tests: `cargo test --release -p chordai-app --lib` 41 passed, 1 ignored
  (new tests `stems_library_is_separate_from_chords` and
  `old_separated_chord_songs_move_into_stems_once`). `cargo fmt --all -- --check`
  and `git diff --check` exit 0.
- Preview screenshots (`/tmp/stems-preview4/png/`): `Chords` label in the
  bottom nav, Stems empty state with `Add song`, picker list with the `Add song`
  row, and the idle Stems page viewed and checked.
- Release APK rebuilt: `target/release/apk/Chording.apk` (18,220,047 bytes).
- Not checked on the phone: adb showed no connected device at build time. Next
  check on the phone: migration of the existing separated song into Stems,
  `Add song` picker flow, and that the two lists stay separate.
