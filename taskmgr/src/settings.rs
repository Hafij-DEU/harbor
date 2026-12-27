use super::*;
use performance::gb;
fn card(parent: &gtk::Box, img: &str, title: &str, hint: &str) -> gtk::Box {
    let line = boxy(Horizontal, 14, "hb-card");
    line.append(&icon(img));
    let text = grow(col(1));
    text.set_valign(Align::Center);
    text.append(&clip(label(title, "hb-card-title")));
    if !hint.is_empty() {
        text.append(&clip(label(hint, "hb-card-sub")))
    }
    line.append(&text);
    parent.append(&line);
    line
}
fn section(parent: &gtk::Box, title: &str) {
    let l = label(title, "heading");
    l.set_margin_top(12);
    l.set_margin_bottom(5);
    parent.append(&l)
}
fn bar(p: f64) -> gtk::ProgressBar {
    let b = gtk::ProgressBar::new();
    b.add_css_class("hb-tm-bar");
    b.set_fraction(p.clamp(0., 1.));
    if p >= 0.9 {
        b.add_css_class("hb-tm-bar-warn")
    }
    b
}
fn options(values: &[&str], selected: &str, f: impl Fn(String) + 'static) -> gtk::DropDown {
    let d = gtk::DropDown::from_strings(values);
    d.set_valign(Align::Center);
    d.set_selected(values.iter().position(|v| *v == selected).unwrap_or(0) as u32);
    d.connect_selected_notify(move |d| {
        if let Some(i) = d.selected_item().and_downcast::<gtk::StringObject>() {
            f(i.string().to_string())
        }
    });
    d
}
impl View {
    pub fn settings(self: &Rc<Self>, s: &App) {
        let c = col(3);
        pad(&c, 20, 6);
        self.content.append(&c);
        if s.sub != "optimization" {
            section(&c, "General");
            for (key, title, opts) in [
                (
                    "start_page",
                    "Default start page",
                    PAGES.iter().map(|p| p.0).collect(),
                ),
                (
                    "interval",
                    "Real time update speed",
                    vec!["High", "Normal", "Low", "Paused"],
                ),
                ("colors", "Colours", vec!["colorful", "normal"]),
                (
                    "glass",
                    "Glass",
                    glass::CHOICES.iter().map(|c| c.1).collect(),
                ),
            ] {
                let w = Rc::downgrade(self);
                if key == "colors" {
                    section(&c, "Other options");
                    card(
                        &c,
                        "display-brightness-symbolic",
                        "App theme",
                        "Follows the system light or dark style",
                    );
                }
                let (img, hint) = match key {
                    "start_page" => ("go-home-symbolic", "The page Reefora Tasks opens on"),
                    "interval" => (
                        "power-profile-balanced-symbolic",
                        "How often the numbers and graphs refresh",
                    ),
                    "colors" => (
                        "applications-graphics-symbolic",
                        "Colourful uses a colour per device. Normal follows the accent colour.",
                    ),
                    _ => (
                        "weather-clear-night-symbolic",
                        "The look of cards and lists. Reefora Settings can change it too",
                    ),
                };
                let current = t(&s.cfg[key]);
                let current = match glass::CHOICES.iter().find(|c| c.0 == current) {
                    Some(c) if key == "glass" => c.1,
                    _ => current,
                };
                card(&c, img, title, hint).append(&options(&opts, current, move |value| {
                    if let Some(v) = w.upgrade() {
                        let mut s = v.state.borrow_mut();
                        s.cfg[key] = json!(value);
                        s.next = Instant::now();
                        if key == "glass" {
                            let choice = glass::CHOICES
                                .iter()
                                .find(|c| c.1 == value)
                                .map_or("global", |c| c.0);
                            s.cfg[key] = json!(choice);
                            let path = glass::path();
                            let text = glass::with_choice(&read(&path), choice);
                            if let Err(e) = write(&path, &text, false) {
                                s.msg = e
                            }
                            style(&v.css, &s.cfg)
                        }
                        s.save_cfg();
                        drop(s);
                        v.layout()
                    }
                }))
            }
            for (key, name) in [
                ("full_name", "Show full account name"),
                ("group_by_type", "Group processes by type"),
                ("notify_memory", "Warn when memory use is high"),
            ] {
                if key == "notify_memory" {
                    section(&c, "Notifications")
                }
                let sw = gtk::Switch::builder()
                    .valign(Align::Center)
                    .active(s.cfg[key] == true)
                    .build();
                let w = Rc::downgrade(self);
                sw.connect_active_notify(move |sw| {
                    if let Some(v) = w.upgrade() {
                        let mut s = v.state.borrow_mut();
                        s.cfg[key] = json!(sw.is_active());
                        s.save_cfg()
                    }
                });
                let (img, hint) = match key {
                    "full_name" => (
                        "avatar-default-symbolic",
                        "Users and Details show the full name",
                    ),
                    "group_by_type" => (
                        "view-grid-symbolic",
                        "Apps, background and system processes",
                    ),
                    _ => (
                        "dialog-warning-symbolic",
                        "A notification that opens Memory Sweep, at most every 10 minutes",
                    ),
                };
                card(&c, img, name, hint).append(&sw)
            }
            let spin = gtk::SpinButton::with_range(50., 100., 1.);
            spin.set_valign(Align::Center);
            spin.set_value(f(&s.cfg["notify_at"]));
            let w = Rc::downgrade(self);
            spin.connect_value_changed(move |b| {
                if let Some(v) = w.upgrade() {
                    let mut s = v.state.borrow_mut();
                    s.cfg["notify_at"] = json!(b.value_as_int());
                    s.save_cfg()
                }
            });
            card(
                &c,
                "dialog-warning-symbolic",
                "Memory warning threshold",
                "Percentage of physical memory in use",
            )
            .append(&spin)
        } else {
            c.append(
                &self.btn("go-previous-symbolic", "All settings", true, |v| {
                    v.go("settings")
                }),
            )
        }
        section(&c, "Memory optimization");
        let note = label(
            "zram keeps swap in RAM, compressed, so it stays fast. A swap file on disk catches what does not fit. zswap compresses pages on their way to the swap file.",
            "hb-tm-sweep-intro",
        );
        note.set_wrap(true);
        c.append(&note);
        let w = Rc::downgrade(self);
        card(
            &c,
            "drive-harddisk-symbolic",
            "zram-tools",
            "Sets up zram at every start",
        )
        .append(&options(
            &["Keep", "install", "reinstall", "remove"],
            &s.tools,
            move |value| {
                if let Some(v) = w.upgrade() {
                    v.state.borrow_mut().tools = if value == "Keep" {
                        String::new()
                    } else {
                        value
                    }
                }
            },
        ));
        for (i, (title, desc, unit)) in [
            ("zram size", "0 turns zram off.", "% of RAM"),
            (
                "Swap file size",
                "A replacement is prepared before switching.",
                "GB",
            ),
            (
                "zswap",
                "Compresses pages before they reach the swap file.",
                "",
            ),
            (
                "Swappiness",
                "How early the kernel moves idle pages to swap.",
                "",
            ),
            (
                "Cache pressure",
                "How quickly the kernel drops cached file and folder names.",
                "",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let (_, val, min, max) = s.settings[i];
            let row = card(
                &c,
                [
                    "computer-symbolic",
                    "drive-harddisk-symbolic",
                    "media-flash-symbolic",
                    "speedometer-symbolic",
                    "view-refresh-symbolic",
                ][i],
                title,
                desc,
            );
            let w = Rc::downgrade(self);
            if i == 2 {
                let sw = gtk::Switch::builder()
                    .active(val == 1)
                    .valign(Align::Center)
                    .build();
                sw.connect_active_notify(move |sw| {
                    if let Some(v) = w.upgrade() {
                        v.state.borrow_mut().settings[i].1 = i32::from(sw.is_active())
                    }
                });
                row.append(&sw)
            } else {
                let spin = gtk::SpinButton::with_range(min.into(), max.into(), 1.);
                spin.set_value(val.into());
                spin.set_valign(Align::Center);
                spin.add_css_class("hb-spin");
                spin.connect_value_changed(move |spin| {
                    if let Some(v) = w.upgrade() {
                        v.state.borrow_mut().settings[i].1 = spin.value_as_int()
                    }
                });
                row.append(&spin);
                row.append(&label(unit, "hb-tm-unit"))
            }
            if i == 0 {
                let w = Rc::downgrade(self);
                card(
                    &c,
                    "text-x-generic-symbolic",
                    "Compression",
                    "zstd packs more into RAM. lz4 is faster.",
                )
                .append(&options(&["lz4", "zstd", "lzo-rle"], &s.algo, move |a| {
                    if let Some(v) = w.upgrade() {
                        v.state.borrow_mut().algo = a
                    }
                }))
            }
        }
        let apply = card(
            &c,
            "security-high-symbolic",
            "Review changes",
            "Changes require your administrator password and persist after restart.",
        );
        apply.append(&self.btn("", "Reset to defaults", true, |v| {
            let mut s = v.state.borrow_mut();
            for (item, value) in s.settings.iter_mut().zip([50, 4, 0, 60, 100]) {
                item.1 = value
            }
            s.algo = "zstd".into();
            drop(s);
            v.render()
        }));
        apply.append(&self.btn("", "Discard changes", true, |v| {
            v.state.borrow_mut().read_tuning();
            v.render()
        }));
        let b = self.btn("", "Apply", true, |v| {
            let mut s = v.state.borrow_mut();
            let mut cmd = vec!["pkexec".into(), "/usr/libexec/harbor/harbor-swap".into()];
            if !s.tools.is_empty() {
                cmd.push(format!("tools={}", s.tools))
            }
            cmd.extend(s.params().into_iter().filter(|a| !s.original.contains(a)));
            if cmd.len() == 2 {
                s.msg = "No changes yet".into();
                return;
            }
            drop(s);
            v.confirm(
                &format!("Apply these system-wide changes?\n{}", cmd[2..].join("\n")),
                Action::Command(cmd),
            )
        });
        b.add_css_class("suggested-action");
        apply.append(&b);
        section(&c, "About");
        card(
            &c,
            "document-open-recent-symbolic",
            "What’s new",
            "Recent Reefora Tasks updates",
        )
        .append(&self.btn("go-next-symbolic", "", true, |v| v.news()));
        let daily = gtk::Switch::builder()
            .active(update_prompt::source().enabled())
            .valign(gtk::Align::Center)
            .build();
        daily.connect_active_notify(|w| update_prompt::source().set_enabled(w.is_active()));
        card(
            &c,
            "software-update-available-symbolic",
            "Check for new versions",
            "Once a day; a new version installs only when you press Update",
        )
        .append(&daily);
        card(
            &c,
            "view-refresh-symbolic",
            "Check now",
            "Look for a newer Reefora Tasks",
        )
        .append(&self.btn("go-next-symbolic", "", true, |v| v.check_updates(true)));
        card(&c, "help-about-symbolic", "About Reefora Tasks", VERSION).append(&self.btn(
            "go-next-symbolic",
            "",
            true,
            |v| {
                adw::AboutDialog::builder()
                    .application_name("Reefora Tasks")
                    .application_icon(ID)
                    .developer_name("Md. Hafijur Rahman")
                    .version(VERSION)
                    .website("https://github.com/Hafij-DEU/harbor")
                    .build()
                    .present(Some(&v.win))
            },
        ))
    }
    pub fn sweep(self: &Rc<Self>, s: &App) {
        let c = col(4);
        pad(&c, 20, 0);
        self.content.append(&c);
        let r = &s.report;
        let arr = |k: &str| r[k].as_array().into_iter().flatten();
        let pct = f(&r["ram"]["used"]) / f(&r["ram"]["total"]).max(1.);
        c.append(&label("See what fills your memory, then end it or remove it. Unsaved work in an app you end may be lost.","hb-tm-sweep-intro"));
        let hero = boxy(Vertical, 6, "hb-tm-sweep-hero");
        let line = h(10);
        let a = col(1);
        a.append(&label("Memory in use", "hb-tm-sweep-tile-title"));
        a.append(&label(&gb(n(&r["ram"]["used"])), "hb-tm-sweep-big"));
        line.append(&a);
        line.append(&grow(label(
            &format!("of {}  ·  {:.0}%", gb(n(&r["ram"]["total"])), pct * 100.),
            "hb-tm-sweep-of",
        )));
        line.append(&if pct < 0.9 {
            label("●  Running smoothly", "hb-tm-ok")
        } else {
            label("●  High memory use", "hb-tm-warn-text")
        });
        hero.append(&line);
        hero.append(&bar(pct));
        c.append(&hero);
        let tiles = h(8);
        pad(&tiles, 0, 8);
        tiles.set_homogeneous(true);
        c.append(&tiles);
        let z: u64 = arr("zram").map(|a| n(&a["stored"])).sum();
        let mem: u64 = arr("zram").map(|a| n(&a["ram"])).sum();
        let folders: u64 = arr("ram_folders").map(|a| n(&a["used"])).sum();
        let swaps = read("/proc/swaps");
        let disk = |zram: bool, i: usize| {
            swaps
                .lines()
                .skip(1)
                .filter(|l| l.contains("zram") == zram)
                .filter_map(|l| l.split_whitespace().nth(i))
                .map(num)
                .sum::<u64>()
                * 1024
        };
        for (title, val, total, hint) in [
            (
                "Compressed memory (zram)",
                z,
                disk(true, 2),
                format!("{} of RAM", size(mem)),
            ),
            (
                "Swap on disk",
                disk(false, 3),
                disk(false, 2),
                "Disk-backed swap".into(),
            ),
            (
                "Files in memory",
                folders,
                arr("ram_folders").map(|a| n(&a["size"])).sum(),
                arr("ram_folders")
                    .map(|a| format!("{} {}", t(&a["path"]), size(n(&a["used"]))))
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
        ] {
            let b = grow(boxy(Vertical, 6, "hb-tm-sweep-tile"));
            b.append(&clip(label(title, "hb-tm-sweep-tile-title")));
            b.append(&label(
                &if title == "Files in memory" {
                    size(val)
                } else {
                    format!("{} of {}", gb(val), gb(total))
                },
                "hb-tm-sweep-tile-value",
            ));
            b.append(&bar(val as f64 / total.max(1) as f64));
            b.append(&clip(label(&hint, "hb-tm-note")));
            tiles.append(&b)
        }
        if s.sub != "apps" {
            c.append(&self.btn("go-previous-symbolic", "All memory", true, |v| {
                v.go("sweep")
            }))
        }
        if s.sub != "files" {
            section(&c, &format!("Suggestions ({})", arr("tips").count()));
            for a in arr("tips").take(if s.sub == "suggestions" {
                usize::MAX
            } else {
                3
            }) {
                let page = t(&a["page"]).to_owned();
                let key = t(&a["key"]).to_owned();
                card(
                    &c,
                    "view-grid-symbolic",
                    t(&a["text"]),
                    "Review before closing anything.",
                )
                .append(&self.btn("", "Review", true, move |v| {
                    v.go(&format!("sweep:{page}"));
                    v.search.set_text(&key)
                }))
            }
            section(&c, "Apps using the most memory");
            for a in arr("apps").filter(|a| t(&a["title"]).to_lowercase().contains(&s.q)) {
                let name = t(&a["title"]);
                let row = card(
                    &c,
                    "application-x-executable",
                    name,
                    &format!(
                        "{} processes  ·  {} in swap",
                        n(&a["processes"]),
                        size(n(&a["swap"]))
                    ),
                );
                row.append(&label(&size(n(&a["ram"])), "hb-tm-sweep-size"));
                let ps: Vec<_> = s
                    .model
                    .procs
                    .values()
                    .filter(|p| p.name == name)
                    .cloned()
                    .collect();
                row.append(&self.btn("", "End", a["locked"] == false, move |v| {
                    v.ask("End task", ps.clone())
                }));
                for extra in a["extras"].as_array().into_iter().flatten() {
                    if let Some(p) = s.model.procs.get(&(n(&extra["pid"]) as u32)).cloned() {
                        card(
                            &c,
                            "go-next-symbolic",
                            t(&extra["note"]),
                            &format!("PID {} · {}", p.pid, size(n(&extra["ram"]))),
                        )
                        .append(&self.btn(
                            "",
                            "End copy",
                            extra["locked"] == false,
                            move |v| v.ask("End process tree", vec![p.clone()]),
                        ))
                    }
                }
            }
        }
        section(&c, "Files held in memory");
        let unused: Vec<_> = s
            .items
            .iter()
            .filter(|i| i.own && !i.busy && i.path.to_string_lossy().to_lowercase().contains(&s.q))
            .cloned()
            .collect();
        let actions = h(8);
        actions.append(
            &self.btn("", "Remove all unused", !unused.is_empty(), move |v| {
                let names = unused
                    .iter()
                    .take(4)
                    .map(|i| i.path.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                let total = unused.iter().map(|i| i.bytes).sum();
                v.confirm(
                    &format!(
                        "Permanently remove {} unused items ({})?\n{}{}",
                        unused.len(),
                        size(total),
                        names,
                        if unused.len() > 4 { "\n…" } else { "" }
                    ),
                    Action::Files(unused.clone()),
                )
            }),
        );
        c.append(&actions);
        if s.folder.is_some() {
            c.append(
                &self.btn("go-up-symbolic", "Back to RAM folders", true, |v| {
                    let mut s = v.state.borrow_mut();
                    s.folder = None;
                    s.next = Instant::now()
                }),
            )
        }
        if s.items.is_empty() {
            c.append(&label("No files found in RAM folders.", "hb-tm-note"))
        }
        for i in s
            .items
            .iter()
            .filter(|i| i.path.to_string_lossy().to_lowercase().contains(&s.q))
        {
            let path = i.path.clone();
            let row = card(
                &c,
                "folder-symbolic",
                &path.display().to_string(),
                if i.busy {
                    "Protected or in use"
                } else if !i.own {
                    "Owned by another user"
                } else {
                    "Temporary storage"
                },
            );
            row.append(&label(&size(i.bytes), "hb-tm-sweep-size"));
            if path.is_dir() && !path.is_symlink() {
                row.append(&self.btn("", "Browse", true, move |v| {
                    let mut s = v.state.borrow_mut();
                    s.folder = Some(path.clone());
                    s.next = Instant::now()
                }))
            }
            let item = i.clone();
            row.append(&self.btn("", "Remove", i.own && !i.busy, move |v| {
                v.confirm(
                    &format!("Permanently remove {}?", item.path.display()),
                    Action::Files(vec![item.clone()]),
                )
            }))
        }
    }
}
