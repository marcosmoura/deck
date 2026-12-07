//! Claude Code's usage limits from a hidden interactive run (DECK-59 sub-spec 12). `claude -p
//! /usage` scans every local session before it prints (about 35 s); the TUI's `/usage` draws
//! the limits at once. So the daemon starts Claude Code in a PTY and an emulator of its own
//! (never a deck terminal: no model entry, no view, no client sees it), feeds each screen to the
//! pure `deck_core::agent_info::claude_usage::UsageRun` and sends the keys it answers, then ends
//! the run: `SIGTERM` to its process group, `SIGKILL` after [`KILL_AFTER`].
//!
//! The run is driven on a blocking thread (the PTY's reads block, and the emulator stays on
//! the thread that made it); a reader thread passes the PTY's output over a channel. Nothing of
//! the screen is kept or logged.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use deck_core::agent_info::Meter;
use deck_core::agent_info::claude_usage::{UsageRun, UsageStep};
use deck_core::model::TerminalId;
use deck_core::protocol::Modes;
use deck_core::screen::Screen;
use portable_pty::{Child, CommandBuilder, PtySize, native_pty_system};
use tokio::sync::watch;

use super::open_keys::encode;
use crate::clock::Clock;
use crate::emu::Emu;
use crate::env::Env;

/// The hidden PTY's size.
const COLS: u16 = 140;
const ROWS: u16 = 50;
/// The longest a run may take from its start to the limits, on the daemon's clock.
pub(crate) const CLAUDE_TIMEOUT: Duration = Duration::from_secs(15);
/// The most of the run's output that is read; a run that prints more has failed.
pub(crate) const CLAUDE_OUTPUT_MAX: usize = 256 * 1024;
/// How long a run has after `SIGTERM` before its process group gets `SIGKILL`.
pub(crate) const KILL_AFTER: Duration = Duration::from_secs(2);
/// How often the driver looks at the clock and the stop flag while no output comes.
const LOOK: Duration = Duration::from_millis(10);
/// How long a quiet screen goes before it is looked at again.
const LOOK_AGAIN: Duration = Duration::from_millis(250);
/// How long keys are given to settle before the screen is answered again.
const SETTLE: Duration = Duration::from_millis(400);

/// What a run needs: the program (`[agents.claude] command`'s first word), the session's
/// environment and the folder it runs in.
#[derive(Debug, Clone)]
pub(crate) struct ClaudeRun {
    pub program: String,
    pub env: Env,
    pub dir: PathBuf,
    /// Where the text of the last screen read goes, for a diagnosis by hand (the ignored live
    /// test); `None` in the daemon, which keeps nothing of the screen.
    pub last_screen: Option<Arc<std::sync::Mutex<String>>>,
}

impl ClaudeRun {
    /// The command: the program with no MCP server started and no hook run (deck's own
    /// included), the session's environment with `DISABLE_AUTOUPDATER=1` (no update starts)
    /// and `TERM=xterm-256color`, in `dir`, with `dir` as its `PWD` and no `OLDPWD`.
    pub(crate) fn command(&self) -> CommandBuilder {
        let mut cmd = CommandBuilder::new(&self.program);
        cmd.args([
            "--strict-mcp-config",
            "--settings",
            r#"{"disableAllHooks":true}"#,
        ]);
        cmd.env_clear();
        for (k, v) in &self.env {
            if k != "OLDPWD" {
                cmd.env(k, v);
            }
        }
        cmd.env("DISABLE_AUTOUPDATER", "1");
        cmd.env("TERM", "xterm-256color");
        cmd.env("PWD", &self.dir);
        cmd.cwd(&self.dir);
        cmd
    }

    /// The ways Claude Code's trust dialog may name the run's folder: its path and its real
    /// path (on macOS `/var` is `/private/var`).
    fn folders(&self) -> Vec<String> {
        let mut folders = vec![self.dir.to_string_lossy().into_owned()];
        if let Ok(real) = self.dir.canonicalize() {
            let real = real.to_string_lossy().into_owned();
            if !folders.contains(&real) {
                folders.push(real);
            }
        }
        folders
    }
}

/// Makes `<state dir>/claude-usage`, `0700`, and gives its path.
pub(crate) fn usage_dir(state_dir: &Path) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let dir = state_dir.join("claude-usage");
    std::fs::create_dir_all(&dir)?;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    Ok(dir)
}

/// Runs `run` to the limits, for at most `limit` on `clock`, and ends it. `None` when `stop`
/// was set meanwhile (the daemon stops or hands over): the run is ended all the same.
pub(crate) async fn run_claude(
    run: ClaudeRun,
    clock: Arc<dyn Clock>,
    limit: Duration,
    stop: &watch::Receiver<bool>,
) -> Option<Result<Vec<Meter>, &'static str>> {
    let stop = stop.clone();
    tokio::task::spawn_blocking(move || drive(&run, clock.as_ref(), limit, &stop))
        .await
        .unwrap_or(Some(Err("could not run")))
}

/// The blocking side of [`run_claude`].
fn drive(
    run: &ClaudeRun,
    clock: &dyn Clock,
    limit: Duration,
    stop: &watch::Receiver<bool>,
) -> Option<Result<Vec<Meter>, &'static str>> {
    let size = PtySize {
        rows: ROWS,
        cols: COLS,
        pixel_width: 0,
        pixel_height: 0,
    };
    let Ok(pair) = native_pty_system().openpty(size) else {
        return Some(Err("could not start"));
    };
    // portable-pty starts the child in a session of its own: its group is its pid.
    let Ok(child) = pair.slave.spawn_command(run.command()) else {
        return Some(Err("could not start"));
    };
    // From here the child is ended whatever happens, a panic included.
    let mut running = Running {
        child,
        grace: Duration::ZERO,
        stop: stop.clone(),
    };
    drop(pair.slave);
    let master = pair.master;
    let (Ok(reader), Ok(writer)) = (master.try_clone_reader(), master.take_writer()) else {
        return Some(Err("could not start"));
    };
    let outcome = steps(run, reader, writer, clock, limit, stop);
    // Ended by itself: `SIGTERM` first. A stop: `SIGKILL` at once.
    if outcome.is_some() {
        running.grace = KILL_AFTER;
    }
    // Our side of the PTY closed first, so the run's writes fail rather than wait.
    drop(master);
    drop(running);
    outcome
}

/// Reads the PTY's output into an emulator and answers each screen, until the limits, the
/// time limit, a stop or a failure.
fn steps(
    run: &ClaudeRun,
    mut reader: Box<dyn Read + Send>,
    mut writer: Box<dyn Write + Send>,
    clock: &dyn Clock,
    limit: Duration,
    stop: &watch::Receiver<bool>,
) -> Option<Result<Vec<Meter>, &'static str>> {
    let Ok(mut emu) = Emu::new(COLS, ROWS, 0) else {
        return Some(Err("could not start"));
    };
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    // The reader ends by itself once the run's processes are gone and the PTY is closed. It
    // keeps draining after `steps` returns: a process exiting on macOS waits for its terminal's
    // output to drain, so a master nobody reads would hold the run in exit and `wait` forever.
    let spawned = std::thread::Builder::new()
        .name("deck-claude-usage".into())
        .spawn(move || {
            let mut buf = [0u8; 8192];
            let mut tx = Some(tx);
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        if let Some(sender) = &tx
                            && sender
                                .send(buf.get(..n).unwrap_or_default().to_vec())
                                .is_err()
                        {
                            tx = None;
                        }
                    }
                }
            }
        });
    if spawned.is_err() {
        return Some(Err("could not start"));
    }
    let started = clock.now();
    let mut machine = UsageRun::new(run.folders());
    let mut read = 0usize;
    // Real time: the run's own limit is on `clock`, but looking again and letting keys
    // settle are about the program's pace.
    let mut looked = Instant::now();
    let mut sent: Option<Instant> = None;
    // The program ended: its last screen is still answered once (the limits may be on it).
    let mut ended = false;
    loop {
        if *stop.borrow() {
            return None;
        }
        if clock.now().saturating_sub(started) >= limit {
            return Some(Err("timeout"));
        }
        let mut bytes = match rx.recv_timeout(LOOK) {
            Ok(bytes) => bytes,
            // A quiet screen is looked at again now and then, so a key the program lost (sent
            // before it took input) is sent again.
            Err(RecvTimeoutError::Timeout) if looked.elapsed() >= LOOK_AGAIN => Vec::new(),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) if !ended => {
                ended = true;
                Vec::new()
            }
            Err(RecvTimeoutError::Disconnected) => return Some(Err("ended early")),
        };
        looked = Instant::now();
        // This output and what else came meanwhile, so a screen is read once it is drawn.
        loop {
            read += bytes.len();
            if read > CLAUDE_OUTPUT_MAX {
                return Some(Err("too much output"));
            }
            // The program's queries go unanswered: answered, Claude Code turns on keyboard
            // modes whose keys it then reads differently, and the plain keys below are lost
            // (seen live, 7 Dec 2026). Unanswered, it runs as on a plain terminal.
            let _ = emu.feed(&bytes);
            match rx.try_recv() {
                Ok(more) => bytes = more,
                Err(_) => break,
            }
        }
        let lines = emu.capture(TerminalId(0), None, false, true).lines;
        let screen = Screen::from_lines(lines.iter().map(String::as_str));
        if let Some(last) = &run.last_screen
            && let Ok(mut last) = last.lock()
        {
            *last = (0..screen.rows.len())
                .map(|y| screen.text(y))
                .collect::<Vec<_>>()
                .join("\n");
        }
        // A key the program takes too soon after the last one can be lost or undone (Claude
        // Code's trust dialog resets on an `Enter` right after its `↓`, seen live): the screen
        // is answered again only once the last keys have settled.
        if !ended && sent.is_some_and(|at| at.elapsed() < SETTLE) {
            continue;
        }
        match machine.step(&screen) {
            UsageStep::Keys(_) if ended => return Some(Err("ended early")),
            UsageStep::Keys(keys) => {
                let bytes: Vec<u8> = keys
                    .iter()
                    .flat_map(|k| encode(*k, Modes::default()))
                    .collect();
                sent = Some(Instant::now());
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    return Some(Err("could not write"));
                }
            }
            UsageStep::Wait => {}
            UsageStep::Done(meters) => return Some(Ok(meters)),
            UsageStep::Stop => return Some(Err("trust dialog for another folder")),
        }
    }
}

/// The run's child, ended when this is dropped, however the run ended (a panic included):
/// with `grace` before `SIGKILL`, which is zero unless the run ended by itself (the limits
/// read, the time limit, a failure). A stop gets no grace, so it ends within the daemon's
/// `STOP_WAIT`.
struct Running {
    child: Box<dyn Child + Send + Sync>,
    grace: Duration,
    stop: watch::Receiver<bool>,
}

impl Drop for Running {
    fn drop(&mut self) {
        end(self.child.as_mut(), self.grace, &self.stop);
    }
}

/// Ends the run: `SIGTERM` to its process group, `SIGKILL` once its leader is gone, `grace`
/// is over or a stop comes (at once with no grace), then reaps the leader. The group is
/// signalled only while the leader is unreaped, so its pid still names this group.
fn end(child: &mut (dyn Child + Send + Sync), grace: Duration, stop: &watch::Receiver<bool>) {
    let Some(pid) = child.process_id() else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    if !grace.is_zero() {
        let _ = crate::platform::signal_group(pid, libc::SIGTERM);
        let deadline = Instant::now() + grace;
        while Instant::now() < deadline && !*stop.borrow() {
            // Ended (not reaped yet), or no such child: on to what it left behind.
            if crate::platform::has_exited(pid).unwrap_or(true) {
                break;
            }
            std::thread::sleep(LOOK);
        }
    }
    let _ = crate::platform::signal_group(pid, libc::SIGKILL);
    let _ = child.wait();
}
