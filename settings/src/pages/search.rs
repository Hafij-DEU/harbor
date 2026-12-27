//! Settings search: the searchable index and the results page.

use eframe::egui::{self, Ui};

use crate::app::{App, Detail, Page, View};
use crate::icons::Icon;
use crate::theme::regular;
use crate::widgets::{self, Right};

use super::*;

pub struct SearchEntry {
    pub page: Page,
    pub detail: Option<Detail>,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub icon: Icon,
}

pub fn search_entries() -> Vec<SearchEntry> {
    let mut entries = Vec::new();
    for page in Page::ALL {
        entries.push(SearchEntry {
            page,
            detail: None,
            title: page.label(),
            subtitle: "Settings page",
            icon: page.icon(),
        });
    }
    let details = [
        (
            Detail::Display,
            "Resolution, brightness, night light",
            Icon::Display,
        ),
        (Detail::Sound, "Volume, output devices, mute", Icon::Sound),
        (
            Detail::Notifications,
            "Banners, lock screen alerts",
            Icon::Bell,
        ),
        (
            Detail::Power,
            "Power mode, battery, screen timeout",
            Icon::Battery,
        ),
        (Detail::Storage, "Disk space and volumes", Icon::Storage),
        (
            Detail::About,
            "Device specifications and rename",
            Icon::Info,
        ),
    ];
    for (detail, subtitle, icon) in details {
        entries.push(SearchEntry {
            page: Page::System,
            detail: Some(detail),
            title: detail.title(),
            subtitle,
            icon,
        });
    }
    for (i, g) in crate::app::TWEAK_GROUPS.iter().enumerate() {
        entries.push(SearchEntry {
            page: Page::Advanced,
            detail: Some(Detail::TweakGroup(i as u8)),
            title: g.1,
            subtitle: "Advanced settings group",
            icon: g.2,
        });
    }
    entries.push(SearchEntry {
        page: Page::Advanced,
        detail: None,
        title: "Tweaks",
        subtitle: "Privacy, performance, services, startup",
        icon: Icon::Sparkle,
    });
    for (i, (title, icon, _)) in crate::app::SECURITY_PAGES.iter().enumerate() {
        entries.push(SearchEntry {
            page: Page::Privacy,
            detail: Some(Detail::Security(i as u8)),
            title,
            subtitle: [
                "Firewall, Secure Boot, AppArmor, encryption",
                "BIOS and device firmware (fwupd)",
                "Webcam on or off, per app",
                "Internet per app, OpenSnitch",
                "ClamAV virus scan, quarantine",
            ][i],
            icon: *icon,
        });
    }
    for (title, subtitle) in [
        (
            "Advanced network settings",
            "DNS servers, find fastest DNS, clear DNS cache",
        ),
        ("DNS", "Cloudflare, Google, Quad9, AdGuard or custom DNS"),
    ] {
        entries.push(SearchEntry {
            page: Page::Network,
            detail: Some(Detail::AdvancedNetwork),
            title,
            subtitle,
            icon: Icon::Globe,
        });
    }
    entries.push(SearchEntry {
        page: Page::Personalisation,
        detail: None,
        title: "Accent colour",
        subtitle: "Change the highlight colour",
        icon: Icon::Personalise,
    });
    entries.push(SearchEntry {
        page: Page::Personalisation,
        detail: None,
        title: "Dark mode",
        subtitle: "Light or dark appearance",
        icon: Icon::Moon,
    });
    entries.push(SearchEntry {
        page: Page::TimeLanguage,
        detail: None,
        title: "Date & time",
        subtitle: "Time zone, clock format",
        icon: Icon::Clock,
    });
    for (page, title, subtitle, icon) in [
        (
            Page::Desktop,
            "Multitasking",
            "Hot corner, screen edges, workspaces, Alt+Tab",
            Icon::Apps,
        ),
        (
            Page::Desktop,
            "Ubuntu Dock",
            "Auto-hide, panel mode, icon size, position",
            Icon::Apps,
        ),
        (
            Page::Desktop,
            "Desktop icons",
            "Home folder, Trash, icon size",
            Icon::Image,
        ),
        (
            Page::Desktop,
            "Title bar buttons",
            "Minimize, maximize, window focus, title bar clicks",
            Icon::Apps,
        ),
        (
            Page::Desktop,
            "Fonts",
            "Interface, document and monospace fonts, hinting",
            Icon::Keyboard,
        ),
        (
            Page::Desktop,
            "Themes",
            "Legacy app theme, icons, cursor",
            Icon::Personalise,
        ),
        (
            Page::Desktop,
            "Startup apps",
            "Apps that start when you sign in",
            Icon::Power,
        ),
        (
            Page::Desktop,
            "Tweaks",
            "Overview key, middle-click paste, mouse acceleration, over-amplification",
            Icon::Sparkle,
        ),
        (
            Page::Extensions,
            "GNOME extensions",
            "Turn on or off, settings, install, remove",
            Icon::Hub,
        ),
    ] {
        entries.push(SearchEntry {
            page,
            detail: None,
            title,
            subtitle,
            icon,
        });
    }
    entries.push(SearchEntry {
        page: Page::Updates,
        detail: None,
        title: "Windows Update",
        subtitle: "Check for and install package updates",
        icon: Icon::Update,
    });
    for (page, detail, title, subtitle, icon) in [
        (
            Page::Desktop,
            Some(Detail::Desk(8)),
            "Fusion Desk",
            "Overview, panel, taskbar, start menu, glass, extensions",
            Icon::Sparkle,
        ),
        (
            Page::Extensions,
            None,
            "Fusion Desk Companion",
            "Open Fusion Desk Companion from Extensions",
            Icon::Hub,
        ),
        (
            Page::Network,
            None,
            "Mobile hotspot",
            "Wi-Fi + Hotspot, share internet, SSID, password, QR code",
            Icon::Wifi,
        ),
        (
            Page::Network,
            None,
            "Wi-Fi band",
            "5 GHz, 2.4 GHz, Automatic frequency and channel",
            Icon::Wifi,
        ),
        (
            Page::Network,
            None,
            "Wi-Fi & wireless",
            "Connect to Wi-Fi networks, proxy, wired Ethernet",
            Icon::Wifi,
        ),
        (
            Page::Network,
            None,
            "Proxy",
            "Manual or automatic HTTP/HTTPS and SOCKS proxy",
            Icon::Globe,
        ),
        (
            Page::Accounts,
            None,
            "Face Unlock",
            "PAM webcam biometric sign-in, enroll face, login, lock screen, sudo",
            Icon::Shield,
        ),
        (
            Page::Accounts,
            None,
            "Sign-in & password",
            "Account name, password, automatic sign-in, profile picture",
            Icon::Accounts,
        ),
        (
            Page::Bluetooth,
            None,
            "Bluetooth devices",
            "Pair, connect, scan, discoverable headphones and peripherals",
            Icon::Bluetooth,
        ),
        (
            Page::Bluetooth,
            Some(Detail::Pointer),
            "Mouse & touchpad",
            "Pointer speed, natural scrolling, tap to click",
            Icon::Pointer,
        ),
        (
            Page::Bluetooth,
            Some(Detail::Keyboard),
            "Keyboard & Keyboard Manager",
            "Layouts, input sources, remap keys, shortcuts",
            Icon::Keyboard,
        ),
        (
            Page::Personalisation,
            None,
            "Glass effects",
            "Blur, frosted, translucent, Lumina Blush, opacity",
            Icon::Personalise,
        ),
        (
            Page::Personalisation,
            None,
            "Windows 10 / Windows 11 design",
            "Switch interface style between Win 10 and Win 11",
            Icon::Personalise,
        ),
        (
            Page::Personalisation,
            None,
            "Wallpaper & background",
            "Desktop picture, petals, colour style",
            Icon::Image,
        ),
        (
            Page::Apps,
            None,
            "Reefora Hub & installed apps",
            "Browse, install, update, uninstall Debian and Snap apps",
            Icon::Apps,
        ),
        (
            Page::Apps,
            Some(Detail::DefaultApps),
            "Default apps",
            "Web browser, email, music, video, file manager",
            Icon::Apps,
        ),
        (
            Page::Compatibility,
            None,
            "Windows apps & compatibility",
            "Wine, Proton, Bottles, running Windows executables",
            Icon::Compatibility,
        ),
        (
            Page::Privacy,
            None,
            "Screen lock & privacy",
            "Lock screen notifications, location, camera, microphone",
            Icon::Shield,
        ),
        (
            Page::Accessibility,
            None,
            "Accessibility & ease of access",
            "Large text, high contrast, screen reader, visual alerts",
            Icon::Accessibility,
        ),
    ] {
        entries.push(SearchEntry {
            page,
            detail,
            title,
            subtitle,
            icon,
        });
    }
    entries
}

/// Damerau-Levenshtein edit distance (supports adjacent transpositions like "hotpsot").
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (m, n) = (a.len(), b.len());
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut d = vec![vec![0usize; n + 1]; m + 1];
    for i in 0..=m {
        d[i][0] = i;
    }
    for j in 0..=n {
        d[0][j] = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[m][n]
}

/// Subsequence match: every char of `needle` appears in order in `haystack`.
fn is_subseq(needle: &str, haystack: &str) -> bool {
    let mut it = haystack.chars();
    for nc in needle.chars() {
        if !it.any(|hc| hc == nc) {
            return false;
        }
    }
    true
}

/// Typo-tolerant fuzzy score for one query token against a field string.
fn token_score(tok: &str, field: &str, weight: i32) -> i32 {
    if field.contains(tok) {
        let bonus = if field.starts_with(tok) { 25 } else { 0 };
        return weight + bonus;
    }
    let mut best = 0;
    for word in field.split(|c: char| !c.is_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        if word.starts_with(tok) {
            best = best.max(weight + 15);
            continue;
        }
        let max_edits = if tok.len() <= 2 {
            0
        } else if tok.len() <= 5 {
            1
        } else {
            2
        };
        if max_edits > 0 && tok.len().abs_diff(word.len()) <= max_edits {
            let dist = edit_distance(tok, word);
            if dist <= max_edits {
                best = best.max(weight - (dist as i32 * 22));
            }
        }
        // Prefix typo match (e.g. "fusin" vs "fusion", "extensn" vs "extensions")
        if max_edits > 0 && word.len() > tok.len() {
            let prefix: String = word.chars().take(tok.len()).collect();
            let dist = edit_distance(tok, &prefix);
            if dist <= 1 {
                best = best.max(weight - 24);
            }
        }
    }
    if best == 0 && tok.len() >= 3 && is_subseq(tok, field) {
        best = (weight / 3).max(10);
    }
    best
}

fn fuzzy_score(query: &str, entry: &SearchEntry) -> i32 {
    let title = entry.title.to_lowercase();
    let sub = entry.subtitle.to_lowercase();
    let page = entry.page.label().to_lowercase();

    let mut total = 0;
    if title.contains(query) {
        total += if title.starts_with(query) { 180 } else { 140 };
    } else if sub.contains(query) || page.contains(query) {
        total += 90;
    }

    let tokens: Vec<&str> = query.split_whitespace().collect();
    if tokens.is_empty() {
        return 0;
    }
    let mut matched_tokens = 0;
    for tok in &tokens {
        let s = token_score(tok, &title, 100)
            .max(token_score(tok, &sub, 65))
            .max(token_score(tok, &page, 55));
        if s > 0 {
            matched_tokens += 1;
            total += s;
        }
    }
    if matched_tokens == 0 || (tokens.len() > 1 && matched_tokens < tokens.len() && total < 90) {
        return 0;
    }
    total
}

pub fn search(app: &mut App, ui: &mut Ui) {
    let pal = app.pal();
    let query = app.search.trim().to_lowercase();
    widgets::h1(ui, &pal, "Search results");
    ui.label(
        egui::RichText::new(format!("Results for “{}”", app.search.trim()))
            .font(regular(12.5))
            .color(pal.text_faint),
    );
    spacer(ui, 14.0);

    let mut scored: Vec<(i32, SearchEntry)> = search_entries()
        .into_iter()
        .filter_map(|e| {
            let s = fuzzy_score(&query, &e);
            (s > 0).then_some((s, e))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(b.1.title)));
    let matches: Vec<SearchEntry> = scored.into_iter().map(|(_, e)| e).take(24).collect();

    if matches.is_empty() {
        widgets::card(ui, &pal, |ui| {
            widgets::empty_note(
                ui,
                &pal,
                "No settings match that search. Try “display”, “sound” or “storage”.",
            );
        });
        return;
    }

    let mut target: Option<View> = None;
    widgets::card(ui, &pal, |ui| {
        for (index, entry) in matches.iter().enumerate() {
            if index > 0 {
                widgets::divider(ui, &pal);
            }
            let subtitle = format!("{} · {}", entry.page.label(), entry.subtitle);
            if widgets::row(
                ui,
                &pal,
                pal.accent,
                entry.icon,
                entry.title,
                &subtitle,
                Right::Chevron,
            )
            .clicked()
            {
                target = Some(match entry.detail {
                    Some(detail) => View::Detail(entry.page, detail),
                    None => View::Page(entry.page),
                });
            }
        }
    });
    if let Some(view) = target {
        app.go(view);
    }
}
