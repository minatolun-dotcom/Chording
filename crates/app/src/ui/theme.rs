//! Visual system for the Chording app.
//!
//! One palette, one type scale, one radius family, one button pair. The colours
//! and shapes follow the original Chordai product: deep navy ground, cream chord names,
//! slate panels and cream-filled chord pills.

use std::sync::Arc;

use chordai_core::dictionary::{self, Fingering};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    Painter, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, TextEdit, TextStyle, Ui,
    Vec2,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

pub const BG: Color32 = Color32::from_rgb(0x0F, 0x1D, 0x2B);
pub const BG_DEEP: Color32 = Color32::from_rgb(0x09, 0x14, 0x1F);
pub const SURFACE: Color32 = Color32::from_rgb(0x16, 0x2A, 0x3E);
pub const SURFACE_2: Color32 = Color32::from_rgb(0x1E, 0x36, 0x4D);
pub const SURFACE_3: Color32 = Color32::from_rgb(0x27, 0x42, 0x5B);
pub const LINE: Color32 = Color32::from_rgb(0x2B, 0x45, 0x5D);
pub const CREAM: Color32 = Color32::from_rgb(0xF5, 0xEC, 0xCB);
pub const CREAM_DIM: Color32 = Color32::from_rgb(0xC9, 0xBF, 0x9F);
pub const INK: Color32 = Color32::from_rgb(0xF1, 0xF6, 0xFA);
pub const MUTED: Color32 = Color32::from_rgb(0x93, 0xA8, 0xBB);
pub const NAVY: Color32 = Color32::from_rgb(0x10, 0x21, 0x30);
pub const DANGER: Color32 = Color32::from_rgb(0xE2, 0x72, 0x5B);
pub const CYAN: Color32 = Color32::from_rgb(0x99, 0xFF, 0xFF);

/// Horizontal page gutter, in points.
pub const GUTTER: f32 = 20.0;
/// Widest reading column on tablets and in landscape.
pub const MAX_COLUMN: f32 = 560.0;
/// Fixed application bar height, above the system status bar.
pub const APP_BAR: f32 = 52.0;
/// Bottom navigation height, above the system navigation bar.
pub const NAV_HEIGHT: f32 = 62.0;

/// Linear mix of two opaque colours, `t` from 0 (`a`) to 1 (`b`).
pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

/// Panel side margin, clamped to what egui's `Margin` (i8) can hold.
pub fn edge_margin(inset: f32) -> i8 {
    (GUTTER + inset).round().clamp(0.0, 120.0) as i8
}

/// Centre a column of content at `MAX_COLUMN`; used inside scroll areas.
pub fn centered(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let available = ui.available_width();
    let width = available.min(MAX_COLUMN);
    let pad = ((available - width) * 0.5).max(0.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui);
        });
    });
}

/// Centre one row at `MAX_COLUMN`; used by the app bar and bottom navigation.
pub fn centered_row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let available = ui.available_width();
    let width = available.min(MAX_COLUMN);
    let pad = ((available - width) * 0.5).max(0.0);
    let height = ui.available_height();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(pad);
        ui.allocate_ui_with_layout(
            Vec2::new(width, height),
            egui::Layout::left_to_right(egui::Align::Center),
            add,
        );
    });
}

/// Draw the app mark: the same five strings, three frets and three dots as
/// `res/icon.svg`, cropped to the launcher icon's inner card so it fills the
/// rect the way the installed icon does.
pub fn draw_mark(painter: &Painter, rect: Rect, color: Color32) {
    // The launcher icon's rounded card, so the mark reads the same at app-bar
    // size as it does on the home screen of the phone.
    painter.rect_filled(
        rect,
        CornerRadius::same((rect.width() * 0.22).round() as u8),
        SURFACE_2,
    );
    let x = |u: f32| rect.left() + rect.width() * u;
    let y = |v: f32| rect.top() + rect.height() * v;
    let stroke = (rect.width() * 0.0375).max(1.0);
    for (u, top, bottom) in [
        (0.25, 0.225, 0.775),
        (0.375, 0.15, 0.85),
        (0.5, 0.1, 0.9),
        (0.625, 0.15, 0.85),
        (0.75, 0.225, 0.775),
    ] {
        painter.line_segment(
            [Pos2::new(x(u), y(top)), Pos2::new(x(u), y(bottom))],
            Stroke::new(stroke, color),
        );
    }
    for v in [0.35, 0.525, 0.7] {
        painter.line_segment(
            [Pos2::new(x(0.2), y(v)), Pos2::new(x(0.8), y(v))],
            Stroke::new(stroke * 0.85, color.gamma_multiply(0.8)),
        );
    }
    for (u, v) in [(0.375, 0.525), (0.625, 0.35), (0.625, 0.7)] {
        painter.circle_filled(Pos2::new(x(u), y(v)), rect.width() * 0.075, color);
    }
}

/// The mark and wordmark as one lockup, so every screen that shows the brand
/// uses the same drawing and spacing.
pub fn brand(ui: &mut Ui, mark_size: f32, text_size: f32) -> Response {
    let font = semibold(text_size);
    let galley = ui
        .painter()
        .layout_no_wrap("Chording".to_string(), font.clone(), CREAM);
    let gap = mark_size * 0.22;
    let width = mark_size + gap + galley.size().x;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, mark_size), Sense::hover());
    let mark_rect = Rect::from_min_size(rect.min, Vec2::splat(mark_size));
    draw_mark(ui.painter(), mark_rect, CREAM);
    ui.painter().text(
        Pos2::new(mark_rect.right() + gap, rect.center().y),
        Align2::LEFT_CENTER,
        "Chording",
        font,
        CREAM,
    );
    response
}

// ---------------------------------------------------------------------------
// Type
// ---------------------------------------------------------------------------

const FAMILY_LIGHT: &str = "figtree-light";
const FAMILY_REGULAR: &str = "figtree-regular";
const FAMILY_MEDIUM: &str = "figtree-medium";
const FAMILY_SEMIBOLD: &str = "figtree-semibold";
const FAMILY_BOLD: &str = "figtree-bold";

fn family(name: &str) -> FontFamily {
    FontFamily::Name(Arc::<str>::from(name))
}

pub fn light(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_LIGHT))
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_REGULAR))
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_MEDIUM))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_SEMIBOLD))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_BOLD))
}

/// Install Figtree and the dark navy widget style. Safe to call once per context.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let faces = [
        (
            FAMILY_LIGHT,
            &include_bytes!("../../assets/Figtree-300.ttf")[..],
        ),
        (
            FAMILY_REGULAR,
            &include_bytes!("../../assets/Figtree-400.ttf")[..],
        ),
        (
            FAMILY_MEDIUM,
            &include_bytes!("../../assets/Figtree-500.ttf")[..],
        ),
        (
            FAMILY_SEMIBOLD,
            &include_bytes!("../../assets/Figtree-600.ttf")[..],
        ),
        (
            FAMILY_BOLD,
            &include_bytes!("../../assets/Figtree-700.ttf")[..],
        ),
    ];
    for (name, bytes) in faces {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for name in [
        FAMILY_LIGHT,
        FAMILY_REGULAR,
        FAMILY_MEDIUM,
        FAMILY_SEMIBOLD,
        FAMILY_BOLD,
    ] {
        let mut chain = vec![name.to_owned()];
        chain.extend(fallback.iter().cloned());
        fonts.families.insert(family(name), chain);
    }
    let mut proportional = vec![FAMILY_REGULAR.to_owned()];
    proportional.extend(fallback);
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::ThemePreference::Dark);

    let mut visuals = egui::Visuals::dark();
    visuals.dark_mode = true;
    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = SURFACE_2;
    visuals.text_edit_bg_color = Some(SURFACE);
    visuals.faint_bg_color = SURFACE;
    visuals.override_text_color = Some(INK);
    visuals.weak_text_color = Some(MUTED);
    visuals.hyperlink_color = CREAM;
    visuals.selection.bg_fill = CREAM;
    visuals.selection.stroke = Stroke::new(1.0, NAVY);
    visuals.window_corner_radius = CornerRadius::same(18);
    visuals.window_stroke = Stroke::new(1.0, LINE);
    visuals.menu_corner_radius = CornerRadius::same(14);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.weak_bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);
    visuals.widgets.inactive.bg_fill = SURFACE_2;
    visuals.widgets.inactive.weak_bg_fill = SURFACE_2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(12);
    visuals.widgets.hovered.bg_fill = SURFACE_3;
    visuals.widgets.hovered.weak_bg_fill = SURFACE_3;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, CREAM_DIM);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(12);
    visuals.widgets.active.bg_fill = CREAM;
    visuals.widgets.active.weak_bg_fill = CREAM;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, CREAM);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, NAVY);
    visuals.widgets.active.corner_radius = CornerRadius::same(12);
    visuals.widgets.open = visuals.widgets.hovered;
    ctx.all_styles_mut(|style| {
        style.text_styles.insert(TextStyle::Small, regular(12.0));
        style.text_styles.insert(TextStyle::Body, regular(15.0));
        style.text_styles.insert(TextStyle::Button, medium(15.0));
        style.text_styles.insert(TextStyle::Heading, light(28.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, regular(13.0));
        style.spacing.item_spacing = Vec2::new(10.0, 10.0);
        style.spacing.button_padding = Vec2::new(16.0, 12.0);
        style.spacing.interact_size = Vec2::new(44.0, 44.0);
        style.spacing.window_margin = Margin::same(0);
        style.spacing.menu_margin = Margin::same(8);
        style.visuals = visuals.clone();
    });
}

// ---------------------------------------------------------------------------
// Text
// ---------------------------------------------------------------------------

pub fn title(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).font(light(32.0)).color(CREAM));
}

pub fn section(ui: &mut Ui, text: impl Into<String>) {
    ui.add_space(4.0);
    ui.label(RichText::new(text.into()).font(semibold(15.0)).color(INK));
}

pub fn caption(ui: &mut Ui, text: impl Into<String>) {
    ui.label(RichText::new(text.into()).font(regular(12.5)).color(MUTED));
}

pub fn body(ui: &mut Ui, text: impl Into<String>) {
    ui.label(
        RichText::new(text.into())
            .font(regular(14.5))
            .color(INK)
            .line_height(Some(21.0)),
    );
}

pub fn label_value(ui: &mut Ui, label: &str, value: impl Into<String>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(label).font(medium(11.5)).color(MUTED));
        ui.label(RichText::new(value.into()).font(medium(15.0)).color(INK));
    });
}

// ---------------------------------------------------------------------------
// Surfaces and controls
// ---------------------------------------------------------------------------

pub fn card_frame() -> egui::Frame {
    egui::Frame::default()
        .fill(SURFACE)
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(16))
}

pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    card_frame().show(ui, add)
}

pub fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<R> {
    egui::Frame::default()
        .fill(SURFACE_2)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(12))
        .show(ui, add)
}

pub fn primary_button(ui: &mut Ui, text: &str, width: f32) -> Response {
    // Taste rule: the button steps on hover and presses on click. Painted by hand
    // because an explicit fill would override egui's style-driven hover state.
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        CREAM.gamma_multiply(0.85)
    } else if response.hovered() {
        CREAM.gamma_multiply(0.93)
    } else {
        CREAM
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(14), fill);
    let galley = painter.layout_no_wrap(text.to_owned(), semibold(15.0), NAVY);
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, NAVY);
    response
}

pub fn secondary_button(ui: &mut Ui, text: &str, width: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 46.0), Sense::click());
    let fill = if response.is_pointer_button_down_on() {
        SURFACE_2.gamma_multiply(0.8)
    } else if response.hovered() {
        SURFACE_3
    } else {
        SURFACE_2
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(14), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(14),
        Stroke::new(1.0, LINE),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(text.to_owned(), medium(14.5), INK);
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, INK);
    response
}

pub fn quiet_button(ui: &mut Ui, text: &str, color: Color32) -> Response {
    ui.add(
        egui::Button::new(RichText::new(text).font(medium(13.5)).color(color))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(10)),
    )
}

/// A two-option pill switch. The cream knob glides between the options, so a
/// change reads as one movement rather than two buttons swapping colour.
/// Returns the newly selected index when the user picks the other option.
pub fn switch(
    ui: &mut Ui,
    id_salt: &str,
    labels: [&str; 2],
    selected: usize,
    width: f32,
) -> Option<usize> {
    let height = 38.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let id = ui.scope_id().with(id_salt);
    let glide = ui.ctx().animate_bool_with_time_and_easing(
        id,
        selected == 1,
        0.26,
        egui::emath::easing::cubic_out,
    );
    let inner = rect.shrink(4.0);
    let half = inner.width() * 0.5;
    let pill = CornerRadius::same((height * 0.5) as u8);
    let knob_radius = CornerRadius::same((inner.height() * 0.5) as u8);
    let painter = ui.painter().clone();
    painter.rect_filled(rect, pill, SURFACE_2);
    painter.rect_stroke(rect, pill, Stroke::new(1.0, LINE), StrokeKind::Inside);
    let knob = Rect::from_min_size(
        Pos2::new(inner.left() + half * glide, inner.top()),
        Vec2::new(half, inner.height()),
    );
    painter.rect_filled(knob, knob_radius, CREAM);

    // At a third of a 320 pt phone the half-width is about 40 pt; 13.5 pt
    // "Basic" and "Precise" touch there. Use the micro-label face only when
    // the shared switch actually gets that narrow, so the two words separate.
    let font_size = if width < 100.0 { 10.5 } else { 13.5 };
    let mut changed = None;
    for (index, label) in labels.iter().enumerate() {
        let segment = Rect::from_min_size(
            Pos2::new(inner.left() + half * index as f32, inner.top()),
            Vec2::new(half, inner.height()),
        );
        let response = ui.interact(segment, id.with(index), Sense::click());
        if response.clicked() && index != selected {
            changed = Some(index);
        }
        let colour = if index == selected {
            NAVY
        } else if response.hovered() {
            INK
        } else {
            MUTED
        };
        painter.text(
            segment.center(),
            Align2::CENTER_CENTER,
            *label,
            medium(font_size),
            colour,
        );
    }
    changed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Back,
    Plus,
    Trash,
    Refresh,
    ChevronRight,
    Search,
    Gear,
    Waveform,
    Grid,
    Sliders,
    Folder,
    Note,
    Check,
    Minus,
    Close,
    Download,
    More,
    Play,
    Pause,
    SkipBack,
    SkipForward,
    Upload,
    History,
    Link,
    Stems,
    Vocals,
    Drums,
    Bass,
    Guitar,
    Piano,
    Other,
    Mute,
    Solo,
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tint: Color32) -> Response {
    icon_button_sized(ui, icon, tint, 44.0)
}

pub fn icon_button_sized(ui: &mut Ui, icon: Icon, tint: Color32, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if response.is_pointer_button_down_on() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(12), SURFACE_3);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(12), SURFACE_2);
    }
    let glyph = Rect::from_center_size(rect.center(), Vec2::splat(24.0));
    draw_icon(ui.painter(), icon, glyph, tint);
    response
}

pub fn draw_icon(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.8, color);
    let p = |x: f32, y: f32| {
        Pos2::new(
            rect.left() + rect.width() * x / 24.0,
            rect.top() + rect.height() * y / 24.0,
        )
    };
    match icon {
        Icon::Back => {
            painter.line_segment([p(15.0, 5.0), p(8.0, 12.0)], stroke);
            painter.line_segment([p(8.0, 12.0), p(15.0, 19.0)], stroke);
        }
        Icon::Download => {
            painter.line_segment([p(12.0, 4.0), p(12.0, 15.0)], stroke);
            painter.line_segment([p(7.0, 10.0), p(12.0, 15.0)], stroke);
            painter.line_segment([p(17.0, 10.0), p(12.0, 15.0)], stroke);
            painter.line_segment([p(6.0, 19.0), p(18.0, 19.0)], stroke);
        }
        Icon::Upload => {
            painter.line_segment([p(12.0, 16.0), p(12.0, 5.0)], stroke);
            painter.line_segment([p(7.0, 10.0), p(12.0, 5.0)], stroke);
            painter.line_segment([p(17.0, 10.0), p(12.0, 5.0)], stroke);
            painter.line_segment([p(6.0, 20.0), p(18.0, 20.0)], stroke);
        }
        Icon::History => {
            painter.circle_stroke(p(12.0, 12.0), rect.width() * 0.34, stroke);
            painter.line_segment([p(12.0, 12.0), p(12.0, 7.5)], stroke);
            painter.line_segment([p(12.0, 12.0), p(15.5, 14.0)], stroke);
        }
        Icon::Link => {
            // Two overlapping rounded loops form a chain link.
            let radius = (rect.width() * 0.14).round().max(2.0) as u8;
            painter.rect_stroke(
                Rect::from_min_max(p(4.0, 9.0), p(14.0, 15.0)),
                CornerRadius::same(radius),
                stroke,
                StrokeKind::Middle,
            );
            painter.rect_stroke(
                Rect::from_min_max(p(10.0, 9.0), p(20.0, 15.0)),
                CornerRadius::same(radius),
                stroke,
                StrokeKind::Middle,
            );
        }
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(8.0, 5.0), p(19.0, 12.0), p(8.0, 19.0)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            painter.rect_filled(
                Rect::from_min_max(p(8.0, 5.0), p(11.0, 19.0)),
                CornerRadius::same(1),
                color,
            );
            painter.rect_filled(
                Rect::from_min_max(p(14.0, 5.0), p(17.0, 19.0)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::SkipBack => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(20.0, 5.0), p(9.0, 12.0), p(20.0, 19.0)],
                color,
                Stroke::NONE,
            ));
            painter.rect_filled(
                Rect::from_min_max(p(5.0, 5.0), p(8.0, 19.0)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::SkipForward => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(4.0, 5.0), p(15.0, 12.0), p(4.0, 19.0)],
                color,
                Stroke::NONE,
            ));
            painter.rect_filled(
                Rect::from_min_max(p(16.0, 5.0), p(19.0, 19.0)),
                CornerRadius::same(1),
                color,
            );
        }
        Icon::ChevronRight => {
            painter.line_segment([p(9.0, 5.0), p(16.0, 12.0)], stroke);
            painter.line_segment([p(16.0, 12.0), p(9.0, 19.0)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([p(12.0, 5.0), p(12.0, 19.0)], stroke);
            painter.line_segment([p(5.0, 12.0), p(19.0, 12.0)], stroke);
        }
        Icon::Close => {
            painter.line_segment([p(6.0, 6.0), p(18.0, 18.0)], stroke);
            painter.line_segment([p(18.0, 6.0), p(6.0, 18.0)], stroke);
        }
        Icon::Trash => {
            painter.line_segment([p(4.5, 7.0), p(19.5, 7.0)], stroke);
            painter.line_segment([p(9.5, 7.0), p(9.5, 4.5)], stroke);
            painter.line_segment([p(14.5, 7.0), p(14.5, 4.5)], stroke);
            painter.line_segment([p(9.5, 4.5), p(14.5, 4.5)], stroke);
            painter.line_segment([p(6.5, 7.0), p(7.5, 20.0)], stroke);
            painter.line_segment([p(17.5, 7.0), p(16.5, 20.0)], stroke);
            painter.line_segment([p(7.5, 20.0), p(16.5, 20.0)], stroke);
            painter.line_segment([p(10.5, 10.5), p(10.5, 17.0)], stroke);
            painter.line_segment([p(13.5, 10.5), p(13.5, 17.0)], stroke);
        }
        Icon::Refresh => {
            // A standard circular refresh arrow: an open ring with a solid
            // arrowhead at the top right, pointing clockwise.
            let center = (12.0_f32, 12.0_f32);
            let radius = 7.2_f32;
            let start = 0.35_f32;
            let sweep = 4.6_f32;
            let steps = 28;
            let mut points = Vec::with_capacity(steps + 1);
            for step in 0..=steps {
                let angle = start + sweep * step as f32 / steps as f32;
                points.push(p(
                    center.0 + angle.cos() * radius,
                    center.1 + angle.sin() * radius,
                ));
            }
            painter.add(egui::Shape::line(points, stroke));
            let end = start + sweep;
            let end_point = (center.0 + end.cos() * radius, center.1 + end.sin() * radius);
            let tangent = (-end.sin(), end.cos());
            let perp = (-tangent.1, tangent.0);
            let tip = (end_point.0 + tangent.0 * 3.3, end_point.1 + tangent.1 * 3.3);
            let base_a = (end_point.0 + perp.0 * 2.8, end_point.1 + perp.1 * 2.8);
            let base_b = (end_point.0 - perp.0 * 2.8, end_point.1 - perp.1 * 2.8);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    p(tip.0, tip.1),
                    p(base_a.0, base_a.1),
                    p(base_b.0, base_b.1),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Search => {
            painter.circle_stroke(p(10.5, 10.5), rect.width() * 0.22, Stroke::new(1.7, color));
            painter.line_segment([p(15.5, 15.5), p(20.0, 20.0)], stroke);
        }
        Icon::Gear => {
            painter.circle_stroke(rect.center(), rect.width() * 0.12, Stroke::new(1.7, color));
            for step in 0..8 {
                let angle = step as f32 * std::f32::consts::TAU / 8.0;
                let inner = Vec2::new(angle.cos(), angle.sin()) * rect.width() * 0.24;
                let outer = Vec2::new(angle.cos(), angle.sin()) * rect.width() * 0.36;
                painter.line_segment(
                    [rect.center() + inner, rect.center() + outer],
                    Stroke::new(1.6, color),
                );
            }
        }
        Icon::Waveform => {
            for (x, half) in [
                (4.0, 3.0),
                (8.0, 6.0),
                (12.0, 9.0),
                (16.0, 5.0),
                (20.0, 2.5),
            ] {
                painter.line_segment(
                    [p(x, 12.0 - half), p(x, 12.0 + half)],
                    Stroke::new(2.0, color),
                );
            }
        }
        Icon::Grid => {
            for y in [6.0, 12.0, 18.0] {
                for x in [6.0, 12.0, 18.0] {
                    painter.circle_filled(p(x, y), 1.7, color);
                }
            }
        }
        Icon::Sliders => {
            for (y, knob) in [(7.0, 15.0), (12.0, 9.0), (17.0, 16.0)] {
                painter.line_segment([p(4.0, y), p(20.0, y)], Stroke::new(1.6, color));
                painter.circle_filled(p(knob, y), 2.4, color);
            }
        }
        Icon::Folder => {
            painter.add(egui::Shape::line(
                vec![
                    p(3.5, 19.0),
                    p(3.5, 7.0),
                    p(9.0, 7.0),
                    p(11.0, 9.5),
                    p(20.5, 9.5),
                    p(20.5, 19.0),
                    p(3.5, 19.0),
                ],
                stroke,
            ));
            painter.line_segment([p(3.5, 12.0), p(20.5, 12.0)], stroke);
        }
        Icon::Note => {
            painter.circle_filled(p(9.0, 17.0), rect.width() * 0.11, color);
            painter.line_segment([p(11.5, 16.5), p(11.5, 6.0)], stroke);
            painter.line_segment([p(11.5, 6.0), p(17.0, 8.5)], stroke);
        }
        Icon::Check => {
            painter.line_segment([p(5.0, 12.5), p(10.0, 17.5)], stroke);
            painter.line_segment([p(10.0, 17.5), p(19.0, 6.5)], stroke);
        }
        Icon::Minus => {
            painter.line_segment([p(5.0, 12.0), p(19.0, 12.0)], stroke);
        }
        Icon::More => {
            for x in [7.0, 12.0, 17.0] {
                painter.circle_filled(p(x, 12.0), 1.8, color);
            }
        }
        Icon::Stems => {
            painter.line_segment([p(4.2, 5.5), p(4.2, 18.5)], Stroke::new(2.0, color));
            for (y, bend) in [(7.0, 10.5), (12.0, 6.2), (17.0, 10.5)] {
                painter.add(egui::Shape::line(
                    vec![p(6.2, 12.0), p(bend, y), p(17.8, y)],
                    Stroke::new(1.7, color),
                ));
                painter.circle_filled(p(19.5, y), 1.8, color);
            }
        }
        Icon::Vocals => {
            painter.rect_stroke(
                Rect::from_min_max(p(9.0, 3.0), p(15.0, 13.0)),
                CornerRadius::same(3),
                stroke,
                StrokeKind::Middle,
            );
            painter.add(egui::Shape::line(
                vec![
                    p(5.8, 11.0),
                    p(5.8, 13.0),
                    p(7.2, 15.4),
                    p(9.6, 16.8),
                    p(12.0, 17.3),
                    p(14.4, 16.8),
                    p(16.8, 15.4),
                    p(18.2, 13.0),
                    p(18.2, 11.0),
                ],
                stroke,
            ));
            painter.line_segment([p(12.0, 17.3), p(12.0, 20.5)], stroke);
            painter.line_segment([p(8.5, 20.5), p(15.5, 20.5)], stroke);
        }
        Icon::Drums => {
            painter.rect_stroke(
                Rect::from_min_max(p(5.0, 10.0), p(19.0, 18.0)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Middle,
            );
            painter.line_segment([p(5.4, 12.2), p(18.6, 12.2)], stroke);
            painter.line_segment([p(7.5, 3.5), p(12.0, 9.0)], stroke);
            painter.line_segment([p(16.5, 3.5), p(12.0, 9.0)], stroke);
        }
        Icon::Bass => {
            painter.circle_filled(p(8.6, 17.4), 2.7, color);
            painter.line_segment([p(11.3, 17.4), p(11.3, 5.2)], Stroke::new(1.8, color));
            painter.add(egui::Shape::line(
                vec![p(11.3, 5.2), p(15.8, 7.0), p(16.6, 9.5), p(16.2, 12.2)],
                stroke,
            ));
        }
        Icon::Guitar => {
            painter.circle_stroke(p(8.6, 15.6), 4.6, stroke);
            painter.circle_filled(p(8.6, 15.6), 1.3, color);
            painter.line_segment([p(12.1, 12.1), p(19.2, 5.0)], stroke);
            painter.line_segment([p(17.4, 3.9), p(20.1, 6.6)], stroke);
            painter.line_segment([p(16.2, 5.6), p(18.6, 8.0)], Stroke::new(1.4, color));
        }
        Icon::Piano => {
            painter.rect_stroke(
                Rect::from_min_max(p(4.0, 6.5), p(20.0, 17.5)),
                CornerRadius::same(2),
                stroke,
                StrokeKind::Middle,
            );
            for x in [8.0, 12.0, 16.0] {
                painter.line_segment([p(x, 11.0), p(x, 17.5)], Stroke::new(1.5, color));
            }
            for x in [8.0, 12.0] {
                painter.rect_filled(
                    Rect::from_min_max(p(x - 0.95, 6.5), p(x + 0.95, 11.0)),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
        Icon::Other => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    p(12.0, 3.5),
                    p(13.6, 10.4),
                    p(20.5, 12.0),
                    p(13.6, 13.6),
                    p(12.0, 20.5),
                    p(10.4, 13.6),
                    p(3.5, 12.0),
                    p(10.4, 10.4),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Mute => {
            painter.add(egui::Shape::line(
                vec![
                    p(3.8, 9.6),
                    p(7.8, 9.6),
                    p(13.0, 5.0),
                    p(13.0, 19.0),
                    p(7.8, 14.4),
                    p(3.8, 14.4),
                    p(3.8, 9.6),
                ],
                stroke,
            ));
        }
        Icon::Solo => {
            // Headphones: a headband arc and two ear cups.
            let mut band = Vec::with_capacity(13);
            for step in 0..=12 {
                let angle = std::f32::consts::PI * step as f32 / 12.0;
                band.push(p(12.0 - 6.0 * angle.cos(), 13.4 - 8.6 * angle.sin()));
            }
            painter.add(egui::Shape::line(band, stroke));
            for left in [4.1, 16.1] {
                painter.rect_stroke(
                    Rect::from_min_max(p(left, 12.2), p(left + 3.8, 19.2)),
                    CornerRadius::same(2),
                    stroke,
                    StrokeKind::Middle,
                );
            }
        }
    }
}

/// A root / chord name chip. Returns the click response.
pub fn chip(ui: &mut Ui, text: &str, selected: bool) -> Response {
    let font = medium(13.0);
    let color = if selected { NAVY } else { INK };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, color);
    let width = (galley.size().x + 26.0).max(44.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 38.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(19), CREAM);
    } else {
        let fill = if response.is_pointer_button_down_on() {
            SURFACE_2.gamma_multiply(0.8)
        } else if response.hovered() {
            SURFACE_3
        } else {
            SURFACE_2
        };
        painter.rect_filled(rect, CornerRadius::same(19), fill);
        painter.rect_stroke(
            rect,
            CornerRadius::same(19),
            Stroke::new(1.0, LINE),
            StrokeKind::Inside,
        );
    }
    let pos = rect.center() - galley.size() * 0.5;
    painter.galley(pos, galley, color);
    response
}

/// A segmented control. Returns the newly selected index, if any.
pub fn segmented(ui: &mut Ui, id_salt: &str, labels: &[&str], selected: usize) -> Option<usize> {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(14), SURFACE_2);
    let count = labels.len().max(1) as f32;
    let segment_width = (rect.width() - 8.0) / count;
    let mut changed = None;
    for (index, text) in labels.iter().enumerate() {
        let segment = Rect::from_min_size(
            Pos2::new(
                rect.left() + 4.0 + index as f32 * segment_width,
                rect.top() + 4.0,
            ),
            Vec2::new(segment_width, rect.height() - 8.0),
        );
        let response = ui.interact(
            segment,
            ui.scope_id().with((id_salt, index)),
            Sense::click(),
        );
        if response.clicked() && index != selected {
            changed = Some(index);
        }
        if index == selected {
            ui.painter()
                .rect_filled(segment, CornerRadius::same(11), CREAM);
        }
        ui.painter().text(
            segment.center(),
            Align2::CENTER_CENTER,
            *text,
            medium(13.5),
            if index == selected { NAVY } else { MUTED },
        );
    }
    changed
}

pub fn divider(ui: &mut Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, LINE);
}

pub fn key_badge(ui: &mut Ui, key: &str) {
    let font = medium(12.5);
    let galley = ui.painter().layout_no_wrap(key.to_owned(), font, NAVY);
    let width = galley.size().x + 44.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(17), CREAM);
    let note_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 17.0, rect.center().y),
        Vec2::splat(17.0),
    );
    draw_icon(painter, Icon::Note, note_rect, NAVY);
    painter.galley(
        Pos2::new(rect.left() + 31.0, rect.center().y - galley.size().y * 0.5),
        galley,
        NAVY,
    );
}

// ---------------------------------------------------------------------------
// Fretboards
// ---------------------------------------------------------------------------

/// Open-string note names for an instrument, low string first.
pub fn tuning_notes(instrument: &str) -> Vec<String> {
    dictionary::tunings()
        .iter()
        .find(|tuning| tuning.instrument.eq_ignore_ascii_case(instrument))
        .map(|tuning| {
            tuning
                .tuning
                .split(',')
                .map(|note| {
                    note.trim()
                        .trim_end_matches(|character: char| character.is_ascii_digit())
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn fretboard(
    ui: &mut Ui,
    desired: Vec2,
    fingering: Option<&Fingering>,
    open_notes: &[String],
) -> Response {
    let (rect, response) = ui.allocate_exact_size(desired, Sense::hover());
    draw_fretboard(ui.painter(), rect, fingering, open_notes);
    response
}

pub fn draw_fretboard(
    painter: &Painter,
    rect: Rect,
    fingering: Option<&Fingering>,
    open_notes: &[String],
) {
    let strings = fingering
        .map(|fingering| fingering.frets.len())
        .unwrap_or_else(|| open_notes.len().max(4));
    if strings == 0 {
        return;
    }
    let notes_top = 13.0;
    let notes_bottom = 14.0;
    let left = rect.left() + 15.0;
    let right = rect.right() - 5.0;
    let top = rect.top() + notes_top;
    let bottom = rect.bottom() - notes_bottom;
    let width = (right - left).max(20.0);
    let height = (bottom - top).max(30.0);
    let string_gap = width / (strings.saturating_sub(1)).max(1) as f32;
    let visible_frets = ((height / 19.0).floor() as u8).clamp(3, 5);
    let line = Stroke::new(1.0, MUTED.gamma_multiply(0.55));
    let strong = Stroke::new(2.6, CREAM);

    let Some(fingering) = fingering else {
        for string in 0..strings {
            let x = left + string as f32 * string_gap;
            painter.line_segment([Pos2::new(x, top), Pos2::new(x, bottom)], line);
        }
        for fret in 0..=visible_frets {
            let y = top + fret as f32 * height / visible_frets as f32;
            painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], line);
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "No shape",
            regular(10.0),
            MUTED,
        );
        return;
    };

    let highest = fingering.frets.iter().flatten().copied().max().unwrap_or(0);
    let lowest = fingering
        .frets
        .iter()
        .flatten()
        .copied()
        .filter(|fret| *fret > 0)
        .min()
        .unwrap_or(1);
    let first_fret = if highest <= visible_frets {
        1
    } else {
        (highest + 1 - visible_frets).min(lowest).max(1)
    };
    let fret_gap = height / visible_frets as f32;

    for string in 0..strings {
        let x = left + string as f32 * string_gap;
        painter.line_segment([Pos2::new(x, top), Pos2::new(x, bottom)], line);
    }
    for fret in 0..=visible_frets {
        let y = top + fret as f32 * fret_gap;
        if fret == 0 && first_fret == 1 {
            painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], strong);
        } else {
            painter.line_segment([Pos2::new(left, y), Pos2::new(right, y)], line);
        }
    }
    if first_fret > 1 {
        painter.text(
            Pos2::new(left - 3.0, top + fret_gap * 0.5),
            Align2::RIGHT_CENTER,
            format!("{first_fret}fr"),
            regular(8.5),
            MUTED,
        );
    }

    let dot_radius = (string_gap * 0.30).clamp(3.0, 7.5);
    for (string, fret) in fingering.frets.iter().enumerate() {
        if string >= strings {
            break;
        }
        let x = left + string as f32 * string_gap;
        match fret {
            None => {
                let marker = 2.6;
                painter.line_segment(
                    [
                        Pos2::new(x - marker, top - 8.0 - marker),
                        Pos2::new(x + marker, top - 8.0 + marker),
                    ],
                    Stroke::new(1.2, MUTED),
                );
                painter.line_segment(
                    [
                        Pos2::new(x + marker, top - 8.0 - marker),
                        Pos2::new(x - marker, top - 8.0 + marker),
                    ],
                    Stroke::new(1.2, MUTED),
                );
            }
            Some(0) => {
                painter.circle_stroke(Pos2::new(x, top - 8.0), 2.8, Stroke::new(1.2, CREAM_DIM));
            }
            Some(fret) if *fret >= first_fret && *fret < first_fret + visible_frets => {
                let y = top + (*fret - first_fret) as f32 * fret_gap + fret_gap * 0.5;
                painter.circle_filled(Pos2::new(x, y), dot_radius, CREAM);
                if dot_radius >= 5.2 {
                    painter.text(
                        Pos2::new(x, y),
                        Align2::CENTER_CENTER,
                        fret.to_string(),
                        semibold(8.5),
                        NAVY,
                    );
                }
            }
            _ => {}
        }
    }

    for (string, note) in open_notes.iter().enumerate().take(strings) {
        let x = left + string as f32 * string_gap;
        painter.text(
            Pos2::new(x, bottom + 9.0),
            Align2::CENTER_CENTER,
            note,
            regular(9.0),
            MUTED,
        );
    }
}

// ---------------------------------------------------------------------------
// Misc
// ---------------------------------------------------------------------------

/// A generated cover: a faint fret grid and the title's initial.
pub fn paint_cover(painter: &Painter, rect: Rect, title: &str) {
    let hash = title.bytes().fold(0u32, |acc, byte| {
        acc.wrapping_mul(31).wrapping_add(byte as u32)
    });
    let tint = match hash % 3 {
        0 => SURFACE_2,
        1 => Color32::from_rgb(0x22, 0x3A, 0x52),
        _ => Color32::from_rgb(0x28, 0x3D, 0x4E),
    };
    painter.rect_filled(rect, CornerRadius::same(13), tint);
    let grid = rect.shrink(rect.width() * 0.24);
    for index in 1..3 {
        let x = grid.left() + grid.width() * index as f32 / 3.0;
        let y = grid.top() + grid.height() * index as f32 / 3.0;
        painter.line_segment(
            [Pos2::new(x, grid.top()), Pos2::new(x, grid.bottom())],
            Stroke::new(1.0, CREAM.gamma_multiply(0.22)),
        );
        painter.line_segment(
            [Pos2::new(grid.left(), y), Pos2::new(grid.right(), y)],
            Stroke::new(1.0, CREAM.gamma_multiply(0.22)),
        );
    }
    let initial = title
        .chars()
        .next()
        .map(|character| character.to_uppercase().to_string())
        .unwrap_or_else(|| "?".to_string());
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        initial,
        light(rect.width() * 0.46),
        CREAM,
    );
}

pub fn text_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 48.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(12), SURFACE_2);
    painter.rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, LINE),
        StrokeKind::Inside,
    );
    let response = ui.put(
        rect.shrink2(Vec2::new(14.0, 4.0)),
        TextEdit::singleline(text)
            .hint_text(RichText::new(hint).color(MUTED).font(regular(14.0)))
            .font(regular(14.5))
            .text_color(INK)
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .margin(Vec2::ZERO),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(12),
            Stroke::new(1.2, CREAM.gamma_multiply(0.7)),
            StrokeKind::Inside,
        );
    }
    response
}

/// The full-width song search field: a soft pill recessed into the page with
/// the magnifier on the left. The fill lifts under the pointer and the cream
/// edge eases in on focus, so the field answers before a key is pressed.
/// The home search pill. Its upload action sits inside the pill on the right,
/// so the file picker stays one tap without a separate button row. Returns the
/// text response and the upload response.
pub fn search_field(ui: &mut Ui, text: &mut String, width: f32) -> (Response, Response) {
    search_field_with_id(
        ui,
        text,
        width,
        "song_search_text",
        "Song, artist or YouTube link",
    )
}

/// The same search pill with its own persistent id and hint, so the Stems home
/// keeps its own focus and text separate from the Chords home.
pub fn search_field_with_id(
    ui: &mut Ui,
    text: &mut String,
    width: f32,
    text_id: &str,
    hint: &str,
) -> (Response, Response) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 56.0), Sense::hover());
    let radius = CornerRadius::same(26);
    let id = ui.scope_id().with("search_field");
    let upload_size = 44.0;
    let upload_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 6.0 - upload_size * 0.5, rect.center().y),
        Vec2::splat(upload_size),
    );
    let hover = ui.ctx().animate_bool_with_time(
        id.with("hover"),
        ui.rect_contains_pointer(rect) && !ui.rect_contains_pointer(upload_rect),
        0.16,
    );
    let painter = ui.painter().clone();
    painter.rect_filled(rect, radius, blend(SURFACE, SURFACE_2, hover * 0.6));
    painter.rect_stroke(rect, radius, Stroke::new(1.0, LINE), StrokeKind::Inside);
    draw_icon(
        &painter,
        Icon::Search,
        Rect::from_center_size(
            Pos2::new(rect.left() + 25.0, rect.center().y),
            Vec2::splat(20.0),
        ),
        blend(MUTED, CREAM_DIM, hover),
    );
    // A fixed-height inner rect with centre alignment keeps the typed text and
    // the magnifier on the same optical line, with or without a hint.
    let text_left = rect.left() + 46.0;
    let text_right = upload_rect.left() - 8.0;
    let inner = Rect::from_center_size(
        Pos2::new((text_left + text_right) * 0.5, rect.center().y),
        Vec2::new((text_right - text_left).max(40.0), 40.0),
    );
    let response = ui.put(
        inner,
        TextEdit::singleline(text)
            // A fixed id keeps focus, and so the soft keyboard, when the page
            // morphs from the landing lockup into search results.
            .id(ui.make_persistent_id(text_id))
            .hint_text(
                RichText::new(hint)
                    .color(MUTED.gamma_multiply(0.9))
                    .font(regular(14.0)),
            )
            .font(regular(15.0))
            .text_color(INK)
            .frame(egui::Frame::NONE)
            .align(Align2::LEFT_CENTER)
            .margin(Vec2::ZERO),
    );
    let focus = ui
        .ctx()
        .animate_bool_with_time(id.with("focus"), response.has_focus(), 0.18);
    if focus > 0.0 {
        ui.painter().rect_stroke(
            rect,
            radius,
            Stroke::new(
                1.0 + 0.3 * focus,
                blend(LINE, CREAM.gamma_multiply(0.75), focus),
            ),
            StrokeKind::Inside,
        );
    }

    // Upload action inside the pill: a cream disc that softly lifts on hover
    // and sinks on press, with the arrow shifting up a hair with the lift.
    let upload_id = id.with("upload");
    let upload = ui.interact(upload_rect, upload_id, Sense::click());
    let upload_hover =
        ui.ctx()
            .animate_bool_with_time(upload_id.with("hover"), upload.hovered(), 0.14);
    let upload_press = ui.ctx().animate_bool_with_time(
        upload_id.with("press"),
        upload.is_pointer_button_down_on(),
        0.08,
    );
    let fill = if upload_press > 0.0 {
        blend(CREAM, CREAM.gamma_multiply(0.86), upload_press)
    } else {
        blend(CREAM, CREAM.gamma_multiply(0.94), upload_hover)
    };
    painter.rect_filled(upload_rect, CornerRadius::same(22), fill);
    let glyph = 20.0 - upload_press * 1.5;
    draw_icon(
        &painter,
        Icon::Upload,
        Rect::from_center_size(
            upload_rect.center() - Vec2::new(0.0, upload_press * 1.2),
            Vec2::splat(glyph),
        ),
        NAVY,
    );
    let upload = upload.on_hover_cursor(egui::CursorIcon::PointingHand);

    // Laying the text out inside the field leaves the cursor a few points
    // above the pill's bottom edge. Claim the rest, so the space that follows
    // the field is the space the caller asked for.
    ui.add_space((rect.bottom() - ui.cursor().top()).max(0.0));
    (response, upload)
}

/// `m:ss`
pub fn format_time(seconds: f32) -> String {
    let total = seconds.max(0.0) as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

pub fn min_chip_width() -> f32 {
    44.0
}
