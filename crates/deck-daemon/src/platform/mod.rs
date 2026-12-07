//! The `unsafe` of the daemon: questions to the operating system. Everything else is safe
//! code.

#![allow(unsafe_code)]

mod adopted;
mod exec;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

use std::time::Duration;

pub use adopted::{AdoptedChild, AdoptedMaster, finished};
pub use exec::{
    block_handoff_signals, catch_early_signals, close_inherited, execve, fd_identity,
    is_listening_socket, own_fd, set_cloexec, take_early_signals, unblock_handoff_signals,
};
#[cfg(target_os = "linux")]
pub use linux::{process_argv, process_cwd};
#[cfg(target_os = "macos")]
pub use macos::{process_argv, process_cwd};

/// What the daemon process uses; a figure that cannot be read is `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SelfStats {
    /// Resident memory in bytes.
    pub rss_bytes: Option<u64>,
    /// Open file descriptors.
    pub fds: Option<u32>,
    pub threads: Option<u32>,
    pub cpu_user: Option<Duration>,
    pub cpu_system: Option<Duration>,
}

/// Measures the daemon process: memory, descriptors, threads and CPU time. Reads files or
/// asks the kernel, so it runs off the async workers.
pub fn self_stats() -> SelfStats {
    let cpu = cpu_times();
    #[cfg(target_os = "linux")]
    let (rss_bytes, fds, threads) = (linux::rss_bytes(), linux::fds(), linux::threads());
    #[cfg(target_os = "macos")]
    let (rss_bytes, fds, threads) = (macos::rss_bytes(), macos::fds(), macos::threads());
    SelfStats {
        rss_bytes,
        fds,
        threads,
        cpu_user: cpu.map(|c| c.0),
        cpu_system: cpu.map(|c| c.1),
    }
}

/// The user and system CPU time of this process, from `getrusage`.
fn cpu_times() -> Option<(Duration, Duration)> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` is a zeroed `rusage`, valid for `getrusage` to write.
    let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    // SAFETY: the call succeeded, so it filled the struct; zero bytes were valid before.
    let usage = unsafe { usage.assume_init() };
    let of = |t: libc::timeval| {
        Duration::new(
            u64::try_from(t.tv_sec).unwrap_or(0),
            u32::try_from(t.tv_usec).unwrap_or(0).saturating_mul(1000),
        )
    };
    Some((of(usage.ru_utime), of(usage.ru_stime)))
}

/// The foreground process of a PTY: the leader of its foreground process group (`tcgetpgrp`
/// on the master) and its argv as the kernel holds it. `None` when either cannot be read,
/// for example when the process just ended.
pub fn foreground_process(master: &dyn portable_pty::MasterPty) -> Option<(u32, Vec<String>)> {
    let pid = u32::try_from(master.process_group_leader()?).ok()?;
    let argv = process_argv(pid)?;
    (!argv.is_empty()).then_some((pid, argv))
}

/// The exit code in a raw `waitpid` status: the code of a normal exit, `128 + n` for a death
/// by signal `n`.
fn decode_status(raw: libc::c_int) -> i32 {
    if libc::WIFEXITED(raw) {
        libc::WEXITSTATUS(raw)
    } else if libc::WIFSIGNALED(raw) {
        128 + libc::WTERMSIG(raw)
    } else {
        1
    }
}

/// Reaps the child `pid` when it has ended, without blocking: its exit code, or `None` while
/// it runs. portable-pty reports a death by signal as code 1 with only a text name, so the
/// daemon asks the operating system itself. The same POSIX call on macOS and Linux.
pub fn wait_status(pid: u32) -> std::io::Result<Option<i32>> {
    reap(pid, libc::WNOHANG)
}

/// Waits until the child `pid` has ended and reaps it: its exit code.
pub fn wait_exit(pid: u32) -> std::io::Result<i32> {
    reap(pid, 0)?.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::UnexpectedEof))
}

/// The pid of one process for `waitpid` and `kill`. Zero and a negative number are refused:
/// they would mean a process group, here the daemon's own.
fn one_process(pid: u32) -> std::io::Result<libc::pid_t> {
    libc::pid_t::try_from(pid)
        .ok()
        .filter(|pid| *pid > 0)
        .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))
}

fn reap(pid: u32, flags: libc::c_int) -> std::io::Result<Option<i32>> {
    let pid = one_process(pid)?;
    loop {
        let mut raw: libc::c_int = 0;
        // SAFETY: `raw` is a valid `c_int` that `waitpid` writes the status to; with
        // `WNOHANG` the call returns at once, without it until the child ends.
        let rc = unsafe { libc::waitpid(pid, &mut raw, flags) };
        if rc == 0 {
            return Ok(None);
        }
        if rc == pid {
            return Ok(Some(decode_status(raw)));
        }
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EINTR) {
            return Err(err);
        }
    }
}

/// Reaps every child that has already ended, without blocking: `(pid, exit code)` of each.
/// A new image of a live upgrade does it once, before it starts its own wait threads, for
/// children the old image left behind (processes that were being discarded, listing
/// helpers) and for adopted terminals whose program ended during the handoff.
pub fn reap_children() -> Vec<(u32, i32)> {
    let mut reaped = Vec::new();
    loop {
        let mut raw: libc::c_int = 0;
        // SAFETY: `raw` is a valid `c_int` that `waitpid` writes the status to; `WNOHANG`
        // makes the call return at once.
        let rc = unsafe { libc::waitpid(-1, &mut raw, libc::WNOHANG) };
        if rc > 0 {
            if let Ok(pid) = u32::try_from(rc) {
                reaped.push((pid, decode_status(raw)));
            }
        } else if rc == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
            return reaped;
        }
    }
}

/// Sends `signal` to the process `pid`.
pub fn signal(pid: u32, signal: libc::c_int) -> std::io::Result<()> {
    let pid = one_process(pid)?;
    // SAFETY: `kill` only takes two integers.
    if unsafe { libc::kill(pid, signal) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Sends `signal` to the process group led by `pid` (a child started in a session of its own,
/// as portable-pty starts one). Zero and negative pids are refused, as for [`signal`]: they
/// would name the daemon's own group or every process.
pub fn signal_group(pid: u32, signal: libc::c_int) -> std::io::Result<()> {
    let pid = one_process(pid)?;
    // SAFETY: `killpg` only takes two integers.
    if unsafe { libc::killpg(pid, signal) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Whether the child `pid` has ended, without reaping it (`waitid` with `WNOWAIT`): until it
/// is reaped its pid, and the group it leads, cannot be given to another process. An error
/// (no such child) is `Err`.
pub fn has_exited(pid: u32) -> std::io::Result<bool> {
    let pid = one_process(pid)?;
    let id = libc::id_t::try_from(pid)
        .map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
    // SAFETY: `siginfo_t` is a plain C struct for which all zeroes is a valid value.
    let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
    let flags = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
    // SAFETY: `info` is a valid `siginfo_t` that `waitid` writes to; with `WNOHANG` the call
    // returns at once, and `WNOWAIT` leaves the child unreaped.
    let rc = unsafe { libc::waitid(libc::P_PID, id, &mut info, flags) };
    if rc != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // With `WNOHANG`, a child that has not changed state leaves `si_pid` 0.
    Ok(siginfo_pid(&info) != 0)
}

#[cfg(target_os = "linux")]
fn siginfo_pid(info: &libc::siginfo_t) -> libc::pid_t {
    // SAFETY: `waitid` filled `info` for a child's state change, whose union member holds
    // the pid.
    unsafe { info.si_pid() }
}

#[cfg(not(target_os = "linux"))]
fn siginfo_pid(info: &libc::siginfo_t) -> libc::pid_t {
    info.si_pid
}

/// Waits for `fd` or `wake` to have something to read, for ever when `timeout` is `None`.
/// The answer is `(fd, wake)`: whether each is readable, hung up or failed. Both `false` is
/// a timeout or an interrupted wait.
pub fn poll_readable_or_woken(
    fd: std::os::fd::RawFd,
    wake: std::os::fd::RawFd,
    timeout: Option<Duration>,
) -> (bool, bool) {
    let new = |fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let mut entries = [new(fd), new(wake)];
    let millis = timeout.map_or(-1, |t| {
        libc::c_int::try_from(t.as_millis()).unwrap_or(libc::c_int::MAX)
    });
    // SAFETY: `entries` holds two valid `pollfd`s, and the count passed is 2.
    let rc = unsafe { libc::poll(entries.as_mut_ptr(), 2, millis) };
    if rc < 0 && std::io::Error::last_os_error().raw_os_error() != Some(libc::EINTR) {
        // A failing poll: let the read say what is wrong.
        return (true, false);
    }
    if rc <= 0 {
        return (false, false);
    }
    (entries[0].revents != 0, entries[1].revents != 0)
}

/// The machine's host name, empty when it cannot be read.
pub fn hostname() -> String {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` is valid for `buf.len()` bytes; `gethostname` writes at most that many
    // and `buf` is zeroed, so a name cut at the limit still ends at a NUL below.
    let rc = unsafe { libc::gethostname(buf.as_mut_ptr().cast(), buf.len() - 1) };
    if rc != 0 {
        return String::new();
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(0);
    buf.get(..end)
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn a_pid_that_means_a_process_group_is_refused() {
        // Signal 0 to pid 0 would succeed: it asks about the caller's own group.
        for pid in [0, u32::MAX] {
            let refused = std::io::ErrorKind::InvalidInput;
            assert_eq!(signal(pid, 0).unwrap_err().kind(), refused, "{pid}");
            assert_eq!(wait_exit(pid).unwrap_err().kind(), refused, "{pid}");
            assert_eq!(wait_status(pid).unwrap_err().kind(), refused, "{pid}");
        }
        assert!(signal(std::process::id(), 0).is_ok());
    }

    #[test]
    fn a_raw_status_maps_to_an_exit_code() {
        // Raw statuses as `waitpid` returns them: the code in the second byte, or the
        // signal in the low seven bits.
        assert_eq!(decode_status(0), 0);
        assert_eq!(decode_status(3 << 8), 3);
        assert_eq!(decode_status(101 << 8), 101);
        assert_eq!(decode_status(libc::SIGTERM), 143);
        assert_eq!(decode_status(libc::SIGKILL), 137);
        assert_eq!(decode_status(libc::SIGHUP), 129);
    }

    /// The code of a child that ends by itself, as `wait_status` reads it on this OS.
    #[allow(clippy::zombie_processes, reason = "`wait_status` reaps the child")]
    fn code_of(script: &str) -> Option<i32> {
        let child = Command::new("/bin/sh")
            .args(["-c", script])
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            if let Some(code) = wait_status(child.id()).unwrap() {
                return Some(code);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        None
    }

    #[test]
    #[allow(clippy::zombie_processes, reason = "`wait_status` reaps the child")]
    fn wait_status_reads_an_exit_and_a_signal_death() {
        assert_eq!(code_of("exit 3"), Some(3));
        assert_eq!(code_of("kill -TERM $$"), Some(143));
        // Reaped: a second ask is an error, not a status.
        let child = Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .unwrap();
        let pid = child.id();
        while wait_status(pid).unwrap().is_none() {}
        assert!(wait_status(pid).is_err());
    }

    #[test]
    fn self_stats_are_plausible_and_cpu_does_not_go_back() {
        // A test process may hold only the three standard descriptors; two more make the
        // count's growth checkable.
        let before = self_stats();
        let open: Vec<_> = (0..2)
            .map(|_| std::fs::File::open("/dev/null").unwrap())
            .collect();
        let first = self_stats();
        assert!(first.fds.unwrap() >= before.fds.unwrap() + 2, "{first:?}");
        assert!(first.fds.unwrap() > 3, "{first:?}");
        assert!(first.rss_bytes.unwrap() > 1 << 20);
        assert!(first.threads.unwrap() >= 1);
        // Burn some CPU so the second reading can only be later.
        let mut x = 0u64;
        for i in 0..5_000_000u64 {
            x = x.wrapping_add(std::hint::black_box(i));
        }
        std::hint::black_box(x);
        let second = self_stats();
        drop(open);
        assert!(second.cpu_user.unwrap() >= first.cpu_user.unwrap());
        assert!(second.cpu_system.unwrap() >= first.cpu_system.unwrap());
    }

    #[test]
    fn the_hostname_matches_the_hostname_command() {
        let expected = if cfg!(target_os = "linux") {
            std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap()
        } else {
            let out = Command::new("hostname").output().unwrap();
            String::from_utf8_lossy(&out.stdout).into_owned()
        };
        assert_eq!(hostname(), expected.trim_end());
    }
}
