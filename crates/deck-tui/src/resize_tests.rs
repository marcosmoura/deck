//! Resizing: the keys and their repeat (with an injected clock), the reset, the drag state
//! machine and the `RESIZE` badge.

use std::time::{Duration, Instant};

use deck_core::action::{Action as Act, ActionError};
use deck_core::config::Config;
use deck_core::keys::{KeyCode, KeyEvent, Modifiers};
use deck_core::layout::{self, Boundary, Direction, Ratios, Rect};
use deck_core::model::{PanelId, TerminalId};
use deck_core::protocol::{ClientMsg, Modes, ServerMsg};
use deck_core::theme::Theme;
use ratatui::crossterm::event as ct;
use ratatui::style::Color;

use crate::app::{App, Out};
use crate::draw::color;
use crate::grid_tests::{
    ELEMENT, PANEL, SIZE, action, app_with, ch, filled, left, mouse, prefix, render, text,
};
use crate::input::{Action, Bindings};
use crate::mirror::tests::frame;
use crate::surface::BAR;

fn shifted(c: char) -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(
        ct::KeyCode::Char(c),
        ct::KeyModifiers::SHIFT,
    ))
}

/// Events at one instant.
fn at(a: &mut App, now: Instant, events: &[ct::Event]) -> Vec<Out> {
    events
        .iter()
        .flat_map(|e| a.on_event(e.clone(), now))
        .collect()
}

fn set(panel: u64, n: usize, ratios: Ratios) -> Out {
    action(Act::SetRatios {
        panel: PanelId(panel),
        n,
        ratios,
    })
}

fn ratios(main: Option<u16>, cols: &[u16], rows: &[u16]) -> Ratios {
    Ratios {
        main,
        cols: cols.to_vec(),
        rows: rows.to_vec(),
    }
}

/// The app with the panel's stored ratios replaced, as a `SessionView` would.
fn with_ratios(mut a: App, r: Ratios) -> App {
    let mut view = a.mirror.view().unwrap().clone();
    view.projects[0].panels[0].ratios = r;
    a.on_server(ServerMsg::SessionView(view));
    a
}

fn input(terminal: u64, bytes: &[u8]) -> Out {
    Out::Send(ClientMsg::Input {
        terminal: TerminalId(terminal),
        bytes: bytes.to_vec(),
    })
}

const MS: fn(u64) -> Duration = Duration::from_millis;

#[test]
fn h_and_h_are_different_actions() {
    let b = Bindings::from_config(&Config::default());
    let plain = |c| KeyEvent::new(KeyCode::Char(c), Modifiers::NONE);
    let shift = |c| KeyEvent::new(KeyCode::Char(c), Modifiers::SHIFT);
    for (small, big, dir) in [
        ('h', 'H', Direction::Left),
        ('l', 'L', Direction::Right),
        ('k', 'K', Direction::Up),
        ('j', 'J', Direction::Down),
    ] {
        assert_eq!(b.lookup(&plain(small)), Some(Action::FocusTerminal(dir)));
        assert_eq!(b.lookup(&shift(big)), Some(Action::Resize(dir)));
    }
    assert_eq!(b.lookup(&plain('=')), Some(Action::ResetLayout));
    assert_eq!(
        b.resize_hints(),
        [
            ("H J K L".to_string(), "resize".to_string()),
            ("=".to_string(), "reset".to_string())
        ]
    );
}

/// The ratios of the one `SetRatios` in `out`.
fn sent(out: &[Out]) -> Ratios {
    let [Out::Send(ClientMsg::Action(Act::SetRatios { ratios, .. }))] = out else {
        panic!("{out:?}");
    };
    ratios.clone()
}

#[test]
fn a_resize_key_after_the_prefix_moves_a_border_by_five_percent() {
    // The grid is the 98 columns inside the padding: a step of 5% is 4 columns, which move
    // the main border from 49 to 53.
    let mut a = app_with(3, 1);
    let out = at(&mut a, Instant::now(), &[prefix(), shifted('L')]);
    assert_eq!(out, [set(3, 3, ratios(Some(541), &[1000], &[500, 500]))]);
    assert_eq!(rects_of(3, &sent(&out))[0].width, 53);
    // Terminal 2: its left edge is the main border, so L moves it right (terminal 2 shrinks).
    let mut a = app_with(3, 2);
    let out = at(&mut a, Instant::now(), &[prefix(), shifted('L')]);
    assert_eq!(out, [set(3, 3, ratios(Some(541), &[1000], &[500, 500]))]);
    // J on terminal 2 moves the border between 2 and 3 down (the grid is 22 rows high: a
    // step of 5% is one row).
    let r = sent(&at(&mut a, Instant::now(), &[prefix(), shifted('J')]));
    assert_eq!(r.main, Some(500));
    assert!(r.rows[0] > 500, "{r:?}");
    // J on terminal 3: its top edge moves down, terminal 3 shrinks.
    let mut a = app_with(3, 3);
    let r = sent(&at(&mut a, Instant::now(), &[prefix(), shifted('J')]));
    assert!(r.rows[0] > 500, "{r:?}");
    // K and H go the other way.
    let r = sent(&at(&mut a, Instant::now(), &[prefix(), shifted('K')]));
    assert!(r.rows[0] < 500, "{r:?}");
    let mut a = app_with(3, 2);
    let out = at(&mut a, Instant::now(), &[prefix(), shifted('H')]);
    assert_eq!(out, [set(3, 3, ratios(Some(459), &[1000], &[500, 500]))]);
    assert_eq!(rects_of(3, &sent(&out))[0].width, 45);
}

#[test]
fn a_single_terminal_has_nothing_to_resize() {
    let mut a = app_with(1, 1);
    assert!(at(&mut a, Instant::now(), &[prefix(), shifted('L')]).is_empty());
    assert!(a.resize_until.is_none());
    // The key is text, not a swallowed resize key.
    assert_eq!(
        at(&mut a, Instant::now(), &[shifted('L')]),
        [input(31, b"L")]
    );
}

#[test]
fn resize_keys_repeat_without_the_prefix_for_a_second() {
    let mut a = app_with(3, 1);
    let t0 = Instant::now();
    assert_eq!(at(&mut a, t0, &[prefix(), shifted('L')]).len(), 1);
    // Each resize key extends the repeat.
    assert_eq!(at(&mut a, t0 + MS(900), &[shifted('L')]).len(), 1);
    assert_eq!(at(&mut a, t0 + MS(1800), &[shifted('K')]).len(), 0);
    let _ = at(&mut a, t0 + MS(1800), &[shifted('L')]);
    // A second without a resize key ends it: the key is typed into the terminal.
    assert_eq!(
        at(&mut a, t0 + MS(2900), &[shifted('L')]),
        [input(31, b"L")]
    );
    assert_eq!(
        at(&mut a, t0 + MS(2901), &[shifted('L')]),
        [input(31, b"L")]
    );
}

#[test]
fn the_badge_shows_while_repeating_and_goes_with_the_deadline() {
    let mut a = app_with(3, 1);
    let t0 = Instant::now();
    at(&mut a, t0, &[prefix(), shifted('L')]);
    let (_, buf, rows) = render(&a);
    let theme = Theme::default();
    assert!(
        rows[23].contains(" RESIZE  H J K L resize  = reset "),
        "{}",
        rows[23]
    );
    // The badge's first cell, after the bar's padding cell.
    let at = rows[23].find(" RESIZE ").unwrap();
    let badge = u16::try_from(rows[23][..at].chars().count()).unwrap();
    assert_eq!(buf[(badge, 23)].fg, color(theme.warning));
    assert!(
        buf[(badge, 23)]
            .modifier
            .contains(ratatui::style::Modifier::REVERSED)
    );
    assert_eq!(a.wake_deadline(), Some(t0 + Duration::from_secs(1)));
    a.tick(t0 + MS(999));
    assert!(a.resize_until.is_some());
    a.tick(t0 + MS(1000));
    assert!(a.resize_until.is_none() && a.is_dirty());
    let (_, _, rows) = render(&a);
    assert!(!rows[23].contains("RESIZE"), "{}", rows[23]);
}

#[test]
fn another_key_a_paste_or_a_focus_event_ends_the_repeat() {
    let t0 = Instant::now();
    for end in [
        ch('x'),
        ct::Event::Paste("pasted".into()),
        ct::Event::FocusLost,
        prefix(),
    ] {
        let mut a = app_with(3, 1);
        at(&mut a, t0, &[prefix(), shifted('L')]);
        let out = at(&mut a, t0 + MS(100), std::slice::from_ref(&end));
        assert!(a.resize_until.is_none(), "{end:?}");
        // The event itself is handled normally.
        match &end {
            ct::Event::Key(_) if a.armed => {}
            ct::Event::Key(_) => assert_eq!(out, [input(31, b"x")]),
            ct::Event::Paste(_) => assert_eq!(out, [input(31, b"\x1b[200~pasted\x1b[201~")]),
            // A focus event is told to the daemon only.
            _ => assert_eq!(out, [Out::Send(ClientMsg::Focus(false))]),
        }
        a.armed = false;
        assert_eq!(at(&mut a, t0 + MS(200), &[shifted('L')]), [input(31, b"L")]);
    }
}

#[test]
fn the_repeat_holds_at_the_limit_so_the_key_never_reaches_the_terminal() {
    // The main terminal is already as wide as the right-hand ones allow: they keep 11
    // columns, 10 and one more as every track does.
    let mut a = with_ratios(app_with(3, 1), ratios(Some(890), &[1000], &[500, 500]));
    let t0 = Instant::now();
    assert!(at(&mut a, t0, &[prefix(), shifted('L')]).is_empty());
    assert!(a.resize_until.is_some());
    assert!(at(&mut a, t0 + MS(100), &[shifted('L')]).is_empty());
    // The other way still works.
    assert_eq!(at(&mut a, t0 + MS(200), &[shifted('H')]).len(), 1);
}

#[test]
fn the_reset_sends_the_defaults_and_ends_the_repeat() {
    let mut a = with_ratios(app_with(3, 1), ratios(Some(700), &[1000], &[300, 700]));
    let t0 = Instant::now();
    assert_eq!(
        at(&mut a, t0, &[prefix(), ch('=')]),
        [set(3, 3, Ratios::default_for(3))]
    );
    assert!(a.resize_until.is_none());
    // Already the defaults: nothing to send.
    let mut a = app_with(3, 1);
    assert!(at(&mut a, t0, &[prefix(), ch('=')]).is_empty());
    // `=` also works inside the repeat.
    let mut a = with_ratios(app_with(3, 1), ratios(Some(700), &[1000], &[300, 700]));
    at(&mut a, t0, &[prefix(), shifted('L')]);
    assert_eq!(
        at(&mut a, t0 + MS(100), &[ch('=')]),
        [set(3, 3, Ratios::default_for(3))]
    );
}

#[test]
fn a_refused_set_ratios_shows_nothing_but_other_refusals_do() {
    let mut a = app_with(3, 1);
    at(&mut a, Instant::now(), &[prefix(), shifted('L')]);
    a.on_server(ServerMsg::ActionResult(Err(ActionError::LayoutChanged)));
    assert!(a.flash().is_none());
    assert!(a.pending.is_empty());
    at(&mut a, Instant::now(), &[prefix(), ch('t')]);
    a.on_server(ServerMsg::ActionResult(Err(ActionError::NoRoom)));
    assert!(a.flash().is_some());
}

// Drag. The 3-terminal grid in 100x24 is laid out in the 98×22 inset area at (1, 1):
// terminal 1 is columns 1..50 and its gap column is 49, the others are columns 50..99;
// terminal 2 is rows 1..12 and its gap row, the row boundary on the right, is row 11;
// terminal 3's title row is row 12. Row 0, row 23 and columns 0 and 99 are the padding.

/// The rects the panel is laid out in with `ratios`, as the client and the daemon do.
fn rects_of(n: usize, ratios: &Ratios) -> Vec<Rect> {
    layout::panel_rects(
        Rect::new(0, 0, SIZE.0, SIZE.1),
        n,
        ratios,
        deck_core::layout::Gaps::ON,
    )
}

#[test]
fn dragging_the_gap_column_follows_the_pointer_and_never_reaches_a_program() {
    let mut a = app_with(3, 2);
    // Terminal 1's program asked for the mouse.
    let mut f = frame(false, (47, 23), vec![]);
    f.terminal = TerminalId(31);
    f.modes = Modes(Modes::MOUSE_CLICK | Modes::MOUSE_DRAG | Modes::SGR_MOUSE);
    a.on_server(ServerMsg::Frame(f));
    let t0 = Instant::now();
    let (down, drag, up) = (
        ct::MouseEventKind::Down,
        ct::MouseEventKind::Drag,
        ct::MouseEventKind::Up,
    );
    // Press on the first of terminal 1's gap columns, the one with the line.
    assert!(at(&mut a, t0, &[left(down, 49, 5)]).is_empty());
    assert!(a.drag.is_some());
    // The line of the gap is the bar in the accent while dragged, over the grid's rows (the
    // last one holds the badge); the second gap column stays blank.
    let theme = Theme::default();
    let (_, buf, rows) = render(&a);
    for y in 0..23 {
        assert_eq!(buf[(49, y)].symbol(), BAR, "row {y}");
        assert_eq!(buf[(49, y)].fg, color(theme.accent), "row {y}");
        assert_eq!(buf[(50, y)].symbol(), " ", "row {y}");
    }
    assert!(rows[23].contains(" RESIZE "), "{}", rows[23]);
    // The title rows keep their rule.
    assert_eq!(buf[(48, 0)].fg, color(theme.border));
    assert_eq!(buf[(51, 12)].fg, color(theme.border));
    // Moving by 10 cells moves the gap by 10 cells (no jump on the grab): its line, the first
    // of its two columns, lands on the pointer's column, 59.
    let gap = |out: &[Out]| {
        let r = rects_of(3, &sent(out))[0];
        r.x + r.width - 2
    };
    let out = at(&mut a, t0, &[left(drag, 59, 5)]);
    assert_eq!(out, [set(3, 3, ratios(Some(602), &[1000], &[500, 500]))]);
    assert_eq!(gap(&out), 59);
    // Faster than every 33 ms: held back.
    assert!(at(&mut a, t0 + MS(10), &[left(drag, 69, 5)]).is_empty());
    let out = at(&mut a, t0 + MS(40), &[left(drag, 69, 5)]);
    assert_eq!(out, [set(3, 3, ratios(Some(704), &[1000], &[500, 500]))]);
    assert_eq!(gap(&out), 69);
    // The release sends where the pointer ended, even inside the interval.
    let out = at(&mut a, t0 + MS(45), &[left(up, 74, 5)]);
    assert_eq!(out, [set(3, 3, ratios(Some(755), &[1000], &[500, 500]))]);
    assert_eq!(gap(&out), 74);
    assert!(a.drag.is_none());
    // Nothing of it went to the program; the gap is a plain line again.
    let (_, buf, rows) = render(&a);
    assert_eq!(buf[(49, 5)].symbol(), "│");
    assert_eq!(buf[(49, 5)].fg, color(theme.border));
    assert!(!rows[23].contains("RESIZE"), "{}", rows[23]);
}

#[test]
fn a_motion_held_back_by_the_throttle_is_sent_when_its_time_is_over() {
    let mut a = app_with(3, 2);
    let t0 = Instant::now();
    let (down, drag) = (ct::MouseEventKind::Down, ct::MouseEventKind::Drag);
    assert!(at(&mut a, t0, &[left(down, 49, 5)]).is_empty());
    assert_eq!(
        at(&mut a, t0, &[left(drag, 59, 5)]),
        [set(3, 3, ratios(Some(602), &[1000], &[500, 500]))]
    );
    // Too soon: nothing goes, but the pointer stops there and no motion follows. The tick at
    // the end of the throttle's time sends it, and nothing is held after.
    assert!(at(&mut a, t0 + MS(10), &[left(drag, 69, 5)]).is_empty());
    assert_eq!(a.drag_deadline(), Some(t0 + MS(33)));
    assert!(a.wake_deadline().is_some_and(|d| d <= t0 + MS(33)));
    assert!(a.tick(t0 + MS(20)).is_empty());
    assert_eq!(
        a.tick(t0 + MS(33)),
        [set(3, 3, ratios(Some(704), &[1000], &[500, 500]))]
    );
    assert_eq!(a.drag_deadline(), None);
    assert!(a.tick(t0 + MS(80)).is_empty());
    assert!(a.drag.is_some(), "the drag goes on");
}

#[test]
fn a_drag_stops_at_the_minimum_and_a_gap_row_drags_vertically() {
    let mut a = app_with(3, 1);
    let t0 = Instant::now();
    let (down, drag, up) = (
        ct::MouseEventKind::Down,
        ct::MouseEventKind::Drag,
        ct::MouseEventKind::Up,
    );
    // The right-hand terminals keep 12 columns of the 98 (10 and, as every track, the two
    // gap columns): the gap's line stops at column 86.
    at(&mut a, t0, &[left(down, 49, 5)]);
    let out = at(&mut a, t0, &[left(drag, 99, 5)]);
    let r = rects_of(3, &sent(&out));
    assert_eq!((r[0].x + r[0].width - 2, r[1].width), (86, 12));
    at(&mut a, t0, &[left(up, 99, 5)]);

    // Terminal 2's gap row is the boundary above terminal 3.
    let rects = rects_of(3, &Ratios::default_for(3));
    let y = rects[1].y + rects[1].height - 1;
    assert_eq!((y, rects[2].y), (11, 12));
    assert!(at(&mut a, t0, &[left(down, 70, y)]).is_empty());
    // The gap row lands on the pointer's row.
    let gap_row = |out: &[Out]| {
        let r = rects_of(3, &sent(out))[1];
        r.y + r.height - 1
    };
    let out = at(&mut a, t0, &[left(drag, 70, y + 4)]);
    assert_eq!(gap_row(&out), y + 4, "the gap row is under the pointer");
    // Terminal 3 keeps 5 rows (its title row, 3 more and, as every track, one more): the
    // drag stops at row 18 of the 24.
    let out = at(&mut a, t0 + MS(40), &[left(drag, 70, 23)]);
    assert_eq!(gap_row(&out), 18);
    // And terminal 2 keeps 5 too.
    let out = at(&mut a, t0 + MS(80), &[left(up, 70, 0)]);
    assert_eq!(gap_row(&out), 4);
    assert!(a.drag.is_none());
}

#[test]
fn a_dragged_gap_row_is_marked_in_both_looks() {
    let t0 = Instant::now();
    let (down, drag) = (ct::MouseEventKind::Down, ct::MouseEventKind::Drag);
    let theme = Theme::default();
    // Bordered: the rule of the title row under the boundary is in the accent; the gap row
    // stays blank.
    let mut a = app_with(3, 1);
    at(&mut a, t0, &[left(down, 70, 11), left(drag, 70, 14)]);
    assert!(a.drag.is_some());
    let (_, buf, rows) = render(&a);
    assert_eq!(text(&buf, 51, 12, 11), "─ 3 ❯  sh ─");
    assert_eq!(buf[(51, 12)].fg, color(theme.accent));
    assert_eq!(buf[(99, 12)].fg, color(theme.accent));
    assert_eq!(text(&buf, 51, 11, 49), " ".repeat(49));
    // The other title rows and the gap keep their colours.
    assert_eq!(buf[(90, 0)].fg, color(theme.border));
    assert_eq!(buf[(49, 12)].fg, color(theme.border));
    assert!(rows[23].contains(" RESIZE "), "{}", rows[23]);

    // Filled: the gap row is `━` in the accent at once, across the right half and no
    // further; the title rows keep their shades.
    let mut a = filled(app_with(3, 1));
    at(&mut a, t0, &[left(down, 70, 11)]);
    let (_, buf, _) = render(&a);
    for x in 51..100 {
        assert_eq!(buf[(x, 11)].symbol(), "━", "column {x}");
        assert_eq!(buf[(x, 11)].fg, color(theme.accent), "column {x}");
        assert_eq!(buf[(x, 11)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "column {x}");
    }
    for x in [49, 50] {
        assert_eq!(
            buf[(x, 11)].symbol(),
            " ",
            "the gap columns are not dragged"
        );
    }
    at(&mut a, t0, &[left(drag, 70, 14)]);
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 51, 12, 10), "  3 ❯  sh ");
    assert_eq!(buf[(70, 12)].bg, PANEL);
    assert_eq!(buf[(2, 0)].bg, ELEMENT);
    assert_eq!(buf[(51, 0)].bg, PANEL);
    assert_eq!(buf[(49, 5)].symbol(), " ", "the gap is not dragged");

    // Four terminals: the boundary is the gap rows of both terminals of the first row, and
    // the dragged line wins where it crosses the gap columns.
    let mut a = filled(app_with(4, 4));
    at(&mut a, t0, &[left(down, 10, 11), left(drag, 10, 15)]);
    let (_, buf, _) = render(&a);
    for x in 2..100 {
        assert_eq!(buf[(x, 11)].symbol(), "━", "column {x}");
    }
    assert_eq!(buf[(0, 11)].symbol(), " ");
    assert_eq!(buf[(1, 11)].symbol(), " ");
    // The focused terminal keeps its bar on its title row.
    assert_eq!(buf[(51, 12)].symbol(), BAR);
    assert_eq!(buf[(2, 12)].symbol(), " ");
}

#[test]
fn a_dragged_gap_is_the_accent_bar_in_the_filled_look() {
    let t0 = Instant::now();
    let theme = Theme::default();
    let mut a = filled(app_with(4, 1));
    // Where the gap columns cross the gap row.
    at(&mut a, t0, &[left(ct::MouseEventKind::Down, 49, 11)]);
    assert!(
        matches!(a.drag.as_ref().map(|d| d.boundary), Some(Boundary::Col(0))),
        "the gap column wins"
    );
    let (_, buf, _) = render(&a);
    // Every row of the grid but the badge's, the crossing too, in the first gap column; the
    // second stays blank.
    for y in 0..23 {
        assert_eq!(buf[(49, y)].symbol(), BAR, "row {y}");
        assert_eq!(buf[(49, y)].fg, color(theme.accent), "row {y}");
        assert_eq!(buf[(49, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "row {y}");
    }
    assert_eq!(buf[(50, 5)].symbol(), " ");
    // No title row is marked.
    assert_eq!(buf[(10, 12)].bg, PANEL);
    assert_eq!(buf[(60, 12)].bg, PANEL);
}

#[test]
fn only_a_left_press_on_a_gap_column_or_a_gap_row_starts_a_drag() {
    let mut a = app_with(1, 1);
    let t0 = Instant::now();
    let down = ct::MouseEventKind::Down;
    at(&mut a, t0, &[left(down, 49, 5)]);
    assert!(a.drag.is_none(), "one terminal has no gap");

    // The columns beside the gap, the rows beside a gap row, the title rows, the gap beside
    // the sidebar and the grid's last column are no boundary.
    for (x, y) in [
        (48, 5),
        (51, 5),
        (70, 10),
        (70, 12),
        (70, 0),
        (10, 0),
        (0, 5),
        (1, 5),
        (99, 5),
    ] {
        let mut a = app_with(3, 1);
        at(&mut a, t0, &[left(down, x, y)]);
        assert!(a.drag.is_none(), "({x}, {y})");
    }

    let mut a = app_with(3, 1);
    at(
        &mut a,
        t0,
        &[mouse(
            ct::MouseEventKind::Down(ct::MouseButton::Right),
            49,
            5,
        )],
    );
    assert!(a.drag.is_none());
    // Inside a terminal's screen: a click, not a drag.
    at(&mut a, t0, &[left(down, 20, 5)]);
    assert!(a.drag.is_none());
}

#[test]
fn a_lost_release_ends_the_drag_on_motion_a_press_or_an_overlay() {
    let t0 = Instant::now();
    let (down, drag) = (ct::MouseEventKind::Down, ct::MouseEventKind::Drag);
    // Hovering (no button) after a lost release.
    let mut a = app_with(3, 2);
    at(&mut a, t0, &[left(down, 49, 5)]);
    assert!(a.drag.is_some());
    assert!(at(&mut a, t0, &[mouse(ct::MouseEventKind::Moved, 60, 5)]).is_empty());
    assert!(a.drag.is_none());
    assert!(at(&mut a, t0 + MS(100), &[left(drag, 70, 5)]).is_empty());
    // A new press is handled, not eaten: here it focuses terminal 1.
    let mut a = app_with(3, 2);
    at(&mut a, t0, &[left(down, 49, 5)]);
    assert_eq!(
        at(&mut a, t0, &[left(down, 20, 5)]),
        [action(Act::FocusTerminal {
            terminal: TerminalId(31)
        })]
    );
    assert!(a.drag.is_none());
    // An overlay ends it.
    let mut a = app_with(3, 2);
    at(&mut a, t0, &[left(down, 49, 5)]);
    at(&mut a, t0, &[prefix(), ch('?')]);
    assert!(a.drag.is_none());
}

#[test]
fn the_main_gap_highlight_leaves_the_grids_own_gaps_alone() {
    let mut a = app_with(5, 5);
    let t0 = Instant::now();
    // The main gap of 5 terminals is column 49.
    at(&mut a, t0, &[left(ct::MouseEventKind::Down, 49, 5)]);
    assert!(a.drag.is_some());
    let theme = Theme::default();
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(49, 5)].symbol(), BAR);
    assert_eq!(buf[(49, 5)].fg, color(theme.accent));
    // The gap between the grid's columns (x 73: columns of 24 and 25 from x 50) keeps its
    // line and colour.
    assert_eq!(buf[(73, 5)].symbol(), "│");
    assert_eq!(buf[(73, 5)].fg, color(theme.border));
    assert_ne!(buf[(74, 5)].fg, color(theme.accent));
    // And the other way round.
    let mut a = app_with(5, 5);
    at(&mut a, t0, &[left(ct::MouseEventKind::Down, 73, 20)]);
    let (_, buf, _) = render(&a);
    for y in 1..23 {
        assert_eq!(buf[(73, y)].symbol(), BAR, "row {y}");
        assert_eq!(buf[(49, y)].symbol(), "│", "row {y}");
    }
}
