//! The pop-up that offers a new version of Reefora Settings.

use std::sync::mpsc::{channel, Receiver};

use eframe::egui::{self, Align, Align2, Color32, Context, Id, Layout, Margin, RichText, Stroke, Vec2};

use crate::app::App;
use crate::theme::{regular, semibold, Palette};
use crate::update::{self, Release, Source};
use crate::widgets;

enum Event {
    Found(Option<Release>),
    /// "Check for updates" was pressed.
    Asked(Result<Option<Release>, String>),
    Installed(Result<(), String>),
}

#[derive(Default)]
pub struct Update {
    rx: Option<Receiver<Event>>,
    release: Option<Release>,
    busy: bool,
    done: bool,
    error: String,
}

pub fn source() -> Source {
    Source {
        repo: "Hafij-DEU/harbor",
        tag: "settings-v",
        version: crate::native::version(),
        state: crate::welcome::config_file("update.json"),
    }
}

fn start(app: &mut App, work: impl FnOnce() -> Event + Send + 'static) {
    let (tx, rx) = channel();
    app.update.rx = Some(rx);
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
}

pub fn at_start(app: &mut App) {
    start(app, || Event::Found(source().daily()));
}

pub fn check_now(app: &mut App) {
    if app.update.rx.is_none() {
        app.notify("Checking for a new version…");
        start(app, || Event::Asked(source().check()));
    }
}

fn poll(app: &mut App, ctx: &Context) {
    use std::sync::mpsc::TryRecvError;
    let Some(rx) = app.update.rx.as_ref() else {
        return;
    };
    let event = match rx.try_recv() {
        Ok(event) => event,
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        Err(TryRecvError::Disconnected) => {
            app.update.rx = None;
            app.update.busy = false;
            return;
        }
    };
    app.update.rx = None;
    match event {
        Event::Found(release) => app.update.release = release,
        Event::Asked(Ok(Some(release))) => app.update.release = Some(release),
        Event::Asked(Ok(None)) => app.notify("Reefora Settings is up to date"),
        Event::Asked(Err(e)) => app.notify_error(format!("Could not check for a new version: {e}")),
        Event::Installed(result) => {
            app.update.busy = false;
            app.update.done = result.is_ok();
            app.update.error = result.err().unwrap_or_default();
        }
    }
}

pub fn show(app: &mut App, ctx: &Context, pal: &Palette) {
    poll(app, ctx);
    if app.welcome.is_some() || app.whats_new.is_some() {
        return;
    }
    let Some(release) = app.update.release.clone() else {
        return;
    };
    let (busy, done) = (app.update.busy, app.update.done);
    let mut close = !busy && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let (mut go, mut skip) = (false, false);

    let screen = ctx.viewport_rect();
    egui::Area::new(Id::new("update-dim"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), egui::Sense::click_and_drag());
            ui.painter()
                .rect_filled(rect, 0, Color32::from_black_alpha(110));
        });
    egui::Window::new("Update")
        .id(Id::new("update-dialog"))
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
            ui.set_width((screen.width() - 96.0).clamp(320.0, 460.0));
            let text = |t: String, color| RichText::new(t).font(regular(13.0)).color(color);
            let title = if done {
                format!("Reefora Settings {} is installed", release.version)
            } else {
                format!("Reefora Settings {} is available", release.version)
            };
            ui.label(RichText::new(title).font(semibold(20.0)).color(pal.text));
            let line = if done {
                "Restart the app to use it.".to_owned()
            } else {
                format!("You have {}.", crate::native::version())
            };
            ui.label(text(line, pal.text_faint));
            ui.add_space(10.0);
            if !done {
                for note in &release.notes {
                    ui.label(text(format!("•  {note}"), pal.text));
                }
            }
            if !app.update.error.is_empty() {
                ui.add_space(8.0);
                ui.label(text(app.update.error.clone(), Color32::from_rgb(0xE0, 0x1B, 0x24)));
            }
            ui.add_space(16.0);
            let row = Vec2::new(ui.available_width(), 38.0);
            ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                if busy {
                    ui.label(text("Downloading and installing…".into(), pal.text_faint));
                    ui.spinner();
                    return;
                }
                let main = match (done, release.installable()) {
                    (true, _) => "Restart now",
                    (_, true) => "Update",
                    _ => "Open download page",
                };
                go = widgets::button(ui, pal, pal.accent, main, None).clicked();
                close |= widgets::ghost_button(ui, pal, "Later", None).clicked();
                if !done {
                    skip = widgets::ghost_button(ui, pal, "Skip this version", None).clicked();
                }
            });
        });

    if go && done {
        update::restart("reefora-settings");
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    } else if go && release.installable() {
        app.update.busy = true;
        app.update.error.clear();
        start(app, move || Event::Installed(update::install(&release)));
    } else if go {
        ctx.open_url(egui::OpenUrl::new_tab(&release.page));
        close = true;
    } else if skip {
        source().skip(&release.version);
        close = true;
    }
    if close {
        app.update = Update::default();
    }
}
