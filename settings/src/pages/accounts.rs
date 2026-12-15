//! Accounts: name, photo, password, automatic login.

use eframe::egui::{self, Ui};

use crate::app::App;
use crate::icons::Icon;
use crate::theme::{regular, semibold};
use crate::widgets::{self, Right, ROW_PAD};

use super::*;

pub fn accounts(app: &mut App, ui: &mut Ui) {
    let pal = app.pal();
    widgets::h1(ui, &pal, "Accounts");

    widgets::card(ui, &pal, |ui| {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(ROW_PAD);
            widgets::avatar(ui, &pal, &app.info.full_name, 52.0);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(&app.info.full_name)
                        .font(semibold(18.0))
                        .color(pal.text),
                );
                ui.label(
                    egui::RichText::new(if app.info.is_admin {
                        "Administrator"
                    } else {
                        "Standard user"
                    })
                    .font(regular(12.0))
                    .color(pal.text_faint),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(ROW_PAD);
                ui.spacing_mut().item_spacing.x = 8.0;
                if app.has_photo()
                    && widgets::ghost_button(ui, &pal, "Remove picture", None).clicked()
                {
                    app.load_photo(Some(""));
                }
                if widgets::button(ui, &pal, pal.accent, "Choose a picture", Some(Icon::Image))
                    .clicked()
                {
                    app.load_photo(Some("pick"));
                }
            });
        });
        ui.add_space(18.0);
    });

    spacer(ui, 16.0);
    widgets::card(ui, &pal, |ui| {
        widgets::info_row(ui, &pal, "Username", &app.info.user, Right::None);
        widgets::divider(ui, &pal);
        widgets::info_row(ui, &pal, "Home folder", &app.info.home, Right::None);
        widgets::divider(ui, &pal);
        widgets::info_row(ui, &pal, "Shell", &app.info.shell, Right::None);
        widgets::divider(ui, &pal);
        widgets::info_row(ui, &pal, "Groups", &app.info.groups.join(", "), Right::None);
    });
    spacer(ui, 16.0);
    widgets::section_label(ui, &pal, "Sign-in");
    widgets::card(ui, &pal, |ui| {
        let mut rename = false;
        if widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Accounts,
            "Account name",
            &app.info.full_name,
            Right::AccentText("Change…"),
        )
        .clicked()
        {
            rename = true;
        }
        widgets::divider(ui, &pal);
        let mut password = false;
        if widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Shield,
            "Password",
            "Change the password used to sign in",
            Right::AccentText("Change…"),
        )
        .clicked()
        {
            password = true;
        }
        widgets::divider(ui, &pal);
        match app.info.autologin {
            Some(mut on) => {
                let outcome = widgets::row(
                    ui,
                    &pal,
                    pal.accent,
                    Icon::Power,
                    "Automatic sign-in",
                    "Sign in without asking for a password at startup",
                    Right::Switch(&mut on),
                );
                if outcome.toggled {
                    app.set_autologin(on);
                }
            }
            None => {
                widgets::row(
                    ui,
                    &pal,
                    pal.accent,
                    Icon::Power,
                    "Automatic sign-in",
                    "Unavailable: GDM is not installed",
                    Right::None,
                );
            }
        }
        if rename {
            app.open_rename_account();
        }
        if password {
            app.open_change_password();
        }
    });

    // Poll background Face Unlock job & refresh status every 3s
    if let Some(rx) = &app.face_rx {
        if let Ok(result) = rx.try_recv() {
            app.face_busy = false;
            app.face_rx = None;
            app.face_preview = None;
            app.face_preview_status.clear();
            app.face = crate::system::face_status(&app.info.user);
            match result {
                Ok(msg) => app.notify(msg),
                Err(err) => app.notify_error(err),
            }
        }
    }
    if app.face_busy {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(66));
        if let Ok(s) = std::fs::read_to_string("/run/harbor-face-preview/status.txt") {
            app.face_preview_status = s.trim().to_owned();
        }
        if let Ok(bytes) = std::fs::read("/run/harbor-face-preview/frame.png") {
            if let Ok(img) = image::load_from_memory(&bytes) {
                let rgba = img.to_rgba8();
                let size = [rgba.width() as usize, rgba.height() as usize];
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
                match &mut app.face_preview {
                    Some(tex) => tex.set(color_image, egui::TextureOptions::LINEAR),
                    None => {
                        app.face_preview = Some(ui.ctx().load_texture(
                            "harbor_face_preview",
                            color_image,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
            }
        }
    } else if app.face_last_poll.elapsed() > std::time::Duration::from_secs(3) {
        app.face_last_poll = std::time::Instant::now();
        app.face = crate::system::face_status(&app.info.user);
    }

    let spawn_face = |app: &mut App, args: Vec<String>, ctx: egui::Context| {
        if app.face_busy {
            return;
        }
        app.face_busy = true;
        let (tx, rx) = std::sync::mpsc::channel();
        app.face_rx = Some(rx);
        std::thread::spawn(move || {
            let res = crate::system::face_pkexec(&args);
            let _ = tx.send(res);
            ctx.request_repaint();
        });
    };

    spacer(ui, 16.0);
    widgets::section_label(ui, &pal, "Face Unlock (PAM)");
    widgets::card(ui, &pal, |ui| {
        let status_sub = if app.face_busy {
            if app.face_preview_status.is_empty() {
                "Starting camera…".to_owned()
            } else {
                app.face_preview_status.clone()
            }
        } else if !app.face.camera {
            "No webcam detected on /dev/video0..3".to_owned()
        } else if app.face.enrolled {
            format!(
                "Enrolled ({} samples) · Password fallback always active",
                app.face.samples
            )
        } else {
            "Not enrolled · Click Enroll Face to capture your face (installs OpenCV automatically once)".to_owned()
        };

        widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Shield,
            "Face recognition",
            &status_sub,
            Right::None,
        );
        if app.face_busy {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                if let Some(tex) = &app.face_preview {
                    ui.add(
                        egui::Image::new((tex.id(), egui::vec2(320.0, 240.0)))
                            .corner_radius(10.0),
                    );
                } else {
                    ui.label(
                        egui::RichText::new(if app.face_preview_status.is_empty() {
                            "Preparing camera preview…"
                        } else {
                            &app.face_preview_status
                        })
                        .size(13.0)
                        .color(pal.text_muted),
                    );
                }
            });
            ui.add_space(6.0);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(ROW_PAD);
            if widgets::button(
                ui,
                &pal,
                pal.accent,
                if app.face.enrolled { "Re-enroll face" } else { "Enroll face" },
                None,
            )
            .clicked()
            {
                let u = app.info.user.clone();
                spawn_face(app, vec!["enroll".to_owned(), u], ui.ctx().clone());
            }
            if app.face.enrolled {
                if widgets::ghost_button(ui, &pal, "Test face", None).clicked() {
                    let u = app.info.user.clone();
                    spawn_face(app, vec!["test".to_owned(), u], ui.ctx().clone());
                }
                if widgets::ghost_button(ui, &pal, "Remove face", None).clicked() {
                    let u = app.info.user.clone();
                    spawn_face(app, vec!["remove".to_owned(), u], ui.ctx().clone());
                }
            }
        });
        ui.add_space(10.0);

        widgets::divider(ui, &pal);
        let mut login_on = app.face.pam_login;
        let login_out = widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Accounts,
            "Unlock login & lock screen",
            "Use your face at Ubuntu login and lock screen (password always works as fallback)",
            Right::Switch(&mut login_on),
        );
        if login_out.toggled {
            if login_on && !app.face.enrolled {
                app.notify_error("Enroll your face first before enabling Face Unlock.");
            } else {
                spawn_face(
                    app,
                    vec![
                        "pam".to_owned(),
                        "login".to_owned(),
                        if login_on { "on" } else { "off" }.to_owned(),
                    ],
                    ui.ctx().clone(),
                );
            }
        }

        widgets::divider(ui, &pal);
        let mut sudo_on = app.face.pam_sudo;
        let sudo_out = widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Shield,
            "Unlock sudo commands",
            "Authenticate terminal sudo prompts with your face (disabled over SSH)",
            Right::Switch(&mut sudo_on),
        );
        if sudo_out.toggled {
            if sudo_on && !app.face.enrolled {
                app.notify_error("Enroll your face first before enabling sudo Face Unlock.");
            } else {
                spawn_face(
                    app,
                    vec![
                        "pam".to_owned(),
                        "sudo".to_owned(),
                        if sudo_on { "on" } else { "off" }.to_owned(),
                    ],
                    ui.ctx().clone(),
                );
            }
        }

        widgets::divider(ui, &pal);
        if widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Shield,
            "Unlock keyring with Face Unlock",
            "Stops the \"login keyring did not get unlocked\" prompt after a face sign-in",
            Right::AccentText("Set up…"),
        )
        .clicked()
        {
            app.open_keyring_prompt();
        }
    });
}
