#[cfg(not(target_os = "android"))]
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use chordai_core::library::LibraryEntry;
use chordai_core::source::{UrlKind, YoutubeResult, classify_url};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use crate::app::{ChordaiApp, ImportTarget, Screen};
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

    if app.link_open {
        link_modal(app, ui);
    }
    import_modal(app, ui);
}

/// Seconds the landing page takes to bring its pieces in.
const HOME_INTRO: f32 = 0.72;

/// The landing page, Recent First: a compact headline, the search pill and
/// the newest songs in the library. Typing eases the headline and the recent
/// list away, slides the search pill up and lets the results rise into the
/// space. The pill is never rebuilt elsewhere, so focus (and the soft
/// keyboard) stay put while the first letter is typed.
fn landing(app: &mut ChordaiApp, ui: &mut egui::Ui, entries: &[LibraryEntry]) {
    const HEADLINE: f32 = 64.0;
    const ROW_HEIGHT: f32 = 72.0;
    const ROW_GAP: f32 = 8.0;

    let t = crate::ui::search_morph(ui, !app.song_query.trim().is_empty());
    // `home` is what is left of the landing page. Everything except the search
    // pill rides on this one number, so the page moves as a single object.
    let home = 1.0 - t;
    let intro = home_intro(ui);
    // The whole block rises the last few points as it fades in.
    let rise = (1.0 - ease_out(intro)) * 12.0 * home;
    let width = ui.available_width();

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(8.0 * home + 10.0 * t + rise);

        // The headline shrinks away as search results take over.
        let (head, _) = ui.allocate_exact_size(Vec2::new(width, HEADLINE * home), Sense::hover());
        if home > 0.02 {
            let opacity = home * stage(intro, 0.0);
            let painter = ui.painter().with_clip_rect(head);
            painter.text(
                Pos2::new(head.left(), head.top() + 14.0),
                Align2::LEFT_CENTER,
                "Find the chords",
                theme::semibold(29.0),
                with_alpha(theme::INK, opacity),
            );
            painter.text(
                Pos2::new(head.left(), head.top() + 44.0),
                Align2::LEFT_CENTER,
                "to any song.",
                theme::semibold(29.0),
                with_alpha(theme::INK, opacity),
            );
        }
        ui.add_space(12.0 * home);

        // The pill is drawn in every state and keeps its own id, which is what
        // keeps focus and the soft keyboard alive through the morph. The
        // upload action lives inside its right end.
        ui.scope(|ui| {
            ui.multiply_opacity(stage(intro, 0.06));
            let (_, upload) = theme::search_field(ui, &mut app.song_query, width);
            if upload.clicked() {
                pick_file(app);
            }
        });

        // Recent songs, newest first. No "Start something new" block: the
        // upload action already sits in the search pill and History holds the
        // rest of the library.
        if home > 0.001 {
            let recent: Vec<LibraryEntry> = entries.iter().rev().take(3).cloned().collect();
            let rows = if recent.is_empty() {
                48.0
            } else {
                recent.len() as f32 * (ROW_HEIGHT + ROW_GAP)
            };
            let full = 18.0 + 26.0 + rows;
            let (block, _) = ui.allocate_exact_size(Vec2::new(width, full * home), Sense::hover());
            let child = Rect::from_min_size(block.min, Vec2::new(width, full));
            ui.scope_builder(egui::UiBuilder::new().max_rect(child), |ui| {
                ui.set_clip_rect(block);
                ui.multiply_opacity(home * stage(intro, 0.12));
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(18.0);

                let (head, _) = ui.allocate_exact_size(Vec2::new(width, 26.0), Sense::hover());
                let painter = ui.painter().clone();
                painter.text(
                    Pos2::new(head.left(), head.center().y),
                    Align2::LEFT_CENTER,
                    "Recent",
                    theme::semibold(13.0),
                    theme::INK,
                );
                if !recent.is_empty() {
                    let link_galley = painter.layout_no_wrap(
                        "See all".to_owned(),
                        theme::medium(12.0),
                        theme::CREAM,
                    );
                    let link_rect = Rect::from_center_size(
                        Pos2::new(head.right() - link_galley.size().x * 0.5, head.center().y),
                        Vec2::new(link_galley.size().x + 16.0, 32.0),
                    );
                    let link = ui
                        .interact(
                            link_rect,
                            ui.make_persistent_id("home_see_all"),
                            Sense::click(),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    painter.galley(
                        Pos2::new(
                            head.right() - link_galley.size().x,
                            head.center().y - link_galley.size().y * 0.5,
                        ),
                        link_galley,
                        if link.hovered() {
                            theme::INK
                        } else {
                            theme::CREAM
                        },
                    );
                    if link.clicked() {
                        app.screen = Screen::History;
                        app.confirm_delete = None;
                    }
                }
                ui.add_space(8.0);

                if recent.is_empty() {
                    painter.text(
                        Pos2::new(head.left(), head.bottom() + 32.0),
                        Align2::LEFT_CENTER,
                        "No songs yet. Search a song or paste a link.",
                        theme::regular(12.5),
                        theme::MUTED,
                    );
                } else {
                    for entry in &recent {
                        song_row_with(app, ui, entry, false);
                        ui.add_space(ROW_GAP);
                    }
                }
            });
        }

        // Once the page has made room, the results rise into it.
        if t > 0.001 {
            ui.add_space(18.0 * t);
            ui.scope(|ui| {
                ui.multiply_opacity(t);
                search_results(app, ui, entries);
            });
        }
    });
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

fn with_alpha(color: Color32, opacity: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        color.r(),
        color.g(),
        color.b(),
        (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
    )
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
    video_row_for(app, ui, video, thumbnail, ImportTarget::Chords);
}

/// One YouTube match, used by both the Chords and Stems home pages. `target`
/// decides which list receives the downloaded song.
pub(crate) fn video_row_for(
    app: &mut ChordaiApp,
    ui: &mut egui::Ui,
    video: &YoutubeResult,
    thumbnail: Option<egui::TextureHandle>,
    target: ImportTarget,
) {
    let width = ui.available_width();
    let height = 68.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let importing = app
        .import
        .as_ref()
        .is_some_and(|flow| flow.target == target && flow.video_id == video.video_id);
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
        match target {
            ImportTarget::Chords => import_video(app, video),
            ImportTarget::Stems => import_stems_video(app, video),
        }
        // The overlay takes the centre of the screen, so the keyboard gives
        // way now that typing is done.
        ui.ctx().memory_mut(|memory| memory.stop_text_input());
    }
}

fn overlay_frame() -> egui::Frame {
    egui::Frame::default()
        .fill(theme::BG_DEEP)
        .corner_radius(CornerRadius::same(22))
        .inner_margin(egui::Margin::same(16))
        .stroke(Stroke::new(1.0, theme::LINE))
}

/// The History tab, Time Rail: songs newest first, grouped under date labels
/// along a vertical rail. The list is cloned so rows can open or delete
/// entries while it is drawn.
pub fn history_page(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    let entries: Vec<LibraryEntry> = app
        .library
        .as_ref()
        .map(|library| library.entries().to_vec())
        .unwrap_or_default();
    let width = ui.available_width();
    ui.add_space(4.0);
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, 54.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        Pos2::new(head.left(), head.top() + 10.0),
        Align2::LEFT_CENTER,
        "Your songs",
        theme::medium(11.0),
        theme::MUTED,
    );
    painter.text(
        Pos2::new(head.left(), head.top() + 34.0),
        Align2::LEFT_CENTER,
        "History",
        theme::semibold(28.0),
        theme::INK,
    );
    let count = if entries.len() == 1 {
        "1 song".to_string()
    } else {
        format!("{} songs", entries.len())
    };
    painter.text(
        Pos2::new(head.right(), head.top() + 34.0),
        Align2::RIGHT_CENTER,
        count,
        theme::regular(11.5),
        theme::MUTED,
    );
    ui.add_space(4.0);
    if entries.is_empty() {
        theme::caption(ui, "No songs yet. Upload a song from Chords.");
        return;
    }

    let rail_left = ui.cursor().min.x;
    let rail_start = ui.cursor().top();
    let mut last_day: Option<i64> = None;
    let mut first_group = true;
    for entry in entries.iter().rev() {
        let day = day_number(entry.created);
        if last_day != Some(day) {
            if !first_group {
                ui.add_space(18.0);
            }
            let (row, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
            let painter = ui.painter();
            painter.text(
                Pos2::new(rail_left + 22.0, row.center().y),
                Align2::LEFT_CENTER,
                day_label(entry.created),
                theme::semibold(12.0),
                theme::CREAM,
            );
            let dot = Pos2::new(rail_left + 5.5, row.center().y);
            painter.circle_filled(dot, 4.5, theme::BG);
            painter.circle_stroke(dot, 3.5, Stroke::new(2.0, theme::CREAM));
            ui.add_space(8.0);
            last_day = Some(day);
            first_group = false;
        }
        rail_item(app, ui, entry, rail_left);
        ui.add_space(10.0);
        if app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
            ui.horizontal(|ui| {
                ui.add_space(22.0);
                ui.vertical(|ui| {
                    ui.set_width((width - 22.0).max(80.0));
                    delete_confirm(app, ui, entry);
                });
            });
            ui.add_space(4.0);
        }
    }
    let rail_end = ui.cursor().top();
    ui.painter().line_segment(
        [
            Pos2::new(rail_left + 5.5, rail_start + 6.0),
            Pos2::new(rail_left + 5.5, rail_end - 8.0),
        ],
        Stroke::new(1.0, with_alpha(theme::MUTED, 0.24)),
    );
    ui.add_space(8.0);
    theme::caption(ui, "Songs stay here until you delete them from the row.");
}

/// One Time Rail card: cover, title, source and a state chip, with the delete
/// action at the end of the row.
fn rail_item(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry, rail_left: f32) {
    let total = ui.available_width();
    let card_width = (total - 22.0).max(120.0);
    let height = 64.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    let card = Rect::from_min_size(
        Pos2::new(outer.left() + 22.0, outer.top()),
        Vec2::new(card_width, height),
    );
    let trash_rect = Rect::from_center_size(
        Pos2::new(card.right() - 20.0, card.center().y),
        Vec2::splat(36.0),
    );
    let id = ui.scope_id().with(("rail_song", &entry.id));
    let open_rect = Rect::from_min_max(card.min, Pos2::new(trash_rect.left() - 2.0, card.max.y));
    let open = ui.interact(open_rect, id.with("open"), Sense::click());
    let trash = ui.interact(trash_rect, id.with("trash"), Sense::click());

    let selected = app.selected_id.as_deref() == Some(entry.id.as_str());
    let painter = ui.painter();
    let fill = if selected || open.hovered() {
        theme::SURFACE_2
    } else {
        theme::SURFACE
    };
    painter.rect_filled(card, CornerRadius::same(16), fill);
    painter.rect_stroke(
        card,
        CornerRadius::same(16),
        Stroke::new(1.0, with_alpha(theme::MUTED, 0.12)),
        StrokeKind::Inside,
    );
    painter.circle_filled(
        Pos2::new(rail_left + 5.5, card.top() + 24.0),
        2.5,
        theme::MUTED,
    );

    let cover = Rect::from_min_size(
        Pos2::new(card.left() + 10.0, card.center().y - 20.0),
        Vec2::splat(40.0),
    );
    theme::paint_cover(painter, cover, &entry.title);

    let analysed = entry.analysis_file.is_some();
    let (label, chip_bg, chip_fg) = if analysed {
        ("Analysed", with_alpha(theme::INK, 0.06), theme::MUTED)
    } else {
        (
            "No chords",
            with_alpha(theme::DANGER, 0.12),
            Color32::from_rgb(0xF0, 0xA6, 0x96),
        )
    };
    let chip_galley = painter.layout_no_wrap(label.to_owned(), theme::medium(10.5), chip_fg);
    let chip = Rect::from_min_size(
        Pos2::new(
            trash_rect.left() - 6.0 - chip_galley.size().x - 16.0,
            card.center().y - 11.0,
        ),
        Vec2::new(chip_galley.size().x + 16.0, 22.0),
    );
    painter.rect_filled(chip, CornerRadius::same(8), chip_bg);
    painter.galley(
        chip.center() - chip_galley.size() * 0.5,
        chip_galley,
        chip_fg,
    );

    let text_left = cover.right() + 10.0;
    let text_right = chip.left() - 8.0;
    let title = elide(
        ui,
        &entry.title,
        theme::medium(14.0),
        (text_right - text_left).max(40.0),
    );
    painter.text(
        Pos2::new(text_left, card.top() + 24.0),
        Align2::LEFT_CENTER,
        title,
        theme::medium(14.0),
        theme::INK,
    );
    let meta = elide(
        ui,
        &source_label(&entry.origin),
        theme::regular(11.5),
        (text_right - text_left).max(40.0),
    );
    painter.text(
        Pos2::new(text_left, card.top() + 43.0),
        Align2::LEFT_CENTER,
        meta,
        theme::regular(11.5),
        theme::MUTED,
    );

    if trash.hovered() {
        painter.rect_filled(trash_rect, CornerRadius::same(10), theme::SURFACE_3);
    }
    theme::draw_icon(
        ui.painter(),
        theme::Icon::Trash,
        Rect::from_center_size(trash_rect.center(), Vec2::splat(19.0)),
        if trash.hovered() {
            theme::DANGER
        } else {
            theme::MUTED
        },
    );

    if open.clicked() {
        app.select_entry(&entry.id);
        app.screen = Screen::Analysis;
        app.link_open = false;
    }
    if trash.clicked() {
        app.confirm_delete = if app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
            None
        } else {
            Some(entry.id.clone())
        };
    }
}

fn day_number(unix_secs: u64) -> i64 {
    (unix_secs / 86_400) as i64
}

fn day_label(created: u64) -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(created);
    let days = day_number(created);
    match day_number(now) - days {
        0 => "Today".to_string(),
        1 => "Yesterday".to_string(),
        _ => civil_date(days),
    }
}

/// `17 Dec 2026` from days since the Unix epoch.
fn civil_date(days: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{day} {} {year}", MONTHS[(month - 1) as usize])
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
pub(crate) fn import_modal(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    import_modal_for(app, ui, ImportTarget::Chords);
}

pub(crate) fn stems_import_modal(app: &mut ChordaiApp, ui: &mut egui::Ui) {
    import_modal_for(app, ui, ImportTarget::Stems);
}

fn import_modal_for(app: &mut ChordaiApp, ui: &mut egui::Ui, target: ImportTarget) {
    let Some(flow) = app.import.as_ref().filter(|flow| flow.target == target) else {
        return;
    };
    let stems = target == ImportTarget::Stems;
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
    let thumbnail = if stems {
        app.stems_search.thumbnail(&video_id)
    } else {
        app.search.thumbnail(&video_id)
    };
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
                        crate::app::ImportPhase::Analysing if stems => {
                            ("Adding to Stems", theme::MUTED)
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
                    _ if stems => "Adding the song to Stems…".to_string(),
                    _ => "Finding the chords…".to_string(),
                };
                ui.label(
                    RichText::new(detail)
                        .font(theme::regular(12.0))
                        .color(theme::MUTED),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let step = if stems {
                        "Stems"
                    } else if phase == crate::app::ImportPhase::Downloading {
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
    song_row_with(app, ui, entry, true);
}

fn song_row_with(app: &mut ChordaiApp, ui: &mut egui::Ui, entry: &LibraryEntry, trashable: bool) {
    let width = ui.available_width();
    let height = 72.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let trash_rect = trashable.then(|| {
        Rect::from_center_size(
            Pos2::new(rect.right() - 24.0, rect.center().y),
            Vec2::splat(40.0),
        )
    });
    let open_right = trash_rect.map_or(rect.right(), |trash| trash.left() - 4.0);
    let open_rect = Rect::from_min_max(rect.min, Pos2::new(open_right, rect.max.y));
    let id = ui.scope_id().with(("song", &entry.id));
    let open = ui.interact(open_rect, id.with("open"), Sense::click());
    let trash = trash_rect.map(|rect| ui.interact(rect, id.with("trash"), Sense::click()));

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

    let chevron_x = match trash_rect {
        Some(trash) => trash.left() - 12.0,
        None => rect.right() - 20.0,
    };
    let text_left = cover_rect.right() + 12.0;
    let text_right = chevron_x - 16.0;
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

    let chevron = Rect::from_center_size(Pos2::new(chevron_x, rect.center().y), Vec2::splat(18.0));
    theme::draw_icon(
        painter,
        theme::Icon::ChevronRight,
        chevron,
        theme::MUTED.gamma_multiply(0.8),
    );
    if let (Some(trash_rect), Some(trash)) = (trash_rect, trash.as_ref()) {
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
    }

    if open.clicked() {
        app.select_entry(&entry.id);
        app.screen = Screen::Analysis;
        app.link_open = false;
    }
    if trash.is_some_and(|trash| trash.clicked()) {
        app.confirm_delete = if app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
            None
        } else {
            Some(entry.id.clone())
        };
    }

    if trashable && app.confirm_delete.as_deref() == Some(entry.id.as_str()) {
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
    app.start_download(url, destination, inbox, ImportTarget::Chords);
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
        target: ImportTarget::Chords,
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
        ImportTarget::Chords,
    );
}

/// Download a YouTube match into the Stems inbox. The Stems inbox scanner
/// adds it to the split list and opens it, without running chord analysis.
fn import_stems_video(app: &mut ChordaiApp, video: &YoutubeResult) {
    if app.import.is_some() {
        return;
    }
    if app.stems_library.is_none() {
        app.set_status("Stems library is not available.");
        return;
    }
    let inbox = app.stems_inbox();
    if let Err(err) = std::fs::create_dir_all(&inbox) {
        app.set_status(format!("Could not create Stems inbox: {err}"));
        return;
    }
    app.import = Some(crate::app::ImportFlow {
        target: ImportTarget::Stems,
        video_id: video.video_id.clone(),
        title: video.title.clone(),
        received: 0,
        total: None,
        phase: crate::app::ImportPhase::Downloading,
        phase_at: std::time::Instant::now(),
        error: None,
    });
    app.set_status(format!("Downloading “{}” for Stems…", video.title));
    app.screen = Screen::Stems;
    app.stems_home = true;
    app.start_download(
        video.url(),
        inbox.join(file_name_for_title(&video.title)),
        inbox,
        ImportTarget::Stems,
    );
}

/// The inbox keeps the title in the stem and a uuid for uniqueness; the library
/// scanner strips the suffix again.
pub(crate) fn file_name_for_title(title: &str) -> String {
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
    // The stream is AAC inside an MP4 container, so keep the matching
    // extension; the library copies it with this name and the decoder sniffs
    // the content, but the right extension also helps Android's own player.
    format!("{stem}__{}.m4a", uuid::Uuid::new_v4())
}

fn file_name_for_url(url: &str) -> String {
    let fallback_extension = if classify_url(url) == UrlKind::YouTube {
        "m4a"
    } else {
        "mp3"
    };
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
        format!("import.{fallback_extension}")
    } else if cleaned.contains('.') {
        cleaned
    } else {
        format!("{cleaned}.{fallback_extension}")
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
