//! The tuner.
//!
//! The layout follows open-guitar-tuner, dressed in the Chording palette:
//! deep navy ground, slate panels, cream for anything active and cyan when a
//! string is in tune. The six strings along the bottom are drawn at true
//! relative gauges in the thumb zone. The active string is the meter: it
//! ripples at a speed that follows the deviation, and it stands straight when
//! in tune.

use crate::app::ChordaiApp;
use eframe::egui;

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    // The old dial is kept behind a build flag so the redesign can be compared
    // against what shipped before it.
    #[cfg(feature = "revert-to-old-design")]
    old_design::show_tuner(app, ui);
    #[cfg(not(feature = "revert-to-old-design"))]
    modern::show(app, ui);
}

#[cfg(not(feature = "revert-to-old-design"))]
mod modern {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use eframe::egui::{
        self, Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Sense, Shape,
        Stroke, StrokeKind, Vec2,
    };

    use crate::android::MicPermission;
    use crate::app::ChordaiApp;
    use crate::tuner::{INSTRUMENTS, TunerMenu, frequencies, note_letter, note_octave};
    use crate::ui::theme;

    // Page, panel and readout colours from the app palette.
    const CASE_DEEP: Color32 = theme::BG_DEEP;
    const CASE_GLOW: Color32 = theme::SURFACE;
    const FELT: Color32 = theme::SURFACE;
    const FELT_EDGE: Color32 = theme::LINE;
    const NICKEL: Color32 = theme::INK;
    const NICKEL_DIM: Color32 = theme::MUTED;
    const NICKEL_FAINT: Color32 = Color32::from_rgb(0x52, 0x66, 0x7A);
    const BRASS: Color32 = theme::CREAM;
    const BRASS_BRIGHT: Color32 = theme::CREAM;
    const MINT: Color32 = theme::CYAN;
    const INK_ON_BRASS: Color32 = theme::NAVY;

    /// Cents within which a string counts as in tune.
    const IN_TUNE_CENTS: f32 = 5.0;
    /// Full-scale deflection of the meter, in cents.
    const METER_RANGE_CENTS: f32 = 50.0;
    /// In pinned mode, being further off than this means another string.
    const WRONG_STRING_CENTS: f32 = 150.0;
    const TAU: f32 = std::f32::consts::TAU;

    /// String gauges in inches, low to high. They set the drawn line weights so
    /// each string reads as its own gauge.
    fn gauges_for(instrument: usize) -> &'static [f32] {
        match instrument {
            // Bass E1-A1-D2-G2.
            1 => &[0.105, 0.085, 0.065, 0.045],
            // Ukulele G4-C4-E4-A4.
            2 => &[0.024, 0.032, 0.026, 0.020],
            // Violin G3-D4-A4-E5.
            3 => &[0.042, 0.030, 0.023, 0.017],
            // Guitar E2-A2-D3-G3-B3-E4, standard light set.
            _ => &[0.046, 0.036, 0.026, 0.017, 0.013, 0.010],
        }
    }

    /// How many lowest strings carry a winding.
    fn wound_count(instrument: usize) -> usize {
        match instrument {
            1 => 4,
            _ => 3,
        }
    }

    fn mono(size: f32) -> FontId {
        FontId::new(size, FontFamily::Monospace)
    }

    fn alpha(color: Color32, alpha: u8) -> Color32 {
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    }

    fn with_alpha(color: Color32, opacity: f32) -> Color32 {
        let alpha = (color.a() as f32 * opacity.clamp(0.0, 1.0)).round() as u8;
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    }

    /// Ease a state change, or snap to it when animations are off.
    fn animate_to(ui: &egui::Ui, id: egui::Id, value: bool, seconds: f32) -> f32 {
        if ui.style().animation_time > 0.0 {
            ui.ctx().animate_bool_with_time(id, value, seconds)
        } else if value {
            1.0
        } else {
            0.0
        }
    }

    /// Everything the screen draws for one frame.
    #[derive(Clone, Copy)]
    struct View {
        scale: f32,
        notes: &'static [&'static str],
        gauges: &'static [f32],
        wound: usize,
        active: usize,
        pinned: Option<usize>,
        has_signal: bool,
        tuned: bool,
        cents: f32,
        detected: Option<f32>,
        target_hz: f32,
        marker: f32,
        phase: f32,
    }

    /// Spring and wave state that survives between frames.
    struct Anim {
        marker: f32,
        velocity: f32,
        phase: f32,
        at: f64,
    }

    impl Default for Anim {
        fn default() -> Self {
            Self {
                marker: 0.0,
                velocity: 0.0,
                phase: 0.0,
                at: 0.0,
            }
        }
    }

    pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let scale = (width / 390.0).clamp(0.8, 1.2);
        let frame = ui.max_rect();
        paint_background(ui.painter(), frame);

        let gutter = 20.0 * scale;
        let top_pad = app.insets.top as f32 + 12.0 * scale;
        let bottom_pad = 12.0 * scale;
        let inner = Rect::from_min_max(
            Pos2::new(frame.left() + gutter, frame.top() + top_pad),
            Pos2::new(frame.right() - gutter, frame.bottom() - bottom_pad),
        );

        let header_h = 22.0 * scale;
        let header = Rect::from_min_size(inner.min, Vec2::new(inner.width(), header_h));
        header_row(app, ui, header, scale);

        // Bottom blocks: string rows sit in the thumb zone, controls below.
        let controls_h = (48.0 * scale).max(44.0);
        let controls = Rect::from_min_size(
            Pos2::new(inner.left(), inner.bottom() - controls_h),
            Vec2::new(inner.width(), controls_h),
        );
        let row_h = (44.0 * scale).max(44.0);
        let strings_h = row_h * 6.0;
        let strings = Rect::from_min_size(
            Pos2::new(inner.left(), controls.top() - 12.0 * scale - strings_h),
            Vec2::new(inner.width(), strings_h),
        );
        let readout = Rect::from_min_max(
            Pos2::new(inner.left(), header.bottom() + 8.0 * scale),
            Pos2::new(inner.right(), strings.top()),
        );

        let reading = app.tuner.reading;
        let target = app.tuner.target;
        // A reading left over from another tuning would name the wrong note.
        let shown = reading.filter(|reading| target.is_none_or(|target| reading.string == target));
        let has_signal = shown.is_some();
        let cents = shown.map(|reading| reading.cents).unwrap_or(0.0);
        let tuned = has_signal && cents.abs() <= IN_TUNE_CENTS;
        let notes = app.tuner.notes();
        let active = shown
            .map(|reading| reading.string)
            .or(target)
            .or(app.tuner.last_string)
            .unwrap_or(0)
            .min(notes.len().saturating_sub(1));
        let target_hz = frequencies(app.tuner.instrument, app.tuner.preset)[active];

        let animate = ui.style().animation_time > 0.0;
        let now = ui.input(|input| input.time);
        let state = anim_state(ui);
        let mut anim = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let dt = if anim.at > 0.0 {
            (now - anim.at).clamp(0.0, 1.0 / 30.0) as f32
        } else {
            0.0
        };
        anim.at = now;
        let marker_target = cents.clamp(-METER_RANGE_CENTS * 1.15, METER_RANGE_CENTS * 1.15);
        if animate {
            // Sub-stepping keeps the spring stable if a frame arrives late.
            let steps = ((dt / 0.016).ceil() as usize).clamp(1, 3);
            let step = dt / steps as f32;
            for _ in 0..steps {
                let accel = 180.0 * (marker_target - anim.marker) - 24.0 * anim.velocity;
                anim.velocity += accel * step;
                anim.marker += anim.velocity * step;
            }
            // The wave drifts sharp one way and flat the other, faster the
            // further out the note is. In tune the drift is zero.
            if has_signal {
                let drift_hz = cents.clamp(-METER_RANGE_CENTS, METER_RANGE_CENTS) * 0.09;
                anim.phase += drift_hz * dt * TAU;
            }
        } else {
            // Previews and reduced motion show the settled position.
            anim.marker = marker_target;
            anim.velocity = 0.0;
        }
        let marker = anim.marker;
        let phase = anim.phase;
        let moving =
            animate && ((marker_target - anim.marker).abs() > 0.05 || anim.velocity.abs() > 0.05);
        drop(anim);
        if animate && (has_signal || moving) {
            ui.ctx().request_repaint_after(Duration::from_millis(16));
        }

        let view = View {
            scale,
            notes,
            gauges: gauges_for(app.tuner.instrument),
            wound: wound_count(app.tuner.instrument),
            active,
            pinned: target,
            has_signal,
            tuned,
            cents,
            detected: shown.map(|reading| reading.frequency),
            target_hz,
            marker,
            phase,
        };

        readout_view(ui, readout, &view);
        if let Some(index) = strings_view(ui, strings, &view) {
            let pinned = app.tuner.target == Some(index);
            if pinned {
                app.tuner.select(None);
            } else {
                app.tuner.select(Some(index));
                // A tapped string sounds its reference pitch straight away.
                crate::tone::play(frequencies(app.tuner.instrument, app.tuner.preset)[index]);
            }
        }
        let (instrument_pill, tuning_pill) = controls_view(app, ui, controls, scale);
        match app.tuner.menu {
            Some(TunerMenu::Instruments) => picker_menu(app, ui, scale, instrument_pill),
            Some(TunerMenu::Tunings) => picker_menu(app, ui, scale, tuning_pill),
            None => {}
        }
    }

    fn anim_state(ui: &egui::Ui) -> Arc<Mutex<Anim>> {
        let id = ui.make_persistent_id("tuner_anim");
        ui.data_mut(|data| {
            data.get_temp_mut_or_insert_with::<Arc<Mutex<Anim>>>(id, || {
                Arc::new(Mutex::new(Anim::default()))
            })
            .clone()
        })
    }

    /// Deep navy ground with a soft pool of lighter slate behind the readout.
    fn paint_background(painter: &Painter, rect: Rect) {
        painter.rect_filled(rect, 0.0, theme::BG);
        let glow_bottom = (rect.top() + rect.height() * 0.55).min(rect.bottom());
        let mut mesh = egui::Mesh::default();
        let base = mesh.vertices.len() as u32;
        for (pos, color) in [
            (rect.left_top(), CASE_GLOW),
            (rect.right_top(), CASE_GLOW),
            (Pos2::new(rect.right(), glow_bottom), theme::BG),
            (Pos2::new(rect.left(), glow_bottom), theme::BG),
        ] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv: egui::epaint::WHITE_UV,
                color,
            });
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
        painter.add(Shape::mesh(mesh));
    }

    fn header_row(app: &mut ChordaiApp, ui: &egui::Ui, rect: Rect, scale: f32) {
        let painter = ui.painter().clone();
        let instrument = INSTRUMENTS[app.tuner.instrument.min(INSTRUMENTS.len() - 1)]
            .label
            .to_uppercase();
        painter.text(
            Pos2::new(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            format!("{instrument} TUNER"),
            theme::semibold((13.5 * scale).max(12.0)),
            NICKEL_DIM,
        );

        let (label, colour, needs_mic) = match app.tuner.mic {
            MicPermission::Granted => ("LISTENING", BRASS, false),
            MicPermission::Unknown => ("ENABLE MIC", BRASS, true),
            MicPermission::Denied => ("TRY AGAIN", BRASS, true),
            MicPermission::Unavailable => ("NO MIC", NICKEL_FAINT, false),
        };
        let now = ui.input(|input| input.time) as f32;
        let text = painter.layout_no_wrap(label.to_owned(), mono((11.0 * scale).max(10.0)), colour);
        let text_x = rect.right() - text.size().x;
        let radius = 2.5 * scale;
        let dot_x = text_x - 6.0 * scale - radius;
        let status = Rect::from_min_max(
            Pos2::new(dot_x - radius - 6.0 * scale, rect.top()),
            Pos2::new(rect.right(), rect.bottom()),
        );
        let hover = ui.ctx().animate_bool_with_time(
            ui.make_persistent_id("tuner_mic_hover"),
            needs_mic && ui.rect_contains_pointer(status),
            0.14,
        );
        ui.painter().galley(
            Pos2::new(text_x, rect.center().y - text.size().y * 0.5),
            text,
            if needs_mic {
                theme::blend(colour, theme::INK, hover * 0.6)
            } else {
                colour
            },
        );
        let dot_colour = if colour == BRASS && !needs_mic {
            // Two-second ease in and out between full and dim.
            let pulse = ((now * std::f32::consts::PI).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            alpha(colour, (255.0 * (0.25 + 0.75 * pulse)).round() as u8)
        } else {
            colour
        };
        ui.painter()
            .circle_filled(Pos2::new(dot_x, rect.center().y), radius, dot_colour);
        if needs_mic {
            let response = ui.interact(
                status,
                ui.make_persistent_id("tuner_enable_mic"),
                Sense::click(),
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                app.request_microphone();
            }
        }
    }

    fn readout_view(ui: &egui::Ui, rect: Rect, view: &View) {
        let painter = ui.painter().clone();
        let scale = view.scale;

        let note_size = (rect.width() * 0.27).clamp(72.0, 136.0);
        let octave_size = (note_size * 0.24).clamp(14.0, 26.0);
        let meter_h = (rect.height() * 0.16).clamp(56.0 * scale, 78.0 * scale);
        let guidance_size = (rect.width() * 0.045).clamp(14.5, 18.0);
        let data_label_size = (10.0 * scale).max(9.5);
        let data_value_size = (rect.width() * 0.046).clamp(14.0, 18.0);

        let note_colour = if !view.has_signal {
            NICKEL_FAINT
        } else if view.tuned {
            MINT
        } else {
            NICKEL
        };
        let letter = painter.layout_no_wrap(
            note_letter(view.notes[view.active]).to_owned(),
            theme::bold(note_size),
            note_colour,
        );
        let octave = painter.layout_no_wrap(
            note_octave(view.notes[view.active]).to_owned(),
            mono(octave_size),
            NICKEL_FAINT,
        );
        let note_w = letter.size().x + octave_size * 0.15 + octave.size().x;
        let note_h = letter.size().y;

        let guidance_text = guidance(view);
        let guidance_colour = if !view.has_signal {
            NICKEL_FAINT
        } else if view.tuned {
            MINT
        } else {
            BRASS
        };
        let guidance_galley = painter.layout_no_wrap(
            guidance_text,
            theme::semibold(guidance_size),
            guidance_colour,
        );

        // Data row: measured value, deviation and target, in tabular figures.
        let cells: [(&str, String, &str); 3] = [
            (
                "DETECTED",
                view.detected
                    .map(|hz| format!("{hz:.1}"))
                    .unwrap_or_else(|| "—".to_owned()),
                "Hz",
            ),
            (
                "DEVIATION",
                if view.has_signal {
                    format_cents(view.cents)
                } else {
                    "—".to_owned()
                },
                "¢",
            ),
            ("TARGET", format!("{:.1}", view.target_hz), "Hz"),
        ];
        let label_font = theme::medium(data_label_size);
        let value_font = mono(data_value_size);
        let unit_font = mono(data_value_size * 0.75);
        let cell_gap = (rect.width() * 0.07).clamp(18.0, 44.0);
        let mut laid_out = Vec::with_capacity(3);
        for (label, value, unit) in cells {
            let label_galley =
                painter.layout_no_wrap(label.to_owned(), label_font.clone(), NICKEL_FAINT);
            let value_galley = painter.layout_no_wrap(value, value_font.clone(), NICKEL);
            let unit_galley =
                painter.layout_no_wrap(unit.to_owned(), unit_font.clone(), NICKEL_FAINT);
            let width = label_galley
                .size()
                .x
                .max(value_galley.size().x + 3.0 * scale + unit_galley.size().x);
            laid_out.push((label_galley, value_galley, unit_galley, width));
        }
        let data_w: f32 = laid_out.iter().map(|cell| cell.3).sum::<f32>()
            + cell_gap * (laid_out.len() - 1) as f32;
        let label_h = laid_out[0].0.size().y;
        let value_h = laid_out[0].1.size().y;
        let data_h = label_h + 4.0 * scale + value_h;

        let gap = (rect.height() * 0.03).clamp(8.0, 20.0);
        let total_h = note_h + gap + meter_h + gap + guidance_galley.size().y + gap + data_h;
        let mut y = rect.top() + ((rect.height() - total_h) * 0.5).max(0.0);

        // Note letter with a small octave beside it.
        let note_left = rect.center().x - note_w * 0.5;
        painter.galley(Pos2::new(note_left, y), letter.clone(), note_colour);
        painter.galley(
            Pos2::new(
                note_left + letter.size().x + octave_size * 0.15,
                y + octave_size * 0.35,
            ),
            octave,
            NICKEL_FAINT,
        );
        y += note_h + gap;

        // Meter: ticks every 5 cents, major every 25, a filled ±5 target band
        // and the brass marker that springs toward the reading.
        let meter_w = rect.width().min(416.0);
        let meter = Rect::from_min_size(
            Pos2::new(rect.center().x - meter_w * 0.5, y),
            Vec2::new(meter_w, meter_h),
        );
        let sx = meter.width() / 400.0;
        let sy = meter.height() / 78.0;
        let centre_x = meter.center().x;
        let mid_y = meter.top() + 35.0 * sy;
        let px_per_cent = 180.0 * sx / METER_RANGE_CENTS;
        for step in -10..=10 {
            let cents = step as f32 * 5.0;
            let x = centre_x + cents * px_per_cent;
            let major = step % 5 == 0;
            let half = if major { 21.0 } else { 11.0 } * sy;
            painter.line_segment(
                [Pos2::new(x, mid_y - half), Pos2::new(x, mid_y + half)],
                Stroke::new(1.0, if major { NICKEL_DIM } else { NICKEL_FAINT }),
            );
            if major {
                let label = if cents > 0.0 {
                    format!("+{cents:.0}")
                } else {
                    format!("{cents:.0}")
                };
                painter.text(
                    Pos2::new(x, mid_y + 27.0 * sy),
                    Align2::CENTER_TOP,
                    label,
                    mono(9.0 * scale),
                    NICKEL_FAINT,
                );
            }
        }
        let zone = Rect::from_min_max(
            Pos2::new(centre_x - IN_TUNE_CENTS * px_per_cent, mid_y - 15.0 * sy),
            Pos2::new(centre_x + IN_TUNE_CENTS * px_per_cent, mid_y + 15.0 * sy),
        );
        painter.rect_filled(
            zone,
            CornerRadius::same(2),
            if view.tuned {
                alpha(MINT, 56)
            } else {
                alpha(NICKEL, 23)
            },
        );
        painter.rect_stroke(
            zone,
            CornerRadius::same(2),
            Stroke::new(1.0, if view.tuned { MINT } else { NICKEL_DIM }),
            StrokeKind::Inside,
        );
        painter.line_segment(
            [
                Pos2::new(centre_x, mid_y - 21.0 * sy),
                Pos2::new(centre_x, mid_y + 21.0 * sy),
            ],
            Stroke::new(1.5, NICKEL),
        );

        let marker_x = centre_x
            + view
                .marker
                .clamp(-METER_RANGE_CENTS * 1.15, METER_RANGE_CENTS * 1.15)
                * px_per_cent;
        let marker_colour = if !view.has_signal {
            with_alpha(BRASS, 0.18)
        } else if view.tuned {
            MINT
        } else {
            BRASS
        };
        painter.line_segment(
            [
                Pos2::new(marker_x, mid_y - 21.0 * sy),
                Pos2::new(marker_x, mid_y + 21.0 * sy),
            ],
            Stroke::new(2.0, marker_colour),
        );
        painter.add(Shape::convex_polygon(
            vec![
                Pos2::new(marker_x, mid_y - 22.0 * sy),
                Pos2::new(marker_x + 6.0 * sx, mid_y - 31.0 * sy),
                Pos2::new(marker_x - 6.0 * sx, mid_y - 31.0 * sy),
            ],
            marker_colour,
            Stroke::new(2.0, marker_colour),
        ));
        y += meter_h + gap;

        painter.galley(
            Pos2::new(rect.center().x - guidance_galley.size().x * 0.5, y),
            guidance_galley.clone(),
            guidance_colour,
        );
        y += guidance_galley.size().y + gap;

        let mut x = rect.center().x - data_w * 0.5;
        for (label, value, unit, width) in laid_out {
            let centre = x + width * 0.5;
            painter.galley(
                Pos2::new(centre - label.size().x * 0.5, y),
                label.clone(),
                NICKEL_FAINT,
            );
            let value_row_w = value.size().x + 3.0 * scale + unit.size().x;
            let value_x = centre - value_row_w * 0.5;
            let value_y = y + label_h + 4.0 * scale;
            painter.galley(Pos2::new(value_x, value_y), value.clone(), NICKEL);
            painter.galley(
                Pos2::new(
                    value_x + value.size().x + 3.0 * scale,
                    value_y + value.size().y * 0.15,
                ),
                unit,
                NICKEL_FAINT,
            );
            x += width + cell_gap;
        }
    }

    fn guidance(view: &View) -> String {
        if !view.has_signal {
            return "PLAY A STRING".to_owned();
        }
        if view.pinned.is_some() && view.cents.abs() > WRONG_STRING_CENTS {
            let letter = note_letter(view.notes[view.active]);
            let label = match view.active {
                0 => format!("LOW {letter}"),
                index if index + 1 == view.notes.len() => format!("HIGH {letter}"),
                _ => letter.to_owned(),
            };
            return format!("PLAY THE {label} STRING");
        }
        if view.tuned {
            "IN TUNE".to_owned()
        } else if view.cents < 0.0 {
            "TUNE UP".to_owned()
        } else {
            "TUNE DOWN".to_owned()
        }
    }

    fn format_cents(cents: f32) -> String {
        let rounded = cents.round() as i32;
        if rounded == 0 {
            "0".to_owned()
        } else if rounded > 0 {
            format!("+{rounded}")
        } else {
            // U+2212 minus aligns with digits; the ASCII hyphen does not.
            format!("−{}", rounded.abs())
        }
    }

    /// String rows, thinnest on top, centred in the strings block so four- and
    /// six-string instruments share the same layout. Returns the row tapped.
    fn strings_view(ui: &mut egui::Ui, rect: Rect, view: &View) -> Option<usize> {
        let painter = ui.painter().clone();
        let scale = view.scale;
        let count = view.notes.len();
        let row_h = (44.0 * scale).max(44.0);
        let top = rect.top() + ((rect.height() - row_h * count as f32) * 0.5).max(0.0);
        let gap = 12.0 * scale;
        let name_w = 40.0 * scale;
        let gauge_w = 44.0 * scale;
        let active_shown = view.has_signal || view.pinned.is_some();
        let mut tapped = None;

        for slot in 0..count {
            let index = count - 1 - slot;
            let row = Rect::from_min_size(
                Pos2::new(rect.left(), top + slot as f32 * row_h),
                Vec2::new(rect.width(), row_h),
            );
            let is_active = active_shown && view.active == index;
            let is_pinned = view.pinned == Some(index);
            let is_tuned = is_active && view.tuned;
            let (name_colour, wire_colour) = if is_tuned {
                (MINT, MINT)
            } else if is_active {
                (BRASS, BRASS)
            } else {
                (NICKEL_FAINT, NICKEL_FAINT)
            };

            // Note letter and a small raised octave, matching the readout.
            let letter = painter.layout_no_wrap(
                note_letter(view.notes[index]).to_owned(),
                theme::semibold(17.0 * scale),
                name_colour,
            );
            let octave = painter.layout_no_wrap(
                note_octave(view.notes[index]).to_owned(),
                mono(10.0 * scale),
                with_alpha(name_colour, 0.65),
            );
            let name_x = row.left() + if is_pinned { 9.0 * scale } else { 0.0 };
            painter.galley(
                Pos2::new(name_x, row.center().y - letter.size().y * 0.5),
                letter.clone(),
                name_colour,
            );
            painter.galley(
                Pos2::new(
                    name_x + letter.size().x + 1.0 * scale,
                    row.center().y - octave.size().y * 0.5 - 5.0 * scale,
                ),
                octave,
                with_alpha(name_colour, 0.65),
            );
            if is_pinned {
                // A dot marks the string the player pinned, still shown while
                // the string is silent.
                painter.circle_filled(
                    Pos2::new(row.left() + 3.0 * scale, row.center().y),
                    2.5 * scale,
                    BRASS,
                );
            }

            // The wire itself: a straight line when quiet or in tune, a wave
            // when out of tune, pinned at both ends like the real thing.
            let wire_left = row.left() + name_w + gap;
            let wire_right = row.right() - gauge_w - gap;
            let gauge = view.gauges.get(index).copied().unwrap_or(0.010);
            let width = (1.0 + (gauge - 0.010) * 62.0) * scale;
            let points = wire_points(wire_left, wire_right, row.center().y, is_active, view);
            painter.add(Shape::line(points.clone(), Stroke::new(width, wire_colour)));
            // The winding on the wound strings: a fine dark overlay that turns
            // each plain line into a real string.
            if index < view.wound {
                let dashes = Shape::dashed_line(
                    &points,
                    Stroke::new((width * 0.85).max(1.0), alpha(CASE_DEEP, 140)),
                    1.0,
                    2.2,
                );
                for dash in dashes {
                    painter.add(dash);
                }
            }

            // Gauge stays visible on every row: it is what tells the two E
            // strings apart.
            let gauge_colour = if is_tuned { MINT } else { NICKEL_FAINT };
            let gauge_alpha = if is_tuned || is_active { 1.0 } else { 0.45 };
            let gauge_text = format!(".{:03}", (gauge * 1000.0).round() as u32);
            painter.text(
                Pos2::new(row.right(), row.center().y),
                Align2::RIGHT_CENTER,
                gauge_text,
                mono(10.0 * scale),
                with_alpha(gauge_colour, gauge_alpha),
            );

            let response = ui.interact(
                row,
                ui.make_persistent_id(("tuner_string", index)),
                Sense::click(),
            );
            if response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if response.clicked() {
                tapped = Some(index);
            }
        }
        tapped
    }

    fn wire_points(left: f32, right: f32, mid_y: f32, is_active: bool, view: &View) -> Vec<Pos2> {
        const CYCLES: f32 = 3.0;
        const POINTS: usize = 48;
        let amplitude = if is_active && view.has_signal {
            let error = (view.cents.abs() / METER_RANGE_CENTS).clamp(0.0, 1.0);
            // The power curve keeps small errors visible; linear would make
            // ±5 cents look identical to perfect.
            error.powf(0.7) * 5.5 * view.scale
        } else {
            0.0
        };
        (0..=POINTS)
            .map(|i| {
                let t = i as f32 / POINTS as f32;
                let x = left + (right - left) * t;
                // Fixed at nut and bridge, free in the middle.
                let envelope = (std::f32::consts::PI * t).sin();
                let y = mid_y + amplitude * envelope * (TAU * CYCLES * t - view.phase).sin();
                Pos2::new(x, y)
            })
            .collect()
    }

    /// A pill chip that opens a picker. The chevron turns as the menu opens
    /// and the fill lifts on hover, so the tap has immediate feedback.
    fn picker_chip(
        ui: &mut egui::Ui,
        rect: Rect,
        label: &str,
        open: bool,
        scale: f32,
        id: egui::Id,
    ) -> egui::Response {
        let response = ui.interact(rect, id, Sense::click());
        let hover = animate_to(ui, id.with("hover"), response.hovered(), 0.14);
        let unfold = animate_to(ui, id.with("open"), open, 0.18);
        let lifted = hover.max(unfold);
        let fill = theme::blend(
            theme::blend(FELT, theme::SURFACE_2, hover),
            theme::SURFACE_2,
            unfold * 0.55,
        );
        let border = theme::blend(FELT_EDGE, theme::CREAM.gamma_multiply(0.75), unfold * 0.8);
        let ink = theme::blend(NICKEL_DIM, NICKEL, lifted);
        let radius = CornerRadius::same((rect.height() * 0.5).round() as u8);
        let painter = ui.painter();
        painter.rect_filled(rect, radius, fill);
        painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
        let font = theme::medium((13.0 * scale).max(11.5));
        let text = painter.layout_no_wrap(label.to_owned(), font, ink);
        let chevron_room = 24.0 * scale;
        let text_area = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0 * scale, rect.top()),
            Pos2::new(rect.right() - chevron_room, rect.bottom()),
        );
        let clipped = painter.with_clip_rect(text_area);
        clipped.galley(
            Pos2::new(
                rect.left() + 13.0 * scale,
                rect.center().y - text.size().y * 0.5,
            ),
            text,
            ink,
        );
        let chevron = Pos2::new(rect.right() - 14.0 * scale, rect.center().y);
        let stroke = Stroke::new(1.5, ink);
        let turn = unfold * std::f32::consts::PI;
        let (sin, cos) = turn.sin_cos();
        let corner = |x: f32, y: f32| {
            Pos2::new(
                chevron.x + (x * cos - y * sin) * scale,
                chevron.y + (x * sin + y * cos) * scale,
            )
        };
        painter.line_segment([corner(-4.0, -2.0), corner(0.0, 2.0)], stroke);
        painter.line_segment([corner(0.0, 2.0), corner(4.0, -2.0)], stroke);
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        response
    }

    /// The controls row: instrument picker, tuning picker and the Auto/Manual
    /// pill. Returns the two picker rects so a menu can open above its control.
    fn controls_view(
        app: &mut ChordaiApp,
        ui: &mut egui::Ui,
        rect: Rect,
        scale: f32,
    ) -> (Rect, Rect) {
        let gap = 8.0 * scale;
        let mode_w = (92.0 * scale).max(80.0);
        let pick_w = (rect.width() - mode_w - gap * 2.0).max(0.0);
        let instrument_w = pick_w * 0.42;
        let tuning_w = pick_w - instrument_w;
        let instrument_rect = Rect::from_min_size(rect.min, Vec2::new(instrument_w, rect.height()));
        let tuning_rect = Rect::from_min_size(
            Pos2::new(instrument_rect.right() + gap, rect.top()),
            Vec2::new(tuning_w, rect.height()),
        );
        let mode_rect = Rect::from_min_size(
            Pos2::new(tuning_rect.right() + gap, rect.top()),
            Vec2::new(mode_w, rect.height()),
        );

        let instrument_label = INSTRUMENTS[app.tuner.instrument.min(INSTRUMENTS.len() - 1)].label;
        let tunings = app.tuner.tunings();
        let tuning_label = tunings[app.tuner.preset.min(tunings.len() - 1)].label;
        let open = app.tuner.menu;

        let instrument_response = picker_chip(
            ui,
            instrument_rect,
            instrument_label,
            open == Some(TunerMenu::Instruments),
            scale,
            ui.make_persistent_id("tuner_instrument"),
        );
        if instrument_response.clicked() {
            app.tuner.menu = if open == Some(TunerMenu::Instruments) {
                None
            } else {
                Some(TunerMenu::Instruments)
            };
        }

        let tuning_response = picker_chip(
            ui,
            tuning_rect,
            tuning_label,
            open == Some(TunerMenu::Tunings),
            scale,
            ui.make_persistent_id("tuner_tuning"),
        );
        if tuning_response.clicked() {
            app.tuner.menu = if open == Some(TunerMenu::Tunings) {
                None
            } else {
                Some(TunerMenu::Tunings)
            };
        }

        // Mode pill: a compact icon pill that toggles between automatic string
        // detection and pinning one string by hand. The fill and icon cross
        // over smoothly when the mode changes.
        let manual = app.tuner.target.is_some();
        let mode_id = ui.make_persistent_id("tuner_mode");
        let mode_response = ui.interact(mode_rect, mode_id, Sense::click());
        let manual_t = animate_to(ui, mode_id.with("manual"), manual, 0.18);
        let t = 1.0 - (1.0 - manual_t).powi(3);
        let hover = animate_to(ui, mode_id.with("hover"), mode_response.hovered(), 0.14);
        let press = animate_to(
            ui,
            mode_id.with("press"),
            mode_response.is_pointer_button_down_on(),
            0.08,
        );
        let auto_fill = theme::blend(FELT, BRASS, 0.14);
        let mut fill = theme::blend(auto_fill, BRASS, t);
        fill = theme::blend(fill, theme::SURFACE_2, hover * (1.0 - t) * 0.45);
        fill = theme::blend(fill, theme::BG_DEEP, press * 0.12);
        let border = theme::blend(alpha(BRASS, 130), BRASS, t);
        let ink = theme::blend(BRASS, INK_ON_BRASS, t);
        let radius = CornerRadius::same((mode_rect.height() * 0.5).round() as u8);
        let painter = ui.painter();
        painter.rect_filled(mode_rect, radius, fill);
        painter.rect_stroke(
            mode_rect,
            radius,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let auto_alpha = ((1.0 - t) * 255.0).round() as u8;
        let manual_alpha = (t * 255.0).round() as u8;
        let auto_ink = alpha(ink, auto_alpha);
        let manual_ink = alpha(ink, manual_alpha);
        let font = theme::semibold((13.5 * scale).max(12.0));
        let auto_text = painter.layout_no_wrap("Auto".to_owned(), font.clone(), auto_ink);
        let manual_text = painter.layout_no_wrap("Manual".to_owned(), font, manual_ink);
        let icon_w = 12.0 * scale;
        let text_gap = 5.0 * scale;
        let auto_group = icon_w + text_gap + auto_text.size().x;
        let manual_group = icon_w + text_gap + manual_text.size().x;
        let group_w = auto_group + (manual_group - auto_group) * t;
        let left = mode_rect.center().x - group_w * 0.5;
        let icon_center = Pos2::new(left + icon_w * 0.5, mode_rect.center().y);
        // Auto: a target ring with a centre dot.
        painter.circle_stroke(icon_center, 4.5 * scale, Stroke::new(1.4, auto_ink));
        painter.circle_filled(icon_center, 1.6 * scale, auto_ink);
        // Manual: a pin with a stem and a small foot.
        painter.circle_stroke(
            Pos2::new(icon_center.x, icon_center.y - 3.5 * scale),
            2.2 * scale,
            Stroke::new(1.4, manual_ink),
        );
        painter.line_segment(
            [
                Pos2::new(icon_center.x, icon_center.y - 1.3 * scale),
                Pos2::new(icon_center.x, icon_center.y + 4.5 * scale),
            ],
            Stroke::new(1.4, manual_ink),
        );
        painter.line_segment(
            [
                Pos2::new(icon_center.x - 3.0 * scale, icon_center.y + 4.5 * scale),
                Pos2::new(icon_center.x + 3.0 * scale, icon_center.y + 4.5 * scale),
            ],
            Stroke::new(1.4, manual_ink),
        );
        let text_x = left + icon_w + text_gap;
        painter.galley(
            Pos2::new(text_x, mode_rect.center().y - auto_text.size().y * 0.5),
            auto_text,
            auto_ink,
        );
        painter.galley(
            Pos2::new(text_x, mode_rect.center().y - manual_text.size().y * 0.5),
            manual_text,
            manual_ink,
        );
        if mode_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if mode_response.clicked() {
            if manual {
                app.tuner.select(None);
            } else {
                let last = app.tuner.notes().len().saturating_sub(1);
                let string = app
                    .tuner
                    .reading
                    .map(|reading| reading.string)
                    .or(app.tuner.last_string)
                    .unwrap_or(0)
                    .min(last);
                app.tuner.select(Some(string));
                crate::tone::play(frequencies(app.tuner.instrument, app.tuner.preset)[string]);
            }
        }
        let _ = mode_response.on_hover_text("Switch between Auto and Manual string picking");
        (instrument_rect, tuning_rect)
    }

    /// The instrument or tuning list, floating above its picker.
    fn picker_menu(app: &mut ChordaiApp, ui: &mut egui::Ui, scale: f32, anchor: Rect) {
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let Some(menu) = app.tuner.menu else {
            return;
        };
        let current = match menu {
            TunerMenu::Instruments => app.tuner.instrument,
            TunerMenu::Tunings => app.tuner.preset,
        };
        let items: Vec<(&'static str, String)> = match menu {
            TunerMenu::Instruments => INSTRUMENTS
                .iter()
                .map(|instrument| {
                    let strings = instrument
                        .tunings
                        .first()
                        .map(|tuning| tuning.notes.len())
                        .unwrap_or(0);
                    (instrument.label, format!("{strings} strings"))
                })
                .collect(),
            TunerMenu::Tunings => app
                .tuner
                .tunings()
                .iter()
                .map(|tuning| {
                    let notes = tuning
                        .notes
                        .iter()
                        .map(|note| note_letter(note))
                        .collect::<Vec<_>>()
                        .join(" ");
                    (tuning.label, notes)
                })
                .collect(),
        };
        let mut chosen = None;

        let blocker_id = ui.make_persistent_id("tuner_menu_blocker");
        let menu_id = ui.make_persistent_id(("tuner_picker_menu", menu == TunerMenu::Tunings));
        let blocker = egui::Area::new(blocker_id)
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                ui.allocate_rect(screen, Sense::click())
            });
        if blocker.inner.clicked() {
            app.tuner.menu = None;
        }

        let row_h = 44.0 * scale;
        let width = (300.0 * scale)
            .min(screen.width() - 24.0 * scale)
            .max(anchor.width());
        let height = 12.0 * scale + row_h * items.len() as f32;
        let x = anchor
            .left()
            .min(screen.right() - width - 12.0 * scale)
            .max(12.0 * scale);
        let min_y = app.insets.top as f32 + 8.0 * scale;
        let mut y = anchor.top() - 8.0 * scale - height;
        if y < min_y {
            y = anchor.bottom() + 8.0 * scale;
        }

        egui::Area::new(menu_id)
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(x, y))
            .show(&ctx, |ui| {
                egui::Frame::default()
                    .fill(theme::BG_DEEP)
                    .stroke(Stroke::new(1.0, FELT_EDGE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(width - 12.0);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for (index, (label, notes)) in items.iter().enumerate() {
                            let (row, response) = ui.allocate_exact_size(
                                Vec2::new(width - 12.0, row_h),
                                Sense::click(),
                            );
                            if response.hovered() {
                                ui.painter().rect_filled(row, CornerRadius::same(10), FELT);
                            }
                            let selected = index == current;
                            ui.painter().text(
                                Pos2::new(row.left() + 12.0, row.center().y),
                                Align2::LEFT_CENTER,
                                *label,
                                theme::medium(13.5),
                                if selected { BRASS_BRIGHT } else { NICKEL },
                            );
                            ui.painter().text(
                                Pos2::new(row.right() - 12.0, row.center().y),
                                Align2::RIGHT_CENTER,
                                notes,
                                mono(10.5),
                                NICKEL_FAINT,
                            );
                            if response.clicked() {
                                chosen = Some(index);
                            }
                        }
                    });
            });

        if ctx.input(|input| input.key_pressed(egui::Key::Escape)) {
            app.tuner.menu = None;
        }
        if let Some(index) = chosen {
            match menu {
                TunerMenu::Instruments => app.tuner.set_instrument(index),
                TunerMenu::Tunings => app.tuner.set_preset(index),
            }
        }
    }
}

#[cfg(feature = "revert-to-old-design")]
mod old_design {
    use crate::app::ChordaiApp;
    use crate::ui::theme;
    use chordai_core::tuner::STRINGS;
    use eframe::egui::{self, Align2, CornerRadius, Pos2, Sense, Stroke, StrokeKind, Vec2};

    /// Simple tuner without mic permission cards - the old design
    pub fn show_tuner(app: &ChordaiApp, ui: &mut egui::Ui) {
        let active = app.tuner.reading.map(|reading| reading.string);
        ui.add_space(4.0);
        theme::title(ui, "Tuner");
        theme::caption(ui, "Standard tuning · A4 = 440 Hz");
        ui.add_space(14.0);

        // Old design dial
        let width = ui.available_width();
        let height = 132.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
        let painter = ui.painter();
        let pivot = Pos2::new(rect.center().x, rect.bottom() - 6.0);
        let radius = (width * 0.42).min(height * 0.92);
        let angle = |cents: f32| -std::f32::consts::FRAC_PI_2 + (cents / 50.0) * 0.96;

        // Draw scale marks -50 to +50 cents
        for step in -5..=5 {
            let cents = step as f32 * 10.0;
            let a = angle(cents);
            let inner = radius - if step == 0 { 18.0 } else { 11.0 };
            let outer = radius;
            let colour = if step == 0 {
                theme::CREAM.gamma_multiply(0.75)
            } else {
                theme::LINE
            };
            painter.line_segment(
                [
                    Pos2::new(pivot.x + a.cos() * inner, pivot.y + a.sin() * inner),
                    Pos2::new(pivot.x + a.cos() * outer, pivot.y + a.sin() * outer),
                ],
                Stroke::new(if step == 0 { 2.0 } else { 1.0 }, colour),
            );
        }

        // Needle at 0 cents (in tune)
        let cents = 0.0_f32;
        let in_tune = cents.abs() <= 4.0;
        let colour = if in_tune {
            theme::CREAM
        } else {
            theme::CREAM_DIM
        };
        let a = angle(cents);
        let tip = Pos2::new(
            pivot.x + a.cos() * (radius - 6.0),
            pivot.y + a.sin() * (radius - 6.0),
        );
        painter.line_segment([pivot, tip], Stroke::new(2.5, colour));
        painter.circle_filled(pivot, 5.0, colour);
        painter.circle_stroke(pivot, 9.0, Stroke::new(1.0, theme::LINE));

        // Strings below
        ui.add_space(14.0);
        let gap = 6.0;
        let width = ((ui.available_width() - gap * 5.0) / 6.0).max(38.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (index, string) in STRINGS.iter().enumerate() {
                let selected = active == Some(index);
                let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::hover());
                let fill = if selected {
                    theme::CREAM
                } else {
                    theme::BG_DEEP
                };
                let ink = if selected {
                    theme::NAVY
                } else {
                    theme::MUTED.gamma_multiply(0.7)
                };
                let painter = ui.painter();
                painter.rect_filled(rect, CornerRadius::same(14), fill);
                if !selected {
                    painter.rect_stroke(
                        rect,
                        CornerRadius::same(14),
                        Stroke::new(1.0, theme::LINE.gamma_multiply(0.8)),
                        StrokeKind::Inside,
                    );
                }
                painter.text(
                    Pos2::new(rect.center().x, rect.center().y - 6.0),
                    Align2::CENTER_CENTER,
                    string.name,
                    theme::semibold(19.0),
                    ink,
                );
                painter.text(
                    Pos2::new(rect.center().x, rect.center().y + 14.0),
                    Align2::CENTER_CENTER,
                    string.octave.to_string(),
                    theme::regular(10.5),
                    ink.gamma_multiply(0.75),
                );
            }
        });
        ui.add_space(18.0);
    }
}
