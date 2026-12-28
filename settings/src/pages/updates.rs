//! Windows Update style page: security, Ubuntu, app and firmware
//! updates in one place, each group with its own button.

use eframe::egui::{self, Sense, Ui, Vec2};

use crate::app::{App, Detail, Page, View};
use crate::icons::Icon;
use crate::system::{self, UpdateGroup};
use crate::theme::{regular, semibold, Palette};
use crate::widgets::{self, Right, ROW_PAD};

use super::*;

pub fn updates(app: &mut App, ui: &mut Ui) {
    let pal = app.pal();
    widgets::h1(ui, &pal, "Software updates");

    let (title, subtitle) = update_status(app);
    widgets::card(ui, &pal, |ui| {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(ROW_PAD);
            let (chip, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            widgets::icon_tile(
                ui.painter(),
                chip,
                Icon::Update,
                pal.accent,
                pal.on_accent,
                &pal,
            );
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - ROW_PAD);
                ui.label(
                    egui::RichText::new(&title)
                        .font(semibold(18.0))
                        .color(pal.text),
                );
                ui.label(
                    egui::RichText::new(&subtitle)
                        .font(regular(12.0))
                        .color(pal.text_faint),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{} · Ubuntu {} · {}",
                        app.info.hostname,
                        app.info.os_pretty.split_whitespace().nth(1).unwrap_or(""),
                        app.info.desktop
                    ))
                    .font(regular(11.5))
                    .color(pal.text_faint),
                );
            });
        });
        ui.add_space(16.0);
        if apt_job_panel(app, ui, &pal) {
            ui.add_space(4.0);
        } else {
            ui.horizontal(|ui| {
                ui.add_space(ROW_PAD);
                ui.spacing_mut().item_spacing.x = 8.0;
                if app.updates_checking() {
                    ui.spinner();
                    ui.label(
                        egui::RichText::new("Checking security, Ubuntu, apps and firmware…")
                            .font(regular(12.5))
                            .color(pal.text_faint),
                    );
                } else {
                    let has_updates =
                        app.updates_together() > 0 && !app.package_job_running();
                    if has_updates
                        && widgets::button(ui, &pal, pal.accent, "Install updates", None).clicked()
                    {
                        app.open_install_updates(None);
                    }
                    if widgets::ghost_button(ui, &pal, "Check for updates", Some(Icon::Update))
                        .clicked()
                    {
                        app.check_updates_now();
                    }
                    if widgets::ghost_button(ui, &pal, "Refresh lists", Some(Icon::Globe)).clicked()
                    {
                        app.run_refresh_lists();
                    }
                    if widgets::ghost_button(ui, &pal, "Activity Log", Some(Icon::Log)).clicked() {
                        app.activity_log_open = true;
                    }
                }
            });
        }
        let phased = app
            .info
            .updates
            .as_ref()
            .map(|list| !list.is_empty())
            .unwrap_or(false)
            && system::updates_phased();
        if phased {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.add_space(ROW_PAD);
                ui.label(
                    egui::RichText::new(
                        "Ubuntu is rolling these upgrades out in stages. Install updates includes them now.",
                    )
                    .font(regular(12.0))
                    .color(pal.text_faint),
                );
            });
        }
        ui.add_space(18.0);
    });

    if system::reboot_required() {
        spacer(ui, 14.0);
        widgets::card(ui, &pal, |ui| {
            let mut reboot = false;
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Power,
                "Restart required",
                &format!("{}{}", "Some updates only take effect after a restart.", {
                    let pkgs = system::reboot_packages();
                    if pkgs.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", pkgs.join(", "))
                    }
                }),
                Right::AccentText("Restart"),
            )
            .clicked()
            {
                reboot = true;
            }
            if reboot {
                match system::schedule_reboot() {
                    Ok(message) => {
                        app.notify(&message);
                        app.record_activity("Restart requested", message, false);
                    }
                    Err(error) => {
                        app.notify_error(&error);
                        app.record_activity("Restart failed", error, true);
                    }
                }
            }
        });
    }

    spacer(ui, 16.0);
    hub_job_panel(app, ui);
    for group in UpdateGroup::ALL {
        update_group(app, ui, group);
        spacer(ui, 14.0);
    }

    widgets::section_label(ui, &pal, "Update policy");
    widgets::card(ui, &pal, |ui| {
        widgets::info_row(ui, &pal, "Release", &app.info.os_pretty, Right::None);
        widgets::divider(ui, &pal);
        widgets::info_row(ui, &pal, "Kernel", &app.info.kernel, Right::None);
        widgets::divider(ui, &pal);
        widgets::info_row(
            ui,
            &pal,
            "Source",
            "Ubuntu archive (apt), Snap, Flatpak, GitHub releases (Reefora Hub) and LVFS firmware",
            Right::None,
        );
        if let Some(on) = app.info.automatic_updates {
            widgets::divider(ui, &pal);
            let mut auto = on;
            let outcome = widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Shield,
                "Automatic security updates",
                "Install unattended security updates (unattended-upgrades)",
                Right::Switch(&mut auto),
            );
            if outcome.toggled {
                app.set_automatic_updates(auto);
            }
        }
    });

    spacer(ui, 14.0);
    note(
        ui,
        &pal,
        "Install updates installs security, Ubuntu and app updates together. Firmware is separate, because the PC must not lose power while it installs.",
    );
}

/// One group of updates: a heading row with its own Update button, then what
/// is waiting. On Software updates, and the apps also on Apps › Updates.
pub(crate) fn update_group(app: &mut App, ui: &mut Ui, group: UpdateGroup) {
    const SHOWN: usize = 8;
    let pal = app.pal();
    let count = app.group_count(group);
    let apps = group == UpdateGroup::Apps;
    let firmware = group == UpdateGroup::Firmware;
    let hub_error = app.hub.error.clone().filter(|_| apps && crate::hub::available());
    let subtitle = if app.updates_loading || (apps && app.hub.loading) {
        "Checking…".to_owned()
    } else if firmware && !system::command_exists("fwupdmgr") {
        "fwupd is not installed (sudo apt install fwupd)".to_owned()
    } else if count > 0 {
        format!("{count} available")
    } else if app.info.updates.is_none() {
        "Not checked yet".to_owned()
    } else if hub_error.is_some() {
        "Reefora Hub could not be checked".to_owned()
    } else {
        "Up to date".to_owned()
    };
    let icon = match group {
        UpdateGroup::Security => Icon::Shield,
        UpdateGroup::Ubuntu => Icon::Update,
        UpdateGroup::Apps => Icon::Apps,
        UpdateGroup::Firmware => Icon::System,
    };
    let idle = !app.package_job_running();
    let mut actions: Vec<(&str, bool)> = Vec::new();
    if firmware {
        actions.push(("Details", false));
    }
    if count > 0 && idle {
        actions.push(("Update", true));
    }

    let packages: Vec<_> = app.group_updates(group).cloned().collect();
    let hub_apps: Vec<_> = if apps {
        app.app_updates().cloned().collect()
    } else {
        Vec::new()
    };
    let mut heading = None;
    let mut one = None;
    widgets::card(ui, &pal, |ui| {
        heading = hub_row(ui, &pal, icon, None, group.label(), &subtitle, &actions)
            .map(|index| actions[index].0);
        for item in &hub_apps {
            widgets::divider(ui, &pal);
            let texture = item
                .icon
                .as_deref()
                .and_then(|path| app.app_icon(ui.ctx(), path));
            let subtitle = format!(
                "{} installed · {} available{}",
                item.installed_label(),
                item.latest,
                hub_note(item)
            );
            let actions: &[(&str, bool)] = if idle { &[("Update", true)] } else { &[] };
            if hub_row(
                ui,
                &pal,
                Icon::Apps,
                texture.as_ref(),
                &item.name,
                &subtitle,
                actions,
            )
            .is_some()
            {
                one = Some(item.id.clone());
            }
        }
        for package in packages.iter().take(SHOWN) {
            widgets::divider(ui, &pal);
            let kind = match package.source.as_str() {
                "snap" => "Snap · ",
                "flatpak" => "Flatpak · ",
                _ => "",
            };
            let versions = match (package.old.is_empty(), package.new.is_empty()) {
                (false, _) => format!("{} installed · {} available", package.old, package.new),
                (true, false) => format!("{} available", package.new),
                (true, true) => "Update available".to_owned(),
            };
            widgets::info_row(
                ui,
                &pal,
                &package.name,
                &format!("{kind}{versions}"),
                Right::None,
            );
        }
    });
    if packages.len() > SHOWN {
        note(ui, &pal, &format!("…and {} more.", packages.len() - SHOWN));
    }
    if let Some(error) = hub_error {
        note(ui, &pal, &error);
    }
    let failed = app
        .hub
        .apps
        .iter()
        .filter(|a| a.installed.is_some() && a.error.is_some())
        .count();
    if apps && failed > 0 {
        note(
            ui,
            &pal,
            &format!("Installed applications that could not be checked: {failed}. Try again later."),
        );
    }

    match heading {
        Some("Update") => app.open_install_updates(Some(group)),
        Some(_) => app.go(View::Detail(Page::Privacy, Detail::Security(1))),
        None => {}
    }
    if let Some(id) = one {
        app.hub_act(crate::hub::Action::Update, &id);
    }
}

/// The running or last finished update job, drawn App Hub-style inside the
/// updates card. Returns false when there is no job to show.
pub(crate) fn apt_job_panel(app: &mut App, ui: &mut Ui, pal: &Palette) -> bool {
    if let Some(job) = &app.apt_job {
        crate::jobview::panel(ui, pal, "apt-job", &job.label, &job.log, None);
        return true;
    }
    if let Some(done) = &app.apt_done {
        if crate::jobview::panel(ui, pal, "apt-job", &done.label, &done.log, Some(done.ok)) {
            app.apt_done = None;
        }
        return true;
    }
    false
}
