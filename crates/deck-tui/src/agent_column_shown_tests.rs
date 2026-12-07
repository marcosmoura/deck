//! DECK-59 sub-spec 11 in the client: the column's drag, the shown subagent's highlight and
//! the row back to the main conversation.

use std::time::Instant;

use super::*;
use crate::resize::DRAG_EVERY;

/// Two finished subagents (`a1` "first", `a2` "second"), the agent showing `shown`.
fn two(shown: Option<&str>) -> AgentInfo {
    let mut first = sub(1, SubagentStatus::Done, 30, Some(10));
    first.title = Some("first".into());
    first.agent = Some("worker".into());
    let mut second = sub(2, SubagentStatus::Done, 20, Some(5));
    second.title = Some("second".into());
    second.agent = Some("reviewer".into());
    AgentInfo {
        title: Some("Review".into()),
        subagents: Some(vec![first, second]),
        shown: shown.map(Into::into),
        ..AgentInfo::default()
    }
}

fn shown_app(filled_look: bool, shown: Option<&str>) -> App {
    let mut a = app((160, 40), AgentKind::Claude);
    if filled_look {
        a = filled(a);
    }
    a.columns.drawn_ms.set(NOW);
    info(&mut a, two(shown), None);
    a
}

/// The window row of the column row that starts with `start`.
fn row_of(a: &App, start: &str) -> u16 {
    let rows = column_rows(a);
    let y = rows.iter().position(|r| r.starts_with(start));
    u16::try_from(y.unwrap_or_else(|| panic!("no {start:?} in {rows:?}"))).unwrap()
}

#[test]
fn the_back_row_shows_only_while_a_subagent_is_shown_and_asks_for_the_main_agent() {
    let a = shown_app(true, None);
    assert!(column_rows(&a).iter().all(|r| !r.contains("Back to main")));
    let mut a = shown_app(true, Some("a1"));
    let rows = column_rows(&a);
    // Under the title, then a blank, then the sections.
    assert_eq!(rows[1], "Review");
    assert_eq!(rows[2], "← Back to main");
    assert_eq!(rows[3], "");
    assert_eq!(rows[4], "▼ Subagents");
    let (_, buf, _) = render(&a);
    let accent = a.surface().accent();
    assert_eq!((buf[(122, 2)].fg, buf[(124, 2)].fg), (accent, accent));
    // The header hover, and a click asks for the main agent without focusing.
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 2)]);
    assert_eq!(a.columns.hover, Some((T, Hit::Back)));
    assert_eq!(render(&a).1[(121, 2)].bg, ELEMENT);
    let mut view = a.mirror.view().unwrap().clone();
    view.projects[0].panels[0].focused_terminal = None;
    a.on_server(ServerMsg::SessionView(view));
    let down = left(ct::MouseEventKind::Down, 126, 2);
    let up = left(ct::MouseEventKind::Up, 126, 2);
    assert_eq!(
        run(&mut a, &[down, up]),
        [action(Act::ShowMainAgent { terminal: T })]
    );
    // A fixed row: it stays while the rest scrolls.
    let mut a = shown_app(true, Some("a1"));
    let mut many = two(Some("a1"));
    let list: Vec<Subagent> = (1..=20)
        .map(|n| sub(n, SubagentStatus::Done, 100, Some(50)))
        .collect();
    many.subagents = Some(list);
    info(&mut a, many, None);
    a.columns.set_expanded(T, true);
    for _ in 0..40 {
        run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 130, 20)]);
    }
    assert!(a.columns.scrolled(T) > 0);
    assert_eq!(
        column_rows(&a)[2],
        "← Back to main",
        "{:?}",
        column_rows(&a)
    );
    let view = a.mirror.active_panel().unwrap().terminals[0].clone();
    let column = Rect::new(120, 0, 40, 40);
    assert_eq!(hit_at(&a, &view, column, 2), Some(Hit::Back));
}

#[test]
fn the_shown_subagents_three_rows_are_the_selected_row_in_both_looks() {
    // Filled: the `selected` shade from the column's first cell, its bar there in accent.
    let a = shown_app(true, Some("a1"));
    let y = row_of(&a, "✓ 1: first");
    let (_, buf, _) = render(&a);
    let selected = a.surface().shade(Shade::Selected);
    for dy in 0..3 {
        assert_eq!(buf[(120, y + dy)].symbol(), crate::surface::BAR, "row {dy}");
        assert_eq!(buf[(120, y + dy)].fg, a.surface().accent());
        assert_eq!(buf[(130, y + dy)].bg, selected, "row {dy}");
        assert_eq!(buf[(157, y + dy)].bg, selected, "to the text's end");
    }
    // The rows' own colours stay: the title in the text colour, the details muted.
    assert_eq!(buf[(124, y)].fg, ratatui::style::Color::Reset);
    assert_eq!(buf[(124, y + 1)].fg, a.surface().muted());
    // The other subagent is not selected.
    let other = row_of(&a, "✓ 2: second");
    assert_eq!(buf[(130, other)].bg, PANEL);
    // Bordered: the band after the border's line, which stays.
    let a = shown_app(false, Some("a1"));
    let y = row_of(&a, "✓ 1: first");
    let (_, buf, _) = render(&a);
    let band = crate::draw::selection(&a.theme, ratatui::style::Style::new());
    let marked = |c: &ratatui::buffer::Cell| match band.bg {
        Some(bg) => c.bg == bg,
        None => c.modifier.contains(Modifier::REVERSED),
    };
    assert_eq!(buf[(120, y)].symbol(), "│");
    for dy in 0..3 {
        assert!(marked(&buf[(121, y + dy)]), "row {dy}");
        assert!(marked(&buf[(130, y + dy)]), "row {dy}");
    }
    assert!(!marked(&buf[(130, row_of(&a, "✓ 2: second"))]));
}

#[test]
fn a_shown_subagent_folded_into_more_joins_the_short_list() {
    let list: Vec<Subagent> = (1..=9)
        .map(|n| sub(n, SubagentStatus::Done, 100 - n as u64, Some(10)))
        .collect();
    let mut a = filled(app((160, 40), AgentKind::Claude));
    a.columns.drawn_ms.set(NOW);
    let info_with = |shown: Option<&str>| AgentInfo {
        subagents: Some(list.clone()),
        shown: shown.map(Into::into),
        ..AgentInfo::default()
    };
    info(&mut a, info_with(None), None);
    let rows = column_rows(&a);
    assert!(rows.iter().all(|r| !r.starts_with("✓ 1:")));
    assert!(rows.iter().any(|r| r == "  2 more…"));
    // Shown, the oldest is an eighth row, highlighted, and one fewer is folded.
    info(&mut a, info_with(Some("a1")), None);
    let rows = column_rows(&a);
    assert!(
        rows.iter().any(|r| r.starts_with("✓ 1: subagent")),
        "{rows:?}"
    );
    assert!(rows.iter().any(|r| r == "  1 more…"), "{rows:?}");
    let y = row_of(&a, "✓ 1: subagent");
    assert_eq!(
        render(&a).1[(130, y)].bg,
        a.surface().shade(Shade::Selected)
    );
}

fn press(a: &mut App, x: u16, now: Instant) -> Vec<Out> {
    a.on_event(left(ct::MouseEventKind::Down, x, 10), now)
}

fn drag_to(a: &mut App, x: u16, now: Instant) -> Vec<Out> {
    a.on_event(left(ct::MouseEventKind::Drag, x, 10), now)
}

fn width(width: u16) -> Out {
    action(Act::SetAgentSidebarWidth { terminal: T, width })
}

#[test]
fn a_drag_on_the_left_padding_sets_the_width_throttled_and_clamped() {
    let mut a = shown_app(true, None);
    let t0 = Instant::now();
    // A press on the padding: the drag, nothing focused or sent to a program.
    assert!(press(&mut a, 121, t0).is_empty());
    assert!(a.column_drag.is_some());
    // The left edge follows the pointer: the column reaches the window's right edge (160).
    assert_eq!(drag_to(&mut a, 100, t0), [width(60)]);
    // Too soon: held, applied when the throttle's time is over, with no other motion.
    assert!(drag_to(&mut a, 110, t0 + Duration::from_millis(5)).is_empty());
    assert_eq!(a.drag_deadline(), Some(t0 + DRAG_EVERY));
    assert_eq!(a.tick(t0 + DRAG_EVERY), [width(50)]);
    // Clamped to the bounds: what leaves the terminal its 80 columns (78 of its 158), 24 at
    // least.
    let later = t0 + 3 * DRAG_EVERY;
    assert_eq!(drag_to(&mut a, 10, later), [width(78)]);
    assert_eq!(drag_to(&mut a, 150, later + DRAG_EVERY), [width(24)]);
    // The release ends it on the pointer, and reaches no program.
    let up = a.on_event(
        left(ct::MouseEventKind::Up, 130, 10),
        later + 2 * DRAG_EVERY,
    );
    assert_eq!(up, [width(30)]);
    assert!(a.column_drag.is_none());
    // A press off the padding is no drag.
    assert!(!press(&mut a, 126, later + 3 * DRAG_EVERY).contains(&width(30)));
    assert!(a.column_drag.is_none());
}

#[test]
fn a_held_motion_is_dropped_when_the_terminal_has_no_room_for_a_column() {
    let mut a = shown_app(true, None);
    let t0 = Instant::now();
    press(&mut a, 121, t0);
    assert_eq!(drag_to(&mut a, 100, t0), [width(60)]);
    assert!(drag_to(&mut a, 110, t0 + Duration::from_millis(5)).is_empty());
    assert_eq!(a.drag_deadline(), Some(t0 + DRAG_EVERY));
    // The window narrows under the drag: no width fits, so the held motion goes and no
    // deadline stays due.
    let mut view = a.mirror.view().unwrap().clone();
    view.layout_viewport = Some((100, 40));
    a.on_server(ServerMsg::SessionView(view));
    assert!(a.tick(t0 + DRAG_EVERY).is_empty());
    assert_eq!(a.drag_deadline(), None);
}

#[test]
fn the_left_padding_shows_the_resize_mark_on_hover_and_while_dragged() {
    let mut a = shown_app(true, None);
    let accent = a.surface().accent();
    let marked = |a: &App| {
        let (_, buf, _) = render(a);
        // From below the title (row 2) to the bottom.
        (buf[(120, 1)].symbol() != "│")
            && (2..40).all(|y| buf[(120, y)].symbol() == "│" && buf[(120, y)].fg == accent)
    };
    assert!(!marked(&a));
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 121, 10)]);
    assert_eq!(a.columns.edge, Some(T));
    assert!(marked(&a));
    // On the edge, the row under it is not lit (here a subagent's row, which would be).
    let y = row_of(&a, "✓ 2: second");
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 121, y)]);
    assert_eq!(a.columns.hover, None);
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, y)]);
    assert_eq!(a.columns.hover, Some((T, Hit::Subagent("a2".into()))));
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 10)]);
    assert!(!marked(&a));
    // While a drag runs, wherever the pointer is.
    let t0 = Instant::now();
    press(&mut a, 120, t0);
    drag_to(&mut a, 60, t0);
    assert!(marked(&a));
    // It wins over the shown subagent's bar.
    let mut b = shown_app(true, Some("a1"));
    let y = row_of(&b, "✓ 1: first");
    run(&mut b, &[mouse(ct::MouseEventKind::Moved, 120, 10)]);
    assert_eq!(render(&b).1[(120, y)].symbol(), "│");
}

#[test]
fn the_dragged_width_from_the_view_carves_every_column() {
    let mut a = shown_app(true, None);
    let mut view = a.mirror.view().unwrap().clone();
    view.agent_sidebar_width = Some(52);
    a.on_server(ServerMsg::SessionView(view));
    let grid = crate::grid::Grid::of(&a).unwrap();
    assert_eq!(grid.column(0).map(|c| (c.x, c.width)), Some((108, 52)));
    // One that no longer fits in a narrower window: no column.
    let mut view = a.mirror.view().unwrap().clone();
    view.agent_sidebar_width = Some(80);
    view.layout_viewport = Some((150, 40));
    a.on_server(ServerMsg::SessionView(view));
    assert_eq!(crate::grid::Grid::of(&a).unwrap().column(0), None);
}
