//! The song view: key and tempo, playback controls, and a beat-synced timeline
//! with the chords overlaid exactly where they enter. This is the screen the
//! original app opens a song into.

use chordai_core::analysis::ChordComplexity;
use chordai_core::library::LibraryEntry;
use chordai_core::theory::{Analysis, ChordSegment};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::app::ChordaiApp;
use crate::ui::theme::{self, Icon};

/// One beat is always this wide, so the timeline scrolls at a uniform musical
/// speed instead of stretching to fit the whole song.
const PX_PER_BEAT: f32 = 42.0;
const TIMELINE_HEIGHT: f32 = 168.0;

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
    ui.add_space(8.0);
    play_bar(app, ui, &entry, &analysis);
    ui.add_space(12.0);

    // Read whole-app helpers first: they borrow `app` as a whole, which would
    // conflict with the timeline's field-level mutable borrows below.
    let cursor = app.cursor_time;
    let pending = app.waveform_pending();
    let mut state = TimelineState {
        snap: &mut app.snap_to_beat,
        scroll: &mut app.timeline_scroll,
        follow: &mut app.follow_cursor,
        playing: app.player.is_playing(),
    };
    let clicked = timeline(ui, &analysis, &app.waveform, cursor, pending, &mut state);
    if let Some(time) = clicked {
        app.seek_playback(time);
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
            let precise = theme::segment_button(
                ui,
                "Precise",
                app.complexity == ChordComplexity::Precise,
                82.0,
            );
            ui.add_space(6.0);
            let basic =
                theme::segment_button(ui, "Basic", app.complexity == ChordComplexity::Basic, 70.0);
            if basic.clicked() {
                app.set_complexity(ChordComplexity::Basic);
            }
            if precise.clicked() {
                app.set_complexity(ChordComplexity::Precise);
            }
        });
    });
}

fn play_bar(app: &mut ChordaiApp, ui: &mut egui::Ui, _entry: &LibraryEntry, analysis: &Analysis) {
    let playing = app.player.is_playing();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let back = theme::icon_button_sized(ui, Icon::SkipBack, theme::CREAM, 40.0)
            .on_hover_text("Back 10 seconds");
        let toggle = theme::icon_button_sized(
            ui,
            if playing { Icon::Pause } else { Icon::Play },
            theme::CREAM,
            48.0,
        )
        .on_hover_text(if playing { "Pause" } else { "Play" });
        let forward = theme::icon_button_sized(ui, Icon::SkipForward, theme::CREAM, 40.0)
            .on_hover_text("Forward 10 seconds");
        if back.clicked() {
            let from = app.cursor_time.unwrap_or(0.0) - 10.0;
            app.seek_playback(from.max(0.0));
        }
        if toggle.clicked() {
            app.toggle_play();
        }
        if forward.clicked() {
            let from = app.cursor_time.unwrap_or(0.0) + 10.0;
            app.seek_playback(from.min(analysis.duration));
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(theme::format_time(app.cursor_time.unwrap_or(0.0)))
                .font(theme::regular(12.0))
                .color(theme::MUTED),
        );
        let mut position = app.cursor_time.unwrap_or(0.0).clamp(0.0, analysis.duration);
        let before = position;
        ui.add_sized(
            [ui.available_width().max(60.0), 20.0],
            egui::Slider::new(&mut position, 0.0..=analysis.duration.max(0.1)).show_value(false),
        );
        if (position - before).abs() > 1e-3 {
            app.seek_playback(position);
        }
        ui.label(
            RichText::new(theme::format_time(analysis.duration))
                .font(theme::regular(12.0))
                .color(theme::MUTED),
        );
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
    scroll: &'a mut f32,
    follow: &'a mut bool,
    playing: bool,
}

/// The scrolling timeline. Returns a new cursor time when the user taps it.
fn timeline(
    ui: &mut egui::Ui,
    analysis: &Analysis,
    waveform: &[f32],
    cursor: Option<f32>,
    waveform_pending: bool,
    state: &mut TimelineState<'_>,
) -> Option<f32> {
    let mut clicked = None;
    let beat_period = analysis
        .bpm
        .filter(|bpm| *bpm > 0.0)
        .map(|bpm| 60.0 / bpm)
        .unwrap_or(1.0);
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
                    theme::caption(ui, "Tap to move");
                }
            });
        });
        ui.add_space(10.0);

        let viewport = ui.available_width().max(120.0);
        let duration = analysis.duration.max(1.0);
        let content = (duration / beat_period * PX_PER_BEAT).max(viewport);
        let scrollable = content > viewport + 0.5;
        // Follow the playhead while playing, and jump to it once after a seek.
        // At all other times keep whatever the user swiped to, so the timeline
        // never snaps back under their finger.
        let desired = if state.playing || *state.follow {
            let cursor_x = cursor.unwrap_or(0.0) / beat_period * PX_PER_BEAT;
            (cursor_x - viewport * 0.35).clamp(0.0, (content - viewport).max(0.0))
        } else {
            *state.scroll
        };
        let scroll_state = egui::ScrollArea::horizontal()
            .id_salt("chord_timeline")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .scroll_offset(Vec2::new(desired, 0.0))
            .show(ui, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(content, TIMELINE_HEIGHT), Sense::click());
                let painter = ui.painter();

                let pill_top = rect.top();
                let well_top = rect.top() + 38.0;
                let well_bottom = rect.bottom() - 30.0;
                let ruler_y = rect.bottom() - 16.0;

                // Chord names sit above the waveform, exactly as in the original.
                for segment in &analysis.segments {
                    let (start, end) = if *state.snap {
                        (
                            snap_time(segment.start, analysis),
                            snap_time(segment.end, analysis),
                        )
                    } else {
                        (segment.start, segment.end)
                    };
                    let x0 = rect.left() + (start / beat_period) * PX_PER_BEAT;
                    let x1 = rect.left() + (end / beat_period) * PX_PER_BEAT;
                    let width = (x1 - x0) - 3.0;
                    if width < 8.0 {
                        continue;
                    }
                    let pill =
                        Rect::from_min_size(Pos2::new(x0 + 1.5, pill_top), Vec2::new(width, 28.0));
                    let highlighted = cursor
                        .map(|time| time >= segment.start && time < segment.end)
                        .unwrap_or(false);
                    painter.rect_filled(
                        pill,
                        CornerRadius::same(8),
                        if highlighted {
                            theme::CREAM
                        } else {
                            theme::CREAM.gamma_multiply(0.82)
                        },
                    );
                    painter.line_segment(
                        [Pos2::new(x0, pill.bottom()), Pos2::new(x0, well_top)],
                        Stroke::new(1.0, theme::CREAM.gamma_multiply(0.45)),
                    );
                    if width >= 26.0 {
                        let label =
                            clip_text(ui, &segment.chord, theme::semibold(12.5), width - 14.0);
                        // Left-align on the entry point instead of centring in
                        // the pill: the name reads exactly where the chord hits.
                        painter.text(
                            Pos2::new(x0 + 6.0, pill.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            theme::semibold(12.5),
                            theme::NAVY,
                        );
                    }
                }

                let well = Rect::from_min_max(
                    Pos2::new(rect.left(), well_top),
                    Pos2::new(rect.right(), well_bottom),
                );
                painter.rect_filled(well, CornerRadius::same(10), theme::BG_DEEP);

                // A small marker where each chord enters the waveform. It sits
                // on top of the waveform so the overlay is unambiguous.
                for segment in &analysis.segments {
                    let (start, _) = if *state.snap {
                        (
                            snap_time(segment.start, analysis),
                            snap_time(segment.end, analysis),
                        )
                    } else {
                        (segment.start, segment.end)
                    };
                    let x = rect.left() + (start / beat_period) * PX_PER_BEAT;
                    if x < well.left() + 4.0 || x > well.right() - 4.0 {
                        continue;
                    }
                    painter.add(egui::Shape::convex_polygon(
                        vec![
                            Pos2::new(x - 4.0, well.top()),
                            Pos2::new(x + 4.0, well.top()),
                            Pos2::new(x, well.top() + 6.0),
                        ],
                        theme::CREAM.gamma_multiply(0.9),
                        Stroke::NONE,
                    ));
                }

                // Beat grid: faint beat lines, brighter bar lines. The phase
                // comes from the onset envelope, so it is approximate.
                if analysis.bpm.is_some() {
                    let period = beat_period;
                    let phase = analysis.beat_phase.unwrap_or(0.0).rem_euclid(period);
                    let mut index = 0usize;
                    loop {
                        let time = phase + index as f32 * period;
                        if time > duration {
                            break;
                        }
                        let x = rect.left() + (time / period) * PX_PER_BEAT;
                        let color = if index.is_multiple_of(4) {
                            theme::CREAM.gamma_multiply(0.22)
                        } else {
                            theme::CREAM.gamma_multiply(0.10)
                        };
                        painter.line_segment(
                            [Pos2::new(x, well.top()), Pos2::new(x, well.bottom())],
                            Stroke::new(1.0, color),
                        );
                        index += 1;
                    }
                }

                if waveform.is_empty() {
                    painter.text(
                        well.center(),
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
                    let middle = well.center().y;
                    let half = well.height() * 0.46;
                    let step = well.width() / waveform.len() as f32;
                    for (index, sample) in waveform.iter().enumerate() {
                        let x = well.left() + index as f32 * step;
                        let amplitude = sample.clamp(0.0, 1.0).powf(0.75) * half;
                        painter.line_segment(
                            [
                                Pos2::new(x, middle - amplitude),
                                Pos2::new(x, middle + amplitude),
                            ],
                            Stroke::new(step.max(1.0), theme::CREAM.gamma_multiply(0.78)),
                        );
                    }
                }

                // Time ruler.
                let tick = tick_step(duration, rect.width());
                let mut time = 0.0;
                while time <= duration + 0.01 {
                    let x = rect.left() + (time / beat_period) * PX_PER_BEAT;
                    painter.line_segment(
                        [
                            Pos2::new(x, well_bottom + 1.0),
                            Pos2::new(x, well_bottom + 5.0),
                        ],
                        Stroke::new(1.0, theme::MUTED.gamma_multiply(0.6)),
                    );
                    painter.text(
                        Pos2::new(x + 3.0, ruler_y),
                        Align2::LEFT_CENTER,
                        theme::format_time(time),
                        theme::regular(10.5),
                        theme::MUTED,
                    );
                    time += tick;
                }

                if let Some(cursor) = cursor {
                    let x = rect.left() + (cursor.clamp(0.0, duration) / beat_period) * PX_PER_BEAT;
                    painter.line_segment(
                        [
                            Pos2::new(x, well_top - 2.0),
                            Pos2::new(x, well_bottom + 2.0),
                        ],
                        Stroke::new(2.0, theme::CREAM),
                    );
                    painter.circle_filled(Pos2::new(x, well_top - 2.0), 3.0, theme::CREAM);
                    let tag = Rect::from_center_size(
                        Pos2::new(x, well_bottom + 9.0),
                        Vec2::new(44.0, 18.0),
                    );
                    painter.rect_filled(tag, CornerRadius::same(9), theme::CREAM);
                    painter.text(
                        tag.center(),
                        Align2::CENTER_CENTER,
                        theme::format_time(cursor),
                        theme::medium(10.5),
                        theme::NAVY,
                    );
                }

                if response.clicked()
                    && let Some(position) = response.interact_pointer_pos()
                {
                    let time = (position.x - rect.left()) / PX_PER_BEAT * beat_period;
                    clicked = Some(time.clamp(0.0, duration));
                }
            })
            .state;
        *state.scroll = scroll_state.clamped_offset().x;
        if !state.playing {
            *state.follow = false;
        }
        ui.add_space(2.0);
        theme::caption(
            ui,
            if scrollable {
                "Cream pills are chord changes. Swipe the timeline, or tap to move."
            } else {
                "Cream pills are chord changes. Tap the timeline to move."
            },
        );
    });
    clicked
}

fn tick_step(duration: f32, width: f32) -> f32 {
    let mut step = 5.0;
    while duration / step > (width / 70.0).max(2.0) {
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
