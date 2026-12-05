//! "Restore Ubuntu defaults" card at the bottom of a page: one click (plus
//! one confirm) puts what the page changes back to how Ubuntu ships it.

use eframe::egui::{self, Id, RichText, Ui};

use crate::app::{App, Detail, Page, View};
use crate::icons::Icon;
use crate::system::defaults::{self, Key};
use crate::widgets::{self, Right};

/// What a page's Restore button does.
enum Reset {
    /// `gsettings reset` these keys.
    Keys(Vec<Key>),
    /// Extensions: Ubuntu's own set on, the rest off.
    Extensions,
    /// Drop the user's own default-app choices.
    DefaultApps,
    /// Turn off every applied Advanced tweak (None: all groups).
    Tweaks(Option<u8>),
    /// Whole-PC camera / network switches back on.
    Security(u8),
}

fn reset_for(view: View) -> Option<Reset> {
    let keys: &[Key] = match view {
        View::Page(Page::Network) => defaults::NETWORK,
        View::Page(Page::Personalisation) => defaults::PERSONALISATION,
        View::Page(Page::Accessibility) => defaults::ACCESSIBILITY,
        View::Page(Page::Privacy) => defaults::PRIVACY,
        View::Page(Page::TimeLanguage) => defaults::TIME_LANGUAGE,
        View::Page(Page::Desktop) => return keys(crate::desktop::reset_keys(None)),
        View::Detail(_, Detail::Desk(i)) => {
            return keys(crate::desktop::reset_keys(Some(usize::from(i))))
        }
        View::Page(Page::Extensions) => return Some(Reset::Extensions),
        View::Detail(_, Detail::DefaultApps) => return Some(Reset::DefaultApps),
        View::Page(Page::Advanced) => return Some(Reset::Tweaks(None)),
        View::Detail(_, Detail::TweakGroup(i)) => return Some(Reset::Tweaks(Some(i))),
        View::Detail(_, Detail::Security(i)) if crate::security::has_ubuntu_reset(i) => {
            return Some(Reset::Security(i))
        }
        View::Detail(_, Detail::Display) => defaults::DISPLAY,
        View::Detail(_, Detail::Notifications) => defaults::NOTIFICATIONS,
        View::Detail(_, Detail::Power) => defaults::POWER_KEYS,
        View::Detail(_, Detail::Pointer) => defaults::POINTER,
        View::Detail(_, Detail::Keyboard) => defaults::KEYBOARD,
        _ => return None,
    };
    Some(Reset::Keys(keys.to_vec()))
}

fn keys(list: Vec<Key>) -> Option<Reset> {
    (!list.is_empty()).then_some(Reset::Keys(list))
}

/// "s" for counts other than one.
fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

pub fn ubuntu_defaults(app: &mut App, ui: &mut Ui, view: View) {
    let Some(reset) = reset_for(view) else {
        return;
    };
    let sub = match &reset {
        Reset::Keys(k) => format!(
            "Put the {} setting{} on this page back to how Ubuntu ships them",
            k.len(),
            plural(k.len())
        ),
        Reset::Extensions => {
            "Turn on only Ubuntu's own extensions (dock, desktop icons, app indicators) and \
             turn every other one off"
                .to_owned()
        }
        Reset::DefaultApps => {
            "Forget your own default apps, so Ubuntu's defaults open links and files again"
                .to_owned()
        }
        Reset::Tweaks(group) => {
            let n = crate::advanced::applied_count(ui, *group);
            if n == 0 {
                "No tweaks are turned on here: this already matches Ubuntu".to_owned()
            } else {
                format!("Turn off the {n} tweak{} turned on here", plural(n))
            }
        }
        Reset::Security(_) => {
            "Turn the whole-PC switches on this page back on, as Ubuntu ships them".to_owned()
        }
    };
    let warn = match &reset {
        Reset::Extensions => "Fusion Desk and every extension you added will be turned off.",
        Reset::DefaultApps => {
            "Your default-app choices are removed (a copy is kept as \
             mimeapps.list.before-ubuntu-defaults)."
        }
        Reset::Security(_) => "The camera / internet switches on this page are turned back on.",
        _ => "Your own choices on this page will be lost.",
    };
    let pal = app.pal();
    let id = Id::new(("ubuntu-defaults-confirm", format!("{view:?}")));
    let mut confirm = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let mut restore = false;
    ui.add_space(18.0);
    widgets::card(ui, &pal, |ui| {
        let row = widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Update,
            "Restore Ubuntu defaults",
            &sub,
            Right::Chevron,
        );
        if row.clicked() {
            confirm = !confirm;
        }
        if confirm {
            widgets::divider(ui, &pal);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.add_space(16.0);
                ui.label(RichText::new(warn).size(12.5).color(pal.text_muted));
                ui.add_space(8.0);
                if widgets::button(ui, &pal, pal.accent, "Restore", None).clicked() {
                    restore = true;
                }
                if ui
                    .add(egui::Button::new(RichText::new("Cancel").size(13.0)))
                    .clicked()
                {
                    confirm = false;
                }
            });
            ui.add_space(8.0);
        }
    });
    if restore {
        confirm = false;
        run(app, ui, reset);
    }
    ui.data_mut(|d| d.insert_temp(id, confirm));
}

fn run(app: &mut App, ui: &mut Ui, reset: Reset) {
    match reset {
        Reset::Keys(k) => {
            let failed = defaults::reset(&k);
            app.reload_info();
            crate::desktop::invalidate(app);
            if failed == 0 {
                app.notify("Ubuntu defaults restored");
            } else {
                app.notify(format!(
                    "Ubuntu defaults restored ({failed} setting{} not on this system)",
                    plural(failed)
                ));
            }
        }
        Reset::Extensions => {
            let failed = defaults::reset(defaults::EXTENSIONS);
            crate::desktop::refresh_extensions(app, ui.ctx());
            if failed == 0 {
                app.notify("Ubuntu's own extensions restored");
            } else {
                app.notify_error("Could not reset the extension list");
            }
        }
        Reset::DefaultApps => match defaults::reset_default_apps() {
            Ok(0) => app.notify("Default apps already match Ubuntu"),
            Ok(n) => {
                app.reload_info();
                app.notify(format!(
                    "Ubuntu default apps restored ({n} choice{} removed)",
                    plural(n)
                ));
            }
            Err(e) => app.notify_error(e),
        },
        Reset::Tweaks(group) => {
            let n = crate::advanced::reset_to_ubuntu(ui, group);
            if n == 0 {
                app.notify("Nothing to undo: no tweaks are turned on here");
            } else {
                app.notify(format!("Turning off {n} tweak{}…", plural(n)));
            }
        }
        Reset::Security(i) => {
            crate::security::reset_to_ubuntu(ui, i);
            app.notify("Restoring Ubuntu defaults…");
        }
    }
}
