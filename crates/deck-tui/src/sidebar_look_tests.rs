//! The sidebar in the two looks: the cells of `reference/mock.py` (`sidebar`,
//! `sidebar_collapsed`) in the filled look, and the same texts in the same cells in the
//! bordered look.

use std::time::Instant;

use deck_core::agents::{AgentKind, AgentStatus};
use deck_core::config::Config;
use deck_core::model::{PanelId, ProjectId, SessionView, TerminalId};
use deck_core::protocol::ServerMsg;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::style::{Color, Modifier};

use crate::app::{App, TIP_DELAY};
use crate::colors::{Answers, Rgb};
use crate::convert::{antigravity_color, claude_color};
use crate::draw::draw;
use crate::icons_tests::agent;
use crate::mirror::tests::{frame, panel, project};
use crate::sidebar::{Hover, RowDrag, Sel, caret_glyph};
use crate::surface::{BAR, Outer, contrast};

/// The terminal `mock.py` is drawn for: Catppuccin Mocha.
const BG: Rgb = (0x1e, 0x1e, 0x2e);
const FG: Rgb = (0xcd, 0xd6, 0xf4);
/// `mock.py`'s `PANEL`, `ELEMENT`, `SELECT` and `MUTED` for that terminal.
const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
const ELEMENT: Color = Color::Rgb(0x2d, 0x2e, 0x3f);
const SELECT: Color = Color::Rgb(0x36, 0x37, 0x49);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);
/// `ACCENT`, `WARN` and `OK` are the terminal's own palette entries 4, 3 and 2.
const ACCENT: Color = Color::Blue;
const WARN: Color = Color::Yellow;
const OK: Color = Color::Green;
/// The text colour: the terminal's default foreground.
const TEXT: Color = Color::Reset;

/// A change of an app's state before it is drawn.
type Set = fn(&mut App);

/// The sidebar's width, and so the column of its separator.
const W: u16 = 28;
/// The surface's width: the sidebar's columns and its separator column. In the filled look
/// the shade of a selected or hovered row reaches this edge.
const EDGE: u16 = W + 1;
/// The column of the status slot.
const SLOT: u16 = W - 3;

// The rows of `view()` in a window 24 rows tall, as in `mock.py`'s `ROWS`.
const HEADER: u16 = 1;
const DECK: u16 = 3;
const NVIM: u16 = 4;
const LOGIN: u16 = 5;
const LOGIN_LINE: u16 = 6;
const API: u16 = 7;
const REDESIGN: u16 = 8;
const REDESIGN_LINE: u16 = 9;
const ZSH: u16 = 10;
const TESTS: u16 = 11;
const TESTS_LINE: u16 = 12;
const IMPORT: u16 = 13;
const IMPORT_LINE: u16 = 14;
const CLIENT: u16 = 16;
const NO_PANELS: u16 = 17;
const DOTFILES: u16 = 19;
const BAR_ROW: u16 = 22;

/// The session of `mock.py`: `api + tests` (panel 5, two terminals) is active and its first
/// terminal (51) is focused.
fn view() -> SessionView {
    let mut panels = vec![
        panel(3, "nvim", 1),
        panel(4, "Fix login bug", 1),
        panel(5, "api + tests", 2),
        panel(6, "Write tests", 1),
        panel(7, "Import transcripts", 1),
    ];
    let with = |kind, status, activity: Option<&str>| {
        let mut state = agent(kind, status);
        state.activity = activity.map(str::to_string);
        Some(state)
    };
    panels[0].terminals[0].program = "nvim".into();
    panels[1].terminals[0].agent = with(
        AgentKind::Claude,
        AgentStatus::Waiting,
        Some("needs permission: Bash"),
    );
    panels[2].terminals[0].agent = with(
        AgentKind::Claude,
        AgentStatus::Working,
        Some("editing sidebar.rs"),
    );
    panels[2].terminals[0].title = Some("Redesign the TUI".into());
    panels[2].terminals[1].program = "zsh".into();
    panels[2].terminals[1].busy = true;
    panels[3].terminals[0].agent = with(
        AgentKind::OpenCode,
        AgentStatus::Idle,
        Some("All 12 tests pass, lint clean"),
    );
    panels[4].terminals[0].agent = with(AgentKind::Antigravity, AgentStatus::Quiet, None);
    SessionView {
        id: deck_core::model::SessionId(1),
        name: "main".into(),
        active_project: Some(ProjectId(1)),
        active_panel: Some(PanelId(5)),
        layout_viewport: Some((71, 24)),
        attached_clients: 0,
        agent_sidebar_width: None,
        projects: vec![
            project(1, "deck", false, panels),
            project(2, "client", false, vec![]),
            project(
                8,
                "dotfiles",
                true,
                vec![panel(9, "vim", 1), panel(10, "git", 1)],
            ),
        ],
    }
}

/// An app on `view` in the bordered look: its terminal told no colours.
fn bordered(config: &str, view: SessionView) -> App {
    let config = Config::parse(config).unwrap().config;
    let mut app = App::new(&config, (100, 24), &[]);
    app.on_server(ServerMsg::SessionView(view));
    if let Some(t) = app.mirror.focused_id() {
        let mut f = frame(true, (40, 10), vec![]);
        f.terminal = t;
        app.on_server(ServerMsg::Frame(f));
    }
    assert!(!app.filled());
    app
}

/// Makes the look filled: truecolor, and a terminal that told these colours.
fn fill(a: &mut App, fg: Rgb, bg: Rgb) {
    a.truecolor = true;
    a.outer = Outer::new(Some(fg), Some(bg), [None; 16]);
    assert!(a.filled());
}

/// An app on `view` in the filled look, on the terminal of `mock.py`.
fn filled(view: SessionView) -> App {
    let mut a = bordered("", view);
    fill(&mut a, FG, BG);
    a
}

fn render(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn mouse(a: &mut App, kind: ct::MouseEventKind, column: u16, row: u16) {
    a.on_event(
        ct::Event::Mouse(ct::MouseEvent {
            kind,
            column,
            row,
            modifiers: ct::KeyModifiers::NONE,
        }),
        Instant::now(),
    );
}

fn move_to(a: &mut App, column: u16, row: u16) {
    mouse(a, ct::MouseEventKind::Moved, column, row);
}

fn bold(buf: &Buffer, x: u16, y: u16) -> bool {
    buf[(x, y)].modifier.contains(Modifier::BOLD)
}

/// The symbol, foreground and weight of a cell.
fn cell(buf: &Buffer, x: u16, y: u16) -> (&str, Color, bool) {
    (buf[(x, y)].symbol(), buf[(x, y)].fg, bold(buf, x, y))
}

/// Whether every cell of the sidebar's columns on row `y` has the background `bg`.
fn row_bg(buf: &Buffer, y: u16, width: u16, bg: Color) -> bool {
    (0..width).all(|x| buf[(x, y)].bg == bg)
}

/// The text of row `y` from column `from` to the sidebar's edge.
fn text(buf: &Buffer, y: u16, from: u16) -> String {
    (from..W).map(|x| buf[(x, y)].symbol()).collect()
}

/// Checks that the foreground of every cell of `text`, drawn from column `x` of row `y`, is
/// `fg`, and that the text is there.
#[track_caller]
fn assert_text(buf: &Buffer, x: u16, y: u16, text: &str, fg: Color, weight: bool) {
    for (i, ch) in text.chars().enumerate() {
        let at = x + u16::try_from(i).unwrap();
        assert_eq!(
            cell(buf, at, y),
            (ch.to_string().as_str(), fg, weight),
            "{text:?} at column {at} of row {y}"
        );
    }
}

#[test]
fn the_filled_sidebar_is_the_one_of_mock_py() {
    let a = filled(view());
    let buf = render(&a);
    // The surface: `panel` under every row but the active one, the separator column
    // included, which is blank. The terminals keep the default background.
    for y in 0..24 {
        let bg = if y == API { SELECT } else { PANEL };
        assert!(row_bg(&buf, y, EDGE, bg), "row {y}");
        assert_eq!(buf[(W, y)].symbol(), " ", "the separator of row {y}");
        assert_eq!(
            buf[(W + 1, y)].bg,
            Color::Rgb(0x1e, 0x1e, 0x2e),
            "past the sidebar"
        );
    }
    // The header: the collapse chip and the `New space` chip muted, the session name in
    // the accent colour, bold.
    assert_eq!(cell(&buf, 2, HEADER), ("«", MUTED, false));
    assert_text(&buf, 5, HEADER, "main", ACCENT, true);
    assert_eq!(cell(&buf, W - 13, HEADER), ("+", MUTED, false));
    assert_text(&buf, W - 10, HEADER, "New space", MUTED, false);
    // A space: its name in the text colour, bold; its caret muted.
    assert_text(&buf, 2, DECK, "deck", TEXT, true);
    assert_eq!(cell(&buf, SLOT, DECK), ("▾", MUTED, false));
    assert_text(&buf, 2, CLIENT, "client", TEXT, true);
    assert_text(&buf, 4, NO_PANELS, "no panels", MUTED, false);
    assert_text(&buf, 2, DOTFILES, "dotfiles", TEXT, true);
    assert_eq!(cell(&buf, SLOT - 2, DOTFILES), ("2", MUTED, false));
    assert_eq!(cell(&buf, SLOT, DOTFILES), ("▸", MUTED, false));
    // Panel rows: the icon in the text colour or its brand's, the name in the text colour.
    assert_eq!(cell(&buf, 2, NVIM), ("✎", TEXT, false));
    assert_text(&buf, 5, NVIM, "nvim", TEXT, false);
    assert_eq!(buf[(0, NVIM)].symbol(), " ", "no bar");
    assert_eq!(cell(&buf, 2, LOGIN), ("✻", claude_color(), false));
    assert_text(&buf, 5, LOGIN, "Fix login bug", TEXT, false);
    // An agent that waits: its mark and its activity line in `warning`.
    assert_eq!(cell(&buf, SLOT, LOGIN).0, "!");
    assert_eq!(buf[(SLOT, LOGIN)].fg, WARN);
    assert_text(&buf, 5, LOGIN_LINE, "needs", WARN, false);
    // The active row: the `selected` background across the sidebar, the bar in column 0,
    // the name bold in the text colour.
    // (Its icon is its layout's, two columns, in the text colour; `mock.py` draws a shell's
    // there.)
    assert_eq!(cell(&buf, 0, API), (BAR, ACCENT, false));
    assert_eq!(cell(&buf, 2, API), ("◫", TEXT, true));
    assert_text(&buf, 5, API, "api", TEXT, true);
    // Its terminals: muted tree glyphs; the focused one in the accent colour, bold, with
    // its brand's icon; the other in the text colour with a muted spinner.
    assert_eq!(cell(&buf, 3, REDESIGN), ("├", MUTED, false));
    assert_eq!(buf[(5, REDESIGN)].fg, claude_color());
    assert_text(&buf, 8, REDESIGN, "Redesign", ACCENT, true);
    assert_eq!(buf[(SLOT, REDESIGN)].fg, ACCENT);
    assert_eq!(cell(&buf, 3, REDESIGN_LINE), ("│", MUTED, false));
    assert_text(&buf, 8, REDESIGN_LINE, "editing", MUTED, false);
    assert_eq!(cell(&buf, 3, ZSH), ("└", MUTED, false));
    assert_eq!(cell(&buf, 5, ZSH), ("❯", TEXT, false));
    assert_text(&buf, 8, ZSH, "zsh", TEXT, false);
    assert_eq!(buf[(SLOT, ZSH)].fg, MUTED, "the spinner of a command");
    // The other status marks and activity lines.
    assert_eq!(cell(&buf, 2, TESTS), ("◇", TEXT, false));
    assert_eq!(cell(&buf, SLOT, TESTS), ("●", OK, false));
    assert_text(&buf, 5, TESTS_LINE, "All 12 tests pass", MUTED, false);
    assert_eq!(cell(&buf, 2, IMPORT), ("✦", antigravity_color(), false));
    assert_eq!(cell(&buf, SLOT, IMPORT), ("○", MUTED, false));
    assert_text(&buf, 5, IMPORT_LINE, "quiet", MUTED, false);
    // The bottom bar: both chips muted.
    assert_eq!(cell(&buf, 2, BAR_ROW), ("+", MUTED, false));
    assert_text(&buf, 5, BAR_ROW, "New", MUTED, false);
    assert_eq!(cell(&buf, W - 10, BAR_ROW), ("↻", MUTED, false));
    assert_text(&buf, W - 7, BAR_ROW, "Resume", MUTED, false);
}

/// Every symbol of the screen, with the bar cells of the filled look and the separator
/// column, which are the only cells whose text differs between the looks, blanked.
fn texts(buf: &Buffer, separator: u16) -> Vec<String> {
    (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| {
                    let symbol = buf[(x, y)].symbol();
                    if x == separator || (x < separator && symbol == BAR) {
                        " "
                    } else {
                        symbol
                    }
                })
                .collect()
        })
        .collect()
}

#[test]
fn both_looks_have_the_same_texts_in_the_same_cells() {
    let states: [(&str, Set); 6] = [
        ("at rest", |_| {}),
        ("sidebar focus", |a| {
            a.sidebar_focus = true;
            a.selection = Some(Sel::Panel(ProjectId(1), PanelId(4)));
        }),
        ("a hovered row", |a| move_to(a, 8, TESTS)),
        ("a hovered chip", |a| move_to(a, 20, HEADER)),
        ("a dragged row", |a| {
            a.row_drag = Some(RowDrag {
                item: Sel::Panel(ProjectId(1), PanelId(4)),
                to: 0,
            });
        }),
        ("collapsed", |a| a.set_sidebar_collapsed(true)),
    ];
    for (name, set) in states {
        let mut a = bordered("", view());
        set(&mut a);
        let separator = a.sidebar_cols() - 1;
        let lines = render(&a);
        // The bordered look: the separator line on every row, and no bar.
        for y in 0..24 {
            assert_eq!(lines[(separator, y)].symbol(), "│", "{name}, row {y}");
            assert_ne!(lines[(0, y)].symbol(), BAR, "{name}, row {y}");
        }
        fill(&mut a, FG, BG);
        let shades = render(&a);
        assert_eq!(a.sidebar_cols() - 1, separator, "{name}: nothing resized");
        assert_eq!(
            texts(&shades, separator),
            texts(&lines, separator),
            "{name}"
        );
    }
}

#[test]
fn the_active_row_is_selected_across_both_of_its_lines() {
    // A panel with an activity line: `Fix login bug`, which waits.
    let mut v = view();
    v.active_panel = Some(PanelId(4));
    let buf = render(&filled(v));
    for y in [LOGIN, LOGIN_LINE] {
        assert!(row_bg(&buf, y, EDGE, SELECT), "row {y}");
        assert_eq!(cell(&buf, 0, y), (BAR, ACCENT, false), "row {y}");
        // The shade reaches the surface's edge: the separator column, which stays blank,
        // has it too, and the terminals next to it do not.
        assert_eq!(
            (buf[(W, y)].symbol(), buf[(W, y)].bg),
            (" ", SELECT),
            "row {y}"
        );
        assert_eq!(buf[(EDGE, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "row {y}");
    }
    // Its name is bold; its icon, status mark and activity line keep their own colours.
    assert_text(&buf, 5, LOGIN, "Fix login bug", TEXT, true);
    assert_eq!(buf[(2, LOGIN)].fg, claude_color());
    assert_eq!(buf[(SLOT, LOGIN)].fg, WARN);
    assert_text(&buf, 5, LOGIN_LINE, "needs permission", WARN, false);
    // The rows around it, and the panel that was active, are plain.
    for y in [NVIM, API, REDESIGN] {
        assert!(row_bg(&buf, y, EDGE, PANEL), "row {y}");
        assert_eq!(buf[(0, y)].symbol(), " ", "row {y}");
    }
    assert_text(&buf, 5, API, "api", TEXT, false);
    // A muted activity line stays muted on the selected row.
    let mut v = view();
    v.active_panel = Some(PanelId(6));
    let buf = render(&filled(v));
    for y in [TESTS, TESTS_LINE] {
        assert!(row_bg(&buf, y, EDGE, SELECT), "row {y}");
        assert_eq!(buf[(0, y)].symbol(), BAR, "row {y}");
    }
    assert_text(&buf, 5, TESTS_LINE, "All 12", MUTED, false);
    assert_eq!(buf[(SLOT, TESTS)].fg, OK);
    // A row with no activity line is one selected line.
    let mut v = view();
    v.active_panel = Some(PanelId(3));
    let buf = render(&filled(v));
    assert!(row_bg(&buf, NVIM, EDGE, SELECT));
    assert_eq!(buf[(0, NVIM)].symbol(), BAR);
    assert!(row_bg(&buf, LOGIN, EDGE, PANEL));
    assert_eq!(buf[(0, LOGIN)].symbol(), " ");
}

#[test]
fn in_sidebar_focus_the_selected_row_is_selected_and_the_active_one_is_not() {
    let mut a = filled(view());
    a.sidebar_focus = true;
    a.selection = Some(Sel::Panel(ProjectId(1), PanelId(4)));
    let buf = render(&a);
    for y in [LOGIN, LOGIN_LINE] {
        assert!(row_bg(&buf, y, EDGE, SELECT), "row {y}");
        assert_eq!(cell(&buf, 0, y), (BAR, ACCENT, false), "row {y}");
    }
    assert_text(&buf, 5, LOGIN, "Fix", TEXT, true);
    // The active panel's row: no bar, no shade, its name in the accent colour, bold.
    assert!(row_bg(&buf, API, EDGE, PANEL));
    assert_eq!(buf[(0, API)].symbol(), " ");
    assert_text(&buf, 5, API, "api", ACCENT, true);
    // A space row.
    a.selection = Some(Sel::Project(ProjectId(2)));
    let buf = render(&a);
    assert!(row_bg(&buf, CLIENT, EDGE, SELECT));
    assert_eq!(cell(&buf, 0, CLIENT), (BAR, ACCENT, false));
    assert_text(&buf, 2, CLIENT, "client", TEXT, true);
    assert!(row_bg(&buf, LOGIN, EDGE, PANEL));
    // A terminal row: bold in the text colour.
    a.selection = Some(Sel::Terminal(ProjectId(1), PanelId(5), TerminalId(52)));
    let buf = render(&a);
    assert!(row_bg(&buf, ZSH, EDGE, SELECT));
    assert_eq!(buf[(0, ZSH)].symbol(), BAR);
    assert_text(&buf, 8, ZSH, "zsh", TEXT, true);
    assert_eq!(buf[(3, ZSH)].fg, MUTED, "the tree glyph stays muted");
    // The other terminal row, the focused one, keeps its accent, bold name.
    assert!(row_bg(&buf, REDESIGN, EDGE, PANEL));
    assert_text(&buf, 8, REDESIGN, "Redesign", ACCENT, true);
    // Selected, the focused terminal's row is a selected row like any other, on both of its
    // lines: bold in the text colour, as the focused entry of the collapsed strip.
    a.selection = Some(Sel::Terminal(ProjectId(1), PanelId(5), TerminalId(51)));
    let buf = render(&a);
    for y in [REDESIGN, REDESIGN_LINE] {
        assert!(row_bg(&buf, y, EDGE, SELECT), "row {y}");
        assert_eq!(buf[(0, y)].symbol(), BAR, "row {y}");
    }
    assert_text(&buf, 8, REDESIGN, "Redesign", TEXT, true);
    assert_text(&buf, 8, REDESIGN_LINE, "editing", MUTED, false);
}

#[test]
fn the_collapsed_strip_is_the_one_of_mock_py() {
    let mut a = filled(view());
    a.set_sidebar_collapsed(true);
    let buf = render(&a);
    // Entries from row 3: nvim, Fix login bug, the two terminals of `api + tests`, Write
    // tests, Import transcripts, a rule, then dotfiles' two.
    let (focused, rule) = (5, 9);
    for y in 0..24 {
        let bg = if y == focused { SELECT } else { PANEL };
        // The strip's nine columns and its separator column, which is blank: the selected
        // entry's shade reaches the surface's edge.
        assert!(row_bg(&buf, y, 10, bg), "row {y}");
        assert_eq!(buf[(9, y)].symbol(), " ", "row {y}");
        assert_eq!(buf[(10, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e));
    }
    assert_eq!(cell(&buf, 4, HEADER), ("»", MUTED, false));
    assert_eq!(cell(&buf, 4, BAR_ROW), ("+", MUTED, false));
    // The focused terminal's entry: the bar, its mark in its own colour, its number bold.
    assert_eq!(cell(&buf, 0, focused), (BAR, ACCENT, false));
    assert_eq!(buf[(3, focused)].fg, ACCENT);
    assert_eq!(cell(&buf, 6, focused), ("3", TEXT, true));
    // The others: no bar, the number in the text colour.
    assert_eq!(cell(&buf, 3, 3), ("✎", TEXT, false));
    assert_eq!(cell(&buf, 6, 3), ("1", TEXT, false));
    assert_eq!(buf[(3, 4)].fg, WARN);
    assert_eq!(buf[(3, 6)].fg, MUTED);
    assert_eq!(cell(&buf, 3, 7), ("●", OK, false));
    assert_eq!(cell(&buf, 3, 8), ("○", MUTED, false));
    assert_eq!(buf[(0, 3)].symbol(), " ");
    // The rule between two spaces, muted.
    assert_text(&buf, 1, rule, "────────", MUTED, false);
    assert_eq!(buf[(0, rule)].symbol(), " ");
    assert_eq!(buf[(9, rule)].symbol(), " ");
    // In sidebar focus the selected entry has the mark, and the focused one the accent.
    a.sidebar_focus = true;
    a.selection = Some(Sel::Terminal(ProjectId(1), PanelId(3), TerminalId(31)));
    let buf = render(&a);
    assert!(row_bg(&buf, 3, 10, SELECT));
    assert_eq!(cell(&buf, 0, 3), (BAR, ACCENT, false));
    assert_eq!(cell(&buf, 6, 3), ("1", TEXT, true));
    assert!(row_bg(&buf, focused, 10, PANEL));
    assert_eq!(buf[(0, focused)].symbol(), " ");
    assert_eq!(cell(&buf, 6, focused), ("3", ACCENT, true));
    // An entry under the pointer has the `element` shade.
    move_to(&mut a, 4, 7);
    let buf = render(&a);
    assert!(row_bg(&buf, 7, 10, ELEMENT));
    assert_eq!(buf[(10, 7)].bg, Color::Rgb(0x1e, 0x1e, 0x2e));
    assert_eq!(buf[(0, 7)].symbol(), " ");
}

/// The symbol and foreground of the separator column, which are the same on every row, and
/// its background on the first row. On every row its background is the one of the sidebar's
/// last cell before it: the row's shade in the filled look, and in the bordered look the
/// default background on both sides (no row is hovered while the pointer is on it).
fn separator(buf: &Buffer, x: u16) -> (String, Color, Color) {
    let at = |y: u16| (buf[(x, y)].symbol().to_string(), buf[(x, y)].fg);
    for y in 0..buf.area.height {
        assert_eq!(at(y), at(0), "row {y}");
        assert_eq!(buf[(x, y)].bg, buf[(x - 1, y)].bg, "row {y}");
    }
    (at(0).0, at(0).1, buf[(x, 0)].bg)
}

#[test]
fn the_separator_shows_its_line_only_under_the_pointer_or_while_dragged() {
    let mut a = filled(view());
    assert_eq!(separator(&render(&a), W).0, " ");
    assert_eq!(separator(&render(&a), W).2, PANEL);
    // The pointer comes onto it from the panel area: a redraw, and the heavy line a third of
    // the way from the background to the text colour.
    move_to(&mut a, 40, 10);
    a.dirty = false;
    move_to(&mut a, W, 10);
    assert_eq!(a.hover, Some(Hover::Separator));
    assert!(a.dirty);
    let buf = render(&a);
    assert_eq!(
        separator(&buf, W),
        ("┃".into(), Color::Rgb(91, 94, 115), PANEL)
    );
    // On the selected row the line is drawn on the row's shade, which is not reset.
    assert_eq!(buf[(W, API)].bg, SELECT);
    assert_eq!(cell(&buf, W, API), ("┃", Color::Rgb(91, 94, 115), false));
    // Moving along it redraws nothing.
    a.dirty = false;
    move_to(&mut a, W, 11);
    assert!(!a.dirty);
    // Pressed, it is dragged: the bar in the accent colour.
    mouse(
        &mut a,
        ct::MouseEventKind::Down(ct::MouseButton::Left),
        W,
        11,
    );
    assert!(a.sidebar_drag.is_some());
    let buf = render(&a);
    assert_eq!(separator(&buf, W), (BAR.into(), ACCENT, PANEL));
    assert_eq!(buf[(W, API)].bg, SELECT);
    assert_eq!(cell(&buf, W, API), (BAR, ACCENT, false));
    // Released two columns to the right: the separator is there, under the pointer.
    mouse(
        &mut a,
        ct::MouseEventKind::Drag(ct::MouseButton::Left),
        W + 2,
        11,
    );
    mouse(
        &mut a,
        ct::MouseEventKind::Up(ct::MouseButton::Left),
        W + 2,
        11,
    );
    assert_eq!(a.sidebar_width, W + 2);
    assert_eq!(a.hover, Some(Hover::Separator));
    let buf = render(&a);
    assert_eq!(
        separator(&buf, W + 2),
        ("┃".into(), Color::Rgb(91, 94, 115), PANEL)
    );
    assert_eq!(buf[(W, 0)].bg, PANEL, "the old column is the sidebar's");
    // The pointer leaves for the panel area, or for a row: the line goes.
    a.dirty = false;
    move_to(&mut a, 50, 11);
    assert_eq!(a.hover, None);
    assert!(a.dirty);
    assert_eq!(separator(&render(&a), W + 2), (" ".into(), TEXT, PANEL));
    move_to(&mut a, W + 2, 11);
    move_to(&mut a, 8, NVIM);
    assert_eq!(separator(&render(&a), W + 2).0, " ");
    // The collapsed strip's separator starts no resize, so it shows no line.
    a.set_sidebar_collapsed(true);
    move_to(&mut a, 9, 10);
    assert_eq!(a.hover, None);
    assert_eq!(separator(&render(&a), 9), (" ".into(), TEXT, PANEL));
}

#[test]
fn the_bordered_separator_is_always_its_line() {
    let mut a = bordered("", view());
    let border = crate::draw::color(a.theme.border);
    assert_eq!(
        separator(&render(&a), W),
        ("│".into(), border, Color::Reset)
    );
    move_to(&mut a, W, 10);
    assert_eq!(
        separator(&render(&a), W),
        ("│".into(), border, Color::Reset)
    );
    mouse(
        &mut a,
        ct::MouseEventKind::Down(ct::MouseButton::Left),
        W,
        10,
    );
    assert_eq!(
        separator(&render(&a), W),
        (BAR.into(), ACCENT, Color::Reset)
    );
}

#[test]
fn hover_is_the_element_shade_on_a_row_and_on_a_chip() {
    let mut a = filled(view());
    // A row with an activity line: both lines, to the surface's edge (the separator column,
    // which stays blank, included), the texts as they were.
    move_to(&mut a, 8, TESTS_LINE);
    let buf = render(&a);
    for y in [TESTS, TESTS_LINE] {
        assert!(row_bg(&buf, y, EDGE, ELEMENT), "row {y}");
        assert_eq!(buf[(0, y)].symbol(), " ", "no bar");
        assert_eq!(
            (buf[(W, y)].symbol(), buf[(W, y)].bg),
            (" ", ELEMENT),
            "row {y}"
        );
        assert_eq!(buf[(EDGE, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "row {y}");
    }
    assert_text(&buf, 5, TESTS, "Write tests", TEXT, false);
    assert_eq!(cell(&buf, SLOT, TESTS), ("●", OK, false));
    assert_text(&buf, 5, TESTS_LINE, "All 12", MUTED, false);
    assert!(row_bg(&buf, IMPORT, EDGE, PANEL));
    // Muted marks stay muted on it.
    move_to(&mut a, 8, IMPORT);
    let buf = render(&a);
    assert!(row_bg(&buf, IMPORT, EDGE, ELEMENT));
    assert_eq!(cell(&buf, SLOT, IMPORT), ("○", MUTED, false));
    assert_text(&buf, 5, IMPORT_LINE, "quiet", MUTED, false);
    // A space row: its caret stays muted.
    move_to(&mut a, 8, DECK);
    let buf = render(&a);
    assert!(row_bg(&buf, DECK, EDGE, ELEMENT));
    assert_eq!(cell(&buf, SLOT, DECK), ("▾", MUTED, false));
    // The selected row keeps its shade under the pointer.
    move_to(&mut a, 8, API);
    let buf = render(&a);
    assert!(row_bg(&buf, API, EDGE, SELECT));
    assert_eq!(buf[(0, API)].symbol(), BAR);
    // A chip: its own cells only (`New space` takes columns 14 to 27).
    move_to(&mut a, 20, HEADER);
    assert_eq!(a.hover, Some(Hover::NewProject));
    let buf = render(&a);
    for x in 0..EDGE {
        let bg = if (14..28).contains(&x) {
            ELEMENT
        } else {
            PANEL
        };
        assert_eq!(buf[(x, HEADER)].bg, bg, "column {x}");
    }
    assert_text(&buf, W - 10, HEADER, "New space", MUTED, false);
    move_to(&mut a, 3, BAR_ROW);
    assert_eq!(a.hover, Some(Hover::New));
    let buf = render(&a);
    assert_eq!(buf[(2, BAR_ROW)].bg, ELEMENT);
    assert_eq!(buf[(W - 8, BAR_ROW)].bg, PANEL, "the other chip");
    // The bordered look: the `hover` role, and muted text in the sidebar's text colour.
    let mut b = bordered("", view());
    move_to(&mut b, 8, IMPORT);
    let buf = render(&b);
    let hover = crate::draw::color(b.theme.hover);
    assert!(row_bg(&buf, IMPORT, W, hover));
    assert!(row_bg(&buf, IMPORT_LINE, W, hover));
    // It stops before the separator's line.
    assert_eq!(
        (buf[(W, IMPORT)].symbol(), buf[(W, IMPORT)].bg),
        ("│", Color::Reset)
    );
    assert_eq!(cell(&buf, SLOT, IMPORT), ("○", TEXT, false));
    assert_text(&buf, 5, IMPORT_LINE, "quiet", TEXT, false);
}

#[test]
fn a_dragged_row_is_muted_and_the_drop_target_keeps_its_marker() {
    let mut a = filled(view());
    // The active panel, with its terminal rows, dragged to the first place.
    a.row_drag = Some(RowDrag {
        item: Sel::Panel(ProjectId(1), PanelId(5)),
        to: 0,
    });
    let buf = render(&a);
    for y in [API, REDESIGN, REDESIGN_LINE, ZSH] {
        assert!(row_bg(&buf, y, EDGE, PANEL), "row {y}: no shade");
        assert_eq!(buf[(0, y)].symbol(), " ", "row {y}: no bar");
    }
    assert_text(&buf, 5, API, "api + tests", MUTED, false);
    // The panel's layout icon and a shell's are muted with their row.
    assert_eq!(cell(&buf, 2, API), ("◫", MUTED, false));
    assert_eq!(cell(&buf, 5, ZSH), ("❯", MUTED, false));
    assert_text(&buf, 8, REDESIGN, "Redesign", MUTED, false);
    assert_eq!(buf[(SLOT, REDESIGN)].fg, MUTED);
    assert_text(&buf, 8, REDESIGN_LINE, "editing", MUTED, false);
    assert_text(&buf, 8, ZSH, "zsh", MUTED, false);
    // The target: the caret in the accent colour, bold, on the panel shade, and the row
    // two columns to the right.
    assert_eq!(cell(&buf, 0, NVIM), (caret_glyph(a.tier), ACCENT, true));
    assert_eq!(buf[(0, NVIM)].bg, PANEL);
    assert_eq!(text(&buf, NVIM, 2).trim_end(), "  ✎  nvim");
    assert_text(&buf, 7, NVIM, "nvim", TEXT, false);
    // A dragged row that waits: its line is muted too. The selected target keeps its
    // shade, which starts after the caret, with the bar in its first cell.
    a.row_drag = Some(RowDrag {
        item: Sel::Panel(ProjectId(1), PanelId(4)),
        to: 2,
    });
    let buf = render(&a);
    assert_text(&buf, 5, LOGIN, "Fix login bug", MUTED, false);
    assert_eq!(buf[(SLOT, LOGIN)].fg, MUTED);
    assert_text(&buf, 5, LOGIN_LINE, "needs permission", MUTED, false);
    assert_eq!(cell(&buf, 0, API), (caret_glyph(a.tier), ACCENT, true));
    assert_eq!((buf[(0, API)].bg, buf[(1, API)].bg), (PANEL, PANEL));
    assert_eq!(cell(&buf, 2, API), (BAR, ACCENT, false));
    assert!((2..EDGE).all(|x| buf[(x, API)].bg == SELECT));
    assert_text(&buf, 7, API, "api", TEXT, true);
}

const LONG: &str = "This is a long session title that we could not display";

/// Rests the pointer on `row` until its tooltip shows.
fn tip(a: &mut App, row: u16) -> Buffer {
    let t0 = Instant::now();
    render(a);
    a.on_event(
        ct::Event::Mouse(ct::MouseEvent {
            kind: ct::MouseEventKind::Moved,
            column: 8,
            row,
            modifiers: ct::KeyModifiers::NONE,
        }),
        t0,
    );
    a.tick(t0 + TIP_DELAY);
    render(a)
}

#[test]
fn the_tooltip_of_a_cut_row_is_drawn_on_the_element_shade() {
    let mut v = view();
    v.projects[0].panels[3].name = LONG.into();
    let mut a = filled(v.clone());
    let buf = tip(&mut a, TESTS);
    let end = 5 + u16::try_from(LONG.len()).unwrap();
    // The name in full from its column, across the sidebar's edge and over the panels.
    assert_text(&buf, 5, TESTS, LONG, TEXT, false);
    assert!((5..=end).all(|x| buf[(x, TESTS)].bg == ELEMENT));
    // Past the box: what is under it, here the terminal's block on its shade.
    assert_ne!(buf[(end + 1, TESTS)].bg, ELEMENT, "past the box");
    // Its activity line under it, muted, on the same shade from the sidebar's left.
    assert_text(
        &buf,
        5,
        TESTS_LINE,
        "All 12 tests pass, lint clean",
        MUTED,
        false,
    );
    assert!((0..=end).all(|x| buf[(x, TESTS_LINE)].bg == ELEMENT));
    // On the selected row too: the row keeps its shade and its bar before the text.
    v.active_panel = Some(PanelId(6));
    let mut a = filled(v.clone());
    let buf = tip(&mut a, TESTS);
    assert_eq!(cell(&buf, 0, TESTS), (BAR, ACCENT, false));
    assert!((0..5).all(|x| buf[(x, TESTS)].bg == SELECT));
    assert_text(&buf, 5, TESTS, LONG, TEXT, true);
    assert!((5..=end).all(|x| buf[(x, TESTS)].bg == ELEMENT));
    // The bordered look: on the row's own background, the `hover` role.
    v.active_panel = Some(PanelId(5));
    let mut b = bordered("", v);
    let buf = tip(&mut b, TESTS);
    let hover = crate::draw::color(b.theme.hover);
    assert_text(&buf, 5, TESTS, LONG, TEXT, false);
    assert!((5..=end).all(|x| buf[(x, TESTS)].bg == hover));
}

#[test]
fn muted_is_the_computed_grey_unless_the_theme_sets_it() {
    let chip = |config: &str| {
        let mut a = bordered(config, view());
        fill(&mut a, FG, BG);
        let buf = render(&a);
        (buf[(5, BAR_ROW)].fg, buf[(4, NO_PANELS)].fg)
    };
    assert_eq!(chip(""), (MUTED, MUTED));
    // The line of the old default config counts as unset.
    assert_eq!(chip("[theme]\nmuted = \"bright-black\""), (MUTED, MUTED));
    let set = Color::Rgb(0x80, 0x90, 0xa0);
    assert_eq!(chip("[theme]\nmuted = \"#8090a0\""), (set, set));
    // The shades can be set too.
    let mut a = bordered(
        "[theme]\npanel = \"#101010\"\nselected = \"#404040\"",
        view(),
    );
    fill(&mut a, FG, BG);
    let buf = render(&a);
    assert!(row_bg(&buf, NVIM, W + 1, Color::Rgb(0x10, 0x10, 0x10)));
    assert!(row_bg(&buf, API, EDGE, Color::Rgb(0x40, 0x40, 0x40)));
}

#[test]
fn the_bordered_look_keeps_its_band_and_its_colours() {
    // Each reason for the bordered look, on a terminal that would otherwise get shades.
    let no_truecolor = |a: &mut App| a.truecolor = false;
    let no_colours = |a: &mut App| a.outer = Outer::default();
    let cases: [(&str, &str, Set); 3] = [
        ("no truecolor", "", no_truecolor),
        ("no answer", "", no_colours),
        ("look = bordered", "[theme]\nlook = \"bordered\"", |_| {}),
    ];
    for (name, config, set) in cases {
        let mut a = bordered(config, view());
        a.truecolor = true;
        a.outer = Outer::new(Some(FG), Some(BG), [None; 16]);
        set(&mut a);
        assert!(!a.filled(), "{name}");
        let buf = render(&a);
        // The reversed band on the active row, with no bar; `sidebar_bg` elsewhere.
        assert!(
            (0..W).all(|x| buf[(x, API)].modifier.contains(Modifier::REVERSED)),
            "{name}"
        );
        assert_eq!(buf[(0, API)].symbol(), " ", "{name}");
        // The band stops before the separator's line.
        assert_eq!(buf[(W, API)].symbol(), "│", "{name}");
        assert!(
            !buf[(W, API)].modifier.contains(Modifier::REVERSED),
            "{name}"
        );
        assert!(row_bg(&buf, NVIM, W, Color::Reset), "{name}");
        assert_eq!(buf[(W, NVIM)].symbol(), "│", "{name}");
        // Muted text is the `muted` role: bright black.
        assert_eq!(buf[(5, BAR_ROW)].fg, Color::DarkGray, "{name}");
        // Only the active space's name is bold.
        assert!(bold(&buf, 2, DECK), "{name}");
        assert!(!bold(&buf, 2, CLIENT), "{name}");
    }
}

#[test]
fn late_colours_switch_the_sidebar_to_the_filled_look_and_resize_nothing() {
    let mut a = bordered("", view());
    let viewport = a.viewport();
    let before = render(&a);
    assert_eq!(before[(W, API)].symbol(), "│");
    a.dirty = false;
    a.on_late_colors(&Answers {
        fg: Some(FG),
        bg: Some(BG),
        ..Answers::default()
    });
    assert!(a.dirty, "one redraw");
    assert_eq!(a.viewport(), viewport);
    let after = render(&a);
    assert!(row_bg(&after, NVIM, W + 1, PANEL));
    assert_eq!(cell(&after, 0, API), (BAR, ACCENT, false));
    assert_eq!(texts(&after, W), texts(&before, W));
}

/// A colour of the buffer as RGB.
fn rgb(color: Color) -> Rgb {
    match color {
        Color::Rgb(r, g, b) => (r, g, b),
        other => panic!("{other:?} is not an RGB colour"),
    }
}

#[test]
fn a_light_terminal_gets_darker_shades_and_readable_text() {
    let (black, white) = ((0, 0, 0), (255, 255, 255));
    let mut a = bordered("", view());
    fill(&mut a, black, white);
    move_to(&mut a, 8, TESTS);
    let buf = render(&a);
    // Each shade a step darker than the white background.
    let (panel, element, selected) = (
        rgb(buf[(5, NVIM)].bg),
        rgb(buf[(5, TESTS)].bg),
        rgb(buf[(5, API)].bg),
    );
    assert_eq!(
        (panel, element, selected),
        ((245, 245, 245), (233, 233, 233), (221, 221, 221))
    );
    assert_eq!(rgb(buf[(W, NVIM)].bg), panel, "the separator column");
    assert_eq!(rgb(buf[(W, TESTS)].bg), element, "of the hovered row");
    assert_eq!(rgb(buf[(W, API)].bg), selected, "of the selected row");
    // Names are in the terminal's own text colour, black here; muted text is a dark grey
    // that reads on every shade (WCAG AA for text is 4.5).
    assert_eq!(buf[(5, NVIM)].fg, TEXT);
    let muted = rgb(buf[(5, TESTS_LINE)].fg);
    assert_eq!(muted, (85, 85, 85));
    let chip = rgb(buf[(5, BAR_ROW)].fg);
    assert_eq!(chip, (85, 85, 85));
    for shade in [panel, element, selected] {
        assert!(contrast(muted, shade) >= 4.5, "{shade:?}");
        assert!(contrast(chip, shade) >= 4.5, "{shade:?}");
        assert!(contrast(black, shade) >= 4.5, "{shade:?}");
    }
    // The bar is there, in the accent colour.
    assert_eq!(cell(&buf, 0, API), (BAR, ACCENT, false));
}
