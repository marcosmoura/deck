//! The floating bar: when it shows, what it shows in both looks, where it sits and what it
//! covers, and the sidebar header's session name and exited note.

use std::time::{Duration, Instant};

use deck_core::config::Config;
use deck_core::model::{SessionView, TerminalId};
use deck_core::protocol::{ClientMsg, Modes, NoticeLevel, ServerMsg};
use ratatui::crossterm::event as ct;
use ratatui::layout::Position;
use ratatui::style::{Color, Modifier};

use crate::app::{App, Out};
use crate::bar::{SCROLL_HINTS, cut};
use crate::draw::{color, width};
use crate::grid_tests::{ELEMENT, app_with, ch, filled, mouse, prefix, render, run, text};
use crate::mirror::tests::{frame, mockup};

const LEFT: ct::MouseButton = ct::MouseButton::Left;
/// The window's last row.
const LAST: usize = 23;
/// `mock.py`'s `MUTED` for its terminal, and the text colour: the default foreground.
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);
const TEXT: Color = Color::Reset;

/// The 100×24 window of the grid tests: no sidebar, so the panel area is the window. The
/// bordered look.
fn plain() -> App {
    app_with(1, 1)
}

fn notice(a: &mut App, text: &str, level: NoticeLevel) {
    a.on_server(ServerMsg::Notice {
        level,
        text: text.into(),
    });
}

/// The resize repeat is on: the bar shows `RESIZE` and its keys.
fn resizing(a: &mut App) {
    a.resize_until = Some(Instant::now() + Duration::from_secs(60));
}

#[test]
fn no_bar_when_nothing_is_going_on() {
    let a = plain();
    assert!(a.bar().is_none());
    let (_, _, rows) = render(&a);
    assert!(!rows[LAST].contains("PREFIX"));
}

#[test]
fn the_prefix_bar_is_centered_and_shows_the_cancel_and_help_hints() {
    let mut a = plain();
    run(&mut a, &[prefix()]);
    let (_, buf, rows) = render(&a);
    // Two columns, `PREFIX`, two columns, `esc cancel  ? commands`, two columns: 34 cells.
    let cells = "  PREFIX  esc cancel  ? commands  ";
    assert_eq!(width(cells), 34);
    assert_eq!(a.bar().unwrap().rect.width, 34);
    // 100 - 34 = 66: 33 cells on each side.
    let x: u16 = 33;
    assert_eq!(a.bar().unwrap().rect.x, x);
    assert_eq!(text(&buf, x, 23, 34), cells);
    // The bordered look: the name in warning, reversed through the column on each of its
    // sides. The key: bold. The label: muted. All on the status background.
    for at in x + 1..x + 9 {
        assert_eq!(buf[(at, 23)].fg, color(a.theme.warning), "{at}");
        assert!(buf[(at, 23)].modifier.contains(Modifier::REVERSED), "{at}");
    }
    for at in [x, x + 9] {
        assert!(!buf[(at, 23)].modifier.contains(Modifier::REVERSED), "{at}");
    }
    let key = &buf[(x + 10, 23)];
    assert_eq!(key.symbol(), "e");
    assert!(key.modifier.contains(Modifier::BOLD));
    assert_eq!(key.fg, color(a.theme.status_fg));
    assert_eq!(buf[(x + 14, 23)].fg, color(a.theme.muted));
    for at in x..x + 34 {
        assert_eq!(buf[(at, 23)].bg, color(a.theme.status_bg), "{at}");
    }
    // Escape ends it: the bar is gone on the next frame.
    run(
        &mut a,
        &[ct::Event::Key(ct::KeyEvent::new(
            ct::KeyCode::Esc,
            ct::KeyModifiers::NONE,
        ))],
    );
    assert!(a.bar().is_none());
    let (_, _, rows_after) = render(&a);
    assert!(rows[LAST].contains("PREFIX"));
    assert!(!rows_after[LAST].contains("PREFIX"), "{}", rows_after[LAST]);
}

#[test]
fn the_filled_look_has_the_name_in_accent_text_on_the_element_shade() {
    let mut a = filled(plain());
    run(&mut a, &[prefix()]);
    let (_, buf, _) = render(&a);
    // The same cells as the bordered look.
    let x: u16 = 33;
    assert_eq!(
        a.bar().unwrap().rect,
        ratatui::layout::Rect::new(x, 23, 34, 1)
    );
    assert_eq!(text(&buf, x, 23, 34), "  PREFIX  esc cancel  ? commands  ");
    for at in x..x + 34 {
        assert_eq!(buf[(at, 23)].bg, ELEMENT, "{at}");
        assert!(!buf[(at, 23)].modifier.contains(Modifier::REVERSED), "{at}");
    }
    assert_ne!(buf[(x - 1, 23)].bg, ELEMENT);
    assert_ne!(buf[(x + 34, 23)].bg, ELEMENT);
    // The name: bold, in accent, with no fill.
    for at in x + 2..x + 8 {
        assert_eq!(buf[(at, 23)].fg, color(a.theme.accent), "{at}");
        assert!(buf[(at, 23)].modifier.contains(Modifier::BOLD), "{at}");
    }
    // Each hint: its key bold in the text colour, its label muted and not bold.
    for (at, symbol) in [(x + 10, "e"), (x + 22, "?")] {
        let key = &buf[(at, 23)];
        assert_eq!((key.symbol(), key.fg), (symbol, TEXT));
        assert!(key.modifier.contains(Modifier::BOLD));
    }
    for (at, symbol) in [(x + 14, "c"), (x + 24, "c")] {
        let label = &buf[(at, 23)];
        assert_eq!((label.symbol(), label.fg), (symbol, MUTED));
        assert!(!label.modifier.contains(Modifier::BOLD));
    }
}

#[test]
fn the_prefix_bar_leaves_the_help_hint_out_when_help_is_unbound() {
    let mut config = Config::default();
    config.keys.remove("help");
    let mut a = plain();
    a.apply_config(config);
    run(&mut a, &[prefix()]);
    let (_, _, rows) = render(&a);
    // The default config brings the sidebar: the bar is centred in what is left.
    assert_eq!(a.bar().unwrap().rect.width, 22);
    assert!(
        rows[LAST].contains("  PREFIX  esc cancel  "),
        "{}",
        rows[LAST]
    );
    assert!(!rows[LAST].contains("commands"), "{}", rows[LAST]);
}

#[test]
fn each_state_has_its_name_and_hints_and_the_precedence_holds() {
    let text = |a: &App| render(a).2[LAST].clone();
    let mut a = plain();
    // Resize repeat.
    resizing(&mut a);
    assert!(
        text(&a).contains("  RESIZE  H J K L resize  = reset  "),
        "{}",
        text(&a)
    );
    // Scroll mode over the repeat.
    a.scroll_mode = Some(TerminalId(31));
    assert!(
        text(&a).contains("  SCROLL  q exit  v select  / search  y copy  "),
        "{}",
        text(&a)
    );
    assert!(!text(&a).contains("RESIZE"));
    // The sidebar focus over scroll mode? No: scroll mode comes first.
    a.sidebar_focus = true;
    assert!(text(&a).contains("  SCROLL  "), "{}", text(&a));
    a.scroll_mode = None;
    assert!(text(&a).contains("  SIDEBAR  ↑↓ move"), "{}", text(&a));
    assert!(!text(&a).contains("RESIZE"));
    // The prefix over everything but the separator drag.
    a.armed = true;
    assert!(text(&a).contains("  PREFIX  esc cancel"), "{}", text(&a));
    a.armed = false;
    a.sidebar_focus = false;
    a.resize_until = None;
    assert!(a.bar().is_none());
}

#[test]
fn a_scrolled_back_terminal_shows_its_position_muted_after_the_name() {
    for shaded in [false, true] {
        let mut a = if shaded { filled(plain()) } else { plain() };
        let mut f = frame(true, (98, 22), vec![]);
        f.terminal = TerminalId(31);
        f.display_offset = 120;
        f.history = 4096;
        a.on_server(ServerMsg::Frame(f));
        // The wheel alone shows nothing.
        assert!(a.bar().is_none());
        a.scroll_mode = Some(TerminalId(31));
        let (_, buf, rows) = render(&a);
        // The position is two columns after the name, and the hints two columns after it.
        assert!(
            rows[LAST].contains("  SCROLL  120/4096  q exit  v select  / search  y copy  "),
            "{}",
            rows[LAST]
        );
        let at = u16::try_from(rows[LAST].chars().position(|c| c == '1').unwrap()).unwrap();
        let muted = if shaded { MUTED } else { color(a.theme.muted) };
        assert_eq!(buf[(at, 23)].fg, muted, "filled: {shaded}");
        assert!(!buf[(at, 23)].modifier.contains(Modifier::BOLD));
    }
}

#[test]
fn a_message_never_shows_in_the_bar_and_opens_none() {
    let mut a = plain();
    notice(&mut a, "config reloaded", NoticeLevel::Info);
    a.set_flash("copied 3 lines".into(), Instant::now(), false);
    // Alone, a message is a toast and there is no bar.
    assert!(a.bar().is_none());
    let (_, _, rows) = render(&a);
    assert_eq!(rows[LAST].trim(), "", "{}", rows[LAST]);
    assert!(rows[2].contains("config reloaded") && rows[5].contains("copied 3 lines"));
    // With a mode the hints stay as they are.
    run(&mut a, &[prefix()]);
    let (_, buf, rows) = render(&a);
    assert_eq!(text(&buf, 33, 23, 34), "  PREFIX  esc cancel  ? commands  ");
    assert!(!rows[LAST].contains("config") && !rows[LAST].contains("copied"));
    // An unbound key after the prefix: its message is a toast, and the bar goes with the
    // prefix.
    run(&mut a, &[ch('z')]);
    assert!(a.bar().is_none());
    assert_eq!(a.flash().unwrap().text, "no binding for z");
    let (_, _, rows) = render(&a);
    assert_eq!(rows[LAST].trim(), "", "{}", rows[LAST]);
    assert!(rows[5].contains("no binding for z"), "{}", rows[5]);
}

#[test]
fn the_bar_is_centered_with_the_odd_remainder_on_the_right() {
    // 35 cells: `(100 - 35) / 2` on the left, one more on the right.
    let mut a = plain();
    resizing(&mut a);
    let rect = a.bar().unwrap().rect;
    assert_eq!((rect.x, rect.y, rect.width), (32, 23, 35));
    // 34 cells: 33 on each side.
    let mut a = plain();
    a.armed = true;
    let rect = a.bar().unwrap().rect;
    assert_eq!((rect.x, rect.y, rect.width), (33, 23, 34));
}

#[test]
fn a_bar_too_wide_is_cut_with_an_ellipsis_and_stays_in_the_panel_area() {
    let mut a = crate::app::App::new(&Config::default(), (50, 10), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    // The sidebar takes 29 columns: the panel area is 21 wide.
    a.scroll_mode = Some(TerminalId(4));
    let bar = a.bar().unwrap();
    assert_eq!(bar.rect.width, 21);
    assert_eq!(bar.rect.x, 29);
    let (_, buf, _) = render(&a);
    let last = text(&buf, 29, 9, 21);
    assert_eq!(last, "  SCROLL  q exit  …  ");
    assert_eq!(width(&last), 21);
}

#[test]
fn cutting_keeps_the_ellipsis_in_the_last_cell() {
    let style = ratatui::style::Style::new();
    let segments = vec![("abc".to_string(), style), ("defg".to_string(), style)];
    let text = |segments: Vec<(String, ratatui::style::Style)>| -> String {
        segments.into_iter().map(|(t, _)| t).collect()
    };
    assert_eq!(text(cut(segments.clone(), 7)), "abcdefg");
    assert_eq!(text(cut(segments.clone(), 6)), "abcde…");
    // The room ends where a segment does: the last cell gives way.
    assert_eq!(text(cut(segments.clone(), 3)), "ab…");
    assert_eq!(text(cut(segments.clone(), 0)), "");
    assert_eq!(SCROLL_HINTS.len(), 4);
}

#[test]
fn the_bar_is_not_drawn_while_an_overlay_is_open_whatever_message_is_live() {
    // A dialog: no bar even with a mode and a message.
    let mut a = plain();
    run(&mut a, &[prefix(), ch('R')]);
    assert!(
        matches!(a.modal, Some(crate::modal::Modal::Prompt(_))),
        "{:?}",
        a.modal
    );
    notice(&mut a, "oops", NoticeLevel::Warning);
    a.armed = true;
    assert!(a.bar().is_none());

    // The command palette: the mode's bar is gone, and a message does not bring one back.
    let mut a = plain();
    run(&mut a, &[prefix(), ch('?')]);
    assert!(a.overlay_open());
    a.armed = true;
    a.scroll_mode = Some(TerminalId(31));
    assert!(a.bar().is_none());
    notice(&mut a, "hello", NoticeLevel::Info);
    assert!(a.bar().is_none());
    let (_, buf, rows) = render(&a);
    assert!(!rows[LAST].contains("hello"), "{}", rows[LAST]);
    assert!(!rows[LAST].contains("PREFIX"), "{}", rows[LAST]);
    // The message is a toast over the overlay.
    assert_eq!(text(&buf, 87, 2, 11), "┃  hello  ┃");

    // The session picker and the new-panel dialog are overlays too.
    let mut a = plain();
    a.armed = true;
    a.open_picker();
    assert!(a.bar().is_none());
    let mut a = plain();
    a.armed = true;
    a.open_new_menu(
        Some(deck_core::model::ProjectId(1)),
        std::time::Instant::now(),
    );
    assert!(a.menu.is_some());
    assert!(a.bar().is_none());
}

/// Enters scroll mode and opens its search prompt with `query` typed.
fn searching(a: &mut App, query: &str) {
    run(a, &[prefix(), ch('v'), ch('/')]);
    let typed: Vec<ct::Event> = query.chars().map(ch).collect();
    run(a, &typed);
    assert!(a.search.prompt.is_some());
}

#[test]
fn the_search_prompt_shows_the_query_after_a_muted_sign_in_a_bar_thirty_wide() {
    for shaded in [false, true] {
        let mut a = if shaded { filled(plain()) } else { plain() };
        searching(&mut a, "err");
        let rect = a.bar().unwrap().rect;
        assert_eq!((rect.x, rect.y, rect.width), (35, 23, 30));
        let (_, buf, _) = render(&a);
        assert_eq!(text(&buf, 35, 23, 30), format!("  /err█{}", " ".repeat(23)));
        let (muted, query, bg) = if shaded {
            (MUTED, TEXT, ELEMENT)
        } else {
            (
                color(a.theme.muted),
                color(a.theme.status_fg),
                color(a.theme.status_bg),
            )
        };
        assert_eq!(buf[(37, 23)].fg, muted, "filled: {shaded}");
        assert_eq!(buf[(38, 23)].fg, query, "filled: {shaded}");
        assert_eq!(buf[(41, 23)].fg, color(a.theme.accent));
        for at in 35..65 {
            assert_eq!(buf[(at, 23)].bg, bg, "{at}");
        }
        // A longer query widens the bar, which stays centred.
        let mut a = plain();
        searching(&mut a, &"x".repeat(40));
        let rect = a.bar().unwrap().rect;
        assert_eq!((rect.x, rect.width), (27, 46));
        let (_, buf, _) = render(&a);
        assert_eq!(text(&buf, 27, 23, 46), format!("  /{}█  ", "x".repeat(40)));
    }
}

#[test]
fn the_cursor_is_hidden_under_the_bar() {
    let mut a = plain();
    let mut f = frame(true, (98, 24), vec![]);
    f.terminal = TerminalId(31);
    f.cursor.row = 23;
    f.cursor.col = 50;
    f.cursor.visible = true;
    a.on_server(ServerMsg::Frame(f));
    let (mut t, _, _) = render(&a);
    // The screen starts after the two gap columns beside the sidebar.
    t.backend_mut()
        .assert_cursor_position(Position::new(52, 23));
    resizing(&mut a);
    let (mut t, _, _) = render(&a);
    t.backend_mut().assert_cursor_position(Position::new(0, 0));
}

fn reporting(a: &mut App) {
    let mut f = frame(true, (100, 24), vec![]);
    f.terminal = TerminalId(31);
    f.modes = Modes(Modes::MOUSE_CLICK | Modes::MOUSE_MOTION | Modes::SGR_MOUSE);
    a.on_server(ServerMsg::Frame(f));
}

#[test]
fn mouse_events_on_the_bar_reach_no_program_and_start_nothing() {
    let mut a = plain();
    reporting(&mut a);
    let now = Instant::now();
    // Without a bar the press goes to the program.
    let outs = a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 50, 23), now);
    assert!(
        matches!(outs.as_slice(), [Out::Send(ClientMsg::Input { .. })]),
        "{outs:?}"
    );
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), 50, 23), now);
    resizing(&mut a);
    let rect = a.bar().unwrap().rect;
    let (x, y) = (rect.x + 3, rect.y);
    for kind in [
        ct::MouseEventKind::Down(LEFT),
        ct::MouseEventKind::Moved,
        ct::MouseEventKind::ScrollUp,
        ct::MouseEventKind::ScrollDown,
    ] {
        assert!(a.on_event(mouse(kind, x, y), now).is_empty(), "{kind:?}");
    }
    // Beside the bar the program still hears the press.
    let outs = a.on_event(mouse(ct::MouseEventKind::Down(LEFT), rect.x - 1, y), now);
    assert!(
        matches!(outs.as_slice(), [Out::Send(ClientMsg::Input { .. })]),
        "{outs:?}"
    );
    // A release on the bar still reaches the program that took the press.
    let outs = a.on_event(mouse(ct::MouseEventKind::Up(LEFT), x, y), now);
    assert!(
        matches!(outs.as_slice(), [Out::Send(ClientMsg::Input { .. })]),
        "{outs:?}"
    );

    // A program with no mouse reporting would get a selection: not on the bar.
    let mut a = plain();
    resizing(&mut a);
    let rect = a.bar().unwrap().rect;
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), rect.x + 3, 23), now);
    assert!(a.text_sel.is_none());
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), rect.x - 1, 23), now);
    assert!(a.text_sel.is_some());
}

#[test]
fn a_selection_in_progress_continues_across_the_bar() {
    let mut a = plain();
    let now = Instant::now();
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 10, 5), now);
    assert!(a.text_sel.is_some());
    resizing(&mut a);
    let rect = a.bar().unwrap().rect;
    a.on_event(mouse(ct::MouseEventKind::Drag(LEFT), rect.x + 3, 23), now);
    let sel = a.text_sel.as_ref().unwrap();
    // The screen's column is the window's less the two gap columns beside the sidebar.
    assert_eq!((sel.head.col, sel.head.row), (rect.x + 3 - 2, 23));
}

#[test]
fn a_border_drag_shows_the_resize_bar_without_hints_and_crosses_the_bar() {
    let mut a = app_with(3, 1);
    let now = Instant::now();
    // The border between the big terminal and the other two.
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 49, 5), now);
    assert!(a.drag.is_some());
    let (_, buf, rows) = render(&a);
    // The name alone, with two columns on each side.
    assert_eq!(a.bar().unwrap().rect.width, 10);
    assert_eq!(text(&buf, 45, 23, 10), "  RESIZE  ");
    assert!(!rows[LAST].contains("resize"), "{}", rows[LAST]);
    // The drag goes on over the bar's row and ends with the release.
    let rect = a.bar().unwrap().rect;
    a.on_event(mouse(ct::MouseEventKind::Drag(LEFT), rect.x + 2, 23), now);
    assert!(a.drag.is_some());
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), rect.x + 2, 23), now);
    assert!(a.drag.is_none());
    assert!(a.bar().is_none());
}

#[test]
fn the_separator_drag_shows_the_width_in_the_name() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    let now = Instant::now();
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 28, 5), now);
    a.on_event(mouse(ct::MouseEventKind::Drag(LEFT), 40, 5), now);
    let (_, _, rows) = render(&a);
    assert!(rows[LAST].contains("  SIDEBAR 40  "), "{}", rows[LAST]);
    assert!(!rows[LAST].contains("esc"), "{}", rows[LAST]);
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), 40, 5), now);
    assert!(a.bar().is_none());
}

fn sidebar_app(name: &str, view: SessionView) -> App {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    let mut view = view;
    view.name = name.into();
    a.on_server(ServerMsg::SessionView(view));
    a
}

#[test]
fn the_header_shows_the_session_name_and_a_rename_updates_it_at_once() {
    let mut a = sidebar_app("work", mockup());
    let (_, buf, rows) = render(&a);
    // The header is on row 1, under the sidebar's padding row.
    assert_eq!(rows[0][..28].trim(), "", "{}", rows[0]);
    assert!(rows[1].starts_with("  «  work "), "{}", rows[1]);
    assert_eq!(buf[(5, 1)].fg, color(a.theme.accent));
    assert!(buf[(5, 1)].modifier.contains(Modifier::BOLD));
    assert!(rows[1].contains("+  New space"));
    let mut view = mockup();
    view.name = "play".into();
    a.on_server(ServerMsg::SessionView(view));
    let (_, _, rows) = render(&a);
    assert!(rows[1].starts_with("  «  play "), "{}", rows[1]);
    // A long name is cut before the chip.
    let a = sidebar_app(
        "a-session-name-that-is-far-too-long-for-the-header",
        mockup(),
    );
    let (_, _, rows) = render(&a);
    assert!(rows[1].contains("… "), "{}", rows[1]);
    assert!(rows[1].contains("+  New space"), "{}", rows[1]);
    // Before the first session view the title is empty.
    let a = App::new(&Config::default(), (100, 24), &[]);
    let (_, _, rows) = render(&a);
    for row in &rows[..2] {
        assert!(!row.contains("Spaces"), "{row}");
    }
}

#[test]
fn a_kept_exited_terminal_alone_in_its_panel_notes_its_code_in_the_sidebar_row() {
    let mut view = mockup();
    view.projects[0].panels[0].terminals[0].keep = true;
    view.projects[0].panels[0].terminals[0].exit_status = Some(143);
    let a = sidebar_app("main", view);
    let (_, buf, rows) = render(&a);
    let row = rows.iter().find(|r| r.contains("editor")).unwrap();
    assert!(row.contains("editor · exited 143"), "{row}");
    let y = rows.iter().position(|r| r.contains("exited 143")).unwrap();
    let at = rows[y].chars().position(|c| c == '·').unwrap();
    let cell = &buf[(u16::try_from(at).unwrap(), u16::try_from(y).unwrap())];
    // The active row has the reversed band: the note keeps the row's text colour.
    assert_eq!(cell.fg, color(a.theme.sidebar_fg));
    // The name is cut first when the room is short.
    let mut view = mockup();
    view.projects[0].panels[0].name = "a-long-panel-name-for-the-row".into();
    view.projects[0].panels[0].terminals[0].keep = true;
    view.projects[0].panels[0].terminals[0].exit_status = Some(1);
    let a = sidebar_app("main", view);
    let (_, _, rows) = render(&a);
    let row = rows.iter().find(|r| r.contains("exited 1")).unwrap();
    assert!(row.contains("… · exited 1"), "{row}");
    // A panel of two terminals, or a running one, has no note.
    let a = sidebar_app("main", mockup());
    let (_, _, rows) = render(&a);
    assert!(!rows.iter().any(|r| r.contains("exited")));
}
