//! Navigation model: pages, detail sub-pages and the current view.

use crate::icons::Icon;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    System,
    Bluetooth,
    Network,
    Personalisation,
    Desktop,
    Extensions,
    Apps,
    Accounts,
    Accessibility,
    Privacy,
    TimeLanguage,
    Compatibility,
    Updates,
    /// Advanced settings: system tweaks (own entry in the left menu).
    Advanced,
}

impl Page {
    // New pages go last: the index is saved in the Recently accessed file.
    pub const ALL: [Page; 14] = [
        Page::System,
        Page::Bluetooth,
        Page::Network,
        Page::Personalisation,
        Page::Desktop,
        Page::Extensions,
        Page::Apps,
        Page::Accounts,
        Page::Accessibility,
        Page::Privacy,
        Page::TimeLanguage,
        Page::Compatibility,
        Page::Updates,
        Page::Advanced,
    ];

    /// Left-menu order (differs from `ALL`, whose index is saved).
    pub const SIDEBAR: [Page; 14] = [
        Page::System,
        Page::Bluetooth,
        Page::Network,
        Page::Personalisation,
        Page::Desktop,
        Page::Extensions,
        Page::Apps,
        Page::Accounts,
        Page::Accessibility,
        Page::Privacy,
        Page::TimeLanguage,
        Page::Compatibility,
        Page::Advanced,
        Page::Updates,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::System => "System",
            Page::Bluetooth => "Bluetooth & devices",
            Page::Network => "Network & internet",
            Page::Personalisation => "Personalisation",
            Page::Desktop => "Desktop & windows",
            Page::Extensions => "Extensions",
            Page::Apps => "Apps",
            Page::Accounts => "Accounts",
            Page::Accessibility => "Accessibility",
            Page::Privacy => "Privacy & security",
            Page::TimeLanguage => "Time & language",
            Page::Compatibility => "Compatibility",
            Page::Updates => "Software updates",
            Page::Advanced => "Advanced settings",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Page::System => Icon::System,
            Page::Bluetooth => Icon::Bluetooth,
            Page::Network => Icon::Wifi,
            Page::Personalisation => Icon::Personalise,
            Page::Desktop => Icon::Display,
            Page::Extensions => Icon::Hub,
            Page::Apps => Icon::Apps,
            Page::Accounts => Icon::Accounts,
            Page::Accessibility => Icon::Accessibility,
            Page::Privacy => Icon::Shield,
            Page::TimeLanguage => Icon::Clock,
            Page::Compatibility => Icon::Compatibility,
            Page::Updates => Icon::Update,
            Page::Advanced => Icon::Sparkle,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Detail {
    Display,
    Sound,
    Notifications,
    Power,
    Storage,
    About,
    Pointer,
    Keyboard,
    DefaultApps,
    /// Network & internet > Advanced network settings (DNS).
    AdvancedNetwork,
    /// Advanced settings > one tweak group (index into `TWEAK_GROUPS`).
    TweakGroup(u8),
    /// Privacy & security > one security page (index into `SECURITY_PAGES`).
    Security(u8),
    /// One section of Desktop & windows (index into `desktop::SECTIONS`,
    /// the last one is Startup apps).
    Desk(u8),
}

impl Detail {
    /// Stable number for saved files (Desk sections are 100 + index).
    pub fn code(self) -> u16 {
        match self {
            Detail::Display => 0,
            Detail::Sound => 1,
            Detail::Notifications => 2,
            Detail::Power => 3,
            Detail::Storage => 4,
            Detail::About => 5,
            Detail::Pointer => 6,
            Detail::Keyboard => 7,
            Detail::DefaultApps => 8,
            Detail::AdvancedNetwork => 10,
            Detail::TweakGroup(i) => 200 + i as u16,
            Detail::Security(i) => 300 + i as u16,
            Detail::Desk(i) => 100 + i as u16,
        }
    }

    /// Own icon (the Desktop & windows sections use their page's).
    pub fn icon(self) -> Option<Icon> {
        Some(match self {
            Detail::Display => Icon::Display,
            Detail::Sound => Icon::Sound,
            Detail::Notifications => Icon::Bell,
            Detail::Power => Icon::Battery,
            Detail::Storage => Icon::Storage,
            Detail::About => Icon::Info,
            Detail::Pointer => Icon::Pointer,
            Detail::Keyboard => Icon::Keyboard,
            Detail::DefaultApps => Icon::Apps,
            Detail::AdvancedNetwork => Icon::Globe,
            Detail::TweakGroup(i) => TWEAK_GROUPS.get(i as usize)?.2,
            Detail::Security(i) => SECURITY_PAGES.get(i as usize)?.1,
            Detail::Desk(_) => return None,
        })
    }

    pub fn from_code(code: u16) -> Option<Detail> {
        Some(match code {
            0 => Detail::Display,
            1 => Detail::Sound,
            2 => Detail::Notifications,
            3 => Detail::Power,
            4 => Detail::Storage,
            5 => Detail::About,
            6 => Detail::Pointer,
            7 => Detail::Keyboard,
            8 => Detail::DefaultApps,
            10 => Detail::AdvancedNetwork,
            200..=206 => Detail::TweakGroup((code - 200) as u8),
            300..=304 => Detail::Security((code - 300) as u8),
            100..=199 => Detail::Desk((code - 100) as u8),
            _ => return None,
        })
    }

    pub fn title(self) -> &'static str {
        match self {
            Detail::Display => "Display",
            Detail::Sound => "Sound",
            Detail::Notifications => "Notifications",
            Detail::Power => "Power & battery",
            Detail::Storage => "Storage",
            Detail::About => "About",
            Detail::Pointer => "Mouse & touchpad",
            Detail::Keyboard => "Keyboard",
            Detail::DefaultApps => "Default applications",
            Detail::AdvancedNetwork => "Advanced network settings",
            Detail::TweakGroup(i) => TWEAK_GROUPS.get(i as usize).map_or("Tweaks", |g| g.1),
            Detail::Security(i) => SECURITY_PAGES.get(i as usize).map_or("Security", |g| g.0),
            Detail::Desk(i) => crate::desktop::section_name(i),
        }
    }
}

/// Security pages under Privacy & security: (title, icon, view key).
pub const SECURITY_PAGES: [(&str, Icon, &str); 5] = [
    ("Security overview", Icon::Shield, "security"),
    ("Firmware updates", Icon::Update, "security-firmware"),
    ("Camera access", Icon::Image, "security-camera"),
    ("Network access", Icon::Wifi, "security-network"),
    ("Virus scan", Icon::Search, "security-virus"),
];

/// Advanced settings groups: (Glint category id, title, icon, view key).
/// Order matches Glint's `TWEAK_CATS`.
pub const TWEAK_GROUPS: [(&str, &str, Icon, &str); 7] = [
    ("privacy", "Privacy", Icon::Shield, "tweaks-privacy"),
    (
        "performance",
        "Performance",
        Icon::Power,
        "tweaks-performance",
    ),
    ("updates", "Updates", Icon::Update, "tweaks-updates"),
    ("network", "Network", Icon::Globe, "tweaks-network"),
    ("services", "Services", Icon::System, "tweaks-services"),
    ("startup", "Startup", Icon::Clock, "tweaks-startup"),
    ("desktop", "Desktop", Icon::Display, "tweaks-desktop"),
];

impl Page {
    /// Sub-pages the left menu shows while this page is open, in order.
    /// Empty for a page without sub-pages.
    pub fn sub_items(self) -> &'static [(&'static str, Icon, View)] {
        match self {
            Page::System => &[
                ("Overview", Icon::System, View::Page(Page::System)),
                (
                    "Display",
                    Icon::Display,
                    View::Detail(Page::System, Detail::Display),
                ),
                (
                    "Sound",
                    Icon::Sound,
                    View::Detail(Page::System, Detail::Sound),
                ),
                (
                    "Notifications & actions",
                    Icon::Bell,
                    View::Detail(Page::System, Detail::Notifications),
                ),
                (
                    "Power & battery",
                    Icon::Battery,
                    View::Detail(Page::System, Detail::Power),
                ),
                (
                    "Storage",
                    Icon::Storage,
                    View::Detail(Page::System, Detail::Storage),
                ),
                (
                    "About",
                    Icon::Info,
                    View::Detail(Page::System, Detail::About),
                ),
            ],
            Page::Bluetooth => &[
                (
                    "Bluetooth & other devices",
                    Icon::Bluetooth,
                    View::Page(Page::Bluetooth),
                ),
                (
                    "Mouse & touchpad",
                    Icon::Pointer,
                    View::Detail(Page::Bluetooth, Detail::Pointer),
                ),
                (
                    "Keyboard",
                    Icon::Keyboard,
                    View::Detail(Page::Bluetooth, Detail::Keyboard),
                ),
            ],
            Page::Network => &[
                ("Status", Icon::Wifi, View::Page(Page::Network)),
                (
                    "Advanced network settings",
                    Icon::Globe,
                    View::Detail(Page::Network, Detail::AdvancedNetwork),
                ),
            ],
            Page::Desktop => &[
                (
                    "Multitasking",
                    Icon::Pointer,
                    View::Detail(Page::Desktop, Detail::Desk(0)),
                ),
                (
                    "Ubuntu Dock",
                    Icon::Apps,
                    View::Detail(Page::Desktop, Detail::Desk(1)),
                ),
                (
                    "Desktop icons",
                    Icon::Image,
                    View::Detail(Page::Desktop, Detail::Desk(2)),
                ),
                (
                    "Windows",
                    Icon::Display,
                    View::Detail(Page::Desktop, Detail::Desk(3)),
                ),
                (
                    "Fonts",
                    Icon::Keyboard,
                    View::Detail(Page::Desktop, Detail::Desk(4)),
                ),
                (
                    "Themes",
                    Icon::Personalise,
                    View::Detail(Page::Desktop, Detail::Desk(5)),
                ),
                (
                    "Mouse, keyboard and sound",
                    Icon::Sound,
                    View::Detail(Page::Desktop, Detail::Desk(6)),
                ),
                (
                    "Startup apps",
                    Icon::Power,
                    View::Detail(Page::Desktop, Detail::Desk(7)),
                ),
            ],
            Page::Apps => &[
                ("Apps & features", Icon::Apps, View::Page(Page::Apps)),
                (
                    "Default apps",
                    Icon::Check,
                    View::Detail(Page::Apps, Detail::DefaultApps),
                ),
            ],
            Page::Privacy => &[
                (
                    "Security & permissions",
                    Icon::Shield,
                    View::Page(Page::Privacy),
                ),
                (
                    "Camera access",
                    Icon::Image,
                    View::Detail(Page::Privacy, Detail::Security(2)),
                ),
                (
                    "Network access",
                    Icon::Wifi,
                    View::Detail(Page::Privacy, Detail::Security(3)),
                ),
                (
                    "Security",
                    Icon::Shield,
                    View::Detail(Page::Privacy, Detail::Security(0)),
                ),
                (
                    "Firmware updates",
                    Icon::Update,
                    View::Detail(Page::Privacy, Detail::Security(1)),
                ),
                (
                    "Virus scan",
                    Icon::Search,
                    View::Detail(Page::Privacy, Detail::Security(4)),
                ),
            ],
            Page::Advanced => &[
                ("Overview", Icon::Sparkle, View::Page(Page::Advanced)),
                (
                    "Privacy",
                    Icon::Shield,
                    View::Detail(Page::Advanced, Detail::TweakGroup(0)),
                ),
                (
                    "Performance",
                    Icon::Power,
                    View::Detail(Page::Advanced, Detail::TweakGroup(1)),
                ),
                (
                    "Updates",
                    Icon::Update,
                    View::Detail(Page::Advanced, Detail::TweakGroup(2)),
                ),
                (
                    "Network",
                    Icon::Globe,
                    View::Detail(Page::Advanced, Detail::TweakGroup(3)),
                ),
                (
                    "Services",
                    Icon::System,
                    View::Detail(Page::Advanced, Detail::TweakGroup(4)),
                ),
                (
                    "Startup",
                    Icon::Clock,
                    View::Detail(Page::Advanced, Detail::TweakGroup(5)),
                ),
                (
                    "Desktop",
                    Icon::Display,
                    View::Detail(Page::Advanced, Detail::TweakGroup(6)),
                ),
            ],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Page(Page),
    Detail(Page, Detail),
}

impl View {
    /// Whether the menu item `self` stands for the open view. A sub-page can
    /// be opened from more than one page.
    pub fn same(self, current: View) -> bool {
        match (self, current) {
            (View::Detail(_, a), View::Detail(_, b)) => a == b,
            (a, b) => a == b,
        }
    }

    /// Name shown in Recently accessed: the sub-page or the page.
    pub fn title(self) -> &'static str {
        match self {
            View::Detail(_, d) => d.title(),
            v => v.page().label(),
        }
    }

    /// Icon of the sub-page, else the page's icon.
    pub fn icon(self) -> Icon {
        match self {
            View::Detail(p, d) => d.icon().unwrap_or(p.icon()),
            v => v.page().icon(),
        }
    }

    /// Text form for the recently accessed file: `page N` or `detail N D`
    /// (N = index in `Page::ALL`, D = `Detail::code`).
    pub fn key(self) -> Option<String> {
        let index = |p: Page| Page::ALL.iter().position(|x| *x == p);
        match self {
            View::Page(p) => Some(format!("page {}", index(p)?)),
            View::Detail(p, d) => Some(format!("detail {} {}", index(p)?, d.code())),
        }
    }

    pub fn from_key(text: &str) -> Option<View> {
        let words: Vec<&str> = text.split_whitespace().collect();
        let page = |w: &str| Page::ALL.get(w.parse::<usize>().ok()?).copied();
        match words.as_slice() {
            ["page", n] => Some(View::Page(page(n)?)),
            ["detail", n, d] => Some(View::Detail(page(n)?, Detail::from_code(d.parse().ok()?)?)),
            _ => None,
        }
    }

    pub fn page(self) -> Page {
        match self {
            View::Page(p) => p,
            View::Detail(p, _) => p,
        }
    }

    pub(crate) fn salt(self) -> &'static str {
        match self {
            View::Page(Page::System) => "system",
            View::Page(Page::Bluetooth) => "bluetooth",
            View::Page(Page::Network) => "network",
            View::Page(Page::Personalisation) => "personalisation",
            View::Page(Page::Desktop) => "desktop",
            View::Page(Page::Extensions) => "extensions",
            View::Page(Page::Apps) => "apps",
            View::Page(Page::Accounts) => "accounts",
            View::Page(Page::Accessibility) => "accessibility",
            View::Page(Page::Privacy) => "privacy",
            View::Page(Page::TimeLanguage) => "time",
            View::Page(Page::Compatibility) => "compat",
            View::Page(Page::Updates) => "updates",
            View::Page(Page::Advanced) => "advanced",
            View::Detail(_, Detail::Display) => "display",
            View::Detail(_, Detail::Sound) => "sound",
            View::Detail(_, Detail::Notifications) => "notifications",
            View::Detail(_, Detail::Power) => "power",
            View::Detail(_, Detail::Storage) => "storage",
            View::Detail(_, Detail::About) => "about",
            View::Detail(_, Detail::Pointer) => "pointer",
            View::Detail(_, Detail::Keyboard) => "keyboard",
            View::Detail(_, Detail::DefaultApps) => "default-apps",
            View::Detail(_, Detail::AdvancedNetwork) => "advanced-network",
            View::Detail(_, Detail::TweakGroup(i)) => {
                TWEAK_GROUPS.get(i as usize).map_or("tweaks", |g| g.3)
            }
            View::Detail(_, Detail::Security(i)) => {
                SECURITY_PAGES.get(i as usize).map_or("security", |g| g.2)
            }
            View::Detail(_, Detail::Desk(i)) => crate::desktop::section_key(i),
        }
    }
}
