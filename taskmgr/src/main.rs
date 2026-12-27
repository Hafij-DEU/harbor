mod desktop;
mod glass;
mod model;
mod pages;
mod process;
mod sweep;
use desktop::*;
use model::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    time::{Duration, Instant, SystemTime},
};
const VERSION: &str = env!("CARGO_PKG_VERSION");
const ID: &str = "io.github.hafij_deu.Harbor.TaskManager";
const PAGES: [(&str, &str); 9] = [
    ("processes", "Processes"),
    ("performance", "Performance"),
    ("sweep", "Memory Sweep"),
    ("history", "App history"),
    ("startup", "Startup apps"),
    ("users", "Users"),
    ("details", "Details"),
    ("services", "Services"),
    ("settings", "Settings"),
];
fn epoch() -> f64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
fn n(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default()
}
fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_default()
}
fn t(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn dry() -> bool {
    env::var("HARBOR_DRY_RUN").as_deref() == Ok("1")
}
fn launch(c: &mut Value, now: f64) -> bool {
    let show = c["last_seen_version"] != VERSION;
    if !c["first_launch"].is_object() {
        c["first_launch"] = json!({})
    }
    if !c["first_launch"][VERSION].is_number() {
        c["first_launch"][VERSION] = json!(now)
    }
    c["last_seen_version"] = json!(VERSION);
    show
}
fn fresh(c: &Value, now: f64) -> bool {
    (0.0..259200.).contains(&(now - f(&c["first_launch"][VERSION])))
}
fn cfg_path() -> PathBuf {
    config().join("harbor/taskmgr.json")
}
fn hist_path() -> PathBuf {
    data().join("harbor/app-history.json")
}
enum Action {
    Processes(String, Vec<Proc>),
    Files(Vec<sweep::Item>),
    Command(Vec<String>),
    Clear,
}
struct Sample {
    model: Model,
    history: Value,
    page: usize,
    alt: bool,
    folder: Option<PathBuf>,
    list: Vec<Value>,
    items: Vec<sweep::Item>,
    report: Value,
}
impl Sample {
    fn collect(&mut self) {
        self.model.sample(&mut self.history, self.page == 2);
        match self.page {
            2 => {
                self.report = self.model.report();
                self.items = self.model.items(self.folder.as_deref())
            }
            4 => self.list = entries(self.alt),
            7 => {
                for user in [false, true] {
                    for mut unit in services(user) {
                        unit["scope"] = json!(if user { "User" } else { "System" });
                        unit["key"] = json!(format!("{}:{}", unit["scope"], unit["unit"]));
                        self.list.push(unit)
                    }
                }
            }
            _ => {}
        }
    }
}
struct App {
    sampler: Option<mpsc::Receiver<Sample>>,
    cfg: Value,
    h: Value,
    page: usize,
    sub: String,
    q: String,
    model: Model,
    news: bool,
    msg: String,
    next: Instant,
    save: Instant,
    alert: f64,
    selected: Vec<Proc>,
    pending: Option<(String, Action)>,
    sort: usize,
    desc: bool,
    expanded: BTreeSet<String>,
    list: Vec<Value>,
    alt: bool,
    folder: Option<PathBuf>,
    items: Vec<sweep::Item>,
    report: Value,
    settings: Vec<(String, i32, i32, i32)>,
    algo: String,
    tools: String,
    original: Vec<String>,
    job: Option<mpsc::Receiver<Result<(), String>>>,
}
impl App {
    fn new(page: &str) -> Result<Self, String> {
        let mut cfg = load(&cfg_path(), json!({}))?;
        let defaults = json!({"start_page":"processes","interval":"Normal","group_by_type":true,"notify_memory":true,"notify_at":90,"colors":"colorful","cpu_graph":"overall","hidden_columns":[],"glass":"global"});
        for (k, v) in defaults.as_object().unwrap() {
            if cfg[k].is_null() {
                cfg[k] = v.clone()
            }
        }
        let h = load(&hist_path(), json!({"since":epoch(),"apps":{}}))?;
        if !h["apps"].is_object() {
            return Err("Invalid history. File left untouched.".into());
        }
        let own = read(glass::path());
        if !own.is_empty() {
            cfg["glass"] = json!(glass::choice(&own));
        }
        let news = launch(&mut cfg, epoch());
        let start = if page.is_empty() {
            t(&cfg["start_page"])
        } else {
            page
        }
        .to_owned();
        let now = Instant::now();
        let mut a = Self {
            sampler: None,
            cfg,
            h,
            page: 0,
            sub: String::new(),
            q: String::new(),
            model: Model::default(),
            news,
            msg: String::new(),
            next: now,
            save: now,
            alert: 0.,
            selected: vec![],
            pending: None,
            sort: 0,
            desc: false,
            expanded: BTreeSet::new(),
            list: vec![],
            alt: false,
            folder: None,
            items: vec![],
            report: Value::Null,
            settings: vec![],
            algo: String::new(),
            tools: String::new(),
            original: vec![],
            job: None,
        };
        a.go(&start);
        a.read_tuning();
        Ok(a)
    }
    fn go(&mut self, s: &str) {
        let (k, sub) = s.split_once(':').unwrap_or((s, ""));
        self.page = PAGES.iter().position(|p| p.0 == k).unwrap_or_default();
        self.sub = match (self.page, sub) {
            (1, "") => "CPU".into(),
            (1, "cpu") => "CPU".into(),
            (1, "memory") => "Memory".into(),
            (1, "swap") => "Swap".into(),
            (2, "") => "apps".into(),
            _ => sub.into(),
        };
        self.q.clear();
        self.selected.clear();
        self.alt = false;
        self.folder = None;
        self.list.clear();
        self.items.clear();
        self.report = Value::Null;
        self.next = Instant::now();
    }
    fn save_cfg(&mut self) {
        if let Err(e) = write(&cfg_path(), &self.cfg.to_string(), false) {
            self.msg = e
        }
    }
    fn result(&mut self, r: Result<(), String>) {
        self.msg = r.err().unwrap_or_else(|| {
            if dry() {
                "Dry run • No changes made".into()
            } else {
                "Done".into()
            }
        });
        self.next = Instant::now()
    }
    fn execute(&mut self, action: Action) {
        self.sampler = None;
        let r = match action {
            Action::Clear => {
                if !dry() {
                    self.h = json!({"since":epoch(),"apps":{}});
                    write(&hist_path(), &self.h.to_string(), false)
                } else {
                    Ok(())
                }
            }
            Action::Processes(a, ps) => {
                if let Err(e) = ps.iter().try_for_each(Proc::verify) {
                    self.result(Err(e));
                    return;
                }
                let mut privileged = vec![
                    "pkexec".into(),
                    "/usr/libexec/harbor/harbor-process".into(),
                    a.clone(),
                ];
                if !dry() {
                    for p in ps.iter().rev() {
                        match process::apply(p.pid, p.start, &a) {
                            Ok(()) => {}
                            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                                privileged.push(format!("{}:{}", p.pid, p.start))
                            }
                            Err(e) if e.raw_os_error() == Some(libc::ESRCH) => {}
                            Err(e) => {
                                self.result(Err(e.to_string()));
                                return;
                            }
                        }
                    }
                }
                if privileged.len() > 3 {
                    self.execute(Action::Command(privileged));
                    return;
                }
                self.selected.clear();
                Ok(())
            }
            Action::Files(items) => {
                if self.job.is_some() {
                    self.msg = "Wait for the current operation".into();
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.job = Some(rx);
                std::thread::spawn(move || {
                    let mut model = Model::default();
                    model.sample(&mut Value::Null, true);
                    let result = items.iter().try_for_each(|i| model.remove(i));
                    let _ = tx.send(result);
                });
                self.msg = "Checking files…".into();
                return;
            }
            Action::Command(args) => {
                if self.job.is_some() {
                    self.msg = "Wait for the current operation".into();
                    return;
                }
                let (tx, rx) = mpsc::channel();
                self.job = Some(rx);
                std::thread::spawn(move || tx.send(run(args)));
                self.msg = "Working…".into();
                return;
            }
        };
        self.result(r)
    }
    fn refresh(&mut self) {
        if self.sampler.is_none() && self.next <= Instant::now() {
            let mut sample = Sample {
                model: self.model.clone(),
                history: self.h.clone(),
                page: self.page,
                alt: self.alt,
                folder: self.folder.clone(),
                list: vec![],
                items: vec![],
                report: Value::Null,
            };
            let (tx, rx) = mpsc::channel();
            self.sampler = Some(rx);
            let collect = move || {
                sample.collect();
                let _ = tx.send(sample);
            };
            if cfg!(test) {
                collect()
            } else {
                std::thread::spawn(collect);
            }
        }
        let Some(rx) = &self.sampler else { return };
        let sample = match rx.try_recv() {
            Ok(s) => s,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => {
                self.sampler = None;
                self.msg = "Sampling interrupted".into();
                return;
            }
        };
        self.sampler = None;
        self.model = sample.model;
        self.h = sample.history;
        if (sample.page, sample.alt, &sample.folder) != (self.page, self.alt, &self.folder) {
            self.next = Instant::now();
            return;
        }
        self.report = sample.report;
        self.items = sample.items;
        self.list = sample.list;
        let pct = 100. * self.model.used() as f64 / self.model.mem("MemTotal:").max(1) as f64;
        if self.cfg["notify_memory"] == true
            && pct >= f(&self.cfg["notify_at"])
            && epoch() - self.alert >= 600.
        {
            self.alert = epoch();
            self.msg =
                format!("Memory is {pct:.0}% full. Open Memory Sweep to see what’s using RAM.");
            if !dry() {
                let body = self.msg.clone();
                std::thread::spawn(move || {
                    if out(
                        "notify-send",
                        &[
                            "-a",
                            "Reefora Tasks",
                            "-u",
                            "critical",
                            "-A",
                            "sweep=Open Memory Sweep",
                            "High memory use",
                            &body,
                        ],
                    ) == "sweep"
                    {
                        let _ = run(vec![
                            "harbor-taskmgr".into(),
                            "--page".into(),
                            "sweep".into(),
                        ]);
                    }
                });
            }
        }
        if self.save.elapsed().as_secs() >= 30 {
            if let Err(e) = write(&hist_path(), &self.h.to_string(), false) {
                self.msg = e
            }
            self.save = Instant::now()
        }
        self.next = Instant::now()
            + Duration::from_millis(match t(&self.cfg["interval"]) {
                "High" => 500,
                "Low" => 4000,
                "Paused" => 31536000000,
                _ => 1000,
            });
    }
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
}
use adw::prelude::*;
use gtk::{
    Align,
    Orientation::{Horizontal, Vertical},
    gdk, gio, glib,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
mod controls;
#[path = "../../shared/update.rs"]
mod update;
mod update_prompt;
mod performance;
fn releases() -> Value {
    let mut r: Value = serde_json::from_str(include_str!("../releases.json")).unwrap();
    r.as_array_mut().unwrap().truncate(4);
    r
}
fn main() -> glib::ExitCode {
    let args: Vec<_> = env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("Reefora Tasks {VERSION}");
        return glib::ExitCode::SUCCESS;
    }
    if args.get(1).is_some_and(|x| x == "sweep-report") {
        sweep::print_report(args.iter().any(|x| x == "--json"));
        return glib::ExitCode::SUCCESS;
    }
    let app = adw::Application::builder()
        .application_id(ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    let current = RefCell::<Option<Rc<View>>>::default();
    app.connect_command_line(move |app, cmd| {
        let args = cmd.arguments();
        let page = args
            .windows(2)
            .find(|w| w[0] == "--page")
            .and_then(|w| w[1].to_str())
            .unwrap_or_default();
        if let Some(v) = current.borrow().as_ref() {
            if !page.is_empty() {
                v.go(page)
            }
            v.win.present();
            return glib::ExitCode::SUCCESS;
        }
        let state = match App::new(page) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{e}");
                return glib::ExitCode::FAILURE;
            }
        };
        let v = View::new(app, state);
        v.start();
        current.replace(Some(v));
        glib::ExitCode::SUCCESS
    });
    app.run()
}
fn boxy(o: gtk::Orientation, spacing: i32, class: &str) -> gtk::Box {
    let b = gtk::Box::new(o, spacing);
    if !class.is_empty() {
        b.add_css_class(class)
    }
    b
}
fn h(s: i32) -> gtk::Box {
    boxy(Horizontal, s, "")
}
fn col(s: i32) -> gtk::Box {
    boxy(Vertical, s, "")
}
fn pad(w: &impl IsA<gtk::Widget>, x: i32, y: i32) {
    w.set_margin_start(x);
    w.set_margin_end(x);
    w.set_margin_top(y);
    w.set_margin_bottom(y)
}
fn label(s: &str, c: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(s));
    l.set_xalign(0.);
    if !c.is_empty() {
        l.add_css_class(c)
    }
    l
}
fn grow<T: IsA<gtk::Widget>>(w: T) -> T {
    w.set_hexpand(true);
    w
}
fn clip(l: gtk::Label) -> gtk::Label {
    l.set_ellipsize(gtk::pango::EllipsizeMode::End);
    l
}
fn scroll(w: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(w)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .build()
}
fn icon(s: &str) -> gtk::Image {
    let i = gtk::Image::from_icon_name(s);
    i.set_pixel_size(16);
    i
}
fn clear(b: &gtk::Box) {
    while let Some(w) = b.first_child() {
        b.remove(&w)
    }
}
fn style(css: &gtk::CssProvider, cfg: &Value) {
    let dark = adw::StyleManager::default().is_dark();
    let mut body = include_str!("../theme.css").to_owned();
    let palette = include_str!("../palette.ini")
        .split("[light]")
        .nth(usize::from(!dark))
        .unwrap();
    for (k, v) in palette.lines().rev().filter_map(|s| s.split_once('=')) {
        body = body.replace(&format!("${k}"), v)
    }
    let glass = ["glass-taskmgr", "glass", "glass-global"]
        .into_iter()
        .map(|key| read(config().join("harbor").join(key)))
        .find(|s| s.contains("effect=") || s.contains("style="))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let option = |key: &str| {
        glass
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
    };
    let effect = option("effect=").unwrap_or_else(|| t(&cfg["glass"]));
    let effect = if matches!(effect, "off" | "soft") {
        effect
    } else {
        option("style=").unwrap_or(effect)
    };
    if !matches!(effect, "off" | "none" | "flat") {
        let layer = match effect {
            "smoke" => "linear-gradient(rgba(0,0,0,.06),rgba(0,0,0,.24))",
            "tinted" => {
                "linear-gradient(alpha(var(--accent-bg-color),.34),alpha(var(--accent-bg-color),.12))"
            }
            "soft" => "linear-gradient(rgba(255,255,255,.075),rgba(255,255,255,.05))",
            "planner" => {
                "linear-gradient(120deg,alpha(var(--accent-bg-color),.12),rgba(255,255,255,.08))"
            }
            "frosted" => "linear-gradient(rgba(255,255,255,.12),rgba(255,255,255,.064))",
            "halo" => "radial-gradient(ellipse at 50% 45%,rgba(255,255,255,.10),transparent 65%)",
            "gel" => {
                "linear-gradient(rgba(255,255,255,.16),rgba(255,255,255,.024) 60%,rgba(0,0,0,.14))"
            }
            _ => {
                "linear-gradient(rgba(255,255,255,.15),rgba(255,255,255,.10) 70%,rgba(255,255,255,.10))"
            }
        };
        let glow = if dark { ".14" } else { ".48" };
        body += &format!(
            ".hb-window headerbar searchentry.hb-search,.hb-surface,.hb-card,.hb-tm-pane,.hb-tm-mem-card,.hb-tm-sweep-hero,.hb-tm-sweep-tile,searchentry.hb-search, list.hb-nav > row:selected {{ background-image:radial-gradient(circle at 6% 0%,rgba(255,255,255,{glow}),transparent 42%),radial-gradient(circle at 100% 100%,rgba(255,255,255,.12),transparent 22%),{layer};box-shadow:inset 0 1px rgba(255,255,255,.32);}}"
        )
    }
    if !dark {
        body = body
            .replace("transparent 42%", "rgba(255,255,255,0) 42%")
            .replace("transparent 22%", "rgba(255,255,255,0) 22%");
    }
    css.load_from_string(&body)
}
struct View {
    state: RefCell<App>,
    win: adw::ApplicationWindow,
    toast: adw::ToastOverlay,
    css: gtk::CssProvider,
    side: gtk::Box,
    labels: Vec<gtk::Label>,
    nav: [gtk::ListBox; 2],
    search: gtk::SearchEntry,
    head: gtk::Box,
    content: gtk::Box,
    sc: gtk::ScrolledWindow,
    keys: RefCell<BTreeSet<String>>,
    apps: BTreeMap<String, (String, Option<gio::Icon>)>,
    selected: RefCell<String>,
    context: gtk::Popover,
    compact: Cell<bool>,
    graph: RefCell<String>,
}
impl View {
    fn new(app: &adw::Application, mut state: App) -> Rc<Self> {
        let manager = adw::StyleManager::default();
        if dry() {
            if let Ok(s) = env::var("HARBOR_THEME") {
                manager.set_color_scheme(if s == "dark" {
                    adw::ColorScheme::ForceDark
                } else {
                    adw::ColorScheme::ForceLight
                })
            }
        }
        let css = gtk::CssProvider::new();
        style(&css, &state.cfg);
        gtk::style_context_add_provider_for_display(
            &gdk::Display::default().unwrap(),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let win = adw::ApplicationWindow::builder()
            .application(app)
            .default_width(1100)
            .default_height(720)
            .title("Reefora Tasks")
            .icon_name(ID)
            .build();
        win.add_css_class("hb-window");
        let toolbar = adw::ToolbarView::new();
        let bar = adw::HeaderBar::new();
        bar.set_decoration_layout(Some(":minimize,maximize,close"));
        let title = h(8);
        title.append(&icon(ID));
        title.append(&label("Reefora Tasks", "hb-small"));
        bar.pack_start(&title);
        let search = gtk::SearchEntry::new();
        search.set_width_request(360);
        search.set_valign(Align::Center);
        search.add_css_class("hb-search");
        search.set_placeholder_text(Some("Type a name, publisher, or PID to search"));
        bar.set_title_widget(Some(&search));
        toolbar.add_top_bar(&bar);
        let toast = adw::ToastOverlay::new();
        win.set_content(Some(&toast));
        toast.set_child(Some(&toolbar));
        let outer = h(0);
        toolbar.set_content(Some(&outer));
        let side = boxy(Vertical, 0, "hb-tm-navcol");
        outer.append(&side);
        let burger = gtk::Button::from_icon_name("open-menu-symbolic");
        burger.add_css_class("hb-tool");
        burger.set_halign(Align::Start);
        burger.set_margin_start(10);
        burger.set_margin_bottom(6);
        burger.set_tooltip_text(Some("Toggle navigation"));
        side.append(&burger);
        let nav = [gtk::ListBox::new(), gtk::ListBox::new()];
        let mut labels = vec![];
        for l in &nav {
            l.add_css_class("hb-nav");
            side.append(l);
            if l == &nav[0] {
                let space = col(0);
                space.set_vexpand(true);
                side.append(&space)
            }
        }
        nav[1].set_margin_bottom(10);
        for (i, ((key, name), img)) in PAGES
            .iter()
            .zip([
                "view-grid-symbolic",
                "org.gnome.SystemMonitor-symbolic",
                "edit-clear-all-symbolic",
                "document-open-recent-symbolic",
                "power-profile-performance-symbolic",
                "system-users-symbolic",
                "view-list-bullet-symbolic",
                "applications-system-symbolic",
                "emblem-system-symbolic",
            ])
            .enumerate()
        {
            let row = gtk::ListBoxRow::new();
            row.add_css_class(&format!("hb-tm-nav-{key}"));
            row.set_tooltip_text(Some(name));
            let line = h(12);
            line.set_margin_start(4);
            line.set_margin_end(10);
            let pill = boxy(Vertical, 0, "hb-nav-pill");
            pill.set_valign(Align::Center);
            line.append(&pill);
            line.append(&icon(img));
            let l = grow(clip(label(name, "hb-nav-label")));
            line.append(&l);
            labels.push(l);
            row.set_child(Some(&line));
            nav[usize::from(i == 8)].append(&row)
        }
        let surface = grow(boxy(Vertical, 0, "hb-surface"));
        outer.append(&surface);
        let head = boxy(Horizontal, 4, "hb-tm-page-head");
        pad(&head, 20, 10);
        head.set_margin_end(14);
        head.set_margin_bottom(4);
        surface.append(&head);
        let body = col(0);
        surface.append(&body);
        let content = col(0);
        let sc = scroll(&content);
        body.append(&sc);
        let context = gtk::Popover::new();
        context.set_parent(&surface);
        context.set_has_arrow(false);
        let mut apps = BTreeMap::new();
        for a in gio::AppInfo::all() {
            if !a.should_show() {
                continue;
            }
            let value = (a.display_name().to_string(), a.icon());
            if let Some(id) = a.id() {
                let key = id.trim_end_matches(".desktop").to_lowercase();
                apps.entry(key.rsplit('.').next().unwrap().to_string())
                    .or_insert(value.clone());
                apps.insert(key, value.clone());
            }
            if let Some(cmd) = a.commandline()
                && let Some(exe) = cmd.to_str().and_then(|s| s.split_whitespace().next())
                && let Some(name) = Path::new(exe).file_name()
            {
                let s = name.to_string_lossy().to_lowercase();
                if !matches!(
                    s.as_str(),
                    "env" | "sh" | "bash" | "python3" | "flatpak" | "snap" | "gjs"
                ) {
                    apps.entry(s).or_insert(value);
                }
            }
        }
        apps.insert(
            "harbor-taskmgr".into(),
            (
                "Reefora Tasks".into(),
                Some(gio::ThemedIcon::new(ID).upcast()),
            ),
        );
        state.save_cfg();
        let v = Rc::new(Self {
            state: state.into(),
            win,
            toast,
            css,
            side,
            labels,
            nav,
            search,
            head,
            content,
            sc,
            apps,
            keys: Default::default(),
            selected: Default::default(),
            context,
            compact: Cell::new(false),
            graph: Default::default(),
        });
        for (i, l) in v.nav.iter().enumerate() {
            let w = Rc::downgrade(&v);
            l.connect_row_activated(move |_, r| {
                if let Some(v) = w.upgrade() {
                    v.go(PAGES[i * 8 + r.index() as usize].0)
                }
            });
        }
        let w = Rc::downgrade(&v);
        burger.connect_clicked(move |_| {
            if let Some(v) = w.upgrade() {
                let mut s = v.state.borrow_mut();
                s.cfg["nav_collapsed"] = json!(s.cfg["nav_collapsed"] != true);
                s.save_cfg();
                drop(s);
                v.layout()
            }
        });
        let w = Rc::downgrade(&v);
        v.search.connect_search_changed(move |e| {
            if let Some(v) = w.upgrade() {
                v.state.borrow_mut().q = e.text().to_lowercase();
                v.selected.take();
                v.state.borrow_mut().selected.clear();
                v.render()
            }
        });
        let w = Rc::downgrade(&v);
        manager.connect_dark_notify(move |_| {
            if let Some(v) = w.upgrade() {
                style(&v.css, &v.state.borrow().cfg)
            }
        });
        let w = Rc::downgrade(&v);
        glass::watch(move || {
            if let Some(v) = w.upgrade() {
                let now = glass::choice(&read(glass::path()));
                let changed = {
                    let mut s = v.state.borrow_mut();
                    let changed = t(&s.cfg["glass"]) != now;
                    s.cfg["glass"] = json!(now);
                    style(&v.css, &s.cfg);
                    changed && PAGES[s.page].0 == "settings"
                };
                if changed {
                    v.layout()
                }
            }
        });
        let w = Rc::downgrade(&v);
        app.connect_shutdown(move |_| {
            if let Some(v) = w.upgrade() {
                let s = v.state.borrow();
                if let Err(e) = write(&hist_path(), &s.h.to_string(), false) {
                    eprintln!("{e}")
                }
                v.context.unparent()
            }
        });
        v
    }
    fn layout(&self) {
        let s = self.state.borrow();
        let hide = self.compact.get() || s.cfg["nav_collapsed"] == true;
        self.side.set_width_request(if hide { 52 } else { 230 });
        for l in &self.labels {
            l.set_visible(!hide)
        }
        if s.cfg["colors"] == "normal" {
            self.win.remove_css_class("hb-tm-colorful")
        } else {
            self.win.add_css_class("hb-tm-colorful")
        }
        self.search
            .set_width_request(if self.compact.get() { 220 } else { 360 });
    }
    fn go(self: &Rc<Self>, key: &str) {
        let mut s = self.state.borrow_mut();
        s.go(key);
        s.sort = 0;
        s.desc = false;
        drop(s);
        self.selected.take();
        self.search.set_text("");
        self.show_page()
    }
    fn show_page(self: &Rc<Self>) {
        let i = self.state.borrow().page;
        self.nav[usize::from(i != 8)].unselect_all();
        let l = &self.nav[usize::from(i == 8)];
        l.select_row(l.row_at_index((i % 8) as i32).as_ref());
        self.sc.vadjustment().set_value(0.);
        self.sc.set_hscrollbar_policy(if matches!(i, 1 | 2 | 8) {
            gtk::PolicyType::Never
        } else {
            gtk::PolicyType::Automatic
        });
        self.layout();
        self.render()
    }
    fn start(self: &Rc<Self>) {
        self.shortcuts();
        self.show_page();
        self.win.present();
        if self.state.borrow().news {
            self.news()
        }
        if !dry() || env::var_os("REEFORA_UPDATE_FROM").is_some() {
            self.check_updates(false)
        }
        let w = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(v) = w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let narrow = v.win.width() > 0 && v.win.width() < 1000;
            let resized = v.compact.replace(narrow) != narrow;
            if resized {
                v.layout()
            }
            let mut s = v.state.borrow_mut();
            let prev = s.next;
            s.refresh();
            if let Some(r) = s.job.as_ref().and_then(|j| j.try_recv().ok()) {
                s.job = None;
                s.result(r);
                s.read_tuning()
            }
            if !s.msg.is_empty() {
                v.toast
                    .add_toast(adw::Toast::new(&std::mem::take(&mut s.msg)))
            }
            let update =
                s.next != prev && (s.page != 8 || s.job.is_none() && s.next <= Instant::now());
            drop(s);
            if (resized || update) && !v.context.is_visible() {
                v.render()
            }
            glib::ControlFlow::Continue
        });
        if dry()
            && let Ok(path) = env::var("HARBOR_SCREENSHOT")
        {
            let win = self.win.clone();
            let start = Instant::now();
            glib::timeout_add_local(Duration::from_millis(125), move || {
                if start.elapsed().as_millis() < 2800 {
                    return glib::ControlFlow::Continue;
                }
                let (x, y) = (win.width(), win.height());
                let snap = gtk::Snapshot::new();
                gtk::WidgetPaintable::new(Some(&win)).snapshot(&snap, x as f64, y as f64);
                let Some(node) = snap.to_node() else {
                    return glib::ControlFlow::Continue;
                };
                let tex = win.renderer().unwrap().render_texture(
                    &node,
                    Some(&gtk::graphene::Rect::new(0., 0., x as f32, y as f32)),
                );
                if let Err(e) = tex.save_to_png(&path) {
                    eprintln!("{e}")
                }
                win.application().unwrap().quit();
                glib::ControlFlow::Break
            });
        }
    }
    fn render(self: &Rc<Self>) {
        let s = self.state.borrow();
        clear(&self.head);
        clear(&self.content);
        self.head
            .append(&grow(clip(label(PAGES[s.page].1, "hb-tm-page-title"))));
        self.tools(&s);
        match s.page {
            1 => self.performance(&s),
            2 => self.sweep(&s),
            8 => self.settings(&s),
            _ => self.table(&s),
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn stale_process_is_rejected() {
        let mut p = Proc::default();
        p.pid = std::process::id();
        p.start = 1;
        assert!(p.verify().is_err())
    }
    #[test]
    fn preserve_invalid_json() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("history");
        write(&p, "broken", true).unwrap();
        assert!(load(&p, json!({})).is_err());
        assert!(write(&p, "{}", true).is_err());
        assert_eq!(read(p), "broken")
    }
    #[test]
    fn sweep_guards() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("file");
        fs::write(&p, "x").unwrap();
        let mut model = Model::default();
        model.roots.push(dir.path().into());
        let item = model.items(None).pop().unwrap();
        model.busy.insert(p.clone());
        assert!(model.remove(&item).is_err());
        assert!(p.exists())
    }
}
mod settings;
