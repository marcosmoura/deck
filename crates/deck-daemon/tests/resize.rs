//! `SetRatios`: validation, sizing, and the stored ratios across count and viewport changes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use deck_core::action::{Action, ActionError};
use deck_core::layout::{self, Ratios, Rect};
use deck_core::model::{PanelId, PanelView, TerminalId};
use deck_core::protocol::ClientMsg;
use deck_daemon::Options;
use support::{Attach, Client, TestDaemon};

async fn attach(daemon: &TestDaemon, cols: u16, rows: u16) -> Client {
    Client::attach(
        &daemon.paths.socket,
        Attach {
            cols,
            rows,
            ..Attach::default()
        },
    )
    .await
}

fn panel(c: &Client) -> PanelView {
    let view = c.view.as_ref().expect("a view");
    view.projects
        .iter()
        .flat_map(|p| &p.panels)
        .find(|p| Some(p.id) == view.active_panel)
        .expect("an active panel")
        .clone()
}

fn ids(c: &Client) -> Vec<TerminalId> {
    panel(c).terminals.iter().map(|t| t.id).collect()
}

async fn grow(c: &mut Client, n: usize) {
    while ids(c).len() < n {
        let before = ids(c).len();
        c.action(Action::NewTerminal { panel: None }).await.unwrap();
        c.wait(|c| ids(c).len() > before).await;
    }
}

async fn set(c: &mut Client, ratios: Ratios) -> Result<(), ActionError> {
    let p = panel(c);
    c.action(Action::SetRatios {
        panel: p.id,
        n: p.terminals.len(),
        ratios,
    })
    .await
}

/// What `stty size` says in a terminal, as (columns, rows).
async fn stty(c: &mut Client, terminal: TerminalId, tag: &str) -> (u16, u16) {
    c.send(&ClientMsg::Input {
        terminal,
        bytes: format!("echo {tag}=$(stty size)\n").into_bytes(),
    })
    .await;
    let marker = format!("{tag}=");
    let find = move |c: &Client| -> Option<(u16, u16)> {
        c.screens.get(&terminal)?.iter().find_map(|row| {
            // Anywhere in the row: dash prints the answer to a line typed ahead after its prompt.
            let (_, rest) = row.split_once(&marker)?;
            let (rows, cols) = rest.trim().split_once(' ')?;
            Some((cols.parse().ok()?, rows.parse().ok()?))
        })
    };
    c.wait(|c| find(c).is_some()).await;
    find(c).unwrap()
}

fn expected(c: &Client, viewport: (u16, u16)) -> Vec<(u16, u16)> {
    let p = panel(c);
    let n = p.terminals.len();
    let area = Rect::new(0, 0, viewport.0, viewport.1);
    layout::panel_rects(area, n, &p.ratios, deck_core::layout::Gaps::new(true, true))
        .into_iter()
        .map(|r| layout::inner(r, n, area, deck_core::layout::Gaps::new(true, true)))
        .map(|r| (r.width, r.height))
        .collect()
}

async fn assert_sizes(c: &mut Client, viewport: (u16, u16), tag: &str) {
    let want = expected(c, viewport);
    for (i, id) in ids(c).into_iter().enumerate() {
        // The PTYs are resized one after the other, so ask again until this one has been.
        let mut attempt = 0;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let got = loop {
            let got = stty(c, id, &format!("{tag}{i}r{attempt}")).await;
            attempt += 1;
            if got == want[i] || std::time::Instant::now() > deadline {
                break got;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        };
        assert_eq!(got, want[i], "terminal {} of {}", i + 1, want.len());
    }
}

fn ratios(main: Option<u16>, cols: &[u16], rows: &[u16]) -> Ratios {
    Ratios {
        main,
        cols: cols.to_vec(),
        rows: rows.to_vec(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn set_ratios_stores_them_and_resizes_the_ptys() {
    let daemon = TestDaemon::start().await;
    let mut c = attach(&daemon, 100, 24).await;
    grow(&mut c, 3).await;
    let want = ratios(Some(700), &[1000], &[400, 600]);
    set(&mut c, want.clone()).await.unwrap();
    c.wait(|c| panel(c).ratios == want).await;
    // The 98×24 grid right of the gap beside the sidebar: 69 columns for the main terminal,
    // two of them its gaps, and 29 for the others, which end at the grid's right edge and have none.
    // 24 rows: 9 and 15 for the others, one of each the title row and the top one's last its
    // gap row.
    assert_eq!(expected(&c, (100, 24)), [(63, 21), (25, 5), (25, 12)]);
    c.wait(|c| c.screens[&ids(c)[0]].len() == 21).await;
    assert_sizes(&mut c, (100, 24), "A").await;
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_length_or_a_stale_count_is_refused() {
    let daemon = TestDaemon::start().await;
    let mut c = attach(&daemon, 100, 24).await;
    grow(&mut c, 3).await;
    let id = panel(&c).id;
    let before = panel(&c).ratios;

    // Valid for 2 terminals, not for 3.
    let wrong = Ratios::default_for(2);
    let err = c
        .action(Action::SetRatios {
            panel: id,
            n: 3,
            ratios: wrong.clone(),
        })
        .await
        .unwrap_err();
    assert_eq!(err, ActionError::InvalidRatios);
    assert_eq!(err.to_string(), "invalid layout ratios");
    // Shares that do not add up to 1000.
    let err = set(&mut c, ratios(Some(500), &[900], &[400, 400]))
        .await
        .unwrap_err();
    assert_eq!(err, ActionError::InvalidRatios);

    // A count the client computed for, which is no longer the panel's.
    let err = c
        .action(Action::SetRatios {
            panel: id,
            n: 2,
            ratios: wrong,
        })
        .await
        .unwrap_err();
    assert_eq!(err, ActionError::LayoutChanged);
    assert_eq!(err.to_string(), "layout changed, try again");
    assert_eq!(
        c.action(Action::SetRatios {
            panel: PanelId(9999),
            n: 3,
            ratios: Ratios::default_for(3),
        })
        .await,
        Err(ActionError::NoSuchPanel(PanelId(9999)))
    );
    assert_eq!(panel(&c).ratios, before, "nothing was stored");
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn custom_ratios_survive_count_changes() {
    let daemon = TestDaemon::start().await;
    let mut c = attach(&daemon, 100, 24).await;
    grow(&mut c, 2).await;
    set(&mut c, ratios(None, &[600, 400], &[1000]))
        .await
        .unwrap();
    c.wait(|c| panel(c).ratios.cols == [600, 400]).await;

    grow(&mut c, 3).await;
    assert_eq!(panel(&c).ratios.main, Some(600), "the big one keeps 60%");
    assert_eq!(expected(&c, (100, 24))[0].0, 53);

    let last = *ids(&c).last().unwrap();
    c.action(Action::CloseTerminal { terminal: last })
        .await
        .unwrap();
    c.wait(|c| ids(c).len() == 2).await;
    assert_eq!(panel(&c).ratios, ratios(None, &[600, 400], &[1000]));
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn untouched_defaults_follow_the_shape_rule() {
    let daemon = TestDaemon::start().await;
    let mut c = attach(&daemon, 100, 24).await;
    grow(&mut c, 4).await;
    assert_eq!(panel(&c).ratios, Ratios::default_for(4));
    grow(&mut c, 5).await;
    assert_eq!(panel(&c).ratios, Ratios::default_for(5));
    assert_eq!(
        expected(&c, (100, 24))[0].0,
        43,
        "half the width right of the gap beside the sidebar, less the two gap columns and the padding"
    );
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_narrow_window_gets_a_clamped_copy_and_the_exact_sizes_return() {
    let daemon = TestDaemon::start().await;
    let mut c = attach(&daemon, 200, 24).await;
    grow(&mut c, 2).await;
    let lopsided = ratios(None, &[900, 100], &[1000]);
    set(&mut c, lopsided.clone()).await.unwrap();
    c.wait(|c| panel(c).ratios == lopsided).await;
    assert_sizes(&mut c, (200, 24), "B").await;
    let wide = expected(&c, (200, 24));
    assert_eq!(
        (wide[0].0, wide[1].0),
        (172, 16),
        "90% of the 198 columns right of the gap beside the sidebar less the two gap columns and the padding, and 10% with no gap at the right edge"
    );

    c.send(&ClientMsg::Viewport {
        cols: 40,
        rows: 24,
        cell: None,
    })
    .await;
    c.wait(|c| c.view.as_ref().unwrap().layout_viewport == Some((40, 24)))
        .await;
    assert_eq!(panel(&c).ratios, lopsided, "never overwritten");
    let narrow = expected(&c, (40, 24));
    assert!(narrow[1].0 >= 10, "the clamped copy keeps the minimum");
    let t2 = ids(&c)[1];
    c.wait(|c| {
        c.frames()
            .filter(|f| f.terminal == t2)
            .last()
            .is_some_and(|f| f.size == narrow[1])
    })
    .await;

    c.send(&ClientMsg::Viewport {
        cols: 200,
        rows: 24,
        cell: None,
    })
    .await;
    c.wait(|c| c.view.as_ref().unwrap().layout_viewport == Some((200, 24)))
        .await;
    assert_eq!(panel(&c).ratios, lopsided);
    assert_eq!(expected(&c, (200, 24)), wide);
    assert_sizes(&mut c, (200, 24), "C").await;
    daemon.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_collapsed_sidebar_sizes_the_attach_viewport_with_the_narrow_strip() {
    let config = deck_core::config::Config {
        sidebar: true,
        sidebar_collapsed: true,
        ..support::config()
    };
    let daemon = TestDaemon::start_with(config, Options::default()).await;
    let c = attach(&daemon, 100, 24).await;
    let strip = layout::COLLAPSED_SIDEBAR_WIDTH + 1;
    assert_eq!(
        c.view.as_ref().unwrap().layout_viewport,
        Some((100 - strip, 24))
    );
    daemon.stop().await.unwrap();
}
