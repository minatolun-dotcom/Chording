//! The song view: key and tempo, the overlay play/pause on the waveform, and a
//! beat-synced timeline with the chords overlaid exactly where they enter. This
//! is the screen the original app opens a song into.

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
    let Some(analysis) = app.analysis.take() else {
        analyse_state(app, ui, &entry);
        return;
    };

    // Stage Light: the chord being played is the hero. Everything else sits
    // under it in support, so the eye lands on the chord first.
    hero(ui, &analysis, app.cursor_time);

    // While a chord is being corrected, the editor takes the timeline's place.
    let editing = app.editing_segment.is_some();
    let mut edit_request = None;
    let mut outcome = None;
    if !editing {
        let cursor = app.cursor_time;
        let pending = app.waveform_pending();
        let mut state = TimelineState {
            offset: &mut app.timeline_offset,
            follow: &mut app.follow_cursor,
            momentum: &mut app.timeline_momentum,
            playing: app.player.is_playing(),
        };
        outcome = timeline_card(ui, &analysis, &app.waveform, cursor, pending, &mut state);
    }

    // The analysis lives in `app` for persistence, so put it back after the
    // timeline has borrowed it.
    app.analysis = Some(analysis);

    match outcome {
        Some(TimelineOutcome::Seek(time)) => app.seek_playback(time),
        Some(TimelineOutcome::Jog { time, rate }) => app.jog_playback(time, rate),
        Some(TimelineOutcome::JogEnd(time)) => app.end_jog(time),
        Some(TimelineOutcome::Scrub(time)) => app.scrub_to(time),
        Some(TimelineOutcome::EditChord(index)) => edit_request = Some(index),
        None => {}
    }

    if editing {
        chord_editor(app, ui);
        ui.add_space(8.0);
    }

    let cursor = app.cursor_time;
    let playing = app.player.is_playing();
    let mut toggle_play = false;
    if let Some(analysis) = app.analysis.as_ref() {
        toggle_play = transport(ui, analysis, cursor, playing);
        diagram_row(ui, analysis, cursor);
    }
    if toggle_play {
        app.toggle_play();
    }

    let mut changed = false;
    let mut undo = false;
    if let Some(mut analysis) = app.analysis.take() {
        if is_dirty(&analysis) || !app.undo_chords.is_empty() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if is_dirty(&analysis) && quiet_text(ui, "Reset", theme::CREAM_DIM).clicked() {
                    analysis.transpose = 0;
                    analysis.capo = 0;
                    analysis.bpm_offset = 0;
                    changed = true;
                }
                if !app.undo_chords.is_empty() && quiet_text(ui, "Undo fix", theme::MUTED).clicked()
                {
                    undo = true;
                }
            });
        }
        changed |= practice_bar(ui, &mut analysis);
        app.analysis = Some(analysis);
    }
    if undo {
        app.undo_chord_edit();
        ui.ctx().request_repaint();
    }
    if changed {
        app.save_analysis();
    }
    if let Some(index) = edit_request {
        app.begin_chord_edit(index);
        ui.ctx().request_repaint();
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

/// The Stage Light hero: the chord being played, lit by a soft spotlight,
/// with the key, tempo and capo as a quiet line under it and four beat dots.
fn hero(ui: &mut egui::Ui, analysis: &Analysis, cursor: Option<f32>) {
    let width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 184.0), Sense::hover());
    let painter = ui.painter();
    let center_x = rect.center().x;

    // A soft spotlight behind the chord, built from stacked translucent discs
    // so it reads as a glow rather than a hard circle.
    let glow_center = Pos2::new(center_x, rect.top() + 74.0);
    for step in 0..12 {
        let radius = 150.0 - step as f32 * 10.0;
        painter.circle_filled(glow_center, radius, alpha(theme::CREAM, 4));
    }

    let index = segment_index_at(analysis, cursor.unwrap_or(0.0));
    let chord = index
        .and_then(|index| analysis.segments.get(index))
        .map(|segment| shown_chord(analysis, &segment.chord))
        .unwrap_or_else(|| "—".to_string());

    let t = chord_pulse(ui, egui::Id::unique("stage_hero_pulse"), index, &chord);
    let scale = bump_scale(t);
    let opacity = 0.55 + 0.45 * ease_out_cubic(t);

    painter.text(
        Pos2::new(center_x, rect.top() + 12.0),
        Align2::CENTER_CENTER,
        "NOW PLAYING",
        theme::medium(10.5),
        theme::MUTED,
    );

    // Long chord names shrink to fit the phone instead of running off the edge.
    let max_width = rect.width() - 32.0;
    let base_size = match chord.chars().count() {
        0..=2 => 122.0,
        3 => 102.0,
        4 => 84.0,
        _ => 68.0,
    };
    let mut size = base_size * scale;
    let mut galley = painter.layout_no_wrap(chord.clone(), theme::bold(size), theme::CREAM);
    if galley.size().x > max_width {
        size *= max_width / galley.size().x;
        galley = painter.layout_no_wrap(chord.clone(), theme::bold(size), theme::CREAM);
    }
    let chord_center = Pos2::new(center_x, rect.top() + 78.0);
    let pos = chord_center - galley.size() * 0.5;
    // A faint drop shadow under the glyphs gives the spotlight some depth.
    painter.galley(
        pos + Vec2::new(0.0, 10.0),
        galley.clone(),
        alpha(theme::CREAM, (18.0 * opacity) as u8),
    );
    painter.galley(pos, galley, alpha(theme::CREAM, (255.0 * opacity) as u8));

    // Key, tempo and capo as one quiet line.
    let mut items: Vec<(String, String)> = Vec::new();
    if let Some(key) = display_key(analysis) {
        items.push(("Key".to_string(), key));
    }
    let bpm = effective_bpm(analysis)
        .map(|bpm| format!("{bpm:.0} BPM"))
        .unwrap_or_else(|| "—".to_string());
    items.push((String::new(), bpm));
    let capo = if analysis.capo == 0 {
        "Off".to_string()
    } else {
        analysis.capo.to_string()
    };
    items.push(("Capo".to_string(), capo));
    paint_meta_line(painter, Pos2::new(center_x, rect.top() + 142.0), &items);

    // Four beat dots: the active one lights up and hands over smoothly.
    let active = cursor.and_then(|time| active_beat_at(analysis, time));
    let gap = 14.0;
    let start_x = center_x - gap * 1.5;
    let dots_y = rect.top() + 168.0;
    for dot in 0..4 {
        let weight = active.map_or(0.0, |(index, progress)| {
            let current = index.rem_euclid(4);
            if dot == current {
                1.0 - smoothstep(0.88, 1.0, progress)
            } else if dot == (current + 1).rem_euclid(4) {
                smoothstep(0.88, 1.0, progress)
            } else {
                0.0
            }
        });
        let radius = 3.0 + 1.6 * weight;
        painter.circle_filled(
            Pos2::new(start_x + dot as f32 * gap, dots_y),
            radius,
            theme::blend(theme::LINE, theme::CYAN, weight),
        );
    }
}

/// One line of label/value pairs separated by small dots, centred on `center`.
fn paint_meta_line(painter: &egui::Painter, center: Pos2, items: &[(String, String)]) {
    let font = theme::medium(11.5);
    let mut measured = Vec::with_capacity(items.len());
    let mut total = 0.0;
    for (label, value) in items {
        let label_galley = (!label.is_empty())
            .then(|| painter.layout_no_wrap(label.clone(), font.clone(), theme::MUTED));
        let value_galley = painter.layout_no_wrap(value.clone(), font.clone(), theme::CREAM_DIM);
        let label_width = label_galley
            .as_ref()
            .map_or(0.0, |galley| galley.size().x + 4.0);
        let width = label_width + value_galley.size().x;
        measured.push((label_galley, value_galley, label_width, width));
        total += width;
    }
    let dot_gap = 18.0;
    total += dot_gap * items.len().saturating_sub(1) as f32;
    let mut x = center.x - total * 0.5;
    for (index, (label_galley, value_galley, label_width, width)) in
        measured.into_iter().enumerate()
    {
        if let Some(label_galley) = label_galley {
            let height = label_galley.size().y;
            painter.galley(
                Pos2::new(x, center.y - height * 0.5),
                label_galley,
                theme::MUTED,
            );
        }
        let value_height = value_galley.size().y;
        painter.galley(
            Pos2::new(x + label_width, center.y - value_height * 0.5),
            value_galley,
            theme::CREAM_DIM,
        );
        x += width;
        if index + 1 < items.len() {
            painter.circle_filled(Pos2::new(x + dot_gap * 0.5, center.y), 1.5, theme::LINE);
            x += dot_gap;
        }
    }
}

/// What the last chord pulse showed, so a new chord can restart the bump.
#[derive(Clone, Default)]
struct Pulse {
    key: Option<(Option<usize>, String)>,
    changed_at: f64,
}

/// Progress of the chord-change bump, from 0 to 1. A new chord restarts it.
fn chord_pulse(ui: &egui::Ui, id: egui::Id, index: Option<usize>, chord: &str) -> f32 {
    let now = ui.input(|input| input.time);
    let elapsed = ui.ctx().data_mut(|data| {
        let pulse = data.get_temp_mut_or_insert_with(id, Pulse::default);
        let key = (index, chord.to_owned());
        if pulse.key.as_ref() != Some(&key) {
            pulse.key = Some(key);
            pulse.changed_at = now;
        }
        (now - pulse.changed_at) as f32
    });
    let t = (elapsed / 0.30).clamp(0.0, 1.0);
    if t < 1.0 {
        ui.ctx().request_repaint();
    }
    t
}

fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

/// A small pop: starts at 0.96, overshoots a little, and settles at 1.
fn bump_scale(t: f32) -> f32 {
    let overshoot = (t * (1.0 - t) * 4.0).powi(2) * 0.045;
    0.96 + 0.04 * ease_out_cubic(t) + overshoot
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

/// The beat under `time` and how far into it the audio clock is.
fn active_beat_at(analysis: &Analysis, time: f32) -> Option<(i64, f32)> {
    let bpm = effective_bpm(analysis)?;
    if bpm <= 0.0 {
        return None;
    }
    let beat_period = 60.0 / bpm;
    let phase = analysis.beat_phase.unwrap_or(0.0);
    let beats = (time - phase) / beat_period;
    let index = beats.floor() as i64;
    (index >= 0).then(|| (index, beats - index as f32))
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

/// The three chord shapes around the playhead: previous, current and next.
/// The current card is larger and brighter, so the shape to play reads first.
fn diagram_row(ui: &mut egui::Ui, analysis: &Analysis, cursor: Option<f32>) {
    let Some((index, (previous, current, next))) = carousel_chords(analysis, cursor.unwrap_or(0.0))
    else {
        return;
    };
    let open_notes = theme::tuning_notes("guitar");
    let width = ui.available_width().max(120.0);
    let gap = 8.0;
    let side_width = ((width - gap * 2.0) / 3.16).max(64.0);
    let now_width = side_width * 1.16;
    let side_height = 134.0;
    let now_height = 146.0;
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, now_height), Sense::hover());

    let side_color = theme::blend(theme::BG, theme::SURFACE, 0.52);
    let now_color = theme::blend(theme::SURFACE, theme::SURFACE_2, 0.86);
    let shown_current = shown_chord(analysis, &current);
    let t = chord_pulse(
        ui,
        egui::Id::unique("stage_diagram_pulse"),
        Some(index),
        &shown_current,
    );
    let bump = bump_scale(t);
    let opacity = 0.55 + 0.45 * ease_out_cubic(t);

    let cards = [
        (
            row.left(),
            side_width,
            side_height,
            "Prev",
            &previous,
            false,
        ),
        (
            row.left() + side_width + gap,
            now_width,
            now_height,
            "Now",
            &current,
            true,
        ),
        (
            row.right() - side_width,
            side_width,
            side_height,
            "Next",
            &next,
            false,
        ),
    ];

    for (left, card_width, card_height, tag, chord, is_now) in cards {
        let card = Rect::from_min_size(
            Pos2::new(left, row.bottom() - card_height),
            Vec2::new(card_width, card_height),
        );
        let painter = ui.painter().clone();
        if is_now {
            painter.rect_filled(
                card.translate(Vec2::new(0.0, 5.0)),
                CornerRadius::same(16),
                egui::Color32::from_black_alpha(34),
            );
        }
        painter.rect_filled(
            card,
            CornerRadius::same(16),
            if is_now { now_color } else { side_color },
        );
        painter.rect_stroke(
            card,
            CornerRadius::same(16),
            Stroke::new(
                1.0,
                if is_now {
                    alpha(theme::CREAM, 61)
                } else {
                    alpha(theme::MUTED, 26)
                },
            ),
            egui::StrokeKind::Inside,
        );
        let tag_y = card.top() + if is_now { 15.0 } else { 14.0 };
        let chord_y = card.top() + if is_now { 35.0 } else { 32.0 };
        painter.text(
            Pos2::new(card.center().x, tag_y),
            Align2::CENTER_CENTER,
            tag,
            theme::medium(10.0),
            theme::MUTED,
        );
        let shown = shown_chord(analysis, chord);
        painter.text(
            Pos2::new(card.center().x, chord_y),
            Align2::CENTER_CENTER,
            &shown,
            if is_now {
                theme::semibold(18.0 * bump)
            } else {
                theme::semibold(15.0)
            },
            if is_now {
                alpha(theme::CREAM, (255.0 * opacity) as u8)
            } else {
                theme::CREAM
            },
        );
        let board_size = if is_now {
            Vec2::new(86.0 * bump, 96.0 * bump)
        } else {
            Vec2::new(76.0, 88.0)
        };
        let board = Rect::from_center_size(
            Pos2::new(
                card.center().x,
                chord_y + if is_now { 12.0 } else { 10.0 } + board_size.y * 0.5,
            ),
            board_size,
        );
        let fingering = dictionary::fingering(&shown, "guitar");
        theme::draw_fretboard(&painter, board, fingering.as_ref(), &open_notes);
    }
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
    /// A drag while the song plays: move the playhead to `time` and let the
    /// audio follow the swipe `rate` (song seconds per wall second).
    Jog { time: f32, rate: f32 },
    /// The jogging finger lifted: settle the audio at `time` at normal speed.
    JogEnd(f32),
    /// The timeline scrolled while paused: move the cursor under the needle
    /// without touching playback.
    Scrub(f32),
}

/// The timeline section: a small header with the current time, then the
/// waveform and beat strip inside one soft card. Tapping the waveform seeks;
/// tapping a beat opens that chord for correction.
fn timeline_card(
    ui: &mut egui::Ui,
    analysis: &Analysis,
    waveform: &[f32],
    cursor: Option<f32>,
    waveform_pending: bool,
    state: &mut TimelineState<'_>,
) -> Option<TimelineOutcome> {
    let duration = analysis.duration.max(1.0);
    let time = cursor.unwrap_or(0.0).clamp(0.0, duration);
    let width = ui.available_width().max(120.0);

    // Section header: "Timeline" on the left, current / total on the right.
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        head.left_center(),
        Align2::LEFT_CENTER,
        "Timeline",
        theme::medium(11.5),
        theme::MUTED,
    );
    let total = painter.layout_no_wrap(
        format!(" / {}", theme::format_time(duration)),
        theme::regular(11.5),
        theme::MUTED,
    );
    let current =
        painter.layout_no_wrap(theme::format_time(time), theme::semibold(11.5), theme::INK);
    let total_width = total.size().x;
    let current_width = current.size().x;
    painter.galley(
        Pos2::new(
            head.right() - total_width,
            head.center().y - total.size().y * 0.5,
        ),
        total,
        theme::MUTED,
    );
    painter.galley(
        Pos2::new(
            head.right() - total_width - current_width,
            head.center().y - current.size().y * 0.5,
        ),
        current,
        theme::INK,
    );
    ui.add_space(2.0);

    // The wave card.
    let card_height = CANVAS_HEIGHT + 26.0;
    let (card, _) = ui.allocate_exact_size(Vec2::new(width, card_height), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(card, CornerRadius::same(20), wave_card_color());
    painter.rect_stroke(
        card,
        CornerRadius::same(20),
        Stroke::new(1.0, alpha(theme::CREAM, 24)),
        egui::StrokeKind::Inside,
    );
    let inner = card.shrink2(Vec2::new(14.0, 13.0));
    let mut outcome = None;
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        outcome = timeline_canvas(ui, analysis, waveform, cursor, waveform_pending, state);
    });
    // The child ends at the canvas, one card inset above the card's bottom.
    // Put that inset back so the transport starts under the card.
    ui.add_space(13.0);
    outcome
}

fn wave_card_color() -> egui::Color32 {
    theme::blend(theme::SURFACE, theme::SURFACE_2, 0.55)
}

/// The waveform and beat strip. Every layer shares the same camera offset, so
/// the whole picture moves together with the playhead.
fn timeline_canvas(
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

    let painter = ui.painter_at(canvas);
    let card_color = wave_card_color();

    let x_of = |time: f32| inner.left() + (time - offset) * px_per_sec;
    // Keep the detected downbeat as given: wrapping it into one beat would
    // keep the lines in place but shift which one is drawn as a bar.
    let phase = analysis.beat_phase.unwrap_or(0.0);
    // The beat under the playhead and how far into it the audio clock is.
    // Driving this from the cursor rather than wall time keeps the highlight
    // on the beat the ear hears, including while scrubbing or jogging.
    let active_beat = cursor.and_then(|time| active_beat_at(analysis, time));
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
                color: alpha(theme::CREAM, 110),
                width: 2.0,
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
                    color: theme::CREAM,
                    width: 2.0,
                },
            );
        }
    }

    // Beat strip: one cell per beat, labelled with the chord that sounds in
    // it, so the harmonic rhythm is visible at a glance. The active cell is
    // filled cream, like the chord card in the Stage Light design.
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
            let cell = Rect::from_min_max(
                Pos2::new(left + 0.5, strip.top() + 1.5),
                Pos2::new(right - 0.5, strip.bottom() - 1.5),
            );
            // The beat being heard is lit from the audio clock. Its weight
            // crosses over to the neighbouring cell at the boundary, so the
            // highlight arrives with the beat instead of jumping frames.
            let weight = active_beat.map_or(0.0, |(active, progress)| {
                beat_highlight(index, active, progress)
            });
            let base = theme::blend(card_color, theme::INK, 0.05);
            painter.rect_filled(
                cell,
                CornerRadius::same(7),
                theme::blend(base, theme::CREAM, weight),
            );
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
            // chord. The active beat always shows its chord, so a held chord
            // still reads while it is the one sounding.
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
                theme::blend(theme::MUTED, theme::NAVY, weight),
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

    // A tap on a beat opens that chord for correction; a tap on the waveform
    // seeks to that point.
    if response.clicked()
        && let Some(position) = response.interact_pointer_pos()
    {
        let time = (offset + (position.x - inner.left()) / px_per_sec).clamp(0.0, duration);
        if strip.contains(position) {
            if let Some(index) = segment_index_at(analysis, time) {
                outcome = Some(TimelineOutcome::EditChord(index));
            }
        } else if wave.contains(position) {
            outcome = Some(TimelineOutcome::Seek(time));
        }
    }

    outcome
}

/// The transport row: elapsed time on the left, the play button in the centre
/// and time left on the right. Returns true when the play button was tapped.
fn transport(ui: &mut egui::Ui, analysis: &Analysis, cursor: Option<f32>, playing: bool) -> bool {
    let duration = analysis.duration.max(1.0);
    let time = cursor.unwrap_or(0.0).clamp(0.0, duration);
    let width = ui.available_width().max(120.0);
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::hover());
    let painter = ui.painter();

    painter.text(
        Pos2::new(row.left(), row.center().y - 7.0),
        Align2::LEFT_CENTER,
        theme::format_time(time),
        theme::semibold(13.0),
        theme::INK,
    );
    painter.text(
        Pos2::new(row.left(), row.center().y + 9.0),
        Align2::LEFT_CENTER,
        "elapsed",
        theme::regular(10.5),
        theme::MUTED,
    );
    painter.text(
        Pos2::new(row.right(), row.center().y - 7.0),
        Align2::RIGHT_CENTER,
        format!("−{}", theme::format_time((duration - time).max(0.0))),
        theme::semibold(13.0),
        theme::INK,
    );
    painter.text(
        Pos2::new(row.right(), row.center().y + 9.0),
        Align2::RIGHT_CENTER,
        "left",
        theme::regular(10.5),
        theme::MUTED,
    );

    let center = row.center();
    let play_rect = Rect::from_center_size(center, Vec2::splat(56.0));
    let id = ui.make_persistent_id("transport_play");
    let response = ui
        .interact(play_rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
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
    let radius = 28.0 * scale;
    // A soft shadow under the disc, then the cream face.
    painter.circle_filled(
        center + Vec2::new(0.0, 4.0),
        radius * 1.02,
        egui::Color32::from_black_alpha(70),
    );
    painter.circle_filled(center, radius, theme::CREAM);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(1.0, alpha(egui::Color32::WHITE, 40)),
    );
    theme::draw_icon(
        painter,
        if playing { Icon::Pause } else { Icon::Play },
        Rect::from_center_size(center, Vec2::splat(22.0 * scale)),
        theme::NAVY,
    );
    response.clicked()
}

/// The bottom practice bar: transpose, capo and tempo, each with a one-step
/// minus and plus. Tapping a value resets that control.
fn practice_bar(ui: &mut egui::Ui, analysis: &mut Analysis) -> bool {
    let mut changed = false;
    let width = ui.available_width().max(120.0);
    let (rule, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rule, 0.0, alpha(theme::MUTED, 34));
    ui.add_space(8.0);
    let gap = 8.0;
    let column = ((width - gap * 2.0) / 3.0).max(72.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.allocate_ui_with_layout(
            Vec2::new(column, 52.0),
            Layout::top_down(Align::Center),
            |ui| {
                ui.set_width(column);
                let value = signed(analysis.transpose);
                match compact_stepper(
                    ui,
                    "Transpose",
                    &value,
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
                let bpm = effective_bpm(analysis);
                let value = bpm
                    .map(|bpm| format!("{bpm:.0}"))
                    .unwrap_or_else(|| "—".to_string());
                let can_decrease = bpm.is_some_and(|bpm| bpm > MIN_BPM);
                let can_increase = bpm.is_some_and(|bpm| bpm < MAX_BPM);
                match compact_stepper(ui, "BPM", &value, can_decrease, can_increase) {
                    Some(Step::By(delta)) => {
                        if let Some(current) = bpm {
                            let next = (current + delta as f32).clamp(MIN_BPM, MAX_BPM);
                            if next != current {
                                analysis.bpm_offset += delta;
                                changed = true;
                            }
                        }
                    }
                    Some(Step::Reset) => {
                        if analysis.bpm_offset != 0 {
                            analysis.bpm_offset = 0;
                            changed = true;
                        }
                    }
                    None => {}
                }
            },
        );
    });
    changed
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

/// Colour and bar thickness for one pass of the waveform.
struct WaveStyle {
    color: egui::Color32,
    width: f32,
}

/// A waveform drawn as individual vertical lines: one slim rounded bar per
/// bucket, mirrored around the centre line. It reads like a player instead of
/// a filled chart.
fn paint_wave(
    painter: &egui::Painter,
    band: Rect,
    waveform: &[f32],
    duration: f32,
    offset: f32,
    px_per_sec: f32,
    style: WaveStyle,
) {
    const SPACING: f32 = 4.0;
    let columns = (band.width() / SPACING).ceil().max(8.0) as usize;
    let raw: Vec<f32> = (0..columns)
        .map(|column| {
            let x = band.left() + (column as f32 + 0.5) * band.width() / columns as f32;
            let time = offset + (x - band.left()) / px_per_sec;
            wave_at(waveform, duration, time).powf(0.72)
        })
        .collect();
    let middle = band.center().y;
    let half = band.height() * 0.44;
    // A three-tap pass turns noisy peak buckets into a readable contour.
    let amplitudes: Vec<f32> = (0..columns)
        .map(|column| {
            (raw[column.saturating_sub(1)] * 0.25
                + raw[column] * 0.5
                + raw[(column + 1).min(columns - 1)] * 0.25)
                * half
        })
        .collect();
    let radius = CornerRadius::same((style.width * 0.5).round() as u8);
    for column in 0..columns {
        let center_x = band.left() + (column as f32 + 0.5) * band.width() / columns as f32;
        let amplitude = amplitudes[column].max(1.0);
        let bar = Rect::from_min_max(
            Pos2::new(center_x - style.width * 0.5, middle - amplitude),
            Pos2::new(center_x + style.width * 0.5, middle + amplitude),
        );
        painter.rect_filled(bar, radius, style.color);
    }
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
