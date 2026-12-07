//! A click on a Claude Code or Antigravity subagent (`Action::OpenSubagent`): the daemon
//! types into the agent and reads its screen (DECK-59 sub-spec 10). A fake agent replays the
//! recorded screens (`deck-core/tests/fixtures/open-subagent/`) and logs the keys it gets.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use deck_core::action::Action;
use deck_core::agent_info::{Change, Subagent, SubagentStatus, Update};
use deck_core::agents::{Activity, AgentKind, AgentStatus};
use deck_core::keys::KeySpec;
use deck_core::model::TerminalId;
use deck_core::protocol::{ClientMsg, Request, Response};
use deck_daemon::{ForegroundQuery, ManualClock, Options};
use support::{Attach, Client, TestDaemon};

/// A failing test's bound only: nothing here waits on a time it asserts.
const LIMIT: Duration = Duration::from_secs(20);

fn screen(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../deck-core/tests/fixtures/open-subagent")
        .join(format!("{name}.ansi"))
}

/// A fake agent: it shows `first`, then for each step reads that many bytes of input (into
/// the log) and shows the step's screen (none: the screen stays), then logs the rest. A step
/// of no bytes waits for a file `trigger` beside the log instead.
fn fake(dir: &Path, first: &str, steps: &[(usize, Option<&str>)]) -> (PathBuf, PathBuf) {
    let log = dir.join("keys.log");
    fs::write(&log, "").unwrap();
    let show = |name: &str| {
        format!(
            "printf '\\033[H\\033[2J'; cat '{}'\n",
            screen(name).display()
        )
    };
    let mut script =
        String::from("#!/bin/sh\nstty -icanon -echo -isig -icrnl -ixon min 1 time 0\n");
    script.push_str(&show(first));
    for (bytes, next) in steps {
        if *bytes == 0 {
            script.push_str(&format!(
                "while [ ! -f '{}' ]; do sleep 0.02; done\n",
                dir.join("trigger").display()
            ));
        }
        script.push_str(&format!(
            "dd bs=1 count={bytes} >> '{}' 2>/dev/null\n",
            log.display()
        ));
        if let Some(next) = next {
            script.push_str(&show(next));
        }
    }
    script.push_str(&format!("exec cat >> '{}'\n", log.display()));
    let path = dir.join("fake.sh");
    fs::write(&path, script).unwrap();
    (path, log)
}

fn keys_of(log: &Path) -> String {
    fs::read_to_string(log).unwrap_or_default()
}

fn subagent(title: &str, status: SubagentStatus) -> Subagent {
    Subagent {
        id: "sub1".into(),
        depth: 0,
        title: Some(title.into()),
        agent: Some("general-purpose".into()),
        model: None,
        effort: None,
        tokens: None,
        status,
        started_ms: 1,
        ended_ms: (status != SubagentStatus::Running).then_some(2),
        conversation: None,
    }
}

struct Setup {
    daemon: TestDaemon,
    c: Client,
    t: TerminalId,
    log: PathBuf,
    _dir: tempfile::TempDir,
}

/// A hooked Claude Code terminal whose info lists `sub`, running the fake agent.
async fn setup(
    clock: Option<Arc<ManualClock>>,
    sub: Subagent,
    first: &str,
    steps: &[(usize, Option<&str>)],
) -> Setup {
    let mut options = Options {
        foreground_query: ForegroundQuery::new(|_| None),
        ..Options::default()
    };
    if let Some(clock) = clock {
        options.clock = clock;
    }
    let daemon = TestDaemon::start_with(support::config(), options).await;
    let mut c = Client::attach(
        &daemon.paths.socket,
        Attach {
            cols: 230,
            rows: 60,
            ..Attach::default()
        },
    )
    .await;
    let t = c.terminal();
    event(&mut c, t, Activity::Keep).await;
    let report = Request::AgentInfo {
        terminal: t,
        kind: AgentKind::Claude,
        session_id: Some("s1".into()),
        update: Update {
            changes: vec![Change::Subagents(vec![sub])],
        },
    };
    assert_eq!(c.request(report).await, Response::Ok);
    let dir = tempfile::tempdir().unwrap();
    let (script, log) = fake(dir.path(), first, steps);
    c.type_line(&format!("sh '{}'", script.display())).await;
    wait_capture(&mut c, t, "Claude Code").await;
    Setup {
        daemon,
        c,
        t,
        log,
        _dir: dir,
    }
}

/// A hook event: `Idle` with no activity, `Working` with one.
async fn event(c: &mut Client, t: TerminalId, activity: Activity) {
    let status = if activity == Activity::Keep {
        AgentStatus::Idle
    } else {
        AgentStatus::Working
    };
    let r = c
        .request(Request::AgentEvent {
            terminal: t,
            kind: AgentKind::Claude,
            status: Some(status),
            session_id: Some("s1".into()),
            prompt: None,
            raw: None,
            activity,
            at_ms: 0,
        })
        .await;
    assert_eq!(r, Response::Ok);
}

/// Waits until the terminal's screen holds `text`.
async fn wait_capture(c: &mut Client, t: TerminalId, text: &str) {
    let deadline = Instant::now() + LIMIT;
    loop {
        let r = c
            .request(Request::Capture {
                terminal: t,
                lines: None,
                history: false,
                ansi: false,
            })
            .await;
        if let Response::Captured(cap) = r
            && cap.lines.iter().any(|l| l.contains(text))
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the screen never showed {text:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Waits until the log of keys is `want`.
async fn wait_keys(log: &Path, want: &str) {
    let deadline = Instant::now() + LIMIT;
    while keys_of(log) != want {
        assert!(
            Instant::now() < deadline,
            "keys {:?}, not {want:?}",
            keys_of(log)
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_notice(c: &mut Client, text: &str) {
    c.wait_within(LIMIT, |c| c.has_notice(text)).await;
}

fn open(t: TerminalId) -> Action {
    Action::OpenSubagent {
        terminal: t,
        id: "sub1".into(),
    }
}

const TASKS: &str = "/tasks";
const DOWN: &str = "\x1b[B";

#[tokio::test(flavor = "multi_thread")]
async fn a_click_types_tasks_and_opens_the_finished_subagent() {
    let mut s = setup(
        None,
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-09-idle-after",
        &[
            (6, Some("cc-04-tasks-typed")),
            (1, Some("cc-10-tasks-done")),
            (3, Some("cc-11-tasks-second-selected")),
            (1, Some("cc-15-done-transcript")),
        ],
    )
    .await;
    s.c.action(open(s.t)).await.unwrap();
    wait_keys(&s.log, &format!("{TASKS}\r{DOWN}\r")).await;
    // Done: no notice, and no key more.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(keys_of(&s.log), format!("{TASKS}\r{DOWN}\r"));
    assert!(s.c.notices().is_empty(), "{:?}", s.c.notices());
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_action_answers_before_the_driver_ends_and_a_timeout_closes_the_list() {
    let clock = Arc::new(ManualClock::new());
    let mut s = setup(
        Some(Arc::clone(&clock)),
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-09-idle-after",
        &[
            (6, Some("cc-04-tasks-typed")),
            (1, Some("cc-10-tasks-done")),
            // The `↓` shows nothing new: the step waits.
            (3, None),
            (1, Some("cc-07-after-esc")),
        ],
    )
    .await;
    // Answered while the driver runs: its keys go on after the answer.
    s.c.action(open(s.t)).await.unwrap();
    wait_keys(&s.log, &format!("{TASKS}\r{DOWN}")).await;
    assert!(s.c.notices().is_empty());
    // A second click while it runs is ignored.
    s.c.action(open(s.t)).await.unwrap();
    // The step's 2 s pass on the daemon's clock: the list it opened is closed with `Esc`,
    // then the notice.
    clock.advance(Duration::from_secs(3));
    wait_keys(&s.log, &format!("{TASKS}\r{DOWN}\x1b")).await;
    wait_notice(&mut s.c, "couldn't open the subagent in Claude Code").await;
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_sends_nothing() {
    let mut s = setup(
        None,
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-02-draft",
        &[],
    )
    .await;
    s.c.action(open(s.t)).await.unwrap();
    wait_notice(
        &mut s.c,
        "type nothing in Claude Code's prompt, then click again",
    )
    .await;
    assert_eq!(keys_of(&s.log), "");
    s.daemon.stop().await.unwrap();
}

/// A driver stopped by `stop` while it waits after typing `/tasks`: nothing more is typed
/// and no notice comes.
async fn stopped_by(stop: impl AsyncFnOnce(&mut Setup), extra: &str) {
    let clock = Arc::new(ManualClock::new());
    let mut s = setup(
        Some(clock),
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-09-idle-after",
        &[(6, None), (extra.len(), Some("cc-04-tasks-typed"))],
    )
    .await;
    s.c.action(open(s.t)).await.unwrap();
    wait_keys(&s.log, TASKS).await;
    stop(&mut s).await;
    wait_keys(&s.log, &format!("{TASKS}{extra}")).await;
    wait_capture(&mut s.c, s.t, "/tasks ").await;
    // Lower bound only: the driver would have sent `Enter` by now.
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(keys_of(&s.log), format!("{TASKS}{extra}"));
    assert!(s.c.notices().is_empty(), "{:?}", s.c.notices());
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_key_or_send_keys_stops_the_driver() {
    stopped_by(
        async |s: &mut Setup| {
            s.c.send(&ClientMsg::Input {
                terminal: s.t,
                bytes: b"x".to_vec(),
            })
            .await;
        },
        "x",
    )
    .await;
    stopped_by(
        async |s: &mut Setup| {
            let mut control = Client::control(&s.daemon.paths.socket).await;
            let keys = vec![KeySpec::parse("y").unwrap()];
            let r = control
                .request(Request::SendKeys {
                    terminal: s.t,
                    keys,
                })
                .await;
            assert_eq!(r, Response::Ok);
        },
        "y",
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn past_the_10_s_no_key_but_a_closing_one_is_sent() {
    // The menu shows only once the driver's 10 s are over on the daemon's clock: no `Enter`
    // on it, the notice instead.
    let clock = Arc::new(ManualClock::new());
    let mut s = setup(
        Some(Arc::clone(&clock)),
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-09-idle-after",
        &[(6, None), (0, Some("cc-04-tasks-typed"))],
    )
    .await;
    s.c.action(open(s.t)).await.unwrap();
    wait_keys(&s.log, TASKS).await;
    clock.advance(Duration::from_secs(11));
    fs::write(s.log.with_file_name("trigger"), "").unwrap();
    wait_capture(&mut s.c, s.t, "/tasks ").await;
    wait_notice(&mut s.c, "couldn't open the subagent in Claude Code").await;
    assert_eq!(keys_of(&s.log), TASKS);
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_wheel_over_a_program_without_mouse_mode_stops_it() {
    // The fake never shows the menu: the driver waits after `/tasks`. A wheel scroll (the
    // client's `Scroll`, as for a program with no mouse mode) stops it, so the step's 2 s
    // passing on the daemon's clock brings no notice.
    let clock = Arc::new(ManualClock::new());
    let mut s = setup(
        Some(Arc::clone(&clock)),
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-09-idle-after",
        &[(6, None)],
    )
    .await;
    s.c.action(open(s.t)).await.unwrap();
    wait_keys(&s.log, TASKS).await;
    s.c.send(&ClientMsg::Scroll {
        terminal: s.t,
        to: deck_core::protocol::ScrollTo::Lines(-3),
    })
    .await;
    // Handled in order: once this answers, the scroll was.
    wait_capture(&mut s.c, s.t, "Claude Code").await;
    clock.advance(Duration::from_secs(3));
    // Lower bound only: a driver still running would have stopped with its notice by now.
    tokio::time::sleep(Duration::from_millis(400)).await;
    s.c.recv(Duration::from_millis(50)).await;
    assert!(s.c.notices().is_empty(), "{:?}", s.c.notices());
    assert_eq!(keys_of(&s.log), TASKS);
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mouse_motion_report_does_not_stop_it() {
    let motion = "\x1b[<35;3;3M";
    let mut s = setup(
        None,
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-09-idle-after",
        &[
            (6, None),
            (motion.len(), Some("cc-04-tasks-typed")),
            (1, Some("cc-10-tasks-done")),
        ],
    )
    .await;
    s.c.action(open(s.t)).await.unwrap();
    wait_keys(&s.log, TASKS).await;
    s.c.send(&ClientMsg::Input {
        terminal: s.t,
        bytes: motion.as_bytes().to_vec(),
    })
    .await;
    // It goes on: `Enter` on the menu, then `↓` in the list.
    wait_keys(&s.log, &format!("{TASKS}{motion}\r{DOWN}")).await;
    s.daemon.stop().await.unwrap();
}

/// The terminal's activity line, from the session tree.
async fn activity(daemon: &TestDaemon, t: TerminalId) -> Option<String> {
    let mut control = Client::control(&daemon.paths.socket).await;
    let Response::Tree(views) = control.request(Request::Tree { session: None }).await else {
        panic!("no tree");
    };
    views
        .iter()
        .flat_map(|v| &v.projects)
        .flat_map(|p| &p.panels)
        .flat_map(|p| &p.terminals)
        .find(|v| v.id == t)
        .and_then(|v| v.agent.as_ref())
        .and_then(|a| a.activity.clone())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_typed_command_is_never_the_activity_line_during_and_5_s_after() {
    let clock = Arc::new(ManualClock::new());
    let mut s = setup(
        Some(Arc::clone(&clock)),
        subagent("Probe alpha task", SubagentStatus::Done),
        "cc-09-idle-after",
        &[(6, None)],
    )
    .await;
    s.c.action(open(s.t)).await.unwrap();
    wait_keys(&s.log, TASKS).await;
    let set = |text: &str| Activity::Set(text.into());
    // While it runs: `/tasks` is ignored, another line is not.
    event(&mut s.c, s.t, set("Reading src/main.rs")).await;
    event(&mut s.c, s.t, set(TASKS)).await;
    assert_eq!(
        activity(&s.daemon, s.t).await.as_deref(),
        Some("Reading src/main.rs")
    );
    // It ends (the user typed); 4 s after, still ignored; past 5 s, a line like any other.
    s.c.send(&ClientMsg::Input {
        terminal: s.t,
        bytes: b"z".to_vec(),
    })
    .await;
    // The input path records the driver's end before it writes the key: once the fake has
    // the key, the end is recorded at the clock's time.
    wait_keys(&s.log, &format!("{TASKS}z")).await;
    clock.advance(Duration::from_secs(4));
    event(&mut s.c, s.t, set(TASKS)).await;
    assert_eq!(
        activity(&s.daemon, s.t).await.as_deref(),
        Some("Reading src/main.rs")
    );
    clock.advance(Duration::from_secs(2));
    event(&mut s.c, s.t, set(TASKS)).await;
    assert_eq!(activity(&s.daemon, s.t).await.as_deref(), Some(TASKS));
    s.daemon.stop().await.unwrap();
}
