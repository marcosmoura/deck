//! A click on a subagent's rows (`Action::OpenSubagent`): for a listed subagent of a hooked
//! OpenCode terminal the daemon writes its id to `<run dir>/open/<terminal id>` for deck's
//! plugin, and nothing for anything else; `open/` is emptied at start and a terminal's file
//! goes when it closes (DECK-59 sub-spec 09).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use deck_core::action::Action;
use deck_core::agent_info::{Change, Subagent, SubagentStatus, Update};
use deck_core::agents::{Activity, AgentKind, AgentStatus};
use deck_core::model::TerminalId;
use deck_core::protocol::{Request, Response};
use deck_daemon::{ForegroundQuery, Options};
use support::{Attach, Client, TestDaemon};

fn options() -> Options {
    Options {
        foreground_query: ForegroundQuery::new(|_| None),
        ..Options::default()
    }
}

fn open_dir(daemon: &TestDaemon) -> PathBuf {
    daemon.paths.socket.parent().unwrap().join("open")
}

fn open_file(daemon: &TestDaemon, t: TerminalId) -> PathBuf {
    open_dir(daemon).join(t.0.to_string())
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

async fn event(c: &mut Client, t: TerminalId, kind: AgentKind) {
    let r = c
        .request(Request::AgentEvent {
            terminal: t,
            kind,
            status: Some(AgentStatus::Idle),
            session_id: Some("ses_root".into()),
            prompt: None,
            raw: None,
            activity: Activity::Keep,
            at_ms: 0,
        })
        .await;
    assert_eq!(r, Response::Ok);
}

fn subagent(id: &str) -> Subagent {
    Subagent {
        id: id.into(),
        depth: 0,
        title: Some("Review the spec".into()),
        agent: None,
        model: None,
        effort: None,
        tokens: None,
        status: SubagentStatus::Done,
        started_ms: 1,
        ended_ms: Some(2),
        conversation: None,
    }
}

async fn report(c: &mut Client, t: TerminalId, kind: AgentKind) {
    let r = c
        .request(Request::AgentInfo {
            terminal: t,
            kind,
            session_id: Some("ses_root".into()),
            update: Update {
                changes: vec![Change::Subagents(vec![subagent("ses_child")])],
            },
        })
        .await;
    assert_eq!(r, Response::Ok);
}

fn open(terminal: TerminalId, id: &str) -> Action {
    Action::OpenSubagent {
        terminal,
        id: id.into(),
    }
}

fn terminals(c: &Client) -> Vec<TerminalId> {
    c.view
        .as_ref()
        .unwrap()
        .projects
        .iter()
        .flat_map(|p| &p.panels)
        .flat_map(|p| &p.terminals)
        .map(|t| t.id)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listed_subagent_of_a_hooked_opencode_terminal_is_written_for_the_plugin() {
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = Client::attach(&daemon.paths.socket, Attach::default()).await;
    let t = c.terminal();
    let file = open_file(&daemon, t);

    // No agent yet: refused, nothing written (the action is done when its answer comes).
    c.action(open(t, "ses_child")).await.unwrap();
    assert!(!file.exists());

    // A hooked OpenCode terminal that lists the subagent: its id, alone, in a private file.
    event(&mut c, t, AgentKind::OpenCode).await;
    report(&mut c, t, AgentKind::OpenCode).await;
    c.action(open(t, "ses_child")).await.unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "ses_child");
    assert_eq!(mode(&file), 0o600);
    assert_eq!(mode(&open_dir(&daemon)), 0o700);
    let names: Vec<String> = fs::read_dir(open_dir(&daemon))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [t.0.to_string()], "no temp file left");

    // Another id, one too long or with a newline: nothing.
    fs::remove_file(&file).unwrap();
    let long = "s".repeat(129);
    for id in ["ses_other", "ses_child\n", long.as_str()] {
        c.action(open(t, id)).await.unwrap();
        assert!(!file.exists(), "{id:?}");
    }

    // A terminal of another session: nothing.
    let mut other = Client::attach(
        &daemon.paths.socket,
        Attach {
            session: Some("other".into()),
            ..Attach::default()
        },
    )
    .await;
    other.action(open(t, "ses_child")).await.unwrap();
    assert!(!file.exists());

    // The terminal closes: its file goes with it.
    c.action(open(t, "ses_child")).await.unwrap();
    assert!(file.exists());
    c.action(Action::NewTerminal { panel: None }).await.unwrap();
    c.wait(|c| terminals(c).len() == 2).await;
    c.action(Action::CloseTerminal { terminal: t })
        .await
        .unwrap();
    c.wait(|c| terminals(c).len() == 1).await;
    // Unlinked off the state lock: it goes shortly after.
    gone(&file).await;
    // A click for the closed terminal writes nothing.
    c.action(open(t, "ses_child")).await.unwrap();
    assert!(!file.exists());
    daemon.stop().await.unwrap();
}

/// Waits until `file` is gone (the bound only fails a test that hangs).
async fn gone(file: &Path) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while file.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "{} stayed",
            file.display()
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn clicks_at_once_each_land_whole_and_leave_no_temp_file() {
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = Client::attach(&daemon.paths.socket, Attach::default()).await;
    let t = c.terminal();
    event(&mut c, t, AgentKind::OpenCode).await;
    report(&mut c, t, AgentKind::OpenCode).await;
    let mut d = Client::attach(
        &daemon.paths.socket,
        Attach {
            session: Some("main".into()),
            create: false,
            ..Attach::default()
        },
    )
    .await;
    let (a, b) = tokio::join!(
        c.action(open(t, "ses_child")),
        d.action(open(t, "ses_child"))
    );
    a.unwrap();
    b.unwrap();
    assert_eq!(
        fs::read_to_string(open_file(&daemon, t)).unwrap(),
        "ses_child"
    );
    let names: Vec<String> = fs::read_dir(open_dir(&daemon))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, [t.0.to_string()], "no temp file left");
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unhooked_or_other_agents_terminal_gets_nothing() {
    // An OpenCode found only by its process: not hooked, nothing written.
    let daemon = TestDaemon::start_with(
        support::config(),
        Options {
            agent_poll: std::time::Duration::from_millis(20),
            foreground_query: ForegroundQuery::new(|_| Some(vec!["opencode".to_string()])),
            ..Options::default()
        },
    )
    .await;
    let mut c = Client::attach(&daemon.paths.socket, Attach::default()).await;
    let t = c.terminal();
    c.wait(|c| {
        c.view
            .as_ref()
            .unwrap()
            .projects
            .iter()
            .flat_map(|p| &p.panels)
            .flat_map(|p| &p.terminals)
            .any(|v| v.id == t && v.agent.is_some() && !v.hooked)
    })
    .await;
    c.action(open(t, "ses_child")).await.unwrap();
    assert!(!open_file(&daemon, t).exists());
    daemon.stop().await.unwrap();

    // Claude Code lists the subagent and is hooked: it opens by keys (sub-spec 10), never
    // through `open/`.
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = Client::attach(&daemon.paths.socket, Attach::default()).await;
    let t = c.terminal();
    event(&mut c, t, AgentKind::Claude).await;
    report(&mut c, t, AgentKind::Claude).await;
    c.action(open(t, "ses_child")).await.unwrap();
    assert!(!open_file(&daemon, t).exists());
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn open_is_created_private_and_emptied_when_the_daemon_starts() {
    let home = TestDaemon::new_home();
    let daemon = TestDaemon::start_on_with(home, options()).await;
    let dir = open_dir(&daemon);
    // There from the start, so a plugin finds it when it sets up.
    assert!(dir.is_dir());
    assert_eq!(mode(&dir), 0o700);
    let home = daemon.stop_keep().await;
    // One left wider than it should be is made private again.
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    // What a daemon that stopped left: a click and a temp file.
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("7"), "ses_old").unwrap();
    fs::write(dir.join(".7.tmp"), "ses_o").unwrap();
    let daemon = TestDaemon::start_on_with(home, options()).await;
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    assert_eq!(mode(&dir), 0o700);
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn back_to_main_in_opencode_writes_main_for_the_plugin_only_while_a_subagent_shows() {
    let daemon = TestDaemon::start_with(support::config(), options()).await;
    let mut c = Client::attach(&daemon.paths.socket, Attach::default()).await;
    let t = c.terminal();
    let file = open_file(&daemon, t);
    event(&mut c, t, AgentKind::OpenCode).await;
    report(&mut c, t, AgentKind::OpenCode).await;
    let back = Action::ShowMainAgent { terminal: t };
    // No subagent shown: refused, nothing written.
    c.action(back.clone()).await.unwrap();
    assert!(!file.exists());
    // The plugin's snapshot says it shows the subagent: `@main`, for the plugin.
    let shown = Request::AgentInfo {
        terminal: t,
        kind: AgentKind::OpenCode,
        session_id: Some("ses_root".into()),
        update: Update {
            changes: vec![Change::Shown(Some("ses_child".into()))],
        },
    };
    assert_eq!(c.request(shown).await, Response::Ok);
    c.action(back).await.unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "@main");
    assert_eq!(mode(&file), 0o600);
    daemon.stop().await.unwrap();
}
