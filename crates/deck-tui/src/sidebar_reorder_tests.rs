//! Dragging space and panel rows to reorder them: the click on release, the drag's state
//! machine, the preview and the actions it sends.

use std::time::Instant;

use deck_core::action::{Action as Act, ActionError};
use deck_core::config::Config;
use deck_core::model::{PanelId, ProjectId, SessionView};
use deck_core::protocol::{ClientMsg, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::style::Modifier;

use crate::app::{App, Out};
use crate::draw::{color, draw};
use crate::mirror::tests::{frame, mockup, panel, project};
use crate::sidebar::{Row, Sel};

// The mockup's rows, under the padding row, the header and its blank row, with the default gap
// of one row between spaces: 3 terminal-multiplexer, 4 editor (active), 5 claude, 6 tests,
// 7 a gap, 8 budget, 9 api, 10 a gap, 11 empty, 12 `no panels`, 13 a gap, 14 dotfiles (folded).
/// The header's row.
const HEAD: u16 = 1;
/// The first row of the list, and its last one in a window 24 rows tall.
const LIST: u16 = 3;
const LIST_END: u16 = 20;
/// The bottom bar's row in a window 24 rows tall; the padding row is under it.
const BAR: u16 = 22;
/// The row of the first space, `terminal-multiplexer`.
const SPACE: u16 = LIST;
const EDITOR: u16 = 4;
const CLAUDE: u16 = 5;
const TESTS: u16 = 6;
const GAP: u16 = 7;
const BUDGET: u16 = 8;
const API: u16 = 9;
const NO_PANELS: u16 = 12;
const DOTFILES: u16 = 14;

fn app_at(config: &Config, size: (u16, u16), view: SessionView) -> App {
    let mut app = App::new(config, size, &[]);
    app.on_server(ServerMsg::SessionView(view));
    if let Some(t) = app.mirror.focused_id() {
        let mut f = frame(true, (40, 10), vec![]);
        f.terminal = t;
        app.on_server(ServerMsg::Frame(f));
    }
    app
}

fn app() -> App {
    app_at(&Config::default(), (100, 24), mockup())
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

fn down(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    a.on_event(
        mouse(ct::MouseEventKind::Down(LEFT), column, row),
        Instant::now(),
    )
}

fn drag(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    a.on_event(
        mouse(ct::MouseEventKind::Drag(LEFT), column, row),
        Instant::now(),
    )
}

fn up(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    a.on_event(
        mouse(ct::MouseEventKind::Up(LEFT), column, row),
        Instant::now(),
    )
}

fn click(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    down(a, column, row);
    up(a, column, row)
}

fn key(a: &mut App, code: ct::KeyCode) -> Vec<Out> {
    a.on_event(
        ct::Event::Key(ct::KeyEvent::new(code, ct::KeyModifiers::NONE)),
        Instant::now(),
    )
}

fn send(act: Act) -> Out {
    Out::Send(ClientMsg::Action(act))
}

fn move_panel(panel: u64, to: usize) -> Out {
    send(Act::MovePanel {
        panel: PanelId(panel),
        to,
    })
}

fn move_project(project: u64, to: usize) -> Out {
    send(Act::MoveProject {
        project: ProjectId(project),
        to,
    })
}

fn to(a: &App) -> Option<usize> {
    a.row_drag.map(|d| d.to)
}

/// The preview as kind letters and ids: `P1 p3 p4 ...`.
fn preview(a: &App) -> String {
    a.preview_rows()
        .iter()
        .map(|r| match r {
            Row::Project(p) => format!("P{}", p.0),
            Row::Panel(_, p) => format!("p{}", p.0),
            Row::Terminal(_, _, t) => format!("t{}", t.0),
            Row::Activity(_) => "a".into(),
            Row::NoPanels => "n".into(),
            Row::Gap => "_".into(),
            Row::Rule => "-".into(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn buffer(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn text(buf: &Buffer, y: u16) -> String {
    (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
}

#[test]
fn a_click_acts_on_release_only() {
    let mut a = app();
    assert!(down(&mut a, 5, CLAUDE).is_empty());
    assert!(a.row_press.is_some());
    assert_eq!(
        up(&mut a, 5, CLAUDE),
        [send(Act::FocusPanel { panel: PanelId(4) })]
    );
    assert_eq!(
        (down(&mut a, 5, SPACE), up(&mut a, 5, SPACE)),
        (
            vec![],
            vec![send(Act::SetProjectCollapsed {
                project: ProjectId(1),
                collapsed: true
            })]
        )
    );
    // A release elsewhere does nothing, and motion inside the pressed row starts no drag.
    down(&mut a, 5, API);
    assert!(drag(&mut a, 9, API).is_empty());
    assert!(a.row_drag.is_none());
    assert!(up(&mut a, 9, BUDGET).is_empty());
    assert!(a.row_press.is_none());
    // A release on the same row after motion inside it still clicks.
    down(&mut a, 5, API);
    drag(&mut a, 9, API);
    assert_eq!(
        up(&mut a, 9, API),
        [send(Act::FocusPanel { panel: PanelId(6) })]
    );
    // A press on a padding row or on a gap row is no press at all.
    for y in [HEAD - 1, HEAD + 1, GAP, BAR - 1, BAR + 1] {
        assert!(down(&mut a, 5, y).is_empty(), "row {y}");
        assert!(a.row_press.is_none(), "row {y}");
        assert!(drag(&mut a, 5, EDITOR).is_empty(), "row {y}");
        assert!(a.row_drag.is_none(), "row {y}");
        assert!(up(&mut a, 5, EDITOR).is_empty(), "row {y}");
    }
}

#[test]
fn a_panel_drag_previews_and_drops_inside_its_space() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    assert!(drag(&mut a, 5, EDITOR).is_empty());
    assert_eq!(to(&a), Some(0));
    // The list stays still while dragging.
    assert_eq!(preview(&a), "P1 p3 p4 p5 _ P2 p6 _ P7 n _ P8");
    // Over the space row: the first place; over other spaces: still inside its own.
    drag(&mut a, 5, TESTS);
    assert_eq!(to(&a), Some(2));
    drag(&mut a, 5, SPACE);
    assert_eq!(to(&a), Some(0));
    drag(&mut a, 5, API);
    assert_eq!(to(&a), Some(2));
    drag(&mut a, 5, EDITOR);
    assert_eq!(up(&mut a, 5, EDITOR), [move_panel(4, 0)]);
    assert!(a.row_drag.is_none());
    // The preview stays until the move's own answer, whatever views come before it.
    assert_eq!(preview(&a), "P1 p4 p3 p5 _ P2 p6 _ P7 n _ P8");
    a.on_server(ServerMsg::SessionView(mockup()));
    assert_eq!(preview(&a), "P1 p4 p3 p5 _ P2 p6 _ P7 n _ P8");
    let mut moved = mockup();
    moved.projects[0].panels.swap(0, 1);
    a.on_server(ServerMsg::SessionView(moved));
    a.on_server(ServerMsg::ActionResult(Ok(())));
    assert_eq!(preview(&a), "P1 p4 p3 p5 _ P2 p6 _ P7 n _ P8");
    assert!(a.row_drop.is_none());
}

#[test]
fn a_click_before_the_moves_answer_acts_on_the_row_drawn_there() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, EDITOR);
    up(&mut a, 5, EDITOR);
    // Row 4 shows panel 3 now, though the daemon's order still has panel 4 there.
    assert_eq!(
        click(&mut a, 5, CLAUDE),
        [send(Act::FocusPanel { panel: PanelId(3) })]
    );
}

#[test]
fn the_preview_waits_for_the_answer_of_its_own_move() {
    let mut a = app();
    // An earlier action is still unanswered.
    click(&mut a, 5, SPACE);
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, EDITOR);
    up(&mut a, 5, EDITOR);
    a.on_server(ServerMsg::ActionResult(Ok(())));
    assert!(a.row_drop.is_some());
    a.on_server(ServerMsg::ActionResult(Ok(())));
    assert!(a.row_drop.is_none());
}

#[test]
fn a_refused_move_falls_back_to_the_daemons_order() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, EDITOR);
    up(&mut a, 5, EDITOR);
    a.on_server(ServerMsg::ActionResult(Err(ActionError::NoSuchPanel(
        PanelId(4),
    ))));
    assert_eq!(preview(&a), "P1 p3 p4 p5 _ P2 p6 _ P7 n _ P8");
    assert!(a.flash_error());
}

#[test]
fn a_space_drag_targets_the_space_under_the_pointer() {
    let mut a = app();
    down(&mut a, 5, SPACE);
    // Over a space's block, its panels or `no panels`.
    drag(&mut a, 5, API);
    assert_eq!(to(&a), Some(1));
    assert_eq!(preview(&a), "P1 p3 p4 p5 _ P2 p6 _ P7 n _ P8");
    drag(&mut a, 5, NO_PANELS);
    assert_eq!(to(&a), Some(2));
    drag(&mut a, 5, DOTFILES);
    assert_eq!(to(&a), Some(3));
    assert_eq!(up(&mut a, 5, DOTFILES), [move_project(1, 3)]);

    // Dragging up.
    let mut a = app();
    down(&mut a, 5, DOTFILES);
    drag(&mut a, 5, BUDGET);
    assert_eq!(up(&mut a, 5, BUDGET), [move_project(8, 1)]);
}

#[test]
fn gap_rows_take_the_space_above() {
    let config = Config::parse("sidebar_space_gap = 1").unwrap().config;
    let mut a = app_at(&config, (100, 24), mockup());
    // Rows of the list: 0 P1, 1-3 panels, 4 gap, 5 P2, 6 api, 7 gap, 8 P7.
    down(&mut a, 5, LIST + 8);
    drag(&mut a, 5, LIST + 4);
    assert_eq!(to(&a), Some(0));
    drag(&mut a, 5, LIST + 7);
    assert_eq!(to(&a), Some(1));
    drag(&mut a, 5, LIST + 6);
    assert_eq!(to(&a), Some(1));

    // Wider gaps too: every row of a gap is the space above it.
    let config = Config::parse("sidebar_space_gap = 3").unwrap().config;
    let mut a = app_at(&config, (100, 24), mockup());
    // Rows of the list: 0 P1, 1-3 panels, 4-6 gaps, 7 P2, 8 api, 9-11 gaps, 12 P7.
    down(&mut a, 5, LIST + 12);
    for (line, place) in [(4, 0), (5, 0), (6, 0), (7, 1), (9, 1), (11, 1), (12, 2)] {
        drag(&mut a, 5, LIST + line);
        assert_eq!(to(&a), Some(place), "line {line}");
    }
}

#[test]
fn the_target_follows_the_daemons_rows() {
    let mut a = app();
    down(&mut a, 5, SPACE);
    // The pointer stays on a row: the target never depends on what is drawn there.
    for _ in 0..3 {
        drag(&mut a, 5, API);
        assert_eq!(to(&a), Some(1));
    }
    drag(&mut a, 5, BUDGET);
    assert_eq!(to(&a), Some(1));
}

#[test]
fn dropping_on_the_own_place_sends_nothing() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    drag(&mut a, 5, CLAUDE);
    assert!(a.row_drag.is_some());
    assert!(up(&mut a, 5, CLAUDE).is_empty());
    assert!(a.pending.is_empty());
    assert_eq!(preview(&a), "P1 p3 p4 p5 _ P2 p6 _ P7 n _ P8");
}

#[test]
fn escape_cancels_and_goes_no_further() {
    let mut a = app();
    a.sidebar_focus = true;
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    assert!(key(&mut a, ct::KeyCode::Esc).is_empty());
    assert!(a.row_drag.is_none());
    assert!(a.sidebar_focus, "esc does not leave the sidebar");
    assert!(a.pending.is_empty());
    // The rest of the gesture is nobody's.
    assert!(drag(&mut a, 5, BUDGET).is_empty());
    assert!(up(&mut a, 5, BUDGET).is_empty());
    assert!(a.row_drag.is_none());
}

#[test]
fn another_key_cancels_the_drag_and_acts() {
    let mut a = app();
    a.sidebar_focus = true;
    a.selection = Some(Sel::Panel(ProjectId(1), PanelId(3)));
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    key(&mut a, ct::KeyCode::Down);
    assert!(a.row_drag.is_none());
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(1), PanelId(4))));
    assert!(up(&mut a, 5, TESTS).is_empty());
}

#[test]
fn a_release_over_the_panel_area_cancels_and_the_header_and_bar_keep_the_target() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    assert_eq!(to(&a), Some(2));
    // Outside the list the target stays: the header, the bar, the padding rows and the blank
    // rows next to them.
    for y in [HEAD, HEAD - 1, HEAD + 1, BAR, BAR - 1, BAR + 1] {
        drag(&mut a, 5, y);
        assert_eq!(to(&a), Some(2), "row {y}");
    }
    drag(&mut a, 60, 3);
    assert_eq!(to(&a), Some(2));
    assert!(up(&mut a, 60, 3).is_empty(), "cancelled");

    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    drag(&mut a, 5, HEAD);
    assert_eq!(up(&mut a, 5, HEAD), [move_panel(4, 2)]);
}

#[test]
fn a_press_that_leaves_the_sidebar_sends_nothing_to_a_program() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    assert!(drag(&mut a, 60, 5).is_empty());
    assert!(up(&mut a, 60, 5).is_empty());
    // Nor does it swallow the next click's release.
    down(&mut a, 5, CLAUDE);
    assert_eq!(
        up(&mut a, 5, CLAUDE),
        [send(Act::FocusPanel { panel: PanelId(4) })]
    );
}

#[test]
fn the_dragged_item_closed_or_hidden_cancels() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    let mut view = mockup();
    view.projects[0].panels.remove(1);
    a.on_server(ServerMsg::SessionView(view));
    assert!(a.row_drag.is_none());
    assert!(up(&mut a, 5, TESTS).is_empty());

    // Another client folds the dragged panel's space.
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    let mut view = mockup();
    view.projects[0].collapsed = true;
    a.on_server(ServerMsg::SessionView(view));
    assert!(a.row_drag.is_none());

    // A pending press is dropped too.
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    let mut view = mockup();
    view.projects[0].panels.remove(1);
    a.on_server(ServerMsg::SessionView(view));
    assert!(a.row_press.is_none());
    assert!(up(&mut a, 5, CLAUDE).is_empty());
}

#[test]
fn focus_loss_a_tiny_window_and_an_overlay_cancel() {
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    a.on_event(ct::Event::FocusLost, Instant::now());
    assert!(a.row_drag.is_none());
    assert!(up(&mut a, 5, TESTS).is_empty());

    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    a.on_event(ct::Event::Resize(10, 4), Instant::now());
    assert!(a.row_drag.is_none());

    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    a.open_new_project();
    drag(&mut a, 5, BUDGET);
    assert!(a.row_drag.is_none());
    assert!(a.pending.is_empty());

    // A config that hides the sidebar.
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    let config = Config::parse("sidebar = false").unwrap().config;
    a.apply_config(config);
    assert!(a.row_drag.is_none());
}

#[test]
fn there_is_no_hover_while_dragging() {
    let mut a = app();
    a.on_event(mouse(ct::MouseEventKind::Moved, 5, CLAUDE), Instant::now());
    assert!(a.hover.is_some());
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    assert!(a.hover.is_none());
    a.on_server(ServerMsg::SessionView(mockup()));
    assert!(a.hover.is_none());
}

#[test]
fn the_dragged_row_is_dimmed_over_the_band_and_the_bar_shows_move() {
    let mut a = app();
    // `editor` is the active panel: it has the band until it is dragged.
    down(&mut a, 5, EDITOR);
    drag(&mut a, 5, CLAUDE);
    let buf = buffer(&a);
    // Nothing moved: `claude` is the target on its row, `editor` is dimmed on its own.
    assert!(text(&buf, EDITOR).contains("editor") && text(&buf, CLAUDE).contains("claude"));
    assert!(is_target(&a, CLAUDE));
    assert!(!is_target(&a, EDITOR));
    assert!(dimmed(&a, EDITOR), "the banded dragged row is dimmed");
    assert!(
        text(&buf, 23).contains(" MOVE  esc cancel"),
        "{}",
        text(&buf, 23)
    );
}

#[test]
fn the_edges_of_the_list_scroll_it_while_dragging() {
    let mut view = mockup();
    view.projects = vec![project(
        1,
        "big",
        false,
        (1..=30).map(|n| panel(n, &format!("p{n}"), 1)).collect(),
    )];
    view.active_project = Some(ProjectId(1));
    view.active_panel = Some(PanelId(1));
    let mut a = app_at(&Config::default(), (100, 24), view);
    // The list is 18 rows tall: rows 3..=20. `p2` is dragged over `p3`.
    down(&mut a, 5, LIST + 2);
    drag(&mut a, 5, LIST + 3);
    assert_eq!(a.sidebar_offset, 0);
    drag(&mut a, 5, LIST_END);
    drag(&mut a, 5, LIST_END);
    assert_eq!(a.sidebar_offset, 2);
    assert_eq!(to(&a), Some(17));
    // The rows under the list (the blank row, the bar and the padding row) scroll nothing
    // and keep the target.
    for y in [LIST_END + 1, BAR, BAR + 1] {
        drag(&mut a, 5, y);
        assert_eq!(a.sidebar_offset, 2, "row {y}");
        assert_eq!(to(&a), Some(17), "row {y}");
    }
    // The header scrolls back up, keeping the target; so do the blank row under it and the
    // padding row above it.
    drag(&mut a, 5, HEAD);
    assert_eq!(a.sidebar_offset, 1);
    assert_eq!(to(&a), Some(17));
    drag(&mut a, 5, HEAD + 1);
    assert_eq!(a.sidebar_offset, 0);
    assert_eq!(to(&a), Some(17));
    // Back on the list's last row, which shows `p17` now: the target follows, and the list
    // scrolls down again.
    drag(&mut a, 5, LIST_END);
    assert_eq!(a.sidebar_offset, 1);
    assert_eq!(to(&a), Some(16));
    drag(&mut a, 5, HEAD - 1);
    assert_eq!(a.sidebar_offset, 0);
    assert_eq!(to(&a), Some(16));
}

#[test]
fn the_selection_stays_on_the_moved_row() {
    let mut a = app();
    a.sidebar_focus = true;
    a.selection = Some(Sel::Panel(ProjectId(1), PanelId(4)));
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, EDITOR);
    up(&mut a, 5, EDITOR);
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(1), PanelId(4))));
}

#[test]
fn a_cancelled_gesture_does_not_swallow_the_next_terminal_click() {
    // An overlay opens during the press: its release is not swallowed afterwards.
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    a.open_new_project();
    up(&mut a, 5, CLAUDE);
    assert!(!a.swallow_release);

    // Focus is lost during the press.
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    a.on_event(ct::Event::FocusLost, Instant::now());
    assert!(a.row_press.is_none());
    assert!(!a.swallow_release);
    assert!(up(&mut a, 60, 5).is_empty());
    assert!(!a.swallow_release);
}

/// Whether row `y` of the sidebar is drawn as the drop target: the caret in column 0 in accent,
/// bold, then a space.
fn is_target(a: &App, y: u16) -> bool {
    let buf = buffer(a);
    let caret = &buf[(0, y)];
    caret.symbol() == crate::sidebar::caret_glyph(a.tier)
        && caret.fg == color(a.theme.accent)
        && caret.modifier.contains(Modifier::BOLD)
        && buf[(1, y)].symbol() == " "
}

fn target_rows(a: &App) -> usize {
    let buf = buffer(a);
    (0..a.size.1)
        .filter(|y| buf[(0, *y)].symbol() == crate::sidebar::caret_glyph(a.tier))
        .count()
}

/// Whether the text of row `y` is dimmed: muted, not bold, no band.
fn dimmed(a: &App, y: u16) -> bool {
    let buf = buffer(a);
    let c = &buf[(5, y)];
    c.fg == color(a.theme.muted)
        && !c.modifier.contains(Modifier::BOLD)
        && !c.modifier.contains(Modifier::REVERSED)
        && c.bg == color(a.theme.sidebar_bg)
}

fn screen_rows(a: &App) -> Vec<String> {
    (0..a.size.1).map(|y| text(&buffer(a), y)).collect()
}

#[test]
fn the_target_row_has_a_caret_and_the_dragged_row_is_dimmed() {
    let still = screen_rows(&app());
    let names = |rows: &[String]| -> Vec<String> {
        rows.iter().map(|r| r.chars().skip(1).collect()).collect()
    };

    // A panel dragged up: the target is the panel above.
    let mut a = app();
    down(&mut a, 5, TESTS);
    assert_eq!(target_rows(&a), 0, "a pending press marks nothing");
    drag(&mut a, 5, CLAUDE);
    assert!(is_target(&a, CLAUDE) && dimmed(&a, TESTS));
    assert_eq!(target_rows(&a), 1);
    // The list did not move: the other rows are the same (the padding rows and the bar
    // included; the last row has the floating bar), the target's content is two columns to
    // the right.
    let now = screen_rows(&a);
    let target = usize::from(CLAUDE);
    for y in (0..23).filter(|y| *y != target) {
        assert_eq!(names(&now)[y], names(&still)[y], "row {y}");
    }
    assert!(now[target].starts_with("\u{27a4} "), "{}", now[target]);
    let shifted: String = now[target].chars().skip(2).take(10).collect();
    let normal: String = still[target].chars().take(10).collect();
    assert_eq!(shifted, normal);
    // Down: the target is the panel below.
    let mut a = app();
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    assert!(is_target(&a, TESTS) && dimmed(&a, CLAUDE));
    // Clamped inside the space, from another space's row or the gap row between them.
    drag(&mut a, 5, API);
    assert!(is_target(&a, TESTS));
    drag(&mut a, 5, GAP);
    assert!(is_target(&a, TESTS));
    assert_eq!(target_rows(&a), 1);
    // On its own place: no highlight, only the dimmed dragged row.
    drag(&mut a, 5, CLAUDE);
    assert_eq!(target_rows(&a), 0);
    assert!(dimmed(&a, CLAUDE));
    // Dropped and answered, or cancelled: nothing.
    drag(&mut a, 5, TESTS);
    up(&mut a, 5, TESTS);
    assert_eq!(target_rows(&a), 0);
    assert!(!dimmed(&a, CLAUDE));
    // The post-drop preview shows until the answer.
    assert_eq!(preview(&a), "P1 p3 p5 p4 _ P2 p6 _ P7 n _ P8");
    a.on_server(ServerMsg::ActionResult(Ok(())));
    assert_eq!(preview(&a), "P1 p3 p4 p5 _ P2 p6 _ P7 n _ P8");
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, TESTS);
    assert_eq!(target_rows(&a), 1);
    key(&mut a, ct::KeyCode::Esc);
    assert_eq!(target_rows(&a), 0);
    assert!(!dimmed(&a, CLAUDE));

    // A space: the target is the space's own row, never its panels.
    let mut a = app();
    down(&mut a, 5, SPACE);
    drag(&mut a, 5, API);
    assert!(is_target(&a, BUDGET) && dimmed(&a, SPACE));
    assert_eq!(target_rows(&a), 1);
    assert!(text(&buffer(&a), BUDGET).contains("budget"));
}

#[test]
fn the_shifted_row_keeps_its_content_inside_the_sidebar() {
    let mut view = mockup();
    view.projects = vec![project(
        1,
        "big",
        false,
        vec![
            panel(3, "short", 1),
            panel(
                4,
                "a very long panel name that cannot fit in the sidebar",
                2,
            ),
        ],
    )];
    view.active_project = Some(ProjectId(1));
    view.active_panel = Some(PanelId(3));
    let mut a = app_at(&Config::default(), (100, 24), view);
    // The list: `big`, `short`, then the long panel.
    let long = LIST + 2;
    let normal = text(&buffer(&a), long);
    down(&mut a, 5, LIST + 1);
    drag(&mut a, 5, long);
    let buf = buffer(&a);
    let row: Vec<&str> = (0..28).map(|x| buf[(x, long)].symbol()).collect();
    assert_eq!(&row[..2], ["\u{27a4}", " "]);
    // The name is cut with `…` and stays inside the sidebar.
    let line: String = row.concat();
    assert!(line.contains('…'), "{line}");
    assert!(line.trim_end().ends_with('…'), "{line}");
    assert_eq!(buf[(28, long)].symbol(), "│");
    assert!(normal.contains('…'));
    // A space drag shifts the space row, its glyph included.
    let mut a = app();
    down(&mut a, 5, SPACE);
    drag(&mut a, 5, API);
    let row = text(&buffer(&a), BUDGET);
    assert!(row.starts_with("\u{27a4}   budget"), "{row}");
}

#[test]
fn the_caret_follows_the_tier() {
    use crate::tier::Tier;
    for (tier, glyph) in [
        (Tier::Unicode, "\u{27a4}"),
        (Tier::Nerd, "\u{f0da}"),
        (Tier::Image, "\u{f0da}"),
    ] {
        let mut a = app_at(&Config::default(), (100, 24), mockup());
        a.tier = tier;
        down(&mut a, 5, CLAUDE);
        drag(&mut a, 5, TESTS);
        let buf = buffer(&a);
        assert_eq!(buf[(0, TESTS)].symbol(), glyph, "{tier:?}");
        assert_eq!(buf[(0, TESTS)].fg, color(a.theme.accent));
        assert!(buf[(0, TESTS)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(1, TESTS)].symbol(), " ");
    }
}

#[test]
fn the_caret_is_drawn_outside_the_band_of_a_banded_target() {
    let mut a = app();
    // `editor` is the active panel, with the band.
    down(&mut a, 5, CLAUDE);
    drag(&mut a, 5, EDITOR);
    let buf = buffer(&a);
    assert!(is_target(&a, EDITOR));
    for x in [0, 1] {
        assert!(
            !buf[(x, EDITOR)].modifier.contains(Modifier::REVERSED),
            "col {x}"
        );
    }
    assert!(buf[(2, EDITOR)].modifier.contains(Modifier::REVERSED));
    assert!(buf[(27, EDITOR)].modifier.contains(Modifier::REVERSED));
}
