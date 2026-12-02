//! The song view: key and tempo, the overlay play/pause on the waveform, and a
//! beat-synced timeline with the chords overlaid exactly where they enter. This
//! is the screen the original app opens a song into.

use chordai_core::analysis::ChordComplexity;
use chordai_core::library::LibraryEntry;
use chordai_core::theory::{Analysis, ChordSegment};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::app::ChordaiApp;
use crate::ui::theme::{self, Icon};

/// Width of one beat on screen. This is the zoom level of the whole timeline:
/// chords stay readable while the song scrolls at a steady musical pace.
const BEAT_WIDTH: f32 = 32.0;
/// The timeline canvas: chord pills, waveform, beat boxes and time ruler.
const CANVAS_HEIGHT: f32 = 196.0;
/// Where the playhead sits across the canvas while it follows the song.
const PLAYHEAD_ANCHOR: f32 = 0.36;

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
    let Some(analysis) = app.analysis.take() else {
        analyse_state(app, ui, &entry);
        return;
    };

    meta_card(ui, &analysis);
    ui.add_space(8.0);
    detail_toggle(app, ui);
    ui.add_space(12.0);

    // Read whole-app helpers first: they borrow `app` as a whole, which would
    // conflict with the timeline's field-level mutable borrows below.
    let cursor = app.cursor_time;
    let pending = app.waveform_pending();
    let mut state = TimelineState {
        snap: &mut app.snap_to_beat,
        offset: &mut app.timeline_offset,
        follow: &mut app.follow_cursor,
        momentum: &mut app.timeline_momentum,
        playing: app.player.is_playing(),
    };
    let outcome = timeline(ui, &analysis, &app.waveform, cursor, pending, &mut state);
    match outcome {
        Some(TimelineOutcome::Seek(time)) => app.seek_playback(time),
        Some(TimelineOutcome::TogglePlay) => app.toggle_play(),
        None => {}
    }

    // The analysis lives in `app` for persistence, so put it back after the frame.
    app.analysis = Some(analysis);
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
                .map(key_label)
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

/// Snap a time to the detected beat grid, if one is available.
fn snap_time(time: f32, analysis: &Analysis) -> f32 {
    let Some(bpm) = analysis.bpm else {
        return time;
    };
    let period = 60.0 / bpm;
    let phase = analysis.beat_phase.unwrap_or(0.0).rem_euclid(period);
    (phase + ((time - phase) / period).round() * period).max(0.0)
}

/// Mutable timeline state, grouped so the draw helper stays readable.
struct TimelineState<'a> {
    snap: &'a mut bool,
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
    /// Toggle playback from the transport button under the canvas.
    TogglePlay,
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
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if analysis.bpm.is_some() {
                    let label = if *state.snap {
                        "Snap: beat"
                    } else {
                        "Snap: off"
                    };
                    if theme::quiet_button(ui, label, theme::CREAM).clicked() {
                        *state.snap = !*state.snap;
                    }
                } else {
                    theme::caption(ui, "No tempo detected");
                }
            });
        });
        ui.add_space(10.0);

        let width = ui.available_width().max(120.0);
        let (canvas, response) =
            ui.allocate_exact_size(Vec2::new(width, CANVAS_HEIGHT), Sense::click_and_drag());
        let pointer_icon = if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        };
        let response = response.on_hover_cursor(pointer_icon);

        // One camera offset in seconds drives every layer. While playing (or
        // just after a seek) it eases towards a playhead held a third of the
        // way in. While a finger is down it only pans at the edges, so the
        // playhead stays under the finger instead of sliding away from it.
        let inner = canvas.shrink(10.0);
        let lane = Rect::from_min_size(inner.min, Vec2::new(inner.width(), 30.0));
        let wave = Rect::from_min_size(
            Pos2::new(inner.left(), lane.bottom() + 8.0),
            Vec2::new(inner.width(), 74.0),
        );
        let strip = Rect::from_min_size(
            Pos2::new(inner.left(), wave.bottom() + 10.0),
            Vec2::new(inner.width(), 34.0),
        );
        let ruler = Rect::from_min_size(
            Pos2::new(inner.left(), strip.bottom() + 5.0),
            Vec2::new(inner.width(), 14.0),
        );
        let span = canvas.width() / px_per_sec;
        let max_offset = (duration - span).max(0.0);
        let cursor_time = cursor.unwrap_or(0.0).clamp(0.0, duration);
        let first_frame = state.offset.is_none();
        let target = if *state.follow || first_frame {
            (cursor_time - span * PLAYHEAD_ANCHOR).clamp(0.0, max_offset)
        } else {
            state.offset.unwrap_or(0.0)
        };
        let mut offset = state.offset.unwrap_or(target);
        if response.dragged() {
            // The waveform is a scroll surface, not a scrubber: the song moves
            // with the finger, one point of travel per point of waveform, and
            // the playhead stays where the music is.
            *state.follow = false;
            let (delta, dt) = ui
                .ctx()
                .input(|input| (input.pointer.delta().x, input.stable_dt.max(1.0e-3)));
            let shift = -delta / px_per_sec;
            offset = (offset + shift).clamp(0.0, max_offset);
            // Remember the release velocity for a short, damped glide.
            *state.momentum = (shift / dt).clamp(-span * 3.0, span * 3.0);
            ui.ctx().request_repaint();
        } else if *state.momentum != 0.0 {
            let dt = ui.ctx().input(|input| input.stable_dt.min(0.1));
            let next = (offset + *state.momentum * dt).clamp(0.0, max_offset);
            if next == offset {
                *state.momentum = 0.0;
            } else {
                offset = next;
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
        offset = offset.clamp(0.0, max_offset);
        *state.offset = Some(offset);

        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, CornerRadius::same(16), theme::BG_DEEP);

        let x_of = |time: f32| inner.left() + (time - offset) * px_per_sec;

        // Chord pills, clipped to the visible window. A long chord keeps its
        // name pinned to the left edge while it is under the playhead.
        for segment in &analysis.segments {
            let (start, end) = if *state.snap {
                (
                    snap_time(segment.start, analysis),
                    snap_time(segment.end, analysis),
                )
            } else {
                (segment.start, segment.end)
            };
            let left = x_of(start).max(lane.left());
            let right = x_of(end).min(lane.right());
            if right - left < 3.0 {
                continue;
            }
            let pill = Rect::from_min_max(
                Pos2::new(left + 1.5, lane.top()),
                Pos2::new(right - 1.5, lane.bottom()),
            );
            let active = cursor_time >= segment.start && cursor_time < segment.end;
            painter.rect_filled(
                pill,
                CornerRadius::same(9),
                if active {
                    theme::CREAM
                } else {
                    theme::CREAM.gamma_multiply(0.78)
                },
            );
            if pill.width() >= 26.0 {
                let label = clip_text(
                    ui,
                    &segment.chord,
                    theme::semibold(12.5),
                    pill.width() - 14.0,
                );
                painter.text(
                    Pos2::new(pill.left() + 7.0, pill.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    theme::semibold(12.5),
                    theme::NAVY,
                );
            }
        }

        // Waveform well: a slightly lighter inset with the beat grid behind it.
        painter.rect_filled(wave, CornerRadius::same(10), theme::BG);
        let phase = analysis.beat_phase.unwrap_or(0.0).rem_euclid(beat_period);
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
        } else {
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
            paint_wave(
                &painter.with_clip_rect(played),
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

        // One rounded box per beat, scrolling with the music and labelled with
        // the chord sounding on that beat.
        if analysis.bpm.is_some() {
            let first = ((offset - phase) / beat_period).floor() as i64 - 1;
            let last = ((offset + span - phase) / beat_period).ceil() as i64 + 1;
            for index in first..=last {
                let start = phase + index as f32 * beat_period;
                let end = (start + beat_period).min(duration);
                if end <= 0.0 || start >= duration {
                    continue;
                }
                let left = x_of(start.max(0.0));
                let right = x_of(end);
                if right < strip.left() || left > strip.right() {
                    continue;
                }
                let cell = Rect::from_min_max(
                    Pos2::new(left.max(strip.left()) + 1.5, strip.top()),
                    Pos2::new(right.min(strip.right()) - 1.5, strip.bottom()),
                );
                if cell.width() < 4.0 {
                    continue;
                }
                let active = cursor_time >= start && cursor_time < start + beat_period;
                let passed = cursor_time >= start + beat_period;
                let bar = index.rem_euclid(4) == 0;
                let fill = if active {
                    theme::CREAM
                } else if passed || bar {
                    theme::SURFACE_3
                } else {
                    theme::SURFACE_2
                };
                painter.rect_filled(cell, CornerRadius::same(7), fill);

                let chord = current_segment(analysis, (start + 0.001).max(0.0))
                    .map(|segment| segment.chord.as_str())
                    .unwrap_or("");
                if chord.is_empty() || cell.width() < 20.0 {
                    continue;
                }
                let previous = current_segment(analysis, (start - 0.001).max(0.0))
                    .map(|segment| segment.chord.as_str())
                    .unwrap_or("");
                let colour = if active {
                    theme::NAVY
                } else if passed {
                    alpha(theme::CREAM, 140)
                } else if chord == previous {
                    alpha(theme::CREAM, 170)
                } else {
                    theme::CREAM
                };
                let label = clip_text(ui, chord, theme::semibold(10.5), cell.width() - 8.0);
                painter.text(
                    Pos2::new(cell.left() + 4.0, cell.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    theme::semibold(10.5),
                    colour,
                );
            }
        } else {
            // Without a tempo the boxes fall back to chord blocks.
            for segment in &analysis.segments {
                let left = x_of(segment.start);
                let right = x_of(segment.end);
                if right < strip.left() || left > strip.right() {
                    continue;
                }
                let cell = Rect::from_min_max(
                    Pos2::new(left.max(strip.left()) + 1.5, strip.top()),
                    Pos2::new(right.min(strip.right()) - 1.5, strip.bottom()),
                );
                if cell.width() < 4.0 {
                    continue;
                }
                let active = cursor_time >= segment.start && cursor_time < segment.end;
                painter.rect_filled(
                    cell,
                    CornerRadius::same(7),
                    if active {
                        theme::CREAM
                    } else {
                        theme::SURFACE_2
                    },
                );
                if cell.width() >= 20.0 {
                    let label = clip_text(
                        ui,
                        &segment.chord,
                        theme::semibold(11.0),
                        cell.width() - 9.0,
                    );
                    painter.text(
                        Pos2::new(cell.left() + 5.0, cell.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        theme::semibold(11.0),
                        if active { theme::NAVY } else { theme::CREAM },
                    );
                }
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

        // Playhead, drawn last so it sits above the waveform and beat boxes.
        let playhead_x = x_of(cursor_time).clamp(wave.left(), wave.right());
        painter.line_segment(
            [
                Pos2::new(playhead_x, wave.top() - 2.0),
                Pos2::new(playhead_x, strip.bottom()),
            ],
            Stroke::new(1.6, theme::CREAM),
        );
        painter.circle_filled(Pos2::new(playhead_x, wave.top() - 2.0), 3.0, theme::CREAM);

        // A tap on the ruler is the explicit seek gesture. Taps elsewhere on
        // the canvas do nothing, so scrolling never jumps the song by accident.
        if response.clicked()
            && let Some(position) = response.interact_pointer_pos()
            && ruler.contains(position)
        {
            let time = offset + (position.x - inner.left()) / px_per_sec;
            outcome = Some(TimelineOutcome::Seek(time.clamp(0.0, duration)));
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
                ui.painter().text(
                    Pos2::new(rect.right(), rect.bottom()),
                    Align2::RIGHT_BOTTOM,
                    &segment.chord,
                    theme::semibold(18.0),
                    theme::CREAM,
                );
            });
        });

        ui.add_space(2.0);
        theme::caption(
            ui,
            if analysis.bpm.is_some() {
                "Swipe the waveform to scroll. Tap the time ruler to jump. Each box is a beat."
            } else {
                "Swipe the waveform to scroll. Tap the time ruler to jump. Each box is a chord."
            },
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

/// Three chord diagrams: the chord under the cursor and the two that follow it.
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

/// The current chord followed by the next distinct chords, in play order.
#[allow(dead_code)]
fn upcoming_chords(analysis: &Analysis, time: f32, current: Option<&str>) -> Vec<String> {
    let start = segment_index_at(analysis, time).unwrap_or(0);
    let mut chords: Vec<String> = Vec::new();
    if let Some(current) = current {
        chords.push(current.to_string());
    }
    for segment in analysis
        .segments
        .iter()
        .cycle()
        .skip(start)
        .take(analysis.segments.len())
    {
        if chords.len() >= 3 {
            break;
        }
        if !chords.iter().any(|chord| chord == &segment.chord) {
            chords.push(segment.chord.clone());
        }
    }
    chords
}

/// Trim a chord name to the width of a timeline pill.
fn clip_text(ui: &egui::Ui, text: &str, font: egui::FontId, width: f32) -> String {
    if ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), theme::NAVY)
        .size()
        .x
        <= width
    {
        return text.to_string();
    }
    let mut result = String::new();
    for character in text.chars() {
        let mut candidate = result.clone();
        candidate.push(character);
        if ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), theme::NAVY)
            .size()
            .x
            > width
        {
            break;
        }
        result.push(character);
    }
    result
}

#[cfg(test)]
mod tests {
    use chordai_core::theory::ChordSegment;

    use super::*;

    #[test]
    fn snap_time_uses_the_detected_beat_grid() {
        let analysis = Analysis {
            bpm: Some(120.0),
            beat_phase: Some(0.1),
            ..Default::default()
        };
        // Period is 0.5 s, so 1.36 s rounds to the beat at 1.6 s.
        assert!((snap_time(1.36, &analysis) - 1.6).abs() < 1e-6);
        assert!((snap_time(1.0, &Analysis::default()) - 1.0).abs() < 1e-6);
    }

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
        assert_eq!(
            upcoming_chords(&analysis, 40.0, None)
                .first()
                .map(String::as_str),
            Some("G")
        );
    }
}
