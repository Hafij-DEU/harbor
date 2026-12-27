use super::*;
use std::os::unix::fs::MetadataExt;

#[derive(Clone, Debug)]
pub struct Item {
    pub path: PathBuf,
    pub bytes: u64,
    pub own: bool,
    pub busy: bool,
    pub id: (u64, u64),
}
fn measure(path: &Path, dev: u64) -> (u64, bool) {
    let Ok(m) = path.symlink_metadata() else {
        return (0, true);
    };
    if m.dev() != dev || m.uid() != unsafe { libc::getuid() } || (!m.is_file() && !m.is_dir()) {
        return (m.blocks() * 512, true);
    }
    let mut bytes = m.blocks() * 512;
    let mut locked = false;
    if m.is_dir() {
        let Ok(d) = fs::read_dir(path) else {
            return (bytes, true);
        };
        for entry in d {
            if let Ok(e) = entry {
                let (b, l) = measure(&e.path(), dev);
                bytes += b;
                locked |= l
            } else {
                locked = true
            }
        }
    }
    (bytes, locked)
}
impl Model {
    pub fn items(&self, folder: Option<&Path>) -> Vec<Item> {
        let mut list = vec![];
        for root in &self.roots {
            let path = folder.unwrap_or(root);
            if !path.starts_with(root) || path.canonicalize().ok().as_deref() != Some(path) {
                continue;
            }
            for p in dirs(path) {
                let Ok(m) = p.symlink_metadata() else {
                    continue;
                };
                let (bytes, locked) = measure(&p, m.dev());
                let busy = locked || self.busy.iter().any(|b| b.starts_with(&p));
                list.push(Item {
                    path: p,
                    bytes,
                    own: m.uid() == unsafe { libc::getuid() },
                    busy,
                    id: (m.dev(), m.ino()),
                });
            }
        }
        list.sort_by_key(|i| std::cmp::Reverse(i.bytes));
        list
    }
    pub fn remove(&self, i: &Item) -> Result<(), String> {
        let Some(parent) = i.path.parent() else {
            return Err("Invalid folder".into());
        };
        let valid = self
            .items(Some(parent))
            .into_iter()
            .any(|x| x.path == i.path && x.id == i.id && x.own && !x.busy && x.bytes == i.bytes);
        if !valid || i.busy || !i.own {
            return Err("File changed, protected or in use".into());
        }
        if dry() {
            return Ok(());
        }
        if i.path.is_dir() {
            fs::remove_dir_all(&i.path)
        } else {
            fs::remove_file(&i.path)
        }
        .map_err(|e| e.to_string())
    }
    pub fn report(&self) -> Value {
        let mut groups: BTreeMap<String, Vec<&Proc>> = BTreeMap::new();
        for p in self.procs.values() {
            groups.entry(p.name.clone()).or_default().push(p)
        }
        let mut apps = vec![];
        let mut tips = vec![];
        for (name, ps) in groups {
            let ram: u64 = ps.iter().map(|p| p.ram).sum();
            let swap: u64 = ps.iter().map(|p| p.swap).sum();
            if ram + swap < 10 << 20 {
                continue;
            }
            let roots: Vec<_> = ps
                .iter()
                .filter(|p| self.procs.get(&p.parent).is_none_or(|q| q.name != name))
                .collect();
            let mut extras = vec![];
            let main = |p: &Proc| {
                !p.cmd.contains("--type=")
                    && ps
                        .iter()
                        .any(|q| q.parent == p.pid && q.cmd.contains("--type="))
            };
            for p in &ps {
                if main(p)
                    && self
                        .procs
                        .get(&p.parent)
                        .is_some_and(|q| q.exe == p.exe && main(q))
                {
                    let mut tree = vec![p.pid];
                    loop {
                        let before = tree.len();
                        for q in &ps {
                            if tree.contains(&q.parent) && !tree.contains(&q.pid) {
                                tree.push(q.pid)
                            }
                        }
                        if before == tree.len() {
                            break;
                        }
                    }
                    let children: Vec<_> = ps.iter().filter(|q| tree.contains(&q.pid)).collect();
                    let ram: u64 = children.iter().map(|p| p.ram).sum();
                    let swap: u64 = children.iter().map(|p| p.swap).sum();
                    let note = if name == "meshdrop-desktop" {
                        "Reefora Drop clipboard helper"
                    } else {
                        "Extra app copy"
                    };
                    extras.push(json!({"pid":p.pid,"ram":ram,"swap":swap,"processes":tree.len(),"note":note,"locked":children.iter().any(|p|p.locked)}));
                    if ram + swap >= 20 << 20 {
                        tips.push(json!({"kind":"extra","key":name,"text":format!("Review {note} in {name} (PID {})",p.pid),"page":"apps"}));
                    }
                }
            }
            let locked = ps.iter().any(|p| p.locked);
            apps.push(json!({"title":name,"key":name,"ram":ram,"swap":swap,"processes":ps.len(),"instances":roots.len(),"locked":locked,"extras":extras}));
        }
        apps.sort_by_key(|v| std::cmp::Reverse(n(&v["ram"]) + n(&v["swap"])));
        for a in apps.iter().filter(|a| a["locked"] == false).take(5) {
            let name = t(&a["key"]);
            let tip = if matches!(name, "chrome" | "firefox" | "brave" | "chromium") {
                "Close unused tabs in"
            } else if n(&a["instances"]) > 1 {
                "Check for duplicate instances of"
            } else {
                "Save your work before closing"
            };
            tips.push(json!({"kind":"app","key":name,"text":format!("{tip} {name} ({})",size(n(&a["ram"]))),"page":"apps"}));
        }
        let mut folders = vec![];
        for root in &self.roots {
            let Ok(path) = std::ffi::CString::new(root.as_os_str().as_encoded_bytes()) else {
                continue;
            };
            unsafe {
                let mut v = std::mem::zeroed();
                if libc::statvfs(path.as_ptr(), &mut v) == 0 {
                    folders.push(json!({"path":root,"size":v.f_blocks*v.f_frsize,"used":(v.f_blocks-v.f_bfree)*v.f_frsize}))
                }
            }
        }
        let files:Vec<_>=self.items(None).iter().filter(|i|i.bytes>=10<<20).map(|i|json!({"path":i.path.to_string_lossy(),"size":i.bytes,"mine":i.own,"in_use":i.busy,"note":if i.busy{"Protected or in use"}else{""}})).collect();
        if !files.is_empty() {
            tips.push(json!({"kind":"files","text":"Review large temporary files in RAM","page":"files","key":""}))
        }
        let swap = self.mem("SwapTotal:");
        json!({"ram":{"total":self.mem("MemTotal:"),"used":self.used(),"available":self.mem("MemAvailable:")},"swap":{"total":swap,"used":swap.saturating_sub(self.mem("SwapFree:"))},"apps":apps,"tips":tips,"ram_folders":folders,"files":files,"zram":self.zram})
    }
}
pub fn print_report(json: bool) {
    let mut m = Model::default();
    m.sample(&mut Value::Null, true);
    let r = m.report();
    if json {
        println!("{r:#}");
        return;
    }
    for k in ["ram", "swap"] {
        println!(
            "{k}   {} / {}",
            size(n(&r[k]["used"])),
            size(n(&r[k]["total"]))
        )
    }
    for (k, label, qty) in [
        ("zram", "device", "stored"),
        ("ram_folders", "path", "used"),
        ("apps", "title", "ram"),
        ("files", "path", "size"),
        ("tips", "text", ""),
    ] {
        println!("\n{k}");
        for a in r[k].as_array().unwrap().iter().take(15) {
            println!(
                "{}  {}",
                if qty.is_empty() {
                    String::new()
                } else {
                    size(n(&a[qty]))
                },
                t(&a[label])
            )
        }
    }
}
