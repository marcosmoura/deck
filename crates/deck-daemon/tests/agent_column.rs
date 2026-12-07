//! The agent column narrows a hooked agent's PTY by its width (`layout::agent_split`), as the
//! client draws it: the toggle and the agent leaving widen it back, and an agent found only by
//! its process keeps the full width.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use deck_core::action::Action;
use deck_core::agents::{Activity, AgentKind, AgentSource, AgentStatus};
use deck_core::layout::{self, Gaps, Ratios, Rect};
use deck_core::model::{TerminalId, TerminalView};
use deck_core::protocol::Request;
use deck_daemon::{ForegroundQuery, ManualClock, Options};
use support::{Attach, Client, TestDaemon};

const VIEWPORT: (u16, u16) = (200, 30);

async fn attach(daemon: &TestDaemon) -> Client {
    Client::attach(
        &daemon.paths.socket,
        Attach {
            cols: VIEWPORT.0,
            rows: VIEWPORT.1,
            ..Attach::default()
        },
    )
    .await
}

async fn event(c: &mut Client, terminal: TerminalId, status: AgentStatus) {
    c.request(Request::AgentEvent {
        terminal,
        kind: AgentKind::Claude,
        status: Some(status),
        session_id: Some("s1".into()),
        prompt: None,
        raw: None,
        activity: Activity::Keep,
        at_ms: 0,
    })
    .await;
}

fn view(c: &Client, terminal: TerminalId) -> TerminalView {
    c.view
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

/// The size of the terminal's last frame: the emulator's, which the PTY is resized with.
fn size(c: &Client, terminal: TerminalId) -> Option<(u16, u16)> {
    c.frames()
        .filter(|f| f.terminal == terminal)
        .last()
        .map(|f| f.size)
}

/// The sizes the one terminal of the panel gets: with the agent column, without it while an
/// agent runs (no padding), and with no agent.
fn sizes(width: u16) -> ((u16, u16), (u16, u16), (u16, u16)) {
    let area = Rect::new(0, 0, VIEWPORT.0, VIEWPORT.1);
    let gaps = Gaps::new(true, true);
    let rect = layout::panel_rects(area, 1, &Ratios::default_for(1), gaps)[0];
    let dims = |r: Rect| (r.width, r.height);
    let split = layout::agent_split(rect, 1, area, gaps, width);
    assert!(split.column().is_some());
    (
        dims(split.term()),
        dims(layout::inner(rect, 1, area, gaps.for_terminal(true))),
        dims(layout::inner(rect, 1, area, gaps)),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hooked_agent_gets_its_column_until_it_is_hidden_or_leaves() {
    let daemon = TestDaemon::start_with(
        support::config(),
        Options {
            foreground_query: ForegroundQuery::new(|_| None),
            ..Options::default()
        },
    )
    .await;
    let mut c = attach(&daemon).await;
    let t = c.terminal();
    let (column, agent, shell) = sizes(40);
    assert_eq!(column, (158, 30));
    c.wait(|c| size(c, t) == Some(shell)).await;

    // The first hook event: the PTY loses the column's 40 columns.
    event(&mut c, t, AgentStatus::Idle).await;
    c.wait(|c| view(c, t).hooked).await;
    c.wait(|c| size(c, t) == Some(column)).await;

    // Hidden: the agent's whole inner rect; shown again: narrow again.
    let toggle = Action::ToggleAgentSidebar { terminal: t };
    c.action(toggle.clone()).await.unwrap();
    c.wait(|c| view(c, t).info_hidden).await;
    c.wait(|c| size(c, t) == Some(agent)).await;
    c.action(toggle).await.unwrap();
    c.wait(|c| size(c, t) == Some(column)).await;

    // The agent leaves: the shell's padded size.
    event(&mut c, t, AgentStatus::None).await;
    c.wait(|c| view(c, t).agent.is_none()).await;
    c.wait(|c| size(c, t) == Some(shell)).await;
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disabled_or_narrower_column_is_followed_on_a_config_reload() {
    let home = TestDaemon::new_home();
    let file = home.path().join("config.toml");
    // Written the way editors save: a temp file renamed over it.
    let save = |extra: &str| {
        let text = format!(
            "shell = \"/bin/sh\"\nshell_args = []\nsidebar = false\n\
             [agent_sidebar]\nusage = false\n{extra}"
        );
        let tmp = file.with_extension("toml.tmp");
        std::fs::write(&tmp, text).unwrap();
        std::fs::rename(&tmp, &file).unwrap();
    };
    save("");
    let options = Options {
        config_path: Some(file.clone()),
        config_poll: Duration::from_millis(20),
        foreground_query: ForegroundQuery::new(|_| None),
        ..Options::default()
    };
    let daemon = TestDaemon::start_on_config(home, support::config(), options).await;
    let mut c = attach(&daemon).await;
    let t = c.terminal();
    event(&mut c, t, AgentStatus::Idle).await;
    c.wait(|c| size(c, t) == Some(sizes(40).0)).await;
    save("width = 24\n");
    c.wait(|c| size(c, t) == Some(sizes(24).0)).await;
    save("width = 24\nenabled = false\n");
    c.wait(|c| size(c, t) == Some(sizes(24).1)).await;
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_process_only_agent_keeps_the_full_width_and_a_fallback_keeps_the_column() {
    let clock = Arc::new(ManualClock::new());
    let daemon = TestDaemon::start_with(
        support::config(),
        Options {
            clock: clock.clone(),
            agent_poll: Duration::from_millis(20),
            foreground_query: ForegroundQuery::new(|_| Some(vec!["claude".to_string()])),
            ..Options::default()
        },
    )
    .await;
    let mut c = attach(&daemon).await;
    let t = c.terminal();
    let (column, agent, _) = sizes(40);
    // Found by its process: no column, the agent's whole inner rect.
    c.wait(|c| {
        view(c, t)
            .agent
            .is_some_and(|a| a.source == AgentSource::Process)
    })
    .await;
    c.wait(|c| size(c, t) == Some(agent)).await;
    assert!(!view(&c, t).hooked);

    // A hook event: the column.
    event(&mut c, t, AgentStatus::Working).await;
    c.wait(|c| size(c, t) == Some(column)).await;

    // No news for a minute: the process state stands in, and the column stays.
    let fell_back = |c: &Client| {
        view(c, t)
            .agent
            .is_some_and(|a| a.source == AgentSource::Process)
    };
    let deadline = std::time::Instant::now() + support::TIMEOUT;
    while !fell_back(&c) {
        assert!(std::time::Instant::now() < deadline, "never fell back");
        clock.advance(Duration::from_secs(61));
        c.recv(Duration::from_millis(100)).await;
    }
    assert!(view(&c, t).hooked);
    c.recv(Duration::from_millis(200)).await;
    assert_eq!(size(&c, t), Some(column));
    daemon.stop().await.unwrap();
}
