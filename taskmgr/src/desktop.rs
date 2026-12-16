use super::*;
pub fn home(key: &str, default: &str) -> PathBuf {
    env::var_os(key)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("HOME").expect("HOME")).join(default))
}
pub fn config() -> PathBuf {
    home("XDG_CONFIG_HOME", ".config")
}
pub fn data() -> PathBuf {
    home("XDG_DATA_HOME", ".local/share")
}
pub fn write(path: &Path, s: &str, add: bool) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        use std::io::Write;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let mut f = tempfile::NamedTempFile::new_in(dir)?;
        f.write_all(s.as_bytes())?;
        if add {
            f.persist_noclobber(path)?;
        } else {
            f.persist(path)?;
        }
        Ok(())
    };
    run().map_err(|e| e.to_string())
}
pub fn load(path: &Path, default: Value) -> Result<Value, String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(default);
    }
    serde_json::from_str::<Value>(&read(path))
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| format!("Cannot read {}. File left untouched.", path.display()))
}
pub fn out(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .output()
        .map(|v| String::from_utf8_lossy(&v.stdout).trim().to_owned())
        .unwrap_or_default()
}
pub fn run(args: Vec<String>) -> Result<(), String> {
    if dry() {
        return Ok(());
    }
    let mut c = Command::new(&args[0]);
    c.args(&args[1..]);
    if matches!(args[0].as_str(), "pkexec" | "systemctl") {
        let o = c.output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            return Err(format!(
                "{} {} {}",
                o.status,
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ));
        }
    } else {
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        std::thread::spawn(move || child.wait());
    }
    Ok(())
}
fn key<'a>(s: &'a str, k: &str) -> &'a str {
    s.lines()
        .skip_while(|l| l.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.trim().starts_with('['))
        .find_map(|l| {
            let (a, b) = l.split_once('=')?;
            (a.trim() == k).then_some(b.trim())
        })
        .unwrap_or_default()
}
fn set(s: &str, k: &str, v: &str) -> String {
    let mut result = String::new();
    let mut active = false;
    for l in s.lines() {
        if l.trim().starts_with('[') {
            active = l.trim() == "[Desktop Entry]";
            result += &format!("{l}\n");
            if active {
                result += &format!("{k}={v}\n")
            }
        } else if !active || l.split_once('=').is_none_or(|(a, _)| a.trim() != k) {
            result += &format!("{l}\n")
        }
    }
    result
}
pub fn entries(add: bool) -> Vec<Value> {
    let (base, keyname, default, sub) = if add {
        (
            data(),
            "XDG_DATA_DIRS",
            "/usr/local/share:/usr/share",
            "applications",
        )
    } else {
        (config(), "XDG_CONFIG_DIRS", "/etc/xdg", "autostart")
    };
    let mut files = BTreeMap::new();
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or("GNOME".into());
    for d in env::split_paths(&env::var(keyname).unwrap_or(default.into()))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .chain([base])
    {
        for p in dirs(d.join(sub)) {
            if p.extension().is_some_and(|x| x == "desktop") {
                files.insert(p.file_name().unwrap().to_owned(), p);
            }
        }
    }
    let mut list = vec![];
    for (_, p) in files {
        let s = read(&p);
        let get = |k| key(&s, k);
        let matches = |v: &str| v.split(';').any(|x| desktops.split(':').any(|d| x == d));
        if get("Name").is_empty()
            || !matches!(get("Type"), "" | "Application")
            || (!get("OnlyShowIn").is_empty() && !matches(get("OnlyShowIn")))
            || matches(get("NotShowIn"))
            || add && (get("NoDisplay") == "true" || get("Hidden") == "true")
        {
            continue;
        }
        list.push(json!({"publisher":get("X-Publisher"),"name":get("Name"),"exec":get("Exec"),"comment":get("Comment"),"path":p.to_string_lossy(),"enabled":get("Hidden")!="true"&&get("X-GNOME-Autostart-enabled")!="false"}));
    }
    list.sort_by_key(|v| t(&v["name"]).to_lowercase());
    list
}
pub fn toggle(v: &Value, add: bool) -> Result<(), String> {
    let src = Path::new(t(&v["path"]));
    let s = read(src);
    if key(&s, "Name") != t(&v["name"]) {
        return Err("Launcher changed".into());
    }
    let enabled = add || v["enabled"] == false;
    let mut text = set(
        &s,
        "X-GNOME-Autostart-enabled",
        if enabled { "true" } else { "false" },
    );
    if enabled {
        text = set(&text, "Hidden", "false")
    }
    if dry() {
        return Ok(());
    }
    write(
        &config().join("autostart").join(src.file_name().unwrap()),
        &text,
        add,
    )
}
#[test]
fn desktop_sections() {
    let s = set(
        "[Desktop Entry]\nHidden=true\n[Action]\nHidden=true",
        "Hidden",
        "false",
    );
    assert_eq!(key(&s, "Hidden"), "false");
    assert!(s.ends_with("Hidden=true\n"))
}

pub fn services(user: bool) -> Vec<Value> {
    let call = |mut args: Vec<&str>| {
        if user {
            args.push("--user")
        }
        out("systemctl", &args)
    };
    let mut rows: Vec<Value> = serde_json::from_str(&call(vec![
        "list-units",
        "--type=service",
        "--all",
        "-o",
        "json",
        "--no-pager",
    ]))
    .unwrap_or_default();
    let details = call(vec!["show", "--no-pager", "-p", "Id,MainPID", "*.service"]);
    let mut ids = BTreeMap::new();
    for record in details.split("\n\n") {
        let prop = |key: &str| record.lines().find_map(|line| line.strip_prefix(key));
        if let (Some(id), Some(pid)) = (prop("Id="), prop("MainPID=")) {
            ids.insert(id, num(pid));
        }
    }
    for v in &mut rows {
        v["pid"] = json!(ids.get(t(&v["unit"])).copied().unwrap_or_default());
    }
    rows
}
