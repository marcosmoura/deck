//! The usage commands: the daemon runs an agent's own CLI to read the usage limits of an
//! account, one command per [`UsageSource`] (Claude Code's login: its TUI's `/usage` in a
//! hidden PTY, `claude_run.rs`;
//! Antigravity: `agy usage --json`; OpenCode Go: `opencode api experimental.usage.limits`),
//! with the agent's own login inside the agent's own process. No credential is read and no
//! model is called. Which source a terminal shows is `AgentInfo::usage_source`: Claude Code's
//! and Antigravity's own, and for OpenCode the one of its provider.
//!
//! A run starts after every answer of a hooked terminal of the source, when a terminal
//! becomes hooked and when its source changes ([`Shared::request_usage`]); there is no timer.
//! It is a background task that nothing waits on and that never holds the state lock while
//! the command runs. At most one run per source is in flight; requests that arrive meanwhile
//! queue one more. The answer is applied to every terminal of the source
//! (`Shared::apply_meters`) and kept for the terminals that come to it later.
//!
//! Only the outcome of a run is logged, never its output.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deck_core::agent_info::{
    Change, Meter, Update, UsageSource, parse_agy_usage, parse_opencode_usage,
};
use deck_core::agents::{AgentKind, check_template, render_template};
use deck_core::config::Config;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::watch;

use super::Shared;
use super::claude_run::{CLAUDE_TIMEOUT, ClaudeRun, run_claude, usage_dir};
use crate::env::{self, Env};
use crate::lock;
use crate::terminal::TermHandle;

/// How long a usage command may run before it is killed (Claude Code's run has its own,
/// shorter limit, `claude_run::CLAUDE_TIMEOUT`).
pub(crate) const USAGE_TIMEOUT: Duration = Duration::from_secs(30);
/// The most of the output of OpenCode Go's usage command that is read; one that prints more
/// has failed.
const OUTPUT_MAX: u64 = 64 * 1024;
/// The same for Antigravity's, whose JSON describes every group and bucket in words.
const AGY_OUTPUT_MAX: u64 = 256 * 1024;
/// A failed run keeps the last answer while that one is younger than this.
const KEEP_FOR: Duration = Duration::from_secs(30 * 60);
/// How often a report of a terminal with no limits asks for a run while its source has no
/// answer, so a command that keeps failing never runs in a loop.
pub(crate) const MISSING_EVERY: Duration = Duration::from_secs(60);
/// How long a shutdown or an upgrade waits for a run in flight to be killed and reaped.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// What the daemon remembers of one source's usage command.
#[derive(Debug, Default)]
struct Runs {
    /// A run is in flight.
    running: bool,
    /// One more run is wanted when that one ends, with this environment.
    queued: Option<Env>,
    /// The last answer and when it came, on the daemon's clock.
    last: Option<(Vec<Meter>, Duration)>,
    /// When a report of a terminal with no limits last asked for a run while no answer was
    /// known ([`Shared::usage_missing_due`]).
    missing_asked: Option<Duration>,
}

/// The usage commands' state, beside the daemon's state and under its own lock.
#[derive(Debug)]
pub(crate) struct Usage {
    sources: Mutex<HashMap<UsageSource, Runs>>,
    /// How long a command may run; [`USAGE_TIMEOUT`] outside tests.
    timeout: Mutex<Duration>,
    /// False in the tests of other things, so none runs the developer's own agent.
    allowed: AtomicBool,
    /// Set while the daemon stops or hands over: a run in flight is killed, none starts.
    stop: watch::Sender<bool>,
}

impl Default for Usage {
    fn default() -> Self {
        Self {
            sources: Mutex::default(),
            timeout: Mutex::new(USAGE_TIMEOUT),
            allowed: AtomicBool::new(true),
            stop: watch::channel(false).0,
        }
    }
}

impl Usage {
    /// The last answer of `source`'s usage command.
    fn last(&self, source: UsageSource) -> Option<Vec<Meter>> {
        let sources = lock(&self.sources);
        sources
            .get(&source)
            .and_then(|runs| runs.last.as_ref())
            .map(|(meters, _)| meters.clone())
    }

    fn running(&self) -> bool {
        lock(&self.sources).values().any(|runs| runs.running)
    }
}

/// The agent whose `[agents.<kind>] command` runs `source`'s usage command.
fn agent_of(source: UsageSource) -> AgentKind {
    match source {
        UsageSource::Claude => AgentKind::Claude,
        UsageSource::Antigravity => AgentKind::Antigravity,
        UsageSource::OpenCodeGo => AgentKind::OpenCode,
    }
}

/// The source's name in the log.
fn name(source: UsageSource) -> &'static str {
    match source {
        UsageSource::Claude => "claude",
        UsageSource::Antigravity => "antigravity",
        UsageSource::OpenCodeGo => "opencode-go",
    }
}

/// How one run ended.
#[derive(Debug, PartialEq)]
enum Outcome {
    Answer(Vec<Meter>),
    Failed(&'static str),
    /// Nothing ran: the feature was turned off meanwhile, or the session has no command or
    /// no home to run it in.
    Skipped,
    /// The daemon stops: the run was killed and nothing is applied.
    Stopped,
}

/// The most of the output of `source`'s usage command that is read.
fn output_max(source: UsageSource) -> u64 {
    match source {
        UsageSource::Antigravity => AGY_OUTPUT_MAX,
        UsageSource::Claude => super::claude_run::CLAUDE_OUTPUT_MAX as u64,
        UsageSource::OpenCodeGo => OUTPUT_MAX,
    }
}

/// Whether the config lets the usage commands run.
fn enabled(config: &Config) -> bool {
    config.agent_sidebar.enabled && config.agent_sidebar.usage
}

/// A usage command: `program` with `args` in `home` and never in a project (an agent loads
/// the settings of its working directory), with the session's environment and `no_update`,
/// the variable that keeps a run of that agent from starting an update. As for a listing, the
/// child gets `home` as its `PWD` and no `OLDPWD`: those of the session name the directory it
/// was made in.
fn usage_command(
    program: &str,
    args: &[&str],
    no_update: (&str, &str),
    env: &Env,
    home: &Path,
) -> Command {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .env(no_update.0, no_update.1)
        .env("PWD", home)
        .env_remove("OLDPWD")
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

/// Antigravity's usage command: `program usage --json`, which prints the account's quota
/// and starts no conversation, as [`usage_command`] runs it. `AGY_CLI_DISABLE_AUTO_UPDATE`
/// keeps a run from starting an update.
fn agy_command(program: &str, env: &Env, home: &Path) -> Command {
    let no_update = ("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    usage_command(program, &["usage", "--json"], no_update, env, home)
}

/// OpenCode Go's usage command: `program api experimental.usage.limits`, a call to
/// OpenCode's own server, which holds the user's login, as the agent listing calls
/// `session.list`; as [`usage_command`] runs it. `OPENCODE_DISABLE_AUTOUPDATE` keeps a run from
/// starting an update.
fn opencode_command(program: &str, env: &Env, home: &Path) -> Command {
    let no_update = ("OPENCODE_DISABLE_AUTOUPDATE", "true");
    let args = ["api", "experimental.usage.limits"];
    usage_command(program, &args, no_update, env, home)
}

/// The program of `source`'s usage command and the session's `~`: the first word of
/// `[agents.<kind>] command` of its agent. `None` without a command or without an absolute
/// `HOME`: a relative one would name a directory under the daemon's own.
fn program_of(source: UsageSource, config: &Config, env: &Env) -> Option<(String, PathBuf)> {
    let template = &config.agents.get(agent_of(source)).command;
    check_template(template, false).ok()?;
    let program = render_template(template, None).into_iter().next()?;
    let home = env::lookup(env, "HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())?;
    Some((program, home))
}

/// The usage command of `source` for a session with this environment, run in the session's
/// `~`; `None` for Claude Code, whose limits come from a hidden interactive run
/// ([`claude_run_of`]), and as [`program_of`].
fn command_of(source: UsageSource, config: &Config, env: &Env) -> Option<Command> {
    let (program, home) = program_of(source, config, env)?;
    match source {
        UsageSource::Claude => None,
        UsageSource::Antigravity => Some(agy_command(&program, env, &home)),
        UsageSource::OpenCodeGo => Some(opencode_command(&program, env, &home)),
    }
}

/// Claude Code's hidden run for a session with this environment, in `dir` (deck's own
/// folder, never a project nor the home folder); `None` as [`program_of`].
fn claude_run_of(config: &Config, env: &Env, dir: PathBuf) -> Option<ClaudeRun> {
    let (program, _) = program_of(UsageSource::Claude, config, env)?;
    Some(ClaudeRun {
        program,
        env: env.clone(),
        dir,
        last_screen: None,
    })
}

/// The limits in a usage command's output (Claude Code's are read from its screen).
fn parse(source: UsageSource, output: &[u8]) -> Option<Vec<Meter>> {
    let output = String::from_utf8_lossy(output);
    match source {
        UsageSource::Claude => None,
        UsageSource::Antigravity => parse_agy_usage(&output),
        UsageSource::OpenCodeGo => parse_opencode_usage(&output),
    }
}

async fn kill_and_reap(child: &mut Child) {
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// Runs a usage command to its end, for at most `limit`, and returns what it printed. A
/// command that takes longer, prints more than `output_max` bytes or is still running when
/// `stop` is set is killed and reaped here; `None` is that last case.
async fn run(
    mut command: Command,
    limit: Duration,
    output_max: u64,
    stop: &mut watch::Receiver<bool>,
) -> Option<Result<Vec<u8>, &'static str>> {
    let Ok(mut child) = command.spawn() else {
        return Some(Err("could not start"));
    };
    let Some(stdout) = child.stdout.take() else {
        kill_and_reap(&mut child).await;
        return Some(Err("could not start"));
    };
    let work = async {
        let mut output = Vec::new();
        let mut stdout = stdout.take(output_max + 1);
        let read = stdout.read_to_end(&mut output).await;
        drop(stdout);
        if read.is_err() {
            return Err("could not read");
        }
        if output.len() as u64 > output_max {
            return Err("too much output");
        }
        match child.wait().await {
            Ok(status) if status.success() => Ok(output),
            _ => Err("exit status"),
        }
    };
    let ended = tokio::select! {
        ended = tokio::time::timeout(limit, work) => Some(ended.unwrap_or(Err("timeout"))),
        _ = stop.wait_for(|stop| *stop) => None,
    };
    if !matches!(ended, Some(Ok(_))) {
        kill_and_reap(&mut child).await;
    }
    ended
}

impl Shared {
    /// The test knobs: whether the usage commands may run at all (`Options.usage`), and for
    /// how long one may run ([`USAGE_TIMEOUT`] outside this crate's tests).
    pub(crate) fn set_usage(&self, allowed: bool, timeout: Duration) {
        self.usage.allowed.store(allowed, Ordering::Release);
        *lock(&self.usage.timeout) = timeout;
    }

    /// Asks for a run of `source`'s usage command with the environment of the session whose
    /// terminal reported: started at once, or queued behind the one in flight (any number of
    /// requests meanwhile queue one run, with the environment of the last). Nothing when
    /// `[agent_sidebar]` has it off. Only starts a task: fine under the state lock.
    /// `why` names what asked, for the log (`usage claude: asked (turn end)`).
    pub(super) fn request_usage(self: &Arc<Self>, source: UsageSource, env: &Env, why: &str) {
        if !self.usage.allowed.load(Ordering::Acquire)
            || !enabled(&self.config())
            || *self.usage.stop.borrow()
        {
            return;
        }
        tracing::info!("usage {}: asked ({why})", name(source));
        {
            let mut sources = lock(&self.usage.sources);
            let runs = sources.entry(source).or_default();
            if runs.running {
                runs.queued = Some(env.clone());
                return;
            }
            runs.running = true;
        }
        let (shared, env) = (Arc::clone(self), env.clone());
        self.handle.spawn(shared.run_usage(source, env));
    }

    /// Whether a report of a terminal on `source` that shows no limits asks for a run now: no
    /// answer of `source` is known, and none was asked for this way in the last
    /// [`MISSING_EVERY`]. Notes the time when it says yes.
    pub(super) fn usage_missing_due(&self, source: UsageSource) -> bool {
        let now = self.clock.now();
        let mut sources = lock(&self.usage.sources);
        let runs = sources.entry(source).or_default();
        if runs.last.is_some()
            || runs
                .missing_asked
                .is_some_and(|at| now.saturating_sub(at) < MISSING_EVERY)
        {
            return false;
        }
        runs.missing_asked = Some(now);
        true
    }

    /// One run per usage source that a hooked terminal shows, with the environment of the
    /// first such terminal's session: after the daemon starts and after it adopts the
    /// terminals of a handoff, when the terminals are hooked already (a handoff carries
    /// `hooked`, not the info) and no answer is known. A hooked terminal with no info yet
    /// whose agent alone names its source (Claude Code, Antigravity) gets an empty one, as its
    /// first report would make, so the answer has somewhere to go. Through
    /// [`Shared::request_usage`], so off as it is.
    pub(crate) fn usage_kickoff(self: &Arc<Self>) {
        let now_ms = super::info::unix_ms();
        let wanted: Vec<(UsageSource, Env)> = {
            let st = self.st();
            let mut wanted: Vec<(UsageSource, Env)> = Vec::new();
            for sess in &st.sessions {
                for handle in sess.terminals.values() {
                    let Some(kind) = super::info::terminal_ref(&sess.model, handle.id)
                        .and_then(|t| t.agent.as_ref())
                        .map(|a| a.kind)
                    else {
                        continue;
                    };
                    let mut rt = lock(&handle.agent_rt);
                    if !rt.hooked {
                        continue;
                    }
                    let source = match rt.info.as_ref() {
                        Some(info) => info.usage_source(kind),
                        None => {
                            let source = deck_core::agent_info::usage_source(kind, None);
                            if source.is_some() {
                                rt.apply_info(
                                    kind,
                                    &Update {
                                        changes: Vec::new(),
                                    },
                                    now_ms,
                                );
                                rt.info_dirty = true;
                            }
                            source
                        }
                    };
                    if let Some(source) = source
                        && !wanted.iter().any(|(s, _)| *s == source)
                    {
                        wanted.push((source, sess.env.clone()));
                    }
                }
            }
            wanted
        };
        for (source, env) in wanted {
            self.request_usage(source, &env, "start");
        }
    }

    /// The task of `source`'s runs: one run, then the queued one, until none is queued.
    async fn run_usage(self: Arc<Self>, source: UsageSource, mut env: Env) {
        let mut stop = self.usage.stop.subscribe();
        loop {
            let outcome = self.usage_once(source, &env, &mut stop).await;
            let stopped = outcome == Outcome::Stopped;
            self.usage_ended(source, outcome);
            let next = {
                let mut sources = lock(&self.usage.sources);
                let runs = sources.entry(source).or_default();
                let next = runs.queued.take().filter(|_| !stopped);
                runs.running = next.is_some();
                next
            };
            match next {
                Some(next) => env = next,
                None => return,
            }
        }
    }

    /// One run, without the state lock.
    async fn usage_once(
        &self,
        source: UsageSource,
        env: &Env,
        stop: &mut watch::Receiver<bool>,
    ) -> Outcome {
        if *stop.borrow() {
            return Outcome::Stopped;
        }
        let config = self.config();
        if !enabled(&config) {
            return Outcome::Skipped;
        }
        if source == UsageSource::Claude {
            return self.claude_once(&config, env, stop).await;
        }
        let Some(command) = command_of(source, &config, env) else {
            return Outcome::Skipped;
        };
        let limit = *lock(&self.usage.timeout);
        match run(command, limit, output_max(source), stop).await {
            None => Outcome::Stopped,
            Some(Err(why)) => Outcome::Failed(why),
            Some(Ok(output)) => match parse(source, &output) {
                Some(meters) => Outcome::Answer(meters),
                None => Outcome::Failed("nothing parsed"),
            },
        }
    }

    /// Claude Code's run: its TUI in a hidden PTY, in `<state dir>/claude-usage/`, for at most
    /// [`CLAUDE_TIMEOUT`] on the daemon's clock (or the test knob, when shorter).
    async fn claude_once(
        &self,
        config: &Config,
        env: &Env,
        stop: &watch::Receiver<bool>,
    ) -> Outcome {
        let state_dir = self.paths.state_dir.clone();
        let dir = tokio::task::spawn_blocking(move || usage_dir(&state_dir)).await;
        let Ok(Ok(dir)) = dir else {
            return Outcome::Failed("no folder");
        };
        let Some(run) = claude_run_of(config, env, dir) else {
            return Outcome::Skipped;
        };
        let limit = CLAUDE_TIMEOUT.min(*lock(&self.usage.timeout));
        match run_claude(run, Arc::clone(&self.clock), limit, stop).await {
            None => Outcome::Stopped,
            Some(Err(why)) => Outcome::Failed(why),
            Some(Ok(meters)) => Outcome::Answer(meters),
        }
    }

    /// Logs a run's outcome (never its output) and applies it: an answer to every terminal of
    /// the source; a failure keeps the last answer while it is under [`KEEP_FOR`] old and
    /// clears the limits when it is older or there is none.
    fn usage_ended(self: &Arc<Self>, source: UsageSource, outcome: Outcome) {
        let now = self.clock.now();
        let name = name(source);
        match outcome {
            Outcome::Answer(meters) => {
                tracing::info!("usage {name}: ok");
                // Turned off while the command ran: its answer is not wanted any more.
                if !enabled(&self.config()) {
                    return;
                }
                lock(&self.usage.sources).entry(source).or_default().last =
                    Some((meters.clone(), now));
                self.apply_meters(source, Some(meters));
                // Turned off between that check and here: the reload's clear came first.
                self.usage_config_changed(&self.config());
            }
            Outcome::Failed(why) => {
                tracing::info!("usage {name}: failed: {why}");
                let kept = {
                    let mut sources = lock(&self.usage.sources);
                    let runs = sources.entry(source).or_default();
                    let fresh = runs
                        .last
                        .as_ref()
                        .is_some_and(|(_, at)| now.saturating_sub(*at) < KEEP_FOR);
                    if !fresh {
                        runs.last = None;
                    }
                    fresh
                };
                if !kept {
                    self.apply_meters(source, None);
                }
            }
            Outcome::Skipped | Outcome::Stopped => {}
        }
    }

    /// The config in force is `config`: when it has the usage commands off, the last answers
    /// are forgotten, a queued run is dropped and the limits leave every terminal that shows
    /// them. Not under the state lock.
    pub(super) fn usage_config_changed(self: &Arc<Self>, config: &Config) {
        if enabled(config) {
            return;
        }
        let shown: Vec<UsageSource> = {
            let mut sources = lock(&self.usage.sources);
            sources
                .iter_mut()
                .filter_map(|(source, runs)| {
                    runs.queued = None;
                    runs.last.take().map(|_| *source)
                })
                .collect()
        };
        for source in shown {
            self.apply_meters(source, None);
        }
    }

    /// A terminal's info was just created (its agent became hooked), or its source changed
    /// to `source`: it gets the last answer of that source's usage command at once, before
    /// the run that follows answers. Nothing while the usage commands are off.
    pub(super) fn usage_for_new_info(&self, source: UsageSource, handle: &TermHandle, now_ms: u64) {
        if !self.usage.allowed.load(Ordering::Acquire) || !enabled(&self.config()) {
            return;
        }
        let Some(meters) = self.usage.last(source) else {
            return;
        };
        let update = Update {
            changes: vec![Change::Meters(Some(meters))],
        };
        let mut rt = lock(&handle.agent_rt);
        if let Some(info) = &mut rt.info
            && info.apply(&update, now_ms)
        {
            rt.info_dirty = true;
        }
    }

    /// The daemon stops or hands its terminals over: a run in flight is killed, and this
    /// waits (at most [`STOP_WAIT`]) until it is reaped. No run starts until
    /// [`Shared::resume_usage`].
    pub(crate) async fn stop_usage(&self) {
        self.usage.stop.send_replace(true);
        let deadline = tokio::time::Instant::now() + STOP_WAIT;
        while self.usage.running() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// A handoff did not happen: the usage commands run again.
    pub(crate) fn resume_usage(&self) {
        self.usage.stop.send_replace(false);
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use deck_core::agents::{Activity, AgentStatus};
    use deck_core::model::{SessionId, TerminalId};
    use deck_core::protocol::Response;

    use super::super::info::tests::shared_on_clock;
    use super::*;
    use crate::agents::Event;

    fn env(pairs: &[(&str, &str)]) -> Env {
        pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    fn usage_folder() -> PathBuf {
        PathBuf::from("/state/deck/claude-usage")
    }

    /// A shell resets `PWD` when it starts, so a fake `claude` script cannot show what it was
    /// given: the command itself is read.
    #[test]
    fn claudes_run_starts_its_tui_in_decks_own_folder() {
        let session = env(&[
            ("PATH", "/bin"),
            ("HOME", "/home/u"),
            ("PWD", "/work/repo"),
            ("OLDPWD", "/work/other"),
            ("DISABLE_AUTOUPDATER", "0"),
            ("TERM", "dumb"),
        ]);
        let run = claude_run_of(&Config::default(), &session, usage_folder()).unwrap();
        let command = run.command();
        // No `-p` and no `--no-session-persistence` (print mode's only): the interactive TUI.
        assert_eq!(
            command.get_argv(),
            &[
                "claude",
                "--strict-mcp-config",
                "--settings",
                r#"{"disableAllHooks":true}"#,
            ]
            .map(std::ffi::OsString::from)
        );
        assert_eq!(
            command.get_cwd().map(Path::new),
            Some(usage_folder().as_path())
        );
        let mut vars: Vec<(&str, &str)> = command.iter_extra_env_as_str().collect();
        vars.sort_unstable();
        let folder = usage_folder();
        assert_eq!(
            vars,
            [
                ("DISABLE_AUTOUPDATER", "1"),
                ("HOME", "/home/u"),
                ("PATH", "/bin"),
                ("PWD", folder.to_str().unwrap()),
                ("TERM", "xterm-256color"),
            ],
            "the session's variables, no update, a terminal type, `PWD` of the folder, no \
             `OLDPWD`"
        );
        assert!(command_of(UsageSource::Claude, &Config::default(), &session).is_none());
    }

    #[test]
    fn the_program_is_the_first_word_of_the_configured_command() {
        let home = env(&[("HOME", "/home/u")]);
        let mut config = Config::default();
        config.agents.claude.command = "/opt/claude/bin/claude --model opus".into();
        let run = claude_run_of(&config, &home, usage_folder()).unwrap();
        assert_eq!(run.command().get_argv()[0], "/opt/claude/bin/claude");
        assert_eq!(run.command().get_argv()[1], "--strict-mcp-config");
        // A command that is no command line, and one that is empty: no run.
        for bad in ["claude; rm -rf x", ""] {
            config.agents.claude.command = bad.into();
            assert!(
                claude_run_of(&config, &home, usage_folder()).is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn no_command_without_an_absolute_home() {
        let config = Config::default();
        for session in [
            env(&[]),
            env(&[("HOME", "")]),
            env(&[("HOME", ".")]),
            env(&[("HOME", "home/u")]),
        ] {
            assert!(claude_run_of(&config, &session, usage_folder()).is_none());
        }
        let home = env(&[("HOME", "/home/u")]);
        assert!(claude_run_of(&config, &home, usage_folder()).is_some());
        // Antigravity and OpenCode Go have a command of their own, under the same rules.
        for source in [UsageSource::Antigravity, UsageSource::OpenCodeGo] {
            assert!(command_of(source, &config, &home).is_some());
            for session in [env(&[]), env(&[("HOME", "home/u")])] {
                assert!(command_of(source, &config, &session).is_none());
            }
        }
    }

    #[test]
    fn the_opencode_go_command_calls_opencodes_server_in_the_home_directory() {
        let session = env(&[
            ("PATH", "/bin"),
            ("HOME", "/home/u"),
            ("PWD", "/work/repo"),
            ("OLDPWD", "/work/other"),
        ]);
        let mut config = Config::default();
        config.agents.opencode.command = "/opt/oc/bin/opencode --continue".into();
        let command = command_of(UsageSource::OpenCodeGo, &config, &session).unwrap();
        let command = command.as_std();
        assert_eq!(command.get_program(), "/opt/oc/bin/opencode");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["api", "experimental.usage.limits"]);
        assert_eq!(command.get_current_dir(), Some(Path::new("/home/u")));
        let mut vars: Vec<_> = command.get_envs().collect();
        vars.sort();
        let set = |v: &'static str| Some(OsStr::new(v));
        assert_eq!(
            vars,
            [
                (OsStr::new("HOME"), set("/home/u")),
                (OsStr::new("OPENCODE_DISABLE_AUTOUPDATE"), set("true")),
                (OsStr::new("PATH"), set("/bin")),
                (OsStr::new("PWD"), set("/home/u")),
            ]
        );
        assert_eq!(output_max(UsageSource::OpenCodeGo), 64 * 1024);
    }

    #[test]
    fn the_agy_command_asks_for_the_usage_as_json_in_the_home_directory() {
        let session = env(&[
            ("PATH", "/bin"),
            ("HOME", "/home/u"),
            ("PWD", "/work/repo"),
            ("OLDPWD", "/work/other"),
            ("AGY_CLI_DISABLE_AUTO_UPDATE", "false"),
        ]);
        let mut config = Config::default();
        let command = command_of(UsageSource::Antigravity, &config, &session).unwrap();
        let command = command.as_std();
        assert_eq!(command.get_program(), "agy");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["usage", "--json"]);
        assert_eq!(command.get_current_dir(), Some(Path::new("/home/u")));
        let mut vars: Vec<_> = command.get_envs().collect();
        vars.sort();
        let set = |v: &'static str| Some(OsStr::new(v));
        assert_eq!(
            vars,
            [
                (OsStr::new("AGY_CLI_DISABLE_AUTO_UPDATE"), set("true")),
                (OsStr::new("HOME"), set("/home/u")),
                (OsStr::new("PATH"), set("/bin")),
                (OsStr::new("PWD"), set("/home/u")),
            ],
            "the session's variables, no update, `PWD` of the child's directory, no `OLDPWD`"
        );
        // The program is the first word of `[agents.antigravity] command`, and nothing of
        // Claude Code's command is in it.
        config.agents.antigravity.command = "/opt/agy/bin/agy --sandbox".into();
        let command = command_of(UsageSource::Antigravity, &config, &session).unwrap();
        assert_eq!(command.as_std().get_program(), "/opt/agy/bin/agy");
        let args: Vec<_> = command.as_std().get_args().collect();
        assert_eq!(args, ["usage", "--json"]);
        for bad in ["agy; rm -rf x", ""] {
            config.agents.antigravity.command = bad.into();
            assert!(
                command_of(UsageSource::Antigravity, &config, &session).is_none(),
                "{bad}"
            );
        }
    }

    fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        command
    }

    async fn ran(script: &str, limit: Duration) -> Option<Result<Vec<u8>, &'static str>> {
        let (_keep, mut stop) = watch::channel(false);
        run(sh(script), limit, OUTPUT_MAX, &mut stop).await
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_gives_its_output_or_why_it_failed() {
        let long = Duration::from_secs(20);
        assert_eq!(
            ran("echo hello; echo err >&2", long).await,
            Some(Ok(b"hello\n".to_vec()))
        );
        assert_eq!(
            ran("echo hello; exit 3", long).await,
            Some(Err("exit status"))
        );
        // Exactly the limit is read; one byte more has failed, and the writer is killed.
        let full = format!("head -c {OUTPUT_MAX} /dev/zero");
        assert_eq!(
            ran(&full, long)
                .await
                .map(|r| r.map(|out| out.len() as u64)),
            Some(Ok(OUTPUT_MAX))
        );
        assert_eq!(
            ran("exec cat /dev/zero", long).await,
            Some(Err("too much output"))
        );
        let mut missing = Command::new("/nonexistent/deck-usage-test");
        missing.stdout(Stdio::piped());
        let (_keep, mut stop) = watch::channel(false);
        assert_eq!(
            run(missing, long, OUTPUT_MAX, &mut stop).await,
            Some(Err("could not start"))
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_output_limit_is_the_one_of_the_agent() {
        assert_eq!(output_max(UsageSource::OpenCodeGo), 64 * 1024);
        assert_eq!(output_max(UsageSource::Antigravity), 256 * 1024);
        // Claude Code's hidden run reads at most 256 KiB of its screen's output.
        assert_eq!(output_max(UsageSource::Claude), 256 * 1024);
        // What is too much for OpenCode Go's command is read whole of Antigravity's, up to
        // its own limit.
        let long = Duration::from_secs(20);
        let size = output_max(UsageSource::Antigravity);
        for (kind, bytes, expected) in [
            (UsageSource::OpenCodeGo, size, Err("too much output")),
            (UsageSource::Antigravity, size, Ok(size)),
            (UsageSource::Antigravity, size + 1, Err("too much output")),
        ] {
            let (_keep, mut stop) = watch::channel(false);
            let script = format!("head -c {bytes} /dev/zero");
            let ended = run(sh(&script), long, output_max(kind), &mut stop).await;
            assert_eq!(
                ended.map(|r| r.map(|out| out.len() as u64)),
                Some(expected),
                "{kind:?} {bytes}"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_past_its_limit_or_stopped_is_killed() {
        let started = std::time::Instant::now();
        assert_eq!(
            ran("exec sleep 30", Duration::from_millis(100)).await,
            Some(Err("timeout"))
        );
        // A stop while it runs: killed, and told apart from a failure.
        let (stopper, mut stop) = watch::channel(false);
        let run = tokio::spawn(async move {
            let long = Duration::from_secs(20);
            run(sh("exec sleep 30"), long, OUTPUT_MAX, &mut stop).await
        });
        tokio::time::sleep(Duration::from_millis(100)).await;
        stopper.send_replace(true);
        assert_eq!(run.await.unwrap(), None);
        // A stop that was set before it started.
        let (_stopper, mut stop) = watch::channel(true);
        assert_eq!(
            run_stopped(&mut stop).await,
            None,
            "a run that starts stopped is killed at once"
        );
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "the kills waited"
        );
    }

    async fn run_stopped(
        stop: &mut watch::Receiver<bool>,
    ) -> Option<Result<Vec<u8>, &'static str>> {
        run(
            sh("exec sleep 30"),
            Duration::from_secs(20),
            OUTPUT_MAX,
            stop,
        )
        .await
    }

    /// The recorded screens of Claude Code's TUI that the fake `claude` replays.
    fn fixtures() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../deck-core/tests/fixtures/claude-usage")
    }

    /// The limits the fake `claude`'s last screen (u-04) shows, as the print mode words them.
    fn answer() -> Option<Vec<Meter>> {
        deck_core::agent_info::parse_claude_usage(
            "Current week (all models): 1% used · resets Dec 12 at 10am (UTC)\n\
             Current week (Fable): 0% used · resets Dec 12 at 10am (UTC)\n",
        )
    }

    /// What the fake `opencode` prints: OpenCode Go's five-hour window.
    const GO_ANSWER: &str = r#"{"location":{},"data":{"go":{"rolling":{"percent":12,"resetsAt":"2026-12-07T18:00:00Z"}}}}"#;

    fn go_answer() -> Option<Vec<Meter>> {
        parse_opencode_usage(GO_ANSWER)
    }

    /// A daemon's state with one session whose home has a fake `claude` on its `PATH`. The
    /// script plays Claude Code's TUI from the recorded screens: it logs `run` and its pid,
    /// waits while the file `hold` exists, shows the prompt (u-02), takes the 6 bytes of
    /// `/usage` and shows the completion menu (u-03), takes the `Enter`, then, unless the file
    /// `hang` exists, shows the limits (u-04) and logs `done`; it never ends by itself, and
    /// ignores `SIGTERM` when the file `stubborn` exists. Nothing here depends on how fast it
    /// is: a test holds a run for as long as it needs it in flight.
    struct Faked {
        shared: Arc<Shared>,
        sid: SessionId,
        terminal: TerminalId,
        /// The session's environment.
        env: Env,
        dir: tempfile::TempDir,
    }

    async fn faked() -> Faked {
        faked_on(Arc::new(crate::SystemClock::new())).await
    }

    async fn faked_on(clock: Arc<dyn crate::clock::Clock>) -> Faked {
        let dir = tempfile::Builder::new()
            .prefix("uf")
            .tempdir_in("/tmp")
            .unwrap();
        let root = dir.path();
        fs::create_dir(root.join("bin")).unwrap();
        let script = format!(
            "#!/bin/sh\ndir='{}'\nfx='{}'\n\
             if [ -f \"$dir/stubborn\" ]; then trap '' TERM; fi\n\
             printf 'run\\n' >> \"$dir/log\"\nprintf '%s' \"$$\" > \"$dir/pid\"\n\
             stty -icanon -echo -icrnl min 1 time 0\n\
             show() {{ printf '\\033[H\\033[2J'; cat \"$1\"; }}\n\
             while [ -f \"$dir/hold\" ]; do sleep 0.05; done\n\
             if [ -f \"$dir/die\" ]; then exit 1; fi\n\
             show \"$fx/u-02-ready.ansi\"\n\
             dd bs=1 count=6 of=/dev/null 2>/dev/null\n\
             show \"$fx/u-03-menu.ansi\"\n\
             dd bs=1 count=1 of=/dev/null 2>/dev/null\n\
             if [ -f \"$dir/hang\" ]; then exec sleep 600; fi\n\
             show \"$fx/u-04-usage.ansi\"\nprintf 'done\\n' >> \"$dir/log\"\n\
             exec sleep 600\n",
            root.display(),
            fixtures().display()
        );
        let claude = root.join("bin/claude");
        fs::write(&claude, script).unwrap();
        fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
        // A fake `opencode` that logs its arguments, waits while `hold` exists, and prints
        // [`GO_ANSWER`].
        fs::write(root.join("go-out"), GO_ANSWER).unwrap();
        let script = format!(
            "#!/bin/sh\ndir='{}'\nprintf 'oc %s\\n' \"$*\" >> \"$dir/log\"\n\
             while [ -f \"$dir/hold\" ]; do sleep 0.05; done\n\
             cat \"$dir/go-out\"\n",
            root.display()
        );
        let opencode = root.join("bin/opencode");
        fs::write(&opencode, script).unwrap();
        fs::set_permissions(&opencode, fs::Permissions::from_mode(0o755)).unwrap();
        let shared = shared_on_clock(root, clock);
        shared.set_usage(true, USAGE_TIMEOUT);
        let path = format!("{}:/usr/bin:/bin", root.join("bin").display());
        let session = env(&[("PATH", &path), ("HOME", &root.to_string_lossy())]);
        let (sid, _) = shared
            .new_session(None, root.to_path_buf(), session.clone())
            .await
            .unwrap();
        let terminal = *shared
            .st()
            .session(sid)
            .unwrap()
            .terminals
            .keys()
            .next()
            .unwrap();
        Faked {
            shared,
            sid,
            terminal,
            env: session,
            dir,
        }
    }

    impl Faked {
        fn event(&self, status: AgentStatus) {
            self.event_of(AgentKind::Claude, status);
        }

        fn event_of(&self, kind: AgentKind, status: AgentStatus) {
            let event = Event {
                kind,
                status: Some(status),
                session_id: Some("s1".into()),
                prompt: None,
                activity: Activity::Keep,
                at_ms: 0,
            };
            let answer = self.shared.agent_event(self.terminal, event, None);
            assert_eq!(answer, Response::Ok);
        }

        /// A snapshot of OpenCode's plugin about the provider whose id is `id`, shaped as the
        /// OpenCode reducer sends it: the provider cleared, then set.
        fn opencode_provider(&self, id: &str) {
            let provider = deck_core::agent_info::Provider {
                name: Some("Provider".into()),
                model: Some("Opus 5.5".into()),
                effort: None,
                id: Some(id.into()),
            };
            let update = Update {
                changes: vec![Change::Provider(None), Change::Provider(Some(provider))],
            };
            let answer =
                self.shared
                    .agent_info(self.terminal, AgentKind::OpenCode, Some("s1"), update);
            assert_eq!(answer, Response::Ok);
        }

        /// One turn: a prompt, then the `Stop` that answers it.
        fn turn(&self) {
            self.event(AgentStatus::Working);
            self.event(AgentStatus::Idle);
        }

        fn flag(&self, name: &str, set: bool) {
            let path = self.dir.path().join(name);
            if set {
                fs::write(path, "").unwrap();
            } else {
                fs::remove_file(path).unwrap();
            }
        }

        fn count(&self, line: &str) -> usize {
            let log = fs::read_to_string(self.dir.path().join("log")).unwrap_or_default();
            log.lines().filter(|l| *l == line).count()
        }

        /// The limits the terminal's info holds.
        fn meters(&self) -> Option<Vec<Meter>> {
            let st = self.shared.st();
            let handle = st.session(self.sid)?.terminals.get(&self.terminal)?;
            lock(&handle.agent_rt).info.as_ref()?.meters.clone()
        }

        fn running(&self) -> bool {
            self.shared.usage.running()
        }

        fn cached(&self) -> Option<Vec<Meter>> {
            self.shared.usage.last(UsageSource::Claude)
        }

        async fn stop(self) {
            self.shared.request_shutdown();
            self.shared.finish_shutdown().await;
        }
    }

    /// Waits until `done` holds. The limit only ends a test that would never finish.
    async fn until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while !done() {
            assert!(std::time::Instant::now() < deadline, "timed out: {what}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    impl Faked {
        /// The pid the fake `claude` of the last run wrote, once it did.
        fn pid(&self) -> Option<u32> {
            fs::read_to_string(self.dir.path().join("pid"))
                .ok()?
                .trim()
                .parse()
                .ok()
        }

        /// Whether the process `pid` is gone (reaped, or never was).
        fn gone(pid: u32) -> bool {
            crate::platform::signal(pid, 0).is_err()
        }
    }

    /// A run that never draws the limits, on a manual clock: it fails only once the clock is
    /// at 15 s from its start, and its process is gone then.
    async fn a_run_to_the_limit(stubborn: bool) {
        let clock = Arc::new(crate::ManualClock::new());
        let d = faked_on(Arc::clone(&clock) as Arc<dyn crate::clock::Clock>).await;
        d.event(AgentStatus::Idle);
        until("the first answer", || d.meters() == answer()).await;
        until("the first run's end", || !d.running()).await;
        let first = d.pid().unwrap();
        assert!(Faked::gone(first), "the answered run was ended");

        d.flag("hang", true);
        if stubborn {
            d.flag("stubborn", true);
        }
        fs::remove_file(d.dir.path().join("pid")).unwrap();
        let shared = Arc::clone(&d.shared);
        let env = d.env.clone();
        let run = tokio::spawn(async move {
            let mut stop = shared.usage.stop.subscribe();
            shared
                .usage_once(UsageSource::Claude, &env, &mut stop)
                .await
        });
        until("the hung run starts", || d.pid().is_some()).await;
        clock.advance(CLAUDE_TIMEOUT - Duration::from_millis(1));
        // A lower bound only: a run that ended at 14.999 s would have ended by now.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(!run.is_finished(), "ended before its limit");
        clock.advance(Duration::from_millis(1));
        let outcome = run.await.unwrap();
        assert_eq!(outcome, Outcome::Failed("timeout"));
        assert!(Faked::gone(d.pid().unwrap()), "the hung run was killed");
        d.shared.usage_ended(UsageSource::Claude, outcome);
        assert_eq!(d.count("done"), 1, "the hung run never drew the limits");
        // The answer is young: it stays in the terminal and for the terminals to come.
        assert_eq!(d.meters(), answer());
        assert_eq!(d.cached(), answer());
        d.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_past_the_limit_is_killed_and_the_last_answer_is_kept() {
        a_run_to_the_limit(false).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_run_that_ignores_sigterm_is_killed() {
        a_run_to_the_limit(true).await;
    }

    impl Faked {
        /// A report of Claude Code's that changes nothing of the usage source.
        fn report(&self) {
            let update = Update {
                changes: vec![Change::Title(Some("a title".into()))],
            };
            let answer =
                self.shared
                    .agent_info(self.terminal, AgentKind::Claude, Some("s1"), update);
            assert_eq!(answer, Response::Ok);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_report_with_no_limits_and_no_answer_asks_once_a_minute() {
        let clock = Arc::new(crate::ManualClock::new());
        let d = faked_on(Arc::clone(&clock) as Arc<dyn crate::clock::Clock>).await;
        // The command fails at once: no answer is known.
        d.flag("die", true);
        d.event(AgentStatus::Idle);
        until("the first run's end", || {
            d.count("run") == 1 && !d.running()
        })
        .await;
        // A report of a terminal with no limits asks for a run.
        d.report();
        until("the run of the report", || {
            d.count("run") == 2 && !d.running()
        })
        .await;
        // Not again within the minute, however many reports come.
        d.report();
        d.report();
        // A lower bound only: a run started now would have logged by then.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(d.count("run"), 2);
        // A minute later, again; this time it answers.
        d.flag("die", false);
        clock.advance(MISSING_EVERY);
        d.report();
        until("the answer", || d.meters() == answer()).await;
        until("its end", || !d.running()).await;
        assert_eq!(d.count("run"), 3);
        // With an answer known (and shown), reports ask for nothing, a minute later too.
        clock.advance(MISSING_EVERY);
        d.report();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(d.count("run"), 3);
        d.stop().await;
    }

    /// The handoff file of `d`'s daemon, its terminals marked ended so another state in this
    /// process can adopt them, and that state, which lets the usage commands run.
    async fn handed_over(
        d: &Faked,
    ) -> (
        crate::handoff::file::HandoffFile,
        Arc<Shared>,
        tempfile::TempDir,
    ) {
        let Ok(frozen) = d.shared.freeze(Path::new("/nonexistent/deck")).await else {
            panic!("the terminals did not pause");
        };
        let inherited = crate::handoff::Inherited {
            listener: -1,
            lock: -1,
            state_lock: -1,
        };
        let mut file = d.shared.collect(&frozen, Vec::new(), &inherited).unwrap();
        d.shared.thaw(frozen.handles());
        for rec in &mut file.terminals {
            (rec.pid, rec.fd, rec.exited) = (None, None, Some(0));
        }
        let dir = tempfile::tempdir().unwrap();
        let next = shared_on_clock(dir.path(), Arc::new(crate::SystemClock::new()));
        next.set_usage(true, USAGE_TIMEOUT);
        (file, next, dir)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn after_an_upgrade_an_opencode_terminal_asks_once_its_snapshot_names_the_provider() {
        let d = faked().await;
        d.event_of(AgentKind::OpenCode, AgentStatus::Idle);
        d.opencode_provider("claude-agent");
        until("the claude answer", || d.meters() == answer()).await;
        until("its end", || !d.running()).await;
        // A terminal as `deck upgrade` adopts it (sub-spec 01: the handoff carries `hooked`,
        // never the info) in a daemon that knows no answer yet.
        {
            let st = d.shared.st();
            let handle = st
                .session(d.sid)
                .unwrap()
                .terminals
                .get(&d.terminal)
                .unwrap();
            let mut rt = lock(&handle.agent_rt);
            assert!(rt.hooked);
            rt.info = None;
        }
        lock(&d.shared.usage.sources).clear();
        // The start asks for nothing: OpenCode's source is its provider, not known yet.
        d.shared.usage_kickoff();
        // A turn with no snapshot between: the status events make an info with no provider,
        // so no source, and its end has nothing to ask (the log says so, once).
        d.event_of(AgentKind::OpenCode, AgentStatus::Working);
        d.event_of(AgentKind::OpenCode, AgentStatus::Idle);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(d.count("run"), 1);
        // The plugin's next snapshot names the provider: the source is known, and asked for.
        d.opencode_provider("claude-agent");
        until("the run of the snapshot", || d.count("run") == 2).await;
        until("the answer", || d.meters() == answer()).await;
        until("its end", || !d.running()).await;
        // From here a turn's end asks again, as before the upgrade.
        d.event_of(AgentKind::OpenCode, AgentStatus::Working);
        d.event_of(AgentKind::OpenCode, AgentStatus::Idle);
        until("the run of the turn", || d.count("run") == 3).await;
        until("its end", || !d.running()).await;
        d.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn adopted_hooked_terminals_get_a_run_of_their_source() {
        let d = faked().await;
        d.event(AgentStatus::Idle);
        until("the first answer", || d.meters() == answer()).await;
        until("the first run's end", || !d.running()).await;
        // A handoff carries `hooked`, not the info nor the answer.
        let (file, next, _dir) = handed_over(&d).await;
        next.adopt(file);
        let info_meters = || {
            let st = next.st();
            let handle = st.session(d.sid)?.terminals.get(&d.terminal)?;
            lock(&handle.agent_rt).info.as_ref()?.meters.clone()
        };
        assert_eq!(info_meters(), None);
        // What the daemon does once it adopted them: a run of their source, whose answer
        // the hooked terminal shows.
        next.usage_kickoff();
        until("the adopted terminal's answer", || {
            info_meters() == answer()
        })
        .await;
        assert_eq!(d.count("run"), 2);
        until("that run's end", || !next.usage.running()).await;
        next.request_shutdown();
        next.finish_shutdown().await;
        d.stop().await;
    }

    /// The real hidden run of Claude Code, once, with the real `claude` on `PATH` and this
    /// process's environment, in a temporary folder deck owns: prints the meters, or the
    /// failure and the last screen's text. For a diagnosis by hand only; it never runs in the
    /// gate. `cargo nextest run -p deck-daemon --run-ignored only live_claude_usage`.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "runs the real `claude`, for a diagnosis by hand"]
    async fn live_claude_usage_reads_the_real_limits() {
        let state = tempfile::tempdir().unwrap();
        let dir = usage_dir(state.path()).unwrap();
        let env: Env = std::env::vars_os().collect();
        let last = Arc::new(std::sync::Mutex::new(String::new()));
        let mut run = claude_run_of(&Config::default(), &env, dir).expect("an absolute HOME");
        run.last_screen = Some(Arc::clone(&last));
        let (_keep, stop) = watch::channel(false);
        let clock: Arc<dyn crate::clock::Clock> = Arc::new(crate::SystemClock::new());
        let started = std::time::Instant::now();
        let outcome = run_claude(run, clock, CLAUDE_TIMEOUT, &stop).await;
        let took = started.elapsed();
        match outcome {
            Some(Ok(meters)) => println!("meters in {took:?}: {meters:#?}"),
            other => {
                let screen = last.lock().unwrap().clone();
                println!("failed in {took:?}: {other:?}\nlast screen:\n{screen}");
            }
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_stop_ends_a_run_that_ignores_sigterm_before_it_returns() {
        let d = faked().await;
        d.flag("hang", true);
        d.flag("stubborn", true);
        d.event(AgentStatus::Idle);
        until("the run starts", || d.pid().is_some()).await;
        // The fake ignores `SIGTERM` and never draws the limits: only a `SIGKILL` ends it, and
        // the stop sends that at once, well within `STOP_WAIT`.
        let pid = d.pid().unwrap();
        d.shared.stop_usage().await;
        assert!(!d.running(), "the stop waited for the run's end");
        assert!(Faked::gone(pid), "the run outlived the stop");
        assert_eq!(d.count("done"), 0);
        d.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_run_has_a_private_folder_of_decks_own() {
        let d = faked().await;
        let folder = d.dir.path().join("claude-usage");
        // One made with other permissions before is made private again.
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        d.event(AgentStatus::Idle);
        until("the answer", || d.meters() == answer()).await;
        let mode = fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        d.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_handoff_kills_a_run_in_flight_and_a_failed_one_lets_them_run_again() {
        let d = faked().await;
        d.flag("hold", true);
        d.event(AgentStatus::Idle);
        // The command itself is running, not only its task.
        until("the held run starts", || d.count("run") == 1).await;
        assert!(d.running(), "the hooked terminal started a run");

        // The first half of a handoff: the run is killed and reaped before it goes on.
        let Ok(frozen) = d.shared.freeze(Path::new("/nonexistent/deck")).await else {
            panic!("the terminals did not pause");
        };
        // Still held, so it cannot have ended by itself.
        until("the kill of the run in flight", || !d.running()).await;
        // While the handoff is under way nothing starts, held or not.
        d.flag("hold", false);
        d.turn();
        assert!(!d.running());
        assert_eq!((d.count("done"), d.meters()), (0, None));

        // The handoff did not happen: the next answer runs the command again.
        d.shared.thaw(frozen.handles());
        d.turn();
        until("the run after the thaw", || d.meters() == answer()).await;
        assert_eq!(d.count("done"), 1);
        d.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn turning_usage_off_removes_the_limits_and_forgets_the_answer() {
        let d = faked().await;
        d.event(AgentStatus::Idle);
        until("the first answer", || d.meters() == answer()).await;
        until("the first run's end", || !d.running()).await;
        let config = |change: fn(&mut Config)| {
            let mut config = Config::clone(&d.shared.config());
            change(&mut config);
            config
        };

        // Off while a run is in flight: the limits go at once, and its answer is dropped.
        d.flag("hold", true);
        d.turn();
        until("the held run starts", || d.count("run") == 2).await;
        assert!(d.running());
        d.shared
            .reload(config(|c| c.agent_sidebar.usage = false), Vec::new());
        assert_eq!((d.meters(), d.cached()), (None, None));
        d.flag("hold", false);
        until("the held run's end", || !d.running()).await;
        assert_eq!(d.count("done"), 2, "the held run answered");
        assert_eq!((d.meters(), d.cached()), (None, None));

        // While it is off no answer starts a run, and an agent that comes back gets nothing.
        d.turn();
        assert!(!d.running());
        d.event(AgentStatus::None);
        d.event(AgentStatus::Idle);
        assert!(!d.running());
        assert_eq!((d.meters(), d.count("run")), (None, 2));

        // On again: the next answer brings the limits back.
        d.shared
            .reload(config(|c| c.agent_sidebar.usage = true), Vec::new());
        assert_eq!(d.meters(), None);
        d.turn();
        until("the answer after it is on again", || d.meters() == answer()).await;

        // The whole column off does the same as its usage.
        until("that run's end", || !d.running()).await;
        d.shared
            .reload(config(|c| c.agent_sidebar.enabled = false), Vec::new());
        assert_eq!((d.meters(), d.cached()), (None, None));
        d.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_opencode_terminal_shows_the_limits_of_its_providers_source() {
        let d = faked().await;
        let go_runs = || d.count("oc api experimental.usage.limits");
        d.event_of(AgentKind::OpenCode, AgentStatus::Idle);
        // On OpenCode's Claude Agent provider: Claude Code's command, and its meters.
        d.opencode_provider("claude-agent");
        until("the claude answer", || d.meters() == answer()).await;
        until("the claude run's end", || !d.running()).await;
        assert_eq!((d.count("run"), go_runs()), (1, 0));
        // More snapshots on the same provider keep the meters and start no run.
        d.opencode_provider("claude-agent");
        d.opencode_provider("claude-agent");
        assert!(!d.running());
        assert_eq!((d.meters(), d.count("run")), (answer(), 1));

        // To OpenCode Go: the Claude meters go at once, and `opencode api` runs.
        d.flag("hold", true);
        d.opencode_provider("opencode-go");
        assert_eq!(d.meters(), None);
        until("the go run starts", || go_runs() == 1).await;
        d.flag("hold", false);
        until("the go answer", || d.meters() == go_answer()).await;
        until("the go run's end", || !d.running()).await;
        assert_eq!(d.count("run"), 1, "no claude run for it");
        // Its turn's end asks again, of its own source.
        d.event_of(AgentKind::OpenCode, AgentStatus::Working);
        d.event_of(AgentKind::OpenCode, AgentStatus::Idle);
        until("the go run of the turn", || go_runs() == 2).await;
        until("that run's end", || !d.running()).await;

        // A provider deck has no source for: no limits and no run.
        d.opencode_provider("anthropic");
        assert_eq!(d.meters(), None);
        assert!(!d.running());
        d.event_of(AgentKind::OpenCode, AgentStatus::Working);
        d.event_of(AgentKind::OpenCode, AgentStatus::Idle);
        assert!(!d.running());
        assert_eq!((d.count("run"), go_runs()), (1, 2));
        // Back to Claude Agent: the last Claude answer at once.
        d.flag("hold", true);
        d.opencode_provider("claude-agent");
        assert_eq!(d.meters(), answer());
        d.flag("hold", false);
        until("the last run's end", || !d.running()).await;
        d.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_info_gets_the_last_answer_only_while_usage_is_on() {
        let d = faked().await;
        d.event(AgentStatus::Idle);
        until("the first answer", || d.meters() == answer()).await;
        until("the first run's end", || !d.running()).await;
        let comes_back = || {
            d.event(AgentStatus::None);
            assert_eq!(d.meters(), None);
            d.event(AgentStatus::Idle);
        };
        // The agent leaves and comes back while the command is held: the cached answer is
        // there at once, before the run it started answers.
        d.flag("hold", true);
        comes_back();
        assert!(d.running());
        assert_eq!(d.meters(), answer());
        d.flag("hold", false);
        until("the held run's end", || !d.running()).await;

        // With the commands not allowed at all (the seam of other tests), a cached answer
        // is not handed out either.
        d.shared.set_usage(false, USAGE_TIMEOUT);
        comes_back();
        assert!(!d.running());
        assert_eq!(d.meters(), None);
        d.stop().await;
    }
}
