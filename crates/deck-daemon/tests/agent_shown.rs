//! DECK-59 sub-spec 11 in the daemon: the subagent a Claude Code or Antigravity terminal
//! shows, read from its screen; going back to the main conversation by keys; the dragged
//! width of the agent columns. A fake agent replays the recorded screens
//! (`deck-core/tests/fixtures/open-subagent/`) and logs the keys it gets.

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
use deck_core::agent_info::{
    AgentInfo, Change, ConversationStep, Subagent, SubagentStatus, Update,
};
use deck_core::agents::{Activity, AgentKind, AgentStatus};
use deck_core::model::TerminalId;
use deck_core::protocol::{ClientMsg, Request, Response, ServerMsg};
use deck_daemon::{ForegroundQuery, ManualClock, Options};
use support::{Attach, Client, TestDaemon};

/// A failing test's bound only: nothing here waits on a time it asserts.
const LIMIT: Duration = Duration::from_secs(20);
/// The conversation the recorded detail view shows (the alpha probe's).
const ALPHA_ID: &str = "b1a96729-6f44-4cbc-9864-512d93c434a7";
const DOWN: &str = "\x1b[B";
const UP: &str = "\x1b[A";

/// A recorded screen, or a file of the test's own (an absolute path).
fn screen(name: &str) -> PathBuf {
    if name.starts_with('/') {
        return PathBuf::from(name);
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../deck-core/tests/fixtures/open-subagent")
        .join(format!("{name}.ansi"))
}

/// A fake agent: it shows `first`, then for each step reads that many bytes of input (into
/// the log) and shows the step's screen, then logs the rest.
fn fake(dir: &Path, first: &str, steps: &[(usize, &str)]) -> (PathBuf, PathBuf) {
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
        script.push_str(&format!(
            "dd bs=1 count={bytes} >> '{}' 2>/dev/null\n",
            log.display()
        ));
        script.push_str(&show(next));
    }
    script.push_str(&format!("exec cat >> '{}'\n", log.display()));
    let path = dir.join("fake.sh");
    fs::write(&path, script).unwrap();
    (path, log)
}

fn keys_of(log: &Path) -> String {
    fs::read_to_string(log).unwrap_or_default()
}

fn subagent(title: &str) -> Subagent {
    Subagent {
        id: "sub1".into(),
        depth: 0,
        title: Some(title.into()),
        agent: Some("general-purpose".into()),
        model: None,
        effort: None,
        tokens: None,
        status: SubagentStatus::Running,
        started_ms: 1,
        ended_ms: None,
        conversation: None,
    }
}

struct Setup {
    daemon: TestDaemon,
    c: Client,
    t: TerminalId,
    log: PathBuf,
    dir: tempfile::TempDir,
}

/// A hooked `kind` terminal whose info lists one running subagent titled `title` (bound to
/// [`ALPHA_ID`] for Antigravity), running the fake agent; `ready` is text of its first screen.
async fn setup(
    kind: AgentKind,
    clock: Option<Arc<ManualClock>>,
    title: &str,
    (first, ready): (&str, &str),
    steps: &[(usize, &str)],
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
    let r = c
        .request(Request::AgentEvent {
            terminal: t,
            kind,
            status: Some(AgentStatus::Idle),
            session_id: Some("s1".into()),
            prompt: None,
            raw: None,
            activity: Activity::Keep,
            at_ms: 0,
        })
        .await;
    assert_eq!(r, Response::Ok);
    let mut changes = vec![Change::Subagents(vec![subagent(title)])];
    if kind == AgentKind::Antigravity {
        changes.push(Change::Conversation {
            conversation: ALPHA_ID.into(),
            step: ConversationStep::Started { started_ms: 0 },
        });
    }
    let report = Request::AgentInfo {
        terminal: t,
        kind,
        session_id: Some("s1".into()),
        update: Update { changes },
    };
    assert_eq!(c.request(report).await, Response::Ok);
    let dir = tempfile::tempdir().unwrap();
    let (script, log) = fake(dir.path(), first, steps);
    c.type_line(&format!("sh '{}'", script.display())).await;
    wait_capture(&mut c, t, ready).await;
    Setup {
        daemon,
        c,
        t,
        log,
        dir,
    }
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

/// The last info the client got for `t`.
fn last_info(c: &Client, t: TerminalId) -> Option<AgentInfo> {
    c.log.iter().rev().find_map(|m| match m {
        ServerMsg::AgentInfo {
            terminal_id, info, ..
        } if *terminal_id == t => Some(info.as_deref().cloned()),
        _ => None,
    })?
}

fn shown_of(c: &Client, t: TerminalId) -> Option<String> {
    last_info(c, t).and_then(|i| i.shown)
}

async fn wait_shown(c: &mut Client, t: TerminalId, want: Option<&str>) {
    c.wait_within(LIMIT, |c| shown_of(c, t).as_deref() == want)
        .await;
}

fn back(t: TerminalId) -> Action {
    Action::ShowMainAgent { terminal: t }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_dragged_width_is_saved_and_read_back_after_a_restart() {
    let options = || Options {
        foreground_query: ForegroundQuery::new(|_| None),
        ..Options::default()
    };
    let daemon = TestDaemon::start_on_with(TestDaemon::new_home(), options()).await;
    let attach = || Attach {
        cols: 230,
        rows: 60,
        ..Attach::default()
    };
    let mut c = Client::attach(&daemon.paths.socket, attach()).await;
    let t = c.terminal();
    let r = c
        .request(Request::AgentEvent {
            terminal: t,
            kind: AgentKind::Claude,
            status: Some(AgentStatus::Idle),
            session_id: Some("s1".into()),
            prompt: None,
            raw: None,
            activity: Activity::Keep,
            at_ms: 0,
        })
        .await;
    assert_eq!(r, Response::Ok);
    c.action(Action::SetAgentSidebarWidth {
        terminal: t,
        width: 52,
    })
    .await
    .unwrap();
    let width = |c: &Client| c.view.as_ref().and_then(|v| v.agent_sidebar_width);
    c.wait_within(LIMIT, |c| width(c) == Some(52)).await;
    drop(c);
    let home = daemon.stop_keep().await;
    let daemon = TestDaemon::start_on_with(home, options()).await;
    let mut c = Client::attach(&daemon.paths.socket, attach()).await;
    c.wait_within(LIMIT, |c| width(c) == Some(52)).await;
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_shown_subagent_is_read_from_the_screen_at_most_every_500_ms() {
    let clock = Arc::new(ManualClock::new());
    let mut s = setup(
        AgentKind::Claude,
        Some(Arc::clone(&clock)),
        "Probe alpha task",
        ("cc-12-transcript-prompt", "Probe alpha task ─"),
        &[(1, "cc-14-back-main")],
    )
    .await;
    // The read held by the throttle is done once the daemon's clock allows.
    clock.advance(Duration::from_millis(500));
    wait_shown(&mut s.c, s.t, Some("sub1")).await;
    // The main conversation again: within the 500 ms, nothing is read.
    s.c.send(&ClientMsg::Input {
        terminal: s.t,
        bytes: b"x".to_vec(),
    })
    .await;
    wait_capture(&mut s.c, s.t, "⏺ main").await;
    // Lower bound only: a read the throttle let through would have cleared it by now.
    tokio::time::sleep(Duration::from_millis(300)).await;
    s.c.recv(Duration::from_millis(50)).await;
    assert_eq!(shown_of(&s.c, s.t).as_deref(), Some("sub1"));
    // Past it: the held read clears it.
    clock.advance(Duration::from_millis(500));
    wait_shown(&mut s.c, s.t, None).await;
    s.daemon.stop().await.unwrap();
}

/// Back to main in Claude Code from `first`, through `steps`: the keys sent.
async fn claude_back(first: &str, steps: &[(usize, &str)], want: &str) {
    let mut s = setup(
        AgentKind::Claude,
        None,
        "Probe alpha task",
        (first, "Probe alpha task ─"),
        steps,
    )
    .await;
    wait_shown(&mut s.c, s.t, Some("sub1")).await;
    s.c.action(back(s.t)).await.unwrap();
    wait_keys(&s.log, want).await;
    // Done in the main conversation: no notice, and the shown subagent goes.
    wait_shown(&mut s.c, s.t, None).await;
    assert!(s.c.notices().is_empty(), "{:?}", s.c.notices());
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_code_goes_back_to_main_with_enter_on_main_only() {
    // The prompt focused: `↓` to a footer item, `↓` to `main`, `⏎` on `main`.
    claude_back(
        "cc-12-transcript-prompt",
        &[
            (3, "cc-18-footer-item-focused"),
            (3, "cc-19-panel-from-transcript"),
            (1, "cc-14-back-main"),
        ],
        &format!("{DOWN}{DOWN}\r"),
    )
    .await;
    // No footer item: `↓` reaches `main`.
    claude_back(
        "cc-15-done-transcript",
        &[(3, "cc-19-panel-from-transcript"), (1, "cc-14-back-main")],
        &format!("{DOWN}\r"),
    )
    .await;
    // The subagent's row selected: `↑` to `main`.
    claude_back(
        "cc-17-running-transcript",
        &[(3, "cc-19-panel-from-transcript"), (1, "cc-14-back-main")],
        &format!("{UP}\r"),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_in_the_transcript_views_prompt_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let draft = dir.path().join("draft.ansi");
    let text = fs::read_to_string(screen("cc-12-transcript-prompt")).unwrap();
    let text = text.replacen(
        "\x1b[0;7mM\x1b[0;2message @general-purpose…",
        "draft\x1b[0;7m ",
        1,
    );
    fs::write(&draft, text).unwrap();
    let mut s = setup(
        AgentKind::Claude,
        None,
        "Probe alpha task",
        (draft.to_str().unwrap(), "Probe alpha task ─"),
        &[],
    )
    .await;
    wait_shown(&mut s.c, s.t, Some("sub1")).await;
    s.c.action(back(s.t)).await.unwrap();
    s.c.wait_within(LIMIT, |c| {
        c.has_notice("type nothing in Claude Code's prompt, then click again")
    })
    .await;
    assert_eq!(keys_of(&s.log), "");
    drop(s.dir);
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn antigravity_goes_back_with_one_esc_per_recognised_view() {
    let mut s = setup(
        AgentKind::Antigravity,
        None,
        "Probe alpha",
        ("ag-08-detail", "esc back"),
        &[(1, "ag-08b-after-one-esc"), (1, "ag-08c-after-two-esc")],
    )
    .await;
    // Its detail view, whose `ID:` is the bound conversation: shown.
    wait_shown(&mut s.c, s.t, Some("sub1")).await;
    s.c.action(back(s.t)).await.unwrap();
    wait_keys(&s.log, "\x1b\x1b").await;
    wait_shown(&mut s.c, s.t, None).await;
    assert!(s.c.notices().is_empty(), "{:?}", s.c.notices());
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn antigravity_sends_no_esc_on_a_screen_it_does_not_recognise() {
    let dir = tempfile::tempdir().unwrap();
    let unknown = dir.path().join("unknown.ansi");
    fs::write(&unknown, "something else entirely\n").unwrap();
    let clock = Arc::new(ManualClock::new());
    let mut s = setup(
        AgentKind::Antigravity,
        Some(Arc::clone(&clock)),
        "Probe alpha",
        ("ag-08-detail", "esc back"),
        &[(1, unknown.to_str().unwrap())],
    )
    .await;
    // The detail view is read once the throttle allows: shown.
    clock.advance(Duration::from_millis(500));
    wait_shown(&mut s.c, s.t, Some("sub1")).await;
    // The screen changes to one deck does not know; the daemon's clock holds the next read,
    // so the subagent still counts as shown when the back row is clicked.
    s.c.send(&ClientMsg::Input {
        terminal: s.t,
        bytes: b"z".to_vec(),
    })
    .await;
    wait_capture(&mut s.c, s.t, "something else entirely").await;
    s.c.action(back(s.t)).await.unwrap();
    s.c.wait_within(LIMIT, |c| {
        c.has_notice("couldn't go back to the main conversation in Antigravity")
    })
    .await;
    assert_eq!(keys_of(&s.log), "z", "no `Esc`");
    s.daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn no_screen_is_read_where_the_column_does_not_fit() {
    let mut s = setup(
        AgentKind::Claude,
        None,
        "Probe alpha task",
        ("cc-14-back-main", "⏺ main"),
        &[(1, "cc-12-transcript-prompt")],
    )
    .await;
    // Too narrow for a column (a terminal keeps 80 columns beside it).
    s.c.send(&ClientMsg::Viewport {
        cols: 100,
        rows: 60,
        cell: None,
    })
    .await;
    s.c.wait_within(LIMIT, |c| {
        c.view.as_ref().and_then(|v| v.layout_viewport) == Some((100, 60))
    })
    .await;
    s.c.send(&ClientMsg::Input {
        terminal: s.t,
        bytes: b"x".to_vec(),
    })
    .await;
    wait_capture(&mut s.c, s.t, "Probe alpha task ─").await;
    // Lower bound only: past the throttle, a read would have found the transcript view.
    tokio::time::sleep(Duration::from_millis(800)).await;
    s.c.recv(Duration::from_millis(50)).await;
    assert_eq!(shown_of(&s.c, s.t), None);
    s.daemon.stop().await.unwrap();
}
