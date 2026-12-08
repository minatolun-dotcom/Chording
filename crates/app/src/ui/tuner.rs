//! The tuner: a preset pill and Auto switch, the chromatic meter, and the
//! headstock whose strings, pegs and labels all pick the string to tune.

#[cfg(not(feature = "revert-to-old-design"))]
use chordai_core::tuner::Reading;
use eframe::egui;

use crate::app::ChordaiApp;

#[cfg(not(feature = "revert-to-old-design"))]
use crate::android::MicPermission;
#[cfg(not(feature = "revert-to-old-design"))]
use crate::tuner::{frequencies, note_letter, TUNINGS};
#[cfg(not(feature = "revert-to-old-design"))]
use crate::ui::theme;
#[cfg(not(feature = "revert-to-old-design"))]
use eframe::egui::{
    Align2, Color32, CornerRadius, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2,
};

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    // The old dial is kept behind a build flag so the redesign can be compared
    // against what shipped before it.
    #[cfg(feature = "revert-to-old-design")]
    old_design::show_tuner(app, ui);
    #[cfg(not(feature = "revert-to-old-design"))]
    current(app, ui);
}

#[cfg(not(feature = "revert-to-old-design"))]
fn current(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let width = ui.available_width();
    let scale = (width / 390.0).clamp(0.8, 1.2);

    ui.add_space(app.insets.top as f32 + 10.0);
    let preset_rect = preset_row(app, ui, scale);
    ui.add_space(18.0 * scale);

    let reading = app.tuner.reading;
    let target = app.tuner.target;
    // A reading left over from another tuning would name the wrong note.
    let shown = reading.filter(|reading| target.is_none_or(|target| reading.string == target));

    let meter_height = (ui.available_height() * 0.32).clamp(150.0, 280.0);
    meter(ui, shown, meter_height, scale);

    ui.add_space(10.0 * scale);
    mic_banner(app, ui, scale);
    ui.add_space(6.0 * scale);

    let notes = app.tuner.notes();
    let lit = shown.map(|reading| reading.string).or(target);
    let remaining = ui.available_height().max(150.0);
    if let Some(index) = headstock(ui, notes, lit, remaining) {
        app.tuner.target = Some(index);
        // A tapped string sounds its reference pitch straight away.
        crate::tone::play(frequencies(app.tuner.preset)[index]);
    }

    if app.tuner.menu_open {
        let menu_width = (width - 40.0 * scale).clamp(240.0, 360.0);
        preset_menu(
            app,
            ui,
            scale,
            Pos2::new(preset_rect.left(), preset_rect.bottom() + 8.0 * scale),
            menu_width,
        );
    }
}

/// The preset pill at the left and the AUTO switch at the right.
#[cfg(not(feature = "revert-to-old-design"))]
fn preset_row(app: &mut ChordaiApp, ui: &mut egui::Ui, scale: f32) -> Rect {
    let (row, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 40.0 * scale),
        Sense::hover(),
    );
    let gutter = 20.0 * scale;
    let painter = ui.painter().clone();
    let label = TUNINGS[app.tuner.preset].label;
    let text = painter.layout_no_wrap(label.to_owned(), theme::medium(13.0), theme::CREAM);
    let pill = Rect::from_min_size(
        Pos2::new(row.left() + gutter, row.center().y - 19.0 * scale),
        Vec2::new(text.size().x + 38.0, 38.0 * scale),
    );
    painter.rect_stroke(
        pill,
        CornerRadius::same((19.0 * scale) as u8),
        Stroke::new(1.0, alpha(theme::CREAM, 110)),
        StrokeKind::Inside,
    );
    painter.galley(
        Pos2::new(
            pill.left() + 15.0,
            pill.center().y - text.size().y * 0.5,
        ),
        text.clone(),
        theme::CREAM,
    );
    let chevron = Pos2::new(pill.right() - 17.0, pill.center().y);
    let chevron_stroke = Stroke::new(1.4, alpha(theme::CREAM, 180));
    painter.line_segment(
        [chevron + Vec2::new(-4.0, -2.0), chevron + Vec2::new(0.0, 2.0)],
        chevron_stroke,
    );
    painter.line_segment(
        [chevron + Vec2::new(0.0, 2.0), chevron + Vec2::new(4.0, -2.0)],
        chevron_stroke,
    );
    let pill_response = ui.interact(
        pill,
        ui.scope_id().with("tuner_preset"),
        Sense::click(),
    );
    if pill_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if pill_response.clicked() {
        app.tuner.menu_open = !app.tuner.menu_open;
    }

    // AUTO label and switch, right aligned.
    let auto = app.tuner.target.is_none();
    let switch = Rect::from_min_size(
        Pos2::new(
            row.right() - gutter - 46.0 * scale,
            row.center().y - 13.0 * scale,
        ),
        Vec2::new(46.0 * scale, 26.0 * scale),
    );
    let auto_text = painter.layout_no_wrap("AUTO".to_owned(), theme::semibold(10.5), theme::CREAM);
    let auto_colour = if auto {
        theme::CREAM
    } else {
        theme::MUTED
    };
    painter.galley(
        Pos2::new(
            switch.left() - 12.0 - auto_text.size().x,
            row.center().y - auto_text.size().y * 0.5,
        ),
        auto_text,
        auto_colour,
    );
    painter.rect_filled(
        switch,
        CornerRadius::same((13.0 * scale) as u8),
        if auto {
            theme::CREAM
        } else {
            theme::SURFACE_2
        },
    );
    let knob = 20.0 * scale;
    painter.circle_filled(
        Pos2::new(
            if auto {
                switch.right() - 3.0 - knob * 0.5
            } else {
                switch.left() + 3.0 + knob * 0.5
            },
            switch.center().y,
        ),
        knob * 0.5,
        if auto { theme::NAVY } else { theme::MUTED },
    );
    let switch_response = ui.interact(
        switch,
        ui.scope_id().with("tuner_auto"),
        Sense::click(),
    );
    if switch_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if switch_response.clicked() {
        app.tuner.target = if auto {
            Some(
                app.tuner
                    .reading
                    .map(|reading| reading.string)
                    .or(app.tuner.target)
                    .unwrap_or(0),
            )
        } else {
            None
        };
    }

    pill
}

/// One sample of the craft's flight path, kept only long enough to draw the
/// thin wake behind it.
#[derive(Clone, Copy)]
struct TrailPoint {
    /// Horizontal offset from the centre, in [-1, 1].
    x: f32,
    at: f64,
}

/// The flight state that survives between frames: the craft's damped position
/// and its wake. The grid is derived from the position every frame, so it can
/// never drift out of sync with the pitch.
struct Flight {
    x: f32,
    vx: f32,
    at: f64,
    trail: Vec<TrailPoint>,
}

impl Default for Flight {
    fn default() -> Self {
        Self {
            x: 0.0,
            vx: 0.0,
            at: 0.0,
            trail: Vec::with_capacity(TRAIL_POINTS),
        }
    }
}

/// How long the wake takes to fade, and its hard cap. A short-lived trail
/// keeps the flight feeling without ever becoming a line on a dial.
const TRAIL_SECONDS: f64 = 0.34;
const TRAIL_POINTS: usize = 48;
/// Spring and damper for the craft: near-critical damping, so a new note
/// glides to its place quickly and settles without bouncing.
const FLIGHT_STIFFNESS: f32 = 120.0;
const FLIGHT_DAMPING: f32 = 19.0;

// The scene's own palette: a dark flight deck instead of the app's navy.
const DECK: Color32 = Color32::from_rgb(0x07, 0x13, 0x0e);
const GRID_LINE: Color32 = Color32::from_rgb(0x1b, 0x39, 0x2b);
const GRID_EDGE: Color32 = Color32::from_rgb(0x24, 0x4c, 0x38);
const FLIGHT_GREEN: Color32 = Color32::from_rgb(0x6e, 0xe7, 0xa4);

/// The chromatic meter: a small craft flying horizontally over a dark green
/// grid. Cents move the craft, and the grid shifts the opposite way by the
/// same distance, so the world streams past while the craft changes pitch.
/// There is no dial, scale or ruler here.
#[cfg(not(feature = "revert-to-old-design"))]
fn meter(ui: &mut egui::Ui, reading: Option<Reading>, height: f32, scale: f32) {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::hover(),
    );
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 0, DECK);

    let now = ui.input(|input| input.time);
    let animate = ui.style().animation_time > 0.0;
    let target = match reading {
        Some(reading) => (reading.cents / 50.0).clamp(-1.0, 1.0),
        None => 0.0,
    };

    // The craft's position is a damped spring towards the measured cents. The
    // detector already smooths its reading; this second stage gives the marker
    // weight, so direction changes ease instead of snapping.
    let id = ui.scope_id().with("flight");
    // A shared handle keeps the per-frame lookup cheap: the state is created
    // once and then borrowed, instead of cloning the wake every frame.
    let state = ui.data_mut(|data| {
        data.get_temp_mut_or_insert_with::<std::sync::Arc<std::sync::Mutex<Flight>>>(id, || {
            std::sync::Arc::new(std::sync::Mutex::new(Flight::default()))
        })
        .clone()
    });
    let mut flight = state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let dt = if flight.at > 0.0 {
        (now - flight.at).clamp(0.0, 0.05) as f32
    } else {
        0.0
    };
    flight.at = now;
    if animate {
        // Sub-stepping keeps the spring stable if a frame arrives late.
        let steps = ((dt / 0.016).ceil() as usize).clamp(1, 3);
        let step = dt / steps as f32;
        for _ in 0..steps {
            let accel = (target - flight.x) * FLIGHT_STIFFNESS - flight.vx * FLIGHT_DAMPING;
            flight.vx += accel * step;
            flight.x += flight.vx * step;
        }
        if target == 0.0 && flight.x.abs() < 0.0005 && flight.vx.abs() < 0.01 {
            flight.x = 0.0;
            flight.vx = 0.0;
        }
        if (target - flight.x).abs() > 0.0005 || flight.vx.abs() > 0.01 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
    } else {
        // Previews and reduced motion show the settled position.
        flight.x = target;
        flight.vx = 0.0;
    }

    let centre = rect.center().x;
    let travel = rect.width() * 0.34;
    let ship = Pos2::new(centre + flight.x * travel, rect.top() + rect.height() * 0.46);
    let tuned = reading.is_some_and(|reading| reading.in_tune());

    // The grid: square cells in a dark green deck. It is shifted by exactly the
    // craft's displacement in the opposite direction (craft right, grid left),
    // then wrapped on its own cell, so the motion cannot desynchronise.
    let step = 42.0 * scale;
    let shift = -flight.x * travel;
    let mut x = rect.left() + shift.rem_euclid(step) - step;
    while x <= rect.right() + 0.5 {
        if x >= rect.left() - 0.5 {
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(1.0, GRID_LINE),
            );
        }
        x += step;
    }
    let mut y = rect.top();
    while y <= rect.bottom() + 0.5 {
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, GRID_LINE),
        );
        y += step;
    }
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, GRID_EDGE),
    );
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, GRID_EDGE),
    );

    // A pair of fixed gates, not a dial line: the craft is home when it sits
    // between them. They warm to green as the note comes into tune.
    let gate = 9.0 * scale;
    let gate_colour = if tuned {
        alpha(FLIGHT_GREEN, 170)
    } else {
        alpha(theme::CREAM_DIM, 80)
    };
    painter.line_segment(
        [
            Pos2::new(centre, rect.top() + 10.0 * scale),
            Pos2::new(centre, rect.top() + 10.0 * scale + gate),
        ],
        Stroke::new(1.5, gate_colour),
    );

    painter.text(
        Pos2::new(rect.left() + 14.0 * scale, rect.top() + 11.0 * scale),
        Align2::LEFT_TOP,
        "FLAT",
        theme::medium(9.5),
        alpha(theme::CREAM_DIM, 90),
    );
    painter.text(
        Pos2::new(rect.right() - 14.0 * scale, rect.top() + 11.0 * scale),
        Align2::RIGHT_TOP,
        "SHARP",
        theme::medium(9.5),
        alpha(theme::CREAM_DIM, 90),
    );

    // Wake: a short, thin line that fades with age. It follows the craft's
    // recent positions, so it shows where the note has been rather than
    // accumulating into a permanent line.
    flight.trail.retain(|point| now - point.at < TRAIL_SECONDS);
    if reading.is_some()
        && flight
            .trail
            .last()
            .is_none_or(|point| (point.x - flight.x).abs() * travel > 0.6)
    {
        if flight.trail.len() >= TRAIL_POINTS {
            flight.trail.remove(0);
        }
        let x = flight.x;
        flight.trail.push(TrailPoint { x, at: now });
    }
    if flight.trail.len() >= 2 {
        let colour = if tuned { FLIGHT_GREEN } else { Color32::WHITE };
        for pair in flight.trail.windows(2) {
            let age = ((now - pair[0].at) / TRAIL_SECONDS).clamp(0.0, 1.0) as f32;
            let strength = (1.0 - age).powf(1.6);
            let from = Pos2::new(centre + pair[0].x * travel, ship.y);
            let to = Pos2::new(centre + pair[1].x * travel, ship.y);
            // A faint halo under a fine core: glow without a fat stroke.
            painter.line_segment(
                [from, to],
                Stroke::new(2.8 * scale, alpha(colour, (34.0 * strength) as u8)),
            );
            painter.line_segment(
                [from, to],
                Stroke::new(1.15, alpha(colour, (150.0 * strength) as u8)),
            );
        }
    }
    if !flight.trail.is_empty() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(16));
    }

    // The craft: a clean white ring with a small core. It only turns green in
    // tune, and its glow is deliberately restrained.
    let colour = match reading {
        Some(_) if tuned => FLIGHT_GREEN,
        Some(_) => Color32::WHITE,
        None => alpha(theme::CREAM_DIM, 120),
    };
    if reading.is_some() {
        painter.circle_filled(ship, 15.0 * scale, alpha(colour, if tuned { 26 } else { 12 }));
    }
    if tuned && animate {
        let pulse = ((now * 2.6).sin() as f32 * 0.5 + 0.5).clamp(0.0, 1.0);
        painter.circle_stroke(
            ship,
            (11.0 + 3.0 * pulse) * scale,
            Stroke::new(1.0, alpha(FLIGHT_GREEN, (46.0 * (1.0 - pulse)) as u8)),
        );
    }
    painter.circle_stroke(ship, 8.0 * scale, Stroke::new(1.6, colour));
    painter.circle_filled(ship, 2.2 * scale, colour);

    if let Some(reading) = reading {
        let (caption, colour) = if tuned {
            ("IN TUNE", FLIGHT_GREEN)
        } else if reading.cents < 0.0 {
            ("TUNE UP", theme::INK)
        } else {
            ("TUNE DOWN", theme::DANGER)
        };
        painter.text(
            Pos2::new(centre, rect.bottom() - 12.0 * scale),
            Align2::CENTER_BOTTOM,
            caption,
            theme::bold(15.0),
            colour,
        );
    }

}

#[cfg(not(feature = "revert-to-old-design"))]
fn mic_banner(app: &mut ChordaiApp, ui: &mut egui::Ui, scale: f32) {
    let (text, filled) = match app.tuner.mic {
        MicPermission::Granted | MicPermission::Unavailable => return,
        MicPermission::Unknown => ("Enable microphone", true),
        MicPermission::Denied => ("Microphone blocked · tap to retry", false),
    };
    let width = ui.available_width() - 40.0 * scale;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 46.0 * scale),
        Sense::hover(),
    );
    let button = Rect::from_center_size(rect.center(), Vec2::new(width, 44.0 * scale));
    let painter = ui.painter().clone();
    if filled {
        painter.rect_filled(button, CornerRadius::same(14), theme::CREAM);
    } else {
        painter.rect_filled(button, CornerRadius::same(14), theme::SURFACE_2);
        painter.rect_stroke(
            button,
            CornerRadius::same(14),
            Stroke::new(1.0, theme::LINE),
            StrokeKind::Inside,
        );
    }
    painter.text(
        button.center(),
        Align2::CENTER_CENTER,
        text,
        theme::semibold(14.0),
        if filled { theme::NAVY } else { theme::INK },
    );
    if ui
        .interact(button, ui.scope_id().with("tuner_mic"), Sense::click())
        .clicked()
    {
        app.request_microphone();
    }
    let _ = response;
}

/* ------------------------------------------------------------------ */
/* Headstock                                                           */
/* ------------------------------------------------------------------ */

// At the nut the strings run low to high, exactly as on the instrument:
// E A D on the bass side, G B e on the treble side. The pegs above them are
// E A D / G B e too, so each string leaves its own post for its own slot.
#[cfg(not(feature = "revert-to-old-design"))]
const NUT_ORDER: [usize; 6] = [0, 1, 2, 3, 4, 5];
/// The three peg rows, as a fraction of the board's height.
#[cfg(not(feature = "revert-to-old-design"))]
const PEG_ROWS: [f32; 3] = [0.17, 0.485, 0.79];
/// String thicknesses, low to high, at design scale.
#[cfg(not(feature = "revert-to-old-design"))]
const STRING_WIDTHS: [f32; 6] = [3.2, 2.6, 2.1, 1.7, 1.35, 1.05];

/// The six-string acoustic headstock. Tapping a label, a tuning key or the
/// board itself picks the nearest string and returns it.
#[cfg(not(feature = "revert-to-old-design"))]
fn headstock(
    ui: &mut egui::Ui,
    notes: [&'static str; 6],
    lit: Option<usize>,
    height: f32,
) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::hover(),
    );
    let painter = ui.painter().clone();

    // The board is drawn in the design's own 320 x 460 coordinate space, then
    // scaled to the room available. Labels get 330 units so they stay on screen.
    let unit = headstock_unit(ui.available_width(), height);
    let cx = rect.center().x;
    let board_height = 460.0 * unit;
    let top = rect.top() + (rect.height() - board_height) * 0.45;
    let nut_y = top + board_height;
    let half = |t: f32| {
        let half = 0.26 + 0.11 * (std::f32::consts::PI * t).sin() - 0.055 * t;
        half * 320.0 * unit
    };
    let row_y = |row: usize| top + PEG_ROWS[row] * board_height;
    let post_x = |side_right: bool| cx + if side_right { 72.0 } else { -72.0 } * unit;
    let key_x = |side_right: bool| cx + if side_right { 140.0 } else { -140.0 } * unit;
    let label_x = |side_right: bool| cx + if side_right { 184.0 } else { -184.0 } * unit;
    // Which of the three pegs a string uses. The outer strings (low E and high
    // e) sit nearest the nut; D and G sit at the tip, so no string crosses
    // another on its way from the nut to its post.
    let peg_row = |index: usize| match index {
        0 => 2,
        2 => 0,
        other => other % 3,
    };
    let slot_x = |slot: usize| {
        let offsets = [-56.0, -34.0, -11.0, 11.0, 34.0, 56.0];
        cx + offsets[slot] * unit
    };

    // The board outline: an elliptical top cap, then the tapered sides.
    let mut outline = Vec::new();
    let half_top = half(0.0);
    let cap = 18.0 * unit;
    for step in 0..=14 {
        let angle = std::f32::consts::PI - step as f32 * std::f32::consts::PI / 14.0;
        outline.push(Pos2::new(
            cx + half_top * angle.cos(),
            top + cap * (1.0 - angle.sin()),
        ));
    }
    for step in 1..=24 {
        let t = step as f32 / 24.0;
        outline.push(Pos2::new(cx + half(t), top + t * board_height));
    }
    for step in (1..=24).rev() {
        let t = step as f32 / 24.0;
        outline.push(Pos2::new(cx - half(t), top + t * board_height));
    }

    let wood = Color32::from_rgb(0x3a, 0x1c, 0x10);
    painter.add(egui::Shape::Path(egui::epaint::PathShape {
        points: outline.clone(),
        closed: true,
        fill: wood,
        stroke: Stroke::new(9.0 * unit, Color32::from_rgb(0x1a, 0x0c, 0x06)).into(),
    }));
    painter.add(egui::Shape::Path(egui::epaint::PathShape {
        points: outline.clone(),
        closed: true,
        fill: Color32::TRANSPARENT,
        stroke: Stroke::new(5.0 * unit, theme::CREAM_DIM).into(),
    }));

    // Grain: fine lines that follow the taper, so they stay inside the board.
    let grain_dark = Color32::from_rgba_unmultiplied(0, 0, 0, 34);
    let grain_light = Color32::from_rgba_unmultiplied(255, 214, 160, 14);
    for index in 0..26 {
        let u = -0.9 + 1.8 * (index as f32 / 25.0);
        let wobble = (index as f32 * 1.7).sin() * 0.02;
        let mut points = Vec::new();
        for step in 0..=16 {
            let t = step as f32 / 16.0;
            points.push(Pos2::new(
                cx + (u + wobble * (t * 6.0).sin()) * half(t),
                top + t * board_height,
            ));
        }
        painter.add(egui::Shape::line(
            points,
            Stroke::new(
                if index % 3 == 0 { 1.1 } else { 0.7 },
                if index % 4 == 0 { grain_light } else { grain_dark },
            ),
        ));
    }
    // A soft highlight down the middle of the board.
    painter.add(egui::Shape::line(
        (0..=16)
            .map(|step| {
                let t = step as f32 / 16.0;
                Pos2::new(cx - 0.18 * half(t), top + t * board_height)
            })
            .collect::<Vec<_>>(),
        Stroke::new(10.0 * unit, Color32::from_rgba_unmultiplied(0, 0, 0, 30)),
    ));

    // Saddle dot and truss-rod cover.
    painter.circle_filled(
        Pos2::new(cx, top + 44.0 * unit),
        7.0 * unit,
        alpha(theme::CREAM_DIM, 150),
    );
    let cover = Rect::from_center_size(
        Pos2::new(cx, top + 360.0 * unit),
        Vec2::new(32.0 * unit, 52.0 * unit),
    );
    painter.rect_filled(cover, CornerRadius::same((9.0 * unit) as u8), Color32::from_rgb(0x13, 0x0e, 0x0a));
    painter.rect_stroke(
        cover,
        CornerRadius::same((9.0 * unit) as u8),
        Stroke::new(0.8, Color32::from_rgb(0x3a, 0x2a, 0x1c)),
        StrokeKind::Inside,
    );
    for offset in [-12.0, 12.0] {
        painter.circle_filled(
            Pos2::new(cx, cover.center().y + offset * unit),
            1.7 * unit,
            Color32::from_rgb(0x8d, 0x7a, 0x5f),
        );
    }

    // Tuning keys and posts: chrome buttons on chrome shafts, each post with
    // a string hole, so the six keys read as a real 3 + 3 machine-head set.
    for index in 0..6 {
        let side_right = index >= 3;
        let row = peg_row(index);
        let y = row_y(row);
        let post = Pos2::new(post_x(side_right), y);
        let key = Pos2::new(key_x(side_right), y);

        // Shaft: dark housing with a polished top edge and a collar.
        painter.line_segment(
            [key, post],
            Stroke::new(8.0 * unit, Color32::from_rgb(0x32, 0x3b, 0x41)),
        );
        painter.line_segment(
            [key, post],
            Stroke::new(6.0 * unit, Color32::from_rgb(0x7d, 0x89, 0x91)),
        );
        painter.line_segment(
            [
                key + Vec2::new(0.0, -1.1 * unit),
                post + Vec2::new(0.0, -1.1 * unit),
            ],
            Stroke::new(2.0 * unit, Color32::from_rgb(0xd8, 0xe0, 0xe5)),
        );
        painter.circle_filled(post, 6.5 * unit, Color32::from_rgb(0x55, 0x60, 0x67));

        // The button: shadow, brushed chrome disc, rim, dome highlight and the
        // screw at its centre.
        painter.circle_filled(
            key + Vec2::new(0.0, 3.5 * unit),
            17.0 * unit,
            Color32::from_rgba_unmultiplied(0, 0, 0, 105),
        );
        chrome_disc(&painter, key, 16.5 * unit);
        painter.circle_stroke(
            key,
            16.5 * unit,
            Stroke::new(1.2, Color32::from_rgb(0x2f, 0x38, 0x3e)),
        );
        painter.circle_stroke(
            key,
            13.5 * unit,
            Stroke::new(0.8, alpha(theme::CREAM_DIM, 70)),
        );
        painter.circle_filled(
            key + Vec2::new(-4.6 * unit, -5.0 * unit),
            4.2 * unit,
            Color32::from_rgba_unmultiplied(255, 255, 255, 55),
        );
        painter.circle_filled(
            key + Vec2::new(-4.0 * unit, -5.4 * unit),
            2.0 * unit,
            Color32::from_rgba_unmultiplied(255, 255, 255, 120),
        );
        painter.circle_filled(key, 2.6 * unit, Color32::from_rgb(0x2f, 0x38, 0x3e));
        painter.circle_filled(
            key + Vec2::new(-0.7 * unit, -0.7 * unit),
            0.9 * unit,
            Color32::from_rgb(0xb5, 0xbf, 0xc6),
        );

        // The post: a chrome cylinder with the string hole through it.
        painter.circle_filled(
            post + Vec2::new(0.0, 1.5 * unit),
            15.0 * unit,
            Color32::from_rgba_unmultiplied(0, 0, 0, 85),
        );
        chrome_disc(&painter, post, 14.5 * unit);
        painter.circle_stroke(
            post,
            14.5 * unit,
            Stroke::new(1.0, Color32::from_rgb(0x4a, 0x55, 0x5c)),
        );
        painter.circle_stroke(
            post,
            11.5 * unit,
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 60)),
        );
        painter.circle_filled(
            post + Vec2::new(0.0, 1.2 * unit),
            9.6 * unit,
            Color32::from_rgb(0x8d, 0x99, 0xa1),
        );
        painter.circle_filled(
            post + Vec2::new(0.0, 2.6 * unit),
            2.6 * unit,
            Color32::from_rgb(0x22, 0x2a, 0x2f),
        );
        if lit == Some(index) {
            painter.circle_stroke(
                post,
                18.0 * unit,
                Stroke::new(1.6, alpha(theme::CREAM, 220)),
            );
        }
    }

    // Nut, with the six slots the strings leave from.
    let nut_half = 66.0 * unit;
    let nut = Rect::from_min_max(
        Pos2::new(cx - nut_half, nut_y - 14.0 * unit),
        Pos2::new(cx + nut_half, nut_y + 2.0 * unit),
    );
    painter.rect_filled(nut, CornerRadius::same((3.0 * unit) as u8), theme::CREAM_DIM);
    painter.rect_stroke(
        nut,
        CornerRadius::same((3.0 * unit) as u8),
        Stroke::new(0.8, Color32::from_rgb(0x97, 0x84, 0x5f)),
        StrokeKind::Inside,
    );
    for slot in 0..6 {
        painter.line_segment(
            [
                Pos2::new(slot_x(slot), nut_y - 13.0 * unit),
                Pos2::new(slot_x(slot), nut_y + 1.0 * unit),
            ],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x6b, 0x58, 0x38, 130)),
        );
    }

    // Six strings, each from its nut slot to its own peg.
    let string_colour = Color32::from_rgb(0xa9, 0xb3, 0xba);
    for (slot, index) in NUT_ORDER.iter().enumerate() {
        let peg = peg_row(*index);
        let side_right = *index >= 3;
        let post = Pos2::new(post_x(side_right), row_y(peg));
        let start = Pos2::new(slot_x(slot), nut_y - 10.0 * unit);
        let width = (STRING_WIDTHS[*index] * unit).max(0.7);
        painter.line_segment(
            [start + Vec2::new(1.5, 1.5), post + Vec2::new(1.5, 1.5)],
            Stroke::new(width + 2.0, Color32::from_rgba_unmultiplied(20, 10, 5, 140)),
        );
        if lit == Some(*index) {
            painter.line_segment(
                [start, post],
                Stroke::new(width + 7.0, Color32::from_rgba_unmultiplied(245, 236, 203, 46)),
            );
        }
        painter.line_segment(
            [start, post],
            Stroke::new(width, if lit == Some(*index) { theme::CREAM } else { string_colour }),
        );
    }

    // Labels beside the keys, one per string.
    let mut picked = None;
    for index in 0..6 {
        let side_right = index >= 3;
        let y = row_y(peg_row(index));
        let centre = Pos2::new(label_x(side_right), y);
        let active = lit == Some(index);
        let radius = (22.0 * unit).clamp(16.0, 22.0);
        painter.circle_filled(
            centre,
            radius,
            if active {
                Color32::from_rgba_unmultiplied(245, 236, 203, 30)
            } else {
                Color32::from_rgba_unmultiplied(9, 20, 31, 128)
            },
        );
        painter.circle_stroke(
            centre,
            radius,
            Stroke::new(
                if active { 1.6 } else { 1.0 },
                if active {
                    theme::CREAM
                } else {
                    alpha(theme::CREAM, 72)
                },
            ),
        );
        let letter = note_letter(notes[index]);
        painter.text(
            centre,
            Align2::CENTER_CENTER,
            letter,
            theme::medium(18.0),
            if active { theme::CREAM } else { theme::CREAM },
        );
        let response = ui.interact(
            Rect::from_center_size(centre, Vec2::splat(radius * 2.0 + 6.0)),
            ui.scope_id().with(("tuner_label", index)),
            Sense::click(),
        );
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.clicked() {
            picked = Some(index);
        }
    }

    // Tuning keys are targets too.
    for index in 0..6 {
        let side_right = index >= 3;
        let centre = Pos2::new(key_x(side_right), row_y(index % 3));
        let response = ui.interact(
            Rect::from_center_size(centre, Vec2::splat(40.0 * unit)),
            ui.scope_id().with(("tuner_key", index)),
            Sense::click(),
        );
        if response.clicked() {
            picked = Some(index);
        }
    }

    // The board itself: the nearest string to the tap is the one picked.
    let inner = Rect::from_min_max(
        Pos2::new(cx - 80.0 * unit, top + 8.0 * unit),
        Pos2::new(cx + 80.0 * unit, nut_y - 4.0 * unit),
    );
    let board_response = ui.interact(
        inner,
        ui.scope_id().with("tuner_board"),
        Sense::click(),
    );
    if board_response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if board_response.clicked()
        && let Some(pointer) = board_response.interact_pointer_pos()
    {
        let mut best = 0;
        let mut best_distance = f32::INFINITY;
        for (slot, index) in NUT_ORDER.iter().enumerate() {
            let side_right = *index >= 3;
            let start = Pos2::new(slot_x(slot), nut_y - 10.0 * unit);
            let end = Pos2::new(post_x(side_right), row_y(peg_row(*index)));
            let distance = distance_to_segment(pointer, start, end);
            if distance < best_distance {
                best_distance = distance;
                best = *index;
            }
        }
        picked = Some(best);
    }

    picked
}

/// A chrome disc, faked with a vertical light-dark-light gradient so the
/// painted button reads as turned metal rather than a flat circle.
#[cfg(not(feature = "revert-to-old-design"))]
fn chrome_disc(painter: &Painter, centre: Pos2, radius: f32) {
    const BANDS: usize = 18;
    let top = Color32::from_rgb(0xef, 0xf4, 0xf7);
    let middle = Color32::from_rgb(0x66, 0x72, 0x7a);
    let bottom = Color32::from_rgb(0xd2, 0xda, 0xdf);
    let thickness = 2.0 * radius / BANDS as f32 + 0.6;
    for band in 0..BANDS {
        let start = -1.0 + 2.0 * band as f32 / BANDS as f32;
        let end = -1.0 + 2.0 * (band + 1) as f32 / BANDS as f32;
        let offset = (start + end) * 0.5 * radius;
        let half = (radius * radius - offset * offset).max(0.0).sqrt();
        let t = (offset / radius + 1.0) * 0.5;
        let colour = if t < 0.5 {
            theme::blend(top, middle, t * 2.0)
        } else {
            theme::blend(middle, bottom, (t - 0.5) * 2.0)
        };
        painter.line_segment(
            [
                Pos2::new(centre.x - half, centre.y + offset),
                Pos2::new(centre.x + half, centre.y + offset),
            ],
            Stroke::new(thickness, colour),
        );
    }
}

/// How many points one design unit becomes, keeping the labels on screen.
#[cfg(not(feature = "revert-to-old-design"))]
fn headstock_unit(width: f32, height: f32) -> f32 {
    (height * 0.98 / 460.0)
        .min((width * 0.5 - 6.0) / 206.0)
        .max(0.35)
}

#[cfg(not(feature = "revert-to-old-design"))]
fn distance_to_segment(point: Pos2, start: Pos2, end: Pos2) -> f32 {
    let segment = end - start;
    let length_sq = segment.length_sq();
    if length_sq <= f32::EPSILON {
        return point.distance(start);
    }
    let t = ((point - start).dot(segment) / length_sq).clamp(0.0, 1.0);
    point.distance(start + segment * t)
}

/// The tuning menu, floating above the meter.
#[cfg(not(feature = "revert-to-old-design"))]
fn preset_menu(
    app: &mut ChordaiApp,
    ui: &mut egui::Ui,
    scale: f32,
    position: Pos2,
    width: f32,
) {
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

    egui::Area::new(menu_id)
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(&ctx, |ui| {
            egui::Frame::default()
                .fill(Color32::from_rgba_unmultiplied(16, 33, 48, 250))
                .stroke(Stroke::new(1.0, theme::LINE))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (index, tuning) in TUNINGS.iter().enumerate() {
                        let (row, response) = ui.allocate_exact_size(
                            Vec2::new(width, 44.0 * scale),
                            Sense::click(),
                        );
                        if response.hovered() {
                            ui.painter().rect_filled(
                                row,
                                CornerRadius::same(11),
                                theme::SURFACE_2,
                            );
                        }
                        let selected = index == current;
                        ui.painter().text(
                            Pos2::new(row.left() + 10.0, row.center().y),
                            Align2::LEFT_CENTER,
                            tuning.label,
                            theme::medium(13.5),
                            if selected { theme::CREAM } else { theme::CREAM_DIM },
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
                            theme::regular(11.0),
                            if selected { theme::CREAM_DIM } else { theme::MUTED },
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

#[cfg(all(test, not(feature = "revert-to-old-design")))]
mod tests {
    use super::*;

    #[test]
    fn the_headstock_labels_stay_on_screen() {
        for width in [320.0, 360.0, 390.0, 411.0, 600.0] {
            for height in [200.0, 300.0, 450.0, 700.0] {
                let unit = headstock_unit(width, height);
                // The label column sits 184 design units out, plus its radius.
                let edge = 184.0 * unit + 22.0;
                assert!(
                    edge <= width * 0.5,
                    "{width}x{height} pushes the labels {edge} from the centre"
                );
                assert!(unit >= 0.35);
            }
        }
    }
}

#[cfg(not(feature = "revert-to-old-design"))]
fn alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

#[cfg(feature = "revert-to-old-design")]
mod old_design {
    use chordai_core::tuner::STRINGS;
    use eframe::egui::{self, Align2, CornerRadius, Pos2, Sense, Stroke, StrokeKind, Vec2};
    use crate::app::ChordaiApp;
    use crate::ui::theme;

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
