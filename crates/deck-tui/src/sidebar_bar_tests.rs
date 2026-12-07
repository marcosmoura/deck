//! The sidebar's header and bottom bar: the `New space` chip at the top, the `New` and
//! `Resume` chips at the bottom, the hover state and the redraw rule.

use std::path::PathBuf;
use std::time::Instant;

use deck_core::agents::{AgentKind, AgentSource, AgentState, AgentStatus};
use deck_core::config::Config;
use deck_core::model::{PanelId, ProjectId, SessionView};
use deck_core::protocol::{ClientMsg, Modes, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::style::Modifier;

use crate::app::{App, Out};
use crate::draw::{color, draw};
use crate::mirror::tests::{frame, mockup, panel, project};
use crate::modal::Modal;
use crate::sidebar::{Hover, Sel};

fn app_at(size: (u16, u16), sidebar_width: u16, view: SessionView) -> App {
    let config = Config {
        sidebar_width,
        ..Config::default()
    };
    let mut app = App::new(&config, size, &[])
        .with_dirs(PathBuf::from("/work/proj"), Some(PathBuf::from("/home/me")));
    app.on_server(ServerMsg::SessionView(view));
    if let Some(terminal) = app.mirror.focused_id() {
        let mut f = frame(true, (40, 10), vec![]);
        f.terminal = terminal;
        app.on_server(ServerMsg::Frame(f));
    }
    app
}

fn app() -> App {
    app_at((100, 24), 28, mockup())
}

fn mouse(kind: ct::MouseEventKind, column: u16, row: u16) -> ct::Event {
    ct::Event::Mouse(ct::MouseEvent {
        kind,
        column,
        row,
        modifiers: ct::KeyModifiers::NONE,
    })
}

const LEFT: ct::MouseButton = ct::MouseButton::Left;

fn moved(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    a.on_event(
        mouse(ct::MouseEventKind::Moved, column, row),
        Instant::now(),
    )
}

fn click(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    let now = Instant::now();
    let mut outs = a.on_event(mouse(ct::MouseEventKind::Down(LEFT), column, row), now);
    outs.extend(a.on_event(mouse(ct::MouseEventKind::Up(LEFT), column, row), now));
    outs
}

fn draw_app(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn row_text(buf: &Buffer, y: u16, width: u16) -> String {
    (0..width).map(|x| buf[(x, y)].symbol()).collect()
}

/// The header row: under the padding row.
const HEAD: u16 = 1;
/// The bar row of a 24-row window: the sidebar is as tall as the window, and its last row is
/// the padding row.
const BAR: u16 = 22;
/// A column inside the header's `New space` chip of a 28-column sidebar (it takes 14..27).
const CHIP: u16 = 14;
/// Rows of the mockup with the default gap of one row between spaces: the list starts on row
/// 3 with `terminal-multiplexer`, then `editor`, `claude`, `tests`, a gap, `budget`.
const EDITOR: u16 = 4;
const CLAUDE: u16 = 5;
const BUDGET: u16 = 8;

#[test]
fn the_header_reads_the_session_name_and_holds_the_new_space_chip_at_the_right() {
    // (sidebar width, the left part as shown, the chip's glyph text)
    for (width, left, chip) in [
        (40, "  «  main", " +  New space "),
        (30, "  «  main", " +  New space "),
        (28, "  «  main", " +  New space "),
        (26, "  «  main", " +  New space "),
        (25, "  «  main", " +  "),
        (20, "  «  main", " +  "),
    ] {
        let a = app_at((100, 24), width, mockup());
        let buf = draw_app(&a);
        let text = row_text(&buf, HEAD, width);
        // The chip ends against the separator, which is its margin.
        let at = usize::from(width) - chip.chars().count();
        let want = format!("{left:<at$}{chip}");
        assert_eq!(text, want, "{width}");
        // The padding row above it and the row under it are blank.
        for y in [HEAD - 1, HEAD + 1] {
            assert_eq!(row_text(&buf, y, width), " ".repeat(usize::from(width)));
        }
    }
    let a = app();
    let buf = draw_app(&a);
    assert_eq!(buf[(5, HEAD)].fg, color(a.theme.accent));
    assert!(buf[(5, HEAD)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(CHIP, HEAD)].fg, color(a.theme.muted));
}

#[test]
fn the_bar_shows_the_chip_at_the_left_and_the_resume_chip_at_the_right() {
    for (cols, width, label) in [
        (100, 20, " +  "),
        (100, 25, " +  "),
        (100, 26, " +  New "),
        (100, 28, " +  New "),
        (100, 60, " +  New "),
    ] {
        let a = app_at((cols, 24), width, mockup());
        let buf = draw_app(&a);
        let text = row_text(&buf, BAR, width);
        let resume = if width < 26 {
            " ↻  "
        } else {
            " ↻  Resume "
        };
        // The `Resume` chip ends against the separator.
        let gap = usize::from(width) - 1 - label.len() - resume.chars().count();
        let expected = format!(" {label}{}{resume}", " ".repeat(gap));
        assert_eq!(text, expected, "width {width}");
        // The spacer above is blank, and so is the padding row under it, the last one.
        for y in [BAR - 1, BAR + 1] {
            assert_eq!(row_text(&buf, y, width), " ".repeat(usize::from(width)));
        }
        assert_eq!(BAR + 1, a.size.1 - 1);
    }
}

#[test]
fn the_chip_is_muted_when_idle_and_has_the_hover_background_under_the_pointer() {
    let mut a = app();
    let idle = draw_app(&a);
    assert_eq!(idle[(2, BAR)].fg, color(a.theme.muted));
    assert_eq!(idle[(2, BAR)].bg, color(a.theme.sidebar_bg));
    moved(&mut a, 5, BAR);
    assert_eq!(a.hover, Some(Hover::New));
    let hot = draw_app(&a);
    for x in 1..9 {
        let cell = &hot[(x, BAR)];
        assert_eq!(cell.bg, color(a.theme.hover), "column {x}: {cell:?}");
        assert_eq!(cell.fg, color(a.theme.sidebar_fg), "column {x}: {cell:?}");
    }
    assert_ne!(hot[(2, BAR)], idle[(2, BAR)]);
    // The cell after the chip is untouched.
    assert_eq!(hot[(9, BAR)], idle[(9, BAR)]);
    moved(&mut a, 12, BAR);
    assert_eq!(a.hover, None);
    assert_eq!(draw_app(&a)[(2, BAR)], idle[(2, BAR)]);
}

#[test]
fn a_short_sidebar_has_no_bar_and_the_list_uses_the_full_height() {
    // 9 rows: under the minimum of 10. No padding rows either: the header is on row 0.
    let mut view = mockup();
    view.projects = vec![project(
        1,
        "big",
        false,
        (1..=30).map(|n| panel(n, &format!("p{n}"), 1)).collect(),
    )];
    view.active_project = Some(ProjectId(1));
    view.active_panel = Some(PanelId(1));
    let a = app_at((100, 9), 28, view.clone());
    let buf = draw_app(&a);
    assert!(!(0..9).any(|y| row_text(&buf, y, 28).contains("Resume")));
    assert!(row_text(&buf, 0, 28).starts_with("  «  main"));
    assert!(row_text(&buf, 2, 28).starts_with("  big"));
    assert!(
        row_text(&buf, 8, 28).contains("p6"),
        "{}",
        row_text(&buf, 8, 28)
    );
    // No chip there: the cell is a row of the list.
    assert_eq!(
        a.hover_at(5, 8),
        Some(Hover::Row(Sel::Panel(ProjectId(1), PanelId(6))))
    );
    assert_eq!(a.hover_at(2, 0), Some(Hover::CollapseSidebar));
    // 10 rows: the bar and the padding rows appear, and the list has rows 3 to 6.
    let a = app_at((100, 10), 28, view);
    let buf = draw_app(&a);
    assert_eq!(row_text(&buf, 0, 28), " ".repeat(28));
    assert!(row_text(&buf, 1, 28).starts_with("  «  main"));
    assert_eq!(row_text(&buf, 2, 28), " ".repeat(28));
    assert!(row_text(&buf, 3, 28).starts_with("  big"));
    assert!(
        row_text(&buf, 6, 28).contains("p3"),
        "{}",
        row_text(&buf, 6, 28)
    );
    assert_eq!(row_text(&buf, 7, 28), " ".repeat(28));
    assert!(row_text(&buf, 8, 28).contains("+  New"));
    assert_eq!(row_text(&buf, 9, 28), " ".repeat(28));
    assert_eq!(a.hover_at(3, 8), Some(Hover::New));
    assert_eq!(a.hover_at(3, 9), None);
    assert_eq!(a.hover_at(2, 0), None);
    assert_eq!(a.hover_at(2, 1), Some(Hover::CollapseSidebar));
}

#[test]
fn the_list_scrolls_inside_the_rows_between_the_header_and_the_bar() {
    let mut view = mockup();
    view.projects = (1..=30)
        .map(|n| project(n, &format!("proj{n}"), true, vec![]))
        .collect();
    view.active_project = Some(ProjectId(1));
    view.active_panel = None;
    let mut a = app_at((100, 24), 28, view);
    let buf = draw_app(&a);
    // The list shows rows 3..=20 (18 rows) of the 59 (a gap row after every space but the
    // last); the bar stays on the row before last.
    assert!(row_text(&buf, 3, 28).contains("proj1 "));
    assert!(row_text(&buf, 19, 28).contains("proj9"));
    assert_eq!(row_text(&buf, 20, 28), " ".repeat(28));
    assert!(!row_text(&buf, BAR - 1, 28).contains("proj"));
    assert!(row_text(&buf, BAR, 28).contains("+  New"));
    assert!(!row_text(&buf, BAR + 1, 28).contains("proj"));
    for _ in 0..20 {
        a.on_event(mouse(ct::MouseEventKind::ScrollDown, 5, 5), Instant::now());
    }
    assert_eq!(a.sidebar_offset, 59 - 18);
    let buf = draw_app(&a);
    assert!(row_text(&buf, 20, 28).contains("proj30"));
    assert_eq!(row_text(&buf, BAR - 1, 28), " ".repeat(28));
    assert!(row_text(&buf, BAR, 28).contains("+  New"));
    assert_eq!(row_text(&buf, BAR + 1, 28), " ".repeat(28));
}

#[test]
fn clicking_the_header_chip_starts_the_new_project_flow() {
    let mut a = app();
    assert!(click(&mut a, CHIP, HEAD).is_empty());
    let dirs = a.dirs.as_ref().expect("the directory picker");
    assert_eq!(
        dirs.path(crate::navigator::Col::Inside),
        Some("/work/proj".into())
    );
    assert_eq!(a.hover, None);
    // A click on the header outside the chip, on the padding row above or on the blank row
    // below, does nothing.
    let mut a = app();
    assert!(click(&mut a, 5, HEAD).is_empty());
    assert!(click(&mut a, CHIP, HEAD - 1).is_empty());
    assert!(click(&mut a, CHIP, HEAD + 1).is_empty());
    assert!(a.modal.is_none() && a.dirs.is_none());
    // A press on the chip released elsewhere does nothing.
    let now = Instant::now();
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), CHIP, HEAD), now);
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), 40, 3), now);
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), CHIP, HEAD), now);
    assert!(a.modal.is_none() && a.dirs.is_none());
}

#[test]
fn the_chip_works_without_sidebar_focus_and_not_while_an_overlay_is_open() {
    let mut a = app();
    assert!(!a.sidebar_focus);
    click(&mut a, CHIP, HEAD);
    assert!(a.dirs.is_some());
    // With the picker open (it covers all but the window's two outer columns here) a click
    // on the header's row outside it closes the picker and goes no further.
    assert!(click(&mut a, 0, HEAD).is_empty());
    assert!(a.dirs.is_none() && a.modal.is_none());
    // The same with a confirmation, on either bar: the chips do not act.
    for (column, row) in [(CHIP, HEAD), (5, BAR)] {
        let mut a = app();
        a.confirm_close_project(ProjectId(1));
        assert!(matches!(a.modal, Some(Modal::Confirm(_))));
        assert!(click(&mut a, column, row).is_empty());
        assert!(a.modal.is_none() && a.menu.is_none() && a.restore.is_none());
    }
}

#[test]
fn a_move_that_keeps_the_hover_target_does_not_mark_the_screen_dirty() {
    let mut a = app();
    a.take_dirty();
    // Over the blank rows: no target, no redraw.
    // The padding rows (0 and 23), a gap row (7) and the blank rows around the list too.
    for (x, y) in [
        (10, 16),
        (27, BAR - 1),
        (3, BAR + 1),
        (CHIP, HEAD - 1),
        (10, HEAD + 1),
        (10, 7),
        (60, 5),
    ] {
        assert!(moved(&mut a, x, y).is_empty());
        assert!(!a.take_dirty(), "({x}, {y})");
    }
    // A row is a target: one redraw for the row, none along it, one for the next row.
    moved(&mut a, 5, 3);
    assert!(a.take_dirty());
    moved(&mut a, 6, 3);
    assert!(!a.take_dirty());
    moved(&mut a, 5, 4);
    assert!(a.take_dirty());
    // Onto the chip: one redraw; further moves over it: none.
    moved(&mut a, CHIP, HEAD);
    assert!(a.take_dirty());
    for x in 14..27 {
        moved(&mut a, x, HEAD);
        assert!(!a.take_dirty(), "column {x}");
    }
    // Off it: one redraw.
    moved(&mut a, 8, HEAD);
    assert!(a.take_dirty());
    assert!(!{
        moved(&mut a, 7, HEAD);
        a.take_dirty()
    });
    // The `New` chip of the bar is a target of its own.
    moved(&mut a, 3, BAR);
    assert!(a.take_dirty());
    moved(&mut a, 4, BAR);
    assert!(!a.take_dirty());
    moved(&mut a, 60, 5);
    a.take_dirty();
    // Motion over the panel area with no hover to clear does not redraw either.
    moved(&mut a, 60, 5);
    assert!(!a.take_dirty());
}

#[test]
fn the_hover_clears_on_motion_elsewhere_focus_loss_overlays_clicks_and_wheels() {
    let now = Instant::now();
    let hover = |a: &mut App| {
        moved(a, CHIP, HEAD);
        assert_eq!(a.hover, Some(Hover::NewProject));
    };
    let mut a = app();
    hover(&mut a);
    moved(&mut a, 60, 5);
    assert_eq!(a.hover, None, "motion over the panel area");
    hover(&mut a);
    a.on_event(ct::Event::FocusLost, now);
    assert_eq!(a.hover, None, "focus loss");
    hover(&mut a);
    // A prompt opened by the keyboard.
    for key in [
        ct::KeyEvent::new(ct::KeyCode::Char(' '), ct::KeyModifiers::ALT),
        ct::KeyEvent::new(ct::KeyCode::Char('o'), ct::KeyModifiers::NONE),
    ] {
        a.on_event(ct::Event::Key(key), now);
    }
    assert!(a.overlay_open());
    assert_eq!(a.hover, None, "a prompt opening");
    let mut a = app();
    hover(&mut a);
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 10, 3), now);
    assert_eq!(a.hover, None, "a click on a row");
    hover(&mut a);
    a.on_event(mouse(ct::MouseEventKind::ScrollDown, 80, 3), now);
    assert_eq!(a.hover, None, "a wheel over the panel area");
}

#[test]
fn the_hover_is_recomputed_after_a_wheel_scroll_a_resize_and_a_view() {
    let mut a = app();
    moved(&mut a, 3, BAR);
    a.take_dirty();
    // A wheel scroll of the sidebar keeps the hover under the still pointer.
    a.on_event(
        mouse(ct::MouseEventKind::ScrollDown, 3, BAR),
        Instant::now(),
    );
    assert_eq!(a.hover, Some(Hover::New));
    // A resize that moves the bar row away from the pointer clears it.
    a.take_dirty();
    a.on_event(ct::Event::Resize(100, 20), Instant::now());
    assert_eq!(a.hover, None);
    assert!(a.take_dirty());
    // A resize that moves the bar under the pointer sets it: row 18 of 20.
    moved(&mut a, 3, 19);
    assert_eq!(a.hover, None, "the padding row");
    moved(&mut a, 3, 18);
    assert_eq!(a.hover, Some(Hover::New));
    a.on_event(ct::Event::Resize(100, 24), Instant::now());
    assert_eq!(a.hover, None);
    // A view update recomputes from the pointer too.
    moved(&mut a, 3, BAR);
    a.take_dirty();
    a.on_server(ServerMsg::SessionView(mockup()));
    assert_eq!(a.hover, Some(Hover::New));
    // Rows that vanish under the pointer end it.
    let mut view = mockup();
    view.projects.clear();
    a.on_server(ServerMsg::SessionView(view));
    assert_eq!(
        a.hover,
        Some(Hover::New),
        "the bar does not move with the rows"
    );
}

#[test]
fn a_press_that_drifts_on_the_chip_still_clicks_and_one_released_off_it_does_not() {
    let now = Instant::now();
    let ev = |a: &mut App, kind, x, y| a.on_event(mouse(kind, x, y), now);
    let mut a = app();
    ev(&mut a, ct::MouseEventKind::Down(LEFT), CHIP, HEAD);
    ev(&mut a, ct::MouseEventKind::Drag(LEFT), 16, HEAD);
    ev(&mut a, ct::MouseEventKind::Up(LEFT), 16, HEAD);
    assert!(a.dirs.is_some());
    // Dragged off the chip and released off it: nothing.
    let mut a = app();
    ev(&mut a, ct::MouseEventKind::Down(LEFT), CHIP, HEAD);
    ev(&mut a, ct::MouseEventKind::Drag(LEFT), 5, HEAD);
    ev(&mut a, ct::MouseEventKind::Up(LEFT), 5, HEAD);
    assert!(a.modal.is_none());
    // Onto the padding row above the chip too.
    ev(&mut a, ct::MouseEventKind::Down(LEFT), CHIP, HEAD);
    ev(&mut a, ct::MouseEventKind::Drag(LEFT), CHIP, HEAD - 1);
    ev(&mut a, ct::MouseEventKind::Up(LEFT), CHIP, HEAD - 1);
    assert!(a.modal.is_none());
    // A motion event between press and release ends the press.
    ev(&mut a, ct::MouseEventKind::Down(LEFT), CHIP, HEAD);
    ev(&mut a, ct::MouseEventKind::Moved, 14, HEAD);
    ev(&mut a, ct::MouseEventKind::Up(LEFT), 14, HEAD);
    assert!(a.modal.is_none() && a.dirs.is_none());
}

#[test]
fn a_prompt_reopened_by_an_answer_ends_the_hover() {
    let mut a = app();
    a.open_new_project();
    a.hover = Some(Hover::NewProject);
    a.on_server(ServerMsg::Notice {
        level: deck_core::protocol::NoticeLevel::Info,
        text: "x".into(),
    });
    assert_eq!(a.hover, None);
}

#[test]
fn a_config_reload_that_narrows_the_sidebar_recomputes_the_hover() {
    let mut a = app();
    moved(&mut a, CHIP, HEAD);
    assert_eq!(a.hover, Some(Hover::NewProject));
    let config = Config {
        sidebar_width: 20,
        ..Config::default()
    };
    a.apply_config(config);
    assert_eq!(a.hover, None, "the chip is four cells now, at the right");
}

#[test]
fn motion_over_the_sidebar_never_reaches_a_program_but_motion_over_it_does() {
    let mut a = app();
    let mut f = frame(true, (40, 10), vec![]);
    f.terminal = a.mirror.focused_id().unwrap();
    f.modes = Modes(Modes::MOUSE_CLICK | Modes::MOUSE_MOTION | Modes::SGR_MOUSE);
    a.on_server(ServerMsg::Frame(f));
    // The sidebar, its separator (28), the gap beside it (29 and 30) and the block's padding
    // (31 and 32, and the row above the screen): the screen starts at (33, 1).
    for (x, y) in [
        (5, 3),
        (3, BAR),
        (CHIP, HEAD),
        (28, 3),
        (29, 3),
        (30, 3),
        (31, 3),
        (32, 3),
        (40, 0),
    ] {
        assert!(moved(&mut a, x, y).is_empty(), "({x}, {y})");
    }
    let outs = moved(&mut a, 33, 2);
    assert!(
        matches!(outs.as_slice(), [Out::Send(ClientMsg::Input { .. })]),
        "{outs:?}"
    );
    assert_eq!(a.hover, None);
}

#[test]
fn the_chips_are_hit_where_they_are_drawn_at_any_width() {
    // Both padding cells are part of the chip.
    for (width, start) in [(20, 16), (28, 14), (40, 26)] {
        let mut a = app_at((100, 24), width, mockup());
        for column in [start, width - 1] {
            moved(&mut a, column, HEAD);
            assert_eq!(a.hover, Some(Hover::NewProject), "width {width}");
            moved(&mut a, column, HEAD - 1);
            assert_eq!(a.hover, None, "width {width}: the padding row");
        }
        moved(&mut a, start - 1, HEAD);
        assert_eq!(a.hover, None, "width {width}");
        // The chip ends against the separator, which is not part of it.
        moved(&mut a, width, HEAD);
        assert_ne!(a.hover, Some(Hover::NewProject), "width {width}");
    }
    // `+ New` takes columns 1..5 at 20 columns (` +  `).
    let mut a = app_at((100, 24), 20, mockup());
    moved(&mut a, 4, BAR);
    assert_eq!(a.hover, Some(Hover::New));
    moved(&mut a, 5, BAR);
    assert_eq!(a.hover, None);
}

/// The default sidebar with a `[theme]` table on top.
fn themed(theme: &str) -> App {
    let config = Config::parse(theme).unwrap().config;
    let mut app = App::new(&config, (100, 24), &[])
        .with_dirs(PathBuf::from("/work/proj"), Some(PathBuf::from("/home/me")));
    app.on_server(ServerMsg::SessionView(mockup()));
    let mut f = frame(true, (40, 10), vec![]);
    f.terminal = app.mirror.focused_id().unwrap();
    app.on_server(ServerMsg::Frame(f));
    app
}

const SELECTION: &str = "[theme]\nselection_fg = \"black\"\nselection_bg = \"yellow\"";

#[test]
fn the_active_panels_row_is_a_bold_band_across_the_width() {
    // Default selection colours: reversed. The active panel is `editor`, row 4.
    let a = app();
    let buf = draw_app(&a);
    assert_eq!(row_text(&buf, EDITOR, 28), "  ❯  editor                 ");
    assert!(!(0..24).any(|y| row_text(&buf, y, 28).contains('▌')));
    for x in 0..28 {
        assert!(
            buf[(x, EDITOR)].modifier.contains(Modifier::REVERSED),
            "{x}"
        );
    }
    assert!(buf[(5, EDITOR)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(5, EDITOR)].fg, color(a.theme.sidebar_fg));
    // The separator and the other rows are not part of it.
    assert!(!buf[(28, EDITOR)].modifier.contains(Modifier::REVERSED));
    for y in 0..24 {
        if y != EDITOR {
            assert!(!buf[(5, y)].modifier.contains(Modifier::REVERSED), "{y}");
        }
    }
    // Custom selection colours.
    let a = themed(SELECTION);
    let buf = draw_app(&a);
    for x in [0, 3, 6, 27] {
        let cell = &buf[(x, EDITOR)];
        assert_eq!(
            (cell.fg, cell.bg),
            (color(a.theme.selection_fg), color(a.theme.selection_bg))
        );
    }
    assert!(buf[(5, EDITOR)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(28, EDITOR)].bg, color(a.theme.sidebar_bg));
}

#[test]
fn in_sidebar_focus_only_the_selection_has_the_band() {
    let mut a = themed(SELECTION);
    a.enter_sidebar();
    a.selection = Some(Sel::Panel(ProjectId(1), PanelId(4)));
    let buf = draw_app(&a);
    // The selected row has the band; the active row has none, in the accent, bold.
    assert_eq!(buf[(20, CLAUDE)].bg, color(a.theme.selection_bg));
    assert_eq!(buf[(20, EDITOR)].bg, color(a.theme.sidebar_bg));
    assert_eq!(buf[(5, EDITOR)].fg, color(a.theme.accent));
    assert!(buf[(5, EDITOR)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(5, EDITOR)].modifier.contains(Modifier::REVERSED));
    // With default selection colours the selection is reversed and the active row is not.
    let mut a = app();
    a.enter_sidebar();
    a.selection = Some(Sel::Panel(ProjectId(1), PanelId(4)));
    let buf = draw_app(&a);
    assert!(buf[(20, CLAUDE)].modifier.contains(Modifier::REVERSED));
    assert!(!buf[(20, EDITOR)].modifier.contains(Modifier::REVERSED));
}

#[test]
fn rows_and_chips_under_the_pointer_have_the_hover_background() {
    let mut a = app_at((100, 24), 28, with_agent(mockup(), 6, AgentStatus::Quiet));
    // The rows here: budget 8, api 9 and its activity line 10, a gap, empty 12, `no panels`
    // 13, a gap, dotfiles 15.
    let (budget, api, dotfiles) = (BUDGET, BUDGET + 1, 15);
    // The quiet glyph is muted when idle and the sidebar text under the pointer.
    assert_eq!(draw_app(&a)[(25, api)].symbol(), "○");
    assert_eq!(draw_app(&a)[(25, api)].fg, color(a.theme.muted));
    moved(&mut a, 5, api);
    assert_eq!(draw_app(&a)[(25, api)].fg, color(a.theme.sidebar_fg));
    let hover = color(a.theme.hover);
    // A space row, with its count on `dotfiles` turned from muted to the sidebar text.
    moved(&mut a, 5, budget);
    assert_eq!(a.hover, Some(Hover::Row(Sel::Project(ProjectId(2)))));
    let buf = draw_app(&a);
    assert!((0..28).all(|x| buf[(x, budget)].bg == hover));
    assert_eq!(buf[(28, budget)].bg, color(a.theme.sidebar_bg));
    // Nothing else has it: the gap row above and the panel row under it included.
    for y in (0..24).filter(|y| *y != budget) {
        assert!((0..28).all(|x| buf[(x, y)].bg != hover), "row {y}");
    }
    // The glyph is muted when idle and the sidebar text under the pointer.
    assert_eq!(buf[(25, budget)].fg, color(a.theme.sidebar_fg));
    assert_eq!(draw_app(&app())[(25, budget)].fg, color(a.theme.muted));
    moved(&mut a, 5, dotfiles);
    let buf = draw_app(&a);
    assert_eq!(buf[(23, dotfiles)].symbol(), "2");
    assert_eq!(buf[(23, dotfiles)].fg, color(a.theme.sidebar_fg));
    assert_eq!(buf[(26, dotfiles)].bg, hover);
    // A panel row, and its activity line under the same hover.
    moved(&mut a, 5, api);
    assert_eq!(
        a.hover,
        Some(Hover::Row(Sel::Panel(ProjectId(2), PanelId(6))))
    );
    let buf = draw_app(&a);
    assert!((0..28).all(|x| buf[(x, api)].bg == hover));
    assert!((0..28).all(|x| buf[(x, api + 1)].bg == hover));
    moved(&mut a, 5, api + 1);
    assert_eq!(
        a.hover,
        Some(Hover::Row(Sel::Panel(ProjectId(2), PanelId(6))))
    );
    // The gap row under the activity line belongs to no row.
    moved(&mut a, 5, api + 2);
    assert_eq!(a.hover, None);
    // The chips: their own cells only.
    for (x, y, from, to) in [(CHIP, HEAD, 14, 28), (5, BAR, 1, 9), (20, BAR, 17, 28)] {
        moved(&mut a, x, y);
        let buf = draw_app(&a);
        assert!((from..to).all(|c| buf[(c, y)].bg == hover), "{x}");
        assert_eq!(buf[(from - 1, y)].bg, color(a.theme.sidebar_bg), "{x}");
        assert_eq!(buf[(x, y)].fg, color(a.theme.sidebar_fg), "{x}");
    }
}

#[test]
fn no_panels_the_header_title_and_blank_rows_do_not_hover() {
    let mut a = app();
    // `no panels` is row 12; the padding rows are 0 and 23, the gap rows 7, 10 and 13.
    for (x, y) in [
        (5, 12),
        (5, HEAD),
        (5, HEAD - 1),
        (5, HEAD + 1),
        (5, 7),
        (5, 10),
        (5, 13),
        (5, 16),
        (5, BAR - 1),
        (5, BAR + 1),
    ] {
        moved(&mut a, x, y);
        assert_eq!(a.hover, None, "({x}, {y})");
        let buf = draw_app(&a);
        assert!(
            (0..28).all(|x| buf[(x, y)].bg == color(a.theme.sidebar_bg)),
            "row {y}"
        );
    }
    let buf = draw_app(&a);
    assert_eq!(row_text(&buf, 12, 28).trim(), "no panels");
}

#[test]
fn the_band_wins_under_the_pointer() {
    let mut a = themed(SELECTION);
    moved(&mut a, 10, EDITOR);
    assert_eq!(
        a.hover,
        Some(Hover::Row(Sel::Panel(ProjectId(1), PanelId(3))))
    );
    let buf = draw_app(&a);
    assert!((0..28).all(|x| buf[(x, EDITOR)].bg == color(a.theme.selection_bg)));
}

#[test]
fn a_click_an_overlay_and_a_wheel_scroll_settle_the_hover() {
    let mut a = app();
    moved(&mut a, 5, CLAUDE);
    assert!(a.hover.is_some());
    // A click on the row ends the hover (and focuses the panel as before).
    let outs = click(&mut a, 5, CLAUDE);
    assert!(!outs.is_empty());
    assert_eq!(a.hover, None);
    assert!(
        a.selection
            .is_some_and(|s| s == Sel::Panel(ProjectId(1), PanelId(4)))
    );
    // An overlay ends it, and the pointer over the sidebar finds no target meanwhile.
    moved(&mut a, 5, CLAUDE + 1);
    assert!(a.hover.is_some());
    a.enter_sidebar();
    a.on_event(
        ct::Event::Key(ct::KeyEvent::new(
            ct::KeyCode::Char('o'),
            ct::KeyModifiers::NONE,
        )),
        Instant::now(),
    );
    assert!(a.dirs.is_some());
    assert_eq!(a.hover, None);
    // A wheel scroll recomputes it for the rows now under the pointer.
    let mut view = mockup();
    view.projects = vec![project(
        1,
        "big",
        false,
        (1..=30).map(|n| panel(n, &format!("p{n}"), 1)).collect(),
    )];
    view.active_project = Some(ProjectId(1));
    view.active_panel = Some(PanelId(1));
    // The list starts on row 3 with the space, so `p1` is on row 4.
    let mut a = app_at((100, 12), 28, view);
    moved(&mut a, 5, 4);
    assert_eq!(
        a.hover,
        Some(Hover::Row(Sel::Panel(ProjectId(1), PanelId(1))))
    );
    a.on_event(mouse(ct::MouseEventKind::ScrollDown, 5, 4), Instant::now());
    assert_eq!(
        a.hover,
        Some(Hover::Row(Sel::Panel(ProjectId(1), PanelId(4))))
    );
}

/// `view` with an agent of `status` in the first terminal of panel `panel`.
fn with_agent(mut view: SessionView, panel: u64, status: AgentStatus) -> SessionView {
    for p in view.projects.iter_mut().flat_map(|p| &mut p.panels) {
        if p.id == PanelId(panel) {
            p.terminals[0].agent = Some(AgentState {
                kind: AgentKind::OpenCode,
                status,
                source: AgentSource::Hooks,
                session_id: None,
                first_prompt: None,
                since: std::time::Duration::ZERO,
                activity: None,
            });
        }
    }
    view
}

#[test]
fn glyphs_on_a_reversed_band_keep_the_text_colour() {
    let mut view = with_agent(mockup(), 3, AgentStatus::Idle);
    view.projects[0].panels[0].unseen = true;
    let a = app_at((100, 24), 28, view);
    let buf = draw_app(&a);
    // The status glyph (column 25) and the name.
    assert_eq!(buf[(25, EDITOR)].symbol(), "●");
    let name = &buf[(5, EDITOR)];
    let x = 25;
    assert_eq!(buf[(x, EDITOR)].fg, name.fg, "column {x}");
    assert!(
        buf[(x, EDITOR)].modifier.contains(Modifier::REVERSED),
        "column {x}"
    );
    // The unseen mark after the name too.
    let mark = (0..28).find(|&x| buf[(x, EDITOR)].symbol() == "•").unwrap();
    assert_eq!(buf[(mark, EDITOR)].fg, name.fg);
}
