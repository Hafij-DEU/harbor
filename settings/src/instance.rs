//! One Settings window at a time. Windows 10 and Windows 11 are two looks of
//! the same running app: a second launch hands its request (which look, which
//! page) to the open window and exits, so the two can never drift apart.
//!
//! The lock file decides who is first (the kernel drops the lock when the
//! process ends, however it ends); the socket next to it carries requests.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use crate::theme::Design;

/// What a second launch asks the open window to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub design: Option<Design>,
    /// A page name as in `REEFORA_SETTINGS_VIEW`.
    pub view: Option<String>,
}

impl Request {
    fn to_text(&self) -> String {
        let mut text = String::new();
        if let Some(design) = self.design {
            text += &format!("ui={}\n", design.key());
        }
        if let Some(view) = &self.view {
            text += &format!("view={}\n", view.replace('\n', " "));
        }
        text
    }

    fn parse(text: &str) -> Self {
        let mut request = Request::default();
        for line in text.lines() {
            match line.split_once('=') {
                Some(("ui", v)) => request.design = Design::from_key(v),
                Some(("view", v)) if !v.is_empty() => request.view = Some(v.to_owned()),
                _ => {}
            }
        }
        request
    }
}

/// Held for the life of the process by the window that came first.
pub struct Primary {
    _lock: File,
    listener: UnixListener,
}

pub enum Claim {
    First(Primary),
    /// Another window is open and has been told.
    AlreadyOpen,
    /// No usable runtime folder: run without the guard.
    Unavailable,
}

/// `$XDG_RUNTIME_DIR` is private to the user; the config folder is the
/// fallback on systems without one.
fn folder() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::welcome::config_file("run"))
}

pub fn claim(request: &Request) -> Claim {
    claim_in(&folder(), request)
}

fn claim_in(dir: &Path, request: &Request) -> Claim {
    let _ = std::fs::create_dir_all(dir);
    let socket = dir.join("reefora-settings.sock");
    let lock = match OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("reefora-settings.lock"))
    {
        Ok(file) => file,
        Err(e) => {
            eprintln!("reefora-settings: no single-window lock: {e}");
            return Claim::Unavailable;
        }
    };
    match lock.try_lock() {
        Ok(()) => {
            // Holding the lock means a socket left here is from a dead process.
            let _ = std::fs::remove_file(&socket);
            match UnixListener::bind(&socket) {
                Ok(listener) => Claim::First(Primary {
                    _lock: lock,
                    listener,
                }),
                Err(e) => {
                    eprintln!("reefora-settings: no single-window socket: {e}");
                    Claim::Unavailable
                }
            }
        }
        Err(TryLockError::WouldBlock) => {
            if let Err(e) = send(&socket, request) {
                eprintln!("reefora-settings: Settings is already open but did not answer: {e}");
            }
            Claim::AlreadyOpen
        }
        Err(TryLockError::Error(e)) => {
            eprintln!("reefora-settings: no single-window lock: {e}");
            Claim::Unavailable
        }
    }
}

fn send(socket: &Path, request: &Request) -> std::io::Result<()> {
    // The first window binds its socket just after taking the lock.
    let mut tries = 0;
    let mut stream = loop {
        match UnixStream::connect(socket) {
            Ok(stream) => break stream,
            Err(e) if tries >= 40 => return Err(e),
            Err(_) => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    };
    stream.write_all(request.to_text().as_bytes())
}

impl Primary {
    /// Receive requests on a thread; `wake` repaints the window.
    pub fn listen(self, wake: impl Fn() + Send + 'static) -> Receiver<Request> {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // Move all of it here: a closure would take only the socket and
            // drop the lock.
            let primary = self;
            for stream in primary.listener.incoming() {
                let Ok(stream) = stream else {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut text = String::new();
                if stream.take(4096).read_to_string(&mut text).is_err() {
                    continue;
                }
                if tx.send(Request::parse(&text)).is_err() {
                    break;
                }
                wake();
            }
        });
        rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_round_trip() {
        for request in [
            Request::default(),
            Request {
                design: Some(Design::Win10),
                view: Some("display".to_owned()),
            },
        ] {
            assert_eq!(Request::parse(&request.to_text()), request);
        }
    }

    #[test]
    fn second_launch_hands_over_and_a_dead_socket_is_replaced() {
        let dir = std::env::temp_dir().join(format!("hs-instance-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Left behind by a crashed window.
        drop(UnixListener::bind(dir.join("reefora-settings.sock")).unwrap());

        let Claim::First(first) = claim_in(&dir, &Request::default()) else {
            panic!("the first launch must get the window");
        };
        let rx = first.listen(|| {});
        let request = Request {
            design: Some(Design::Win10),
            view: None,
        };
        assert!(matches!(claim_in(&dir, &request), Claim::AlreadyOpen));
        assert_eq!(rx.recv_timeout(Duration::from_secs(3)).unwrap(), request);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
