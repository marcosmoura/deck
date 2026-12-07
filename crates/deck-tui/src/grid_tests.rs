//! Several terminals in a panel: the grid drawn with title rows and gaps in both looks, focus
//! styles, the keys and the mouse, through the client's state machine on a `TestBackend`.

use std::time::Instant;

use deck_core::action::Action as Act;
use deck_core::agents::{AgentKind, AgentStatus};
use deck_core::config::Config;
use deck_core::layout::Direction;
use deck_core::model::{PanelId, ProjectId, SessionId, SessionView, TerminalId, TerminalView};
use deck_core::protocol::{ClientMsg, Modes, ScrollTo, ServerMsg};
use deck_core::theme::Theme;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::style::{Color, Modifier};

use crate::app::{App, Out};
use crate::colors::Rgb;
use crate::convert::claude_color;
use crate::draw::{color, draw};
use crate::icons_tests::agent;
use crate::mirror::tests::{frame, line, no_sidebar, panel, project};
use crate::modal::Modal;
use crate::surface::{BAR, Outer};

pub(crate) const SIZE: (u16, u16) = (100, 24);

/// The terminal `mock.py` is drawn for: Catppuccin Mocha.
const BG: Rgb = (0x1e, 0x1e, 0x2e);
const FG: Rgb = (0xcd, 0xd6, 0xf4);
/// `mock.py`'s `PANEL`, `ELEMENT` and `MUTED` for that terminal.
pub(crate) const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
pub(crate) const ELEMENT: Color = Color::Rgb(0x2d, 0x2e, 0x3f);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);
/// The text colour: the terminal's default foreground.
const TEXT: Color = Color::Reset;

/// A panel of `n` terminals (ids 31 to 3n) with terminal `focus` (1-based) focused, in a
/// 100×24 window without the sidebar, in the bordered look (its terminal told no colours).
pub(crate) fn app_with(n: u64, focus: u64) -> App {
    let mut p = panel(3, "tests", n);
    p.focused_terminal = Some(TerminalId(30 + focus));
    for (t, title) in p.terminals.iter_mut().zip(["nvim", "cargo watch", "sh"]) {
        t.title = Some(title.into());
    }
    let view = SessionView {
        id: SessionId(1),
        name: "main".into(),
        active_project: Some(ProjectId(1)),
        active_panel: Some(PanelId(3)),
        layout_viewport: Some(SIZE),
        attached_clients: 0,
        agent_sidebar_width: None,
        projects: vec![project(1, "terminal-multiplexer", false, vec![p])],
    };
    let mut a = App::new(&no_sidebar(), SIZE, &[]);
    a.on_server(ServerMsg::SessionView(view));
    let count = usize::try_from(n).unwrap();
    let area = deck_core::layout::Rect::new(0, 0, SIZE.0, SIZE.1);
    let rects = deck_core::layout::panel_rects(
        area,
        count,
        &deck_core::layout::Ratios::default_for(count),
        deck_core::layout::Gaps::ON,
    );
    for (i, rect) in rects.iter().enumerate() {
        let inner = deck_core::layout::inner(*rect, count, area, deck_core::layout::Gaps::ON);
        let mut f = frame(
            true,
            (inner.width, inner.height),
            vec![(0, line(&format!("term {}", i + 1)))],
        );
        f.terminal = TerminalId(31 + u64::try_from(i).unwrap());
        // Only the focused terminal shows a cursor in the mirror's frame.
        f.cursor.visible = true;
        a.on_server(ServerMsg::Frame(f));
    }
    assert!(!a.filled());
    a
}

/// `a` in the filled look: truecolor, on the terminal of `mock.py`.
pub(crate) fn filled(mut a: App) -> App {
    a.truecolor = true;
    a.outer = Outer::new(Some(FG), Some(BG), [None; 16]);
    assert!(a.filled());
    a
}

pub(crate) fn render(a: &App) -> (Terminal<TestBackend>, Buffer, Vec<String>) {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    let buf = t.backend().buffer().clone();
    let rows = (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect();
    (t, buf, rows)
}

/// The symbols of `w` cells of row `y` from column `x`.
pub(crate) fn text(buf: &Buffer, x: u16, y: u16, w: u16) -> String {
    (x..x + w).map(|x| buf[(x, y)].symbol()).collect()
}

pub(crate) fn key(c: ct::KeyCode) -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(c, ct::KeyModifiers::NONE))
}

pub(crate) fn ch(c: char) -> ct::Event {
    key(ct::KeyCode::Char(c))
}

pub(crate) fn prefix() -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(
        ct::KeyCode::Char(' '),
        ct::KeyModifiers::ALT,
    ))
}

pub(crate) fn run(a: &mut App, events: &[ct::Event]) -> Vec<Out> {
    let now = Instant::now();
    events
        .iter()
        .flat_map(|e| a.on_event(e.clone(), now))
        .collect()
}

pub(crate) fn mouse(kind: ct::MouseEventKind, column: u16, row: u16) -> ct::Event {
    ct::Event::Mouse(ct::MouseEvent {
        kind,
        column,
        row,
        modifiers: ct::KeyModifiers::NONE,
    })
}

pub(crate) fn left(
    kind: fn(ct::MouseButton) -> ct::MouseEventKind,
    column: u16,
    row: u16,
) -> ct::Event {
    mouse(kind(ct::MouseButton::Left), column, row)
}

pub(crate) fn action(a: Act) -> Out {
    Out::Send(ClientMsg::Action(a))
}

fn focus_action(id: u64) -> Out {
    action(Act::FocusTerminal {
        terminal: TerminalId(id),
    })
}

/// Changes terminal `id` of the app's only panel, as a `SessionView` would.
fn edit(a: &mut App, id: u64, change: impl FnOnce(&mut TerminalView)) {
    let mut view = a.mirror.view().unwrap().clone();
    let terminals = &mut view.projects[0].panels[0].terminals;
    change(
        terminals
            .iter_mut()
            .find(|t| t.id == TerminalId(id))
            .unwrap(),
    );
    a.on_server(ServerMsg::SessionView(view));
}

/// Moves the panel's focus to terminal `id`, as a `SessionView` would.
fn focus(a: &mut App, id: u64) {
    let mut view = a.mirror.view().unwrap().clone();
    view.projects[0].panels[0].focused_terminal = Some(TerminalId(id));
    a.on_server(ServerMsg::SessionView(view));
}

/// Whether a symbol is a frame of the Unicode spinner.
fn spinner(symbol: &str) -> bool {
    symbol
        .chars()
        .next()
        .is_some_and(|c| ('\u{2800}'..='\u{28ff}').contains(&c))
}

// The 3-terminal grid in 100×24 is laid out in the 98×24 inset area at (2, 0), right of
// the gap beside the sidebar (columns 0 and 1): terminal 1 is columns 2 to 50 (its gap
// columns are 49 and 50) and rows 0 to 23; terminals 2 and 3 are columns 51 to 99, rows 0
// to 11 (terminal 2's gap row is 11) and 12 to 23.

#[test]
fn three_terminals_have_title_rows_and_a_gap_and_no_boxes() {
    let a = app_with(3, 2);
    let (_, buf, rows) = render(&a);
    // The bordered look: each title row is a rule under its texts, as wide as its block.
    assert_eq!(text(&buf, 2, 0, 13), "─ 1 ❯  nvim ─");
    assert_eq!(text(&buf, 15, 0, 34), "─".repeat(34));
    assert_eq!(text(&buf, 51, 0, 20), "─ 2 ❯  cargo watch ─");
    assert_eq!(text(&buf, 71, 0, 29), "─".repeat(29));
    assert_eq!(text(&buf, 51, 12, 11), "─ 3 ❯  sh ─");
    assert_eq!(text(&buf, 62, 12, 38), "─".repeat(38));
    // The screens start right under the title rows, in the block's first column.
    assert_eq!(text(&buf, 2, 1, 7), "term 1 ");
    assert_eq!(text(&buf, 51, 1, 7), "term 2 ");
    assert_eq!(text(&buf, 51, 13, 7), "term 3 ");
    // The gap columns are terminal 1's last two columns, on every row of the grid; the line
    // is in the first of them. The terminals at the right edge have none.
    for y in 0..24 {
        assert_eq!(buf[(49, y)].symbol(), "│", "row {y}");
        assert_eq!(buf[(50, y)].symbol(), " ", "row {y}");
    }
    for y in 0..24 {
        assert_ne!(buf[(99, y)].symbol(), "│", "row {y}");
        assert_eq!(buf[(0, y)].symbol(), " ", "row {y}");
        assert_eq!(buf[(1, y)].symbol(), " ", "row {y}");
    }
    // The gap row and the gap beside the sidebar are blank: a title rule is the only line
    // between terminals 2 and 3.
    assert_eq!(text(&buf, 51, 11, 49).trim(), "", "the gap row");
    assert_eq!(
        text(&buf, 2, 11, 47).trim(),
        "",
        "terminal 1's screen goes on"
    );
    assert!(
        !rows.iter().any(|r| r.contains(['╭', '╮', '╰', '╯'])),
        "{rows:#?}"
    );
}

#[test]
fn the_bordered_look_has_todays_colours() {
    let a = app_with(3, 2);
    let theme = Theme::default();
    let (_, buf, _) = render(&a);
    // Terminal 1 (unfocused): its rule, number, icon and name.
    assert_eq!(buf[(2, 0)].fg, color(theme.border));
    assert_eq!(buf[(22, 0)].fg, color(theme.border));
    assert_eq!(buf[(4, 0)].fg, color(theme.muted));
    assert_eq!(buf[(6, 0)].fg, color(theme.title));
    assert_eq!(buf[(9, 0)].fg, color(theme.title));
    assert!(!buf[(9, 0)].modifier.contains(Modifier::BOLD));
    // Terminal 2 (focused): no bar, the focused rule, and its name bold in the accent.
    assert_eq!(buf[(51, 0)].symbol(), "─");
    assert_eq!(buf[(51, 0)].fg, color(theme.border_focused));
    assert_eq!(buf[(91, 0)].fg, color(theme.border_focused));
    assert_eq!(buf[(53, 0)].fg, color(theme.muted));
    assert_eq!(buf[(58, 0)].fg, color(theme.accent));
    assert!(buf[(58, 0)].modifier.contains(Modifier::BOLD));
    assert_ne!(color(theme.border), color(theme.border_focused));
    // The gap, and no fill anywhere: the screens and the gaps alike.
    assert_eq!(buf[(49, 5)].fg, color(theme.border));
    for y in 0..24 {
        for x in 0..100 {
            assert_eq!(buf[(x, y)].bg, Color::Reset, "({x}, {y})");
        }
    }
}

#[test]
fn the_filled_look_shades_the_blocks_and_leaves_the_padding_blank() {
    let a = filled(app_with(3, 2));
    let theme = Theme::default();
    let (_, buf, rows) = render(&a);
    assert_eq!((a.surface().muted(), MUTED), (MUTED, MUTED));
    // Terminal 2 is focused: `element`, the bar, its number muted, its icon in the text
    // colour and its name bold in it.
    for x in 51..100 {
        assert_eq!(buf[(x, 0)].bg, ELEMENT, "column {x}");
    }
    assert_eq!(buf[(51, 0)].symbol(), BAR);
    assert_eq!(buf[(51, 0)].fg, color(theme.accent));
    assert_eq!(text(&buf, 52, 0, 18), " 2 ❯  cargo watch ");
    assert_eq!(text(&buf, 70, 0, 30).trim(), "");
    assert_eq!(buf[(53, 0)].fg, MUTED);
    assert_eq!(buf[(55, 0)].fg, TEXT);
    for x in 58..69 {
        assert_eq!(buf[(x, 0)].fg, TEXT, "column {x}");
        assert!(buf[(x, 0)].modifier.contains(Modifier::BOLD), "column {x}");
    }
    // The others: `panel`, no bar, everything muted.
    for (x0, y, w) in [(2, 0, 47), (51, 12, 49)] {
        for x in x0..x0 + w {
            assert_eq!(buf[(x, y)].bg, PANEL, "({x}, {y})");
            assert!(!buf[(x, y)].modifier.contains(Modifier::BOLD), "({x}, {y})");
        }
        assert_eq!(buf[(x0, y)].symbol(), " ");
        for x in [2, 4, 7] {
            assert_eq!(buf[(x0 + x, y)].fg, MUTED, "({x}, {y})");
        }
    }
    assert_eq!(text(&buf, 2, 0, 12), "  1 ❯  nvim ");
    assert_eq!(text(&buf, 51, 12, 10), "  3 ❯  sh ");
    // The screens are on the `panel` shade: the text and the cells after it, every row.
    for (x, y) in [
        (2, 1),
        (30, 1),
        (48, 23),
        (51, 13),
        (99, 23),
        (51, 1),
        (99, 10),
    ] {
        assert_eq!(buf[(x, y)].bg, PANEL, "({x}, {y})");
    }
    assert_eq!(text(&buf, 2, 1, 6), "term 1");
    // The gap columns, the gap row and the gap beside the sidebar are blank on the default
    // background.
    for y in 0..24 {
        for x in [0, 1, 49, 50] {
            assert_eq!(buf[(x, y)].symbol(), " ", "({x}, {y})");
            assert_eq!(buf[(x, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "({x}, {y})");
        }
    }
    for x in 51..100 {
        assert_eq!(
            buf[(x, 11)].bg,
            Color::Rgb(0x1e, 0x1e, 0x2e),
            "the gap row, column {x}"
        );
    }
    // No line is drawn anywhere.
    assert!(!rows.iter().any(|r| r.contains(['─', '│', '╭'])));
}

#[test]
fn the_focused_title_row_follows_the_focus() {
    let mut a = filled(app_with(3, 1));
    let (_, buf, _) = render(&a);
    assert_eq!((buf[(2, 0)].symbol(), buf[(2, 0)].bg), (BAR, ELEMENT));
    assert_eq!((buf[(51, 0)].symbol(), buf[(51, 0)].bg), (" ", PANEL));
    assert_eq!((buf[(51, 12)].symbol(), buf[(51, 12)].bg), (" ", PANEL));
    focus(&mut a, 33);
    let (_, buf, _) = render(&a);
    assert_eq!((buf[(2, 0)].symbol(), buf[(2, 0)].bg), (" ", PANEL));
    assert_eq!((buf[(51, 0)].symbol(), buf[(51, 0)].bg), (" ", PANEL));
    assert_eq!((buf[(51, 12)].symbol(), buf[(51, 12)].bg), (BAR, ELEMENT));
    assert!(buf[(58, 12)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(9, 0)].modifier.contains(Modifier::BOLD));
}

#[test]
fn five_terminals_make_a_main_terminal_and_a_two_by_two_grid() {
    let a = app_with(5, 1);
    let (_, buf, rows) = render(&a);
    // Terminal 1 on the left half of the inset area, then columns of 24 and 25 at 51 and
    // 75, rows at 0 and 12.
    for (i, (x, y)) in [(2, 0), (51, 0), (75, 0), (51, 12), (75, 12)]
        .into_iter()
        .enumerate()
    {
        let want = format!("─ {} ❯  ", i + 1);
        assert_eq!(text(&buf, x, y, 7), want, "terminal {}", i + 1);
    }
    // Two pairs of gap columns, a line in the first of each: after terminal 1, and between
    // the grid's columns.
    for y in 0..24 {
        assert_eq!(buf[(49, y)].symbol(), "│", "row {y}");
        assert_eq!(buf[(73, y)].symbol(), "│", "row {y}");
    }
    assert!(!rows.iter().any(|r| r.contains('╭')));
}

#[test]
fn a_number_of_two_digits_moves_the_icon_and_the_name_one_column() {
    // Ten terminals: five columns (19, 20, 19, 20 and 20 of the 98, from column 2) and two
    // rows of 12.
    let a = app_with(10, 1);
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 60, 12, 11), "─ 9 ❯  sh ─");
    assert_eq!(text(&buf, 80, 12, 12), "─ 10 ❯  sh ─");
    let a = filled(app_with(10, 10));
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 80, 12, 11), "┃ 10 ❯  sh ");
    assert_eq!((buf[(82, 12)].fg, buf[(83, 12)].fg), (MUTED, MUTED));
    assert_eq!(buf[(85, 12)].fg, TEXT);
    assert!(buf[(88, 12)].modifier.contains(Modifier::BOLD));
}

#[test]
fn a_single_terminal_has_no_title_row_and_no_gap() {
    for a in [app_with(1, 1), filled(app_with(1, 1))] {
        let (_, buf, rows) = render(&a);
        // Only the gap beside the sidebar: the screen keeps every row and reaches the right
        // edge.
        assert!(rows[0].starts_with("  term 1"), "{}", rows[0]);
        assert!(!rows.iter().any(|r| r.contains(['╭', '│', '─', '┃'])));
        let shade = if a.filled() { PANEL } else { Color::Reset };
        // The gap: the terminal's background, written as a colour in the filled look so a
        // translucent terminal shows nothing through it.
        let gap = if a.filled() {
            Color::Rgb(0x1e, 0x1e, 0x2e)
        } else {
            Color::Reset
        };
        for y in 0..24 {
            assert_eq!(buf[(0, y)].bg, gap, "(0, {y})");
            assert_eq!(buf[(1, y)].bg, gap, "(1, {y})");
            for x in 2..100 {
                assert_eq!(buf[(x, y)].bg, shade, "({x}, {y})");
            }
        }
    }
}

#[test]
fn the_filled_look_draws_default_cells_on_the_shade_and_keeps_a_programs_own_background() {
    use deck_core::protocol::{Color as C, Line, Run, Style};
    let mut a = filled(app_with(1, 1));
    let run = |col: u16, text: &str, bg: C, flags: u16| Run {
        col,
        text: text.into(),
        style: Style {
            bg,
            flags,
            ..Style::default()
        },
        link: None,
    };
    // One line, ending at column 6; the rows under it have nothing.
    let l = Line {
        wrapped: false,
        runs: vec![
            run(0, "ab", C::Default, 0),
            run(2, "cd", C::Rgb(1, 2, 3), 0),
            run(4, "ef", C::Default, Style::REVERSE),
        ],
    };
    let mut f = frame(true, (98, 24), vec![(0, l)]);
    f.terminal = TerminalId(31);
    a.on_server(ServerMsg::Frame(f));
    let (_, buf, _) = render(&a);
    // A default cell: the shade behind the default text colour.
    for x in 2..4 {
        assert_eq!(
            (buf[(x, 0)].fg, buf[(x, 0)].bg),
            (TEXT, PANEL),
            "column {x}"
        );
    }
    // A cell with its own background keeps it.
    for x in 4..6 {
        assert_eq!(buf[(x, 0)].bg, Color::Rgb(1, 2, 3), "column {x}");
    }
    // A reversed default cell: the shade and the default text colour, reversed by the
    // outer terminal (the text colour behind shade text).
    for x in 6..8 {
        let cell = &buf[(x, 0)];
        assert_eq!((cell.fg, cell.bg), (TEXT, PANEL), "column {x}");
        assert!(cell.modifier.contains(Modifier::REVERSED), "column {x}");
    }
    // Past the line's last run, and the rows with no line: the shade.
    for (x, y) in [(8, 0), (99, 0), (2, 1), (50, 12), (99, 23)] {
        assert_eq!(buf[(x, y)].bg, PANEL, "({x}, {y})");
    }
    // The gap beside the sidebar: the terminal's background.
    for y in 0..24 {
        assert_eq!(buf[(0, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "row {y}");
        assert_eq!(buf[(1, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "row {y}");
    }
}

#[test]
fn an_agents_title_row_has_its_icon_its_kind_and_its_status_mark() {
    let theme = Theme::default();
    // (status, the mark's colour, bold)
    let cases = [
        (AgentStatus::Waiting, color(theme.warning), true),
        (AgentStatus::Working, color(theme.accent), false),
        (AgentStatus::Active, color(theme.accent), false),
        (AgentStatus::Idle, color(theme.ok), false),
        // The `muted` role is the filled look's grey there.
        (AgentStatus::Quiet, MUTED, false),
    ];
    for (status, fg, bold) in cases {
        for focused in [1, 2] {
            let mut a = filled(app_with(3, focused));
            edit(&mut a, 31, |t| {
                t.title = Some("Fix login bug".into());
                t.agent = Some(agent(AgentKind::Claude, status));
            });
            let (_, buf, _) = render(&a);
            let shade = if focused == 1 { ELEMENT } else { PANEL };
            // The icon in Claude's colour, focused or not, on the row's background.
            assert_eq!(buf[(6, 0)].symbol(), "✻", "{status:?}");
            assert_eq!(buf[(6, 0)].fg, claude_color(), "{status:?}");
            assert_eq!(buf[(6, 0)].bg, shade, "{status:?}");
            assert_eq!(text(&buf, 9, 0, 23), "claude · Fix login bug ");
            // Terminal 1's title row is columns 2 to 48: the mark's slot is columns 45 and
            // 46, and two blank columns end the row.
            let mark = &buf[(45, 0)];
            match status {
                AgentStatus::Waiting => assert_eq!(mark.symbol(), "!"),
                AgentStatus::Idle => assert_eq!(mark.symbol(), "●"),
                AgentStatus::Quiet => assert_eq!(mark.symbol(), "○"),
                _ => assert!(spinner(mark.symbol()), "{status:?}: {}", mark.symbol()),
            }
            assert_eq!(mark.fg, fg, "{status:?}");
            assert_eq!(mark.bg, shade, "{status:?}");
            assert_eq!(mark.modifier.contains(Modifier::BOLD), bold, "{status:?}");
            assert_eq!(text(&buf, 44, 0, 1), " ");
            assert_eq!(text(&buf, 46, 0, 3), "   ");
            assert_eq!(buf[(49, 0)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "the gap");
        }
    }
    // The bordered look: the same cells over the rule, the mark in the theme's colours.
    let mut a = app_with(3, 2);
    edit(&mut a, 31, |t| {
        t.title = Some("Fix login bug".into());
        t.agent = Some(agent(AgentKind::Claude, AgentStatus::Quiet));
    });
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 2, 0, 31), "─ 1 ✻  claude · Fix login bug ─");
    assert_eq!(text(&buf, 43, 0, 7), "─ ○ ──│");
    assert_eq!(buf[(6, 0)].fg, claude_color());
    assert_eq!(buf[(45, 0)].fg, color(theme.muted));
}

#[test]
fn a_running_command_shows_the_muted_spinner_and_a_shell_no_mark() {
    let mut a = filled(app_with(3, 1));
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 94, 0, 6).trim(), "", "a shell at its prompt");
    edit(&mut a, 32, |t| t.busy = true);
    let (_, buf, _) = render(&a);
    // Terminal 2's title row is columns 51 to 99: the slot is columns 96 and 97.
    assert!(spinner(buf[(96, 0)].symbol()), "{}", buf[(96, 0)].symbol());
    assert_eq!(buf[(96, 0)].fg, MUTED);
    assert_eq!(buf[(96, 0)].bg, PANEL);
    assert_eq!(text(&buf, 97, 0, 3), "   ");
    // The icon stays the program's, in the row's colours.
    assert_eq!((buf[(55, 0)].symbol(), buf[(55, 0)].fg), ("❯", MUTED));
}

#[test]
fn a_long_name_is_cut_before_the_status_mark_and_before_the_rows_end() {
    let long = "abcdefghij".repeat(6);
    let mut a = app_with(3, 1);
    edit(&mut a, 32, |t| t.title = Some(long.clone()));
    let (_, buf, _) = render(&a);
    // No mark: the name ends two columns before the row's end (a blank and the rule here).
    assert_eq!(text(&buf, 58, 0, 40), format!("{}…", &long[..39]));
    assert_eq!(text(&buf, 98, 0, 2), " ─");
    // A mark: the name ends one column before its slot.
    edit(&mut a, 32, |t| t.busy = true);
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 58, 0, 37), format!("{}…", &long[..36]));
    assert_eq!(buf[(95, 0)].symbol(), " ");
    assert!(spinner(buf[(96, 0)].symbol()));
    assert_eq!(text(&buf, 97, 0, 3), " ──");
    // The filled look cuts in the same cells.
    let a = filled(a);
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 58, 0, 37), format!("{}…", &long[..36]));
    assert!(spinner(buf[(96, 0)].symbol()));
    assert_eq!(text(&buf, 97, 0, 3), "   ");
}

#[test]
fn a_wide_character_name_keeps_its_columns_and_is_cut_by_columns() {
    let mut a = app_with(3, 1);
    edit(&mut a, 32, |t| t.title = Some("日本語".into()));
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(58, 0)].symbol(), "日");
    assert_eq!(buf[(60, 0)].symbol(), "本");
    assert_eq!(buf[(62, 0)].symbol(), "語");
    assert_eq!(text(&buf, 64, 0, 2), " ─");
    // Ten terminals: terminal 2's title row (columns 21 to 38) has 9 columns for the
    // name, which holds four of the two-column characters and the `…`.
    let mut a = app_with(10, 1);
    edit(&mut a, 32, |t| t.title = Some("日本語".repeat(3)));
    let (_, buf, _) = render(&a);
    for (i, c) in ["日", "本", "語", "日"].into_iter().enumerate() {
        let x = 28 + 2 * u16::try_from(i).unwrap();
        assert_eq!(buf[(x, 0)].symbol(), c, "column {x}");
    }
    assert_eq!(text(&buf, 36, 0, 4), "… ─│");
}

#[test]
fn the_cursor_is_shown_at_the_focused_terminals_cursor_only() {
    let a = app_with(3, 3);
    let mut t = Terminal::new(TestBackend::new(SIZE.0, SIZE.1)).unwrap();
    t.draw(|f| draw(f, &a)).unwrap();
    // Terminal 3: its rect starts at (51, 12) and its screen one row down, under the title
    // row; the cursor is at column 1, row 0 of that screen.
    t.backend_mut().assert_cursor_position((52, 13));
}

#[test]
fn a_smaller_client_draws_the_grid_cropped_and_hits_the_same_cells() {
    // The terminals follow a 100×24 window; this client's is 60 columns wide.
    let mut a = app_with(3, 1);
    run(&mut a, &[ct::Event::Resize(60, 24)]);
    let (_, buf, _) = render(&a);
    assert_eq!(buf.area.width, 60);
    assert_eq!(text(&buf, 2, 0, 13), "─ 1 ❯  nvim ─");
    assert_eq!(
        buf[(49, 5)].symbol(),
        "│",
        "the gap is where the daemon's is"
    );
    assert_eq!(text(&buf, 51, 0, 9), "─ 2 ❯  ca");
    assert_eq!(text(&buf, 51, 1, 6), "term 2");
    // A click there is on terminal 2's screen.
    assert_eq!(
        run(&mut a, &[left(ct::MouseEventKind::Down, 55, 4)]),
        [focus_action(32)]
    );
}

#[test]
fn the_keys_after_the_prefix_add_close_and_move_focus() {
    let mut a = app_with(3, 3);
    assert_eq!(
        run(&mut a, &[prefix(), ch('t')]),
        [action(Act::NewTerminal { panel: None })]
    );
    for (keys, dir) in [
        (vec![prefix(), ch('h')], Direction::Left),
        (vec![prefix(), key(ct::KeyCode::Left)], Direction::Left),
        (vec![prefix(), ch('l')], Direction::Right),
        (vec![prefix(), key(ct::KeyCode::Right)], Direction::Right),
        (vec![prefix(), ch('k')], Direction::Up),
        (vec![prefix(), key(ct::KeyCode::Up)], Direction::Up),
        (vec![prefix(), ch('j')], Direction::Down),
        (vec![prefix(), key(ct::KeyCode::Down)], Direction::Down),
    ] {
        assert_eq!(run(&mut a, &keys), [action(Act::FocusDirection { dir })]);
    }
}

#[test]
fn closing_a_terminal_asks_first_and_names_its_index() {
    let mut a = app_with(3, 2);
    assert!(run(&mut a, &[prefix(), ch('x')]).is_empty());
    let Some(Modal::Confirm(c)) = &a.modal else {
        panic!("a confirmation");
    };
    assert_eq!(c.question, "Close terminal 2?");
    assert!(run(&mut a, &[ch('n')]).is_empty());
    assert!(a.modal.is_none());
    run(&mut a, &[prefix(), ch('x')]);
    assert_eq!(
        run(&mut a, &[ch('y')]),
        [action(Act::CloseTerminal {
            terminal: TerminalId(32)
        })]
    );
}

#[test]
fn a_click_in_an_unfocused_terminal_focuses_it_and_is_not_forwarded() {
    let mut a = app_with(3, 1);
    // Terminals 1 and 2 run a program that asked for the mouse.
    for (id, size) in [(31, (47, 23)), (32, (49, 10))] {
        let mut f = frame(false, size, vec![]);
        f.terminal = TerminalId(id);
        f.modes = Modes(Modes::MOUSE_CLICK | Modes::SGR_MOUSE);
        a.on_server(ServerMsg::Frame(f));
    }
    let down = ct::MouseEventKind::Down;
    let up = ct::MouseEventKind::Up;
    // A cell inside terminal 2 (block 51..100 x 0..11).
    assert_eq!(run(&mut a, &[left(down, 60, 4)]), [focus_action(32)]);
    // The release of that click goes nowhere either.
    assert!(run(&mut a, &[left(up, 60, 4)]).is_empty());
    // Once focus moved (the daemon's view), a click is forwarded to the program.
    focus(&mut a, 32);
    let out = run(&mut a, &[left(down, 60, 4)]);
    // Terminal 2's screen starts at (51, 1): the cell is (9, 3), 1-based (10, 4).
    assert_eq!(
        out,
        [Out::Send(ClientMsg::Input {
            terminal: TerminalId(32),
            bytes: b"\x1b[<0;10;4M".to_vec()
        })]
    );
    run(&mut a, &[left(up, 60, 4)]);
    // Its first and last cells: the block's first column under the title row, and the
    // grid's last column and the row above its gap row.
    for ((x, y), report) in [((51, 1), "1;1"), ((99, 10), "49;10")] {
        let out = run(&mut a, &[left(down, x, y)]);
        let bytes = format!("\x1b[<0;{report}M").into_bytes();
        assert_eq!(
            out,
            [Out::Send(ClientMsg::Input {
                terminal: TerminalId(32),
                bytes
            })],
            "({x}, {y})"
        );
        run(&mut a, &[left(up, x, y)]);
    }
    // A click on its title row is not a click on the program, nor one on the gap beside the
    // sidebar.
    for (x, y) in [(60, 0), (99, 0), (0, 5), (1, 5)] {
        assert!(
            run(&mut a, &[left(down, x, y), left(up, x, y)]).is_empty(),
            "({x}, {y})"
        );
        assert!(a.drag.is_none(), "({x}, {y})");
    }
    // Terminal 1's last column before the gap is its screen's column 47, and its last
    // row, the window's last, its row 23.
    focus(&mut a, 31);
    let out = run(&mut a, &[left(down, 48, 23)]);
    assert_eq!(
        out,
        [Out::Send(ClientMsg::Input {
            terminal: TerminalId(31),
            bytes: b"\x1b[<0;47;23M".to_vec()
        })]
    );
    run(&mut a, &[left(up, 48, 23)]);
    assert!(run(&mut a, &[left(down, 1, 23), left(up, 1, 23)]).is_empty());
    // The gap columns belong to no program: a press on either starts a drag.
    for x in [49, 50] {
        assert!(run(&mut a, &[left(down, x, 4)]).is_empty());
        assert!(a.drag.is_some());
        assert!(run(&mut a, &[left(up, x, 4)]).is_empty());
    }
}

#[test]
fn a_click_on_a_title_row_focuses_its_terminal() {
    let (down, up) = (ct::MouseEventKind::Down, ct::MouseEventKind::Up);
    // A press on a title row focuses its terminal, as in its screen; no title row resizes
    // (part 13: the row boundary is the gap row above it).
    let mut a = app_with(3, 1);
    assert_eq!(run(&mut a, &[left(down, 60, 0)]), [focus_action(32)]);
    assert!(a.drag.is_none());
    assert!(run(&mut a, &[left(up, 60, 0)]).is_empty());
    let mut a = app_with(3, 1);
    assert_eq!(run(&mut a, &[left(down, 60, 12)]), [focus_action(33)]);
    assert!(a.drag.is_none());
    // A press that moves does nothing more: no drag shows, nothing is sent.
    assert!(run(&mut a, &[left(ct::MouseEventKind::Drag, 70, 16)]).is_empty());
    let (_, buf, rows) = render(&a);
    assert!(!rows[23].contains("RESIZE"), "{}", rows[23]);
    assert_ne!(buf[(60, 11)].fg, color(Theme::default().accent));
    assert!(run(&mut a, &[left(up, 70, 16)]).is_empty());
    assert!(a.drag.is_none());
    // On the focused terminal's title row a click does nothing.
    let mut a = app_with(3, 3);
    assert!(run(&mut a, &[left(down, 60, 12), left(up, 60, 12)]).is_empty());
    assert!(a.drag.is_none());
    let mut a = app_with(3, 1);
    assert!(run(&mut a, &[left(down, 10, 0), left(up, 10, 0)]).is_empty());
    // The title rows of both looks are the same cells.
    let mut a = filled(app_with(3, 1));
    assert_eq!(
        run(&mut a, &[left(down, 99, 12), left(up, 99, 12)]),
        [focus_action(33)]
    );
}

#[test]
fn a_right_click_on_a_title_row_focuses_and_opens_no_menu() {
    let right = |x, y| mouse(ct::MouseEventKind::Down(ct::MouseButton::Right), x, y);
    let mut a = app_with(3, 1);
    // An unfocused terminal's: the press focuses it, as on a border before.
    assert_eq!(run(&mut a, &[right(60, 0)]), [focus_action(32)]);
    assert!(a.context.is_none());
    // Terminal 3's, under the gap row: no drag for the right button.
    let mut a = app_with(3, 1);
    assert_eq!(run(&mut a, &[right(60, 12)]), [focus_action(33)]);
    assert!(a.context.is_none() && a.drag.is_none());
    // The focused terminal's, the gap columns, a gap row and the gap beside the sidebar:
    // nothing.
    for (x, y) in [
        (10, 0),
        (48, 0),
        (49, 0),
        (49, 5),
        (50, 5),
        (60, 11),
        (0, 5),
        (1, 5),
    ] {
        let mut a = app_with(3, 1);
        assert!(run(&mut a, &[right(x, y)]).is_empty(), "({x}, {y})");
        assert!(a.context.is_none() && a.drag.is_none(), "({x}, {y})");
    }
    // In the screen under the title row the menu opens.
    let mut a = app_with(3, 1);
    assert!(run(&mut a, &[right(10, 1)]).is_empty());
    assert!(a.context.is_some());
}

#[test]
fn the_wheel_scrolls_the_terminal_under_the_pointer_without_moving_focus() {
    let mut a = app_with(3, 1);
    let mut f = frame(false, (49, 11), vec![]);
    f.terminal = TerminalId(33);
    f.history = 50;
    a.on_server(ServerMsg::Frame(f));
    let out = run(&mut a, &[mouse(ct::MouseEventKind::ScrollUp, 60, 15)]);
    assert_eq!(
        out,
        [Out::Send(ClientMsg::Scroll {
            terminal: TerminalId(33),
            to: ScrollTo::Lines(3)
        })]
    );
    assert!(a.scroll_mode.is_none());
    assert_eq!(a.mirror.focused_id(), Some(TerminalId(31)));
    // Over its title row, the gap row above it and the gap beside the sidebar the wheel does
    // nothing.
    for (x, y) in [(60, 12), (60, 11), (0, 15), (1, 15)] {
        assert!(
            run(&mut a, &[mouse(ct::MouseEventKind::ScrollUp, x, y)]).is_empty(),
            "({x}, {y})"
        );
    }
}

#[test]
fn the_default_config_binds_the_new_actions() {
    let c = Config::default();
    for name in [
        "new_terminal",
        "close_terminal",
        "focus_left",
        "focus_right",
        "focus_up",
        "focus_down",
    ] {
        assert!(!c.keys[name].is_empty(), "{name}");
    }
}

/// Marks terminal `id` of the app's only panel as an exited kept terminal.
fn exit_terminal(a: &mut App, id: u64, code: i32) {
    edit(a, id, |t| {
        t.keep = true;
        t.exit_status = Some(code);
    });
}

#[test]
fn an_exited_terminal_shows_its_code_muted_after_its_name() {
    let theme = Theme::default();
    // Bordered: the whole row is muted, focused or not, as its border was.
    for focused in [1, 2] {
        let mut a = app_with(3, focused);
        exit_terminal(&mut a, 32, 3);
        let (_, buf, _) = render(&a);
        assert_eq!(text(&buf, 51, 0, 31), "─ 2 ❯  cargo watch · exited 3 ─");
        for x in [51, 58, 70, 81, 99] {
            assert_eq!(buf[(x, 0)].fg, color(theme.muted), "column {x}");
        }
        // A running neighbour keeps its own colours.
        assert_eq!(text(&buf, 2, 0, 13), "─ 1 ❯  nvim ─");
        assert_ne!(buf[(9, 0)].fg, color(theme.muted));
    }
    // Filled: the name as the focus says, ` · exited <code>` muted.
    let mut a = filled(app_with(3, 2));
    exit_terminal(&mut a, 32, 3);
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 51, 0, 30), "┃ 2 ❯  cargo watch · exited 3 ");
    assert_eq!(buf[(58, 0)].fg, TEXT);
    assert!(buf[(58, 0)].modifier.contains(Modifier::BOLD));
    for x in 70..80 {
        assert_eq!(buf[(x, 0)].fg, MUTED, "column {x}");
        assert!(!buf[(x, 0)].modifier.contains(Modifier::BOLD), "column {x}");
    }
    // A long name leaves the code in sight.
    edit(&mut a, 32, |t| t.title = Some("abcdefghij".repeat(6)));
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 86, 0, 14), "… · exited 3  ");
}

#[test]
fn closing_an_exited_terminal_needs_no_confirmation() {
    let mut a = app_with(3, 2);
    exit_terminal(&mut a, 32, 0);
    let out = run(&mut a, &[prefix(), ch('x')]);
    assert!(a.modal.is_none());
    assert_eq!(
        out,
        [action(Act::CloseTerminal {
            terminal: TerminalId(32)
        })]
    );
}

/// `app_with` on the default config (only the sidebar off): the blocks have their padding,
/// two columns on either side of the screen and a row above and below it. The frames are
/// sent again at the padded sizes.
fn padded(n: u64, focus: u64) -> App {
    let mut a = app_with(n, focus);
    a.apply_config(Config {
        sidebar: false,
        ..Config::default()
    });
    let grid = crate::grid::Grid::of(&a).unwrap();
    for i in 0..grid.ids.len() {
        let inner = grid.inner(i);
        let mut f = frame(
            true,
            (inner.width, inner.height),
            vec![(0, line(&format!("term {}", i + 1)))],
        );
        f.terminal = grid.ids[i];
        a.on_server(ServerMsg::Frame(f));
    }
    a
}

#[test]
fn the_default_padding_is_inside_the_blocks_on_their_shade() {
    let rect = |r: deck_core::layout::Rect| (r.x, r.y, r.width, r.height);
    // One terminal: the 98×24 block right of the gap, its screen two columns in from either
    // side and a row in from the top and the bottom.
    let a = filled(padded(1, 1));
    let grid = crate::grid::Grid::of(&a).unwrap();
    assert_eq!(rect(grid.block(0)), (2, 0, 98, 24));
    assert_eq!(rect(grid.inner(0)), (4, 1, 94, 22));
    assert!(grid.title(0).is_none(), "the padding row is no title row");
    // Three: under each title row the block's body, the screen inside its padding.
    let a = filled(padded(3, 2));
    let grid = crate::grid::Grid::of(&a).unwrap();
    let want = [(4, 2, 43, 21), (53, 2, 45, 8), (53, 14, 45, 9)];
    for (i, want) in want.into_iter().enumerate() {
        assert_eq!(rect(grid.inner(i)), want, "terminal {}", i + 1);
    }
    let (_, buf, _) = render(&a);
    // The whole body of each block is on the `panel` shade: the padding and the screen.
    for (x0, y0, w, h) in [(2, 1, 47, 23), (51, 1, 49, 10), (51, 13, 49, 11)] {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                assert_eq!(buf[(x, y)].bg, PANEL, "({x}, {y})");
            }
        }
    }
    assert_eq!(text(&buf, 4, 2, 6), "term 1");
    assert_eq!(text(&buf, 53, 14, 6), "term 3");
    assert_eq!(text(&buf, 2, 1, 47).trim(), "", "the padding row");
    // The gaps stay on the default background.
    for y in 0..24 {
        for x in [0, 1, 49, 50] {
            assert_eq!(buf[(x, y)].bg, Color::Rgb(0x1e, 0x1e, 0x2e), "({x}, {y})");
        }
    }
}

#[test]
fn a_terminal_running_an_agent_has_no_padding_and_its_block_stays() {
    let rect = |r: deck_core::layout::Rect| (r.x, r.y, r.width, r.height);
    let mut a = filled(padded(3, 2));
    edit(&mut a, 32, |t| {
        t.agent = Some(agent(AgentKind::Claude, AgentStatus::Idle));
    });
    let grid = crate::grid::Grid::of(&a).unwrap();
    // Terminal 2 runs an agent: its screen is its whole block under the title row.
    assert_eq!(rect(grid.block(1)), (51, 0, 49, 11));
    assert_eq!(rect(grid.inner(1)), (51, 1, 49, 10));
    // The others keep their padding.
    assert_eq!(rect(grid.inner(0)), (4, 2, 43, 21));
    assert_eq!(rect(grid.inner(2)), (53, 14, 45, 9));
}

#[test]
fn a_click_in_the_padding_focuses_its_terminal_and_reaches_no_program() {
    let mut a = padded(3, 1);
    // Terminal 2's program asked for the mouse.
    let grid = crate::grid::Grid::of(&a).unwrap();
    let inner = grid.inner(1);
    let mut f = frame(false, (inner.width, inner.height), vec![]);
    f.terminal = TerminalId(32);
    f.modes = Modes(Modes::MOUSE_CLICK | Modes::SGR_MOUSE);
    a.on_server(ServerMsg::Frame(f));
    let (down, up) = (ct::MouseEventKind::Down, ct::MouseEventKind::Up);
    // Unfocused: a press on its padding focuses it, as one on its screen would.
    assert_eq!(run(&mut a, &[left(down, 51, 5)]), [focus_action(32)]);
    assert!(run(&mut a, &[left(up, 51, 5)]).is_empty());
    focus(&mut a, 32);
    // Focused: its padding (left, right, the rows above and below the screen) reaches
    // nothing, and starts no drag.
    for (x, y) in [(51, 5), (52, 5), (98, 5), (99, 5), (60, 1), (60, 10)] {
        assert!(
            run(&mut a, &[left(down, x, y), left(up, x, y)]).is_empty(),
            "({x}, {y})"
        );
        assert!(a.drag.is_none(), "({x}, {y})");
    }
    // Its screen's first cell is (53, 2), its last (97, 9).
    for ((x, y), report) in [((53, 2), "1;1"), ((97, 9), "45;8")] {
        let bytes = format!("\x1b[<0;{report}M").into_bytes();
        assert_eq!(
            run(&mut a, &[left(down, x, y)]),
            [Out::Send(ClientMsg::Input {
                terminal: TerminalId(32),
                bytes
            })],
            "({x}, {y})"
        );
        run(&mut a, &[left(up, x, y)]);
    }
}

#[test]
fn without_gaps_the_terminals_touch_and_their_seam_is_no_boundary() {
    let mut a = app_with(3, 1);
    a.apply_config(Config {
        gaps: false,
        ..no_sidebar()
    });
    let grid = crate::grid::Grid::of(&a).unwrap();
    // The whole 100×24 panel area: terminal 1 is columns 0 to 49, terminals 2 and 3 columns
    // 50 to 99, rows 0 to 11 and 12 to 23; no gap column, no gap row.
    let block = |i| {
        let r = grid.block(i);
        (r.x, r.y, r.width, r.height)
    };
    assert_eq!(block(0), (0, 0, 50, 24));
    assert_eq!(block(1), (50, 0, 50, 12));
    assert_eq!(block(2), (50, 12, 50, 12));
    assert!((0..3).all(|i| grid.gap(i).is_none() && grid.gap_row(i).is_none()));
    let (_, buf, rows) = render(&a);
    assert_eq!(text(&buf, 0, 0, 13), "─ 1 ❯  nvim ─");
    assert_eq!(text(&buf, 50, 0, 20), "─ 2 ❯  cargo watch ─");
    assert_eq!(text(&buf, 50, 12, 11), "─ 3 ❯  sh ─");
    assert_eq!(text(&buf, 0, 1, 6), "term 1");
    assert_eq!(text(&buf, 50, 1, 6), "term 2");
    assert!(!rows.iter().any(|r| r.contains('│')), "{rows:#?}");
    // A press on either side of the seam is a press on a terminal, never a drag: terminal
    // 1's last column (focused, its program not asking for the mouse), terminal 2's first
    // column, terminal 2's last row and terminal 3's title row.
    let down = ct::MouseEventKind::Down;
    let up = ct::MouseEventKind::Up;
    assert!(run(&mut a, &[left(down, 49, 5)]).is_empty());
    assert!(a.drag.is_none());
    run(&mut a, &[left(up, 49, 5)]);
    for (x, y, id) in [(50, 5, 32), (60, 11, 32), (60, 12, 33)] {
        let mut a = app_with(3, 1);
        a.apply_config(Config {
            gaps: false,
            ..no_sidebar()
        });
        assert_eq!(
            run(&mut a, &[left(down, x, y)]),
            [focus_action(id)],
            "({x}, {y})"
        );
        assert!(a.drag.is_none(), "({x}, {y})");
    }
}
