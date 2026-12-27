//! Running system commands.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// One line of helper output. A closed pipe (window gone) is ignored, so a
/// package operation is never cut off half way.
pub fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub struct Output {
    /// 127 when the command is missing or took too long.
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    /// stdout, then stderr.
    pub fn all(&self) -> String {
        format!("{}{}", self.out, self.err)
    }
}

/// Is `name` a program on PATH?
pub fn have(name: &str) -> bool {
    which(name).is_some()
}

pub fn which(name: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let runs = |p: &std::path::Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if name.contains('/') {
        let path = std::path::PathBuf::from(name);
        return runs(&path).then_some(path);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|p| runs(p))
}

/// Run a command and collect its output. Never fails: see `Output::code`.
pub fn run(argv: &[&str], seconds: u64) -> Output {
    let mut cmd = Command::new(argv[0]);
    cmd.args(&argv[1..]);
    collect(cmd, seconds, "")
}

pub fn collect(mut cmd: Command, seconds: u64, input: &str) -> Output {
    let failed = |err: String| Output {
        code: 127,
        out: String::new(),
        err,
    };
    cmd.stdin(if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) => return failed(e.to_string()),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = read_all(child.stdout.take());
    let err = read_all(child.stderr.take());
    let Some(code) = wait(&mut child, Duration::from_secs(seconds)) else {
        let _ = child.kill();
        let _ = child.wait();
        return failed(format!("timed out after {seconds} seconds"));
    };
    // A program left in the background may keep the pipe open.
    let text = |rx: mpsc::Receiver<Vec<u8>>| {
        let bytes = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Output {
        code,
        out: text(out),
        err: text(err),
    }
}

fn read_all(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        let _ = tx.send(bytes);
    });
    rx
}

fn wait(child: &mut Child, limit: Duration) -> Option<i32> {
    let start = Instant::now();
    let mut pause = Duration::from_millis(1);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status.code().unwrap_or(-1)),
            Ok(None) if start.elapsed() >= limit => return None,
            Ok(None) => std::thread::sleep(pause),
            Err(_) => return Some(-1),
        }
        pause = (pause * 2).min(Duration::from_millis(20));
    }
}

/// Run a command, giving each output line (stdout and stderr) to `line`.
/// Returns its exit code, or 127 when it could not start.
pub fn stream(mut cmd: Command, mut line: impl FnMut(&str)) -> i32 {
    let start = || -> std::io::Result<(Child, std::io::PipeReader)> {
        let (reader, writer) = std::io::pipe()?;
        cmd.stdin(Stdio::null())
            .stdout(writer.try_clone()?)
            .stderr(writer);
        let child = cmd.spawn()?;
        // `cmd` still holds the write end: replace it, or reading never ends.
        cmd.stdout(Stdio::null()).stderr(Stdio::null());
        Ok((child, reader))
    };
    let mut start = start;
    let (mut child, reader) = match start() {
        Ok(started) => started,
        Err(e) => {
            line(&format!(
                "could not start the command: {}",
                super::reason(&e)
            ));
            return 127;
        }
    };
    let mut reader = BufReader::new(reader);
    let mut bytes = Vec::new();
    while reader.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&bytes);
        line(text.trim_end_matches(['\n', '\r']));
        bytes.clear();
    }
    child.wait().map_or(-1, |s| s.code().unwrap_or(-1))
}

/// Show `$ command`, run it and show its output as it comes.
pub fn run_log(cmd: Command) -> i32 {
    say(&format!("$ {}", shown(&cmd)));
    stream(cmd, |line| {
        if !line.trim().is_empty() {
            say(line);
        }
    })
}

fn shown(cmd: &Command) -> String {
    std::iter::once(cmd.get_program())
        .chain(cmd.get_args())
        .map(|a| a.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

/// `argv` as a command.
pub fn command<S: AsRef<str>>(argv: &[S]) -> Command {
    let mut cmd = Command::new(argv[0].as_ref());
    cmd.args(argv[1..].iter().map(|a| a.as_ref()));
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_output_input_and_timeouts() {
        let o = run(&["sh", "-c", "echo out; echo err >&2; exit 3"], 5);
        assert_eq!(
            (o.code, o.out.as_str(), o.err.as_str()),
            (3, "out\n", "err\n")
        );
        assert_eq!(collect(Command::new("cat"), 5, "hello").out, "hello");
        assert_eq!(run(&["no-such-program-here"], 5).code, 127);
        let start = Instant::now();
        assert_eq!(run(&["sleep", "20"], 1).code, 127);
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn streams_both_outputs_in_order() {
        let mut lines = Vec::new();
        let code = stream(
            command(&["sh", "-c", "echo a; echo b >&2; echo c; exit 4"]),
            |l| lines.push(l.to_owned()),
        );
        assert_eq!((code, lines.join(" ")), (4, "a b c".to_owned()));
        assert_eq!(stream(Command::new("no-such-program-here"), |_| {}), 127);
    }
}
