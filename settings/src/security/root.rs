//! Root side of Privacy & security (started through pkexec): a fixed list of
//! operations; app names and interfaces are checked.

use super::backend::{active, app_name, interface, CAMERA_CONF};
use crate::native::{self, exec, files, run_log, say};

fn log(argv: &[&str]) -> i32 {
    let mut cmd = exec::command(argv);
    cmd.env("DEBIAN_FRONTEND", "noninteractive");
    run_log(cmd)
}

/// Install packages, then start their service.
fn install(packages: &[&str], unit: &str) -> i32 {
    let argv = [&["apt-get", "install", "-y"], packages].concat();
    match log(&argv) {
        0 => log(&["systemctl", "enable", "--now", unit]),
        code => code,
    }
}

pub fn run(args: &[String]) -> i32 {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["camera-driver-off"] => {
            let text =
                "# Written by Reefora Settings > Camera access. Delete to allow the camera.\n\
                        blacklist uvcvideo\n";
            if let Err(e) = files::write_atomic(CAMERA_CONF.as_ref(), text, 0o644) {
                say(&format!(
                    "could not write {CAMERA_CONF}: {}",
                    native::reason(&e)
                ));
                return 1;
            }
            if log(&["modprobe", "-r", "uvcvideo"]) != 0 {
                say("The camera is in use; it stays blocked after the next restart.");
            }
            0
        }
        ["camera-driver-on"] => {
            match std::fs::remove_file(CAMERA_CONF) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    say(&format!(
                        "could not remove {CAMERA_CONF}: {}",
                        native::reason(&e)
                    ));
                    return 1;
                }
                _ => {}
            }
            log(&["modprobe", "uvcvideo"])
        }
        [op @ ("snap-connect" | "snap-disconnect"), app, kind]
            if app_name(app) && interface(kind) =>
        {
            let verb = op.trim_start_matches("snap-");
            log(&["snap", verb, &format!("{app}:{kind}")])
        }
        ["install-clamav"] => install(&["clamav", "clamav-freshclam"], "clamav-freshclam"),
        ["install-opensnitch"] => install(&["opensnitch", "python3-opensnitch-ui"], "opensnitch"),
        ["opensnitch-start"] => log(&["systemctl", "enable", "--now", "opensnitch"]),
        ["opensnitch-stop"] => log(&["systemctl", "disable", "--now", "opensnitch"]),
        ["clam-update"] => {
            // The background updater holds the database lock.
            let was_active = active("clamav-freshclam");
            if was_active {
                log(&["systemctl", "stop", "clamav-freshclam"]);
            }
            let code = log(&["freshclam", "--stdout"]);
            if was_active {
                log(&["systemctl", "start", "clamav-freshclam"]);
            }
            code
        }
        _ => {
            say(&format!("refused: {}", args.join(" ")));
            native::REFUSED
        }
    }
}
