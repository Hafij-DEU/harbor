//! "What's new": the last releases, shown once after an update and from
//! System > About. The list is CHANGELOG.md, built into the app.

use eframe::egui::{
    self, Align, Align2, Color32, Context, Id, Layout, Margin, RichText, ScrollArea, Sense, Stroke,
    Ui, Vec2,
};

use crate::app::App;
use crate::theme::{regular, semibold, Palette};
use crate::widgets;

const CHANGELOG: &str = include_str!("../CHANGELOG.md");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: usize = 4;
const NEW_TAG_SECONDS: u64 = 3 * 24 * 3600;
const RED: Color32 = Color32::from_rgb(0xE0, 0x1B, 0x24);

struct Release<'a> {
    version: &'a str,
    date: &'a str,
    /// (New / Improved / Fixed / Removed, text)
    changes: Vec<(&'a str, &'a str)>,
}

fn releases(text: &str) -> Vec<Release<'_>> {
    let mut out: Vec<Release> = Vec::new();
    for line in text.lines() {
        if let Some((version, date)) = line.strip_prefix("## v").and_then(|h| h.split_once(" — ")) {
            out.push(Release {
                version: version.trim(),
                date: date.trim(),
                changes: Vec::new(),
            });
        } else if let (Some(release), Some(change)) = (
            out.last_mut(),
            line.strip_prefix("- ").and_then(|c| c.split_once(": ")),
        ) {
            release.changes.push(change);
        }
    }
    out.truncate(RELEASES);
    out
}

pub struct WhatsNew {
    tag_new: bool,
}

/// The version seen last and when it was first opened (unix seconds).
fn marker() -> std::path::PathBuf {
    crate::welcome::config_file("whats-new")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn seen() -> Option<(String, u64)> {
    let text = std::fs::read_to_string(marker()).ok()?;
    let mut lines = text.lines();
    Some((
        lines.next()?.to_owned(),
        lines.next()?.trim().parse().ok()?,
    ))
}

/// The dialog to open at start: once per version. A first run shows the
/// welcome guide instead; screenshot runs show nothing.
/// REEFORA_SETTINGS_WHATS_NEW=1 always opens it.
pub fn at_start(first_run: bool) -> Option<WhatsNew> {
    if std::env::var("REEFORA_SETTINGS_WHATS_NEW").is_ok() {
        return Some(WhatsNew { tag_new: true });
    }
    if std::env::var("REEFORA_SETTINGS_SCREENSHOT").is_ok()
        || std::env::var("REEFORA_SETTINGS_NO_WELCOME").is_ok()
        || seen().is_some_and(|(version, _)| version == VERSION)
    {
        return None;
    }
    let path = marker();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, format!("{VERSION}\n{}\n", now()));
    (!first_run).then_some(WhatsNew { tag_new: true })
}

/// Opened by hand: the NEW tags show for 3 days after the update.
pub fn open() -> WhatsNew {
    WhatsNew {
        tag_new: seen().is_some_and(|(version, since)| {
            version == VERSION && now().saturating_sub(since) < NEW_TAG_SECONDS
        }),
    }
}

fn pill(ui: &mut Ui, text: &str, fill: Color32, ink: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), semibold(10.5), ink);
    let (rect, _) = ui.allocate_exact_size(galley.size() + Vec2::new(14.0, 5.0), Sense::hover());
    ui.painter().rect_filled(rect, 99, fill);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, ink);
}

pub fn show(app: &mut App, ctx: &Context, pal: &Palette) {
    if app.welcome.is_some() {
        return;
    }
    let Some(state) = app.whats_new.as_ref() else {
        return;
    };
    let tag_new = state.tag_new;
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));

    let screen = ctx.viewport_rect();
    egui::Area::new(Id::new("whats-new-dim"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, dim) = ui.allocate_exact_size(screen.size(), Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0, Color32::from_black_alpha(110));
            close |= dim.clicked();
        });

    let width = (screen.width() - 96.0).clamp(320.0, 560.0);
    egui::Window::new("What's new")
        .id(Id::new("whats-new-dialog"))
        .order(egui::Order::Foreground)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            egui::Frame::new()
                .fill(widgets::solid(pal.card))
                .stroke(Stroke::new(1.0, pal.card_border))
                .corner_radius(pal.corner(10))
                .inner_margin(Margin::same(24)),
        )
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.label(
                RichText::new("What's new")
                    .font(semibold(22.0))
                    .color(pal.text),
            );
            ui.label(
                RichText::new(format!("Reefora Settings {}", crate::native::version()))
                    .font(regular(12.5))
                    .color(pal.text_faint),
            );
            ui.add_space(14.0);
            ScrollArea::vertical()
                .max_height((screen.height() - 260.0).clamp(160.0, 440.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (i, release) in releases(CHANGELOG).iter().enumerate() {
                        release_card(ui, pal, release, i == 0, tag_new);
                        ui.add_space(8.0);
                    }
                });
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                close |= widgets::button(ui, pal, pal.accent, "Got it", None).clicked();
            });
        });
    if close {
        app.whats_new = None;
    }
}

fn release_card(ui: &mut Ui, pal: &Palette, release: &Release, latest: bool, tag_new: bool) {
    let edge = if latest { pal.accent } else { pal.card_border };
    egui::Frame::new()
        .stroke(Stroke::new(1.0, edge))
        .corner_radius(pal.corner(8))
        .inner_margin(Margin::symmetric(14, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let title = format!(
                "Version {}{}  ·  {}",
                release.version,
                if latest { " (installed)" } else { "" },
                release.date
            );
            egui::CollapsingHeader::new(
                RichText::new(title).font(semibold(14.0)).color(pal.text),
            )
            .id_salt(("whats-new", release.version))
            .default_open(latest)
            .show(ui, |ui| {
                for (kind, text) in &release.changes {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        pill(ui, kind, pal.accent.gamma_multiply(0.16), pal.text);
                        if latest && tag_new {
                            pill(ui, "NEW", RED, Color32::WHITE);
                        }
                    });
                    ui.label(RichText::new(*text).font(regular(13.0)).color(pal.text));
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every version needs its changelog entry before it can ship.
    #[test]
    fn changelog_starts_with_this_version() {
        let list = releases(CHANGELOG);
        assert_eq!(list.len(), RELEASES);
        assert_eq!(list[0].version, VERSION);
        for release in &list {
            assert!(!release.changes.is_empty(), "v{}", release.version);
            for (kind, _) in &release.changes {
                assert!(["New", "Improved", "Fixed", "Removed"].contains(kind), "{kind}");
            }
        }
    }
}
