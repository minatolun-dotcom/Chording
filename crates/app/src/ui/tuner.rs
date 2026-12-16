//! The tuner.
//!
//! The visual direction copies open-guitar-tuner: the inside of a guitar case
//! with deep green felt, aged nickel for the wire and the type, and brass for
//! anything active. The six strings along the bottom are drawn at true relative
//! gauges in the thumb zone. The active string is the meter: it ripples at a
//! speed that follows the deviation, and it stands straight when in tune.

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
    use crate::tuner::{TUNINGS, frequencies, note_letter, note_octave};
    use crate::ui::theme;

    // Case interior, hardware and readout colours.
    const CASE_DEEP: Color32 = Color32::from_rgb(0x0A, 0x16, 0x18);
    const CASE_GLOW: Color32 = Color32::from_rgb(0x16, 0x30, 0x2F);
    const FELT: Color32 = Color32::from_rgb(0x17, 0x38, 0x3A);
    const FELT_EDGE: Color32 = Color32::from_rgb(0x21, 0x50, 0x4F);
    const NICKEL: Color32 = Color32::from_rgb(0xC6, 0xD3, 0xD0);
    const NICKEL_DIM: Color32 = Color32::from_rgb(0x7C, 0x91, 0x8E);
    const NICKEL_FAINT: Color32 = Color32::from_rgb(0x4A, 0x5F, 0x5E);
    const BRASS: Color32 = Color32::from_rgb(0xC9, 0xA2, 0x27);
    const BRASS_BRIGHT: Color32 = Color32::from_rgb(0xE8, 0xC2, 0x4E);
    const MINT: Color32 = Color32::from_rgb(0x7F, 0xE3, 0xC4);
    const INK_ON_BRASS: Color32 = Color32::from_rgb(0x16, 0x12, 0x0A);

    /// Cents within which a string counts as in tune.
    const IN_TUNE_CENTS: f32 = 5.0;
    /// Full-scale deflection of the meter, in cents.
    const METER_RANGE_CENTS: f32 = 50.0;
    /// In pinned mode, being further off than this means another string.
    const WRONG_STRING_CENTS: f32 = 150.0;
    /// String gauges in inches (standard light set), low to high. They set the
    /// drawn line weights so the six strings read as six different strings.
    const GAUGES: [f32; 6] = [0.046, 0.036, 0.026, 0.017, 0.013, 0.010];
    const TAU: f32 = std::f32::consts::TAU;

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

    /// Everything the screen draws for one frame.
    #[derive(Clone, Copy)]
    struct View {
        scale: f32,
        notes: [&'static str; 6],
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
        let active = shown
            .map(|reading| reading.string)
            .or(target)
            .or(app.tuner.last_string)
            .unwrap_or(0)
            .min(5);
        let notes = app.tuner.notes();
        let target_hz = frequencies(app.tuner.preset)[active];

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
                crate::tone::play(frequencies(app.tuner.preset)[index]);
            }
        }
        let pill = controls_view(app, ui, controls, scale);
        if app.tuner.menu_open {
            preset_menu(app, ui, scale, pill);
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

    /// Deep green felt with a soft pool of light behind the readout, like a
    /// case lid opened under a lamp.
    fn paint_background(painter: &Painter, rect: Rect) {
        painter.rect_filled(rect, 0.0, CASE_DEEP);
        let glow_bottom = (rect.top() + rect.height() * 0.55).min(rect.bottom());
        let mut mesh = egui::Mesh::default();
        let base = mesh.vertices.len() as u32;
        for (pos, color) in [
            (rect.left_top(), CASE_GLOW),
            (rect.right_top(), CASE_GLOW),
            (Pos2::new(rect.right(), glow_bottom), CASE_DEEP),
            (Pos2::new(rect.left(), glow_bottom), CASE_DEEP),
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

    fn header_row(app: &ChordaiApp, ui: &egui::Ui, rect: Rect, scale: f32) {
        let painter = ui.painter();
        painter.text(
            Pos2::new(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            "GUITAR TUNER",
            theme::semibold((13.5 * scale).max(12.0)),
            NICKEL_DIM,
        );

        let paused = app.tuner.paused();
        let (label, colour) = match app.tuner.mic {
            MicPermission::Granted if paused => ("PAUSED", NICKEL_FAINT),
            MicPermission::Granted => ("LISTENING", BRASS),
            MicPermission::Unknown => ("READY", NICKEL_FAINT),
            MicPermission::Denied => ("STOPPED", NICKEL_DIM),
            MicPermission::Unavailable => ("READY", NICKEL_FAINT),
        };
        let now = ui.input(|input| input.time) as f32;
        let text = painter.layout_no_wrap(label.to_owned(), mono((11.0 * scale).max(10.0)), colour);
        let text_x = rect.right() - text.size().x;
        painter.galley(
            Pos2::new(text_x, rect.center().y - text.size().y * 0.5),
            text,
            colour,
        );
        let radius = 2.5 * scale;
        let dot_x = text_x - 6.0 * scale - radius;
        let dot_colour = if colour == BRASS {
            // Two-second ease in and out between full and dim.
            let pulse = ((now * std::f32::consts::PI).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            alpha(colour, (255.0 * (0.25 + 0.75 * pulse)).round() as u8)
        } else {
            colour
        };
        painter.circle_filled(Pos2::new(dot_x, rect.center().y), radius, dot_colour);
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
                5 => format!("HIGH {letter}"),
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

    /// Six string rows, thinnest on top. Returns the row that was tapped.
    fn strings_view(ui: &mut egui::Ui, rect: Rect, view: &View) -> Option<usize> {
        let painter = ui.painter().clone();
        let scale = view.scale;
        let row_h = rect.height() / 6.0;
        let gap = 12.0 * scale;
        let name_w = 40.0 * scale;
        let gauge_w = 44.0 * scale;
        let active_shown = view.has_signal || view.pinned.is_some();
        let mut tapped = None;

        for slot in 0..6 {
            let index = 5 - slot;
            let row = Rect::from_min_size(
                Pos2::new(rect.left(), rect.top() + slot as f32 * row_h),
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
            let gauge = GAUGES[index];
            let width = (1.0 + (gauge - 0.010) * 62.0) * scale;
            let points = wire_points(wire_left, wire_right, row.center().y, is_active, view);
            painter.add(Shape::line(points.clone(), Stroke::new(width, wire_colour)));
            // The winding on the three wound strings: a fine dark overlay that
            // turns six lines into six strings.
            if index <= 2 {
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

    /// The controls row: preset pill, Auto button and the microphone button.
    /// Returns the preset pill rect so the menu can open above it.
    fn controls_view(app: &mut ChordaiApp, ui: &mut egui::Ui, rect: Rect, scale: f32) -> Rect {
        let painter = ui.painter().clone();
        let radius = (10.0 * scale).round() as u8;
        let gap = 10.0 * scale;

        let preset_label = TUNINGS[app.tuner.preset].label;
        let preset_font = theme::medium((13.0 * scale).max(11.5));
        let preset_text = painter.layout_no_wrap(preset_label.to_owned(), preset_font, NICKEL_DIM);
        let preset_w = (preset_text.size().x + 34.0 * scale)
            .min(rect.width() * 0.36)
            .max(72.0 * scale);
        let auto_w = (74.0 * scale).max(64.0);
        let preset = Rect::from_min_size(rect.min, Vec2::new(preset_w, rect.height()));
        let auto = Rect::from_min_size(
            Pos2::new(preset.right() + gap, rect.top()),
            Vec2::new(auto_w, rect.height()),
        );
        let primary = Rect::from_min_size(
            Pos2::new(auto.right() + gap, rect.top()),
            Vec2::new((rect.right() - auto.right() - gap).max(0.0), rect.height()),
        );

        // Preset pill: a chip that opens the tuning menu.
        painter.rect_filled(preset, CornerRadius::same(radius), FELT);
        painter.rect_stroke(
            preset,
            CornerRadius::same(radius),
            Stroke::new(1.0, FELT_EDGE),
            StrokeKind::Inside,
        );
        let clipped = painter.with_clip_rect(preset.shrink2(Vec2::new(8.0 * scale, 0.0)));
        clipped.galley(
            Pos2::new(
                preset.left() + 13.0 * scale,
                preset.center().y - preset_text.size().y * 0.5,
            ),
            preset_text.clone(),
            NICKEL_DIM,
        );
        let chevron = Pos2::new(preset.right() - 14.0 * scale, preset.center().y);
        let chevron_stroke = Stroke::new(1.5, NICKEL_DIM);
        painter.line_segment(
            [
                chevron + Vec2::new(-4.0, -2.0),
                chevron + Vec2::new(0.0, 2.0),
            ],
            chevron_stroke,
        );
        painter.line_segment(
            [
                chevron + Vec2::new(0.0, 2.0),
                chevron + Vec2::new(4.0, -2.0),
            ],
            chevron_stroke,
        );
        let preset_response = ui.interact(
            preset,
            ui.make_persistent_id("tuner_preset"),
            Sense::click(),
        );
        if preset_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if preset_response.clicked() {
            app.tuner.menu_open = !app.tuner.menu_open;
        }

        // Auto button: pressed styling when the tuner is not pinned.
        let auto_on = app.tuner.target.is_none();
        let (auto_fill, auto_border, auto_text) = if auto_on {
            (theme::blend(FELT, BRASS, 0.10), alpha(BRASS, 115), BRASS)
        } else {
            (FELT, FELT_EDGE, NICKEL_DIM)
        };
        painter.rect_filled(auto, CornerRadius::same(radius), auto_fill);
        painter.rect_stroke(
            auto,
            CornerRadius::same(radius),
            Stroke::new(1.0, auto_border),
            StrokeKind::Inside,
        );
        painter.text(
            auto.center(),
            Align2::CENTER_CENTER,
            "Auto",
            theme::semibold((15.0 * scale).max(13.0)),
            auto_text,
        );
        let auto_response = ui.interact(auto, ui.make_persistent_id("tuner_auto"), Sense::click());
        if auto_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if auto_response.clicked() && !auto_on {
            app.tuner.select(None);
        }

        // Primary button follows the microphone state: Enable or Try again
        // when permission is missing, Stop while listening, Start when paused.
        enum Primary {
            Enable,
            Retry,
            Stop,
            Start,
            Unavailable,
        }
        let (primary_action, label) = match app.tuner.mic {
            MicPermission::Granted if app.tuner.paused() => (Primary::Start, "Start tuning"),
            MicPermission::Granted => (Primary::Stop, "Stop"),
            MicPermission::Unknown => (Primary::Enable, "Enable microphone"),
            MicPermission::Denied => (Primary::Retry, "Try again"),
            MicPermission::Unavailable => (Primary::Unavailable, "No microphone"),
        };
        let (fill, border, ink) = match primary_action {
            Primary::Stop => (Color32::TRANSPARENT, Some(FELT_EDGE), NICKEL_DIM),
            Primary::Unavailable => (FELT, Some(FELT_EDGE), NICKEL_DIM),
            _ => (BRASS, None, INK_ON_BRASS),
        };
        painter.rect_filled(primary, CornerRadius::same(radius), fill);
        if let Some(border) = border {
            painter.rect_stroke(
                primary,
                CornerRadius::same(radius),
                Stroke::new(1.0, border),
                StrokeKind::Inside,
            );
        }
        let label_galley = painter.layout_no_wrap(
            label.to_owned(),
            theme::semibold((15.0 * scale).max(13.0)),
            ink,
        );
        let clipped = painter.with_clip_rect(primary);
        clipped.galley(
            Pos2::new(
                primary.center().x - label_galley.size().x * 0.5,
                primary.center().y - label_galley.size().y * 0.5,
            ),
            label_galley,
            ink,
        );
        if !matches!(primary_action, Primary::Unavailable) {
            let primary_response = ui.interact(
                primary,
                ui.make_persistent_id("tuner_primary"),
                Sense::click(),
            );
            if primary_response.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if primary_response.clicked() {
                match primary_action {
                    Primary::Stop => app.tuner.set_paused(true),
                    Primary::Start => app.tuner.set_paused(false),
                    Primary::Enable | Primary::Retry => app.request_microphone(),
                    Primary::Unavailable => {}
                }
            }
        }
        preset
    }

    /// The tuning menu, floating above the controls.
    fn preset_menu(app: &mut ChordaiApp, ui: &mut egui::Ui, scale: f32, pill: Rect) {
        let ctx = ui.ctx().clone();
        let screen = ctx.content_rect();
        let current = app.tuner.preset;
        let mut chosen = None;

        let blocker_id = ui.make_persistent_id("tuner_menu_blocker");
        let menu_id = ui.make_persistent_id("tuner_preset_menu");
        let blocker = egui::Area::new(blocker_id)
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(&ctx, |ui| {
                ui.set_min_size(screen.size());
                ui.allocate_rect(screen, Sense::click())
            });
        if blocker.inner.clicked() {
            app.tuner.menu_open = false;
        }

        let row_h = 44.0 * scale;
        let width = (300.0 * scale)
            .min(screen.width() - 24.0 * scale)
            .max(pill.width());
        let height = 12.0 * scale + row_h * 7.0;
        let x = pill
            .left()
            .min(screen.right() - width - 12.0 * scale)
            .max(12.0 * scale);
        let min_y = app.insets.top as f32 + 8.0 * scale;
        let mut y = pill.top() - 8.0 * scale - height;
        if y < min_y {
            y = pill.bottom() + 8.0 * scale;
        }

        egui::Area::new(menu_id)
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(x, y))
            .show(&ctx, |ui| {
                egui::Frame::default()
                    .fill(CASE_DEEP)
                    .stroke(Stroke::new(1.0, FELT_EDGE))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(width - 12.0);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        for (index, tuning) in TUNINGS.iter().enumerate() {
                            let (row, response) = ui.allocate_exact_size(
                                Vec2::new(width - 12.0, row_h),
                                Sense::click(),
                            );
                            if response.hovered() {
                                ui.painter().rect_filled(row, CornerRadius::same(10), FELT);
                            }
                            let selected = index == current;
                            ui.painter().text(
                                Pos2::new(row.left() + 10.0, row.center().y),
                                Align2::LEFT_CENTER,
                                tuning.label,
                                theme::medium(13.5),
                                if selected { BRASS_BRIGHT } else { NICKEL },
                            );
                            let notes = tuning
                                .notes
                                .iter()
                                .map(|note| note_letter(note))
                                .collect::<Vec<_>>()
                                .join(" ");
                            ui.painter().text(
                                Pos2::new(row.right() - 10.0, row.center().y),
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
            app.tuner.menu_open = false;
        }
        if let Some(index) = chosen {
            app.tuner.set_preset(index);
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
