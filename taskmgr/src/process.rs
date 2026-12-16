//! Shared by the desktop process and the narrowly scoped pkexec helper.
use std::io::{Error, ErrorKind, Result};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

pub fn apply(pid: u32, start: u64, action: &str) -> Result<()> {
    if pid <= 1 || pid > i32::MAX as u32 || pid == std::process::id() || start == 0 {
        return Err(ErrorKind::InvalidInput.into());
    }
    // Pin the process before checking its original start time, including after authentication.
    let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32 };
    if raw < 0 {
        return Err(Error::last_os_error());
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let current = stat
        .rsplit_once(") ")
        .and_then(|(_, s)| s.split_whitespace().nth(19))
        .and_then(|s| s.parse::<u64>().ok());
    if current != Some(start) {
        return Err(Error::other("Process has changed"));
    }
    let signal = match action {
        "End task" | "End process tree" => libc::SIGTERM,
        "Force quit" => libc::SIGKILL,
        "Suspend" => libc::SIGSTOP,
        "Resume" => libc::SIGCONT,
        _ => 0,
    };
    let rc = if signal != 0 {
        unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                fd.as_raw_fd(),
                signal,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            ) as i32
        }
    } else {
        let nice = match action {
            "High" => -10,
            "Above normal" => -5,
            "Normal" => 0,
            "Below normal" => 5,
            "Low" | "Efficiency mode" => 19,
            _ => return Err(ErrorKind::InvalidInput.into()),
        };
        unsafe { libc::setpriority(libc::PRIO_PROCESS, pid, nice) }
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(Error::last_os_error())
    }
}
