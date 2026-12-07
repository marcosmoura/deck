//! What the agents report about their sessions: the store, the per-terminal limit on how
//! often the clients are told, the clear when the agent leaves, the branch read, the column's
//! toggle, and that none of it is saved or logged.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use deck_core::action::{Action, ActionError};
use deck_core::agent_info::{
    AgentInfo, AntigravityTurn, Change, Context, Meter, Part, Update,
    antigravity_root_conversation, reduce_antigravity_hook, reduce_antigravity_subagent,
};
use deck_core::agents::{Activity, AgentKind, AgentSource, AgentStatus, map_antigravity_event};
use deck_core::model::{TerminalId, TerminalView};
use deck_core::protocol::{Request, Response, ServerMsg};
use deck_daemon::{ForegroundQuery, ManualClock, Options};
use support::{Attach, Client, TestDaemon};

/// Options whose foreground process cannot be read, so detection leaves the agent states to
/// the hook events of the test.
fn options() -> Options {
    Options {
        foreground_query: ForegroundQuery::new(|_| None),
        ..Options::default()
    }
}

fn workdir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("ai")
        .tempdir_in("/tmp")
        .unwrap()
}

async fn attach_in(daemon: &TestDaemon, dir: &Path) -> Client {
    Client::attach(
        &daemon.paths.socket,
        Attach {
            cwd: dir.to_path_buf(),
            ..Attach::default()
        },
    )
    .await
}

async fn event(
    client: &mut Client,
    terminal: TerminalId,
    status: Option<AgentStatus>,
    session_id: Option<&str>,
) -> Response {
    client
        .request(Request::AgentEvent {
            terminal,
            kind: AgentKind::Claude,
            status,
            session_id: session_id.map(Into::into),
            prompt: None,
            raw: None,
            activity: Activity::Keep,
            at_ms: 0,
        })
        .await
}

async fn report(
    client: &mut Client,
    terminal: TerminalId,
    kind: AgentKind,
    changes: Vec<Change>,
) -> Response {
    client
        .request(Request::AgentInfo {
            terminal,
            kind,
            session_id: None,
            update: Update { changes },
        })
        .await
}

fn title(text: &str) -> Vec<Change> {
    vec![Change::Title(Some(text.into()))]
}

/// The `AgentInfo` messages a client got for a terminal, in order.
fn infos(client: &Client, terminal: TerminalId) -> Vec<(Option<AgentInfo>, Option<String>)> {
    client
        .log
        .iter()
        .filter_map(|m| match m {
            ServerMsg::AgentInfo {
                terminal_id,
                info,
                branch,
            } if *terminal_id == terminal => Some((info.as_deref().cloned(), branch.clone())),
            _ => None,
        })
        .collect()
}

fn last_info(client: &Client, terminal: TerminalId) -> Option<AgentInfo> {
    infos(client, terminal).pop().and_then(|(info, _)| info)
}

fn last_title(client: &Client, terminal: TerminalId) -> Option<String> {
    last_info(client, terminal).and_then(|i| i.title)
}

fn last_branch(client: &Client, terminal: TerminalId) -> Option<String> {
    infos(client, terminal).pop().and_then(|(_, branch)| branch)
}

fn terminal_view(client: &Client, terminal: TerminalId) -> TerminalView {
    client
        .view
        .as_ref()
        .unwrap()
        .projects
        .iter()
        .flat_map(|p| &p.panels)
        .flat_map(|p| &p.terminals)
        .find(|t| t.id == terminal)
        .unwrap()
        .clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_report_reaches_the_attached_clients_and_is_cleared_when_the_agent_leaves() {
    let dir = workdir();
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();

    // No agent: refused, and nothing is stored or sent.
    assert_eq!(
        report(&mut c, t, AgentKind::Claude, title("too early")).await,
        Response::Error(format!("no claude agent in terminal {t}"))
    );
    assert_eq!(
        report(
            &mut c,
            TerminalId(9999),
            AgentKind::Claude,
            title("nowhere")
        )
        .await,
        Response::Error("no terminal 9999".into())
    );
    assert!(infos(&c, t).is_empty());
    assert!(!terminal_view(&c, t).hooked);

    // The first hook event: the terminal is hooked, and its info waits for the agent.
    assert_eq!(
        event(&mut c, t, Some(AgentStatus::Idle), Some("s1")).await,
        Response::Ok
    );
    c.wait(|c| terminal_view(c, t).hooked).await;
    c.wait(|c| last_info(c, t).is_some()).await;
    assert_eq!(
        last_info(&c, t),
        Some(AgentInfo::new(AgentKind::Claude)),
        "an empty info with its pending parts"
    );

    // An agent of another kind is refused too.
    assert_eq!(
        report(&mut c, t, AgentKind::OpenCode, title("not mine")).await,
        Response::Error(format!("no opencode agent in terminal {t}"))
    );

    // A second client of the session hears the report too.
    let mut other = Client::attach(
        &daemon.paths.socket,
        Attach {
            session: Some("main".into()),
            create: false,
            ..Attach::default()
        },
    )
    .await;
    let meters = Change::Meters(Some(vec![Meter {
        label: "7d".into(),
        percent: 9.0,
        resets_at_ms: None,
        reset_text: None,
    }]));
    let changes = vec![
        Change::Title(Some("Fix the login redirect".into())),
        Change::Context(Some(Context {
            used: 84_000,
            window: 0,
        })),
        meters,
    ];
    assert_eq!(
        report(&mut c, t, AgentKind::Claude, changes).await,
        Response::Ok
    );
    for client in [&mut c, &mut other] {
        client
            .wait(|c| last_title(c, t).as_deref() == Some("Fix the login redirect"))
            .await;
        let info = last_info(client, t).unwrap();
        assert_eq!(info.context.map(|c| c.used), Some(84_000));
        assert_eq!(info.pending, [Part::Provider]);
        // An agent's report never sets the usage limits.
        assert_eq!(info.meters, None);
    }

    // A client that attaches later gets the current info after its first view.
    let late = Client::attach(
        &daemon.paths.socket,
        Attach {
            session: Some("main".into()),
            create: false,
            ..Attach::default()
        },
    )
    .await;
    let mut late = late;
    late.wait(|c| last_title(c, t).is_some()).await;
    let view_at = late
        .log
        .iter()
        .position(|m| matches!(m, ServerMsg::SessionView(_)))
        .unwrap();
    let info_at = late
        .log
        .iter()
        .position(|m| matches!(m, ServerMsg::AgentInfo { .. }))
        .unwrap();
    assert!(view_at < info_at, "the info follows the first view");

    // A new session id clears what the old session reported.
    event(&mut c, t, Some(AgentStatus::Working), Some("s2")).await;
    c.wait(|c| last_info(c, t) == Some(AgentInfo::new(AgentKind::Claude)))
        .await;

    // The agent leaves: the info is cleared, and the terminal is not hooked any more.
    report(&mut c, t, AgentKind::Claude, title("the next one")).await;
    c.wait(|c| last_title(c, t).is_some()).await;
    event(&mut c, t, Some(AgentStatus::None), None).await;
    c.wait(|c| infos(c, t).last() == Some(&(None, None))).await;
    c.wait(|c| !terminal_view(c, t).hooked).await;
    assert_eq!(
        report(&mut c, t, AgentKind::Claude, title("too late")).await,
        Response::Error(format!("no claude agent in terminal {t}"))
    );
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_report_makes_a_terminal_with_a_process_only_agent_hooked() {
    // An `opencode` that was resumed and waits: found by its process, and no status event
    // yet. Its plugin's snapshot is the first thing deck hears of it.
    let dir = workdir();
    let daemon = TestDaemon::start_with(
        support::config(),
        Options {
            agent_poll: Duration::from_millis(20),
            foreground_query: ForegroundQuery::new(|_| Some(vec!["opencode".to_string()])),
            ..Options::default()
        },
    )
    .await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();
    c.wait(|c| {
        terminal_view(c, t)
            .agent
            .is_some_and(|a| a.kind == AgentKind::OpenCode && a.source == AgentSource::Process)
    })
    .await;
    assert!(!terminal_view(&c, t).hooked);
    assert!(infos(&c, t).iter().all(|(info, _)| info.is_none()));

    // A report for another agent kind is refused, and leaves the terminal as it was.
    assert_eq!(
        report(&mut c, t, AgentKind::Claude, title("not mine")).await,
        Response::Error(format!("no claude agent in terminal {t}"))
    );
    c.recv(Duration::from_millis(300)).await;
    assert!(!terminal_view(&c, t).hooked);
    assert!(infos(&c, t).iter().all(|(info, _)| info.is_none()));

    // The snapshot's report, with its root session's id: accepted, since the terminal has
    // no session id yet. The view says `hooked`, and the info arrives.
    let snapshot = Request::AgentInfo {
        terminal: t,
        kind: AgentKind::OpenCode,
        session_id: Some("ses_root".into()),
        update: Update {
            changes: vec![
                Change::Title(Some("Redesign the TUI".into())),
                Change::Context(None),
                Change::Subagents(Vec::new()),
            ],
        },
    };
    assert_eq!(c.request(snapshot).await, Response::Ok);
    c.wait(|c| terminal_view(c, t).hooked).await;
    c.wait(|c| last_title(c, t).as_deref() == Some("Redesign the TUI"))
        .await;
    // Still the process state: a report changes no status and sets no session id.
    let agent = terminal_view(&c, t).agent.unwrap();
    assert_eq!(agent.source, AgentSource::Process);
    assert_eq!(agent.session_id, None);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_burst_of_twenty_reports_arrives_as_two_messages_with_the_last_state() {
    // A clock that never moves makes the limit exact: one message at once, one trailing.
    let clock = Arc::new(ManualClock::new());
    let dir = workdir();
    let daemon = TestDaemon::start_with(
        support::config(),
        Options {
            clock: clock.clone(),
            ..options()
        },
    )
    .await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();
    event(&mut c, t, Some(AgentStatus::Working), Some("s1")).await;
    c.wait(|c| last_info(c, t).is_some()).await;
    clock.advance(Duration::from_millis(300));
    let before = infos(&c, t).len();

    let started = std::time::Instant::now();
    for n in 0..20 {
        let answer = report(&mut c, t, AgentKind::Claude, title(&format!("title {n}"))).await;
        assert_eq!(answer, Response::Ok);
    }
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "the burst took {:?}",
        started.elapsed()
    );
    // The trailing message waits for the clock, not for real time.
    c.recv(Duration::from_millis(400)).await;
    assert_eq!(infos(&c, t).len() - before, 1);
    assert_eq!(last_title(&c, t).as_deref(), Some("title 0"));
    clock.advance(Duration::from_millis(300));
    c.wait(|c| last_title(c, t).as_deref() == Some("title 19"))
        .await;
    c.recv(Duration::from_millis(300)).await;
    assert_eq!(infos(&c, t).len() - before, 2, "one at once, one trailing");
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_burst_on_the_real_clock_arrives_as_at_most_two_messages() {
    let dir = workdir();
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();
    event(&mut c, t, Some(AgentStatus::Working), Some("s1")).await;
    c.wait(|c| last_info(c, t).is_some()).await;
    // Past the interval, so the burst's first report is sent at once.
    c.recv(Duration::from_millis(400)).await;
    let before = infos(&c, t).len();
    let started = std::time::Instant::now();
    for n in 0..20 {
        report(&mut c, t, AgentKind::Claude, title(&format!("title {n}"))).await;
    }
    let elapsed = started.elapsed();
    c.wait(|c| last_title(c, t).as_deref() == Some("title 19"))
        .await;
    c.recv(Duration::from_millis(400)).await;
    let sent = infos(&c, t).len() - before;
    // One at once and one per 250 ms while the burst lasts, then the last one.
    let allowed = 2 + usize::try_from(elapsed.as_millis() / 250).unwrap();
    assert!(sent <= allowed, "{sent} messages in {elapsed:?}");
    daemon.stop().await.unwrap();
}

fn repo(head: &str) -> tempfile::TempDir {
    let dir = workdir();
    fs::create_dir(dir.path().join(".git")).unwrap();
    fs::write(dir.path().join(".git/HEAD"), head).unwrap();
    dir
}

#[tokio::test(flavor = "multi_thread")]
async fn a_terminal_in_a_repository_gets_its_branch_and_a_checkout_is_seen() {
    let dir = repo("ref: refs/heads/main\n");
    let daemon = TestDaemon::start_with(
        support::config(),
        Options {
            cwd_poll: Duration::from_millis(100),
            ..options()
        },
    )
    .await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();
    // No agent: the branch of the terminal is nobody's business.
    c.recv(Duration::from_millis(400)).await;
    assert!(infos(&c, t).is_empty());

    event(&mut c, t, Some(AgentStatus::Idle), Some("s1")).await;
    c.wait(|c| last_branch(c, t).as_deref() == Some("main"))
        .await;
    // The branch travels with the info, and a report keeps it.
    report(&mut c, t, AgentKind::Claude, title("on main")).await;
    c.wait(|c| last_title(c, t).is_some()).await;
    assert_eq!(last_branch(&c, t).as_deref(), Some("main"));

    // A checkout rewrites `HEAD`: seen on the next tick.
    fs::write(
        dir.path().join(".git/HEAD"),
        "ref: refs/heads/feat/agent-sidebar\n",
    )
    .unwrap();
    c.wait_within(Duration::from_secs(2), |c| {
        last_branch(c, t).as_deref() == Some("feat/agent-sidebar")
    })
    .await;
    assert_eq!(last_title(&c, t).as_deref(), Some("on main"));
    // A detached head.
    fs::write(dir.path().join(".git/HEAD"), &"0123abc".repeat(6)[..40]).unwrap();
    c.wait_within(Duration::from_secs(2), |c| {
        last_branch(c, t).as_deref() == Some("@0123abc")
    })
    .await;

    // The shell moves out of the repository: no branch.
    let outside = workdir();
    c.type_line(&format!("cd {}", outside.path().display()))
        .await;
    c.wait_within(Duration::from_secs(3), |c| {
        infos(c, t)
            .last()
            .is_some_and(|(_, branch)| branch.is_none())
    })
    .await;
    assert_eq!(last_title(&c, t).as_deref(), Some("on main"));

    // Back in, then the agent leaves: the branch goes with the info.
    c.type_line(&format!("cd {}", dir.path().display())).await;
    c.wait_within(Duration::from_secs(3), |c| {
        last_branch(c, t).as_deref() == Some("@0123abc")
    })
    .await;
    event(&mut c, t, Some(AgentStatus::None), None).await;
    c.wait(|c| infos(c, t).last() == Some(&(None, None))).await;
    c.recv(Duration::from_millis(400)).await;
    assert_eq!(infos(&c, t).last(), Some(&(None, None)));
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_toggle_flips_the_hidden_column_in_the_next_view() {
    let dir = workdir();
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();
    assert!(!terminal_view(&c, t).info_hidden);

    let toggle = Action::ToggleAgentSidebar { terminal: t };
    assert_eq!(c.action(toggle.clone()).await, Ok(()));
    c.wait(|c| terminal_view(c, t).info_hidden).await;
    assert_eq!(c.action(toggle.clone()).await, Ok(()));
    c.wait(|c| !terminal_view(c, t).info_hidden).await;

    // A terminal that does not exist, and one of another session.
    let missing = TerminalId(9999);
    assert_eq!(
        c.action(Action::ToggleAgentSidebar { terminal: missing })
            .await,
        Err(ActionError::NoSuchTerminal(missing))
    );
    let mut other = Client::attach(
        &daemon.paths.socket,
        Attach {
            session: Some("other".into()),
            cwd: dir.path().to_path_buf(),
            ..Attach::default()
        },
    )
    .await;
    assert_eq!(
        other.action(toggle.clone()).await,
        Err(ActionError::NoSuchTerminal(t))
    );
    assert!(!terminal_view(&c, t).info_hidden);

    // The hidden choice is not saved: a restart starts with the column shown.
    assert_eq!(c.action(toggle).await, Ok(()));
    c.wait(|c| terminal_view(c, t).info_hidden).await;
    let home = daemon.stop_keep().await;
    let state = fs::read_to_string(home.path().join("state/state.json")).unwrap();
    assert!(state.contains("terminals"), "the state was saved: {state}");
    assert!(!state.contains("info_hidden") && !state.contains("hooked"));
    let daemon = TestDaemon::start_on_with(home, options()).await;
    let c = Client::attach(
        &daemon.paths.socket,
        Attach {
            session: Some("main".into()),
            create: false,
            ..Attach::default()
        },
    )
    .await;
    let view = terminal_view(&c, c.terminal());
    assert!(!view.info_hidden && !view.hooked);
    daemon.stop().await.unwrap();
}

/// Everything the daemon logs while the tests of this binary run.
fn captured() -> &'static Arc<Mutex<String>> {
    static LOG: OnceLock<Arc<Mutex<String>>> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = Arc::new(Mutex::new(String::new()));
        let _ = tracing::subscriber::set_global_default(Capture(Arc::clone(&log)));
        log
    })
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
async fn the_info_and_the_branch_are_never_saved_or_logged() {
    let log = captured();
    let dir = repo("ref: refs/heads/branch-q7731-secret\n");
    let daemon = TestDaemon::start_with(
        support::config(),
        Options {
            cwd_poll: Duration::from_millis(100),
            ..options()
        },
    )
    .await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();
    event(&mut c, t, Some(AgentStatus::Working), Some("s1")).await;
    report(
        &mut c,
        t,
        AgentKind::Claude,
        vec![
            Change::Title(Some("title-q7731-secret".into())),
            Change::Version(Some("version-q7731".into())),
        ],
    )
    .await;
    c.wait(|c| last_title(c, t).as_deref() == Some("title-q7731-secret"))
        .await;
    c.wait(|c| last_branch(c, t).as_deref() == Some("branch-q7731-secret"))
        .await;
    // A refused report is not logged either.
    report(&mut c, t, AgentKind::OpenCode, title("refused-q7731")).await;

    let home = daemon.stop_keep().await;
    let state = fs::read_to_string(home.path().join("state/state.json")).unwrap();
    assert!(state.contains("terminals"), "the state was saved: {state}");
    assert!(!state.contains("q7731"), "no agent info in state.json");
    let text = log.lock().unwrap().clone();
    assert!(text.contains("listening"), "the log is captured: {text}");
    assert!(
        text.contains("agent info"),
        "a report is logged by its terminal and its count of changes: {text}"
    );
    assert!(!text.contains("q7731"), "no agent info in the log:\n{text}");
}

/// Sends one Antigravity hook event the way `deck agent-event` does: the parent's event as
/// its status, then its report; a subagent's (another `conversationId` under the parent's
/// `rootConversationId`) as its report alone, with the parent's conversation as session id.
/// `turn` stands for the last model reply of the event's own transcript.
async fn agy(
    client: &mut Client,
    terminal: TerminalId,
    event: &str,
    doc: &serde_json::Value,
    turn: Option<AntigravityTurn>,
    at_ms: u64,
) {
    let field = |name: &str| doc.get(name).and_then(serde_json::Value::as_str);
    let (update, session) = match antigravity_root_conversation(doc) {
        Some(root) => (
            reduce_antigravity_subagent(event, doc, turn.as_ref(), at_ms),
            root,
        ),
        None => {
            let status = map_antigravity_event(event, doc).unwrap();
            let answer = client
                .request(Request::AgentEvent {
                    terminal,
                    kind: AgentKind::Antigravity,
                    status: Some(status.status),
                    session_id: status.session_id,
                    prompt: status.prompt,
                    raw: None,
                    activity: status.activity,
                    at_ms,
                })
                .await;
            assert_eq!(answer, Response::Ok, "{event}");
            let update = reduce_antigravity_hook(event, doc, turn.as_ref(), None, at_ms);
            (update, field("conversationId").unwrap())
        }
    };
    if let Some(update) = update {
        let answer = client
            .request(Request::AgentInfo {
                terminal,
                kind: AgentKind::Antigravity,
                session_id: Some(session.to_string()),
                update,
            })
            .await;
        assert_eq!(answer, Response::Ok, "{event}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn antigravitys_subagents_fill_their_rows_and_leave_the_parents_state_alone() {
    let dir = workdir();
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = attach_in(&daemon, dir.path()).await;
    let t = c.terminal();
    let model = "gemini-3.6-flash-medium";
    // The payloads as `agy` 1.5.23 sent them (6 Dec 2026): every one names the parent's
    // conversation as its root; a subagent's has an id of its own and no user input.
    let of = |id: &str, extra: serde_json::Value| {
        let mut doc = serde_json::json!({
            "conversationId": id,
            "rootConversationId": "p1",
            "modelName": model,
            "lastUserInput": if id == "p1" { "Review the parser twice" } else { "" },
            "cwd": "/work/repo",
        });
        if let (Some(doc), serde_json::Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        doc
    };
    let none = serde_json::Value::Null;
    let call = |id: &str, role: &str| {
        serde_json::json!({"toolCall": {"id": id, "name": "invoke_subagent", "args": {
            "Prompt": "Read the parser", "Role": role, "TypeName": "worker",
        }}})
    };
    let reply = |used: u64, model: &str| {
        Some(AntigravityTurn {
            used,
            model: Some(model.into()),
        })
    };
    let idle = |reason: &str| serde_json::json!({"fullyIdle": true, "terminationReason": reason});
    let mut at = 0;
    let mut tick = || {
        at += 1;
        at
    };

    // The parent starts, then launches two subagents, one `invoke_subagent` call each; each
    // call's `PostToolUse` comes as soon as its subagent is launched.
    agy(
        &mut c,
        t,
        "SessionStart",
        &of("p1", none.clone()),
        None,
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "PreInvocation",
        &of("p1", none.clone()),
        None,
        tick(),
    )
    .await;
    for (id, role) in [("toolu_1", "First half"), ("toolu_2", "Second half")] {
        agy(
            &mut c,
            t,
            "PreToolUse",
            &of("p1", call(id, role)),
            None,
            tick(),
        )
        .await;
        agy(
            &mut c,
            t,
            "PostToolUse",
            &of("p1", call(id, role)),
            None,
            tick(),
        )
        .await;
    }
    let first = reply(12_727, model);
    agy(
        &mut c,
        t,
        "PostInvocation",
        &of("p1", none.clone()),
        first,
        tick(),
    )
    .await;
    // Its turn ends while they run: not fully idle.
    let busy = serde_json::json!({"fullyIdle": false, "terminationReason": "NO_TOOL_CALL"});
    agy(
        &mut c,
        t,
        "Stop",
        &of("p1", busy),
        reply(12_727, model),
        tick(),
    )
    .await;

    // The subagents start in launch order, use tools and interleave, each with its own
    // conversation, transcript and `Stop`.
    let sonnet = "claude-sonnet-5-5-medium";
    agy(
        &mut c,
        t,
        "SessionStart",
        &of("c1", none.clone()),
        None,
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "PreInvocation",
        &of("c1", none.clone()),
        None,
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "SessionStart",
        &of("c2", none.clone()),
        None,
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "PreInvocation",
        &of("c2", none.clone()),
        None,
        tick(),
    )
    .await;
    let send = serde_json::json!({"toolCall": {"id": "toolu_9", "name": "send_message",
        "args": {"Recipient": "p1", "Message": "half done"}}});
    agy(
        &mut c,
        t,
        "PreToolUse",
        &of("c2", send.clone()),
        None,
        tick(),
    )
    .await;
    agy(&mut c, t, "PostToolUse", &of("c2", send), None, tick()).await;
    agy(
        &mut c,
        t,
        "PostInvocation",
        &of("c1", none.clone()),
        reply(4_100, sonnet),
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "PostInvocation",
        &of("c2", none.clone()),
        reply(5_200, model),
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "Stop",
        &of("c1", idle("NO_TOOL_CALL")),
        reply(4_150, sonnet),
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "Stop",
        &of("c2", idle("NO_TOOL_CALL")),
        reply(5_250, model),
        tick(),
    )
    .await;

    // While they ran, the terminal's agent stayed the parent's and kept working.
    let before = terminal_view(&c, t).agent.unwrap();
    assert_eq!(
        (before.session_id.as_deref(), before.status),
        (Some("p1"), AgentStatus::Working)
    );

    // The parent reads their results and ends its turn, fully idle.
    agy(
        &mut c,
        t,
        "PreInvocation",
        &of("p1", none.clone()),
        None,
        tick(),
    )
    .await;
    let last = reply(13_090, model);
    agy(
        &mut c,
        t,
        "PostInvocation",
        &of("p1", none.clone()),
        last,
        tick(),
    )
    .await;
    agy(
        &mut c,
        t,
        "Stop",
        &of("p1", idle("NO_TOOL_CALL")),
        reply(13_090, model),
        tick(),
    )
    .await;
    c.wait(|c| {
        terminal_view(c, t)
            .agent
            .is_some_and(|a| a.status == AgentStatus::Idle && a.since > before.since)
    })
    .await;

    // Both rows ended done, each with its own model and tokens; the parent's context and
    // provider are its own.
    let rows = |c: &Client| {
        last_info(c, t)
            .and_then(|i| i.subagents)
            .unwrap_or_default()
            .into_iter()
            .map(|s| (s.id, s.title, s.status, s.model, s.tokens))
            .collect::<Vec<_>>()
    };
    let done = deck_core::agent_info::SubagentStatus::Done;
    let expected = vec![
        (
            "toolu_1".to_string(),
            Some("First half".to_string()),
            done,
            Some("Sonnet 5.5 Medium".to_string()),
            Some(4_150),
        ),
        (
            "toolu_2".to_string(),
            Some("Second half".to_string()),
            done,
            Some(model.to_string()),
            Some(5_250),
        ),
    ];
    c.wait(|c| rows(c) == expected).await;
    c.wait(|c| {
        last_info(c, t).is_some_and(|i| {
            i.context
                == Some(Context {
                    used: 13_090,
                    window: 0,
                })
        })
    })
    .await;
    let info = last_info(&c, t).unwrap();
    assert_eq!(info.provider.and_then(|p| p.model).as_deref(), Some(model));
    // The bound conversation is the daemon's own: a client never gets it.
    assert!(
        info.subagents
            .iter()
            .flatten()
            .all(|s| s.conversation.is_none())
    );
    // The context never showed a subagent's tokens.
    for (info, _) in infos(&c, t) {
        let used = info.and_then(|i| i.context).map(|c| c.used);
        assert!(
            matches!(used, None | Some(12_727 | 13_090)),
            "the parent's context showed {used:?}"
        );
    }

    // In every view the agent had the parent's session id and went from idle to working
    // once and back to idle once: no subagent event ended its turn or re-keyed it.
    let mut states = Vec::new();
    for view in c.views() {
        let agents = view
            .projects
            .iter()
            .flat_map(|p| &p.panels)
            .flat_map(|p| &p.terminals)
            .filter(|v| v.id == t)
            .filter_map(|v| v.agent.clone());
        for agent in agents {
            assert_eq!(agent.session_id.as_deref(), Some("p1"));
            if states.last() != Some(&agent.status) {
                states.push(agent.status);
            }
        }
    }
    assert_eq!(
        states,
        [AgentStatus::Idle, AgentStatus::Working, AgentStatus::Idle]
    );
    daemon.stop().await.unwrap();
}
