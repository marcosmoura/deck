//! The new-panel dialog: every way in, its rows and title, keys, mouse, actions, both looks.

use std::path::PathBuf;
use std::time::Instant;

use deck_core::action::{Action as Act, ActionError, PanelLaunch};
use deck_core::agents::AgentKind;
use deck_core::config::Config;
use deck_core::model::{PanelId, ProjectId, SessionView};
use deck_core::protocol::{ClientMsg, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

use crate::app::{App, ERROR_FLASH_FOR, Out};
use crate::draw::{color, draw};
use crate::mirror::tests::{frame, mockup, no_sidebar, panel, project};
use crate::sidebar::{Hover, SIDEBAR_HINTS, Sel};
use crate::surface::Outer;

const LEFT: ct::MouseButton = ct::MouseButton::Left;

fn app_with(config: &Config, size: (u16, u16), view: SessionView) -> App {
    let mut app = App::new(config, size, &[])
        .with_dirs(PathBuf::from("/work/proj"), Some(PathBuf::from("/home/me")));
    app.on_server(ServerMsg::SessionView(view));
    if let Some(terminal) = app.mirror.focused_id() {
        let mut f = frame(true, (40, 10), vec![]);
        f.terminal = terminal;
        app.on_server(ServerMsg::Frame(f));
    }
    app
}

fn config() -> Config {
    Config {
        sidebar_width: 28,
        ..Config::default()
    }
}

fn app() -> App {
    app_with(&config(), (100, 24), mockup())
}

/// [`config`] with the sidebar collapsed: its `+` chip is where the `New` chip's icon is.
fn collapsed() -> Config {
    Config {
        sidebar_collapsed: true,
        ..config()
    }
}

/// [`app`] in the filled look, on the terminal of `mock.py`.
fn filled(mut a: App) -> App {
    a.outer = Outer::new(
        Some((0xcd, 0xd6, 0xf4)),
        Some((0x1e, 0x1e, 0x2e)),
        [None; 16],
    );
    assert!(a.filled());
    a
}

fn no_space() -> SessionView {
    SessionView {
        projects: vec![],
        active_project: None,
        active_panel: None,
        ..mockup()
    }
}

fn key(code: ct::KeyCode, mods: ct::KeyModifiers) -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(code, mods))
}

fn press(a: &mut App, code: ct::KeyCode) -> Vec<Out> {
    a.on_event(key(code, ct::KeyModifiers::NONE), Instant::now())
}

fn ctrl(a: &mut App, c: char) -> Vec<Out> {
    a.on_event(
        key(ct::KeyCode::Char(c), ct::KeyModifiers::CONTROL),
        Instant::now(),
    )
}

fn ch(a: &mut App, c: char) -> Vec<Out> {
    let mods = if c.is_uppercase() {
        ct::KeyModifiers::SHIFT
    } else {
        ct::KeyModifiers::NONE
    };
    a.on_event(key(ct::KeyCode::Char(c), mods), Instant::now())
}

fn prefix(a: &mut App) {
    a.on_event(
        key(ct::KeyCode::Char(' '), ct::KeyModifiers::ALT),
        Instant::now(),
    );
}

fn mouse(a: &mut App, kind: ct::MouseEventKind, column: u16, row: u16) -> Vec<Out> {
    a.on_event(
        ct::Event::Mouse(ct::MouseEvent {
            kind,
            column,
            row,
            modifiers: ct::KeyModifiers::NONE,
        }),
        Instant::now(),
    )
}

fn moved(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    mouse(a, ct::MouseEventKind::Moved, column, row)
}

fn down(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    mouse(a, ct::MouseEventKind::Down(LEFT), column, row)
}

fn click(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    let mut outs = down(a, column, row);
    outs.extend(mouse(a, ct::MouseEventKind::Up(LEFT), column, row));
    outs
}

fn act(a: Act) -> Out {
    Out::Send(ClientMsg::Action(a))
}

fn launch(project: u64, kind: AgentKind) -> Out {
    act(Act::NewPanelWith {
        project: ProjectId(project),
        launch: PanelLaunch::Agent(kind),
    })
}

fn buffer(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn text(buf: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| buf[(x, y)].symbol()).collect()
}

fn sel(a: &App) -> usize {
    a.menu.as_ref().unwrap().cursor.selected
}

/// The bottom bar of the 24-row window is on row 22, above the sidebar's padding row; its
/// `+ New` chip is on columns 1..9.
const BAR: u16 = 22;
const NEW_CHIP: u16 = 3;
/// In the 100 by 24 window the dialog is `medium`, 60 columns from column 20, from row 6 (a
/// quarter of the way down) to row 13: its title on row 7, its text from column 24 to 75,
/// its rows on rows 9 to 12.
const X: u16 = 20;
const TOP: u16 = 6;
const HEADER: u16 = 7;
const TEXT_X: u16 = 24;
const RIGHT: u16 = 76;
const ROWS: u16 = 9;
/// `mock.py`'s `PANEL`, `SELECT` and `MUTED` for its terminal.
const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
const SELECT: Color = Color::Rgb(0x36, 0x37, 0x49);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);

/// The dialog of `budget` (project 2), opened by selecting it in sidebar focus and clicking
/// `+ New`.
fn open_by_click() -> App {
    let mut a = app();
    prefix(&mut a);
    press(&mut a, ct::KeyCode::Tab);
    for _ in 0..3 {
        press(&mut a, ct::KeyCode::Down);
    }
    assert_eq!(a.selection, Some(Sel::Project(ProjectId(2))));
    assert!(click(&mut a, NEW_CHIP, BAR).is_empty());
    assert_eq!(a.menu.as_ref().map(|m| m.project), Some(ProjectId(2)));
    a
}

#[test]
fn project_rows_have_no_button_and_keep_their_counts_under_the_pointer() {
    let view = SessionView {
        projects: vec![
            project(1, "terminal-multiplexer", true, vec![panel(3, "a", 1)]),
            project(2, "budget", false, vec![panel(6, "api", 1)]),
        ],
        active_project: Some(ProjectId(2)),
        active_panel: Some(PanelId(6)),
        ..mockup()
    };
    let mut a = app_with(&config(), (100, 24), view);
    // The first space is on row 3, under the padding row, the header and its blank row.
    assert_eq!(text(&buffer(&a), 3, 0, 29), "  terminal-multiplexer 1 ▸  │");
    moved(&mut a, 10, 3);
    assert_eq!(a.hover, Some(Hover::Row(Sel::Project(ProjectId(1)))));
    assert_eq!(text(&buffer(&a), 3, 0, 29), "  terminal-multiplexer 1 ▸  │");
}

#[test]
fn the_new_chip_has_the_hover_background_under_the_pointer_and_is_muted_otherwise() {
    let mut a = app();
    let buf = buffer(&a);
    assert_eq!(text(&buf, BAR, 0, 29), "  +  New          ↻  Resume │");
    assert_eq!(buf[(NEW_CHIP, BAR)].fg, color(a.theme.muted));
    moved(&mut a, NEW_CHIP, BAR);
    assert_eq!(a.hover, Some(Hover::New));
    let buf = buffer(&a);
    let cell = &buf[(NEW_CHIP, BAR)];
    assert_eq!(cell.bg, color(a.theme.hover));
    assert_eq!(cell.fg, color(a.theme.sidebar_fg));
    // Moving along the chip does not redraw; leaving it does.
    assert!(a.take_dirty());
    moved(&mut a, NEW_CHIP + 1, BAR);
    assert!(!a.take_dirty());
    moved(&mut a, 20, 5);
    assert!(a.take_dirty());
}

#[test]
fn the_new_chip_opens_the_dialog_for_the_selected_space_else_the_active_one() {
    // No sidebar focus: the active space (1).
    let mut a = app();
    assert!(click(&mut a, NEW_CHIP, BAR).is_empty());
    let menu = a.menu.as_ref().unwrap();
    assert_eq!((menu.project, menu.cursor.selected), (ProjectId(1), 0));
    assert!(a.overlay_open());
    // Sidebar focus on a panel of another space: that panel's space.
    let mut a = app();
    prefix(&mut a);
    press(&mut a, ct::KeyCode::Tab);
    for _ in 0..4 {
        press(&mut a, ct::KeyCode::Down);
    }
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(2), PanelId(6))));
    click(&mut a, NEW_CHIP, BAR);
    assert_eq!(a.menu.as_ref().unwrap().project, ProjectId(2));
    // A click that starts on the chip and ends elsewhere does nothing.
    let mut a = app();
    down(&mut a, NEW_CHIP, BAR);
    mouse(&mut a, ct::MouseEventKind::Up(LEFT), 20, 5);
    assert!(a.menu.is_none());
}

#[test]
fn prefix_s_opens_the_dialog_for_the_active_space() {
    let mut a = app();
    prefix(&mut a);
    assert!(ch(&mut a, 's').is_empty());
    assert_eq!(a.menu.as_ref().unwrap().project, ProjectId(1));
}

#[test]
fn s_in_sidebar_focus_opens_the_dialog_for_the_selected_space_or_the_space_of_the_panel() {
    let mut a = app();
    prefix(&mut a);
    press(&mut a, ct::KeyCode::Tab);
    for _ in 0..3 {
        press(&mut a, ct::KeyCode::Down);
    }
    assert_eq!(a.selection, Some(Sel::Project(ProjectId(2))));
    ch(&mut a, 's');
    assert_eq!(a.menu.as_ref().unwrap().project, ProjectId(2));
    press(&mut a, ct::KeyCode::Esc);
    assert!(a.menu.is_none());
    // On a panel row, the panel's space.
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(2), PanelId(6))));
    ch(&mut a, 's');
    assert_eq!(a.menu.as_ref().unwrap().project, ProjectId(2));
}

#[test]
fn every_way_in_opens_the_same_centred_dialog() {
    let rect = |a: &App| a.menu_layout().unwrap().frame.rect;
    let mut ways: Vec<App> = Vec::new();
    // `prefix s`.
    let mut a = app();
    prefix(&mut a);
    ch(&mut a, 's');
    ways.push(a);
    // `s` in sidebar focus.
    let mut a = app();
    prefix(&mut a);
    press(&mut a, ct::KeyCode::Tab);
    ch(&mut a, 's');
    ways.push(a);
    // The `New` chip.
    let mut a = app();
    click(&mut a, NEW_CHIP, BAR);
    ways.push(a);
    // The collapsed sidebar's `+` chip.
    let mut a = app_with(&collapsed(), (100, 24), mockup());
    click(&mut a, NEW_CHIP, BAR);
    ways.push(a);
    // A space's `New panel` item, opened at the pointer.
    let mut a = app();
    mouse(
        &mut a,
        ct::MouseEventKind::Down(ct::MouseButton::Right),
        3,
        3,
    );
    mouse(&mut a, ct::MouseEventKind::Up(ct::MouseButton::Right), 3, 3);
    assert!(a.context.is_some());
    ch(&mut a, '2');
    ways.push(a);
    for (i, a) in ways.iter().enumerate() {
        assert_eq!(
            a.menu.as_ref().map(|m| m.project),
            Some(ProjectId(1)),
            "{i}"
        );
        assert_eq!(rect(a), Rect::new(X, TOP, 60, 8), "{i}");
        assert!(a.context.is_none(), "{i}");
    }
}

#[test]
fn without_a_space_every_way_in_says_no_space() {
    let empty = || app_with(&config(), (100, 24), no_space());
    let mut a = empty();
    assert!(click(&mut a, NEW_CHIP, BAR).is_empty());
    assert!(a.menu.is_none());
    assert_eq!(a.flash().unwrap().text, "no space");
    let mut a = empty();
    prefix(&mut a);
    ch(&mut a, 's');
    assert!(a.menu.is_none());
    assert_eq!(a.flash().unwrap().text, "no space");
    let mut a = empty();
    prefix(&mut a);
    press(&mut a, ct::KeyCode::Tab);
    assert!(a.sidebar_focus);
    ch(&mut a, 's');
    assert!(a.menu.is_none());
    assert_eq!(a.flash().unwrap().text, "no space");
    // The collapsed sidebar's `+` chip.
    let mut a = app_with(&collapsed(), (100, 24), no_space());
    assert_eq!(a.hover_at(NEW_CHIP, BAR), Some(Hover::New));
    assert!(click(&mut a, NEW_CHIP, BAR).is_empty());
    assert!(a.menu.is_none());
    assert_eq!(a.flash().unwrap().text, "no space");
}

#[test]
fn the_dialog_has_its_title_and_four_rows_with_icons_and_digits() {
    let a = filled(open_by_click());
    let buf = buffer(&a);
    let layout = a.menu_layout().unwrap();
    assert_eq!(layout.frame.rect, Rect::new(X, TOP, 60, 8));
    assert_eq!(
        text(&buf, HEADER, TEXT_X, TEXT_X + 20),
        "New panel in budget "
    );
    assert!(buf[(TEXT_X, HEADER)].modifier.contains(Modifier::BOLD));
    assert_eq!(text(&buf, HEADER, RIGHT - 3, RIGHT), "esc");
    assert_eq!(buf[(RIGHT - 1, HEADER)].fg, MUTED);
    // Each row: the icon at the text's left edge, the name three columns in, the digit at
    // the text's right edge.
    for (i, name) in ["Terminal", "Claude", "OpenCode", "Antigravity"]
        .iter()
        .enumerate()
    {
        let y = ROWS + u16::try_from(i).unwrap();
        let lead = if i == 0 { "┃   " } else { "    " };
        assert_eq!(text(&buf, y, X, TEXT_X), lead, "{name}");
        assert_ne!(buf[(TEXT_X, y)].symbol(), " ", "{name}: an icon");
        let end = TEXT_X + 3 + u16::try_from(name.len()).unwrap();
        assert_eq!(text(&buf, y, TEXT_X + 2, end + 1), format!(" {name} "));
        assert_eq!(text(&buf, y, end, RIGHT - 1).trim(), "", "{name}");
        assert_eq!(text(&buf, y, RIGHT, X + 60), "    ", "{name}");
    }
    // The selected row: the `selected` shade across the dialog and the accent bar.
    for x in X..X + 60 {
        assert_eq!(buf[(x, ROWS)].bg, SELECT, "{x}");
        assert_eq!(buf[(x, ROWS + 1)].bg, PANEL, "{x}");
    }
    assert_eq!(buf[(X, ROWS)].symbol(), "┃");
    // The names in the text colour, the digits right-aligned in muted at the text's edge.
    assert_eq!(text(&buf, ROWS + 1, TEXT_X + 3, TEXT_X + 9), "Claude");
    assert_eq!(buf[(TEXT_X + 3, ROWS + 1)].fg, Color::Reset);
    for (i, digit) in ["1", "2", "3", "4"].iter().enumerate() {
        let y = ROWS + u16::try_from(i).unwrap();
        assert_eq!(buf[(RIGHT - 1, y)].symbol(), *digit);
        assert_eq!(buf[(RIGHT - 1, y)].fg, MUTED);
    }
    assert_eq!(text(&buf, ROWS + 3, TEXT_X + 3, TEXT_X + 14), "Antigravity");
    // Claude's icon in its brand colour.
    assert_ne!(buf[(TEXT_X, ROWS + 1)].fg, Color::Reset);
    // The blank row under the rows, then the screen behind, darkened.
    assert_eq!(text(&buf, ROWS + 4, X, X + 60), " ".repeat(60));
    // The sidebar's `panel` shade, darkened.
    assert_eq!(buf[(0, 0)].bg, Color::Rgb(15, 15, 22));
}

#[test]
fn a_long_space_name_and_a_wide_one_are_cut_with_an_ellipsis() {
    // The title has the text's 52 columns less `esc` and a blank: 48.
    for (name, shown) in [
        (
            "an-extremely-long-space-name-that-goes-on-and-on",
            "New panel in an-extremely-long-space-name-that-…",
        ),
        (
            "項目項目項目項目項目項目項目項目項目項目",
            // A wide character's second cell reads as a blank here.
            "New panel in 項 目 項 目 項 目 項 目 項 目 項 目 項 目 項 目 項 …",
        ),
    ] {
        let view = SessionView {
            projects: vec![project(1, name, false, vec![panel(3, "a", 1)])],
            active_project: Some(ProjectId(1)),
            active_panel: Some(PanelId(3)),
            ..mockup()
        };
        let mut a = app_with(&config(), (100, 24), view);
        prefix(&mut a);
        ch(&mut a, 's');
        let buf = buffer(&a);
        let title = text(&buf, HEADER, TEXT_X, RIGHT - 4);
        assert_eq!(title.trim_end(), shown, "{name}");
        // `esc` and the blank before it stay.
        assert_eq!(text(&buf, HEADER, RIGHT - 4, RIGHT), " esc");
    }
}

#[test]
fn the_keys_move_around_the_ends_and_choose() {
    let mut a = open_by_click();
    ch(&mut a, 'j');
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(sel(&a), 2);
    ctrl(&mut a, 'p');
    assert_eq!(sel(&a), 1);
    ctrl(&mut a, 'n');
    ch(&mut a, 'k');
    press(&mut a, ct::KeyCode::Up);
    assert_eq!(sel(&a), 0);
    // Around the ends, as every list.
    press(&mut a, ct::KeyCode::Up);
    assert_eq!(sel(&a), 3);
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(sel(&a), 0);
    press(&mut a, ct::KeyCode::Up);
    // Other letters, the prefix and the sidebar's keys do nothing while it is open.
    assert!(ch(&mut a, 'c').is_empty());
    prefix(&mut a);
    assert!(ch(&mut a, 'x').is_empty());
    assert!(!a.armed && a.modal.is_none() && a.menu.is_some());
    assert_eq!(
        press(&mut a, ct::KeyCode::Enter),
        [launch(2, AgentKind::Antigravity)]
    );
    assert!(a.menu.is_none());
}

#[test]
fn the_digits_choose_the_rows_and_esc_and_q_close() {
    let mut a = open_by_click();
    assert_eq!(
        ch(&mut a, '1'),
        [act(Act::NewPanel {
            project: ProjectId(2),
            name: None
        })]
    );
    let mut a = open_by_click();
    assert_eq!(ch(&mut a, '2'), [launch(2, AgentKind::Claude)]);
    let mut a = open_by_click();
    assert_eq!(ch(&mut a, '3'), [launch(2, AgentKind::OpenCode)]);
    assert!(a.menu.is_none());
    let mut a = open_by_click();
    assert_eq!(ch(&mut a, '4'), [launch(2, AgentKind::Antigravity)]);
    assert!(a.menu.is_none());
    let mut a = open_by_click();
    assert!(ch(&mut a, '5').is_empty() && a.menu.is_some());
    press(&mut a, ct::KeyCode::Esc);
    assert!(a.menu.is_none());
    let mut a = open_by_click();
    ch(&mut a, 'q');
    assert!(a.menu.is_none());
}

#[test]
fn an_accepted_launch_leaves_the_sidebar_focus_and_a_refused_one_does_not() {
    for (result, left) in [
        (Ok(()), true),
        (
            Err(ActionError::ProgramNotFound {
                program: "claude".into(),
                kind: AgentKind::Claude,
                key: "command".into(),
            }),
            false,
        ),
    ] {
        let mut a = app();
        prefix(&mut a);
        press(&mut a, ct::KeyCode::Tab);
        ch(&mut a, 's');
        ch(&mut a, '2');
        assert!(a.sidebar_focus, "not before the answer");
        a.on_server(ServerMsg::ActionResult(result));
        assert_eq!(!a.sidebar_focus, left);
    }
}

#[test]
fn choosing_on_a_folded_space_also_unfolds_it() {
    let mut a = app();
    // `dotfiles` (project 8) is folded in the mockup.
    a.open_new_menu(Some(ProjectId(8)), Instant::now());
    assert_eq!(
        ch(&mut a, '1'),
        [
            act(Act::NewPanel {
                project: ProjectId(8),
                name: None
            }),
            act(Act::SetProjectCollapsed {
                project: ProjectId(8),
                collapsed: false
            })
        ]
    );
    // An open space only gets the launch.
    a.open_new_menu(Some(ProjectId(2)), Instant::now());
    assert_eq!(ch(&mut a, '2').len(), 1);
}

#[test]
fn hover_selects_and_a_click_on_a_row_chooses_it() {
    let mut a = open_by_click();
    // The fourth row, anywhere across the dialog.
    moved(&mut a, X + 1, ROWS + 3);
    assert_eq!(sel(&a), 3);
    assert!(a.take_dirty());
    moved(&mut a, X + 2, ROWS + 3);
    assert!(!a.take_dirty());
    // The header and the blank rows are not rows.
    moved(&mut a, TEXT_X, HEADER);
    moved(&mut a, TEXT_X, ROWS + 4);
    assert_eq!(sel(&a), 3);
    assert!(click(&mut a, TEXT_X, ROWS + 4).is_empty());
    assert!(click(&mut a, TEXT_X, HEADER).is_empty());
    assert!(a.menu.is_some());
    assert_eq!(
        down(&mut a, X + 59, ROWS + 1),
        [launch(2, AgentKind::Claude)]
    );
    assert!(a.menu.is_none());
    // The release of that click reaches nobody.
    assert!(mouse(&mut a, ct::MouseEventKind::Up(LEFT), 12, 10).is_empty());
}

#[test]
fn a_click_on_esc_or_outside_closes_the_dialog_and_goes_no_further() {
    let mut a = open_by_click();
    assert!(click(&mut a, RIGHT - 2, HEADER).is_empty());
    assert!(a.menu.is_none());
    // On the row `empty` (row 11), which a click would fold, and on the panel area.
    let mut a = open_by_click();
    assert!(click(&mut a, 3, 11).is_empty());
    assert!(a.menu.is_none());
    assert_eq!(a.selection, Some(Sel::Project(ProjectId(2))));
    let mut a = open_by_click();
    assert!(click(&mut a, 90, 20).is_empty());
    assert!(a.menu.is_none());
    // The bar's chip under it is outside too, and does not open it again.
    let mut a = open_by_click();
    assert!(click(&mut a, NEW_CHIP, BAR).is_empty());
    assert!(a.menu.is_none());
}

#[test]
fn a_click_outside_is_not_forwarded_to_a_terminal_that_reports_the_mouse() {
    let mut a = app();
    let mut f = frame(false, (40, 10), vec![]);
    f.terminal = a.mirror.focused_id().unwrap();
    f.modes = deck_core::protocol::Modes(
        deck_core::protocol::Modes::MOUSE_CLICK | deck_core::protocol::Modes::SGR_MOUSE,
    );
    a.on_server(ServerMsg::Frame(f));
    // Without the dialog the click reaches the program; the cell is above the dialog.
    assert!(!click(&mut a, 40, 5).is_empty());
    a.open_new_menu(Some(ProjectId(2)), Instant::now());
    assert!(down(&mut a, 40, 5).is_empty());
    assert!(a.menu.is_none());
    assert!(mouse(&mut a, ct::MouseEventKind::Up(LEFT), 40, 5).is_empty());
}

#[test]
fn the_wheel_and_the_pointer_never_reach_under_the_dialog() {
    let mut a = open_by_click();
    for kind in [
        ct::MouseEventKind::ScrollDown,
        ct::MouseEventKind::ScrollUp,
        ct::MouseEventKind::Moved,
    ] {
        assert!(mouse(&mut a, kind, TEXT_X, ROWS - 1).is_empty());
        assert!(mouse(&mut a, kind, 3, 4).is_empty());
    }
    assert_eq!(a.sidebar_offset, 0);
    assert_eq!(a.hover, None);
    assert_eq!(sel(&a), 0);
}

#[test]
fn an_error_flashes_for_four_seconds_and_the_dialog_is_already_closed() {
    let mut a = open_by_click();
    ch(&mut a, '3');
    let now = Instant::now();
    a.on_server(ServerMsg::ActionResult(Err(ActionError::ProgramNotFound {
        program: "opencode".into(),
        kind: AgentKind::OpenCode,
        key: "command".into(),
    })));
    let flash = a.flash().unwrap();
    let (text, until) = (&flash.text, flash.until.unwrap());
    assert_eq!(
        text,
        "\"opencode\" not found in PATH (set [agents.opencode] command)"
    );
    assert!(a.flash_error());
    assert!(until >= now + ERROR_FLASH_FOR - std::time::Duration::from_millis(50));
    assert!(a.menu.is_none());
}

#[test]
fn a_space_removed_meanwhile_closes_the_dialog_with_a_toast() {
    let mut a = open_by_click();
    let mut view = mockup();
    view.projects.retain(|p| p.id != ProjectId(2));
    a.on_server(ServerMsg::SessionView(view));
    assert!(a.menu.is_none());
    assert_eq!(a.flash().unwrap().text, "space \"budget\" was closed");
    assert!(!a.flash_error());
}

#[test]
fn a_new_menu_key_override_moves_the_binding() {
    let config = Config::parse("[keys]\nnew_menu = \"M\"").unwrap().config;
    let mut a = app_with(&config, (100, 24), mockup());
    prefix(&mut a);
    ch(&mut a, 's');
    assert!(a.menu.is_none());
    prefix(&mut a);
    ch(&mut a, 'M');
    assert!(a.menu.is_some());
    let rows = a.bindings.commands();
    let row = rows
        .iter()
        .find(|r| r.text == "New session: terminal or agent");
    assert!(row.unwrap().keys.ends_with(" M"), "{row:?}");
}

#[test]
fn the_dialog_is_part_of_the_projects_help_group_and_the_sidebar_hints() {
    let a = app();
    let row = a
        .bindings
        .commands()
        .into_iter()
        .find(|r| r.keys.ends_with(" s"))
        .unwrap();
    assert_eq!(row.text, "New session: terminal or agent");
    assert_eq!(row.group, deck_core::config::HelpGroup::Projects);
    assert!(SIDEBAR_HINTS.contains(&("s", "session")));
    assert!(!SIDEBAR_HINTS.iter().any(|&(k, _)| k == "n"));
}

#[test]
fn the_bordered_look_draws_the_dialog_with_a_border_in_the_same_rect() {
    let mut a = open_by_click();
    let buf = buffer(&a);
    let rect = a.menu_layout().unwrap().frame.rect;
    assert_eq!(rect, Rect::new(X, TOP, 60, 8));
    assert_eq!(buf[(X, TOP)].symbol(), "╭");
    assert_eq!(buf[(X + 59, TOP + 7)].symbol(), "╯");
    assert_eq!(
        text(&buf, HEADER, TEXT_X, TEXT_X + 19),
        "New panel in budget"
    );
    // The selected row is the reversed band inside the side borders.
    assert_eq!(buf[(X, ROWS)].symbol(), "│");
    assert!(!buf[(X, ROWS)].modifier.contains(Modifier::REVERSED));
    assert!((X + 1..X + 59).all(|x| buf[(x, ROWS)].modifier.contains(Modifier::REVERSED)));
    assert!(
        !buf[(TEXT_X, ROWS + 1)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    // No darkening.
    assert_eq!(buf[(90, 20)].bg, Color::Reset);
    // A click hits the same row as in the filled look.
    assert_eq!(
        click(&mut a, X + 1, ROWS + 2),
        [launch(2, AgentKind::OpenCode)]
    );
}

#[test]
fn a_window_too_small_for_the_dialog_draws_nothing_and_the_keys_still_work() {
    let mut a = app_with(&no_sidebar(), (40, 7), mockup());
    a.open_new_menu(Some(ProjectId(2)), Instant::now());
    assert_eq!(a.menu_layout(), None);
    let buf = buffer(&a);
    let joined: String = (0..7).map(|y| text(&buf, y, 0, 40)).collect();
    assert!(!joined.contains("New panel"), "{joined}");
    // The pointer does nothing; the keys do what they do.
    assert!(click(&mut a, 5, 3).is_empty());
    assert!(a.menu.is_some());
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(
        press(&mut a, ct::KeyCode::Enter),
        [launch(2, AgentKind::Claude)]
    );
    // Eight rows are enough.
    let mut a = app_with(&no_sidebar(), (40, 8), mockup());
    a.open_new_menu(Some(ProjectId(2)), Instant::now());
    assert!(a.menu_layout().is_some());
}

/// An app in Ghostty: images on, 24-bit colour, with the dialog of `budget` open.
fn menu_with_images() -> App {
    let mut a = open_by_click();
    a.truecolor = true;
    a.tier = crate::tier::Tier::Image;
    a.images = Some(crate::graphics::Images::new(
        Some((10, 20, 30)),
        Some((1, 1, 1)),
        [None; 16],
    ));
    a
}

/// The id of the image drawn in the two cells at `x`, `y`, when it is a whole logo.
fn logo_at(buf: &Buffer, x: u16, y: u16) -> Option<u32> {
    let (first, second) = (&buf[(x, y)], &buf[(x + 1, y)]);
    if first.symbol() != "\u{10EEEE}\u{0305}\u{0305}"
        || second.symbol() != "\u{10EEEE}\u{0305}\u{030D}"
        || !first.modifier.is_empty()
    {
        return None;
    }
    match first.fg {
        Color::Rgb(r, g, b) => Some(u32::from_be_bytes([0, r, g, b])),
        _ => None,
    }
}

#[test]
fn with_images_the_rows_draw_logos_sent_before_the_frame() {
    let mut a = menu_with_images();
    // Not sent yet: text icons.
    let claude = ROWS + 1;
    assert_eq!(text(&buffer(&a), claude, TEXT_X, TEXT_X + 2), "\u{ec82} ");
    let mut sink = Vec::new();
    a.send_images(&mut sink).unwrap();
    let buf = buffer(&a);
    // All four rows have image masks; each logo is its own image.
    let ids: Vec<u32> = (ROWS..ROWS + 4)
        .map(|y| logo_at(&buf, TEXT_X, y).unwrap_or_else(|| panic!("no logo on row {y}")))
        .collect();
    assert!(
        ids.iter().enumerate().all(|(i, id)| !ids[..i].contains(id)),
        "{ids:?}"
    );
    let images = a.images.as_ref().unwrap();
    for id in &ids {
        assert!(images.order.iter().any(|(i, _)| i == id), "{id:x}");
    }
    // Labels and digits sit where they did.
    assert_eq!(text(&buf, claude, TEXT_X + 3, TEXT_X + 9), "Claude");
    assert_eq!(text(&buf, claude, RIGHT - 1, RIGHT), "2");
}

#[test]
fn the_selected_logo_is_sent_in_the_selection_colour() {
    // OpenCode: Claude's logo keeps its own colour.
    let mut a = menu_with_images();
    press(&mut a, ct::KeyCode::Down);
    press(&mut a, ct::KeyCode::Down);
    let mut sink = Vec::new();
    a.send_images(&mut sink).unwrap();
    let buf = buffer(&a);
    let pair_of = |id: u32| {
        a.images
            .as_ref()
            .unwrap()
            .order
            .iter()
            .find(|(i, _)| *i == id)
            .unwrap()
            .1
    };
    let id = logo_at(&buf, TEXT_X, ROWS + 2).expect("logo on the selected row");
    // The bordered look's band is reversed over default colours here: the logo shows the
    // outer background.
    let band = crate::draw::selection(&a.theme, a.dialog_kit().base());
    let shown = a.images.as_ref().unwrap().cell_for(band).0;
    assert_eq!(pair_of(id).rgb, shown);
    // An unselected logo is sent in another colour.
    let other = logo_at(&buf, TEXT_X, ROWS + 1).unwrap();
    assert_ne!(pair_of(other).rgb, pair_of(id).rgb);
}
