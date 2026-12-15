//! The table of every Desktop & windows option: section, gsettings key, row kind.

use eframe::egui::Ui;

use super::*;
use crate::app::App;
use crate::icons::Icon;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Bool,
    /// Switch shown as the opposite of the stored value.
    BoolInverted,
    Choice(&'static [(&'static str, &'static str)]),
    Int(i64, i64, i64),
    Font,
    Theme(ThemeKind),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThemeKind {
    Gtk,
    Icons,
    Cursor,
}

pub(crate) struct Item {
    pub(crate) section: &'static str,
    pub(crate) icon: Icon,
    pub(crate) title: &'static str,
    pub(crate) sub: &'static str,
    pub(crate) schema: &'static str,
    pub(crate) key: &'static str,
    pub(crate) kind: Kind,
}

pub(crate) const TITLE_ACTIONS: &[(&str, &str)] = &[
    ("toggle-maximize", "Maximize"),
    ("minimize", "Minimize"),
    ("lower", "Send to back"),
    ("menu", "Window menu"),
    ("none", "Nothing"),
];

/// Section names, then "Startup apps" (index 7). Each one is a page of its
/// own in the Windows 10 sidebar.
pub fn section_name(index: u8) -> &'static str {
    match index as usize {
        i if i < SECTIONS.len() => SECTIONS[i],
        _ => "Startup apps",
    }
}

pub fn section_key(index: u8) -> &'static str {
    pub(crate) const KEYS: [&str; 8] = [
        "desk-multitasking",
        "desk-dock",
        "desk-icons",
        "desk-windows",
        "desk-fonts",
        "desk-themes",
        "desk-input",
        "desk-startup",
    ];
    KEYS.get(index as usize).copied().unwrap_or("desk-startup")
}

/// One section of Desktop & windows on its own page.
pub fn desktop_section(app: &mut App, ui: &mut Ui, index: u8) {
    show(app, ui, Some(index as usize));
}

pub fn desktop_page(app: &mut App, ui: &mut Ui) {
    show(app, ui, None);
}

pub(crate) const SECTIONS: [&str; 7] = [
    "Multitasking",
    "Ubuntu Dock",
    "Desktop icons",
    "Windows",
    "Fonts",
    "Themes",
    "Mouse, keyboard and sound",
];

pub(crate) const ITEMS: &[Item] = &[
    // Multitasking (Ubuntu Settings)
    Item {
        section: "Multitasking",
        icon: Icon::Pointer,
        title: "Hot corner",
        sub: "Touch the top-left corner to open the overview",
        schema: "org.gnome.desktop.interface",
        key: "enable-hot-corners",
        kind: Kind::Bool,
    },
    Item {
        section: "Multitasking",
        icon: Icon::Display,
        title: "Active screen edges",
        sub: "Drag windows to the screen edges to tile them",
        schema: "org.gnome.mutter",
        key: "edge-tiling",
        kind: Kind::Bool,
    },
    Item {
        section: "Multitasking",
        icon: Icon::Apps,
        title: "Dynamic workspaces",
        sub: "Add and remove workspaces as you need them",
        schema: "org.gnome.mutter",
        key: "dynamic-workspaces",
        kind: Kind::Bool,
    },
    Item {
        section: "Multitasking",
        icon: Icon::Apps,
        title: "Number of workspaces",
        sub: "Used when dynamic workspaces are off",
        schema: "org.gnome.desktop.wm.preferences",
        key: "num-workspaces",
        kind: Kind::Int(1, 12, 1),
    },
    Item {
        section: "Multitasking",
        icon: Icon::Display,
        title: "Workspaces on the main display only",
        sub: "Other displays keep their windows when you switch",
        schema: "org.gnome.mutter",
        key: "workspaces-only-on-primary",
        kind: Kind::Bool,
    },
    Item {
        section: "Multitasking",
        icon: Icon::Apps,
        title: "Alt+Tab shows this workspace only",
        sub: "Leave off to switch between apps on every workspace",
        schema: "org.gnome.shell.app-switcher",
        key: "current-workspace-only",
        kind: Kind::Bool,
    },
    // Ubuntu Dock
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Apps,
        title: "Auto-hide the dock",
        sub: "The dock hides when a window touches it",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "dock-fixed",
        kind: Kind::BoolInverted,
    },
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Display,
        title: "Panel mode",
        sub: "Stretch the dock across the screen edge",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "extend-height",
        kind: Kind::Bool,
    },
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Apps,
        title: "Icon size",
        sub: "Largest size of dock icons, in pixels",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "dash-max-icon-size",
        kind: Kind::Int(16, 64, 2),
    },
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Display,
        title: "Position on screen",
        sub: "Edge of the screen the dock sits on",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "dock-position",
        kind: Kind::Choice(&[("LEFT", "Left"), ("BOTTOM", "Bottom"), ("RIGHT", "Right")]),
    },
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Pointer,
        title: "Click action",
        sub: "What clicking a running app does",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "click-action",
        kind: Kind::Choice(&[
            ("focus-or-previews", "Focus or show previews"),
            ("minimize", "Minimize"),
            ("previews", "Show previews"),
            ("cycle-windows", "Cycle windows"),
            ("focus-minimize-or-previews", "Focus, minimize or previews"),
        ]),
    },
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Display,
        title: "Show on all displays",
        sub: "One dock on every monitor",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "multi-monitor",
        kind: Kind::Bool,
    },
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Trash,
        title: "Show Trash",
        sub: "Trash icon in the dock",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "show-trash",
        kind: Kind::Bool,
    },
    Item {
        section: "Ubuntu Dock",
        icon: Icon::Storage,
        title: "Show volumes and devices",
        sub: "Mounted drives in the dock",
        schema: "org.gnome.shell.extensions.dash-to-dock",
        key: "show-mounts",
        kind: Kind::Bool,
    },
    // Desktop icons
    Item {
        section: "Desktop icons",
        icon: Icon::Storage,
        title: "Show the Home folder",
        sub: "Home icon on the desktop",
        schema: "org.gnome.shell.extensions.ding",
        key: "show-home",
        kind: Kind::Bool,
    },
    Item {
        section: "Desktop icons",
        icon: Icon::Trash,
        title: "Show Trash",
        sub: "Trash icon on the desktop",
        schema: "org.gnome.shell.extensions.ding",
        key: "show-trash",
        kind: Kind::Bool,
    },
    Item {
        section: "Desktop icons",
        icon: Icon::Image,
        title: "Icon size",
        sub: "Size of desktop icons",
        schema: "org.gnome.shell.extensions.ding",
        key: "icon-size",
        kind: Kind::Choice(&[
            ("tiny", "Tiny"),
            ("small", "Small"),
            ("standard", "Standard"),
            ("large", "Large"),
        ]),
    },
    Item {
        section: "Desktop icons",
        icon: Icon::Display,
        title: "New icons start at",
        sub: "Corner where new desktop icons appear",
        schema: "org.gnome.shell.extensions.ding",
        key: "start-corner",
        kind: Kind::Choice(&[
            ("top-left", "Top left"),
            ("top-right", "Top right"),
            ("bottom-left", "Bottom left"),
            ("bottom-right", "Bottom right"),
        ]),
    },
    // Windows (Tweaks)
    Item {
        section: "Windows",
        icon: Icon::Apps,
        title: "Title bar buttons",
        sub: "Buttons and their side",
        schema: "org.gnome.desktop.wm.preferences",
        key: "button-layout",
        kind: Kind::Choice(&[
            (
                "appmenu:minimize,maximize,close",
                "Minimize, maximize, close (right)",
            ),
            ("appmenu:close", "Close only (right)"),
            ("appmenu:minimize,close", "Minimize, close (right)"),
            (
                "close,minimize,maximize:appmenu",
                "Close, minimize, maximize (left)",
            ),
        ]),
    },
    Item {
        section: "Windows",
        icon: Icon::Pointer,
        title: "Double-click the title bar",
        sub: "Action on a title bar double-click",
        schema: "org.gnome.desktop.wm.preferences",
        key: "action-double-click-titlebar",
        kind: Kind::Choice(TITLE_ACTIONS),
    },
    Item {
        section: "Windows",
        icon: Icon::Pointer,
        title: "Middle-click the title bar",
        sub: "Action on a title bar middle click",
        schema: "org.gnome.desktop.wm.preferences",
        key: "action-middle-click-titlebar",
        kind: Kind::Choice(TITLE_ACTIONS),
    },
    Item {
        section: "Windows",
        icon: Icon::Pointer,
        title: "Right-click the title bar",
        sub: "Action on a title bar right click",
        schema: "org.gnome.desktop.wm.preferences",
        key: "action-right-click-titlebar",
        kind: Kind::Choice(TITLE_ACTIONS),
    },
    Item {
        section: "Windows",
        icon: Icon::Pointer,
        title: "Window focus",
        sub: "How a window becomes active",
        schema: "org.gnome.desktop.wm.preferences",
        key: "focus-mode",
        kind: Kind::Choice(&[
            ("click", "Click to focus"),
            ("sloppy", "Focus on hover"),
            ("mouse", "Focus follows mouse"),
        ]),
    },
    Item {
        section: "Windows",
        icon: Icon::Display,
        title: "Centre new windows",
        sub: "Open windows in the middle of the screen",
        schema: "org.gnome.mutter",
        key: "center-new-windows",
        kind: Kind::Bool,
    },
    Item {
        section: "Windows",
        icon: Icon::Apps,
        title: "Attach dialogs to their window",
        sub: "Dialogs move with the window that opened them",
        schema: "org.gnome.mutter",
        key: "attach-modal-dialogs",
        kind: Kind::Bool,
    },
    Item {
        section: "Windows",
        icon: Icon::Keyboard,
        title: "Window action key",
        sub: "Hold it and drag to move a window anywhere",
        schema: "org.gnome.desktop.wm.preferences",
        key: "mouse-button-modifier",
        kind: Kind::Choice(&[("<Super>", "Super"), ("<Alt>", "Alt"), ("", "Off")]),
    },
    Item {
        section: "Windows",
        icon: Icon::Pointer,
        title: "Resize with the right button",
        sub: "Action key + right drag resizes a window",
        schema: "org.gnome.desktop.wm.preferences",
        key: "resize-with-right-button",
        kind: Kind::Bool,
    },
    // Fonts
    Item {
        section: "Fonts",
        icon: Icon::Keyboard,
        title: "Interface text",
        sub: "Menus, buttons and labels",
        schema: "org.gnome.desktop.interface",
        key: "font-name",
        kind: Kind::Font,
    },
    Item {
        section: "Fonts",
        icon: Icon::Keyboard,
        title: "Document text",
        sub: "Text in documents",
        schema: "org.gnome.desktop.interface",
        key: "document-font-name",
        kind: Kind::Font,
    },
    Item {
        section: "Fonts",
        icon: Icon::Keyboard,
        title: "Monospace text",
        sub: "Terminals and code",
        schema: "org.gnome.desktop.interface",
        key: "monospace-font-name",
        kind: Kind::Font,
    },
    Item {
        section: "Fonts",
        icon: Icon::Display,
        title: "Hinting",
        sub: "Fit letters to the pixel grid",
        schema: "org.gnome.desktop.interface",
        key: "font-hinting",
        kind: Kind::Choice(&[
            ("none", "None"),
            ("slight", "Slight"),
            ("medium", "Medium"),
            ("full", "Full"),
        ]),
    },
    Item {
        section: "Fonts",
        icon: Icon::Display,
        title: "Antialiasing",
        sub: "Smooth font edges",
        schema: "org.gnome.desktop.interface",
        key: "font-antialiasing",
        kind: Kind::Choice(&[
            ("grayscale", "Standard (greyscale)"),
            ("rgba", "Subpixel (for LCD screens)"),
            ("none", "None"),
        ]),
    },
    // Themes
    Item {
        section: "Themes",
        icon: Icon::Personalise,
        title: "Legacy apps",
        sub: "Theme of GTK 3 applications",
        schema: "org.gnome.desktop.interface",
        key: "gtk-theme",
        kind: Kind::Theme(ThemeKind::Gtk),
    },
    Item {
        section: "Themes",
        icon: Icon::Image,
        title: "Icons",
        sub: "Icon theme of the desktop and apps",
        schema: "org.gnome.desktop.interface",
        key: "icon-theme",
        kind: Kind::Theme(ThemeKind::Icons),
    },
    Item {
        section: "Themes",
        icon: Icon::Pointer,
        title: "Cursor",
        sub: "Mouse pointer theme",
        schema: "org.gnome.desktop.interface",
        key: "cursor-theme",
        kind: Kind::Theme(ThemeKind::Cursor),
    },
    // Mouse, keyboard and sound (Tweaks)
    Item {
        section: "Mouse, keyboard and sound",
        icon: Icon::Keyboard,
        title: "Overview key",
        sub: "Key that opens the overview",
        schema: "org.gnome.mutter",
        key: "overlay-key",
        kind: Kind::Choice(&[("Super_L", "Left Super"), ("Super_R", "Right Super")]),
    },
    Item {
        section: "Mouse, keyboard and sound",
        icon: Icon::Pointer,
        title: "Middle-click paste",
        sub: "Paste the selected text with the middle button",
        schema: "org.gnome.desktop.interface",
        key: "gtk-enable-primary-paste",
        kind: Kind::Bool,
    },
    Item {
        section: "Mouse, keyboard and sound",
        icon: Icon::Pointer,
        title: "Mouse acceleration",
        sub: "How the pointer speeds up",
        schema: "org.gnome.desktop.peripherals.mouse",
        key: "accel-profile",
        kind: Kind::Choice(&[
            ("default", "Default"),
            ("adaptive", "Adaptive"),
            ("flat", "Flat (none)"),
        ]),
    },
    Item {
        section: "Mouse, keyboard and sound",
        icon: Icon::Sound,
        title: "Over-amplification",
        sub: "Allow volume above 100%",
        schema: "org.gnome.desktop.sound",
        key: "allow-volume-above-100-percent",
        kind: Kind::Bool,
    },
];
