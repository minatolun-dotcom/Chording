//! The song view: key and tempo, the overlay play/pause on the waveform, and a
//! beat-synced timeline with the chords overlaid exactly where they enter. This
//! is the screen the original app opens a song into.

use chordai_core::analysis::ChordComplexity;
use chordai_core::dictionary;
use chordai_core::library::LibraryEntry;
use chordai_core::theory::{Analysis, ChordSegment, transpose_chord, transpose_key};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::app::ChordaiApp;
use crate::ui::theme::{self, Icon};

/// Width of one beat on screen. This is the zoom level of the whole timeline:
/// chords stay readable while the song scrolls at a steady musical pace.
const BEAT_WIDTH: f32 = 32.0;
const WAVE_HEIGHT: f32 = 92.0;
/// The row of beat cells under the waveform.
const BEAT_STRIP_HEIGHT: f32 = 26.0;
const RULER_HEIGHT: f32 = 14.0;
/// The timeline canvas: waveform, beat strip and time ruler, plus the 10 point
/// margin the card leaves around them.
const CANVAS_HEIGHT: f32 = WAVE_HEIGHT + 6.0 + BEAT_STRIP_HEIGHT + 6.0 + RULER_HEIGHT + 20.0;

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let Some(selected_id) = app.selected_id.clone() else {
        missing(ui, "No song is selected.", "Go back and choose a song.");
        return;
    };
    let Some(entry) = app
        .library
        .as_ref()
        .and_then(|library| library.entry(&selected_id))
        .cloned()
    else {
        missing(
            ui,
            "That song is gone.",
            "It was removed from the library. Pick another song.",
        );
        return;
    };

    ui.add_space(8.0);
    let Some(mut analysis) = app.analysis.take() else {
        analyse_state(app, ui, &entry);
        return;
    };

    meta_card(ui, &analysis);
    ui.add_space(8.0);
    let view_changed = transpose_capo_card(ui, &mut analysis);
    ui.add_space(8.0);
    detail_toggle(app, ui);
    ui.add_space(12.0);

    // While a chord is being corrected, the sheet takes the timeline's place.
    // The tap that opened it therefore reveals the sheet where the finger is,
    // instead of an editor below the fold or a floating window.
    let editing = app.editing_segment.is_some();
    let mut edit_request = None;
    if !editing {
        // Read whole-app helpers first: they borrow `app` as a whole, which
        // would conflict with the timeline's field-level mutable borrows below.
        let cursor = app.cursor_time;
        let pending = app.waveform_pending();
        let mut state = TimelineState {
            offset: &mut app.timeline_offset,
            follow: &mut app.follow_cursor,
            momentum: &mut app.timeline_momentum,
            playing: app.player.is_playing(),
        };
        let outcome = timeline(ui, &analysis, &app.waveform, cursor, pending, &mut state);
        match outcome {
            Some(TimelineOutcome::Seek(time)) => app.seek_playback(time),
            Some(TimelineOutcome::TogglePlay) => app.toggle_play(),
            Some(TimelineOutcome::Jog { time, rate }) => app.jog_playback(time, rate),
            Some(TimelineOutcome::JogEnd(time)) => app.end_jog(time),
            Some(TimelineOutcome::Scrub(time)) => app.scrub_to(time),
            Some(TimelineOutcome::EditChord(index)) => edit_request = Some(index),
            None => {}
        }
    }

    // The analysis lives in `app` for persistence, so put it back after the frame.
    app.analysis = Some(analysis);
    if view_changed {
        app.save_analysis();
    }
    if let Some(index) = edit_request {
        app.begin_chord_edit(index);
        ui.ctx().request_repaint();
    }
    chord_editor(app, ui);
    song_chords(app, ui);
}

fn missing(ui: &mut egui::Ui, title: &str, detail: &str) {
    ui.add_space(8.0);
    theme::title(ui, title);
    ui.add_space(2.0);
    theme::caption(ui, detail);
    ui.add_space(18.0);
    theme::card(ui, |ui| {
        crate::ui::chord_sketch(ui, 170.0);
    });
}

fn analyse_state(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry) {
    ui.add_space(4.0);
    theme::title(ui, "Not analysed yet");
    ui.add_space(2.0);
    theme::caption(
        ui,
        "Chords, key and tempo are worked out on this device. Nothing is uploaded.",
    );
    ui.add_space(18.0);

    theme::card(ui, |ui| {
        crate::ui::chord_sketch(ui, 176.0);
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(&entry.title)
                    .font(theme::semibold(17.0))
                    .color(theme::INK),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new("Ready to listen through the track once.")
                    .font(theme::regular(13.5))
                    .color(theme::MUTED),
            );
        });
        ui.add_space(16.0);
        if app.is_busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Analysing…")
                        .font(theme::regular(13.5))
                        .color(theme::MUTED),
                );
            });
        } else if theme::primary_button(ui, "Analyse this song", ui.available_width()).clicked() {
            app.reanalyse();
        }
    });

    ui.add_space(14.0);
    theme::card(ui, |ui| {
        theme::section(ui, "What you will get");
        ui.add_space(8.0);
        bullet(ui, "A chord timeline you can scrub");
        bullet(ui, "The key and the tempo");
        bullet(ui, "Playable diagrams for every chord in the song");
    });
}

fn bullet(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        theme::draw_icon(ui.painter(), Icon::Check, rect, theme::CREAM);
        ui.label(
            RichText::new(text)
                .font(theme::regular(13.5))
                .color(theme::INK),
        );
    });
}

/// Key, tempo and length, in one quiet strip under the app bar.
fn meta_card(ui: &mut egui::Ui, analysis: &Analysis) {
    theme::inset(ui, |ui| {
        ui.horizontal(|ui| {
            let key = analysis
                .key
                .as_deref()
                .map(|key| transpose_key(key, analysis.transpose))
                .map(|key| key_label(&key))
                .unwrap_or_else(|| "No key".to_string());
            theme::key_badge(ui, &key);
            ui.add_space(6.0);
            theme::label_value(
                ui,
                "TEMPO",
                analysis
                    .bpm
                    .map(|bpm| format!("{bpm:.0} BPM"))
                    .unwrap_or_else(|| "—".to_string()),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(62.0, 34.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new("LENGTH")
                                .font(theme::medium(11.5))
                                .color(theme::MUTED),
                        );
                        ui.label(
                            RichText::new(theme::format_time(analysis.duration))
                                .font(theme::medium(15.0))
                                .color(theme::INK),
                        );
                    },
                );
            });
        });
    });
}

fn key_label(key: &str) -> String {
    match key.strip_suffix('m') {
        Some(root) => format!("{root} minor"),
        None => format!("{key} major"),
    }
}

/// Semitones applied to displayed chord labels. Transpose moves the song;
/// the capo then moves the shapes back down, so the shapes sound in the
/// transposed key. The detector and the stored chords are never touched.
fn display_shift(analysis: &Analysis) -> i32 {
    analysis.transpose - i32::from(analysis.capo)
}

fn shown_chord(analysis: &Analysis, chord: &str) -> String {
    transpose_chord(chord, display_shift(analysis))
}

/// Transpose and capo, grouped where the user reads the key.
fn transpose_capo_card(ui: &mut egui::Ui, analysis: &mut Analysis) -> bool {
    let mut changed = false;
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Transpose & capo");
            if analysis.transpose != 0 || analysis.capo != 0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if theme::quiet_button(ui, "Reset", theme::CREAM).clicked() {
                        analysis.transpose = 0;
                        analysis.capo = 0;
                        changed = true;
                    }
                });
            }
        });
        ui.add_space(2.0);
        let transpose = signed(analysis.transpose);
        if let Some(delta) = stepper(
            ui,
            "Transpose",
            &transpose,
            analysis.transpose > -11,
            analysis.transpose < 11,
        ) {
            analysis.transpose = (analysis.transpose + delta).clamp(-11, 11);
            changed = true;
        }
        let capo = if analysis.capo == 0 {
            "Off".to_string()
        } else {
            analysis.capo.to_string()
        };
        if let Some(delta) = stepper(ui, "Capo", &capo, analysis.capo > 0, analysis.capo < 11) {
            analysis.capo = (i32::from(analysis.capo) + delta).clamp(0, 11) as u8;
            changed = true;
        }

        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let sounding = analysis
                .key
                .as_deref()
                .map(|key| transpose_key(key, analysis.transpose))
                .map(|key| key_label(&key));
            let text = if analysis.capo > 0 {
                match &sounding {
                    Some(key) => format!(
                        "Capo {}: play the shapes shown; they sound in {key}.",
                        analysis.capo
                    ),
                    None => format!("Capo {}: play the shapes shown.", analysis.capo),
                }
            } else if analysis.transpose != 0 {
                format!(
                    "Chords and diagrams are {} semitone{} {}; the audio is unchanged.",
                    analysis.transpose.abs(),
                    if analysis.transpose.abs() == 1 {
                        ""
                    } else {
                        "s"
                    },
                    if analysis.transpose > 0 { "up" } else { "down" }
                )
            } else {
                "Chords and diagrams follow the detected key.".to_string()
            };
            theme::caption(ui, text);
        });
    });
    changed
}

fn signed(value: i32) -> String {
    if value == 0 {
        "0".to_string()
    } else {
        format!("{value:+}")
    }
}

/// One labelled minus/value/plus row. Returns the requested change.
fn stepper(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    can_decrease: bool,
    can_increase: bool,
) -> Option<i32> {
    let mut delta = None;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(label)
                .font(theme::medium(14.0))
                .color(theme::INK),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            if theme::chip(ui, "+", false).clicked() && can_increase {
                delta = Some(1);
            }
            let _ = theme::chip(ui, value, true);
            if theme::chip(ui, "−", false).clicked() && can_decrease {
                delta = Some(-1);
            }
        });
    });
    delta
}

/// The correction sheet for one detected chord. It edits the sounding label;
/// transpose and capo remain a display choice.
fn chord_editor(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let Some(index) = app.editing_segment else {
        return;
    };
    let Some(analysis) = app.analysis.clone() else {
        app.editing_segment = None;
        return;
    };
    let Some(segment) = analysis.segments.get(index) else {
        app.editing_segment = None;
        return;
    };
    let chord = segment.chord.clone();
    let (start, end) = (segment.start, segment.end);
    let shown = shown_chord(&analysis, &chord);
    let detected = if shown == chord {
        format!("detected {chord}")
    } else {
        format!("detected {chord}, shown as {shown}")
    };

    let mut apply = false;
    let mut cancel = false;
    theme::card(ui, |ui| {
        theme::section(ui, "Correct this chord");
        ui.add_space(2.0);
        theme::caption(
            ui,
            format!(
                "{}–{} · {}",
                theme::format_time(start),
                theme::format_time(end),
                detected
            ),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let width = (ui.available_width() - 92.0).max(110.0);
            let field = theme::text_field(ui, &mut app.edit_text, "Chord name", width);
            if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                apply = true;
            }
            if theme::primary_button(ui, "Save", 84.0).clicked() {
                apply = true;
            }
        });
        if let Some(error) = &app.edit_error {
            ui.add_space(6.0);
            ui.label(
                RichText::new(error)
                    .font(theme::regular(12.5))
                    .color(egui::Color32::from_rgb(232, 156, 146)),
            );
        }
        ui.add_space(6.0);
        theme::caption(
            ui,
            "Type a dictionary name such as D, Bm7 or C/E. This edits the sounding chord; with a capo, type the chord you hear.",
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            theme::caption(ui, "Saved with the song.");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::quiet_button(ui, "Cancel", theme::MUTED).clicked() {
                    cancel = true;
                }
            });
        });
    });

    if cancel {
        app.editing_segment = None;
        app.edit_error = None;
    } else if apply {
        let text = app.edit_text.clone();
        app.apply_chord_edit(index, &text);
    }
}

/// One large diagram for the chord being studied, plus every chord in the
/// song. Both follow transpose and capo without touching the analysis.
fn song_chords(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let Some(analysis) = app.analysis.clone() else {
        return;
    };
    if analysis.segments.is_empty() {
        return;
    }
    let mut chords: Vec<(String, String)> = Vec::new();
    for segment in &analysis.segments {
        let shown = shown_chord(&analysis, &segment.chord);
        if !chords.iter().any(|(_, label)| *label == shown) {
            chords.push((segment.chord.clone(), shown));
        }
    }
    if chords.is_empty() {
        return;
    }
    let selected = app
        .song_chord
        .clone()
        .filter(|chord| chords.iter().any(|(original, _)| original == chord))
        .or_else(|| {
            current_segment(&analysis, app.cursor_time.unwrap_or(0.0))
                .map(|segment| segment.chord.clone())
        })
        .unwrap_or_else(|| chords[0].0.clone());
    let shown = shown_chord(&analysis, &selected);
    let sounding = transpose_chord(&selected, analysis.transpose);
    let instrument = app.instrument.clone();
    let fingering = dictionary::fingering(&shown, &instrument);
    let open_notes = theme::tuning_notes(&instrument);
    let notes = dictionary::chords()
        .iter()
        .find(|chord| chord.name == shown)
        .map(|chord| chord.notes.join("  "))
        .unwrap_or_default();
    let mut chosen: Option<String> = None;
    let mut undo = false;

    ui.add_space(10.0);
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Chords in this song");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !app.undo_chords.is_empty() && theme::chip(ui, "Undo fix", false).clicked() {
                    undo = true;
                }
                theme::caption(ui, format!("{} chords", chords.len()));
            });
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&shown)
                    .font(theme::light(36.0))
                    .color(theme::CREAM),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                theme::caption(ui, instrument_label(&instrument));
            });
        });
        let detail = if analysis.capo > 0 {
            format!(
                "Capo {} · shape {} sounds {}{}",
                analysis.capo,
                shown,
                sounding,
                if notes.is_empty() {
                    String::new()
                } else {
                    format!(" · {notes}")
                }
            )
        } else if notes.is_empty() {
            instrument_label(&instrument)
        } else {
            format!("{notes}  ·  {}", instrument_label(&instrument))
        };
        theme::caption(ui, detail);
        ui.add_space(8.0);
        theme::fretboard(
            ui,
            Vec2::new(ui.available_width(), 148.0),
            fingering.as_ref(),
            &open_notes,
        );
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            for (original, label) in chords.iter().take(24) {
                if theme::chip(ui, label, label == &shown).clicked() {
                    chosen = Some(original.clone());
                }
            }
        });
        if fingering.is_none() {
            ui.add_space(4.0);
            theme::caption(
                ui,
                format!(
                    "No generated {shown} shape on the {}.",
                    instrument_label(&instrument)
                ),
            );
        }
    });

    if undo {
        app.undo_chord_edit();
    } else if let Some(original) = chosen {
        app.song_chord = Some(original);
    }
}

fn instrument_label(instrument: &str) -> String {
    let mut chars = instrument.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => instrument.to_string(),
    }
}

/// The Basic / Precise switch belongs next to the chords it changes, so it is
/// shown on the song screen as well as in About. Switching re-analyses the song.
fn detail_toggle(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        theme::caption(ui, "Chord detail");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let selected = usize::from(app.complexity == ChordComplexity::Precise);
            if let Some(index) =
                theme::switch(ui, "song_detail", ["Basic", "Precise"], selected, 152.0)
            {
                app.set_complexity(if index == 0 {
                    ChordComplexity::Basic
                } else {
                    ChordComplexity::Precise
                });
            }
        });
    });
}

/// Mutable timeline state, grouped so the draw helper stays readable.
struct TimelineState<'a> {
    /// Leftmost visible second of the timeline, kept across frames.
    offset: &'a mut Option<f32>,
    follow: &'a mut bool,
    /// Glide left after the finger lifts, in song seconds per second.
    momentum: &'a mut f32,
    playing: bool,
}

/// What the timeline asked the app to do after this frame's input.
enum TimelineOutcome {
    /// Commit the seek: move the playhead and seek the audio to this time.
    Seek(f32),
    /// Open the chord editor for one detected segment.
    EditChord(usize),
    /// Toggle playback from the transport button under the canvas.
    TogglePlay,
    /// A drag while the song plays: move the playhead to `time` and let the
    /// audio follow the swipe `rate` (song seconds per wall second).
    Jog { time: f32, rate: f32 },
    /// The jogging finger lifted: settle the audio at `time` at normal speed.
    JogEnd(f32),
    /// The timeline scrolled while paused: move the cursor under the needle
    /// without touching playback.
    Scrub(f32),
}

/// The song timeline: chord pills, a drawn waveform, one box per beat labelled
/// with its chord, and a time ruler. Every layer shares the same camera offset,
/// so the whole picture moves together with the playhead.
fn timeline(
    ui: &mut egui::Ui,
    analysis: &Analysis,
    waveform: &[f32],
    cursor: Option<f32>,
    waveform_pending: bool,
    state: &mut TimelineState<'_>,
) -> Option<TimelineOutcome> {
    let mut outcome: Option<TimelineOutcome> = None;
    let beat_period = analysis
        .bpm
        .filter(|bpm| *bpm > 0.0)
        .map(|bpm| 60.0 / bpm)
        .unwrap_or(1.0);
    let px_per_sec = BEAT_WIDTH / beat_period;
    let duration = analysis.duration.max(1.0);

    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Timeline");
            if analysis.bpm.is_none() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::caption(ui, "No tempo detected");
                });
            }
        });
        ui.add_space(8.0);

        let width = ui.available_width().max(120.0);
        let (canvas, response) =
            ui.allocate_exact_size(Vec2::new(width, CANVAS_HEIGHT), Sense::click_and_drag());
        let pointer_icon = if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        };
        let response = response.on_hover_cursor(pointer_icon);

        // The needle is fixed at the centre of the canvas; the song scrolls
        // underneath it. The camera is therefore derived from the cursor, and
        // the offset is allowed to go negative so the first seconds still sit
        // under the needle instead of the playhead sitting on the left edge.
        let inner = canvas.shrink(10.0);
        let wave = Rect::from_min_size(inner.min, Vec2::new(inner.width(), WAVE_HEIGHT));
        let strip = Rect::from_min_size(
            Pos2::new(inner.left(), wave.bottom() + 6.0),
            Vec2::new(inner.width(), BEAT_STRIP_HEIGHT),
        );
        let ruler = Rect::from_min_size(
            Pos2::new(inner.left(), strip.bottom() + 6.0),
            Vec2::new(inner.width(), RULER_HEIGHT),
        );
        let span = canvas.width() / px_per_sec;
        let half = span * 0.5;
        let min_offset = -half;
        let max_offset = (duration - half).max(min_offset);
        let mut cursor_time = cursor.unwrap_or(0.0).clamp(0.0, duration);
        let first_frame = state.offset.is_none();
        let target = (cursor_time - half).clamp(min_offset, max_offset);
        let mut offset = state.offset.unwrap_or(target);
        if response.dragged() {
            // The waveform is the transport surface: the song moves with the
            // finger and the needle stays put. While playing, the audio follows
            // the swipe rate instead of stopping, so a fast swipe plays fast.
            let (delta, dt) = ui
                .ctx()
                .input(|input| (input.pointer.delta().x, input.stable_dt.max(1.0e-3)));
            let shift = -delta / px_per_sec;
            cursor_time = (cursor_time + shift).clamp(0.0, duration);
            offset = (cursor_time - half).clamp(min_offset, max_offset);
            *state.follow = false;
            if state.playing {
                *state.momentum = 0.0;
                outcome = Some(TimelineOutcome::Jog {
                    time: cursor_time,
                    rate: shift / dt,
                });
            } else {
                // Paused: scrolling scrubs, and the flick glides on after the
                // finger lifts so the timeline still feels native.
                *state.momentum = (shift / dt).clamp(-span * 3.0, span * 3.0);
                outcome = Some(TimelineOutcome::Scrub(cursor_time));
            }
            ui.ctx().request_repaint();
        } else if response.drag_stopped() {
            if state.playing {
                *state.momentum = 0.0;
                outcome = Some(TimelineOutcome::JogEnd(cursor_time));
            } else {
                outcome = Some(TimelineOutcome::Scrub(cursor_time));
            }
        } else if *state.momentum != 0.0 {
            let dt = ui.ctx().input(|input| input.stable_dt.min(0.1));
            let next = (offset + *state.momentum * dt).clamp(min_offset, max_offset);
            if next == offset {
                *state.momentum = 0.0;
            } else {
                offset = next;
                cursor_time = (offset + half).clamp(0.0, duration);
                outcome = Some(TimelineOutcome::Scrub(cursor_time));
                *state.momentum *= (-dt * 5.0).exp();
                if (*state.momentum).abs() < 0.02 {
                    *state.momentum = 0.0;
                }
            }
            ui.ctx().request_repaint();
        } else if *state.follow && !first_frame {
            let dt = ui.ctx().input(|input| input.stable_dt).min(0.1);
            offset += (target - offset) * (1.0 - (-dt * 14.0).exp());
            if (offset - target).abs() > 0.001 {
                ui.ctx().request_repaint();
            }
        }
        offset = offset.clamp(min_offset, max_offset);
        *state.offset = Some(offset);

        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, CornerRadius::same(16), theme::BG_DEEP);

        let x_of = |time: f32| inner.left() + (time - offset) * px_per_sec;

        // Waveform well: a slightly lighter inset with the beat grid behind it.
        painter.rect_filled(wave, CornerRadius::same(10), theme::BG);
        // Keep the detected downbeat as given: wrapping it into one beat would
        // keep the lines in place but shift which one is drawn as a bar.
        let phase = analysis.beat_phase.unwrap_or(0.0);
        // The beat under the playhead and how far into it the audio clock is.
        // Driving this from the cursor rather than wall time keeps the highlight
        // on the beat the ear hears, including while scrubbing or jogging.
        let active_beat = cursor.and_then(|time| {
            if analysis.bpm.is_none() {
                return None;
            }
            let beats = (time - phase) / beat_period;
            let index = beats.floor() as i64;
            (index >= 0).then(|| (index, beats - index as f32))
        });
        if analysis.bpm.is_some() {
            let first = ((offset - phase) / beat_period).floor() as i64 - 1;
            for index in first..first + 512 {
                let time = phase + index as f32 * beat_period;
                if time > offset + span {
                    break;
                }
                if time < 0.0 {
                    continue;
                }
                let x = x_of(time);
                if x < wave.left() - 1.0 || x > wave.right() + 1.0 {
                    continue;
                }
                let bar = index.rem_euclid(4) == 0;
                painter.line_segment(
                    [Pos2::new(x, wave.top()), Pos2::new(x, wave.bottom())],
                    Stroke::new(
                        1.0,
                        theme::CREAM.gamma_multiply(if bar { 0.16 } else { 0.07 }),
                    ),
                );
            }
        }
        painter.line_segment(
            [
                Pos2::new(wave.left(), wave.center().y),
                Pos2::new(wave.right(), wave.center().y),
            ],
            Stroke::new(1.0, theme::CREAM.gamma_multiply(0.10)),
        );

        // The song only exists between zero and its duration; with the
        // needle centred, the empty lead-in and tail are simply left blank.
        let song_left = x_of(0.0).max(wave.left());
        let song_right = x_of(duration).min(wave.right());
        let song_area = Rect::from_min_max(
            Pos2::new(song_left, wave.top()),
            Pos2::new(song_right, wave.bottom()),
        );
        if waveform.is_empty() {
            painter.text(
                wave.center(),
                Align2::CENTER_CENTER,
                if waveform_pending {
                    "Loading waveform…"
                } else {
                    "Waveform unavailable"
                },
                theme::regular(12.0),
                theme::MUTED,
            );
        } else if song_area.width() > 1.0 {
            let painter = painter.with_clip_rect(song_area);
            paint_wave(
                &painter,
                wave,
                waveform,
                duration,
                offset,
                px_per_sec,
                WaveStyle {
                    fill: alpha(theme::CREAM, 62),
                    line: theme::CREAM.gamma_multiply(0.55),
                    width: 1.0,
                },
            );
            // The part already played is drawn again, brighter and clipped at
            // the playhead, so progress reads at a glance.
            let playhead_x = x_of(cursor_time).clamp(wave.left(), wave.right());
            let played = Rect::from_min_max(wave.min, Pos2::new(playhead_x, wave.bottom()));
            if played.width() > 1.0 {
                paint_wave(
                    &painter.with_clip_rect(played.intersect(song_area)),
                    wave,
                    waveform,
                    duration,
                    offset,
                    px_per_sec,
                    WaveStyle {
                        fill: alpha(theme::CREAM, 205),
                        line: theme::CREAM,
                        width: 1.2,
                    },
                );
            }
        }

        // Time ruler.
        let step = tick_step(px_per_sec);
        let mut tick = (offset / step).floor() * step;
        while tick <= offset + span + step {
            if tick >= 0.0 && tick <= duration {
                let x = x_of(tick);
                if x >= ruler.left() - 1.0 && x <= ruler.right() + 1.0 {
                    painter.line_segment(
                        [Pos2::new(x, ruler.top()), Pos2::new(x, ruler.top() + 3.0)],
                        Stroke::new(1.0, theme::MUTED.gamma_multiply(0.55)),
                    );
                    painter.text(
                        Pos2::new(x, ruler.center().y + 2.0),
                        Align2::CENTER_CENTER,
                        theme::format_time(tick),
                        theme::regular(10.0),
                        theme::MUTED,
                    );
                }
            }
            tick += step;
        }

        // Beat strip: one cell per beat, labelled with the chord that sounds in
        // it, so the harmonic rhythm is visible at a glance.
        painter.rect_filled(strip, CornerRadius::same(8), theme::BG);
        if analysis.bpm.is_some() {
            let first = ((offset - phase) / beat_period).floor() as i64 - 1;
            for index in first..first + 512 {
                let time = phase + index as f32 * beat_period;
                let end = time + beat_period;
                if time > offset + span {
                    break;
                }
                // Beats before the song starts and after it ends are not part
                // of the track; leave them out instead of drawing empty cells.
                if end < offset || end <= 0.0 || time >= duration {
                    continue;
                }
                let left = x_of(time).max(strip.left() + 1.0);
                let right = x_of(end).min(strip.right() - 1.0);
                if right - left < 2.0 {
                    continue;
                }
                let bar = index.rem_euclid(4) == 0;
                let cell = Rect::from_min_max(
                    Pos2::new(left + 0.5, strip.top() + 2.0),
                    Pos2::new(right - 0.5, strip.bottom() - 2.0),
                );
                painter.rect_filled(
                    cell,
                    CornerRadius::same(4),
                    theme::CREAM.gamma_multiply(if bar { 0.12 } else { 0.05 }),
                );
                // The beat being heard is lit from the audio clock. Its weight
                // crosses over to the neighbouring cell at the boundary, so the
                // highlight arrives with the beat instead of jumping frames.
                let weight = active_beat.map_or(0.0, |(active, progress)| {
                    beat_highlight(index, active, progress)
                });
                if weight > 0.0 {
                    painter.rect_filled(
                        cell,
                        CornerRadius::same(4),
                        theme::CREAM.gamma_multiply(0.28 * weight),
                    );
                }
                let active_here =
                    weight > 0.0 && active_beat.is_some_and(|(active, _)| index == active);
                if cell.width() < 26.0 {
                    continue;
                }
                let Some(chord_index) = segment_index_at(analysis, time + beat_period * 0.5) else {
                    continue;
                };
                // Name a chord once, where it enters. Repeats stay blank so the
                // eye only has to read the changes, not every beat of a held
                // chord. The first cell of a scrolled-in chord is also blank;
                // its name is on the pill above the waveform. The active beat
                // always shows its chord, so a held chord still reads while it
                // is the one sounding.
                let chord = &analysis.segments[chord_index];
                let starts_here = chord.start >= time - 0.01 && chord.start < end;
                if !starts_here && !active_here {
                    continue;
                }
                let label = shown_chord(analysis, &chord.chord);
                painter.text(
                    cell.center(),
                    Align2::CENTER_CENTER,
                    &label,
                    theme::medium(10.5),
                    if active_here {
                        theme::INK
                    } else {
                        theme::INK.gamma_multiply(if bar { 1.0 } else { 0.72 })
                    },
                );
            }
        }

        // Playhead, drawn last so it sits above the waveform. It stays in the
        // middle of the canvas and the song moves under it.
        let playhead_x = x_of(cursor_time).clamp(wave.left(), wave.right());
        painter.line_segment(
            [
                Pos2::new(playhead_x, wave.top() - 2.0),
                Pos2::new(playhead_x, strip.bottom() + 2.0),
            ],
            Stroke::new(1.6, theme::CREAM),
        );
        painter.circle_filled(Pos2::new(playhead_x, wave.top() - 2.0), 3.0, theme::CREAM);

        // A tap on a beat opens that chord for correction; a tap on the ruler
        // seeks. Taps elsewhere do nothing, so scrolling never jumps the song
        // by accident.
        if response.clicked()
            && let Some(position) = response.interact_pointer_pos()
        {
            let time = offset + (position.x - inner.left()) / px_per_sec;
            if strip.contains(position)
                && let Some(index) = segment_index_at(analysis, time.clamp(0.0, duration))
            {
                outcome = Some(TimelineOutcome::EditChord(index));
            } else if ruler.contains(position) {
                outcome = Some(TimelineOutcome::Seek(time.clamp(0.0, duration)));
            }
        }

        // Transport under the canvas: the button sits on the left where it
        // reads as the start of the row, never on top of the waveform.
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let id = ui.scope_id().with("transport_play");
            let (rect, response) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::click());
            let pressed = ui.ctx().animate_bool_with_time_and_easing(
                id,
                response.is_pointer_button_down_on(),
                0.16,
                egui::emath::easing::cubic_out,
            );
            let hovered = ui.ctx().animate_bool_with_time_and_easing(
                id.with("hover"),
                response.hovered(),
                0.12,
                egui::emath::easing::cubic_out,
            );
            let scale = 1.0 - 0.05 * pressed + 0.04 * hovered * (1.0 - pressed);
            let center = rect.center();
            ui.painter()
                .circle_filled(center, rect.width() * 0.5 * scale, theme::CREAM);
            theme::draw_icon(
                ui.painter(),
                if state.playing {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                Rect::from_center_size(center, Vec2::splat(21.0 * scale)),
                theme::NAVY,
            );
            if response.clicked() {
                outcome = Some(TimelineOutcome::TogglePlay);
            }

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(
                    RichText::new(theme::format_time(cursor_time))
                        .font(theme::semibold(19.0))
                        .color(theme::INK),
                );
                ui.label(
                    RichText::new(format!("of {}", theme::format_time(duration)))
                        .font(theme::regular(11.5))
                        .color(theme::MUTED),
                );
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(112.0, 40.0), Sense::hover());
                let Some(segment) = current_segment(analysis, cursor_time) else {
                    return;
                };
                ui.painter().text(
                    Pos2::new(rect.right(), rect.top() + 2.0),
                    Align2::RIGHT_TOP,
                    "NOW PLAYING",
                    theme::medium(9.5),
                    theme::MUTED,
                );
                let label = shown_chord(analysis, &segment.chord);
                ui.painter().text(
                    Pos2::new(rect.right(), rect.bottom()),
                    Align2::RIGHT_BOTTOM,
                    &label,
                    theme::semibold(18.0),
                    theme::CREAM,
                );
            });
        });

        ui.add_space(2.0);
        theme::caption(
            ui,
            "Drag the waveform to move the song under the playhead. Tap a beat to correct its chord, or the ruler to jump.",
        );
    });
    outcome
}

/// Amplitude at `time`, interpolated between the stored waveform buckets.
fn wave_at(waveform: &[f32], duration: f32, time: f32) -> f32 {
    if waveform.is_empty() || duration <= 0.0 {
        return 0.0;
    }
    let position =
        (time / duration * waveform.len() as f32).clamp(0.0, waveform.len() as f32 - 1.0);
    let index = position.floor() as usize;
    let next = (index + 1).min(waveform.len() - 1);
    let mix = position - index as f32;
    (waveform[index] * (1.0 - mix) + waveform[next] * mix).clamp(0.0, 1.0)
}

/// Colours for one pass of the waveform envelope.
struct WaveStyle {
    fill: egui::Color32,
    line: egui::Color32,
    width: f32,
}

/// A mirrored waveform: a soft gradient envelope with traced top and bottom
/// edges, so it reads like a player rather than a chart.
fn paint_wave(
    painter: &egui::Painter,
    band: Rect,
    waveform: &[f32],
    duration: f32,
    offset: f32,
    px_per_sec: f32,
    style: WaveStyle,
) {
    let columns = (band.width() / 2.0).ceil().max(8.0) as usize;
    let raw: Vec<f32> = (0..=columns)
        .map(|column| {
            let x = band.left() + column as f32 * band.width() / columns as f32;
            let time = offset + (x - band.left()) / px_per_sec;
            wave_at(waveform, duration, time).powf(0.72)
        })
        .collect();
    let middle = band.center().y;
    let half = band.height() * 0.44;
    // A three-tap pass turns noisy peak buckets into a readable contour.
    let amplitudes: Vec<f32> = (0..=columns)
        .map(|column| {
            (raw[column.saturating_sub(1)] * 0.25
                + raw[column] * 0.5
                + raw[(column + 1).min(columns)] * 0.25)
                * half
        })
        .collect();
    let x_at = |column: usize| band.left() + column as f32 * band.width() / columns as f32;

    // Fill fades from the centre line out to each peak.
    let tip = alpha(style.fill, style.fill.a() / 6);
    let mut mesh = egui::Mesh::default();
    for column in 0..columns {
        let (x0, x1) = (x_at(column), x_at(column + 1));
        let (a0, a1) = (amplitudes[column], amplitudes[column + 1]);
        fill_quad(
            &mut mesh,
            [
                Pos2::new(x0, middle - a0),
                Pos2::new(x1, middle - a1),
                Pos2::new(x1, middle),
                Pos2::new(x0, middle),
            ],
            [tip, tip, style.fill, style.fill],
        );
        fill_quad(
            &mut mesh,
            [
                Pos2::new(x0, middle),
                Pos2::new(x1, middle),
                Pos2::new(x1, middle + a1),
                Pos2::new(x0, middle + a0),
            ],
            [style.fill, style.fill, tip, tip],
        );
    }
    painter.add(egui::Shape::mesh(mesh));

    let top: Vec<Pos2> = (0..=columns)
        .map(|column| Pos2::new(x_at(column), middle - amplitudes[column]))
        .collect();
    let bottom: Vec<Pos2> = (0..=columns)
        .map(|column| Pos2::new(x_at(column), middle + amplitudes[column]))
        .collect();
    painter.add(egui::Shape::line(top, Stroke::new(style.width, style.line)));
    painter.add(egui::Shape::line(
        bottom,
        Stroke::new(style.width, style.line),
    ));
}

/// Add one two-triangle quad with a colour per corner.
fn fill_quad(mesh: &mut egui::Mesh, points: [Pos2; 4], colors: [egui::Color32; 4]) {
    let base = mesh.vertices.len() as u32;
    for (position, color) in points.into_iter().zip(colors) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos: position,
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

/// Highlight weight for one beat cell. The active cell eases in over the first
/// and out over the last twelfth of the beat, handing over to its neighbour, so
/// a beat boundary changes the lit cell without a frame-to-frame pop.
fn beat_highlight(index: i64, active: i64, progress: f32) -> f32 {
    const HANDOVER: f32 = 0.12;
    if index == active {
        smoothstep(0.0, HANDOVER, progress) * (1.0 - smoothstep(1.0 - HANDOVER, 1.0, progress))
    } else if index == active - 1 {
        1.0 - smoothstep(0.0, HANDOVER, progress)
    } else if index == active + 1 {
        smoothstep(1.0 - HANDOVER, 1.0, progress)
    } else {
        0.0
    }
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn alpha(color: egui::Color32, alpha: u8) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Spacing between time labels, in seconds, at least `56` points apart.
fn tick_step(px_per_sec: f32) -> f32 {
    let mut step = 1.0;
    while step * px_per_sec < 56.0 {
        step *= 2.0;
    }
    step
}

/// Index of the chord sounding at `time`, holding the last chord through the
/// trailing silence.
fn segment_index_at(analysis: &Analysis, time: f32) -> Option<usize> {
    analysis
        .segments
        .iter()
        .position(|segment| time >= segment.start && time < segment.end)
        .or_else(|| {
            analysis
                .segments
                .last()
                .is_some_and(|segment| time >= segment.end)
                .then_some(analysis.segments.len() - 1)
        })
}

#[allow(dead_code)]
fn current_segment(analysis: &Analysis, time: f32) -> Option<&ChordSegment> {
    segment_index_at(analysis, time).and_then(|index| analysis.segments.get(index))
}

#[cfg(test)]
mod tests {
    use chordai_core::theory::ChordSegment;

    use super::*;

    #[test]
    fn trailing_silence_keeps_the_last_chord() {
        let analysis = Analysis {
            segments: vec![
                ChordSegment {
                    start: 0.0,
                    end: 10.0,
                    chord: "C".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 10.0,
                    end: 20.0,
                    chord: "G".into(),
                    confidence: 0.8,
                },
            ],
            duration: 60.0,
            ..Default::default()
        };

        assert_eq!(
            current_segment(&analysis, 40.0).map(|segment| segment.chord.as_str()),
            Some("G")
        );
    }

    #[test]
    fn transpose_moves_the_song_and_the_capo_moves_the_shapes_back() {
        let mut analysis = Analysis {
            segments: Vec::new(),
            transpose: 2,
            capo: 0,
            ..Default::default()
        };
        assert_eq!(shown_chord(&analysis, "C"), "D");
        assert_eq!(shown_chord(&analysis, "Am7"), "Bm7");

        // A capo two frets up makes the sounding D a C shape again.
        analysis.capo = 2;
        assert_eq!(shown_chord(&analysis, "C"), "C");
        assert_eq!(shown_chord(&analysis, "G"), "G");

        // Transposing a song with a capo keeps the shape interval: the shapes
        // move with the transpose, then back down with the capo.
        analysis.transpose = 5;
        assert_eq!(shown_chord(&analysis, "C"), "D#");
    }

    #[test]
    fn beat_highlight_hands_over_without_a_jump() {
        // At the beat boundary the previous cell still carries the highlight
        // and the new one starts from nothing.
        assert_eq!(beat_highlight(7, 8, 0.0), 1.0);
        assert_eq!(beat_highlight(8, 8, 0.0), 0.0);
        // Mid-beat the active cell is at full weight and its neighbours are out.
        assert_eq!(beat_highlight(8, 8, 0.5), 1.0);
        assert_eq!(beat_highlight(7, 8, 0.5), 0.0);
        assert_eq!(beat_highlight(9, 8, 0.5), 0.0);
        // The handover is symmetric: half way through it both cells are lit
        // equally, and just before the next boundary the next cell takes over.
        assert!((beat_highlight(8, 8, 0.06) - 0.5).abs() < 1.0e-6);
        assert!((beat_highlight(7, 8, 0.06) - 0.5).abs() < 1.0e-6);
        assert_eq!(beat_highlight(8, 8, 1.0), 0.0);
        assert_eq!(beat_highlight(9, 8, 1.0), 1.0);
    }
}
