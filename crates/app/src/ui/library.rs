#[cfg(not(target_os = "android"))]
use std::path::PathBuf;

use chordai_core::library::LibraryEntry;
use chordai_core::source::YoutubeResult;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::app::{ChordaiApp, Screen};
use crate::ui::theme;

pub fn show(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    app.scan_inbox_if_due();
    app.search.poll(&app.song_query, ui.ctx());
    if app.search.is_active() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }

    let entries: Vec<LibraryEntry> = app
        .library
        .as_ref()
        .map(|library| library.entries().to_vec())
        .unwrap_or_default();

    landing(app, ui, &entries);

    if app.history_open {
        history_modal(app, ui, &entries);
    }
    if app.link_open {
        link_modal(app, ui);
    }
    import_modal(app, ui);
}

/// Seconds the landing page takes to bring its pieces in.
const HOME_INTRO: f32 = 0.72;

/// The landing page. One layout serves both the idle page and the search
/// results: typing eases the lockup and the actions away, slides the search
/// pill up to the top and lets the results rise into the space. The pill is
/// never rebuilt elsewhere, so focus (and the soft keyboard) stay put while
/// the first letter is typed.
fn landing(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    const MARK: f32 = 78.0;
    // Mark, wordmark and tagline, measured so the block centres exactly.
    const BRAND: f32 = MARK + 16.0 + 40.0 + 6.0 + 18.0;
    const FIELD: f32 = 56.0;
    // Gap under the pill, upload, gap, chips, gap, footnote.
    const BELOW: f32 = 10.0 + 58.0 + 10.0 + 46.0 + 16.0 + 16.0;

    let t = crate::ui::search_morph(ui, !app.song_query.trim().is_empty());
    // `home` is what is left of the landing page. Everything except the search
    // field rides on this one number, so the page moves as a single object.
    let home = 1.0 - t;
    let intro = home_intro(ui);
    // The whole block rises the last few points as it fades in.
    let rise = (1.0 - ease_out(intro)) * 14.0 * home;

    let block = (BRAND + 26.0 + BELOW) * home + FIELD;
    // `available_height` here reflects the shrink-wrapped wrapper row, not the
    // page, so measure the space left inside the central panel instead.
    let available = (ui.clip_rect().bottom() - ui.cursor().top()).max(0.0);
    let centre = if available > block + 16.0 {
        (available - block) * 0.5
    } else {
        8.0
    };
    // Centred on the page until search begins, then a short, fixed inset.
    let top = centre * home + 12.0 * t + rise;

    ui.vertical_centered(|ui| {
        // All vertical gaps are explicit below, so the height estimate used to
        // centre the block matches the layout.
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(top);

        // The lockup shrinks into the top of the page and fades as the results
        // come forward, instead of vanishing between two layouts.
        ui.scope(|ui| {
            ui.multiply_opacity(home * stage(intro, 0.0));
            let (rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), BRAND * home),
                Sense::hover(),
            );
            if home > 0.02 {
                // The mark settles the last few per cent as it lands.
                let mark = MARK * home * (0.92 + 0.08 * stage(intro, 0.0));
                let center = Pos2::new(rect.center().x, rect.top() + mark * 0.5);
                // A warm halo behind the lockup gives the page depth without a
                // single hard edge.
                paint_glow(ui, center, mark * 2.6, home * 0.9);
                theme::draw_mark(
                    ui.painter(),
                    Rect::from_center_size(center, Vec2::splat(mark)),
                    theme::CREAM,
                );
                ui.painter().text(
                    Pos2::new(rect.center().x, rect.top() + (MARK + 16.0 + 20.0) * home),
                    Align2::CENTER_CENTER,
                    "Chording",
                    theme::semibold(32.0 * home),
                    theme::CREAM,
                );
                ui.painter().text(
                    Pos2::new(
                        rect.center().x,
                        rect.top() + (MARK + 16.0 + 40.0 + 6.0 + 9.0) * home,
                    ),
                    Align2::CENTER_CENTER,
                    "Upload a song. See its chords.",
                    theme::regular(13.5 * home),
                    theme::MUTED,
                );
            }
        });

        ui.add_space(26.0 * home);
        // The pill is drawn in every state and keeps its own id, which is what
        // keeps focus and the soft keyboard alive through the morph.
        theme::search_field(ui, &mut app.song_query, ui.available_width());

        ui.add_space(10.0 * home);
        ui.scope(|ui| {
            ui.multiply_opacity(home * stage(intro, 0.18));
            if upload_button(ui, ui.available_width(), home).clicked() {
                pick_file(app);
            }
        });

        ui.add_space(10.0 * home);
        ui.scope(|ui| {
            ui.multiply_opacity(home * stage(intro, 0.26));
            let gap = 10.0 * home;
            let width = (ui.available_width() - gap) * 0.5;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if home_chip(
                    ui,
                    theme::Icon::History,
                    "History",
                    width,
                    home,
                    !entries.is_empty(),
                )
                .clicked()
                {
                    app.history_open = true;
                }
                if home_chip(ui, theme::Icon::Plus, "Add a link", width, home, true).clicked() {
                    app.link_open = true;
                }
            });
        });

        ui.add_space(16.0 * home);
        ui.scope(|ui| {
            ui.multiply_opacity(home * stage(intro, 0.34));
            if home > 0.03 {
                ui.label(
                    RichText::new("MP3, WAV, M4A or a link")
                        .font(theme::regular(11.5 * home))
                        .color(theme::MUTED.gamma_multiply(0.8)),
                );
            }
        });

        // Once the page has made room, the results rise into it.
        if t > 0.001 {
            ui.add_space(18.0 * t);
            ui.scope(|ui| {
                ui.multiply_opacity(t);
                search_results(app, ui, entries);
            });
        }
    });

    // The build number lives quietly at the foot of the page now that the
    // Settings tab is gone.
    if home > 0.02 {
        let page = ui.clip_rect();
        ui.painter().text(
            Pos2::new(page.center().x, page.bottom() - 6.0),
            Align2::CENTER_BOTTOM,
            concat!("Chording ", env!("CARGO_PKG_VERSION")),
            theme::regular(10.5),
            theme::MUTED.gamma_multiply(0.5 * home),
        );
    }
}

/// Normalised entrance progress, restarted each time the page is opened. With
/// animations turned off the page is simply shown settled.
fn home_intro(ui: &egui::Ui) -> f32 {
    if ui.style().animation_time <= 0.0 {
        return 1.0;
    }
    let now = ui.input(|input| input.time);
    let start = ui
        .ctx()
        .data_mut(|data| *data.get_temp_mut_or_insert_with(egui::Id::unique("home_intro"), || now));
    let elapsed = (now - start) as f32;
    if elapsed < HOME_INTRO {
        ui.ctx().request_repaint();
    }
    (elapsed / HOME_INTRO).clamp(0.0, 1.0)
}

/// Forget the entrance so the next visit to the page plays it again.
pub(crate) fn reset_intro(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove_temp::<f64>(egui::Id::unique("home_intro")));
}

/// One piece's share of the entrance: waits for `delay`, then eases in.
fn stage(intro: f32, delay: f32) -> f32 {
    ease_out(((intro - delay) / 0.5).clamp(0.0, 1.0))
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// A soft warm halo, built from a few translucent circles so it has no edge.
fn paint_glow(ui: &egui::Ui, center: Pos2, radius: f32, strength: f32) {
    let painter = ui.painter();
    const STEPS: usize = 16;
    for step in (1..=STEPS).rev() {
        let t = step as f32 / STEPS as f32;
        let alpha = (strength * 3.0 * (1.0 - t) * (1.0 - t)).round() as u8;
        if alpha == 0 {
            continue;
        }
        painter.circle_filled(
            center,
            radius * t,
            Color32::from_rgba_unmultiplied(0xF5, 0xEC, 0xCB, alpha),
        );
    }
}

/// Results for the home search box: songs already on this device first, then
/// live YouTube matches. The whole list is bounded by the page, so the search
/// field and actions never scroll away.
fn search_results(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    let query = app.song_query.trim().to_lowercase();
    let local: Vec<LibraryEntry> = entries
        .iter()
        .rev()
        .filter(|entry| {
            entry.title.to_lowercase().contains(&query)
                || source_label(&entry.origin).to_lowercase().contains(&query)
        })
        .cloned()
        .collect();
    // Cloned once per frame: twelve small rows, and it lets the list be drawn
    // while the app mutates itself underneath.
    let videos = app.search.results.clone();
    let error = app.search.error.clone();
    let answered = !app.search.answered().is_empty();
    let active = app.search.is_active();

    let height = (ui.clip_rect().bottom() - ui.cursor().top() - 8.0).max(96.0);
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        Vec2::new(width, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            egui::ScrollArea::vertical()
                .id_salt("song_search")
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.set_width(width);
                    if !local.is_empty() {
                        section_label(ui, "On this device");
                        for entry in &local {
                            song_row(app, ui, entry);
                            ui.add_space(6.0);
                        }
                        ui.add_space(6.0);
                    }
                    if let Some(err) = &error {
                        theme::caption(ui, err);
                        return;
                    }
                    if videos.is_empty() {
                        let text = if active {
                            "Searching YouTube…"
                        } else if answered {
                            "No videos found."
                        } else {
                            "Type to search YouTube."
                        };
                        theme::caption(ui, text);
                        return;
                    }
                    section_label(
                        ui,
                        if app.search.is_searching() {
                            "YouTube · searching"
                        } else {
                            "YouTube"
                        },
                    );
                    for video in &videos {
                        let thumbnail = app.search.thumbnail(&video.video_id);
                        video_row(app, ui, video, thumbnail);
                        ui.add_space(6.0);
                    }
                });
        },
    );
}

/// Centre-crop a still to the square tile, whatever its aspect ratio.
fn square_uv(size: Vec2) -> Rect {
    if size.x > size.y {
        let half = 0.5 * size.y / size.x;
        Rect::from_min_max(Pos2::new(0.5 - half, 0.0), Pos2::new(0.5 + half, 1.0))
    } else if size.y > size.x {
        let half = 0.5 * size.x / size.y;
        Rect::from_min_max(Pos2::new(0.0, 0.5 - half), Pos2::new(1.0, 0.5 + half))
    } else {
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
    }
}

fn section_label(ui: &mut egui::Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(
        RichText::new(text.to_uppercase())
            .font(theme::medium(10.5))
            .color(theme::MUTED.gamma_multiply(0.85)),
    );
    ui.add_space(6.0);
}

/// A YouTube match: tap to download it into the library, where it is analysed
/// like a local file. The row stays honest while its download runs.
fn video_row(
    app: &mut ChordaiApp,
    ui: &mut egui::Ui,
    video: &YoutubeResult,
    thumbnail: Option<egui::TextureHandle>,
) {
    let width = ui.available_width();
    let height = 68.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let importing = app
        .import
        .as_ref()
        .is_some_and(|flow| flow.video_id == video.video_id);
    let busy = app.import.is_some();
    let clickable = !busy;

    ui.painter().rect_filled(
        rect,
        CornerRadius::same(16),
        if clickable && response.hovered() {
            theme::SURFACE_2
        } else {
            theme::SURFACE
        },
    );

    let art = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 22.0),
        Vec2::splat(44.0),
    );
    match &thumbnail {
        Some(texture) => {
            let uv = square_uv(texture.size_vec2());
            ui.put(
                art,
                egui::Image::new((texture.id(), art.size()))
                    .uv(uv)
                    .corner_radius(CornerRadius::same(12)),
            );
            if importing {
                ui.painter().rect_filled(
                    art,
                    CornerRadius::same(12),
                    theme::BG_DEEP.gamma_multiply(0.6),
                );
            }
        }
        None => {
            let painter = ui.painter();
            painter.rect_filled(art, CornerRadius::same(12), theme::SURFACE_3);
            theme::draw_icon(
                painter,
                theme::Icon::Play,
                Rect::from_center_size(art.center(), Vec2::splat(18.0)),
                if importing {
                    theme::MUTED
                } else {
                    theme::CREAM
                },
            );
        }
    }
    let painter = ui.painter();

    let text_left = art.right() + 12.0;
    let icon_center = Pos2::new(rect.right() - 22.0, rect.center().y);
    let text_right = icon_center.x - 18.0;
    let title = elide(
        ui,
        &video.title,
        theme::medium(14.5),
        (text_right - text_left).max(40.0),
    );
    painter.text(
        Pos2::new(text_left, rect.top() + 24.0),
        Align2::LEFT_CENTER,
        title,
        theme::medium(14.5),
        theme::INK,
    );
    let detail = if importing {
        "Downloading…".to_string()
    } else {
        match &video.duration {
            Some(duration) => format!("{} · {duration}", video.author),
            None => video.author.clone(),
        }
    };
    let detail = elide(
        ui,
        &detail,
        theme::regular(11.5),
        (text_right - text_left).max(40.0),
    );
    painter.text(
        Pos2::new(text_left, rect.top() + 44.0),
        Align2::LEFT_CENTER,
        detail,
        theme::regular(11.5),
        if importing {
            theme::CREAM_DIM
        } else {
            theme::MUTED
        },
    );

    theme::draw_icon(
        ui.painter(),
        if importing {
            theme::Icon::Waveform
        } else {
            theme::Icon::Download
        },
        Rect::from_center_size(icon_center, Vec2::splat(19.0)),
        if clickable && response.hovered() {
            theme::CREAM
        } else {
            theme::MUTED.gamma_multiply(0.9)
        },
    );

    if clickable && response.clicked() {
        import_video(app, video);
        // The overlay takes the centre of the screen, so the keyboard gives
        // way now that typing is done.
        ui.ctx().memory_mut(|memory| memory.stop_text_input());
    }
}

/// The bright control on the page. The icon and label are centred together so
/// the button reads as one object instead of a card with a label stuck to it,
/// and the fill eases down as the pointer arrives.
fn upload_button(ui: &mut egui::Ui, width: f32, scale: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 58.0 * scale), Sense::click());
    if scale < 0.03 {
        return response;
    }
    let hover = ui.ctx().animate_bool_with_time(
        ui.scope_id().with("upload_hover"),
        response.hovered(),
        0.16,
    );
    let fill = if response.is_pointer_button_down_on() {
        theme::CREAM.gamma_multiply(0.86)
    } else {
        theme::blend(theme::CREAM, theme::CREAM.gamma_multiply(0.93), hover)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((18.0 * scale) as u8), fill);
    let galley = painter.layout_no_wrap(
        "Upload a song".to_owned(),
        theme::semibold(15.5 * scale),
        theme::NAVY,
    );
    let glyph = 20.0 * scale;
    let gap = 9.0 * scale;
    let total = glyph + gap + galley.size().x;
    let left = rect.center().x - total * 0.5;
    theme::draw_icon(
        painter,
        theme::Icon::Upload,
        Rect::from_center_size(
            Pos2::new(left + glyph * 0.5, rect.center().y),
            Vec2::splat(glyph),
        ),
        theme::NAVY,
    );
    painter.galley(
        Pos2::new(left + glyph + gap, rect.center().y - galley.size().y * 0.5),
        galley,
        theme::NAVY,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A quiet companion to Upload: outline only, icon and label centred together,
/// lifting on hover and dimmed to a whisper when there is nothing behind it.
fn home_chip(
    ui: &mut egui::Ui,
    icon: theme::Icon,
    label: &str,
    width: f32,
    scale: f32,
    enabled: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 46.0 * scale), Sense::click());
    if scale < 0.03 {
        return response;
    }
    let hover = ui.ctx().animate_bool_with_time(
        ui.scope_id().with(("home_chip", label)),
        enabled && response.hovered(),
        0.16,
    );
    let ink = if enabled {
        theme::blend(theme::CREAM_DIM, theme::CREAM, hover)
    } else {
        theme::MUTED.gamma_multiply(0.4)
    };
    let fill = if enabled && response.is_pointer_button_down_on() {
        theme::SURFACE_2
    } else {
        theme::blend(theme::BG_DEEP, theme::SURFACE_2, hover)
    };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same((15.0 * scale) as u8), fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same((15.0 * scale) as u8),
        Stroke::new(
            1.0,
            theme::blend(theme::LINE.gamma_multiply(0.7), theme::LINE, hover),
        ),
        StrokeKind::Inside,
    );
    let galley = painter.layout_no_wrap(label.to_owned(), theme::medium(13.5 * scale), ink);
    let glyph = 17.0 * scale;
    let gap = 8.0 * scale;
    let total = glyph + gap + galley.size().x;
    let left = rect.center().x - total * 0.5;
    theme::draw_icon(
        painter,
        icon,
        Rect::from_center_size(
            Pos2::new(left + glyph * 0.5, rect.center().y),
            Vec2::splat(glyph),
        ),
        ink,
    );
    painter.galley(
        Pos2::new(left + glyph + gap, rect.center().y - galley.size().y * 0.5),
        galley,
        ink,
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

fn overlay_frame() -> egui::Frame {
    egui::Frame::default()
        .fill(theme::BG_DEEP)
        .corner_radius(CornerRadius::same(22))
        .inner_margin(egui::Margin::same(16))
        .stroke(Stroke::new(1.0, theme::LINE))
}

/// The song list, opened from History. The home page itself never shows it.
fn history_modal(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 56.0).min(430.0);
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("song_history"))
        .frame(overlay_frame())
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("History")
                        .font(theme::semibold(19.0))
                        .color(theme::CREAM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, theme::Icon::Close, theme::MUTED).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            if entries.is_empty() {
                theme::caption(ui, "No songs yet.");
                return;
            }
            let height = (screen.height() * 0.56).min(520.0);
            egui::ScrollArea::vertical()
                .id_salt("history_list")
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_width(width);
                    for entry in entries.iter().rev() {
                        song_row(app, ui, entry);
                        ui.add_space(6.0);
                    }
                });
        });
    if close || modal.should_close() {
        app.history_open = false;
    }
}

/// Adding a track by URL lives behind the small link action, so the file
/// picker stays a single tap on Upload.
fn link_modal(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 56.0).min(380.0);
    let busy = app.is_busy();
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("add_link"))
        .frame(overlay_frame())
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Add from a link")
                        .font(theme::semibold(19.0))
                        .color(theme::CREAM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button(ui, theme::Icon::Close, theme::MUTED).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(8.0);
            theme::caption(
                ui,
                "Paste a direct audio link and it downloads to your library.",
            );
            ui.add_space(12.0);
            let gap = 8.0;
            let input_width = (width - 64.0 - gap).max(120.0);
            let submitted = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    let field = theme::text_field(ui, &mut app.url_input, "https://…", input_width);
                    let enter =
                        field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    let fill = if busy { theme::SURFACE_2 } else { theme::CREAM };
                    let color = if busy { theme::MUTED } else { theme::NAVY };
                    let response = ui.add_sized(
                        Vec2::new(64.0, 48.0),
                        egui::Button::new(
                            RichText::new("Add")
                                .font(theme::semibold(14.0))
                                .color(color),
                        )
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(14)),
                    );
                    (response.clicked() || enter) && !busy
                })
                .inner;
            if submitted {
                add_url(app);
                close = true;
            }
        });
    if close || modal.should_close() {
        app.link_open = false;
    }
}

/// The import overlay: the fetch and the analysis it triggers are one job to
/// the user, so one card and one continuous bar cover both, floating above
/// the search results instead of taking the page over.
fn import_modal(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let Some(flow) = app.import.as_ref() else {
        return;
    };
    let screen = ui.ctx().content_rect();
    let width = (screen.width() - 56.0).min(400.0);
    let phase = flow.phase;
    let failed = phase == crate::app::ImportPhase::Failed;
    let progress = flow.progress();
    let title = flow.title.clone();
    let video_id = flow.video_id.clone();
    let received = flow.received;
    let total = flow.total.filter(|total| *total > 0);
    let error = flow.error.clone().unwrap_or_default();
    let thumbnail = app.search.thumbnail(&video_id);
    let mut close = false;

    let modal = egui::Modal::new(egui::Id::unique("import_progress"))
        .frame(overlay_frame())
        .backdrop_color(Color32::from_black_alpha(140))
        .show(ui.ctx(), |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                let (art, _) = ui.allocate_exact_size(Vec2::splat(56.0), Sense::hover());
                match &thumbnail {
                    Some(texture) => {
                        let uv = square_uv(texture.size_vec2());
                        ui.put(
                            art,
                            egui::Image::new((texture.id(), art.size()))
                                .uv(uv)
                                .corner_radius(CornerRadius::same(14)),
                        );
                    }
                    None => theme::paint_cover(ui.painter(), art, &title),
                }
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    ui.set_max_width((width - 56.0 - 12.0).max(80.0));
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(&title)
                                .font(theme::semibold(15.0))
                                .color(theme::INK),
                        )
                        .truncate(),
                    );
                    let (status, tint) = match phase {
                        crate::app::ImportPhase::Downloading => {
                            ("Downloading from YouTube", theme::MUTED)
                        }
                        crate::app::ImportPhase::Analysing => {
                            ("Analysing on this device", theme::MUTED)
                        }
                        crate::app::ImportPhase::Failed => ("Import failed", theme::DANGER),
                    };
                    ui.label(RichText::new(status).font(theme::regular(12.0)).color(tint));
                });
            });
            ui.add_space(18.0);

            if failed {
                ui.label(
                    RichText::new(&error)
                        .font(theme::regular(12.5))
                        .color(theme::MUTED),
                );
                ui.add_space(14.0);
                if theme::primary_button(ui, "Close", ui.available_width()).clicked() {
                    close = true;
                }
                return;
            }

            // The bar is one measure across both phases, so it never resets
            // when the fetch hands over to the analysis.
            let duration = if ui.style().animation_time > 0.0 {
                0.26
            } else {
                0.0
            };
            let value = ui.ctx().animate_value_with_time(
                egui::Id::unique("import_progress_bar"),
                progress,
                duration,
            );
            import_bar(ui, ui.available_width(), value);
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let detail = match (phase, total) {
                    (crate::app::ImportPhase::Downloading, Some(total)) => {
                        format!("{} of {} downloaded", megabytes(received), megabytes(total))
                    }
                    (crate::app::ImportPhase::Downloading, None) => {
                        "Preparing the download…".to_string()
                    }
                    _ => "Finding the chords…".to_string(),
                };
                ui.label(
                    RichText::new(detail)
                        .font(theme::regular(12.0))
                        .color(theme::MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let step = if phase == crate::app::ImportPhase::Downloading {
                        "1 of 2"
                    } else {
                        "2 of 2"
                    };
                    ui.label(
                        RichText::new(step)
                            .font(theme::medium(11.5))
                            .color(theme::MUTED.gamma_multiply(0.9)),
                    );
                });
            });
            // The bar creeps through the analysis and eases between download
            // updates, so this card owns its own frames.
            ui.ctx().request_repaint();
        });

    // A running import holds the overlay; a failure lets it be dismissed.
    if close || (failed && modal.should_close()) {
        app.import = None;
    }
}

/// One bar for the whole import, with a soft cap at the leading edge so the
/// fill reads as motion rather than a number.
fn import_bar(ui: &mut egui::Ui, width: f32, value: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), Sense::hover());
    let radius = CornerRadius::same(4);
    let painter = ui.painter();
    painter.rect_filled(rect, radius, theme::SURFACE_3);
    let filled = rect.width() * value.clamp(0.0, 1.0);
    if filled <= 0.5 {
        return;
    }
    let fill = Rect::from_min_size(rect.min, Vec2::new(filled, rect.height()));
    painter.rect_filled(fill, radius, theme::CREAM);
    let head = Pos2::new(fill.right() - 1.0, rect.center().y);
    painter.circle_filled(head, 8.0, theme::CREAM.gamma_multiply(0.14));
    painter.circle_filled(head, 4.0, theme::CREAM);
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

fn song_row(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry) {
    let width = ui.available_width();
    let height = 72.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let trash_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 24.0, rect.center().y),
        Vec2::splat(40.0),
    );
    let open_rect = Rect::from_min_max(rect.min, Pos2::new(trash_rect.left() - 4.0, rect.max.y));
    let id = ui.scope_id().with(("song", &entry.id));
    let open = ui.interact(open_rect, id.with("open"), Sense::click());
    let trash = ui.interact(trash_rect, id.with("trash"), Sense::click());

    let selected = app.selected_id.as_deref() == Some(entry.id.as_str());
    let painter = ui.painter();
    let fill = if selected || open.hovered() {
        theme::SURFACE_2
    } else {
        theme::SURFACE
    };
    painter.rect_filled(rect, CornerRadius::same(16), fill);
    if selected {
        painter.rect_stroke(
            rect,
            CornerRadius::same(16),
            Stroke::new(1.0, theme::CREAM.gamma_multiply(0.45)),
            StrokeKind::Inside,
        );
    }

    let cover_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 10.0, rect.center().y - 24.0),
        Vec2::splat(48.0),
    );
    theme::paint_cover(painter, cover_rect, &entry.title);

    let text_left = cover_rect.right() + 12.0;
    let text_right = trash_rect.left() - 6.0;
    let title = elide(
        ui,
        &entry.title,
        theme::medium(15.0),
        (text_right - text_left).max(40.0),
    );
    painter.text(
        Pos2::new(text_left, rect.top() + 22.0),
        Align2::LEFT_CENTER,
        title,
        theme::medium(15.0),
        theme::INK,
    );
    let state = if entry.analysis_file.is_some() {
        "Analysed"
    } else {
        "Not analysed"
    };
    painter.text(
        Pos2::new(text_left, rect.top() + 43.0),
        Align2::LEFT_CENTER,
        format!("{} · {state}", source_label(&entry.origin)),
        theme::regular(11.5),
        theme::MUTED,
    );

    let chevron = Rect::from_center_size(
        Pos2::new(trash_rect.left() - 12.0, rect.center().y),
        Vec2::splat(18.0),
    );
    theme::draw_icon(
        painter,
        theme::Icon::ChevronRight,
        chevron,
        theme::MUTED.gamma_multiply(0.8),
    );
    if trash.hovered() {
        painter.rect_filled(trash_rect, CornerRadius::same(12), theme::SURFACE_3);
    }
    theme::draw_icon(
        ui.painter(),
        theme::Icon::Trash,
        Rect::from_center_size(trash_rect.center(), Vec2::splat(21.0)),
        if trash.hovered() {
            theme::DANGER
        } else {
            theme::MUTED
        },
    );

    if open.clicked() {
        app.select_entry(&entry.id);
        app.screen = Screen::Analysis;
        app.history_open = false;
        app.link_open = false;
    }
    if trash.clicked() {
        app.confirm_delete = if app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
            None
        } else {
            Some(entry.id.clone())
        };
    }

    if app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
        ui.add_space(4.0);
        delete_confirm(app, ui, entry);
        ui.add_space(4.0);
    }
}

fn delete_confirm(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry) {
    theme::inset(ui, |ui| {
        ui.label(
            RichText::new(format!("Delete “{}”?", entry.title))
                .font(theme::medium(14.0))
                .color(theme::INK),
        );
        ui.add_space(2.0);
        theme::caption(ui, "The audio and its analysis will be removed.");
        ui.add_space(10.0);
        let width = (ui.available_width() - 10.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if theme::secondary_button(ui, "Keep", width).clicked() {
                app.confirm_delete = None;
            }
            let delete = ui.add_sized(
                Vec2::new(width, 46.0),
                egui::Button::new(
                    RichText::new("Delete")
                        .font(theme::semibold(14.5))
                        .color(theme::INK),
                )
                .fill(theme::DANGER)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(14)),
            );
            if delete.clicked() {
                app.delete_entry(&entry.id);
            }
        });
    });
}

fn elide(ui: &egui::Ui, text: &str, font: egui::FontId, width: f32) -> String {
    if ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), theme::INK)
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
        candidate.push('…');
        if ui
            .painter()
            .layout_no_wrap(candidate, font.clone(), theme::INK)
            .size()
            .x
            > width
        {
            break;
        }
        result.push(character);
    }
    format!("{}…", result.trim_end())
}

fn source_label(origin: &str) -> String {
    match origin {
        "local" => "From this device".to_string(),
        "inbox" => "Imported".to_string(),
        other => other.to_string(),
    }
}

fn add_url(app: &mut ChordaiApp) {
    let url = app.url_input.trim().to_string();
    if url.is_empty() {
        app.set_status("Paste a link first.");
        return;
    }
    if app.library.is_none() {
        app.set_status("Library is not available.");
        return;
    }

    let inbox = app.inbox();
    if let Err(err) = std::fs::create_dir_all(&inbox) {
        app.set_status(format!("Could not create inbox: {err}"));
        return;
    }
    let destination = inbox.join(file_name_for_url(&url));
    app.set_status("Downloading…");
    app.start_download(url, destination, inbox);
}

/// Download a YouTube match into the inbox under its own title. The inbox
/// scanner turns it into a library entry and opens it for analysis.
fn import_video(app: &mut ChordaiApp, video: &YoutubeResult) {
    if app.import.is_some() {
        return;
    }
    if app.library.is_none() {
        app.set_status("Library is not available.");
        return;
    }
    let inbox = app.inbox();
    if let Err(err) = std::fs::create_dir_all(&inbox) {
        app.set_status(format!("Could not create inbox: {err}"));
        return;
    }
    app.import = Some(crate::app::ImportFlow {
        video_id: video.video_id.clone(),
        title: video.title.clone(),
        received: 0,
        total: None,
        phase: crate::app::ImportPhase::Downloading,
        phase_at: std::time::Instant::now(),
        error: None,
    });
    app.set_status(format!("Downloading “{}”…", video.title));
    // The results stay on screen behind the overlay, so the query and the page
    // are left exactly as they are and the work runs above them.
    app.start_download(
        video.url(),
        inbox.join(file_name_for_title(&video.title)),
        inbox,
    );
}

/// The inbox keeps the title in the stem and a uuid for uniqueness; the library
/// scanner strips the suffix again.
fn file_name_for_title(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '-' | '_' | '.') {
                character
            } else {
                ' '
            }
        })
        .collect();
    let stem: String = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect();
    let stem = if stem.is_empty() {
        "YouTube".to_string()
    } else {
        stem.trim().to_string()
    };
    format!("{stem}__{}.mp3", uuid::Uuid::new_v4())
}

fn file_name_for_url(url: &str) -> String {
    let without_fragment = url.split(['?', '#']).next().unwrap_or(url);
    let last = without_fragment
        .rsplit('/')
        .next()
        .unwrap_or("import")
        .to_string();
    let cleaned: String = last
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        "import.mp3".to_string()
    } else if cleaned.contains('.') {
        cleaned
    } else {
        format!("{cleaned}.mp3")
    }
}

#[cfg(target_os = "android")]
fn pick_file(app: &mut ChordaiApp) {
    let Some(android_app) = app.android_app.clone() else {
        app.set_status("Android app handle is unavailable.");
        return;
    };
    match crate::android::launch_picker(&android_app, &app.inbox()) {
        Ok(()) => app.set_status("Opening the file picker…"),
        Err(err) => app.set_status(err),
    }
}

#[cfg(not(target_os = "android"))]
fn pick_file(app: &mut ChordaiApp) {
    let Some(path): Option<PathBuf> = rfd::FileDialog::new()
        .add_filter(
            "Audio",
            &["mp3", "m4a", "aac", "wav", "flac", "ogg", "opus", "webm"],
        )
        .pick_file()
    else {
        return;
    };
    let title = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Untitled".to_string());
    let result = app
        .library
        .as_mut()
        .map(|library| library.add(&title, &path, "local"));
    match result {
        Some(Ok(id)) => {
            app.set_status(format!("Imported {title}."));
            app.select_entry(&id);
            app.screen = Screen::Analysis;
        }
        Some(Err(err)) => app.set_status(format!("Import failed: {err}")),
        None => app.set_status("Library is not available."),
    }
}
