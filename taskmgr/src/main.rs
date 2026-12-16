mod desktop;
mod model;
mod pages;
mod process;
mod sweep;
use desktop::*;
use eframe::egui::*;
use model::*;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    os::unix::net::UnixDatagram,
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
            7 => self.list = services(self.alt),
            _ => {}
        }
    }
}
struct App {
    first_frame: bool,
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
    cmd: Option<String>,
    selected: Vec<Proc>,
    properties: Option<Proc>,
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
    sock: Option<UnixDatagram>,
    accent: Color32,
    job: Option<mpsc::Receiver<Result<(), String>>>,
    glass: String,
    theme_check: Instant,
}
impl App {
    fn new(sock: Option<UnixDatagram>, page: &str) -> Result<Self, String> {
        let mut cfg = load(&cfg_path(), json!({}))?;
        let defaults = json!({"start_page":"processes","interval":"Normal","group_by_type":true,"notify_memory":true,"notify_at":90,"colors":"colorful","cpu_graph":"overall","hidden_columns":[],"glass":"harbor"});
        for (k, v) in defaults.as_object().unwrap() {
            if cfg[k].is_null() {
                cfg[k] = v.clone()
            }
        }
        let h = load(&hist_path(), json!({"since":epoch(),"apps":{}}))?;
        if !h["apps"].is_object() {
            return Err("Invalid history. File left untouched.".into());
        }
        let glass = read(config().join("harbor/glass-taskmgr"));
        if !glass.is_empty() {
            cfg["glass"] = json!(if glass.contains("PLANNER") {
                "planner".into()
            } else {
                glass
                    .lines()
                    .find_map(|s| s.strip_prefix("effect="))
                    .unwrap_or("harbor")
                    .to_ascii_lowercase()
            });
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
            first_frame: true,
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
            cmd: None,
            selected: vec![],
            properties: None,
            pending: None,
            sort: 2,
            desc: true,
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
            sock,
            accent: Color32::LIGHT_BLUE,
            job: None,
            glass: String::new(),
            theme_check: now,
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
                self.model.sample(&mut self.h, true);
                items.iter().try_for_each(|i| self.model.remove(i))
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
    fn refresh(&mut self, ctx: &Context) {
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
            let repaint = ctx.clone();
            let collect = move || {
                sample.collect();
                let _ = tx.send(sample);
                repaint.request_repaint();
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
            ctx.request_repaint();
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
                            "Harbor Task Manager",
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
    fn theme(&mut self, ctx: &Context) {
        let value = |k| out("gsettings", &["get", "org.gnome.desktop.interface", k]);
        let dark = value("color-scheme").contains("dark");
        self.accent = Color32::from_hex(match value("accent-color").trim_matches('\'') {
            "red" => "#df4454",
            "teal" => "#189a96",
            "green" => "#2b9960",
            "orange" => "#df7024",
            "yellow" => "#c79218",
            "pink" => "#cf558c",
            "purple" => "#955bd6",
            "slate" => "#71859c",
            _ => {
                if dark {
                    "#66b6ff"
                } else {
                    "#1878cd"
                }
            }
        })
        .unwrap();
        let mut visuals = if dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        self.glass = ["glass-taskmgr", "glass", "glass-global"]
            .iter()
            .map(|k| read(config().join("harbor").join(k)))
            .find(|s| s.contains("effect=") || matches!(s.trim(), "off" | "soft" | "strong"))
            .unwrap_or_default();
        let tint = if self.glass.contains("PLANNER") {
            Color32::from_rgb(150, 114, 242)
        } else {
            self.accent
        };
        let amount = if self.glass.contains("STRONG") {
            0.19
        } else if self.glass.contains("SOFT") {
            0.09
        } else {
            0.025
        };
        visuals.panel_fill = if dark {
            Color32::from_gray(29)
        } else {
            Color32::from_gray(247)
        }
        .lerp_to_gamma(tint, amount);
        visuals.selection.bg_fill = self.accent.gamma_multiply(0.35);
        visuals.hyperlink_color = self.accent;
        ctx.set_visuals(visuals);
        self.theme_check = Instant::now() + Duration::from_secs(5);
    }
    fn draw(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if self.theme_check <= Instant::now() {
            self.theme(&ctx)
        }
        let cfg = self.cfg.clone();
        if let Some(sock) = &self.sock {
            let mut b = [0; 256];
            if let Ok(len) = sock.recv(&mut b) {
                if len > 0 {
                    self.go(&String::from_utf8_lossy(&b[..len]))
                }
                ctx.send_viewport_cmd(ViewportCommand::Focus)
            }
        }
        if let Some(Ok(r)) = self.job.as_ref().map(|rx| rx.try_recv()) {
            self.job = None;
            self.result(r);
            self.read_tuning()
        }
        let ctrl = |key| ctx.input(|i| i.modifiers.command && i.key_pressed(key));
        if ctrl(Key::Q) || ctrl(Key::W) {
            ctx.send_viewport_cmd(ViewportCommand::Close)
        }
        if ctrl(Key::N) {
            self.cmd = Some(String::new())
        }
        if ctrl(Key::R) || ctx.input(|i| i.key_pressed(Key::F5)) {
            self.next = Instant::now()
        }
        for (i, key) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ]
        .into_iter()
        .enumerate()
        {
            if ctrl(key) {
                self.go(PAGES[i].0)
            }
        }
        self.refresh(&ctx);
        ctx.request_repaint_after(Duration::from_millis(250));
        ui.spacing_mut().item_spacing = vec2(8., 7.);
        ui.spacing_mut().button_padding = vec2(10., 6.);
        let small = self.cfg["nav_collapsed"] == true || ui.available_width() < 860.;
        Panel::left("nav")
            .resizable(false)
            .exact_size(if small { 60. } else { 190. })
            .show(ui, |ui| {
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    if ui.button("☰").clicked() {
                        self.cfg["nav_collapsed"] = json!(!small)
                    }
                    if !small {
                        ui.strong("Task Manager");
                    }
                });
                ui.add_space(15.);
                for (i, (k, title)) in PAGES.iter().enumerate() {
                    if i == 8 {
                        ui.separator();
                    }
                    let text = if small {
                        format!("{}", i + 1)
                    } else {
                        format!("  {}     {title}", i + 1)
                    };
                    if ui
                        .add_sized(
                            [ui.available_width(), 38.],
                            Button::selectable(self.page == i, RichText::new(text).size(15.)),
                        )
                        .on_hover_text(*title)
                        .clicked()
                    {
                        self.go(k)
                    }
                }
            });
        CentralPanel::default().show(ui, |ui| {
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui| {
                ui.heading(PAGES[self.page].1);
                let r = ui.add(
                    TextEdit::singleline(&mut self.q)
                        .hint_text("Search   Ctrl+F")
                        .desired_width(190.),
                );
                if ctrl(Key::F) {
                    r.request_focus()
                }
                if ui.button("+ Run new task").clicked() {
                    self.cmd = Some(String::new())
                }
                if ui.button("Refresh").clicked() {
                    self.next = Instant::now()
                }
                if self.cfg["interval"] == "Paused" {
                    ui.strong("Paused");
                }
            });
            ui.separator();
            if !self.msg.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(&self.msg);
                    if ui.small_button("Dismiss").clicked() {
                        self.msg.clear()
                    }
                });
            }
            ScrollArea::both()
                .id_salt((self.page, &self.sub))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width().min(760.));
                    if self.model.graphs.is_empty() || (self.page == 2 && self.report.is_null()) {
                        ui.spinner();
                        return;
                    }
                    match self.page {
                        0 | 5 | 6 => self.processes(ui),
                        1 => self.performance(ui),
                        2 => self.sweep(ui),
                        3 => self.history(ui),
                        4 | 7 => self.manage(ui),
                        _ => self.preferences(ui),
                    }
                });
        });
        self.dialogs(&ctx);
        if cfg != self.cfg || self.first_frame {
            self.first_frame = false;
            self.save_cfg()
        }
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.draw(ui)
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_cfg();
        if let Err(e) = write(&hist_path(), &self.h.to_string(), false) {
            eprintln!("{e}")
        }
    }
}
fn main() -> eframe::Result {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|x| x == "sweep-report") {
        sweep::print_report(args.iter().any(|a| a == "--json"));
        return Ok(());
    }
    let page = match args.as_slice() {
        [] => "",
        [a, p] if a == "--page" => p,
        [a] if a.starts_with("--page=") => &a[7..],
        [a] if a == "--version" => {
            println!("{VERSION}");
            return Ok(());
        }
        _ => {
            println!("harbor-taskmgr [--page PAGE] | sweep-report [--json]");
            return Ok(());
        }
    };
    let dir = config().join("harbor");
    fs::create_dir_all(&dir).expect("config directory");
    let lock = fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join("taskmgr.lock"))
        .expect("lock file");
    let path = dir.join("taskmgr.sock");
    if lock.try_lock().is_err() {
        if let Ok(sock) = UnixDatagram::unbound() {
            let _ = sock.send_to(page.as_bytes(), path);
        }
        return Ok(());
    }
    let _ = fs::remove_file(&path);
    let sock = UnixDatagram::bind(path)
        .ok()
        .filter(|s| s.set_nonblocking(true).is_ok());
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id(ID)
            .with_inner_size([1150., 750.])
            .with_min_inner_size([660., 460.]),
        ..Default::default()
    };
    eframe::run_native(
        "Harbor Task Manager",
        opts,
        Box::new(move |_| {
            let a = App::new(sock, page)?;
            Ok(Box::new(a))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_views() {
        if env::var_os("HARBOR_VIEW_TEST").is_none() {
            let dir = tempfile::tempdir().unwrap();
            assert!(
                Command::new(env::current_exe().unwrap())
                    .args(["--exact", "tests::all_views"])
                    .env("XDG_CONFIG_HOME", dir.path())
                    .env("XDG_DATA_HOME", dir.path())
                    .env("HARBOR_VIEW_TEST", "1")
                    .env("HARBOR_DRY_RUN", "1")
                    .status()
                    .unwrap()
                    .success()
            );
            return;
        }
        let ctx = Context::default();
        let mut app = App::new(None, "processes").unwrap();
        assert!(app.news);
        app.save_cfg();
        let second = App::new(None, "").unwrap();
        assert!(!second.news);
        assert_eq!(app.cfg["first_launch"], second.cfg["first_launch"]);
        app.cfg["notify_memory"] = json!(false);
        for page in PAGES.iter().map(|p| p.0).chain([
            "sweep:files",
            "sweep:suggestions",
            "performance:memory",
            "performance:swap",
            "settings:optimization",
        ]) {
            app.go(page);
            for news in [true, false] {
                app.news = news;
                let out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1150., 750.))),
                        ..Default::default()
                    },
                    |ui| app.draw(ui),
                );
                assert!(!ctx.tessellate(out.shapes, 1.).is_empty());
            }
        }
    }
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
