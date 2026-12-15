//! Network & internet: Wi-Fi, wired, proxy.

use eframe::egui::Ui;

use crate::app::{App, PromptKind};
use crate::icons::Icon;
use crate::widgets::{self, Right};

use super::*;

pub fn network(app: &mut App, ui: &mut Ui) {
    let pal = app.pal();
    widgets::h1(ui, &pal, "Network & internet");

    let devices = app.info.net_devices.clone();
    widgets::card(ui, &pal, |ui| {
        if devices.is_empty() {
            widgets::empty_note(ui, &pal, "NetworkManager reported no devices.");
        }
        for (index, device) in devices.iter().enumerate() {
            if index > 0 {
                widgets::divider(ui, &pal);
            }
            let title = if device.connection.is_empty() {
                device.name.clone()
            } else {
                device.connection.clone()
            };
            let mut subtitle = format!("{} · {}", device.kind, device.state);
            if !device.address.is_empty() {
                subtitle.push_str(&format!(" · {}", device.address));
            }
            widgets::row(
                ui,
                &pal,
                pal.accent,
                if device.kind.contains("wifi") {
                    Icon::Wifi
                } else {
                    Icon::Globe
                },
                &title,
                &subtitle,
                Right::None,
            );
        }
    });

    spacer(ui, 14.0);
    widgets::card(ui, &pal, |ui| {
        let mut on = app.info.wifi_enabled;
        let outcome = widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Wifi,
            "Wi-Fi",
            if on {
                "On · the radio scans for networks"
            } else {
                "Off · the radio is disabled"
            },
            Right::Switch(&mut on),
        );
        if outcome.toggled {
            app.set_wifi_radio(on);
        }
    });

    spacer(ui, 16.0);
    widgets::section_label(ui, &pal, "Wi-Fi band");
    let mut picked_band: Option<&'static str> = None;
    let freq_note = if app.info.wifi_freq.is_empty() {
        String::new()
    } else {
        format!(" · active {}", app.info.wifi_freq)
    };
    widgets::card(ui, &pal, |ui| {
        for (index, (value, label, subtitle)) in [
            ("", "Automatic", format!("Let NetworkManager pick the best band{freq_note}")),
            ("a", "5 GHz", "Faster internet speed when close to the router".to_owned()),
            ("bg", "2.4 GHz", "Longer range · better wall penetration and older-device compatibility".to_owned()),
        ]
        .iter()
        .enumerate()
        {
            if index > 0 {
                widgets::divider(ui, &pal);
            }
            let selected = app.info.wifi_band == *value;
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Wifi,
                label,
                subtitle,
                if selected { Right::Check } else { Right::None },
            )
            .clicked()
                && !selected
            {
                picked_band = Some(*value);
            }
        }
    });
    if let Some(band) = picked_band {
        app.set_wifi_band(band);
    }

    spacer(ui, 16.0);
    widgets::section_label(ui, &pal, "Mobile hotspot (Wi-Fi + Hotspot)");
    widgets::card(ui, &pal, |ui| {
        let mut hs_on = app.info.hotspot_active;
        let hs_sub = if hs_on {
            format!(
                "Active · SSID: {} · Password: {}",
                app.info.hotspot_ssid, app.info.hotspot_password
            )
        } else {
            format!(
                "Share your internet over a concurrent virtual AP ({}) without dropping Wi-Fi",
                app.info.hotspot_ssid
            )
        };
        let outcome = widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Wifi,
            "Mobile hotspot",
            &hs_sub,
            Right::Switch(&mut hs_on),
        );
        if outcome.toggled {
            app.set_hotspot(hs_on);
        }

        widgets::divider(ui, &pal);
        if widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Shield,
            "Network name & password",
            &format!("{} · Password: {}", app.info.hotspot_ssid, app.info.hotspot_password),
            Right::AccentText(if app.hotspot_edit_open { "Close" } else { "Edit" }),
        )
        .clicked()
        {
            app.hotspot_edit_open = !app.hotspot_edit_open;
            if app.hotspot_edit_open {
                app.hotspot_edit_ssid = app.info.hotspot_ssid.clone();
                app.hotspot_edit_pass = app.info.hotspot_password.clone();
            }
        }
        if app.hotspot_edit_open {
            ui.add_space(6.0);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Name:")
                                .size(13.0)
                                .color(pal.text_muted),
                        );
                        ui.add_sized(
                            [220.0, 28.0],
                            egui::TextEdit::singleline(&mut app.hotspot_edit_ssid)
                                .hint_text("Hotspot name"),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Password:")
                                .size(13.0)
                                .color(pal.text_muted),
                        );
                        ui.add_sized(
                            [220.0, 28.0],
                            egui::TextEdit::singleline(&mut app.hotspot_edit_pass)
                                .hint_text("8–63 characters"),
                        );
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &pal, pal.accent, "Save", None).clicked() {
                            match crate::system::save_hotspot_creds(
                                &app.hotspot_edit_ssid,
                                &app.hotspot_edit_pass,
                            ) {
                                Ok(()) => {
                                    app.info.hotspot_ssid = app.hotspot_edit_ssid.trim().to_owned();
                                    app.info.hotspot_password = app.hotspot_edit_pass.clone();
                                    app.hotspot_edit_open = false;
                                    if app.info.hotspot_active {
                                        app.set_hotspot(true);
                                        app.notify("Saved — restarting hotspot with new credentials.");
                                    } else {
                                        app.notify("Hotspot name and password saved.");
                                    }
                                }
                                Err(err) => app.notify_error(err),
                            }
                        }
                    });
                });
        }

        widgets::divider(ui, &pal);
        if widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Wifi,
            "Wi-Fi QR code",
            "Scan with your phone camera to connect automatically",
            Right::AccentText(if app.hotspot_qr_open { "Hide QR" } else { "Show QR" }),
        )
        .clicked()
        {
            app.hotspot_qr_open = !app.hotspot_qr_open;
        }
        if app.hotspot_qr_open {
            let esc = |s: &str| {
                s.replace('\\', "\\\\")
                    .replace(';', "\\;")
                    .replace(',', "\\,")
                    .replace(':', "\\:")
                    .replace('"', "\\\"")
            };
            let payload = format!(
                "WIFI:T:WPA;S:{};P:{};;",
                esc(&app.info.hotspot_ssid),
                esc(&app.info.hotspot_password)
            );
            if let Ok(qr) = qrcodegen::QrCode::encode_text(&payload, qrcodegen::QrCodeEcc::Medium) {
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    let modules = qr.size();
                    let quiet = 4;
                    let total = modules + quiet * 2;
                    let scale = (180.0 / total as f32).floor().max(3.0);
                    let side = total as f32 * scale;
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(rect, 8.0, egui::Color32::WHITE);
                    for y in 0..modules {
                        for x in 0..modules {
                            if qr.get_module(x, y) {
                                let min = egui::pos2(
                                    rect.left() + (x + quiet) as f32 * scale,
                                    rect.top() + (y + quiet) as f32 * scale,
                                );
                                painter.rect_filled(
                                    egui::Rect::from_min_size(min, egui::vec2(scale, scale)),
                                    0.0,
                                    egui::Color32::BLACK,
                                );
                            }
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "{}  ·  {}",
                            app.info.hotspot_ssid, app.info.hotspot_password
                        ))
                        .size(12.0)
                        .color(pal.text_muted),
                    );
                });
                ui.add_space(8.0);
            }
        }
    });

    spacer(ui, 16.0);
    widgets::section_label(ui, &pal, "Proxy");
    let mut proxy_mode: Option<&'static str> = None;
    widgets::card(ui, &pal, |ui| {
        for (index, (value, label, subtitle)) in [
            ("none", "Off", "Connect to the internet directly"),
            ("manual", "Manual", "Use the proxy servers configured below"),
            (
                "auto",
                "Automatic",
                "Use the proxy configuration script from the network",
            ),
        ]
        .iter()
        .enumerate()
        {
            if index > 0 {
                widgets::divider(ui, &pal);
            }
            let selected = app.info.proxy_mode == *value;
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Globe,
                label,
                subtitle,
                if selected { Right::Check } else { Right::None },
            )
            .clicked()
                && !selected
            {
                proxy_mode = Some(*value);
            }
        }
        if app.info.proxy_mode == "manual" {
            widgets::divider(ui, &pal);
            let http = if app.info.proxy_http_port > 0 {
                format!(
                    "{}:{}",
                    if app.info.proxy_http_host.is_empty() {
                        "Not set"
                    } else {
                        &app.info.proxy_http_host
                    },
                    app.info.proxy_http_port
                )
            } else {
                "Not set".to_owned()
            };
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Globe,
                "HTTP and HTTPS proxy",
                &http,
                Right::AccentText("Edit…"),
            )
            .clicked()
            {
                app.open_proxy_prompt(PromptKind::ProxyHttp);
            }
            widgets::divider(ui, &pal);
            let socks = if app.info.proxy_socks_port > 0 {
                format!(
                    "{}:{}",
                    if app.info.proxy_socks_host.is_empty() {
                        "Not set"
                    } else {
                        &app.info.proxy_socks_host
                    },
                    app.info.proxy_socks_port
                )
            } else {
                "Not set".to_owned()
            };
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Globe,
                "SOCKS proxy",
                &socks,
                Right::AccentText("Edit…"),
            )
            .clicked()
            {
                app.open_proxy_prompt(PromptKind::ProxySocks);
            }
            widgets::divider(ui, &pal);
            let ignore = if app.info.proxy_ignore.trim().is_empty() {
                "None".to_owned()
            } else {
                shorten(&app.info.proxy_ignore, 40)
            };
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Shield,
                "Ignored hosts",
                &ignore,
                Right::AccentText("Edit…"),
            )
            .clicked()
            {
                app.open_proxy_prompt(PromptKind::ProxyIgnore);
            }
        }
    });
    if let Some(mode) = proxy_mode {
        app.set_proxy_mode(mode);
    }

    spacer(ui, 16.0);
    widgets::section_label(ui, &pal, "Wi-Fi networks");
    let networks = app.info.wifi_networks.clone();
    let mut join: Option<(String, bool)> = None;
    widgets::card(ui, &pal, |ui| {
        if networks.is_empty() {
            widgets::empty_note(
                ui,
                &pal,
                "No Wi-Fi networks were reported. Refresh to scan again.",
            );
        }
        for (index, network) in networks.iter().enumerate() {
            if index > 0 {
                widgets::divider(ui, &pal);
            }
            let secured = !network.security.is_empty() && network.security != "--";
            let subtitle = format!(
                "{} · {}% signal{}",
                if secured { "Secured" } else { "Open" },
                network.signal,
                if network.active { " · Connected" } else { "" }
            );
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Wifi,
                &network.ssid,
                &subtitle,
                if network.active {
                    Right::Check
                } else {
                    Right::AccentText("Connect")
                },
            )
            .clicked()
                && !network.active
            {
                join = Some((network.ssid.clone(), secured));
            }
        }
    });
    if let Some(active) = networks.iter().find(|n| n.active) {
        spacer(ui, 16.0);
        widgets::section_label(ui, &pal, "Connected network");
        widgets::card(ui, &pal, |ui| {
            let outcome = widgets::row(
                ui,
                &pal,
                pal.accent,
                Icon::Wifi,
                &active.ssid,
                "Forget the saved connection, including its password",
                Right::AccentText("Forget"),
            );
            if outcome.clicked() {
                app.open_forget_wifi();
            }
        });
    }

    spacer(ui, 16.0);
    widgets::section_label(ui, &pal, "More settings");
    widgets::card(ui, &pal, |ui| {
        if widgets::row(
            ui,
            &pal,
            pal.accent,
            Icon::Globe,
            "Advanced network settings",
            "DNS servers, find the fastest DNS, clear DNS cache",
            Right::Chevron,
        )
        .clicked()
        {
            app.go(crate::app::View::Detail(
                crate::app::Page::Network,
                crate::app::Detail::AdvancedNetwork,
            ));
        }
    });

    spacer(ui, 10.0);
    if widgets::ghost_button(ui, &pal, "Refresh networks", Some(Icon::Update)).clicked() {
        reload(app, ui);
    }
    if let Some((ssid, secured)) = join {
        app.open_wifi_connect(&ssid, secured);
    }
    note(
        ui,
        &pal,
        "NetworkManager connects to the selected Wi-Fi network. Passwords are sent only to NetworkManager and are never saved by Settings.",
    );
}
