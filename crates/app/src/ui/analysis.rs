//! The song view: key and tempo, the overlay play/pause on the waveform, and a
//! beat-synced timeline with the chords overlaid exactly where they enter. This
//! is the screen the original app opens a song into.

use chordai_core::analysis::ChordComplexity;
use chordai_core::dictionary;
use chordai_core::library::LibraryEntry;
use chordai_core::theory::{Analysis, ChordSegment, roman_numeral, transpose_chord, transpose_key};
use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

use crate::app::ChordaiApp;
use crate::ui::theme::{self, Icon};

/// Width of one beat on screen. This is the zoom level of the whole timeline:
/// chords stay readable while the song scrolls at a steady musical pace.
const BEAT_WIDTH: f32 = 32.0;
const WAVE_HEIGHT: f32 = 84.0;
/// The row of beat cells under the waveform.
const BEAT_STRIP_HEIGHT: f32 = 30.0;
/// Bounds for the manual tempo trim. Anything outside this is not a song.
const MIN_BPM: f32 = 20.0;
const MAX_BPM: f32 = 300.0;
/// The timeline canvas: waveform and beat strip, with a little vertical room
/// for the playhead dot above and the strip below. It runs edge to edge, so no
/// horizontal padding is included.
const CANVAS_HEIGHT: f32 = WAVE_HEIGHT + 6.0 + BEAT_STRIP_HEIGHT + 12.0;

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    // A tapped search result opens here while its audio is still arriving, so
    // the fetch has a page of its own instead of leaving the user on search.
    if let Some(download) = app.download.as_ref() {
        downloading(ui, download);
        return;
    }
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

    ui.add_space(2.0);
    let Some(mut analysis) = app.analysis.take() else {
        analyse_state(app, ui, &entry);
        return;
    };

    let (undo_requested, meta_changed, reanalyse_requested) = meta_card(app, ui, &mut analysis);
    ui.add_space(8.0);
    let view_changed = song_options(app, ui, &mut analysis) || meta_changed;
    ui.add_space(10.0);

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
    // The undo button lives in the header, which is drawn while the analysis
    // is still taken out of `app`; restoring it first keeps the edit from
    // being discarded without a revert.
    if undo_requested {
        app.undo_chord_edit();
        ui.ctx().request_repaint();
    }
    if view_changed {
        app.save_analysis();
    }
    if reanalyse_requested {
        app.reanalyse();
        ui.ctx().request_repaint();
    }
    if let Some(index) = edit_request {
        app.begin_chord_edit(index);
        ui.ctx().request_repaint();
    }
    chord_editor(app, ui);
    if let Some(analysis) = app.analysis.as_ref() {
        let cursor = app.cursor_time;
        chord_carousel(ui, analysis, cursor);
    }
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
    // A first pass used to take the whole page. While it runs, show one small
    // card so the song still feels open and the progress is all there is.
    if app.is_busy() {
        analysing(ui, entry);
        return;
    }

    ui.add_space(4.0);
    theme::title(ui, "Not analysed yet");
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
        });
        ui.add_space(16.0);
        if theme::primary_button(ui, "Analyse this song", ui.available_width()).clicked() {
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

/// The song page while the track is fetched: title, the real share downloaded
/// so far, and the same compact card the first analysis uses.
fn downloading(ui: &mut egui::Ui, download: &crate::app::DownloadProgress) {
    ui.add_space(6.0);
    theme::card(ui, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(&download.title)
                    .font(theme::semibold(14.5))
                    .color(theme::INK),
            )
            .truncate(),
        );
        ui.add_space(12.0);
        match download.total.filter(|total| *total > 0) {
            Some(total) => download_progress(ui, ui.available_width(), download.received, total),
            // The stream URL is still being resolved, so there is no honest
            // percentage yet; keep the bar moving instead of frozen at zero.
            None => analysis_progress(ui, ui.available_width()),
        }
        ui.add_space(10.0);
        let caption = match download.total.filter(|total| *total > 0) {
            Some(total) => format!(
                "Downloading from YouTube… {} of {}",
                megabytes(download.received),
                megabytes(total)
            ),
            None => "Downloading from YouTube…".to_string(),
        };
        ui.label(
            RichText::new(caption)
                .font(theme::regular(12.5))
                .color(theme::MUTED),
        );
    });
}

/// A determinate bar; unlike the analysis pass, download size is real.
fn download_progress(ui: &mut egui::Ui, width: f32, received: u64, total: u64) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let radius = CornerRadius::same(3);
    let fraction = (received as f32 / total as f32).clamp(0.0, 1.0);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, theme::SURFACE_3);
    if fraction > 0.0 {
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height())),
            radius,
            theme::CREAM,
        );
    }
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The compact first-analysis card: the song name and one moving progress bar.
fn analysing(ui: &mut egui::Ui, entry: &LibraryEntry) {
    ui.add_space(6.0);
    theme::card(ui, |ui| {
        ui.add(
            egui::Label::new(
                RichText::new(&entry.title)
                    .font(theme::semibold(14.5))
                    .color(theme::INK),
            )
            .truncate(),
        );
        ui.add_space(12.0);
        analysis_progress(ui, ui.available_width());
        ui.add_space(10.0);
        ui.label(
            RichText::new("Analysing on this device…")
                .font(theme::regular(12.5))
                .color(theme::MUTED),
        );
    });
}

/// An indeterminate bar: a lit segment sweeps left to right until the analysis
/// lands. There is no honest percentage to show, so nothing pretends to be one.
fn analysis_progress(ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let radius = CornerRadius::same(3);
    let now = ui.input(|input| input.time) as f32;
    let painter = ui.painter();
    painter.rect_filled(rect, radius, theme::SURFACE_3);
    let sweep = (rect.width() * 0.28).max(56.0);
    let phase = (now * 0.8).fract();
    let left = rect.left() - sweep + phase * (rect.width() + sweep);
    painter.with_clip_rect(rect).rect_filled(
        Rect::from_min_size(Pos2::new(left, rect.top()), Vec2::new(sweep, rect.height())),
        radius,
        theme::CREAM,
    );
    ui.ctx().request_repaint();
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

/// Tempo, with the song's progression in roman numerals just underneath.
/// Everything sits directly on the page rather than in a card; the key itself
/// rides on the waveform so this row stays uncrowded.
///
/// Transpose and the capo both move the shape key, so the timeline chip, the
/// numerals and the diagrams always agree. The tempo stepper trims the
/// detected BPM and Reset puts transpose, capo and tempo back to their
/// defaults. Re-analyse closes the row on the right. Returns
/// `(undo, changed, reanalyse)` for the caller to apply after the analysis is
/// restored.
fn meta_card(app: &ChordaiApp, ui: &mut egui::Ui, analysis: &mut Analysis) -> (bool, bool, bool) {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if tempo_stepper(ui, analysis) {
            changed = true;
        }
        // Reset sits immediately after the tempo it follows.
        if is_dirty(analysis) && quiet_text(ui, "Reset", theme::CREAM_DIM).clicked() {
            analysis.transpose = 0;
            analysis.capo = 0;
            analysis.bpm_offset = 0;
            changed = true;
        }
    });

    let mut undo = false;
    let mut reanalyse = false;
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        // Actions anchor to the right edge; the numerals take whatever room
        // is left and truncate, so a long progression never runs under them.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if app.is_busy() {
                ui.spinner();
            } else if theme::quiet_button(ui, "Re-analyse", theme::CREAM).clicked() {
                reanalyse = true;
            }
            if !app.undo_chords.is_empty()
                && theme::quiet_button(ui, "Undo fix", theme::MUTED).clicked()
            {
                undo = true;
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some(numerals) = progression(analysis) {
                    ui.add(
                        egui::Label::new(
                            RichText::new(numerals.join("  ·  "))
                                .font(theme::medium(11.5))
                                .color(theme::MUTED.gamma_multiply(0.85)),
                        )
                        .truncate(),
                    );
                }
            });
        });
    });
    (undo, changed, reanalyse)
}

/// The tempo readout with a one-BPM trim on each side. The detected value is
/// never rewritten; the trim is stored next to it so Reset can drop it.
fn tempo_stepper(ui: &mut egui::Ui, analysis: &mut Analysis) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let Some(base) = analysis.bpm else {
            // Match the step height so the key badge stays centred against
            // the readout.
            ui.allocate_ui_with_layout(
                Vec2::new(34.0, 30.0),
                Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    ui.label(
                        RichText::new("—")
                            .font(theme::semibold(15.0))
                            .color(theme::CREAM),
                    );
                },
            );
            return;
        };
        let current = effective_bpm(analysis).unwrap_or(base);
        if plain_step(ui, "−", current > MIN_BPM).clicked() && current > MIN_BPM {
            analysis.bpm_offset -= 1;
            changed = true;
        }
        ui.allocate_ui_with_layout(
            Vec2::new(64.0, 30.0),
            Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                ui.label(
                    RichText::new(format!("{current:.0} BPM"))
                        .font(theme::semibold(15.0))
                        .color(theme::CREAM),
                );
            },
        );
        if plain_step(ui, "+", current < MAX_BPM).clicked() && current < MAX_BPM {
            analysis.bpm_offset += 1;
            changed = true;
        }
    });
    changed
}

/// True when a practice control no longer holds its default.
fn is_dirty(analysis: &Analysis) -> bool {
    analysis.transpose != 0 || analysis.capo != 0 || analysis.bpm_offset != 0
}

/// The tempo the grid and the readout use: the detection plus the manual trim.
fn effective_bpm(analysis: &Analysis) -> Option<f32> {
    analysis
        .bpm
        .map(|bpm| (bpm + analysis.bpm_offset as f32).clamp(MIN_BPM, MAX_BPM))
}

/// The key of the shapes on screen, after transpose and capo.
fn display_key(analysis: &Analysis) -> Option<String> {
    analysis
        .key
        .as_deref()
        .map(|key| transpose_key(key, display_shift(analysis)))
}

/// The first chord changes of the song as roman numerals in its shape key.
/// Repeated chords are skipped, and a long song is capped so the line stays
/// quiet under the key.
fn progression(analysis: &Analysis) -> Option<Vec<String>> {
    let key = display_key(analysis)?;
    let mut numerals: Vec<String> = Vec::new();
    for segment in &analysis.segments {
        let chord = shown_chord(analysis, &segment.chord);
        let Some(numeral) = roman_numeral(&chord, &key) else {
            continue;
        };
        if numerals.last() == Some(&numeral) {
            continue;
        }
        numerals.push(numeral);
        if numerals.len() == 10 {
            break;
        }
    }
    (!numerals.is_empty()).then_some(numerals)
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

/// The controls the song screen always shows - transpose, capo and chord
/// detail - share one row because they act on the same view. Each takes an
/// equal third of the width, so the row reads as three deliberate controls
/// rather than a cluster at the left. Tapping a value pill resets that control.
fn song_options(app: &mut ChordaiApp, ui: &mut egui::Ui, analysis: &mut Analysis) -> bool {
    let mut changed = false;
    let mut detail = None;
    let selected = usize::from(app.complexity == ChordComplexity::Precise);
    let gap = 8.0;
    let column = ((ui.available_width() - gap * 2.0) / 3.0).max(64.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            Vec2::new(column, 52.0),
            Layout::top_down(Align::Center),
            |ui| {
                ui.set_width(column);
                let transpose = signed(analysis.transpose);
                match compact_stepper(
                    ui,
                    "Transpose",
                    &transpose,
                    analysis.transpose > -11,
                    analysis.transpose < 11,
                ) {
                    Some(Step::By(delta)) => {
                        analysis.transpose = (analysis.transpose + delta).clamp(-11, 11);
                        changed = true;
                    }
                    Some(Step::Reset) => {
                        if analysis.transpose != 0 {
                            analysis.transpose = 0;
                            changed = true;
                        }
                    }
                    None => {}
                }
            },
        );

        ui.allocate_ui_with_layout(
            Vec2::new(column, 52.0),
            Layout::top_down(Align::Center),
            |ui| {
                ui.set_width(column);
                let capo = if analysis.capo == 0 {
                    "Off".to_string()
                } else {
                    analysis.capo.to_string()
                };
                match compact_stepper(ui, "Capo", &capo, analysis.capo > 0, analysis.capo < 11) {
                    Some(Step::By(delta)) => {
                        analysis.capo = (i32::from(analysis.capo) + delta).clamp(0, 11) as u8;
                        changed = true;
                    }
                    Some(Step::Reset) => {
                        if analysis.capo != 0 {
                            analysis.capo = 0;
                            changed = true;
                        }
                    }
                    None => {}
                }
            },
        );

        ui.allocate_ui_with_layout(
            Vec2::new(column, 52.0),
            Layout::top_down(Align::Center),
            |ui| {
                ui.set_width(column);
                // Line the switch up with the value pills, whose centre sits
                // just below the label row above them.
                ui.add_space(12.0);
                if let Some(index) =
                    theme::switch(ui, "song_detail", ["Basic", "Precise"], selected, column)
                {
                    detail = Some(if index == 0 {
                        ChordComplexity::Basic
                    } else {
                        ChordComplexity::Precise
                    });
                }
            },
        );
    });
    if let Some(complexity) = detail {
        app.set_complexity(complexity);
    }
    changed
}

fn signed(value: i32) -> String {
    if value == 0 {
        "0".to_string()
    } else {
        format!("{value:+}")
    }
}

enum Step {
    By(i32),
    Reset,
}

/// A tiny label-over-value stepper, centred in its third of the row.
fn compact_stepper(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    can_decrease: bool,
    can_increase: bool,
) -> Option<Step> {
    let mut step = None;
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.label(
            RichText::new(label)
                .font(theme::medium(10.5))
                .color(theme::MUTED),
        );
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if plain_step(ui, "−", can_decrease).clicked() && can_decrease {
                step = Some(Step::By(-1));
            }
            if value_text(ui, value).clicked() {
                step = Some(Step::Reset);
            }
            if plain_step(ui, "+", can_increase).clicked() && can_increase {
                step = Some(Step::By(1));
            }
        });
    });
    step
}

/// The bold accent value between the step glyphs. It keeps its tap target and
/// still resets the control, but no longer draws a filled pill around itself.
fn value_text(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::semibold(14.0), theme::CREAM);
    let width = (galley.size().x + 12.0).max(34.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if response.is_pointer_button_down_on() {
        theme::CREAM_DIM
    } else {
        theme::CREAM
    };
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    response
}

/// A bare step glyph: no pill, so the numbers stay the only filled shapes.
fn plain_step(ui: &mut egui::Ui, text: &str, enabled: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(22.0, 30.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if !enabled {
        // Disabled must recede, but a 1.5:1 glyph disappears on a phone. This
        // keeps the 3:1 non-text floor while staying clearly below an enabled
        // 6.9:1 step.
        theme::MUTED.gamma_multiply(0.62)
    } else if response.hovered() {
        theme::INK
    } else {
        theme::MUTED
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        theme::medium(17.0),
        color,
    );
    response
}

/// A text-only action, used where a filled button would compete with the
/// controls around it.
fn quiet_text(ui: &mut egui::Ui, text: &str, color: egui::Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::medium(12.5), color);
    let width = galley.size().x + 8.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if response.hovered() {
        theme::INK
    } else {
        color
    };
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    response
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
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if theme::quiet_button(ui, "Cancel", theme::MUTED).clicked() {
            cancel = true;
        }
    });

    if cancel {
        app.editing_segment = None;
        app.edit_error = None;
    } else if apply {
        let text = app.edit_text.clone();
        app.apply_chord_edit(index, &text);
    }
}

/// The chords around `time` and the segment they start at: the one sounding,
/// the one before it and the one that comes next in the song. At the ends the
/// current chord stands in for the missing neighbour, so the row never wraps
/// back to an unrelated chord.
fn carousel_chords(analysis: &Analysis, time: f32) -> Option<(usize, (String, String, String))> {
    let index = segment_index_at(analysis, time)?;
    let current = &analysis.segments[index];
    let previous = &analysis.segments[index.saturating_sub(1)];
    let next = analysis.segments.get(index + 1).unwrap_or(current);
    Some((
        index,
        (
            previous.chord.clone(),
            current.chord.clone(),
            next.chord.clone(),
        ),
    ))
}

/// How long the carousel takes to slide by one chord slot.
const CAROUSEL_SLIDE: f32 = 0.32;

/// What the carousel last showed, so a chord change can slide by one slot
/// instead of replacing the whole row.
#[derive(Clone, Default)]
struct CarouselSlide {
    index: Option<usize>,
    /// The chord that was current when the slide began. Holding it means only
    /// the offset moves while the strip travels one column.
    from: Option<usize>,
    changed_at: f64,
}

/// Where the strip sits `t` of the way through a change from `from` to
/// `index`: the left-hand chord and an offset in columns. A positive offset
/// slides the strip to the left, which is the direction playback travels.
fn carousel_slide_state(from: Option<usize>, index: usize, t: f32) -> (usize, f32, bool) {
    let moving = match from {
        Some(old) if index == old + 1 => Some(true),
        Some(old) if index + 1 == old => Some(false),
        _ => None,
    };
    let anchor = from.map_or_else(|| index.saturating_sub(1), |old| old.saturating_sub(1));
    match moving {
        Some(forward) if t < 1.0 => {
            let p = smoothstep(0.0, 1.0, t);
            (anchor, if forward { p } else { -p }, true)
        }
        _ => (index.saturating_sub(1), 0.0, false),
    }
}

/// The chord under the playhead with its neighbours in the song, as three
/// compact guitar diagrams: previous, current, next. They follow playback, and
/// sitting directly on the page keeps them part of the song rather than a
/// separate card. A chord change scrolls the strip by exactly one chord.
fn chord_carousel(ui: &mut egui::Ui, analysis: &Analysis, cursor: Option<f32>) {
    let Some((index, _)) = carousel_chords(analysis, cursor.unwrap_or(0.0)) else {
        return;
    };
    let now = ui.input(|input| input.time);
    let slide_id = egui::Id::unique("chord_carousel_slide");
    // `anchor` is the chord in the left-hand column; `offset` is how far the
    // strip has slid, in columns. At rest offset is 0 and the current chord
    // sits in the middle column.
    let (anchor, offset, animating) = ui.ctx().data_mut(|data| {
        let slide = data.get_temp_mut_or_insert_with(slide_id, CarouselSlide::default);
        if slide.index != Some(index) {
            slide.from = slide.index;
            slide.changed_at = now;
            slide.index = Some(index);
        }
        let t = ((now - slide.changed_at) as f32 / CAROUSEL_SLIDE).clamp(0.0, 1.0);
        carousel_slide_state(slide.from, index, t)
    });
    if animating {
        ui.ctx().request_repaint();
    }

    let open_notes = theme::tuning_notes("guitar");
    let gap = 8.0;
    let width = ((ui.available_width() - gap * 2.0) / 3.0).max(64.0);
    // One explicit row height keeps all three diagrams on the same baseline;
    // centring zero-height columns made them step down across the row.
    let board_height = 68.0;
    let row_height = 20.0 + 3.0 + board_height;
    ui.add_space(10.0);
    let (row, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), row_height), Sense::hover());
    paint_carousel_row(
        ui,
        row,
        analysis,
        index,
        anchor,
        offset,
        &open_notes,
        width,
        board_height,
    );
}

/// Paint the strip clipped to the three visible columns, carrying one extra
/// column on either side. During a change only the offset moves, by one
/// column, so the diagrams scroll past exactly one chord rather than a whole
/// page.
#[allow(clippy::too_many_arguments)]
fn paint_carousel_row(
    ui: &mut egui::Ui,
    row: Rect,
    analysis: &Analysis,
    index: usize,
    anchor: usize,
    offset: f32,
    open_notes: &[String],
    width: f32,
    board_height: f32,
) {
    let column_width = width + 8.0;
    let last = analysis.segments.len().saturating_sub(1);
    ui.scope_builder(egui::UiBuilder::new().max_rect(row), |ui| {
        ui.set_clip_rect(row);
        // Five slots are drawn so either direction has a column waiting just
        // outside the visible three while the strip slides.
        for slot in -1..4 {
            let position = anchor as i64 + slot as i64;
            let segment = position.clamp(0, last as i64) as usize;
            let chord = &analysis.segments[segment].chord;
            let shown = shown_chord(analysis, chord);
            let fingering = dictionary::fingering(&shown, "guitar");
            let is_current = segment == index;
            let left = row.left() + (slot as f32 - offset) * column_width;
            let column = Rect::from_min_size(
                Pos2::new(left, row.top()),
                Vec2::new(width, 20.0 + 3.0 + board_height),
            );
            // The neighbours stay dimmer than the chord being played.
            ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                ui.multiply_opacity(if is_current { 1.0 } else { 0.55 });
                let painter = ui.painter();
                let label_rect =
                    Rect::from_min_size(Pos2::new(left, row.top()), Vec2::new(width, 20.0));
                painter.text(
                    label_rect.center(),
                    Align2::CENTER_CENTER,
                    &shown,
                    if is_current {
                        theme::semibold(15.0)
                    } else {
                        theme::medium(12.5)
                    },
                    if is_current {
                        theme::CREAM
                    } else {
                        theme::MUTED
                    },
                );
                let board = Rect::from_min_size(
                    Pos2::new(left, row.top() + 23.0),
                    Vec2::new(width, board_height),
                );
                theme::draw_fretboard(painter, board, fingering.as_ref(), open_notes);
            });
        }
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

/// The song timeline: chord pills, a drawn waveform and one box per beat
/// labelled with its chord. Every layer shares the same camera offset, so the
/// whole picture moves together with the playhead. The transport below carries
/// a seek bar with elapsed and remaining time.
fn timeline(
    ui: &mut egui::Ui,
    analysis: &Analysis,
    waveform: &[f32],
    cursor: Option<f32>,
    waveform_pending: bool,
    state: &mut TimelineState<'_>,
) -> Option<TimelineOutcome> {
    let mut outcome: Option<TimelineOutcome> = None;
    let bpm = effective_bpm(analysis);
    let beat_period = bpm
        .filter(|bpm| *bpm > 0.0)
        .map(|bpm| 60.0 / bpm)
        .unwrap_or(1.0);
    let px_per_sec = BEAT_WIDTH / beat_period;
    let duration = analysis.duration.max(1.0);

    // No section heading: the waveform is its own anchor, and every point it
    // saves keeps the whole song page inside one phone screen.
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
    let inner = canvas.shrink2(Vec2::new(0.0, 6.0));
    let wave = Rect::from_min_size(inner.min, Vec2::new(inner.width(), WAVE_HEIGHT));
    let strip = Rect::from_min_size(
        Pos2::new(inner.left(), wave.bottom() + 6.0),
        Vec2::new(inner.width(), BEAT_STRIP_HEIGHT),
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

    // The timeline sits straight on the page: no card, no rounded well,
    // nothing framing the waveform but the wave itself.
    let painter = ui.painter_at(canvas);

    let x_of = |time: f32| inner.left() + (time - offset) * px_per_sec;
    // Keep the detected downbeat as given: wrapping it into one beat would
    // keep the lines in place but shift which one is drawn as a bar.
    let phase = analysis.beat_phase.unwrap_or(0.0);
    // The beat under the playhead and how far into it the audio clock is.
    // Driving this from the cursor rather than wall time keeps the highlight
    // on the beat the ear hears, including while scrubbing or jogging.
    let active_beat = cursor.and_then(|time| {
        if bpm.is_none() {
            return None;
        }
        let beats = (time - phase) / beat_period;
        let index = beats.floor() as i64;
        (index >= 0).then(|| (index, beats - index as f32))
    });
    if bpm.is_some() {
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
                    theme::CREAM.gamma_multiply(if bar { 0.22 } else { 0.10 }),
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

    // Beat strip: one cell per beat, labelled with the chord that sounds in
    // it, so the harmonic rhythm is visible at a glance. The cells carry the
    // strip; it has no background panel of its own.
    if bpm.is_some() {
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
                Pos2::new(left + 0.5, strip.top() + 1.5),
                Pos2::new(right - 0.5, strip.bottom() - 1.5),
            );
            painter.rect_filled(
                cell,
                CornerRadius::same(5),
                theme::CREAM.gamma_multiply(if bar { 0.17 } else { 0.08 }),
            );
            // The beat being heard is lit from the audio clock. Its weight
            // crosses over to the neighbouring cell at the boundary, so the
            // highlight arrives with the beat instead of jumping frames.
            let weight = active_beat.map_or(0.0, |(active, progress)| {
                beat_highlight(index, active, progress)
            });
            if weight > 0.0 {
                let lit = theme::CREAM.gamma_multiply(weight);
                painter.rect_filled(
                    cell,
                    CornerRadius::same(5),
                    theme::CREAM.gamma_multiply(0.30 * weight),
                );
                painter.rect_stroke(
                    cell,
                    CornerRadius::same(5),
                    Stroke::new(1.0, lit.gamma_multiply(0.55)),
                    egui::StrokeKind::Inside,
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
                if active_here {
                    theme::semibold(12.0)
                } else {
                    theme::medium(11.5)
                },
                if active_here {
                    theme::INK
                } else {
                    theme::CREAM.gamma_multiply(if bar { 0.92 } else { 0.62 })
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

    // The key sits in the waveform's bottom-left corner as a compact chip:
    // `D` for a major key, `Bm` for a minor one, so it needs no caption and
    // no room in the controls above.
    if let Some(key) = display_key(analysis) {
        let font = theme::semibold(11.0);
        let galley = painter.layout_no_wrap(key, font, theme::NAVY);
        let height = 19.0;
        let width = galley.size().x + 24.0;
        let chip = Rect::from_min_size(
            Pos2::new(wave.left() + 6.0, wave.bottom() - height - 6.0),
            Vec2::new(width, height),
        );
        painter.rect_filled(chip, CornerRadius::same(9), theme::CREAM);
        let note = Rect::from_center_size(
            Pos2::new(chip.left() + 9.0, chip.center().y),
            Vec2::splat(10.0),
        );
        theme::draw_icon(&painter, Icon::Note, note, theme::NAVY);
        painter.galley(
            Pos2::new(chip.left() + 16.0, chip.center().y - galley.size().y * 0.5),
            galley,
            theme::NAVY,
        );
    }

    // A tap on a beat opens that chord for correction. Taps elsewhere do
    // nothing, so scrolling never jumps the song by accident; seeking has
    // its own bar under the transport.
    if response.clicked()
        && let Some(position) = response.interact_pointer_pos()
        && strip.contains(position)
        && let Some(index) = segment_index_at(
            analysis,
            (offset + (position.x - inner.left()) / px_per_sec).clamp(0.0, duration),
        )
    {
        outcome = Some(TimelineOutcome::EditChord(index));
    }

    // Transport under the canvas: the button sits on the left where it
    // reads as the start of the row, never on top of the waveform.
    ui.add_space(8.0);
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

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let Some(segment) = current_segment(analysis, cursor_time) else {
                return;
            };
            let label = shown_chord(analysis, &segment.chord);
            // Keep the pair tight and right-aligned against the play button's
            // row. The old label sat at the top and the chord at the bottom of
            // a 40 pt box, so they read as two unrelated items.
            ui.allocate_ui_with_layout(
                Vec2::new(112.0, 44.0),
                Layout::top_down(Align::Max),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new("NOW PLAYING")
                            .font(theme::medium(10.5))
                            .color(theme::MUTED),
                    );
                    ui.label(
                        RichText::new(label)
                            .font(theme::semibold(20.0))
                            .color(theme::CREAM),
                    );
                },
            );
        });
    });

    ui.add_space(6.0);
    if let Some(time) = progress_bar(ui, cursor_time, duration) {
        outcome = Some(TimelineOutcome::Seek(time));
    }
    outcome
}

/// A seek bar for the whole song, with elapsed time on the left and time left
/// on the right so the transport reads like a music player.
fn progress_bar(ui: &mut egui::Ui, time: f32, duration: f32) -> Option<f32> {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::click_and_drag());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let track = Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 4.0));
    let progress = (time / duration.max(0.001)).clamp(0.0, 1.0);
    let painter = ui.painter();
    painter.rect_filled(track, CornerRadius::same(2), theme::SURFACE_3);
    painter.rect_filled(
        Rect::from_min_size(
            track.min,
            Vec2::new(track.width() * progress, track.height()),
        ),
        CornerRadius::same(2),
        theme::CREAM,
    );
    painter.circle_filled(
        Pos2::new(track.left() + track.width() * progress, track.center().y),
        5.0,
        theme::CREAM,
    );
    ui.add_space(2.0);
    // Paint both ends into one fixed-height strip. A nested horizontal layout
    // here reserved the rest of the page's height on short phones, pushing the
    // chord diagrams below the screen.
    let (time_rect, _) = ui.allocate_exact_size(Vec2::new(width, 15.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        time_rect.left_center(),
        Align2::LEFT_CENTER,
        theme::format_time(time),
        theme::regular(11.0),
        theme::MUTED,
    );
    painter.text(
        time_rect.right_center(),
        Align2::RIGHT_CENTER,
        format!("−{}", theme::format_time((duration - time).max(0.0))),
        theme::regular(11.0),
        theme::MUTED,
    );
    if !(response.dragged() || response.clicked()) {
        return None;
    }
    let x = response.interact_pointer_pos()?.x;
    Some(((x - track.left()) / track.width()).clamp(0.0, 1.0) * duration)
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

/// Highlight weight for one beat cell.
///
/// The light arrives with the beat and stays until the last twelfth, then
/// crosses to the next cell. At the boundary the cell it crossed to has become
/// the active one at full weight, so the highlight only ever moves forwards.
/// Fading the new cell in and then re-lighting the old one was what made the
/// row jump back a cell and move forward again on every beat.
fn beat_highlight(index: i64, active: i64, progress: f32) -> f32 {
    const HANDOVER: f32 = 0.12;
    if index == active {
        1.0 - smoothstep(1.0 - HANDOVER, 1.0, progress)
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
    fn the_tempo_trim_moves_the_grid_within_bounds() {
        let mut analysis = Analysis {
            bpm: Some(104.0),
            ..Default::default()
        };
        assert_eq!(effective_bpm(&analysis), Some(104.0));
        analysis.bpm_offset = 3;
        assert_eq!(effective_bpm(&analysis), Some(107.0));
        analysis.bpm_offset = 1_000;
        assert_eq!(effective_bpm(&analysis), Some(MAX_BPM));
        analysis.bpm = None;
        assert_eq!(effective_bpm(&analysis), None);
    }

    #[test]
    fn the_shape_key_follows_transpose_and_capo() {
        let mut analysis = Analysis {
            key: Some("D".into()),
            ..Default::default()
        };
        assert_eq!(display_key(&analysis).as_deref(), Some("D"));
        analysis.transpose = 2;
        assert_eq!(display_key(&analysis).as_deref(), Some("E"));
        // A capo two frets up brings the shapes back to C, matching the
        // diagrams and the roman numerals.
        analysis.capo = 2;
        assert_eq!(display_key(&analysis).as_deref(), Some("D"));
        analysis.transpose = 0;
        assert_eq!(display_key(&analysis).as_deref(), Some("C"));
    }

    #[test]
    fn beat_highlight_hands_over_without_a_jump() {
        // The active cell carries the light from the very start of its beat.
        assert_eq!(beat_highlight(8, 8, 0.0), 1.0);
        assert_eq!(beat_highlight(8, 8, 0.5), 1.0);
        assert_eq!(beat_highlight(7, 8, 0.5), 0.0);
        assert_eq!(beat_highlight(9, 8, 0.5), 0.0);
        // It hands over to the next cell over the last twelfth, so the two are
        // equally lit half way through the handover.
        assert!((beat_highlight(8, 8, 0.94) - 0.5).abs() < 1.0e-6);
        assert!((beat_highlight(9, 8, 0.94) - 0.5).abs() < 1.0e-6);
        assert_eq!(beat_highlight(8, 8, 1.0), 0.0);
        assert_eq!(beat_highlight(9, 8, 1.0), 1.0);
        // Once the next beat has begun the light is on it, not back on the
        // cell it just left: the highlight never steps backwards.
        assert_eq!(beat_highlight(9, 9, 0.0), 1.0);
        assert_eq!(beat_highlight(8, 9, 0.0), 0.0);
        assert_eq!(beat_highlight(8, 9, 0.5), 0.0);
    }

    #[test]
    fn the_carousel_slides_right_to_left_on_a_chord_change() {
        // Forward: start on the old three chords and travel left by one, so the
        // next chord arrives from the right-hand column.
        let (anchor, start, moving) = carousel_slide_state(Some(3), 4, 0.0);
        assert!(moving, "a one-step change should animate");
        assert_eq!(anchor, 2);
        assert_eq!(start, 0.0);
        let (_, middle, _) = carousel_slide_state(Some(3), 4, 0.5);
        assert!(
            middle > 0.0 && middle < 1.0,
            "forward motion must slide left (positive offset), got {middle}"
        );
        let (settled_anchor, settled, moving) = carousel_slide_state(Some(3), 4, 1.0);
        assert!(!moving);
        assert_eq!(settled, 0.0);
        assert_eq!(settled_anchor, 3);

        // Backward: the strip starts where the old chords were and moves right.
        let (anchor, middle, moving) = carousel_slide_state(Some(4), 3, 0.5);
        assert!(moving);
        assert_eq!(anchor, 3);
        assert!(middle < 0.0, "rewinding must slide right, got {middle}");

        // A jump across the song snaps rather than sliding through every chord.
        let (anchor, offset, moving) = carousel_slide_state(Some(1), 7, 0.0);
        assert!(!moving);
        assert_eq!((anchor, offset), (6, 0.0));
    }

    #[test]
    fn the_carousel_shows_the_next_chord_in_the_song() {
        let analysis = Analysis {
            segments: vec![
                ChordSegment {
                    start: 0.0,
                    end: 2.0,
                    chord: "C".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 2.0,
                    end: 4.0,
                    chord: "G".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 4.0,
                    end: 6.0,
                    chord: "Am".into(),
                    confidence: 0.9,
                },
                ChordSegment {
                    start: 6.0,
                    end: 8.0,
                    chord: "F".into(),
                    confidence: 0.9,
                },
            ],
            duration: 8.0,
            ..Default::default()
        };
        assert_eq!(
            carousel_chords(&analysis, 1.0).map(|(_, chords)| chords),
            Some(("C".into(), "C".into(), "G".into()))
        );
        // The song order decides the next chord, not a cycle of unique chords.
        assert_eq!(
            carousel_chords(&analysis, 5.0).map(|(_, chords)| chords),
            Some(("G".into(), "Am".into(), "F".into()))
        );
        assert_eq!(
            carousel_chords(&analysis, 7.0).map(|(_, chords)| chords),
            Some(("Am".into(), "F".into(), "F".into()))
        );
    }
}
