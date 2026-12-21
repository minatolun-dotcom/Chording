# Stems page — design

Date: 2026-12-21
Status: approved (user request)

## Intent

Stem separation moves out of the song page and into its own tab. The tab is a
small mixer page: pick a song, separate it, mix six tracks with mute, solo and
volume, play the mix, and export the mix as a WAV file.

## Goals

1. A `Stems` tab in the bottom navigation (Chords, Stems, Tuner, History).
2. Remove the Stems section from the song page. The song page plays only the
   original audio. The Stems tab plays only the stem mix.
3. One page for the whole flow: choose a song, separate, mix, play, export.
4. Export the current mix (mute/solo/volume applied) as 16-bit stereo 44.1 kHz
   WAV to `Downloads/Chording/` on Android; to `<library>/exports/` on desktop.
5. Quiet, cohesive design in the existing theme: cream active states, slate
   cards, drawn line icons, custom sliders. Check spacing and alignment on the
   connected phone.

## Non-goals

- No changes to separation quality, model, engine or timing.
- No share sheet, cloud upload or extra formats (WAV only).
- No pitch/time changes, loops or background playback.

## Design

### Navigation and state

- `Screen::Stems` is a fourth bottom-nav destination with a new `Stems` split
  icon. Switching tabs stops playback and clears the cursor.
- The Stems page has its own selected song (`stems_song`), separate from the
  song page's `selected_id`, and its own song list (see the addendum below). On
  first open it picks the newest song that already has stems, else the newest
  song in the Stems list.
- `stems_ready`, `stem_mix`, `stems_duration`, and the separation/export
  flows belong to the Stems page song. The old `enabled` toggle is removed
  from the UI; `mix.json` keeps the field for file compatibility.
- Deleting a song that is the Stems page selection clears the Stems page.
- A separation job keeps running when leaving the page, as before.

### Page

Header: `Stems` (semibold 28). Right side shows `6 tracks` when the song is
separated. No eyebrow text.

1. **Song card**: cover, title, source label, `Change` chip. Tapping the row
   opens an inline list of songs (not a modal): cover, title, and a chip
   `Stems` when the song is separated. Tapping a row selects it. A running job
   for another song shows a short note instead of the controls.
2. **States** below the song card:
   - Unsupported: "Stems need a 64-bit phone."
   - Empty list: short message and an `Add song` button.
   - Idle: card "Six tracks from one song", caption, a six-row decorative
     track preview (icon, name, mini waveform), a full-width `Separate song`
     button, and a short line about the one-time 55 MB model download.
   - Working: phase title, animated percent, 8 pt bar, elapsed seconds,
     context line, `Cancel`.
   - Failed: error message and `Retry`.
   - Ready: transport card + mixer card + export/remove actions.
3. **Transport card**: cream circular play/pause button (56 pt), elapsed and
   total time, and a slim seek bar (4 pt track, cream fill, 12 pt knob). Tap
   seeks; drag scrubs and seeks on release.
4. **Mixer card**: header `Mix` and right hint `M mute · S solo`. Six rows in
   display order Vocals, Drums, Bass, Guitar, Piano, Other. Each row:
   - 36 pt rounded icon badge with a drawn icon per track
   - track name (medium 14)
   - `M` and `S` circular toggles (36 pt, cream fill with navy text when on)
   - custom volume slider: 4 pt track, cream fill while audible, 14 pt round
     knob, drag or tap anywhere on the track
   A row whose effective gain is zero (muted, or another track is soloed) is
   drawn dimmed. Rows have hairline separators.
5. **Export**: full-width cream `Export mix` button with download icon.
   Disabled with a caption when all tracks are silent. While it runs it shows
   a spinner and `Exporting mix…`. Result line: check icon + `Saved to
   Downloads/Chording/<name>.wav` (Android) or the file path (desktop), or an
   error in danger colour. Caption: "Exports the current mix as a WAV file."
6. **Remove stems**: quiet text button. First tap asks inline "Remove the six
   stem files for this song?" with `Remove` (danger) and `Cancel`.

### Playback

- On the Stems tab, play/pause, seek and the clock use the existing `Player`,
  `StemPlayer` and clock code with the stem mixer. Trim is 0 (stems are
  already trimmed). Audio is 1x.
- Leaving the tab stops playback. The song page always plays the original.

### Export

- `effective_gains` decides what is audible. Zero-sum mixes are not exported.
- File name: song title with path/control characters replaced, plus
  ` - stems mix.wav`, capped at 80 title characters.
- Android: write a temp WAV under `<library>/exports/.export-<uuid>.wav`, then
  `StemExport.java` copies it to MediaStore Downloads under `Chording/`
  (`RELATIVE_PATH = Download/Chording`, `IS_PENDING` flow, no permissions on
  API 29+), then delete the temp file. Returns `Downloads/Chording/<name>`.
- Desktop: `mix_stems_to_wav` writes directly to `<library>/exports/<name>`.
- Runs in a background `Job::Export`; the page shows progress and the result.

### Icons

Add drawn 24-unit line icons in `theme.rs`: `Stems` (fan-out), `Vocals`
(mic), `Drums` (snare and sticks), `Bass` (eighth note), `Guitar` (body,
sound hole and neck), `Piano` (keys), `Other` (sparkle). Keep the existing
1.8 pt stroke.

## Verification

- Core test for stem duration from the WAV header.
- App tests: Stems-page state loading/persistence/removal for `stems_song`;
  export writes the expected mix on desktop; every screen and Stems state
  renders at phone size without panic; navigation switches tabs and stops
  playback.
- Headless preview screenshots (320 and 390 wide, plus wide) viewed and
  checked for alignment and spacing; fix before device build.
- Phone: install the signed APK, confirm the tab, picker, separation, mixer
  (mute/solo/volume/seek/play), persistence, export file in Downloads,
  share-free success message, remove stems, cancel, and 32-bit/missing-engine
  message code path where possible. Capture screenshots at 1080×2340.

## Review changes (after first build)

- Stem icons in the mixer and in the idle preview have no square background.
- Mute and solo use drawn icons (`Icon::Mute`, `Icon::Solo`). An off toggle
  shows the icon with a slash across it.
- No hint text: the mixer header has only "Mix"; the export card has no helper
  captions. Errors, results and the remove confirmation stay.
- Separation progress shows an ETA under the bar ("2 min left", "32 s left")
  from a smoothed total-time estimate, not elapsed time.
- The Stems page scroll area disables rubber-banding
  (`spacing.scroll.kinetic.rubber_band = false`), so a pull past the top or
  bottom does not move the page.
- The page has no title row at the top: no "Stems" label and no "6 tracks"
  counter. The bottom tab already names the page; the song card comes first.

## Review changes (separate entity)

- The `Songs` tab is renamed `Chords`. The History empty text points to
  `Chords`.
- Stems is a separate feature. It has its own song list (`stems_library/`),
  audio files and import (`stems_inbox/`). It does not use the Chords library.
  A song in one list does not appear in the other; a user can add the same file
  to both.
- On the first run after the split, chord songs that already have stems move
  into the Stems list and their stems folders follow their new ids.
- Stems import: device audio picker only. Empty state shows "No songs to split
  yet", the caption "Pick an audio file from this device." and an `Add song`
  button. The open picker list ends with an `Add song` row (cream circle with a
  plus icon). A picked file is selected when it lands in the Stems list.
- `ensure_stems_song` no longer looks at the song page selection.
