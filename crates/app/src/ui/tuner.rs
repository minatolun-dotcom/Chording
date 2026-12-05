//! The tuner: a dial, the six open strings and the microphone state.

use chordai_core::tuner::STRINGS;
use eframe::egui::{self, Align2, CornerRadius, Pos2, RichText, Sense, Stroke, StrokeKind, Vec2};

use crate::android::MicPermission;
use crate::app::ChordaiApp;
use crate::ui::theme;

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let reading = app.tuner.reading;
    let needle = app.tuner.needle();
    let mic = app.tuner.mic;

    ui.add_space(4.0);
    theme::title(ui, "Tuner");
    theme::caption(ui, "Standard tuning · A4 = 440 Hz");
    ui.add_space(14.0);

    theme::card(ui, |ui| {
        ui.set_width(ui.available_width());
        dial(ui, needle);
        ui.add_space(6.0);

        let cents = reading.map(|reading| reading.cents);
        match reading {
            Some(reading) => {
                let string = STRINGS[reading.string];
                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        // Centre the note and its small octave together.
                        let note_width = 62.0;
                        ui.add_space((ui.available_width() - note_width) * 0.5);
                        ui.label(
                            RichText::new(string.name)
                                .font(theme::light(64.0))
                                .color(theme::CREAM),
                        );
                        ui.label(
                            RichText::new(string.octave.to_string())
                                .font(theme::medium(20.0))
                                .color(theme::MUTED),
                        );
                    });
                });
            }
            // Keep the caption where it is while no note is heard, without an
            // empty glyph sitting in the middle of the dial.
            None => {
                ui.add_space(84.0);
            }
        }
        ui.vertical_centered(|ui| {
            let (text, color) = match cents {
                Some(cents) if cents.abs() <= 4.0 => ("In tune".to_string(), theme::CREAM),
                Some(cents) => {
                    let direction = if cents < 0.0 { "flat" } else { "sharp" };
                    (
                        format!("{:.0} cents {direction}", cents.abs()),
                        theme::CREAM_DIM,
                    )
                }
                None => ("Play a string".to_string(), theme::MUTED),
            };
            ui.label(RichText::new(text).font(theme::medium(14.0)).color(color));
        });

        ui.add_space(14.0);
        strings(
            ui,
            needle.map(|(index, _)| index),
            mic == MicPermission::Granted,
        );
    });

    ui.add_space(14.0);
    match mic {
        MicPermission::Granted => {
            theme::caption(
                ui,
                "Pull a string and let it ring. The note follows the pitch.",
            );
        }
        MicPermission::Unknown => {
            theme::card(ui, |ui| {
                theme::section(ui, "Listen to your guitar");
                ui.add_space(4.0);
                theme::body(
                    ui,
                    "Chording can tune every string by ear-free listening: it hears the note \
                     through the microphone and shows whether it is sharp or flat.",
                );
                ui.add_space(12.0);
                if theme::primary_button(ui, "Enable microphone", ui.available_width()).clicked() {
                    app.request_microphone();
                }
            });
        }
        MicPermission::Denied => {
            theme::card(ui, |ui| {
                theme::section(ui, "Microphone is off");
                ui.add_space(4.0);
                theme::body(
                    ui,
                    "The tuner needs the microphone. Allow it here, or turn it on for Chording \
                     in Android settings.",
                );
                ui.add_space(12.0);
                if theme::secondary_button(ui, "Try again", ui.available_width()).clicked() {
                    app.request_microphone();
                }
            });
        }
        MicPermission::Unavailable => {
            theme::card(ui, |ui| {
                theme::section(ui, "Microphone tuning");
                ui.add_space(4.0);
                theme::body(
                    ui,
                    "Listening for a guitar needs the Android build, where the microphone is \
                     available. The strings above show the standard tuning.",
                );
            });
        }
    }
    ui.add_space(18.0);
}

/// The arc scale: a needle swings across ±50 cents and is cream at pitch.
fn dial(ui: &mut egui::Ui, needle: Option<(usize, f32)>) {
    let width = ui.available_width();
    let height = 132.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let pivot = Pos2::new(rect.center().x, rect.bottom() - 6.0);
    let radius = (width * 0.42).min(height * 0.92);
    // 50 cents maps to 55 degrees either side of vertical.
    let angle = |cents: f32| -std::f32::consts::FRAC_PI_2 + (cents / 50.0) * 0.96;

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

    // The smooth arc the needle rides on.
    let mut previous = None;
    for step in 0..=40 {
        let cents = -50.0 + step as f32 * 2.5;
        let a = angle(cents);
        let point = Pos2::new(
            pivot.x + a.cos() * (radius + 8.0),
            pivot.y + a.sin() * (radius + 8.0),
        );
        if let Some(previous) = previous {
            painter.line_segment([previous, point], Stroke::new(1.0, theme::LINE));
        }
        previous = Some(point);
    }

    let cents = needle.map(|(_, cents)| cents).unwrap_or(0.0);
    let in_tune = needle.is_some_and(|(_, cents)| cents.abs() <= 4.0);
    let colour = if needle.is_none() {
        theme::MUTED.gamma_multiply(0.6)
    } else if in_tune {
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

    // The bundled font has no flat/sharp glyphs, so plain signs carry the
    // direction instead of empty boxes.
    painter.text(
        Pos2::new(rect.left() + 6.0, rect.bottom() - 12.0),
        Align2::LEFT_BOTTOM,
        "-",
        theme::semibold(18.0),
        theme::MUTED,
    );
    painter.text(
        Pos2::new(rect.right() - 6.0, rect.bottom() - 12.0),
        Align2::RIGHT_BOTTOM,
        "+",
        theme::semibold(18.0),
        theme::MUTED,
    );
}

/// The six open strings, low to high, with the one being heard picked out.
fn strings(ui: &mut egui::Ui, active: Option<usize>, live: bool) {
    // Minimum 48pt touch target width for string buttons
    let min_width = 48.0;
    let gap = 6.0;
    let width = ((ui.available_width() - gap * 5.0) / 6.0).max(38.0);
    let effective_width = width.max(min_width);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (index, string) in STRINGS.iter().enumerate() {
            let selected = active == Some(index);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(effective_width, 58.0), Sense::hover());
            let fill = if selected {
                theme::CREAM
            } else if live {
                theme::SURFACE_2
            } else {
                theme::BG_DEEP
            };
            let ink = if selected {
                theme::NAVY
            } else if live {
                theme::CREAM_DIM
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
}

#[cfg(feature = "revert-to-old-design")]
mod old_design {
    use eframe::egui::{self, Align2, CornerRadius, Pos2, RichText, Sense, Stroke, StrokeKind, Vec2};
    use crate::ui::theme;

    /// Simple tuner without mic permission cards - the old design
    pub fn show_tuner(ui: &mut egui::Ui) {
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
        let cents = 0.0;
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
                let selected = index == 0; // Simplified: always show string 0 selected in old design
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
