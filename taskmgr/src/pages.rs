use super::*;
fn matches(q: &str, s: &str) -> bool {
    s.to_lowercase().contains(&q.to_lowercase())
}
fn choice(ui: &mut Ui, key: &str, value: &mut Value, opts: &[&str]) {
    ComboBox::from_id_salt(key)
        .selected_text(t(value))
        .show_ui(ui, |ui| {
            for opt in opts {
                ui.selectable_value(value, json!(opt), *opt);
            }
        });
}
fn check(ui: &mut Ui, label: &str, v: &mut Value) {
    let mut b = *v == true;
    if ui.checkbox(&mut b, label).changed() {
        *v = json!(b)
    }
}
fn plot(ui: &mut Ui, model: &Model, k: &str, color: Color32, width: f32, height: f32) {
    let Some(series) = model.graphs.get(k) else {
        return;
    };
    let (r, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let p = ui.painter_at(r);
    p.rect_filled(r, 5., color.gamma_multiply(0.06));
    for i in 0..=10 {
        let a = i as f32 / 10.;
        p.vline(
            r.left() + r.width() * a,
            r.y_range(),
            (1., color.gamma_multiply(0.2)),
        );
        p.hline(
            r.x_range(),
            r.top() + r.height() * a,
            (1., color.gamma_multiply(0.2)),
        );
    }
    let max = if k.starts_with("Network") {
        series.iter().map(|x| x.1).fold(1024., f64::max)
    } else {
        100.
    };
    let now = series.last().unwrap().0;
    let points: Vec<_> = series
        .iter()
        .map(|(t, v)| {
            pos2(
                r.right() - ((now - t) / 60.) as f32 * width,
                r.bottom() - (v / max) as f32 * height,
            )
        })
        .collect();
    for pair in points.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        p.add(Shape::convex_polygon(
            vec![a, b, pos2(b.x, r.bottom()), pos2(a.x, r.bottom())],
            color.gamma_multiply(0.15),
            Stroke::NONE,
        ));
        p.line_segment([a, b], (2., color));
    }
    if let Some(last) = points.last() {
        p.circle_filled(*last, 3., color);
    }
}
fn metrics(ps: &[&Proc]) -> [u64; 6] {
    let mut v = [0; 6];
    for p in ps {
        for (i, x) in [
            (p.cpu * 100.) as u64,
            p.ram,
            p.rate,
            p.sockets,
            p.swap,
            p.pid as u64,
        ]
        .into_iter()
        .enumerate()
        {
            v[i] += x
        }
    }
    v
}
impl App {
    fn ask(&mut self, a: &str, mut ps: Vec<Proc>) {
        if a == "End process tree" {
            loop {
                let more: Vec<_> = self
                    .model
                    .procs
                    .values()
                    .filter(|p| {
                        ps.iter().any(|q| q.pid == p.parent) && !ps.iter().any(|q| q.pid == p.pid)
                    })
                    .cloned()
                    .collect();
                if more.is_empty() {
                    break;
                }
                ps.extend(more)
            }
        }
        if let Some(p) = ps.first() {
            self.pending = Some((
                format!(
                    "{a} • {} (PID {})\n{} process(es) affected. Unsaved work may be lost.",
                    p.name,
                    p.pid,
                    ps.len()
                ),
                Action::Processes(a.into(), ps),
            ))
        }
    }
    pub fn processes(&mut self, ui: &mut Ui) {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!self.selected.is_empty(), |ui| {
                if ui.button("End task").clicked()
                    || (!ui.ctx().egui_wants_keyboard_input()
                        && ui.input(|i| i.key_pressed(Key::Delete)))
                {
                    action = Some("End task")
                }
                let efficient = self.selected.iter().all(|p| p.nice == 19);
                if ui
                    .button(if efficient {
                        "Disable efficiency mode"
                    } else {
                        "Efficiency mode"
                    })
                    .clicked()
                {
                    action = Some(if efficient {
                        "Normal"
                    } else {
                        "Efficiency mode"
                    })
                }
                ui.menu_button("More", |ui| {
                    for a in [
                        "Properties",
                        "Go to details",
                        "Open file location",
                        "Search online",
                        "End process tree",
                        "Force quit",
                        "Suspend",
                        "Resume",
                    ] {
                        if ui.button(a).clicked() {
                            action = Some(a);
                            ui.close()
                        }
                    }
                    ui.menu_button("Set priority", |ui| {
                        for a in ["High", "Above normal", "Normal", "Below normal", "Low"] {
                            if ui.button(a).clicked() {
                                action = Some(a);
                                ui.close()
                            }
                        }
                    });
                });
            });
            ui.menu_button("View", |ui| {
                check(ui, "Group by type", &mut self.cfg["group_by_type"]);
                check(ui, "Full command line", &mut self.cfg["full_name"]);
                if ui.button("Expand all").clicked() {
                    self.expanded.extend(self.model.procs.values().map(|p| {
                        if self.page == 5 {
                            p.user.clone()
                        } else {
                            p.app.clone()
                        }
                    }))
                }
                if ui.button("Collapse all").clicked() {
                    self.expanded.clear()
                }
                for (k, title) in [
                    ("cpu", "CPU"),
                    ("mem", "Memory"),
                    ("disk", "Disk"),
                    ("net", "Network"),
                    ("swap", "Swap"),
                    ("pid", "PID"),
                    ("status", "Status"),
                ] {
                    if let Some(hidden) = self.cfg["hidden_columns"].as_array_mut() {
                        let mut on = !hidden.contains(&json!(k));
                        if ui.checkbox(&mut on, title).changed() {
                            if on {
                                hidden.retain(|v| v != k)
                            } else {
                                hidden.push(json!(k))
                            }
                        }
                    }
                }
            });
        });
        if let (Some(a), Some(p)) = (action, self.selected.first().cloned()) {
            match a {
                "Properties" => self.properties = Some(p),
                "Go to details" => {
                    self.go("details");
                    self.q = p.pid.to_string();
                    self.selected.push(p)
                }
                "Open file location" => {
                    if let Some(path) = p.exe.parent() {
                        self.result(run(vec!["xdg-open".into(), path.display().to_string()]))
                    }
                }
                "Search online" => self.result(run(vec![
                    "xdg-open".into(),
                    format!("https://www.google.com/search?q={}+linux", p.name),
                ])),
                _ => self.ask(a, self.selected.clone()),
            }
        }
        let mut groups: BTreeMap<(usize, String), Vec<&Proc>> = BTreeMap::new();
        for p in self.model.procs.values() {
            if !self.q.is_empty()
                && !matches(
                    &self.q,
                    &format!("{} {} {} {} {}", p.name, p.app, p.cmd, p.user, p.pid),
                )
            {
                continue;
            }
            let key = match self.page {
                5 => p.user.clone(),
                6 => format!("{}  ·  {}", p.name, p.pid),
                _ => p.app.clone(),
            };
            groups
                .entry((
                    if self.page == 0 && self.cfg["group_by_type"] == true {
                        p.group
                    } else {
                        3
                    },
                    key,
                ))
                .or_default()
                .push(p);
        }
        let mut rows: Vec<_> = groups
            .into_iter()
            .map(|((g, k), ps)| (g, k, metrics(&ps), ps))
            .collect();
        rows.sort_by(|a, b| {
            a.0.cmp(&b.0).then_with(|| {
                let ord = if self.sort == 0 {
                    a.1.cmp(&b.1)
                } else {
                    a.2[self.sort - 1].cmp(&b.2[self.sort - 1])
                };
                if self.desc { ord.reverse() } else { ord }
            })
        });
        let total = metrics(&self.model.procs.values().collect::<Vec<_>>());
        let cpu = self.model.graphs["CPU"].last().unwrap().1;
        let mem = self.model.graphs["Memory"].last().unwrap().1;
        let net = self
            .model
            .graphs
            .iter()
            .filter(|(k, _)| k.starts_with("Network"))
            .map(|(_, v)| v.last().unwrap().1 as u64)
            .sum();
        ui.label(format!(
            "CPU  {cpu:.0}%      Memory  {mem:.0}%      Disk  {}/s      Network  {}/s",
            size(total[2]),
            size(net)
        ));
        let visible = |k: &str| {
            let k = match k {
                "memory" => "mem",
                "network" => "net",
                _ => k,
            };
            !self.cfg["hidden_columns"]
                .as_array()
                .is_some_and(|v| v.contains(&json!(k)))
        };
        Grid::new("process table")
            .striped(true)
            .min_row_height(26.)
            .spacing([12., 4.])
            .show(ui, |ui| {
                for (i, k) in ["Name", "CPU", "Memory", "Disk", "Network", "Swap", "PID"]
                    .iter()
                    .enumerate()
                {
                    if (i == 0 || visible(&k.to_lowercase()))
                        && ui
                            .button(format!(
                                "{k} {}",
                                if self.sort != i {
                                    ""
                                } else if self.desc {
                                    "↓"
                                } else {
                                    "↑"
                                }
                            ))
                            .clicked()
                    {
                        self.desc = self.sort != i || !self.desc;
                        self.sort = i
                    }
                }
                if visible("status") {
                    ui.strong("Status");
                }
                if self.page == 6 {
                    ui.strong("User / state / nice");
                }
                ui.end_row();
                let mut prev = 3;
                for (g, key, m, ps) in rows {
                    if g != prev {
                        ui.colored_label(
                            self.accent,
                            ["Apps", "Background processes", "System processes"][g],
                        );
                        ui.end_row();
                        prev = g
                    }
                    let multi = ps.len() > 1;
                    let open = self.expanded.contains(&key);
                    for j in 0..=if multi && open { ps.len() } else { 0 } {
                        let p = ps[j.saturating_sub(1)];
                        let group = j == 0 && multi;
                        let v = if j == 0 { m } else { metrics(&[p]) };
                        ui.horizontal(|ui| {
                            if group && ui.small_button(if open { "−" } else { "+" }).clicked() {
                                if open {
                                    self.expanded.remove(&key);
                                } else {
                                    self.expanded.insert(key.clone());
                                }
                            }
                            if j > 0 {
                                ui.add_space(20.)
                            }
                            let label = if group {
                                format!("{key} ({})", ps.len())
                            } else if self.cfg["full_name"] == true && !p.cmd.is_empty() {
                                p.cmd.clone()
                            } else if j > 0 {
                                p.name.clone()
                            } else {
                                key.clone()
                            };
                            let selected = self
                                .selected
                                .first()
                                .is_some_and(|q| q.pid == p.pid && q.start == p.start)
                                && (self.selected.len() > 1) == group;
                            let r = ui
                                .add_sized(
                                    [245., 24.],
                                    Button::selectable(
                                        selected,
                                        label.chars().take(36).collect::<String>(),
                                    ),
                                )
                                .on_hover_text(&p.cmd);
                            if r.clicked() || r.secondary_clicked() {
                                self.selected = if group {
                                    ps.iter().map(|p| (*p).clone()).collect()
                                } else {
                                    vec![p.clone()]
                                }
                            }
                            if r.double_clicked() {
                                self.properties = Some(p.clone())
                            }
                            r.context_menu(|ui| {
                                if ui.button("Properties").clicked() {
                                    self.properties = Some(p.clone());
                                    ui.close()
                                }
                                if ui.button("End task").clicked() {
                                    self.pending = Some((
                                        format!(
                                            "End {} process(es)? Unsaved work may be lost.",
                                            self.selected.len()
                                        ),
                                        Action::Processes("End task".into(), self.selected.clone()),
                                    ));
                                    ui.close()
                                }
                            });
                        });
                        for (k, label) in [
                            ("cpu", format!("{:.1}%", v[0] as f64 / 100.)),
                            ("memory", size(v[1])),
                            ("disk", format!("{}/s", size(v[2]))),
                            ("network", format!("{} conn.", v[3])),
                            ("swap", size(v[4])),
                            (
                                "pid",
                                if group {
                                    "—".into()
                                } else {
                                    p.pid.to_string()
                                },
                            ),
                        ] {
                            if visible(k) {
                                ui.monospace(label);
                            }
                        }
                        if visible("status") {
                            ui.label(if group {
                                "—"
                            } else if p.nice == 19 {
                                "Efficiency"
                            } else {
                                match p.state.as_str() {
                                    "R" => "Running",
                                    "S" => "Sleeping",
                                    "T" | "t" => "Stopped",
                                    "Z" => "Zombie",
                                    "D" => "Waiting",
                                    _ => "Idle",
                                }
                            });
                        }
                        if self.page == 6 {
                            ui.label(format!("{} / {} / {}", p.user, p.state, p.nice));
                        }
                        ui.end_row();
                    }
                }
            });
    }
    pub fn performance(&mut self, ui: &mut Ui) {
        if !self.model.graphs.contains_key(&self.sub) {
            for (prefix, label) in [("disk", "Disk"), ("net", "Network"), ("gpu", "GPU")] {
                if let Some(idx) = self
                    .sub
                    .strip_prefix(prefix)
                    .and_then(|s| s.parse::<usize>().ok())
                {
                    self.sub = self
                        .model
                        .graphs
                        .keys()
                        .filter(|k| k.starts_with(label))
                        .nth(idx)
                        .cloned()
                        .unwrap_or("CPU".into());
                    break;
                }
            }
        }
        let w = (ui.available_width() - 20.).clamp(500., 1250.);
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(w);
            for k in self
                .model
                .graphs
                .keys()
                .filter(|k| !k.starts_with("CPU") || *k == "CPU")
            {
                if matches(&self.q, k) {
                    ui.selectable_value(&mut self.sub, k.clone(), k);
                }
            }
        });
        let k = &self.sub;
        let color = if self.cfg["colors"] == "normal" {
            self.accent
        } else if k == "Memory" {
            Color32::from_rgb(162, 106, 219)
        } else if k.starts_with("Disk") {
            Color32::from_rgb(51, 166, 111)
        } else if k.starts_with("Network") {
            Color32::from_rgb(224, 136, 51)
        } else {
            self.accent
        };
        ui.add_space(12.);
        ui.colored_label(color, RichText::new(k).size(24.));
        ui.label("Last 60 seconds");
        if k == "CPU" {
            choice(
                ui,
                "Graph",
                &mut self.cfg["cpu_graph"],
                &["overall", "cores"],
            )
        }
        if k == "CPU" && self.cfg["cpu_graph"] != "overall" {
            Grid::new("cores").show(ui, |ui| {
                for i in 0..self
                    .model
                    .graphs
                    .keys()
                    .filter(|s| s.starts_with("CPU"))
                    .count()
                    - 1
                {
                    ui.vertical(|ui| {
                        let key = format!("CPU{i}");
                        ui.label(format!(
                            "{key}    {:.0}%",
                            self.model.graphs[&key].last().unwrap().1
                        ));
                        plot(ui, &self.model, &key, color, w / 4. - 12., 92.)
                    });
                    if i % 4 == 3 {
                        ui.end_row()
                    }
                }
            });
        } else {
            plot(ui, &self.model, k, color, w, 285.)
        }
        ui.add_space(8.);
        if let Some(d) = self.model.details.get(k) {
            ui.strong(d);
        }
        if k == "CPU" {
            ui.label(format!(
                "{} processes    •    Uptime {:.1} hours",
                self.model.procs.len(),
                num(read("/proc/uptime").split('.').next().unwrap_or("")) as f64 / 3600.
            ));
        }
        if k == "Memory" {
            ui.collapsing("Memory details", |ui| {
                for l in read("/run/udev/data/+dmi:id").lines().filter(|l| {
                    l.contains("MEMORY_DEVICE_")
                        && ["SPEED", "SIZE", "TYPE", "LOCATOR"]
                            .iter()
                            .any(|k| l.contains(k))
                }) {
                    ui.label(l);
                }
                ui.monospace(&self.model.memory);
            });
        }
    }
    pub fn sweep(&mut self, ui: &mut Ui) {
        ui.label(format!(
            "{} in use     •     {} available     •     {} swapped",
            size(self.model.used()),
            size(self.model.mem("MemAvailable:")),
            size(n(&self.report["swap"]["used"]))
        ));
        ui.horizontal(|ui| {
            for (k, label) in [
                ("apps", "Apps"),
                ("suggestions", "Suggestions"),
                ("files", "Files in RAM"),
            ] {
                ui.selectable_value(&mut self.sub, k.into(), label);
            }
        });
        match self.sub.as_str() {
            "files" => {
                ui.label("Only temporary folders mounted in RAM are listed. Review files before deleting them.");
                for r in self.report["ram_folders"].as_array().unwrap() {
                    ui.label(format!(
                        "{}    {} / {}",
                        t(&r["path"]),
                        size(n(&r["used"])),
                        size(n(&r["size"]))
                    ));
                }
                if let Some(folder) = self.folder.clone()
                    && ui.button(format!("↑  {}", folder.display())).clicked()
                {
                    self.folder = folder
                        .parent()
                        .filter(|p| self.model.roots.iter().any(|r| p.starts_with(r)))
                        .map(Path::to_owned);
                    self.next = Instant::now()
                }
                let unused: Vec<_> = self
                    .items
                    .iter()
                    .filter(|i| i.own && !i.busy && i.bytes > 0)
                    .cloned()
                    .collect();
                if ui
                    .add_enabled(!unused.is_empty(), Button::new("Review unused items"))
                    .clicked()
                {
                    self.pending = Some((
                        format!(
                            "Permanently delete these items? Open files may be missed.\n{}",
                            unused
                                .iter()
                                .map(|i| i.path.display().to_string())
                                .collect::<Vec<_>>()
                                .join("\n")
                        ),
                        Action::Files(unused),
                    ))
                }
                for i in &self.items {
                    let s = i.path.display().to_string();
                    if !matches(&self.q, &s) {
                        continue;
                    }
                    ui.horizontal(|ui| {
                        ui.monospace(size(i.bytes));
                        if i.busy || !i.own {
                            ui.weak("Protected");
                        } else if ui.button("Remove").clicked() {
                            self.pending = Some((
                                format!("Permanently remove {s}?"),
                                Action::Files(vec![i.clone()]),
                            ))
                        }
                        if ui.link(&s).clicked() {
                            if i.path.is_dir() {
                                self.folder = Some(i.path.clone());
                                self.next = Instant::now()
                            } else {
                                let _ = run(vec!["xdg-open".into(), s]);
                            }
                        }
                    });
                }
            }
            "suggestions" => {
                for tip in self.report["tips"].as_array().unwrap() {
                    if ui.button(t(&tip["text"])).clicked() {
                        self.sub = t(&tip["page"]).into();
                        self.q = t(&tip["key"]).into()
                    }
                }
            }
            _ => {
                for a in self.report["apps"].as_array().unwrap() {
                    let name = t(&a["title"]);
                    if !matches(&self.q, name) {
                        continue;
                    }
                    CollapsingHeader::new(format!(
                        "{}   •   {} RAM   •   {} swap   •   {} instances",
                        name,
                        size(n(&a["ram"])),
                        size(n(&a["swap"])),
                        n(&a["instances"])
                    ))
                    .show(ui, |ui| {
                        let ps: Vec<_> = self
                            .model
                            .procs
                            .values()
                            .filter(|p| p.name == name)
                            .cloned()
                            .collect();
                        if ui
                            .add_enabled(a["locked"] == false, Button::new("End all"))
                            .clicked()
                        {
                            self.pending = Some((
                                format!(
                                    "End all {} processes for {name}? Unsaved work may be lost.",
                                    ps.len()
                                ),
                                Action::Processes("End task".into(), ps.clone()),
                            ))
                        }
                        for extra in a["extras"].as_array().unwrap() {
                            ui.colored_label(
                                self.accent,
                                format!(
                                    "{}   •   PID {}   •   {}",
                                    t(&extra["note"]),
                                    extra["pid"],
                                    size(n(&extra["ram"]))
                                ),
                            );
                        }
                        for p in ps {
                            ui.horizontal(|ui| {
                                if ui.add_enabled(!p.locked, Button::new("End task")).clicked() {
                                    self.pending = Some((
                                        format!("End {name} (PID {})?", p.pid),
                                        Action::Processes("End task".into(), vec![p.clone()]),
                                    ))
                                }
                                ui.label(format!(
                                    "{}   PID {}   {}",
                                    size(p.ram),
                                    p.pid,
                                    p.cmd.chars().take(80).collect::<String>()
                                ))
                                .on_hover_text(p.cmd);
                            });
                        }
                    });
                }
            }
        }
    }
    pub fn history(&mut self, ui: &mut Ui) {
        if ui.button("Delete usage history").clicked() {
            self.pending = Some(("Clear all app history?".into(), Action::Clear))
        }
        ui.label(format!(
            "Tracked for {:.1} hours",
            (epoch() - f(&self.h["since"])) / 3600.
        ));
        let mut rows: Vec<_> = self.h["apps"].as_object().unwrap().iter().collect();
        rows.sort_by(|a, b| f(&b.1["cpu"]).total_cmp(&f(&a.1["cpu"])));
        Grid::new("history").striped(true).show(ui, |ui| {
            ui.strong("Application");
            ui.strong("CPU time");
            ui.strong("Disk");
            ui.end_row();
            for (k, v) in rows {
                let s = t(&v["name"]);
                if matches(&self.q, s) {
                    ui.label(s).on_hover_text(k);
                    let sec = f(&v["cpu"]) as u64;
                    ui.monospace(format!(
                        "{}:{:02}:{:02}",
                        sec / 3600,
                        sec / 60 % 60,
                        sec % 60
                    ));
                    ui.label(size(n(&v["disk"])));
                    ui.end_row();
                }
            }
        });
    }
    pub fn manage(&mut self, ui: &mut Ui) {
        let startup = self.page == 4;
        if ui
            .checkbox(
                &mut self.alt,
                if startup {
                    "Add an installed app"
                } else {
                    "User services"
                },
            )
            .changed()
        {
            self.next = Instant::now();
            self.list.clear()
        }
        if self.list.is_empty() {
            ui.weak("No entries available");
        }
        let mut result = None;
        Grid::new("manage").striped(true).show(ui, |ui| {
            for v in &self.list {
                if !matches(&self.q, &v.to_string()) {
                    continue;
                }
                if startup {
                    ui.label(t(&v["name"])).on_hover_text(t(&v["exec"]));
                    if ui
                        .button(if self.alt {
                            "Add"
                        } else if v["enabled"] == true {
                            "Disable"
                        } else {
                            "Enable"
                        })
                        .clicked()
                    {
                        result = Some(toggle(v, self.alt))
                    }
                    if !self.alt {
                        let id = Path::new(t(&v["path"]))
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy();
                        let ps: Vec<_> =
                            self.model.procs.values().filter(|p| p.app == id).collect();
                        let cpu = ps.iter().map(|p| p.ticks).sum::<u64>() as f64
                            / unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
                        let io = ps.iter().map(|p| p.bytes).sum::<u64>();
                        let impact = if v["enabled"] == false {
                            "None"
                        } else if ps.is_empty() {
                            "Not measured"
                        } else if cpu > 1. || io > 3 * 1024 * 1024 {
                            "High"
                        } else if cpu > 0.3 || io > 300 * 1024 {
                            "Medium"
                        } else {
                            "Low"
                        };
                        ui.label(format!("Impact   {impact}"));
                        ui.label(t(&v["publisher"]));
                    }
                    ui.label(t(&v["comment"]));
                } else {
                    let unit = t(&v["unit"]);
                    ui.label(unit).on_hover_text(t(&v["description"]));
                    ui.label(t(&v["sub"]));
                    ui.label(if n(&v["pid"]) > 0 {
                        format!("PID {}", v["pid"])
                    } else {
                        String::new()
                    });
                    for a in ["start", "stop", "restart"] {
                        if ui.button(a).clicked() {
                            let mut args = vec!["systemctl".into()];
                            if self.alt {
                                args.push("--user".into())
                            }
                            args.extend([a.into(), "--".into(), unit.into()]);
                            self.pending = Some((format!("{a} {unit}?"), Action::Command(args)))
                        }
                    }
                }
                ui.end_row();
            }
        });
        if let Some(r) = result {
            if r.is_ok() {
                self.alt = false
            }
            self.result(r)
        }
    }
}
fn releases() -> Value {
    serde_json::from_str(include_str!("../releases.json")).unwrap()
}
impl App {
    pub fn read_tuning(&mut self) {
        let conf = read("/etc/default/zramswap");
        let get = |key: &str| {
            conf.lines()
                .find_map(|l| l.strip_prefix(key))
                .map(|s| s.trim_matches('"'))
        };
        self.algo = get("ALGO=").unwrap_or("lz4").into();
        self.tools.clear();
        let gb = read("/proc/swaps")
            .lines()
            .find_map(|l| {
                let v: Vec<_> = l.split_whitespace().collect();
                (v.len() > 2 && v[1] == "file").then(|| num(v[2]).div_ceil(1048576) as i32)
            })
            .unwrap_or(4);
        self.settings = vec![
            (
                "zram".into(),
                get("PERCENT=").and_then(|s| s.parse().ok()).unwrap_or(0),
                0,
                150,
            ),
            ("file".into(), gb, 1, 64),
            (
                "zswap".into(),
                i32::from(read("/sys/module/zswap/parameters/enabled").trim() == "Y"),
                0,
                1,
            ),
            (
                "swappiness".into(),
                num(&read("/proc/sys/vm/swappiness")) as _,
                0,
                200,
            ),
            (
                "cache_pressure".into(),
                num(&read("/proc/sys/vm/vfs_cache_pressure")) as _,
                1,
                500,
            ),
        ];
        self.original = self.params()
    }
    fn params(&self) -> Vec<String> {
        self.settings
            .iter()
            .map(|(k, v, _, _)| {
                if k == "zram" {
                    format!("zram={v}:{}", self.algo)
                } else {
                    format!("{k}={v}")
                }
            })
            .collect()
    }
    pub fn preferences(&mut self, ui: &mut Ui) {
        if self.sub != "optimization" {
            Frame::group(ui.style()).show(ui, |ui| {
                ui.strong("General");
                Grid::new("options").show(ui, |ui| {
                    for (k, label, opts) in [
                        (
                            "interval",
                            "Update speed",
                            vec!["High", "Normal", "Low", "Paused"],
                        ),
                        (
                            "start_page",
                            "Start page",
                            PAGES.iter().map(|p| p.0).collect(),
                        ),
                        ("colors", "Colours", vec!["colorful", "normal"]),
                        (
                            "glass",
                            "Glass effect",
                            vec!["harbor", "off", "soft", "strong", "planner"],
                        ),
                    ] {
                        ui.label(label);
                        let old = self.cfg[k].clone();
                        choice(ui, k, &mut self.cfg[k], &opts);
                        if self.cfg[k] != old {
                            self.next = Instant::now();
                            if k == "glass" && !dry() {
                                let text = match t(&self.cfg[k]) {
                                    "harbor" => "harbor".into(),
                                    "planner" => "effect=STRONG\nstyle=PLANNER\n".into(),
                                    s => format!("effect={}\n", s.to_uppercase()),
                                };
                                self.result(write(
                                    &config().join("harbor/glass-taskmgr"),
                                    &text,
                                    false,
                                ));
                                self.theme_check = Instant::now()
                            }
                        }
                        ui.end_row();
                    }
                });
                check(
                    ui,
                    "Warn when memory use reaches",
                    &mut self.cfg["notify_memory"],
                );
                let mut pct = n(&self.cfg["notify_at"]);
                if ui
                    .add(Slider::new(&mut pct, 50..=100).suffix("%"))
                    .changed()
                {
                    self.cfg["notify_at"] = json!(pct)
                }
                ui.horizontal(|ui| {
                    ui.label(format!("Harbor Task Manager {VERSION}"));
                    if ui.button("What’s new").clicked() {
                        self.news = true
                    }
                });
            });
        } else if ui.button("← All settings").clicked() {
            self.sub.clear()
        }
        Frame::group(ui.style()).show(ui, |ui| {
            ui.strong("Memory optimization");
            ui.label("Changes affect the whole system. Administrator authentication is required.");
            ui.monospace(read("/proc/swaps"));
            Grid::new("tuning").show(ui, |ui| {
                for ((_, v, min, max), name) in self.settings.iter_mut().zip([
                    "zram (% of RAM)",
                    "Swap file (GiB)",
                    "zswap",
                    "Swappiness",
                    "Cache pressure",
                ]) {
                    ui.label(name);
                    if name == "zswap" {
                        let mut on = *v == 1;
                        if ui.checkbox(&mut on, "Enabled").changed() {
                            *v = on as i32
                        }
                    } else {
                        ui.add(Slider::new(v, *min..=*max));
                    }
                    ui.end_row();
                }
                ui.label("Compression");
                ComboBox::from_id_salt("algo")
                    .selected_text(&self.algo)
                    .show_ui(ui, |ui| {
                        for a in ["lz4", "zstd", "lzo-rle"] {
                            ui.selectable_value(&mut self.algo, a.into(), a);
                        }
                    });
                ui.end_row();
                ui.label("zram-tools");
                ComboBox::from_id_salt("tools")
                    .selected_text(if self.tools.is_empty() {
                        "Unchanged"
                    } else {
                        &self.tools
                    })
                    .show_ui(ui, |ui| {
                        for a in ["", "install", "reinstall", "remove"] {
                            ui.selectable_value(
                                &mut self.tools,
                                a.into(),
                                if a.is_empty() { "Unchanged" } else { a },
                            );
                        }
                    });
                ui.end_row();
            });
            let mut changes: Vec<_> = self
                .params()
                .into_iter()
                .filter(|v| !self.original.contains(v))
                .collect();
            if !self.tools.is_empty() {
                changes.push(format!("tools={}", self.tools))
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!changes.is_empty(), Button::new("Apply changes"))
                    .clicked()
                {
                    let mut args = vec!["pkexec".into(), "/usr/libexec/harbor/harbor-swap".into()];
                    let prompt = format!("Apply these system changes?\n{}", changes.join("\n"));
                    args.extend(changes);
                    self.pending = Some((prompt, Action::Command(args)))
                }
                if ui.button("Reset form").clicked() {
                    self.read_tuning()
                }
            });
        });
    }
    pub fn dialogs(&mut self, ctx: &Context) {
        if self.news {
            let r = Modal::new("news".into()).show(ctx, |ui| {
                ui.set_width(485.);
                ui.heading("What’s new");
                ui.weak("Harbor Task Manager");
                ScrollArea::vertical().max_height(340.).show(ui, |ui| {
                    for (i, v) in releases().as_array().unwrap().iter().take(4).enumerate() {
                        Frame::group(ui.style()).inner_margin(12.).show(ui, |ui| {
                            ui.set_min_width(438.);
                            CollapsingHeader::new(
                                RichText::new(format!("Version {}      {}", t(&v[0]), t(&v[1])))
                                    .strong(),
                            )
                            .default_open(i == 0)
                            .show(ui, |ui| {
                                for change in v[2].as_array().unwrap() {
                                    ui.horizontal(|ui| {
                                        if i == 0 && fresh(&self.cfg, epoch()) {
                                            ui.label(
                                                RichText::new(" NEW ")
                                                    .strong()
                                                    .color(Color32::WHITE)
                                                    .background_color(Color32::from_rgb(
                                                        201, 33, 49,
                                                    )),
                                            );
                                        }
                                        ui.colored_label(self.accent, t(&change[0]));
                                        ui.add(Label::new(t(&change[1])).wrap());
                                    });
                                }
                            });
                        });
                    }
                });
                if ui.button("Done").clicked() {
                    ui.close()
                }
            });
            if r.should_close() {
                self.news = false
            }
            return;
        }
        if let Some((s, _)) = &self.pending {
            let mut yes = false;
            let r = Modal::new("confirm".into()).show(ctx, |ui| {
                ui.set_width(430.);
                ui.heading("Confirm action");
                ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                    ui.label(s);
                });
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        ui.close()
                    }
                    yes = ui.button("Continue").clicked();
                });
            });
            if yes {
                let (_, a) = self.pending.take().unwrap();
                self.execute(a)
            } else if r.should_close() {
                self.pending = None
            }
            return;
        }
        if let Some(cmd) = &mut self.cmd {
            let mut submit = false;
            let r = Modal::new("run".into()).show(ctx, |ui| {
                ui.heading("Run new task");
                ui.label("Enter a command, file, folder or URL.");
                let edit = ui.add(TextEdit::singleline(cmd).desired_width(440.));
                edit.request_focus();
                ui.horizontal(|ui| {
                    submit = ui.button("Run").clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                    if ui.button("Browse…").clicked() {
                        let p = out("zenity", &["--file-selection"]);
                        if !p.is_empty() {
                            *cmd = p
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        ui.close()
                    }
                });
            });
            if submit {
                let s = self.cmd.take().unwrap();
                let expanded = s
                    .strip_prefix("~/")
                    .map(|tail| home("HOME", "").join(tail).display().to_string())
                    .unwrap_or(s);
                let args = if let Ok(meta) = fs::metadata(&expanded) {
                    use std::os::unix::fs::PermissionsExt;
                    if meta.is_dir() || meta.permissions().mode() & 0o111 == 0 {
                        Some(vec!["xdg-open".into(), expanded])
                    } else {
                        Some(vec![expanded])
                    }
                } else if expanded.split_whitespace().count() == 1 && expanded.contains("://") {
                    Some(vec!["xdg-open".into(), expanded])
                } else {
                    shlex::split(&expanded)
                };
                if let Some(args) = args.filter(|v| !v.is_empty()) {
                    self.result(run(args))
                } else {
                    self.msg = "Invalid command".into()
                }
            } else if r.should_close() {
                self.cmd = None
            }
        }
        if let Some(p) = &self.properties {
            let mut open = true;
            Window::new("Properties").open(&mut open).show(ctx, |ui| {
                ui.heading(&p.name);
                ui.label(format!(
                    "PID {}   Parent {}   User {}   Nice {}   State {}",
                    p.pid, p.parent, p.user, p.nice, p.state
                ));
                ui.label(p.exe.display().to_string());
                ui.label(&p.cmd);
                ui.label(format!(
                    "Memory {}   Swap {}   Disk since last sample {}",
                    size(p.ram),
                    size(p.swap),
                    size(p.io)
                ));
                if ui.button("Copy command").clicked() {
                    ctx.copy_text(p.cmd.clone())
                }
            });
            if !open {
                self.properties = None
            }
        }
    }
}
#[test]
fn release_lifecycle() {
    let mut cfg = json!({"unknown":22});
    assert!(launch(&mut cfg, 100.));
    assert!(!launch(&mut cfg, 200.));
    assert!(fresh(&cfg, 259299.));
    assert!(!fresh(&cfg, 259300.));
    assert_eq!(cfg["unknown"], 22);
    let list = releases();
    assert_eq!(list[0][0], VERSION);
    assert_eq!(list.as_array().unwrap().len(), 4)
}
