use super::*;
pub fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1073741824.)
}
fn chart(m: &Model, key: &str, color: &str, small: bool) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    if small {
        area.set_size_request(72, 50);
        area.set_valign(Align::Center)
    } else {
        area.set_hexpand(true);
        area.set_vexpand(true)
    }
    let points = m.graphs.get(key).cloned().unwrap_or_default();
    let rgba = gdk::RGBA::parse(color).unwrap();
    let secondary = key
        .strip_prefix("IO ")
        .and_then(|k| m.graphs.get(&format!("Out {k}")))
        .cloned()
        .unwrap_or_default();
    let max = if key.starts_with("Network") || key.starts_with("IO ") {
        points
            .iter()
            .chain(&secondary)
            .map(|v| v.1)
            .fold(1., f64::max)
    } else {
        100.
    };
    area.set_draw_func(move |_, cr, w, h| {
        let (w, h) = (w as f64, h as f64);
        let rgb = |a| {
            cr.set_source_rgba(
                rgba.red().into(),
                rgba.green().into(),
                rgba.blue().into(),
                a,
            )
        };
        rgb(0.045);
        let _ = cr.paint();
        cr.set_line_width(1.);
        if !small {
            cr.set_source_rgba(0.55, 0.55, 0.55, 0.18);
            for i in 1..20 {
                let x = (w * i as f64 / 20.).floor() + 0.5;
                cr.move_to(x, 0.);
                cr.line_to(x, h)
            }
            for i in 1..10 {
                let y = (h * i as f64 / 10.).floor() + 0.5;
                cr.move_to(0., y);
                cr.line_to(w, y)
            }
            let _ = cr.stroke();
        }
        rgb(0.8);
        cr.rectangle(0.5, 0.5, w - 1., h - 1.);
        let _ = cr.stroke();
        if let Some((end, _)) = points.last() {
            let x = |time: f64| w * (1. - (end - time) / 60.);
            let first = x(points[0].0);
            cr.move_to(first, h);
            for &(t, v) in &points {
                cr.line_to(x(t), h * (1. - v / max))
            }
            rgb(1.);
            cr.set_line_width(1.4);
            let _ = cr.stroke_preserve();
            cr.line_to(w, h);
            cr.close_path();
            rgb(0.18);
            let _ = cr.fill();
            if !secondary.is_empty() {
                cr.set_dash(&[4., 3.], 0.);
                rgb(1.);
                for &(t, v) in &secondary {
                    cr.line_to(x(t), h * (1. - v / max))
                }
                let _ = cr.stroke();
            }
        }
    });
    area
}
fn pair(l: &str, r: &str, c: &str, d: &str) -> gtk::Box {
    let line = h(12);
    line.append(&grow(label(l, c)));
    line.append(&clip(label(r, d)));
    line
}
fn stat(g: &gtk::Grid, x: i32, y: i32, title: &str, value: &str) {
    let c = col(1);
    c.append(&label(title, "hb-tm-stat-label"));
    c.append(&label(value, "hb-tm-stat-value"));
    g.attach(&c, x, y, 1, 1)
}
impl View {
    pub fn performance(self: &Rc<Self>, s: &App) {
        let m = &s.model;
        let line = h(0);
        line.set_vexpand(true);
        self.content.append(&line);
        let list = gtk::ListBox::new();
        list.add_css_class("hb-tm-devlist");
        list.set_width_request(if self.compact.get() { 185 } else { 250 });
        line.append(&list);
        line.append(&boxy(Vertical, 0, "hb-tm-divider-v"));
        let cpu = read("/proc/cpuinfo");
        let prop = |key: &str| {
            cpu.lines()
                .find_map(|l| {
                    l.split_once(':')
                        .filter(|(k, _)| k.trim() == key)
                        .map(|(_, v)| v.trim())
                })
                .unwrap_or_default()
        };
        let speed = format!(
            "{:.2} GHz",
            cpu.lines()
                .filter_map(|l| l
                    .strip_prefix("cpu MHz")?
                    .split_once(':')?
                    .1
                    .trim()
                    .parse::<f64>()
                    .ok())
                .fold(0., f64::max)
                / 1000.
        );
        let last = |key: &str| m.graphs.get(key).and_then(|g| g.last()).map_or(0., |p| p.1);
        let mut selected = "CPU".to_string();
        let mut keys = vec![];
        let mut title = "CPU".into();
        let mut desc = prop("model name").to_owned();
        let mut color = "#3b82f6";
        let mut kind = "cpu";
        for (prefix, dev, tint) in [
            ("CPU", "cpu", "#3b82f6"),
            ("Memory", "memory", "#a855f7"),
            ("Swap", "swap", "#ec4899"),
            ("Disk", "disk", "#22c55e"),
            ("Network", "net", "#f97316"),
            ("GPU", "gpu", "#06b6d4"),
        ] {
            for (i, (key, data)) in m
                .graphs
                .iter()
                .filter(|(k, _)| *k == prefix || k.starts_with(&format!("{prefix} · ")))
                .enumerate()
            {
                let tint = if s.cfg["colors"] == "normal" {
                    "#4f98bd"
                } else {
                    tint
                };
                let value = data.last().map_or(0., |v| v.1);
                let pct = format!("{value:.0}%");
                let id = key.split(" · ").last().unwrap();
                let detail = &m.details[key];
                let (name, model, info) = match dev {
                    "cpu" => (
                        "CPU".into(),
                        prop("model name").into(),
                        format!("{pct}  {speed}"),
                    ),
                    "memory" | "swap" => {
                        let (total, used) = if dev == "memory" {
                            (m.mem("MemTotal:"), m.used())
                        } else {
                            (
                                m.mem("SwapTotal:"),
                                m.mem("SwapTotal:").saturating_sub(m.mem("SwapFree:")),
                            )
                        };
                        (
                            key.clone(),
                            gb(total),
                            format!("{}/{} ({pct})", gb(used).trim_end_matches(" GB"), gb(total)),
                        )
                    }
                    "disk" => (
                        format!("Disk {i} ({id})"),
                        read(format!("/sys/block/{id}/device/model")).trim().into(),
                        format!(
                            "{}\n{pct}",
                            if id.starts_with("nvme") {
                                "SSD (NVMe)"
                            } else if read(format!("/sys/block/{id}/queue/rotational")).trim()
                                == "1"
                            {
                                "HDD"
                            } else {
                                "SSD"
                            }
                        ),
                    ),
                    "net" => (
                        (if id.starts_with("wl") {
                            "Wi-Fi"
                        } else {
                            "Ethernet"
                        })
                        .into(),
                        id.into(),
                        format!(
                            "{id}\nS: {:.0} Kbps R: {:.0} Kbps",
                            last(&format!("Out {key}")) / 125.,
                            last(&format!("IO {key}")) / 125.
                        ),
                    ),
                    _ => (
                        format!("GPU {i}"),
                        detail.split("  ").next().unwrap().into(),
                        format!("{}\n{pct}", detail.split("  ").next().unwrap()),
                    ),
                };
                let row = gtk::ListBoxRow::new();
                row.add_css_class(&format!("hb-tm-dev-{dev}"));
                let l = h(12);
                l.append(&chart(m, key, tint, true));
                let text = grow(col(1));
                text.set_valign(Align::Center);
                text.append(&clip(label(&name, "hb-tm-devname")));
                text.append(&clip(label(&info, "hb-tm-devval")));
                l.append(&text);
                row.set_child(Some(&l));
                list.append(&row);
                if s.sub == *key || s.sub == format!("{dev}{i}") || dev == "cpu" && s.sub == "cores"
                {
                    selected = key.clone();
                    kind = dev;
                    color = tint;
                    title = name;
                    desc = model;
                    list.select_row(Some(&row))
                }
                keys.push(key.clone());
            }
        }
        self.graph.replace(selected.clone());
        let w = Rc::downgrade(self);
        list.connect_row_activated(move |_, r| {
            if let Some(v) = w.upgrade() {
                v.state.borrow_mut().sub = keys[r.index() as usize].clone();
                v.render()
            }
        });
        let pane = grow(col(2));
        pad(&pane, 22, 6);
        pane.set_margin_bottom(16);
        pane.add_css_class(&format!("hb-tm-view-{kind}"));
        line.append(&pane);
        let hw = if kind == "memory" {
            hardware()
        } else {
            BTreeMap::new()
        };
        if let Some(total) = hw.get("total") {
            desc = format!(
                "{} {}",
                gb(num(total)),
                hw.get("TYPE").map_or("", String::as_str)
            )
        }
        let header = pair(&title, &desc, "hb-tm-perf-title", "hb-tm-perf-model");
        pane.append(&header);
        if kind == "memory" {
            header.append(&self.btn("", "Free up memory", true, |v| v.go("sweep")));
            header.append(&self.btn("view-more-symbolic", "", true, |v| {
                v.go("settings:optimization")
            }))
        }
        let cores =
            s.sub == "cores" || s.cfg["cpu_graph"] == "logical" || s.cfg["cpu_graph"] == "cores";
        if kind == "cpu" {
            let b = self.btn("view-more-symbolic", "", true, move |v| {
                let menu = col(0);
                for (name, mode) in [
                    ("Overall utilization", "overall"),
                    ("Logical processors", "cores"),
                ] {
                    menu.append(&v.btn("", name, true, move |v| {
                        let mut s = v.state.borrow_mut();
                        s.cfg["cpu_graph"] = json!(mode);
                        s.sub = "CPU".into();
                        s.save_cfg();
                        drop(s);
                        v.render()
                    }))
                }
                v.popup(&v.head, v.head.width() as f64 - 30., 70., &menu)
            });
            b.set_tooltip_text(Some("Change graph to"));
            header.append(&b)
        }
        let memory_max = gb(m.mem("MemTotal:"));
        let swap_max = gb(m.mem("SwapTotal:"));
        pane.append(&pair(
            match kind {
                "memory" => "Memory usage",
                "swap" => "Swap usage",
                "disk" => "Active time",
                "net" => "Throughput",
                _ => "% Utilization",
            },
            if kind == "net" {
                "Auto"
            } else if kind == "memory" {
                &memory_max
            } else if kind == "swap" {
                &swap_max
            } else {
                "100%"
            },
            "hb-tm-axis",
            "hb-tm-axis",
        ));
        let logical = m
            .graphs
            .keys()
            .filter(|k| k.starts_with("CPU") && *k != "CPU")
            .count();
        if kind == "cpu" && cores {
            let g = gtk::Grid::new();
            g.set_column_spacing(5);
            g.set_row_spacing(5);
            g.set_row_homogeneous(true);
            g.set_column_homogeneous(true);
            let width = (logical as f64).sqrt().ceil() as i32;
            for i in 0..logical as i32 {
                let key = format!("CPU{i}");
                let a = chart(m, &key, color, false);
                a.set_tooltip_text(Some(&key));
                g.attach(&a, i % width, i / width, 1, 1)
            }
            pane.append(&g)
        } else {
            let graph = chart(m, &selected, color, false);
            graph.set_height_request(if kind == "memory" { 220 } else { 180 });
            pane.append(&graph)
        }
        pane.append(&pair("60 seconds", "0", "hb-tm-axis", "hb-tm-axis"));
        if kind == "memory" {
            memory(&pane, m, &hw, color);
            return;
        }
        let io = format!("IO {selected}");
        let outgoing = format!("Out {selected}");
        if matches!(kind, "disk" | "swap") {
            let block = pair(
                if kind == "disk" {
                    "Disk transfer rate (read solid, write dashed)"
                } else {
                    "Swap activity (in solid, out dashed)"
                },
                &format!("{}/s", size(last(&io).max(last(&outgoing)) as _)),
                "hb-tm-axis",
                "hb-tm-axis",
            );
            block.set_margin_top(10);
            pane.append(&block);
            let graph = chart(m, &io, color, false);
            graph.set_height_request(90);
            graph.set_vexpand(false);
            pane.append(&graph);
            pane.append(&pair("60 seconds", "0", "hb-tm-axis", "hb-tm-axis"));
        }
        let bottom = h(32);
        bottom.set_margin_top(12);
        pane.append(&bottom);
        let g = gtk::Grid::new();
        g.set_column_spacing(38);
        g.set_row_spacing(14);
        bottom.append(&g);
        if kind == "cpu" {
            let val = m
                .graphs
                .get("CPU")
                .and_then(|a| a.last())
                .map_or(0., |a| a.1);
            stat(&g, 0, 0, "Utilization", &format!("{val:.0}%"));
            stat(&g, 1, 0, "Speed", &speed);
            stat(&g, 0, 1, "Processes", &m.procs.len().to_string());
            stat(
                &g,
                1,
                1,
                "Threads",
                &m.procs.values().map(|p| p.threads).sum::<u64>().to_string(),
            );
            stat(
                &g,
                2,
                1,
                "File handles",
                &m.procs.values().map(|p| p.handles).sum::<u64>().to_string(),
            );
            let t = read("/proc/uptime")
                .split('.')
                .next()
                .map(num)
                .unwrap_or_default();
            stat(
                &g,
                0,
                2,
                "Up time",
                &format!(
                    "{}:{:02}:{:02}:{:02}",
                    t / 86400,
                    t / 3600 % 24,
                    t / 60 % 60,
                    t % 60
                ),
            );
            let kv = grow(gtk::Grid::new());
            kv.set_column_spacing(22);
            kv.set_row_spacing(4);
            bottom.append(&kv);
            let mut sockets = BTreeSet::new();
            let mut physical = BTreeSet::new();
            let mut cache = BTreeMap::new();
            for i in 0..logical {
                let root = format!("/sys/devices/system/cpu/cpu{i}");
                let socket = read(format!("{root}/topology/physical_package_id"));
                sockets.insert(socket.clone());
                physical.insert((socket, read(format!("{root}/topology/core_id"))));
                for path in dirs(format!("{root}/cache")) {
                    if !path.join("level").exists() {
                        continue;
                    }
                    cache.insert(
                        (
                            num(&read(path.join("level"))),
                            read(path.join("shared_cpu_list")),
                            read(path.join("type")),
                        ),
                        num(read(path.join("size")).trim().trim_end_matches('K')),
                    );
                }
            }
            let cached = |level| {
                let n: u64 = cache
                    .iter()
                    .filter(|(k, _)| k.0 == level)
                    .map(|(_, v)| v)
                    .sum();
                if n > 1023 {
                    format!("{} MB", n / 1024)
                } else {
                    format!("{n} KB")
                }
            };
            for (i, (k, v)) in [
                (
                    "Base speed",
                    format!(
                        "{:.2} GHz",
                        num(&read("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency")) as f64
                            / 1e6
                    ),
                ),
                ("Sockets", sockets.len().to_string()),
                ("Cores", physical.len().to_string()),
                ("Logical processors", logical.to_string()),
                (
                    "Virtualization",
                    if prop("flags").contains("vmx") {
                        "Supported (VT-x)"
                    } else if prop("flags").contains("svm") {
                        "Supported (AMD-V)"
                    } else {
                        "Unavailable"
                    }
                    .into(),
                ),
                ("L1 cache", cached(1)),
                ("L2 cache", cached(2)),
                ("L3 cache", cached(3)),
            ]
            .into_iter()
            .enumerate()
            {
                kv.attach(&label(&format!("{k}:"), "hb-tm-kv-label"), 0, i as _, 1, 1);
                kv.attach(&label(&v, "hb-tm-kv-value"), 1, i as _, 1, 1)
            }
        } else {
            let device = selected.split(" · ").last().unwrap_or_default();
            let rate = |k: &str| format!("{}/s", size(last(k) as _));
            let data = col(3);
            bottom.append(&data);
            match kind {
                "swap" => {
                    let free = m.mem("SwapFree:");
                    let total = m.mem("SwapTotal:");
                    stat(&g, 0, 0, "In use", &gb(total.saturating_sub(free)));
                    stat(&g, 1, 0, "Available", &gb(free));
                    stat(&g, 0, 1, "Swap in", &rate(&io));
                    stat(&g, 1, 1, "Swap out", &rate(&outgoing));
                    for (key, val) in [
                        ("Total", gb(total)),
                        (
                            "Devices",
                            read("/proc/swaps").lines().skip(1).count().to_string(),
                        ),
                        ("Swappiness", read("/proc/sys/vm/swappiness").trim().into()),
                    ] {
                        data.append(&pair(key, &val, "hb-tm-kv-label", "hb-tm-kv-value"))
                    }
                    pane.append(&label("Swap devices", "hb-tm-perf-sub"));
                }
                "disk" => {
                    stat(&g, 0, 0, "Active time", &format!("{:.0}%", last(&selected)));
                    stat(
                        &g,
                        1,
                        0,
                        "Average response time",
                        m.details.get(&io).map_or("—", String::as_str),
                    );
                    stat(&g, 0, 1, "Read speed", &rate(&io));
                    stat(&g, 1, 1, "Write speed", &rate(&outgoing));
                    data.append(&pair(
                        "Capacity",
                        &gb(num(&read(format!("/sys/block/{device}/size"))) * 512),
                        "hb-tm-kv-label",
                        "hb-tm-kv-value",
                    ));
                    data.append(&pair("Device", device, "hb-tm-kv-label", "hb-tm-kv-value"));
                }
                "net" => {
                    stat(
                        &g,
                        0,
                        0,
                        "Send",
                        &format!("{:.0} Kbps", last(&outgoing) / 125.),
                    );
                    stat(
                        &g,
                        0,
                        1,
                        "Receive",
                        &format!("{:.0} Kbps", last(&io) / 125.),
                    );
                    for (k, file) in [
                        ("Adapter name", ""),
                        ("State", "operstate"),
                        ("Link speed (Mbps)", "speed"),
                        ("Hardware address", "address"),
                    ] {
                        let v = if file.is_empty() {
                            device.into()
                        } else {
                            read(format!("/sys/class/net/{device}/{file}"))
                        };
                        data.append(&pair(
                            k,
                            if v.is_empty() { "—" } else { v.trim() },
                            "hb-tm-kv-label",
                            "hb-tm-kv-value",
                        ))
                    }
                    for line in out("ip", &["-o", "address", "show", "dev", device]).lines() {
                        let mut fields = line.split_whitespace();
                        if let (Some(family), Some(ip)) = (fields.nth(2), fields.next()) {
                            data.append(&pair(
                                if family == "inet" {
                                    "IPv4 address"
                                } else {
                                    "IPv6 address"
                                },
                                ip,
                                "hb-tm-kv-label",
                                "hb-tm-kv-value",
                            ))
                        }
                    }
                }
                _ => {
                    stat(&g, 0, 0, "Utilization", &format!("{:.0}%", last(&selected)));
                    data.append(&pair("Device", device, "hb-tm-kv-label", "hb-tm-kv-value"));
                }
            }
            let detail = label(
                m.details.get(&selected).map_or("", String::as_str),
                "hb-tm-kv-value",
            );
            detail.set_wrap(true);
            detail.set_selectable(true);
            pane.append(&detail);
            if kind == "swap" {
                pane.append(
                    &self.btn("emblem-system-symbolic", "Memory optimization", true, |v| {
                        v.go("settings:optimization")
                    }),
                )
            }
        }
    }
}
fn hardware() -> BTreeMap<String, String> {
    let mut dmi = read("/run/udev/data/+dmi:id");
    if !dmi.contains("MEMORY_DEVICE_") {
        dmi = out(
            "udevadm",
            &["info", "-q", "property", "/sys/devices/virtual/dmi/id"],
        )
    }
    let mut devs = BTreeMap::<_, BTreeMap<_, _>>::new();
    for l in dmi.lines() {
        if let Some((i, pair)) = l
            .trim_start_matches("E:")
            .strip_prefix("MEMORY_DEVICE_")
            .and_then(|s| s.split_once('_'))
            && let Some((k, v)) = pair.split_once('=')
        {
            devs.entry(i).or_default().insert(k, v);
        }
    }
    let slots = devs.len();
    devs.retain(|_, d| d.get("SIZE").is_some_and(|v| num(v) > 0));
    let mut data = BTreeMap::new();
    if let Some(d) = devs.values().next() {
        for (k, v) in d {
            data.insert(k.to_string(), v.to_string());
        }
        data.insert("slots".into(), format!("{} of {slots}", devs.len()));
        let total: u64 = devs.values().map(|d| num(d["SIZE"])).sum();
        data.insert("total".into(), total.to_string());
    }
    data
}
fn memory(pane: &gtk::Box, m: &Model, hw: &BTreeMap<String, String>, color: &str) {
    let total = m.mem("MemTotal:").max(1);
    let avail = m.mem("MemAvailable:");
    let free = m.mem("MemFree:").min(avail);
    let cached = avail - free;
    let title = label("Memory composition", "hb-tm-axis");
    title.set_margin_top(10);
    pane.append(&title);
    let area = gtk::DrawingArea::new();
    area.set_height_request(44);
    pane.append(&area);
    let rgba = gdk::RGBA::parse(color).unwrap();
    area.set_draw_func(move |_, cr, w, h| {
        let mut x = 0.;
        cr.set_line_width(1.);
        for (n, a) in [
            (total.saturating_sub(avail), 0.4),
            (cached, 0.16),
            (free, 0.025),
        ] {
            let width = w as f64 * n as f64 / total as f64;
            cr.rectangle(x + 0.5, 0.5, width, h as f64 - 1.);
            cr.set_source_rgba(
                rgba.red().into(),
                rgba.green().into(),
                rgba.blue().into(),
                a,
            );
            let _ = cr.fill_preserve();
            cr.set_source_rgba(
                rgba.red().into(),
                rgba.green().into(),
                rgba.blue().into(),
                0.85,
            );
            let _ = cr.stroke();
            x += width;
        }
    });
    let legend = h(8);
    pad(&legend, 0, 5);
    pane.append(&legend);
    for (k, v, cls) in [
        ("In use", m.used(), "solid"),
        ("Cached", cached, "cached"),
        ("Free", free, "free"),
    ] {
        let square = boxy(Vertical, 0, "hb-tm-legend");
        square.add_css_class(&format!("hb-tm-legend-{cls}"));
        square.set_valign(Align::Center);
        legend.append(&square);
        legend.append(&label(k, "hb-tm-legend-name"));
        let val = label(&gb(v), "hb-tm-legend-value");
        val.set_margin_end(12);
        legend.append(&val)
    }
    let g = gtk::Grid::new();
    g.set_column_homogeneous(true);
    g.set_row_spacing(14);
    g.set_column_spacing(24);
    pad(&g, 0, 10);
    pane.append(&g);
    for (i, (name, val, of, hint)) in [
        ("In use", m.used(), total, "Used by apps and the system"),
        ("Available", avail, 0, "Free to use right now"),
        (
            "Cached",
            cached,
            0,
            "Recent files kept for speed, given back when needed",
        ),
        (
            "Swap used",
            m.mem("SwapTotal:").saturating_sub(m.mem("SwapFree:")),
            m.mem("SwapTotal:"),
            "Moved out of RAM to make room",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let c = col(2);
        c.append(&label(name, "hb-tm-stat-label"));
        let l = h(5);
        l.append(&label(&gb(val), "hb-tm-stat-value"));
        if of > 0 {
            l.append(&label(&format!("of {}", gb(of)), "hb-tm-stat-of"))
        }
        c.append(&l);
        c.append(&clip(label(hint, "hb-tm-stat-hint")));
        g.attach(&c, i as i32 % 2, i as i32 / 2, 1, 1)
    }
    for z in &m.zram {
        let c = boxy(Vertical, 4, "hb-tm-mem-card");
        pad(&c, 0, 7);
        c.append(&label("Compressed memory", "hb-tm-mem-card-title"));
        let ram = n(&z["ram"]);
        c.append(&label(
            &format!(
                "{} of swapped data is packed into {} of RAM, {:.1}× smaller.",
                size(n(&z["stored"])),
                size(ram),
                f(&z["stored"]) / ram.max(1) as f64
            ),
            "hb-tm-mem-card-text",
        ));
        c.append(&label(t(&z["device"]), "hb-tm-note"));
        pane.append(&c)
    }
    if !hw.is_empty() {
        let card = boxy(Vertical, 5, "hb-tm-mem-card");
        card.set_margin_top(6);
        card.append(&label("RAM hardware", "hb-tm-mem-card-title"));
        let get = |k: &str| hw.get(k).map_or("—", String::as_str);
        let installed = num(get("total"));
        let g = gtk::Grid::new();
        g.set_column_spacing(20);
        g.set_row_spacing(5);
        for (i, (k, v)) in [
            ("Speed", format!("{} MT/s", get("CONFIGURED_SPEED_MTS"))),
            ("Rated speed", format!("{} MT/s", get("SPEED_MTS"))),
            ("Type", get("TYPE").into()),
            ("Installed", gb(installed)),
            ("Form factor", get("FORM_FACTOR").into()),
            ("Hardware reserved", size(installed.saturating_sub(total))),
            ("Slots used", get("slots").into()),
            ("Voltage", get("CONFIGURED_VOLTAGE").into()),
            ("Maker", get("MANUFACTURER").into()),
            ("Part number", get("PART_NUMBER").into()),
        ]
        .into_iter()
        .enumerate()
        {
            let x = i as i32 % 2 * 2;
            g.attach(&label(k, "hb-tm-kv-label"), x, i as i32 / 2, 1, 1);
            g.attach(
                &grow(clip(label(&v, "hb-tm-kv-value"))),
                x + 1,
                i as i32 / 2,
                1,
                1,
            )
        }
        card.append(&g);
        pane.append(&card)
    }
}
