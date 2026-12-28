//! Recently accessed settings, on the System page.

use eframe::egui::{Align2, CursorIcon, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::app::{App, View};
use crate::theme::{regular, semibold, Palette};
use crate::widgets::{self};

/// "Recently accessed": the pages opened last (newest first, see
/// `App::note_recent`), as tiles that open them again. The page being
/// shown is left out.
pub fn recent_settings(
    app: &mut App,
    ui: &mut Ui,
    pal: &Palette,
    width: f32,
    x0: f32,
    content_w: f32,
    s: f32,
) {
    let items: Vec<View> = app
        .recent
        .iter()
        .copied()
        .filter(|v| *v != app.view)
        .take(6)
        .collect();
    if items.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(x0 - ui.cursor().left() + 2.0);
            ui.label(
                eframe::egui::RichText::new("Settings pages you open show up here.")
                    .size(12.5 * s)
                    .color(pal.text_muted),
            );
        });
        return;
    }
    let cols = if content_w >= 6.0 * 150.0 { 6 } else { 3 };
    let gap = 10.0 * s;
    let tw = (content_w - gap * (cols as f32 - 1.0)) / cols as f32;
    let th = 74.0 * s;
    let rows = items.len().div_ceil(cols);
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(width, rows as f32 * th + (rows as f32 - 1.0) * gap),
        Sense::hover(),
    );
    let mut go = None;
    for (i, view) in items.into_iter().enumerate() {
        let tile = Rect::from_min_size(
            Pos2::new(
                x0 + (i % cols) as f32 * (tw + gap),
                area.top() + (i / cols) as f32 * (th + gap),
            ),
            Vec2::new(tw, th),
        );
        let resp = ui
            .interact(tile, Id::new(("home-recent", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let fill = if resp.hovered() {
            pal.card_hover
        } else {
            pal.card
        };
        ui.painter()
            .add(widgets::glass_fill(pal, tile, pal.corner(6), fill));
        if !widgets::glassy(pal) {
            ui.painter().rect_stroke(
                tile,
                pal.corner(6),
                Stroke::new(1.0, pal.card_border),
                StrokeKind::Inside,
            );
        }
        let icon = view.icon();
        let glyph = Rect::from_min_size(
            tile.min + Vec2::new(14.0 * s, 14.0 * s),
            Vec2::splat(20.0 * s),
        );
        crate::icons::paint(ui.painter(), icon, glyph, widgets::icon_ink(pal, icon));
        let painter = ui.painter().with_clip_rect(tile.shrink(4.0));
        painter.text(
            Pos2::new(tile.left() + 14.0 * s, tile.bottom() - 26.0 * s),
            Align2::LEFT_CENTER,
            view.title(),
            semibold(12.5 * s),
            pal.text,
        );
        painter.text(
            Pos2::new(tile.left() + 14.0 * s, tile.bottom() - 11.0 * s),
            Align2::LEFT_CENTER,
            view.page().label(),
            regular(11.0 * s),
            pal.text_faint,
        );
        if resp.clicked() {
            go = Some(view);
        }
    }
    if let Some(view) = go {
        app.go(view);
    }
}
