//! The usage run of Claude Code, with a fake `claude` on the session's `PATH` (a script that
//! logs how it was run and replays the recorded screens of its TUI as it gets keys): when it runs, how, what is queued, what is
//! killed, who gets the answer, and that its output is never logged. Antigravity's, with a
//! fake `agy` beside it: the same schedule, its own run and queue, its own terminals. No test
//! runs the real `claude` or `agy`.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fmt::Write as _;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use deck_core::agent_info::{AgentInfo, Change, Meter, Update};
use deck_core::agents::{Activity, AgentKind, AgentStatus};
use deck_core::config::Config;
use deck_core::model::TerminalId;
use deck_core::protocol::{Request, Response, ServerMsg};
use deck_daemon::{ForegroundQuery, ManualClock, Options};
use support::{Attach, Client, TestDaemon};

/// The recorded screens of Claude Code 2.1.335's TUI (DECK-59 sub-spec 12).
fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../deck-core/tests/fixtures/claude-usage")
        .join(name)
}

/// The `/usage` screen (u-04) with the week of all models used to `percent`, resetting
/// Dec 12 at 9:59am.
fn usage_screen(percent: u32) -> String {
    let screen = fs::read_to_string(fixture("u-04-usage.ansi")).unwrap();
    let screen = screen.replacen(" 1% used", &format!("{percent:>2}% used"), 1);
    assert!(screen.contains(&format!("{percent}% used")));
    screen.replace("10am", "9:59am")
}

/// What `agy usage --json` printed with `agy` 1.5.23 (6 Dec 2026), shortened: two groups, a
/// bucket half used, one not used, one used up and one disabled.
const AGY_USAGE: &str = r#"{"conversation_id":"","status":"SUCCESS","num_turns":0,"command":{"name":"usage","data":{"description":"Within each group, models share a weekly limit and a 5-hour limit.","groups":[{"name":"Gemini Models","description":"Models within this group: Gemini 4 Neon","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.5,"reset_time":"2026-12-13T07:18:33Z"},{"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":1,"reset_time":"2026-12-06T12:18:33Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","window":"weekly","remaining_fraction":0,"reset_time":"2026-12-06T23:07:49Z"},{"id":"3p-5h","window":"5h","disabled":true,"remaining_fraction":1}]}]}}}"#;

/// The limits of [`AGY_USAGE`], with the weekly Gemini one used to `gemini_weekly` percent.
fn agy_limits(gemini_weekly: f32) -> Vec<Meter> {
    let limit = |label: &str, percent: f32, resets_at_ms: u64| Meter {
        label: label.into(),
        percent,
        resets_at_ms: Some(resets_at_ms),
        reset_text: None,
    };
    vec![
        limit("7d Claude", 100.0, 1_796_598_469_000),
        limit("7d Gemini", gemini_weekly, 1_797_146_313_000),
        limit("5h Gemini", 0.0, 1_796_559_513_000),
    ]
}

/// Options whose foreground process cannot be read, so detection leaves the agent states to
/// the hook events of the test.
fn options() -> Options {
    Options {
        foreground_query: ForegroundQuery::new(|_| None),
        ..Options::default()
    }
}

/// The tests' config with the usage command on, as it is by default outside tests.
fn config() -> Config {
    let mut config = support::config();
    config.agent_sidebar.usage = true;
    config
}

fn meter(label: &str, percent: f32) -> Meter {
    Meter {
        label: label.into(),
        percent,
        resets_at_ms: None,
        reset_text: Some("Dec 12 at 9:59am".into()),
    }
}

/// The limits of `usage_screen(13)`.
fn subscription() -> Vec<Meter> {
    vec![meter("7d", 13.0), meter("7d Fable", 0.0)]
}

/// A home directory with a fake `claude` in `bin/`. The script appends how it was run to
/// `log`, waits while the file `hold` exists, runs the shell text of `mode` when there is one
/// (an exit, a command that never returns), then plays Claude Code's TUI from the recorded
/// screens: the prompt, the completion menu once it got the 6 bytes of `/usage`, and once it
/// got the `Enter`, the screen `out`; it logs `done` and ends. A test that needs a run in
/// flight holds it and lets it go itself: nothing depends on how fast the script is.
struct Fake {
    dir: tempfile::TempDir,
}

impl Fake {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("au")
            .tempdir_in("/tmp")
            .unwrap();
        let root = dir.path();
        fs::create_dir(root.join("bin")).unwrap();
        let fake = Self { dir };
        fake.install_claude();
        fake.prints(&usage_screen(13));
        fake
    }

    /// Writes the fake `claude` into `bin/`: the TUI's run, in a PTY.
    fn install_claude(&self) {
        let script = format!(
            r#"#!/bin/sh
dir='{root}'
fx='{fixtures}'
{{
  printf 'run\n'
  for a in "$@"; do printf 'arg=%s\n' "$a"; done
  printf 'cwd=%s\n' "$(pwd -P)"
  printf 'autoupdater=%s\n' "$DISABLE_AUTOUPDATER"
  printf 'term=%s\n' "$TERM"
  printf 'marker=%s\n' "$USAGE_MARKER"
  if [ -t 0 ]; then printf 'stdin=tty\n'; else printf 'stdin=other\n'; fi
  printf 'pid=%s\n' "$$"
}} >> "$dir/log"
stty -icanon -echo -icrnl min 1 time 0
while [ -f "$dir/hold" ]; do sleep 0.05; done
if [ -f "$dir/mode" ]; then . "$dir/mode"; fi
show() {{ printf '\033[H\033[2J'; cat "$1"; }}
show "$fx/u-02-ready.ansi"
dd bs=1 count=6 of=/dev/null 2>/dev/null
show "$fx/u-03-menu.ansi"
dd bs=1 count=1 of=/dev/null 2>/dev/null
show "$dir/out"
printf 'done\n' >> "$dir/log"
"#,
            root = self.root().display(),
            fixtures = fixture("").display()
        );
        let path = self.root().join("bin/claude");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Writes the fake `program` into `bin/`. Its files are `<prefix>log`, `<prefix>hold`,
    /// `<prefix>mode` and `<prefix>out`, and it logs the variable `var` as `<label>=`.
    fn install(&self, program: &str, prefix: &str, label: &str, var: &str) {
        let script = format!(
            r#"#!/bin/sh
dir='{root}'
{{
  printf 'run\n'
  for a in "$@"; do printf 'arg=%s\n' "$a"; done
  printf 'cwd=%s\n' "$(pwd -P)"
  printf '{label}=%s\n' "${var}"
  printf 'marker=%s\n' "$USAGE_MARKER"
  if read -r line; then printf 'stdin=open\n'; else printf 'stdin=eof\n'; fi
  printf 'pid=%s\n' "$$"
}} >> "$dir/{prefix}log"
while [ -f "$dir/{prefix}hold" ]; do sleep 0.05; done
if [ -f "$dir/{prefix}mode" ]; then . "$dir/{prefix}mode"; fi
cat "$dir/{prefix}out"
printf 'done\n' >> "$dir/{prefix}log"
"#,
            root = self.root().display()
        );
        let path = self.root().join("bin").join(program);
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A home with a fake `agy` beside the fake `claude`, with files of its own (`agy.log`,
    /// `agy.hold`, `agy.out`), so a test tells the two commands apart and holds each alone.
    fn with_agy() -> Self {
        let fake = Self::new();
        fake.install("agy", "agy.", "update", "AGY_CLI_DISABLE_AUTO_UPDATE");
        fake.agy_prints(AGY_USAGE);
        fake
    }

    /// What the next runs of the fake `agy` print.
    fn agy_prints(&self, text: &str) {
        fs::write(self.root().join("agy.out"), text).unwrap();
    }

    /// The runs of the fake `agy` that start from here on wait until [`Fake::agy_release`].
    fn agy_hold(&self) {
        fs::write(self.root().join("agy.hold"), "").unwrap();
    }

    fn agy_release(&self) {
        fs::remove_file(self.root().join("agy.hold")).unwrap();
    }

    fn agy_log(&self) -> String {
        fs::read_to_string(self.root().join("agy.log")).unwrap_or_default()
    }

    fn agy_runs(&self) -> usize {
        self.agy_log().lines().filter(|l| *l == "run").count()
    }

    fn agy_done(&self) -> usize {
        self.agy_log().lines().filter(|l| *l == "done").count()
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    /// What the next runs print.
    fn prints(&self, text: &str) {
        fs::write(self.root().join("out"), text).unwrap();
    }

    /// Shell text the next runs execute before they print.
    fn mode(&self, text: &str) {
        fs::write(self.root().join("mode"), text).unwrap();
    }

    /// The runs that start from here on wait until [`Fake::release`].
    fn hold(&self) {
        fs::write(self.root().join("hold"), "").unwrap();
    }

    fn release(&self) {
        fs::remove_file(self.root().join("hold")).unwrap();
    }

    fn log(&self) -> String {
        fs::read_to_string(self.root().join("log")).unwrap_or_default()
    }

    fn count(&self, line: &str) -> usize {
        self.log().lines().filter(|l| *l == line).count()
    }

    fn runs(&self) -> usize {
        self.count("run")
    }

    fn done(&self) -> usize {
        self.count("done")
    }

    /// The pid of the last run.
    fn pid(&self) -> Option<i32> {
        self.log()
            .lines()
            .rev()
            .find_map(|l| l.strip_prefix("pid=")?.parse().ok())
    }

    /// The environment of a session that finds the fake `claude` and has this home.
    fn env(&self) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
        let path = format!("{}:/usr/bin:/bin", self.root().join("bin").display());
        vec![
            ("PS1".into(), "$ ".into()),
            ("PATH".into(), path.into()),
            ("HOME".into(), self.root().into()),
            ("USAGE_MARKER".into(), "from-the-session".into()),
        ]
    }

    async fn attach(&self, daemon: &TestDaemon, session: &str) -> Client {
        Client::attach(
            &daemon.paths.socket,
            Attach {
                session: Some(session.into()),
                cwd: PathBuf::from("/tmp"),
                env: self.env(),
                ..Attach::default()
            },
        )
        .await
    }
}

/// Waits until `done` holds. The limit only ends a test that would never finish: nothing is
/// asserted about how fast the fake or the daemon is.
async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn event(
    client: &mut Client,
    terminal: TerminalId,
    kind: AgentKind,
    status: AgentStatus,
    session_id: &str,
) {
    let answer = client
        .request(Request::AgentEvent {
            terminal,
            kind,
            status: Some(status),
            session_id: Some(session_id.into()),
            prompt: None,
            raw: None,
            activity: Activity::Keep,
            at_ms: 0,
        })
        .await;
    assert_eq!(answer, Response::Ok);
}

/// The first hook event of a Claude Code session: `SessionStart`.
async fn start(client: &mut Client, terminal: TerminalId) {
    event(client, terminal, AgentKind::Claude, AgentStatus::Idle, "s1").await;
}

/// One turn of Claude Code: a prompt, then the `Stop` that answers it.
async fn turn(client: &mut Client, terminal: TerminalId) {
    event(
        client,
        terminal,
        AgentKind::Claude,
        AgentStatus::Working,
        "s1",
    )
    .await;
    event(client, terminal, AgentKind::Claude, AgentStatus::Idle, "s1").await;
}

/// A hook event of the Antigravity conversation `c1`.
async fn agy_event(client: &mut Client, terminal: TerminalId, status: AgentStatus) {
    event(client, terminal, AgentKind::Antigravity, status, "c1").await;
}

/// One turn of Antigravity: a model call, then the `Stop` that finds it fully idle.
async fn agy_turn(client: &mut Client, terminal: TerminalId) {
    agy_event(client, terminal, AgentStatus::Working).await;
    agy_event(client, terminal, AgentStatus::Idle).await;
}

/// The `AgentInfo` messages a client got for a terminal, in order.
fn infos(client: &Client, terminal: TerminalId) -> Vec<Option<AgentInfo>> {
    client
        .log
        .iter()
        .filter_map(|m| match m {
            ServerMsg::AgentInfo {
                terminal_id, info, ..
            } if *terminal_id == terminal => Some(info.as_deref().cloned()),
            _ => None,
        })
        .collect()
}

fn last_info(client: &Client, terminal: TerminalId) -> Option<AgentInfo> {
    infos(client, terminal).pop().flatten()
}

fn meters(client: &Client, terminal: TerminalId) -> Option<Vec<Meter>> {
    last_info(client, terminal).and_then(|info| info.meters)
}

/// Everything the daemon logs while the test runs. The capture is the process's global
/// subscriber: under nextest, which runs each test in a process of its own, it holds one
/// test's lines; under a runner that shares the process it holds every test's, so the tests
/// only ask for at least the lines they caused.
fn captured() -> &'static Arc<Mutex<String>> {
    static LOG: OnceLock<Arc<Mutex<String>>> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = Arc::new(Mutex::new(String::new()));
        let _ = tracing::subscriber::set_global_default(Capture(Arc::clone(&log)));
        log
    })
}

fn logged() -> String {
    captured().lock().unwrap().clone()
}

struct Capture(Arc<Mutex<String>>);

struct Fields<'a>(&'a mut String);

impl tracing::field::Visit for Fields<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, "{}={value:?} ", field.name());
    }
}

impl tracing::Subscriber for Capture {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        let mut line = String::new();
        event.record(&mut Fields(&mut line));
        if let Ok(mut log) = self.0.lock() {
            log.push_str(&line);
            log.push('\n');
        }
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

#[tokio::test(flavor = "multi_thread")]
async fn the_usage_command_runs_when_a_terminal_becomes_hooked_and_once_per_stop() {
    captured();
    let fake = Fake::new();
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut c = fake.attach(&daemon, "main").await;
    let t = c.terminal();

    // No hooked Claude Code terminal: nothing runs.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(fake.runs(), 0);

    // The terminal becomes hooked: one run of Claude Code's TUI in a hidden PTY, in deck's
    // own folder, with the session's environment.
    start(&mut c, t).await;
    until("the first run", || fake.done() == 1).await;
    let folder = daemon.paths.state_dir.join("claude-usage");
    let real = fs::canonicalize(&folder).unwrap();
    assert_eq!(
        fake.log().lines().collect::<Vec<_>>(),
        [
            "run",
            "arg=--strict-mcp-config",
            "arg=--settings",
            r#"arg={"disableAllHooks":true}"#,
            &format!("cwd={}", real.display()),
            "autoupdater=1",
            "term=xterm-256color",
            "marker=from-the-session",
            "stdin=tty",
            &format!("pid={}", fake.pid().unwrap()),
            "done",
        ]
    );
    let mode = fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700, "a private folder");
    c.wait(|c| meters(c, t) == Some(subscription())).await;

    // A prompt is no answer; the `Stop` that follows is one, each time.
    event(&mut c, t, AgentKind::Claude, AgentStatus::Working, "s1").await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(fake.runs(), 1);
    fake.prints(&usage_screen(14));
    event(&mut c, t, AgentKind::Claude, AgentStatus::Idle, "s1").await;
    until("the second run", || fake.done() == 2).await;
    c.wait(|c| meters(c, t) == Some(vec![meter("7d", 14.0), meter("7d Fable", 0.0)]))
        .await;
    turn(&mut c, t).await;
    until("the third run", || fake.done() == 3).await;
    // An idle agent that says it is idle again answered nothing.
    start(&mut c, t).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(fake.runs(), 3);

    // A new session id clears what the old session reported, and keeps the limits.
    let report = Request::AgentInfo {
        terminal: t,
        kind: AgentKind::Claude,
        session_id: None,
        update: Update {
            changes: vec![Change::Title(Some("the old session".into()))],
        },
    };
    assert_eq!(c.request(report).await, Response::Ok);
    c.wait(|c| last_info(c, t).is_some_and(|i| i.title.is_some()))
        .await;
    event(&mut c, t, AgentKind::Claude, AgentStatus::Idle, "s2").await;
    c.wait(|c| last_info(c, t).is_some_and(|i| i.title.is_none()))
        .await;
    assert_eq!(
        meters(&c, t),
        Some(vec![meter("7d", 14.0), meter("7d Fable", 0.0)])
    );

    // A screen with no limits (an API-key login), then the TUI gone: no answer, and the last
    // one is kept while it is young.
    fake.prints("You are currently using an API key\n");
    turn(&mut c, t).await;
    until("the failed run", || fake.done() == 4).await;
    until("its log line", || {
        logged().contains("usage claude: failed: ended early")
    })
    .await;
    c.recv(Duration::from_millis(400)).await;
    assert_eq!(
        meters(&c, t),
        Some(vec![meter("7d", 14.0), meter("7d Fable", 0.0)])
    );

    daemon.stop().await.unwrap();
    // A line per run with its outcome, and nothing of what the command printed.
    let log = logged();
    assert!(log.matches("usage claude: ok").count() >= 3, "{log}");
    assert!(log.matches("usage claude: failed").count() >= 1, "{log}");
    for output in ["Current week", "13%", "14%", "Dec 12", "Fable", "API key"] {
        assert!(!log.contains(output), "{output} in the log:\n{log}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn stops_during_a_slow_run_queue_one_run_and_none_waits_for_it() {
    let fake = Fake::new();
    // The first run stays in flight until the test lets it go.
    fake.hold();
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut c = fake.attach(&daemon, "main").await;
    let t = c.terminal();
    start(&mut c, t).await;
    until("the first run starts", || fake.runs() == 1).await;

    // Three answers while it runs: every event is answered (`turn` waits for each answer)
    // with the run still in flight, and none starts a second run beside it.
    for _ in 0..3 {
        turn(&mut c, t).await;
    }
    assert_eq!((fake.runs(), fake.done()), (1, 0));

    // One more run follows the first, not three.
    fake.release();
    until("the queued run", || fake.done() == 2).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!((fake.runs(), fake.done()), (2, 2));
    // And the queue is empty again: the next answer runs at once.
    turn(&mut c, t).await;
    until("the next run", || fake.done() == 3).await;
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_runs_while_usage_is_off_or_without_a_hooked_claude_terminal() {
    let fake = Fake::new();
    let off = |change: fn(&mut Config)| {
        let mut config = config();
        change(&mut config);
        config
    };
    // The last one is the seam of the tests of other things (`DECK_TEST_NO_USAGE`).
    let no_usage = Options {
        usage: false,
        ..options()
    };
    for (config, options) in [
        (off(|c| c.agent_sidebar.usage = false), options()),
        (off(|c| c.agent_sidebar.enabled = false), options()),
        (config(), no_usage),
    ] {
        let daemon = TestDaemon::start_with(config, options).await;
        let mut c = fake.attach(&daemon, "main").await;
        let t = c.terminal();
        start(&mut c, t).await;
        turn(&mut c, t).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(fake.runs(), 0);
        daemon.stop().await.unwrap();
    }

    // Another agent's hooked terminal and its answers run nothing of Claude Code's.
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut c = fake.attach(&daemon, "main").await;
    let t = c.terminal();
    for status in [AgentStatus::Idle, AgentStatus::Working, AgentStatus::Idle] {
        event(&mut c, t, AgentKind::OpenCode, status, "ses_1").await;
    }
    c.wait(|c| last_info(c, t).is_some()).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(fake.runs(), 0);
    // The same terminal with Claude Code in it: its info is new, so it runs.
    start(&mut c, t).await;
    until("the run of the new agent", || fake.done() == 1).await;
    c.wait(|c| meters(c, t) == Some(subscription())).await;
    daemon.stop().await.unwrap();
}

// The kill at the time limit is tested beside the runner (`server/usage.rs`), where the limit
// of the hung run can be short without bounding the healthy run before it.

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_run_clears_an_answer_that_is_thirty_minutes_old() {
    captured();
    let failures = || logged().matches("usage claude: failed").count();
    // The age of an answer is read on the daemon's clock, which the test moves.
    let clock = Arc::new(ManualClock::new());
    let fake = Fake::new();
    let daemon = TestDaemon::start_with(
        config(),
        Options {
            clock: clock.clone(),
            ..options()
        },
    )
    .await;
    let mut c = fake.attach(&daemon, "main").await;
    let t = c.terminal();
    start(&mut c, t).await;
    until("the first run", || fake.done() == 1).await;
    // The clients are told once per 250 ms of that clock.
    clock.advance(Duration::from_secs(1));
    c.wait(|c| meters(c, t) == Some(subscription())).await;

    // 29 minutes later the command fails: the answer is young enough to stay.
    fake.mode("exit 3");
    clock.advance(Duration::from_secs(29 * 60));
    turn(&mut c, t).await;
    until("the first failure", || failures() >= 1).await;
    clock.advance(Duration::from_secs(1));
    c.recv(Duration::from_millis(600)).await;
    assert_eq!(meters(&c, t), Some(subscription()));

    // Past 30 minutes it fails again: the limits go.
    clock.advance(Duration::from_secs(60));
    turn(&mut c, t).await;
    until("the second failure", || failures() >= 2).await;
    clock.advance(Duration::from_secs(1));
    c.wait(|c| last_info(c, t).is_some_and(|info| info.meters.is_none()))
        .await;
    assert!(logged().contains("usage claude: failed: ended early"));

    // The old answer is forgotten: a terminal that becomes hooked now does not get it.
    fake.mode("exec sleep 30");
    let mut other = fake.attach(&daemon, "other").await;
    let to = other.terminal();
    start(&mut other, to).await;
    clock.advance(Duration::from_secs(1));
    other.wait(|c| last_info(c, to).is_some()).await;
    other.recv(Duration::from_millis(400)).await;
    assert_eq!(meters(&other, to), None);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_the_daemon_kills_a_run_in_flight() {
    let fake = Fake::new();
    fake.mode("exec sleep 30");
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut c = fake.attach(&daemon, "main").await;
    let t = c.terminal();
    start(&mut c, t).await;
    until("the run starts", || fake.pid().is_some()).await;
    let pid = fake.pid().unwrap();
    assert!(support::sys::alive(pid));
    daemon.stop().await.unwrap();
    assert!(!support::sys::alive(pid), "the usage command outlived deck");
    assert_eq!(fake.done(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agy_usage_command_runs_once_per_stop_for_antigravity_terminals_only() {
    captured();
    let fake = Fake::with_agy();
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut a = fake.attach(&daemon, "main").await;
    let ta = a.terminal();

    // The terminal's Antigravity becomes hooked: one run of `agy usage --json`, as the
    // session would run `agy` in `~`, with the update turned off. Nothing of Claude Code runs.
    agy_event(&mut a, ta, AgentStatus::Idle).await;
    until("the first run", || fake.agy_done() == 1).await;
    let home = fs::canonicalize(fake.root()).unwrap();
    let pid = fake
        .agy_log()
        .lines()
        .find_map(|l| l.strip_prefix("pid=").map(str::to_string))
        .unwrap();
    assert_eq!(
        fake.agy_log().lines().collect::<Vec<_>>(),
        [
            "run",
            "arg=usage",
            "arg=--json",
            &format!("cwd={}", home.display()),
            "update=true",
            "marker=from-the-session",
            "stdin=eof",
            &format!("pid={pid}"),
            "done",
        ]
    );
    a.wait(|c| meters(c, ta) == Some(agy_limits(50.0))).await;
    assert_eq!(fake.runs(), 0, "Claude Code's command ran for Antigravity");

    // A model call is no answer, and neither is a `Stop` with background work left (the
    // agent keeps working); the `Stop` that finds it fully idle is one, each time.
    agy_event(&mut a, ta, AgentStatus::Working).await;
    agy_event(&mut a, ta, AgentStatus::Working).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(fake.agy_runs(), 1);
    fake.agy_prints(
        &AGY_USAGE.replace("\"remaining_fraction\":0.5", "\"remaining_fraction\":0.25"),
    );
    agy_event(&mut a, ta, AgentStatus::Idle).await;
    until("the second run", || fake.agy_done() == 2).await;
    a.wait(|c| meters(c, ta) == Some(agy_limits(75.0))).await;
    agy_turn(&mut a, ta).await;
    until("the third run", || fake.agy_done() == 3).await;
    // An idle agent that says it is idle again answered nothing.
    agy_event(&mut a, ta, AgentStatus::Idle).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(fake.agy_runs(), 3);

    // A Claude Code terminal gets Claude Code's limits and none of Antigravity's, and its
    // answers run only its own command; the Antigravity terminal keeps its own limits.
    let mut b = fake.attach(&daemon, "other").await;
    let tb = b.terminal();
    start(&mut b, tb).await;
    until("Claude Code's first run", || fake.done() == 1).await;
    b.wait(|c| meters(c, tb) == Some(subscription())).await;
    turn(&mut b, tb).await;
    until("Claude Code's second run", || fake.done() == 2).await;
    a.recv(Duration::from_millis(400)).await;
    b.recv(Duration::from_millis(400)).await;
    assert_eq!(meters(&a, ta), Some(agy_limits(75.0)));
    assert_eq!(meters(&b, tb), Some(subscription()));
    assert_eq!((fake.agy_runs(), fake.runs()), (3, 2));

    // An output that is no answer keeps the last one while it is young.
    fake.agy_prints(r#"{"status":"ERROR","response":"not signed in"}"#);
    agy_turn(&mut a, ta).await;
    until("the failed run", || fake.agy_done() == 4).await;
    until("its log line", || {
        logged().contains("usage antigravity: failed: nothing parsed")
    })
    .await;
    a.recv(Duration::from_millis(400)).await;
    assert_eq!(meters(&a, ta), Some(agy_limits(75.0)));

    daemon.stop().await.unwrap();
    // A line per run with its outcome, and nothing of what the command printed.
    let log = logged();
    assert!(log.matches("usage antigravity: ok").count() >= 3, "{log}");
    for output in [
        "remaining_fraction",
        "Gemini",
        "gemini-weekly",
        "2026-12-13",
        "signed in",
    ] {
        assert!(!log.contains(output), "{output} in the log:\n{log}");
    }
}

/// The session id of the agent state the client's view has for a terminal.
fn conversation(client: &Client, terminal: TerminalId) -> Option<String> {
    let view = client.view.as_ref()?;
    let mut terminals = view
        .projects
        .iter()
        .flat_map(|p| &p.panels)
        .flat_map(|p| &p.terminals);
    let agent = terminals.find(|t| t.id == terminal)?.agent.as_ref()?;
    agent.session_id.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_status_event_of_another_conversation_rekeys_the_terminal_and_clears_its_info() {
    let fake = Fake::with_agy();
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut a = fake.attach(&daemon, "main").await;
    let ta = a.terminal();
    agy_event(&mut a, ta, AgentStatus::Idle).await;
    a.wait(|c| meters(c, ta) == Some(agy_limits(50.0))).await;
    let report = |conversation: &str, title: &str| Request::AgentInfo {
        terminal: ta,
        kind: AgentKind::Antigravity,
        session_id: Some(conversation.into()),
        update: Update {
            changes: vec![Change::Title(Some(title.into()))],
        },
    };
    let never = |client: &Client, title: &str| {
        let seen = infos(client, ta);
        let mut seen = seen.iter().flatten();
        seen.all(|info| info.title.as_deref() != Some(title))
    };
    let titled = |title: &'static str| {
        move |c: &Client| last_info(c, ta).is_some_and(|i| i.title.as_deref() == Some(title))
    };

    // A report alone, with the id of a conversation the terminal has had no status event
    // of, is dropped; the terminal's own conversation's is taken. `deck agent-event` never
    // sends this: its status event goes first.
    assert_eq!(a.request(report("c2", "not mine")).await, Response::Ok);
    assert_eq!(a.request(report("c1", "mine")).await, Response::Ok);
    a.wait(titled("mine")).await;
    assert!(never(&a, "not mine"));
    assert_eq!(conversation(&a, ta).as_deref(), Some("c1"));

    // What the command does send for an event of another conversation in this terminal:
    // the status with that conversation's id, then the report. The status makes it the
    // terminal's conversation and clears what the first one reported, but the limits, which
    // are the account's.
    event(
        &mut a,
        ta,
        AgentKind::Antigravity,
        AgentStatus::Working,
        "c2",
    )
    .await;
    a.wait(|c| conversation(c, ta).as_deref() == Some("c2"))
        .await;
    a.wait(|c| last_info(c, ta).is_some_and(|i| i.title.is_none()))
        .await;
    assert_eq!(
        last_info(&a, ta),
        Some(AgentInfo {
            meters: Some(agy_limits(50.0)),
            ..AgentInfo::new(AgentKind::Antigravity)
        })
    );
    // So the report that follows is taken, and it is the first conversation's that is
    // dropped from now on.
    assert_eq!(a.request(report("c2", "the other")).await, Response::Ok);
    a.wait(titled("the other")).await;
    assert_eq!(a.request(report("c1", "stale")).await, Response::Ok);
    assert_eq!(a.request(report("c2", "newest")).await, Response::Ok);
    a.wait(titled("newest")).await;
    assert!(never(&a, "stale") && never(&a, "not mine"));
    assert_eq!(meters(&a, ta), Some(agy_limits(50.0)));
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agy_run_is_in_the_background_with_a_queue_of_its_own() {
    let fake = Fake::with_agy();
    // Both commands stay in flight until the test lets each go.
    fake.agy_hold();
    fake.hold();
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut a = fake.attach(&daemon, "main").await;
    let ta = a.terminal();
    let mut b = fake.attach(&daemon, "other").await;
    let tb = b.terminal();
    agy_event(&mut a, ta, AgentStatus::Idle).await;
    until("the run of agy starts", || fake.agy_runs() == 1).await;
    // Claude Code's run starts beside it: one in flight per agent, not one in all.
    start(&mut b, tb).await;
    until("the run of claude starts", || fake.runs() == 1).await;

    // Three answers while `agy` runs: every event is answered (`agy_turn` waits for each
    // answer) with the run still in flight, and none starts a second run beside it.
    for _ in 0..3 {
        agy_turn(&mut a, ta).await;
    }
    assert_eq!((fake.agy_runs(), fake.agy_done()), (1, 0));

    // One more run follows the first, not three, while Claude Code's is still held.
    fake.agy_release();
    until("the queued run of agy", || fake.agy_done() == 2).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!((fake.agy_runs(), fake.agy_done()), (2, 2));
    assert_eq!((fake.runs(), fake.done()), (1, 0));
    a.wait(|c| meters(c, ta) == Some(agy_limits(50.0))).await;
    // The answer of `agy` is not Claude Code's: its terminal still waits for its own.
    b.recv(Duration::from_millis(400)).await;
    assert_eq!(meters(&b, tb), None);
    fake.release();
    until("the run of claude ends", || fake.done() == 1).await;
    b.wait(|c| meters(c, tb) == Some(subscription())).await;
    a.recv(Duration::from_millis(400)).await;
    assert_eq!(meters(&a, ta), Some(agy_limits(50.0)));
    // The queue of `agy` is empty again: the next answer runs at once.
    agy_turn(&mut a, ta).await;
    until("the next run of agy", || fake.agy_done() == 3).await;
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn every_claude_terminal_of_every_session_gets_the_answer() {
    let fake = Fake::new();
    let daemon = TestDaemon::start_with(config(), options()).await;
    let mut a = fake.attach(&daemon, "main").await;
    let ta = a.terminal();
    start(&mut a, ta).await;
    until("the first run", || fake.done() == 1).await;
    a.wait(|c| meters(c, ta) == Some(subscription())).await;

    // A terminal of another session becomes hooked while its own run is held: it has the
    // last answer at once, before that run answers.
    fake.hold();
    let mut b = fake.attach(&daemon, "other").await;
    let tb = b.terminal();
    assert_ne!(ta, tb);
    start(&mut b, tb).await;
    b.wait(|c| meters(c, tb) == Some(subscription())).await;
    assert_eq!(fake.done(), 1, "the answer came from the run in flight");
    fake.release();
    until("the second run", || fake.done() == 2).await;

    // One answer serves both, whichever terminal asked.
    fake.prints(&usage_screen(42));
    turn(&mut a, ta).await;
    let next = Some(vec![meter("7d", 42.0), meter("7d Fable", 0.0)]);
    a.wait(|c| meters(c, ta) == next).await;
    b.wait(|c| meters(c, tb) == next).await;
    assert_eq!(fake.runs(), 3);
    daemon.stop().await.unwrap();
}
