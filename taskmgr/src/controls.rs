use super::*;
impl View {
    pub fn btn(
        self: &Rc<Self>,
        img: &str,
        title: &str,
        on: bool,
        cb: impl Fn(&Rc<Self>) + 'static,
    ) -> gtk::Button {
        let b = gtk::Button::new();
        b.set_valign(Align::Center);
        if img.is_empty() {
            b.add_css_class("hb-plain")
        }
        let line = h(8);
        if !img.is_empty() {
            line.append(&icon(img));
            b.add_css_class("hb-tool")
        }
        if !title.is_empty() {
            line.append(&label(title, ""))
        }
        b.set_child(Some(&line));
        b.set_sensitive(on);
        let w = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            if let Some(v) = w.upgrade() {
                v.context.popdown();
                cb(&v)
            }
        });
        b
    }
    pub fn refresh_tools(self: &Rc<Self>) {
        let s = self.state.borrow();
        clear(&self.head);
        self.head
            .append(&grow(clip(label(PAGES[s.page].1, "hb-tm-page-title"))));
        self.tools(&s)
    }
    pub fn tools(self: &Rc<Self>, s: &App) {
        let has = !s.selected.is_empty();
        let selected = !self.selected.borrow().is_empty();
        let add = |img: &str, name: &'static str, on| {
            let b = self.btn(
                img,
                if self.compact.get() { "" } else { name },
                on,
                move |v| v.action(name),
            );
            b.set_tooltip_text(Some(name));
            self.head.append(&b)
        };
        match s.page {
            0 | 6 => {
                add("tab-new-symbolic", "Run new task", true);
                add("process-stop-symbolic", "End task", has);
                if s.page == 0 {
                    add("emoji-nature-symbolic", "Efficiency mode", has);
                    add("view-reveal-symbolic", "View", true)
                } else {
                    add("emoji-nature-symbolic", "Efficiency mode", has)
                }
            }
            1 => add("edit-copy-symbolic", "Copy", true),
            2 => {
                add("view-refresh-symbolic", "Refresh", true);
                add("emblem-system-symbolic", "Memory optimization", true)
            }
            3 => add("edit-delete-symbolic", "Delete usage history", true),
            4 => {
                add(
                    "list-add-symbolic",
                    if s.alt { "Back" } else { "Add startup app" },
                    true,
                );
                add(
                    "object-select-symbolic",
                    if s.alt {
                        "Add"
                    } else if s
                        .list
                        .iter()
                        .any(|a| a["path"] == *self.selected.borrow() && a["enabled"] == true)
                    {
                        "Disable"
                    } else {
                        "Enable"
                    },
                    selected,
                );
                add("dialog-information-symbolic", "Properties", selected);
                add("view-refresh-symbolic", "Refresh", true)
            }
            5 => add("process-stop-symbolic", "End task", has),
            7 => {
                add("media-playback-start-symbolic", "Start", selected);
                add("media-playback-stop-symbolic", "Stop", selected);
                add("view-refresh-symbolic", "Restart", selected);
                add("view-refresh-symbolic", "Refresh", true)
            }
            _ => {}
        }
    }
    pub fn menu(self: &Rc<Self>, parent: &impl IsA<gtk::Widget>, x: f64, y: f64) {
        let s = self.state.borrow();
        let options: &[&str] = match s.page {
            4 => {
                if s.alt {
                    &["Add", "Open file location"]
                } else {
                    &["Enable or disable", "Open file location", "Properties"]
                }
            }
            7 => &[
                "Start",
                "Stop",
                "Restart",
                "Go to details",
                "Copy name",
                "Properties",
            ],
            3 => &["Properties"],
            5 => &[
                "End task",
                "Go to details",
                "Open file location",
                "Copy command line",
                "Properties",
            ],
            _ => &[
                "End task",
                "End process tree",
                "Force quit",
                "Suspend",
                "Resume",
                "Efficiency mode",
                "High",
                "Above normal",
                "Normal",
                "Below normal",
                "Low",
                "Open file location",
                "Search online",
                "Copy command line",
                "Go to details",
                "Properties",
            ],
        };
        let menu = col(0);
        if self.keys.borrow().contains(&*self.selected.borrow()) {
            menu.append(&self.btn("", "Expand / collapse", true, |v| {
                let k = v.selected.borrow().clone();
                v.expand(&k)
            }))
        }
        for &a in options {
            if a == "High" {
                menu.append(&label("Set priority", "dim-label"))
            }
            let b = self.btn("", a, true, move |v| v.action(a));
            b.add_css_class("flat");
            menu.append(&b)
        }
        self.popup(parent, x, y, &menu)
    }
    pub fn popup(&self, parent: &impl IsA<gtk::Widget>, x: f64, y: f64, menu: &gtk::Box) {
        let point = parent
            .compute_point(
                &self.context.parent().unwrap(),
                &gtk::graphene::Point::new(x as _, y as _),
            )
            .unwrap_or_default();
        let (x, y) = (point.x(), point.y());
        self.context
            .set_pointing_to(Some(&gdk::Rectangle::new(x as _, y as _, 1, 1)));
        self.context.set_child(Some(menu));
        self.context.popup()
    }
    pub fn confirm(self: &Rc<Self>, text: &str, action: Action) {
        let dlg = adw::AlertDialog::new(Some("Confirm action"), Some(text));
        dlg.add_response("cancel", "Cancel");
        dlg.add_response("go", "Continue");
        dlg.set_response_appearance("go", adw::ResponseAppearance::Destructive);
        dlg.set_default_response(Some("cancel"));
        dlg.set_close_response("cancel");
        let w = Rc::downgrade(self);
        let a = RefCell::new(Some(action));
        dlg.connect_response(Some("go"), move |_, _| {
            if let (Some(v), Some(a)) = (w.upgrade(), a.take()) {
                v.state.borrow_mut().execute(a)
            }
        });
        dlg.present(Some(&self.win))
    }
    pub fn ask(self: &Rc<Self>, name: &str, ps: Vec<Proc>) {
        let mut s = self.state.borrow_mut();
        s.ask(name, ps);
        if let Some((text, a)) = s.pending.take() {
            drop(s);
            self.confirm(&text, a)
        }
    }
    fn action(self: &Rc<Self>, name: &str) {
        let mut s = self.state.borrow_mut();
        let key = self.selected.borrow().clone();
        let ps = s.selected.clone();
        let p = ps.first();
        let x = s
            .list
            .iter()
            .find(|a| a["path"] == key || a["key"] == key)
            .cloned()
            .unwrap_or_default();
        match name {
            "View" => {
                let menu = col(0);
                for (i, title) in [
                    "Group by type",
                    "Status",
                    "CPU",
                    "Memory",
                    "Disk",
                    "Network",
                ]
                .into_iter()
                .enumerate()
                {
                    let b = gtk::CheckButton::with_label(title);
                    b.set_active(if i == 0 {
                        s.cfg["group_by_type"] == true
                    } else {
                        !s.cfg["hidden_columns"]
                            .as_array()
                            .is_some_and(|a| a.contains(&json!(pages::KEYS[i])))
                    });
                    let w = Rc::downgrade(self);
                    b.connect_toggled(move |b| {
                        if let Some(v) = w.upgrade() {
                            let mut s = v.state.borrow_mut();
                            if i == 0 {
                                s.cfg["group_by_type"] = json!(b.is_active())
                            } else {
                                let mut cols = s.cfg["hidden_columns"]
                                    .as_array()
                                    .cloned()
                                    .unwrap_or_default();
                                cols.retain(|k| k != pages::KEYS[i]);
                                if !b.is_active() {
                                    cols.push(json!(pages::KEYS[i]))
                                }
                                s.cfg["hidden_columns"] = json!(cols)
                            }
                            s.save_cfg();
                            drop(s);
                            v.render()
                        }
                    });
                    menu.append(&b)
                }
                for title in ["Expand all", "Collapse all"] {
                    menu.append(&self.btn("", title, true, move |v| v.action(title)))
                }
                self.popup(&self.head, self.head.width() as f64 - 30., 36., &menu);
                return;
            }
            "Expand all" => s.expanded = self.keys.borrow().clone(),
            "Collapse all" => s.expanded.clear(),
            "More" => {
                drop(s);
                self.menu(&self.head, self.head.width() as f64 - 30., 36.);
                return;
            }
            "Copy" => self.win.clipboard().set_text(&format!(
                "{}\n{}",
                self.graph.borrow(),
                s.model
                    .details
                    .get(&*self.graph.borrow())
                    .cloned()
                    .unwrap_or_default()
            )),
            "Memory optimization" => {
                drop(s);
                self.go("settings:optimization");
                return;
            }
            "Refresh" => s.next = Instant::now(),
            "Delete usage history" => {
                drop(s);
                self.confirm("Delete all collected app history?", Action::Clear);
                return;
            }
            "Run new task" => {
                let d = adw::AlertDialog::new(
                    Some(name),
                    Some("Type the name of a program and any arguments."),
                );
                let e = grow(gtk::Entry::new());
                e.set_activates_default(true);
                let line = h(6);
                line.append(&e);
                let entry = e.clone();
                line.append(&self.btn("folder-open-symbolic", "Browse", true, move |v| {
                    let entry = entry.clone();
                    gtk::FileDialog::new().open(Some(&v.win), None::<&gio::Cancellable>, move |r| {
                        if let Ok(file) = r
                            && let Some(p) = file.path()
                        {
                            entry.set_text(&glib::shell_quote(p).to_string_lossy())
                        }
                    })
                }));
                d.set_extra_child(Some(&line));
                d.add_response("cancel", "Cancel");
                d.add_response("run", "Run");
                d.set_default_response(Some("run"));
                let w = Rc::downgrade(self);
                d.connect_response(Some("run"), move |_, _| {
                    if let Some(v) = w.upgrade() {
                        let mut s = v.state.borrow_mut();
                        if let Some(args) = shlex::split(&e.text()).filter(|a| !a.is_empty()) {
                            s.execute(Action::Command(args))
                        } else {
                            s.msg = "Enter a valid command".into()
                        }
                    }
                });
                d.present(Some(&self.win));
                return;
            }
            "Add startup app" | "Back" | "User services" | "System services" => {
                s.alt = !s.alt;
                s.list.clear();
                self.selected.take();
                s.next = Instant::now()
            }
            "Enable" | "Disable" | "Add" | "Enable or disable" => {
                let r = toggle(&x, s.alt);
                if r.is_ok() {
                    s.alt = false;
                    s.list.clear();
                    self.selected.take();
                }
                s.result(r)
            }
            "Start" | "Restart" | "Stop" if !x.is_null() => {
                let mut cmd = vec!["systemctl".into()];
                if x["scope"] == "User" {
                    cmd.push("--user".into())
                }
                let key = t(&x["unit"]).to_owned();
                cmd.extend([name.to_lowercase(), "--".into(), key.clone()]);
                drop(s);
                self.confirm(&format!("{name} {key}?"), Action::Command(cmd));
                return;
            }
            "Open file location" => {
                let path = p.map_or_else(|| PathBuf::from(&key), |p| p.exe.clone());
                if let Some(dir) = path.parent() {
                    s.execute(Action::Command(vec![
                        "xdg-open".into(),
                        dir.display().to_string(),
                    ]))
                }
            }
            "Copy name" => self.win.clipboard().set_text(t(&x["unit"])),
            "Copy command line" => {
                if let Some(p) = p {
                    self.win.clipboard().set_text(&p.cmd)
                }
            }
            "Search online" => {
                if let Some(p) = p {
                    s.execute(Action::Command(vec![
                        "xdg-open".into(),
                        format!(
                            "https://www.google.com/search?q={}",
                            glib::Uri::escape_string(&p.name, None, false)
                        ),
                    ]))
                }
            }
            "Go to details" => {
                let q = if s.page == 5 {
                    key
                } else {
                    p.map_or_else(|| n(&x["pid"]).to_string(), |p| p.pid.to_string())
                };
                drop(s);
                self.go("details");
                self.search.set_text(&q);
                return;
            }
            "Properties" => {
                let text = if let Some(p) = p {
                    format!(
                        "{}    PID {}\nUser    {}\nParent    {}\nThreads    {}\nMemory    {}\nSwap    {}\nPriority    {}\n{}\n{}",
                        p.name,
                        p.pid,
                        p.user,
                        p.parent,
                        p.threads,
                        size(p.ram),
                        size(p.swap),
                        p.nice,
                        p.exe.display(),
                        p.cmd
                    )
                } else if s.page == 3 {
                    s.h["apps"][&key].to_string()
                } else {
                    x.as_object()
                        .into_iter()
                        .flatten()
                        .map(|(k, v)| format!("{k}    {v}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                let d = adw::AlertDialog::new(Some(name), None);
                let l = label(&text, "");
                l.set_wrap(true);
                l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                l.set_selectable(true);
                let sc = scroll(&l);
                sc.set_min_content_height(245);
                d.set_extra_child(Some(&sc));
                d.add_response("ok", "Close");
                d.present(Some(&self.win));
                return;
            }
            _ => {
                drop(s);
                self.ask(
                    if name == "Efficiency mode" && ps.iter().all(|p| p.nice == 19) {
                        "Normal"
                    } else {
                        name
                    },
                    ps,
                );
                return;
            }
        }
        drop(s);
        self.render()
    }
    pub fn news(&self) {
        let d = adw::Dialog::builder()
            .title("What’s new")
            .content_width(560)
            .content_height(520)
            .build();
        let tb = adw::ToolbarView::new();
        tb.add_top_bar(&adw::HeaderBar::new());
        let cards = col(12);
        pad(&cards, 18, 18);
        tb.set_content(Some(&scroll(&cards)));
        d.set_child(Some(&tb));
        let cfg = &self.state.borrow().cfg;
        for (i, r) in releases().as_array().unwrap().iter().enumerate() {
            let list = gtk::ListBox::new();
            list.add_css_class("boxed-list");
            let card = adw::ExpanderRow::builder()
                .title(format!("Version {}", t(&r[0])))
                .subtitle(t(&r[1]))
                .build();
            for c in r[2].as_array().unwrap() {
                let line = adw::ActionRow::builder()
                    .title(t(&c[0]))
                    .subtitle(t(&c[1]))
                    .build();
                if i == 0 && fresh(cfg, epoch()) {
                    let tag = label("NEW", "hb-tm-new");
                    tag.set_valign(Align::Center);
                    line.add_suffix(&tag);
                    let weak = tag.downgrade();
                    let delay = (259200. + f(&cfg["first_launch"][VERSION]) - epoch()).max(0.);
                    glib::timeout_add_local_once(Duration::from_secs_f64(delay), move || {
                        if let Some(t) = weak.upgrade() {
                            t.set_visible(false)
                        }
                    });
                }
                card.add_row(&line)
            }
            card.set_expanded(i == 0);
            list.append(&card);
            cards.append(&list)
        }
        d.present(Some(&self.win))
    }
}
impl View {
    pub fn shortcuts(self: &Rc<Self>) {
        let keys = gtk::EventControllerKey::new();
        let w = Rc::downgrade(self);
        keys.connect_key_pressed(move |_, key, _, mods| {
            let Some(v) = w.upgrade() else {
                return glib::Propagation::Proceed;
            };
            if v.win.visible_dialog().is_some() {
                return glib::Propagation::Proceed;
            }
            if mods.contains(gdk::ModifierType::CONTROL_MASK) {
                match key {
                    gdk::Key::f => {
                        v.search.grab_focus();
                    }
                    gdk::Key::q | gdk::Key::w => v.win.close(),
                    gdk::Key::n => v.action("Run new task"),
                    gdk::Key::r => v.action("Refresh"),
                    _ => {
                        if let Some(d) = key
                            .to_unicode()
                            .and_then(|c| c.to_digit(10))
                            .filter(|n| (1..=9).contains(n))
                        {
                            v.go(PAGES[d as usize - 1].0)
                        } else {
                            return glib::Propagation::Proceed;
                        }
                    }
                }
            } else if key == gdk::Key::F5 {
                v.action("Refresh")
            } else if key == gdk::Key::Delete
                && v.search.focus_child().is_none()
                && !v.search.has_focus()
                && matches!(v.state.borrow().page, 0 | 5 | 6)
            {
                v.action("End task")
            } else {
                return glib::Propagation::Proceed;
            }
            glib::Propagation::Stop
        });
        self.win.add_controller(keys);
    }
}
