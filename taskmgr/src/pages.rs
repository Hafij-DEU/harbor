use super::*;
pub const KEYS: [&str; 6] = ["name", "status", "cpu", "mem", "disk", "net"];
#[derive(Default)]
struct Row {
    key: String,
    group: usize,
    fields: Vec<String>,
    nums: Vec<f64>,
    ps: Vec<Proc>,
    image: Option<gio::Icon>,
}
fn pct(x: f64) -> String {
    if x < 0.05 {
        "0%".into()
    } else if x < 10. {
        format!("{x:.1}%")
    } else {
        format!("{x:.0}%")
    }
}
fn mb(n: u64) -> String {
    let x = n as f64 / 1048576.;
    if x >= 1000. {
        format!("{},{:05.1}", x as u64 / 1000, x % 1000.)
    } else {
        format!("{x:.1}")
    }
}
fn procs(key: String, name: String, ps: Vec<Proc>, page: usize) -> Row {
    let p = &ps[0];
    let cpu = ps.iter().map(|p| p.cpu).sum();
    let ram = ps.iter().map(|p| p.ram).sum();
    let disk = ps.iter().map(|p| p.rate).sum();
    let net: u64 = ps.iter().map(|p| p.sockets).sum();
    let status = if p.state == "T" {
        "Suspended"
    } else if p.state == "Z" {
        "Zombie"
    } else if p.nice == 19 {
        "Efficiency mode"
    } else {
        ""
    };
    let (fields, nums) = if page == 6 {
        (
            vec![
                name,
                p.pid.to_string(),
                if status.is_empty() {
                    "Running".into()
                } else {
                    status.into()
                },
                p.user.clone(),
                pct(cpu),
                format!("{} MB", mb(ram)),
                p.threads.to_string(),
                p.handles.to_string(),
                match p.nice {
                    ..=-10 => "High",
                    -9..=-1 => "Above normal",
                    0 => "Normal",
                    1..=9 => "Below normal",
                    _ => "Low",
                }
                .into(),
                p.cmd.clone(),
            ],
            vec![
                0.,
                p.pid as f64,
                0.,
                0.,
                cpu,
                ram as f64,
                p.threads as f64,
                p.handles as f64,
                p.nice as f64,
            ],
        )
    } else {
        (
            vec![
                if ps.len() > 1 {
                    format!("{name} ({})", ps.len())
                } else {
                    name
                },
                status.into(),
                pct(cpu),
                format!("{} MB", mb(ram)),
                if disk < 52429 {
                    "0 MB/s".into()
                } else {
                    format!("{} MB/s", mb(disk))
                },
                format!("{net} conn."),
            ],
            vec![0., 0., cpu, ram as f64, disk as f64, net as f64],
        )
    };
    Row {
        key,
        group: p.group,
        fields,
        nums,
        ps,
        image: None,
    }
}
impl View {
    pub fn table(self: &Rc<Self>, s: &App) {
        let page = s.page;
        let m = &s.model;
        let columns = match page {
            3 => vec![("Name", 0), ("CPU time", 152), ("Disk", 150)],
            4 => vec![
                ("Name", 0),
                ("Publisher", 150),
                ("Status", 120),
                (if s.alt { "Command" } else { "Startup impact" }, 155),
            ],
            6 => vec![
                ("Name", 0),
                ("PID", 80),
                ("Status", 104),
                ("User name", 115),
                ("CPU", 72),
                ("Memory (private)", 146),
                ("Threads", 92),
                ("Open files", 96),
                ("Priority", 108),
                ("Command line", 164),
            ],
            7 => vec![
                ("Name", 0),
                ("PID", 85),
                ("Description", 290),
                ("Status", 122),
                ("Scope", 94),
            ],
            _ => vec![
                (if page == 5 { "User" } else { "Name" }, 0),
                ("Status", 140),
                ("CPU", 84),
                ("Memory", 104),
                ("Disk", 96),
                ("Network", 100),
            ],
        };
        let visible = |i: usize| {
            page != 0
                || i == 0
                || !s.cfg["hidden_columns"]
                    .as_array()
                    .is_some_and(|a| a.contains(&json!(KEYS[i])))
        };
        let numeric = |i: usize| match page {
            3 => i > 0,
            6 => matches!(i, 1 | 4..=8),
            7 => i == 1,
            4 => false,
            _ => i >= 2,
        };
        let latest = |prefix: &str| {
            m.graphs
                .iter()
                .filter(|(k, _)| k.starts_with(prefix))
                .filter_map(|(_, a)| a.last().map(|v| v.1))
                .sum::<f64>()
        };
        let totals = [
            String::new(),
            String::new(),
            format!(
                "{:.0}%",
                m.graphs
                    .get("CPU")
                    .and_then(|v| v.last())
                    .map_or(0., |v| v.1)
            ),
            format!("{:.0}%", latest("Memory")),
            format!("{:.0}%", latest("Disk").min(100.)),
            format!("{:.0} Mbps", latest("Network") / 125000.),
        ];
        let header = h(0);
        self.content.append(&header);
        for (i, (title, width)) in columns.iter().enumerate() {
            if !visible(i) {
                continue;
            }
            let b = gtk::Button::new();
            b.add_css_class("col");
            let c = col(0);
            c.set_valign(Align::Center);
            if matches!(page, 0 | 5) && i >= 2 {
                let total = label(&totals[i], "hb-table-head-big");
                total.set_xalign(1.);
                c.append(&total)
            }
            let l = label(title, "hb-table-head");
            l.add_css_class("heading");
            if numeric(i) {
                l.set_xalign(1.)
            }
            c.append(&l);
            b.set_child(Some(&c));
            b.set_hexpand(i == 0);
            b.set_width_request(if i == 0 { 170 } else { *width });
            header.append(&b);
            let w = Rc::downgrade(self);
            let num = numeric(i);
            b.connect_clicked(move |_| {
                if let Some(v) = w.upgrade() {
                    let mut s = v.state.borrow_mut();
                    s.desc = if s.sort == i { !s.desc } else { num };
                    s.sort = i;
                    drop(s);
                    v.render()
                }
            });
        }
        let mut rows = vec![];
        let matches = |text: &str| s.q.is_empty() || text.to_lowercase().contains(&s.q);
        match page {
            3 => {
                for (k, x) in s.h["apps"].as_object().unwrap() {
                    let name = self
                        .apps
                        .get(&k.to_lowercase())
                        .map_or(t(&x["name"]), |a| &a.0);
                    if matches(name) {
                        let secs = f(&x["cpu"]) as u64;
                        rows.push(Row {
                            key: k.clone(),
                            fields: vec![
                                name.into(),
                                format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60),
                                size(n(&x["disk"])),
                            ],
                            nums: vec![0., f(&x["cpu"]), f(&x["disk"])],
                            image: self.apps.get(&k.to_lowercase()).and_then(|a| a.1.clone()),
                            ..Default::default()
                        })
                    }
                }
            }
            4 | 7 => {
                for x in &s.list {
                    if matches(&x.to_string()) {
                        let (key, fields) = if page == 4 {
                            (
                                "path",
                                vec![
                                    t(&x["name"]),
                                    t(&x["publisher"]),
                                    if s.alt {
                                        "Installed"
                                    } else if x["enabled"] == true {
                                        "Enabled"
                                    } else {
                                        "Disabled"
                                    },
                                    if s.alt { t(&x["exec"]) } else { impact(x, m) },
                                ],
                            )
                        } else {
                            (
                                "key",
                                vec![
                                    t(&x["unit"]),
                                    "",
                                    t(&x["description"]),
                                    t(&x["sub"]),
                                    t(&x["scope"]),
                                ],
                            )
                        };
                        let mut fields: Vec<String> =
                            fields.into_iter().map(String::from).collect();
                        if page == 7 && n(&x["pid"]) > 0 {
                            fields[1] = x["pid"].to_string()
                        }
                        rows.push(Row {
                            key: t(&x[key]).into(),
                            fields,
                            nums: vec![0., f(&x["pid"])],
                            ..Default::default()
                        })
                    }
                }
            }
            _ => {
                let real_names: BTreeMap<_, _> = read("/etc/passwd")
                    .lines()
                    .filter_map(|l| {
                        let mut w = l.split(':');
                        let k = w.next()?;
                        let name = w.nth(3)?.split(',').next()?;
                        (!name.is_empty()).then(|| (k.to_owned(), name.to_owned()))
                    })
                    .collect();
                let mut groups = BTreeMap::<(usize, String), Vec<Proc>>::new();
                for p in m.procs.values() {
                    let (mut group, mut key) = match page {
                        5 => (0, p.user.clone()),
                        6 => (0, format!("{}:{}", p.pid, p.start)),
                        _ => (
                            p.group,
                            if p.group == 0 {
                                p.app.clone()
                            } else {
                                p.name.clone()
                            },
                        ),
                    };
                    if page == 0 && group == 0 {
                        let id = key.to_lowercase();
                        if let Some(app) = self
                            .apps
                            .get(&id)
                            .or_else(|| self.apps.get(id.rsplit('.').next().unwrap()))
                            .or_else(|| self.apps.get(&p.name.to_lowercase()))
                        {
                            key = app.0.clone()
                        } else {
                            group = 1;
                            key = p.name.clone()
                        }
                    }
                    groups.entry((group, key)).or_default().push(p.clone());
                }
                for ((g, k), ps) in groups {
                    let p = &ps[0];
                    let app = self
                        .apps
                        .values()
                        .find(|a| a.0 == k)
                        .or_else(|| self.apps.get(&k.to_lowercase()))
                        .or_else(|| self.apps.get(&p.name.to_lowercase()));
                    let name = match page {
                        5 if s.cfg["full_name"] == true => {
                            real_names.get(&k).cloned().unwrap_or(k.clone())
                        }
                        5 => k.clone(),
                        6 => p.name.clone(),
                        _ if g == 0 => app.map_or_else(|| k.clone(), |a| a.0.clone()),
                        _ => k.clone(),
                    };
                    if !matches(&name)
                        && !ps
                            .iter()
                            .any(|p| matches(&format!("{} {} {} {}", p.pid, p.cmd, p.name, p.user)))
                    {
                        continue;
                    }
                    let mut r = procs(format!("{g}/{k}"), name, ps, page);
                    if page == 6
                        && s.cfg["full_name"] == true
                        && let Some(name) = real_names.get(&r.fields[3])
                    {
                        r.fields[3] = name.clone()
                    }
                    r.group = g;
                    if g == 0 && page != 5 {
                        r.image = app.and_then(|a| a.1.clone())
                    }
                    rows.push(r)
                }
            }
        };
        let grouped = page == 0 && s.cfg["group_by_type"] != false;
        rows.sort_by(|a, b| {
            let i = s.sort;
            let ord = if numeric(i) {
                a.nums[i].total_cmp(&b.nums[i])
            } else {
                a.fields[i].to_lowercase().cmp(&b.fields[i].to_lowercase())
            };
            (if grouped {
                a.group.cmp(&b.group)
            } else {
                std::cmp::Ordering::Equal
            })
            .then(if s.desc { ord.reverse() } else { ord })
        });
        self.keys.replace(
            rows.iter()
                .filter(|r| r.ps.len() > 1)
                .map(|r| r.key.clone())
                .collect(),
        );
        let list = gtk::ListBox::new();
        list.add_css_class("rows");
        self.content.append(&list);
        let mut counts = [0; 3];
        for r in &rows {
            counts[r.group] += 1
        }
        let mut last = None;
        let mut entries = vec![];
        for r in rows {
            if grouped && last != Some(r.group) {
                last = Some(r.group);
                let l = label(
                    &format!(
                        "{} ({})",
                        ["Apps", "Background processes", "System processes"][r.group],
                        counts[r.group]
                    ),
                    "hb-tm-group",
                );
                l.set_margin_start(10);
                l.set_height_request(30);
                let row = gtk::ListBoxRow::new();
                row.set_child(Some(&l));
                row.set_selectable(false);
                row.set_activatable(false);
                list.append(&row);
                entries.push(Row::default());
            }
            let expand = r.ps.len() > 1 && s.expanded.contains(&r.key);
            let children = if expand {
                r.ps.iter()
                    .map(|p| {
                        procs(
                            format!("pid:{}:{}", p.pid, p.start),
                            format!("{} ({})", p.name, p.pid),
                            vec![p.clone()],
                            page,
                        )
                    })
                    .collect()
            } else {
                vec![]
            };
            for (depth, r) in std::iter::once(r).chain(children).enumerate() {
                let line = h(0);
                let row = gtk::ListBoxRow::new();
                row.set_child(Some(&line));
                list.append(&row);
                let name = grow(boxy(Horizontal, 7, "hb-tm-namecell"));
                name.set_width_request(170);
                line.append(&name);
                if matches!(page, 0 | 5) {
                    if depth > 0 {
                        name.set_margin_start(22)
                    }
                    if r.ps.len() > 1 {
                        let b = self.btn(
                            if expand {
                                "pan-down-symbolic"
                            } else {
                                "pan-end-symbolic"
                            },
                            "",
                            true,
                            {
                                let key = r.key.clone();
                                move |v| v.expand(&key)
                            },
                        );
                        b.add_css_class("arrow");
                        name.append(&b)
                    } else {
                        let spacer = h(0);
                        spacer.set_width_request(16);
                        name.append(&spacer)
                    }
                }
                let image = if let Some(i) = &r.image {
                    gtk::Image::from_gicon(i)
                } else {
                    icon(match page {
                        5 => "avatar-default-symbolic",
                        4 | 3 => "application-x-executable",
                        _ => "application-x-executable-symbolic",
                    })
                };
                image.set_pixel_size(16);
                name.append(&image);
                name.append(&grow(clip(label(&r.fields[0], ""))));
                for (i, (_, width)) in columns.iter().enumerate().skip(1) {
                    if !visible(i) {
                        continue;
                    }
                    let l = clip(label(&r.fields[i], "hb-tm-cell"));
                    l.set_width_request(*width);
                    if numeric(i) {
                        l.set_xalign(1.)
                    }
                    if matches!(page, 0 | 5) {
                        let heat = match i {
                            2 => r.nums[i] * 0.016,
                            3 => r.nums[i] * 3. / m.mem("MemTotal:").max(1) as f64,
                            4 => r.nums[i] / 41943040.,
                            _ => 0.,
                        };
                        if heat >= 0.03 {
                            l.add_css_class(if heat >= 0.6 {
                                "hb-heat3"
                            } else if heat >= 0.25 {
                                "hb-heat2"
                            } else {
                                "hb-heat1"
                            })
                        }
                    }
                    line.append(&l)
                }
                if r.key == *self.selected.borrow() {
                    list.select_row(Some(&row))
                }
                entries.push(r)
            }
        }
        if entries.is_empty() {
            self.content
                .append(&label("No matching items", "hb-tm-empty"))
        }
        let entries = Rc::new(entries);
        let w = Rc::downgrade(self);
        let rs = entries.clone();
        list.connect_row_selected(move |_, row| {
            if let (Some(v), Some(row)) = (w.upgrade(), row) {
                let r = &rs[row.index() as usize];
                v.selected.replace(r.key.clone());
                v.state.borrow_mut().selected = r.ps.clone();
                v.refresh_tools()
            }
        });
        let w = Rc::downgrade(self);
        let rs = entries.clone();
        list.connect_row_activated(move |_, row| {
            if let Some(v) = w.upgrade() {
                let r = &rs[row.index() as usize];
                if r.ps.len() > 1 {
                    v.expand(&r.key)
                }
            }
        });
        let gesture = gtk::GestureClick::new();
        gesture.set_button(3);
        let w = Rc::downgrade(self);
        let l = list.downgrade();
        gesture.connect_pressed(move |_, _, x, y| {
            if let (Some(v), Some(l)) = (w.upgrade(), l.upgrade())
                && let Some(row) = l.row_at_y(y as i32)
                && row.is_selectable()
            {
                l.select_row(Some(&row));
                v.menu(&l, x, y)
            }
        });
        list.add_controller(gesture);
    }
    pub fn expand(self: &Rc<Self>, key: &str) {
        let mut s = self.state.borrow_mut();
        if !s.expanded.remove(key) {
            s.expanded.insert(key.into());
        }
        drop(s);
        self.render()
    }
}

fn impact(x: &Value, m: &Model) -> &'static str {
    if x["enabled"] != true {
        return "None";
    }
    let id = Path::new(t(&x["path"]))
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    let mut found = false;
    let (mut ticks, mut bytes) = (0u64, 0u64);
    for p in m.procs.values().filter(|p| p.app == id) {
        found = true;
        ticks += p.ticks;
        bytes += p.bytes
    }
    let cpu = ticks as f64 / unsafe { libc::sysconf(libc::_SC_CLK_TCK) } as f64;
    if !found {
        "Not measured"
    } else if cpu > 1. || bytes > 3 * 1024 * 1024 {
        "High"
    } else if cpu > 0.3 || bytes > 300 * 1024 {
        "Medium"
    } else {
        "Low"
    }
}
