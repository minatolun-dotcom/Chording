//! The song view: key and tempo, the chord timeline, live chord diagrams and the
//! chord progression. This is the screen the original app opens a song into.

use chordai_core::dictionary::{self, Fingering};
use chordai_core::library::LibraryEntry;
use chordai_core::theory::{Analysis, ChordSegment};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};

use crate::app::ChordaiApp;
use crate::ui::theme::{self, Icon};

const PX_PER_SECOND: f32 = 6.0;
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
    ui.add_space(10.0);
    play_bar(app, ui, &entry, &analysis);
    ui.add_space(12.0);

    if let Some(time) = timeline(
        ui,
        &analysis,
        &app.waveform,
        app.cursor_time,
        app.waveform_pending(),
        &mut app.snap_to_beat,
    ) {
        app.seek_playback(time);
    }
    ui.add_space(16.0);

    let cursor = app.cursor_time.unwrap_or(0.0);
    let current = current_segment(&analysis, cursor);
    let current_chord = current.map(|segment| segment.chord.clone());
    if let Some(chord) = current_chord.clone() {
        app.selected_chord = Some(chord);
    }
    chord_row(app, ui, &analysis, current_chord.as_deref());
    ui.add_space(18.0);

    progression(app, ui, &analysis);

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

fn play_bar(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry, analysis: &Analysis) {
    let playing = app.player.is_playing();
    ui.horizontal(|ui| {
        if theme::primary_button(ui, if playing { "Pause" } else { "Play" }, 106.0).clicked() {
            app.toggle_play();
        }
        ui.add_space(10.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let cursor = app.cursor_time.unwrap_or(0.0).min(analysis.duration);
            ui.label(
                RichText::new(format!(
                    "{} / {}",
                    theme::format_time(cursor),
                    theme::format_time(analysis.duration)
                ))
                .font(theme::medium(13.5))
                .color(theme::INK),
            );
            ui.add(
                egui::Label::new(
                    RichText::new(&entry.title)
                        .font(theme::regular(11.5))
                        .color(theme::MUTED),
                )
                .truncate(),
            );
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

/// The scrolling timeline. Returns a new cursor time when the user taps it.
fn timeline(
    ui: &mut egui::Ui,
    analysis: &Analysis,
    waveform: &[f32],
    cursor: Option<f32>,
    waveform_pending: bool,
    snap: &mut bool,
) -> Option<f32> {
    let mut clicked = None;
    theme::card(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section(ui, "Timeline");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if analysis.bpm.is_some() {
                    let label = if *snap { "Snap: beat" } else { "Snap: off" };
                    if theme::quiet_button(ui, label, theme::CREAM).clicked() {
                        *snap = !*snap;
                    }
                } else {
                    theme::caption(ui, "Tap to move");
                }
            });
        });
        ui.add_space(10.0);

        let viewport = ui.available_width().max(120.0);
        let duration = analysis.duration.max(1.0);
        // Fit short songs; cap long ones at three screens so the overview stays useful.
        let content = (duration * PX_PER_SECOND).max(viewport).min(viewport * 3.0);
        let scrollable = content > viewport + 0.5;
        egui::ScrollArea::horizontal()
            .id_salt("chord_timeline")
            .auto_shrink([false, false])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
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
                    let (start, end) = if *snap {
                        (
                            snap_time(segment.start, analysis),
                            snap_time(segment.end, analysis),
                        )
                    } else {
                        (segment.start, segment.end)
                    };
                    let x0 = rect.left() + (start / duration) * rect.width();
                    let x1 = rect.left() + (end / duration) * rect.width();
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
                    if width >= 26.0 {
                        let label =
                            clip_text(ui, &segment.chord, theme::semibold(12.5), width - 8.0);
                        painter.text(
                            pill.center(),
                            Align2::CENTER_CENTER,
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

                // Beat grid: faint beat lines, brighter bar lines. The phase
                // comes from the onset envelope, so it is approximate.
                if let Some(bpm) = analysis.bpm
                    && bpm > 0.0
                {
                    let period = 60.0 / bpm;
                    let phase = analysis.beat_phase.unwrap_or(0.0).rem_euclid(period);
                    let stride = if period / duration * rect.width() < 14.0 {
                        4
                    } else {
                        1
                    };
                    let mut index = 0usize;
                    loop {
                        let time = phase + index as f32 * period;
                        if time > duration {
                            break;
                        }
                        let x = rect.left() + (time / duration) * rect.width();
                        let color = if index.is_multiple_of(4) {
                            theme::CREAM.gamma_multiply(0.22)
                        } else {
                            theme::CREAM.gamma_multiply(0.10)
                        };
                        painter.line_segment(
                            [Pos2::new(x, well.top()), Pos2::new(x, well.bottom())],
                            Stroke::new(1.0, color),
                        );
                        index += stride;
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
                    let x = rect.left() + (time / duration) * rect.width();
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
                    let x = rect.left() + (cursor.clamp(0.0, duration) / duration) * rect.width();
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
                    let fraction = ((position.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    clicked = Some(fraction * duration);
                }
            });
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
fn chord_row(app: &mut ChordaiApp, ui: &mut egui::Ui, analysis: &Analysis, current: Option<&str>) {
    let cursor = app.cursor_time.unwrap_or(0.0);
    let shown = upcoming_chords(analysis, cursor, current);
    if shown.is_empty() {
        return;
    }

    ui.horizontal(|ui| {
        theme::section(ui, "Chord shapes");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if theme::quiet_button(ui, "Dictionary", theme::CREAM).clicked() {
                if let Some(chord) = shown.first() {
                    app.selected_chord = Some(chord.clone());
                }
                app.screen = crate::app::Screen::Dictionary;
            }
        });
    });
    ui.add_space(8.0);

    let instrument = app.instrument.clone();
    let open_notes = theme::tuning_notes(&instrument);
    let gap = 10.0;
    let width = ((ui.available_width() - 2.0 * gap) / 3.0).max(74.0);
    let mut open: Option<String> = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for chord in &shown {
            let fingering = dictionary::fingering(chord, &instrument);
            let response = chord_card(
                ui,
                Vec2::new(width, 190.0),
                chord,
                fingering.as_ref(),
                &open_notes,
            );
            if response.clicked() {
                open = Some(chord.clone());
            }
        }
    });

    if let Some(chord) = open {
        app.selected_chord = Some(chord);
        app.screen = crate::app::Screen::Dictionary;
    }
}

fn chord_card(
    ui: &mut egui::Ui,
    size: Vec2,
    chord: &str,
    fingering: Option<&Fingering>,
    open_notes: &[String],
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(16), theme::SURFACE);
    painter.rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(
            1.0,
            if response.hovered() {
                theme::CREAM.gamma_multiply(0.55)
            } else {
                theme::LINE
            },
        ),
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(rect.center().x, rect.top() + 22.0),
        Align2::CENTER_CENTER,
        chord,
        theme::semibold(19.0),
        theme::CREAM,
    );
    let board = Rect::from_min_max(
        Pos2::new(rect.left() + 10.0, rect.top() + 46.0),
        Pos2::new(rect.right() - 10.0, rect.bottom() - 12.0),
    );
    theme::draw_fretboard(painter, board, fingering, open_notes);
    response
}

fn progression(app: &mut ChordaiApp, ui: &mut egui::Ui, analysis: &Analysis) {
    ui.horizontal(|ui| {
        theme::section(ui, "Progression");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            theme::caption(ui, format!("{} changes", analysis.segments.len()));
        });
    });
    ui.add_space(8.0);

    let mut seek: Option<f32> = None;
    theme::card(ui, |ui| {
        if analysis.segments.is_empty() {
            theme::body(ui, "No chord changes were found in this track.");
            return;
        }
        let shown = analysis.segments.len().min(48);
        for (index, segment) in analysis.segments.iter().take(shown).enumerate() {
            if index > 0 {
                theme::divider(ui);
            }
            let response = row(ui, segment);
            if response.clicked() {
                seek = Some(segment.start);
            }
        }
        if analysis.segments.len() > shown {
            ui.add_space(8.0);
            theme::caption(
                ui,
                format!(
                    "and {} more changes — tap the timeline to reach them",
                    analysis.segments.len() - shown
                ),
            );
        }
    });

    if let Some(time) = seek {
        app.cursor_time = Some(time);
        if let Some(segment) = current_segment(analysis, time) {
            app.selected_chord = Some(segment.chord.clone());
        }
    }
}

fn row(ui: &mut egui::Ui, segment: &ChordSegment) -> egui::Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(10), theme::SURFACE_2);
    }
    painter.text(
        Pos2::new(rect.left() + 4.0, rect.center().y),
        Align2::LEFT_CENTER,
        theme::format_time(segment.start),
        theme::regular(12.0),
        theme::MUTED,
    );
    painter.text(
        Pos2::new(rect.left() + 62.0, rect.center().y),
        Align2::LEFT_CENTER,
        &segment.chord,
        theme::semibold(15.0),
        theme::CREAM,
    );

    let track_left = rect.left() + 118.0;
    let track_right = rect.right() - 54.0;
    if track_right > track_left {
        let track = Rect::from_min_max(
            Pos2::new(track_left, rect.center().y - 2.0),
            Pos2::new(track_right, rect.center().y + 2.0),
        );
        painter.rect_filled(track, CornerRadius::same(2), theme::SURFACE_3);
        let filled = Rect::from_min_max(
            track.min,
            Pos2::new(
                track.left() + track.width() * segment.confidence.clamp(0.0, 1.0),
                track.max.y,
            ),
        );
        painter.rect_filled(filled, CornerRadius::same(2), theme::CREAM_DIM);
    }

    painter.text(
        Pos2::new(rect.right() - 4.0, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{:.0}s", (segment.end - segment.start).max(0.0)),
        theme::regular(11.5),
        theme::MUTED,
    );
    response
}

/// Index of the segment at `time`. Trailing silence belongs to the last
/// segment, not to the one that started the song.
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

fn current_segment(analysis: &Analysis, time: f32) -> Option<&ChordSegment> {
    segment_index_at(analysis, time).and_then(|index| analysis.segments.get(index))
}

/// The current chord followed by the next distinct chords, in play order.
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
