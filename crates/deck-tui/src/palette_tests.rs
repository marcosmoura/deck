//! The command palette: its rows and groups, the filter, running actions from it, its keys
//! and mouse, a short window, and its cells in both looks.

use std::time::Instant;

use deck_core::action::Action as Act;
use deck_core::config::{Config, DEFAULT_BINDINGS};
use deck_core::model::{PanelId, SessionView};
use deck_core::protocol::{ClientMsg, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

use super::{SUGGESTED_ACTIONS, listing};
use crate::app::{App, Out};
use crate::draw::draw;
use crate::input::{Action, Bindings};
use crate::mirror::tests::{frame, mockup};
use crate::modal::{Modal, PromptKind};
use crate::surface::Outer;

const LEFT: ct::MouseButton = ct::MouseButton::Left;
/// In the 120 by 40 window the palette is `medium`: 60 columns from column 30 and 28 rows,
/// too tall to start a quarter of the way down and look centred, so vertically centred, from
/// row 6 to row 33. Its header is row 7, its text runs from column 34 to column 85, and its
/// list shows 24 lines from row 9.
const SIZE: (u16, u16) = (120, 40);
const X: u16 = 30;
const TOP: u16 = 6;
const HEADER: u16 = 7;
const TEXT_X: u16 = 34;
const RIGHT: u16 = 86;
const LIST: u16 = 9;
/// `mock.py`'s `PANEL`, `SELECT` and `MUTED` for its terminal.
const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
const SELECT: Color = Color::Rgb(0x36, 0x37, 0x49);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);

fn app_with(config: &Config, size: (u16, u16), view: SessionView) -> App {
    let mut app = App::new(config, size, &[]);
    app.on_server(ServerMsg::SessionView(view));
    if let Some(terminal) = app.mirror.focused_id() {
        let mut f = frame(true, (40, 10), vec![]);
        f.terminal = terminal;
        app.on_server(ServerMsg::Frame(f));
    }
    app
}

fn app() -> App {
    app_with(&Config::default(), SIZE, mockup())
}

fn filled(mut a: App) -> App {
    a.outer = Outer::new(
        Some((0xcd, 0xd6, 0xf4)),
        Some((0x1e, 0x1e, 0x2e)),
        [None; 16],
    );
    assert!(a.filled());
    a
}

fn key(code: ct::KeyCode, mods: ct::KeyModifiers) -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(code, mods))
}

fn press(a: &mut App, code: ct::KeyCode) -> Vec<Out> {
    a.on_event(key(code, ct::KeyModifiers::NONE), Instant::now())
}

fn ch(a: &mut App, c: char) -> Vec<Out> {
    let mods = if c.is_uppercase() {
        ct::KeyModifiers::SHIFT
    } else {
        ct::KeyModifiers::NONE
    };
    a.on_event(key(ct::KeyCode::Char(c), mods), Instant::now())
}

fn typed(a: &mut App, text: &str) {
    for c in text.chars() {
        assert!(ch(a, c).is_empty());
    }
}

fn prefix(a: &mut App) -> Vec<Out> {
    a.on_event(
        key(ct::KeyCode::Char(' '), ct::KeyModifiers::ALT),
        Instant::now(),
    )
}

/// `prefix ?`.
fn open(a: &mut App) {
    prefix(a);
    assert!(ch(a, '?').is_empty());
    assert!(a.palette.is_some());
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

fn click(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    let mut outs = mouse(a, ct::MouseEventKind::Down(LEFT), column, row);
    outs.extend(mouse(a, ct::MouseEventKind::Up(LEFT), column, row));
    outs
}

fn act(a: Act) -> Out {
    Out::Send(ClientMsg::Action(a))
}

fn buffer(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn text(buf: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| buf[(x, y)].symbol()).collect()
}

fn outline(a: &App) -> Vec<String> {
    a.palette_listing().unwrap().items.outline()
}

fn selected(a: &App) -> usize {
    a.palette.as_ref().unwrap().cursor.selected
}

fn selected_action(a: &App) -> Action {
    a.palette_listing().unwrap().actions[selected(a)]
}

#[test]
fn the_rows_follow_the_table_in_their_groups_after_suggested_then_scroll_mode() {
    let b = Bindings::from_config(&Config::default());
    let p = b.prefix_label();
    let l = listing(&b, "");
    let lines = l.items.outline();
    assert_eq!(
        lines[..6],
        [
            "# Suggested".to_string(),
            format!("New session: terminal or agent | {p} s"),
            format!("Switch, create or kill sessions | {p} S"),
            format!("Resume an agent session | {p} u"),
            String::new(),
            "# Session".to_string(),
        ]
    );
    let headings: Vec<&str> = lines.iter().filter_map(|l| l.strip_prefix("# ")).collect();
    assert_eq!(
        headings,
        [
            "Suggested",
            "Session",
            "Panels",
            "Spaces",
            "Terminal",
            "Sidebar",
            "Scroll mode"
        ]
    );
    // Every action of the table is a row in its group, in the table's order: the four
    // focus and four resize actions one row each, the nine `panel_N` one fixed row.
    let mut want: Vec<Action> = SUGGESTED_ACTIONS.to_vec();
    for group in deck_core::config::HelpGroup::ALL {
        want.extend(
            b.commands()
                .iter()
                .filter(|c| c.group == group)
                .filter_map(|c| c.action),
        );
    }
    assert_eq!(l.actions, want);
    assert_eq!(l.actions.len(), 3 + DEFAULT_BINDINGS.len() - 9);
    for line in [
        format!("Focus the terminal on the left | {p} Left/h"),
        format!("Resize the focused terminal downward | {p} J"),
        format!("Show the commands | {p} ?"),
        format!("~ Focus panel N | {p} 1-9"),
        "~ Move the copy cursor | h j k l".to_string(),
        "~ Clear the selection, then leave | q Esc".to_string(),
    ] {
        assert!(lines.contains(&line), "{line:?} missing: {lines:#?}");
    }
    // `Focus panel N` sits among the panels; scroll mode's seven keys close the list.
    let panels = lines.iter().position(|l| l == "# Panels").unwrap();
    let focus = lines.iter().position(|l| l.starts_with("~ Focus")).unwrap();
    let spaces = lines.iter().position(|l| l == "# Spaces").unwrap();
    assert!(panels < focus && focus < spaces);
    let scroll = lines.iter().position(|l| l == "# Scroll mode").unwrap();
    assert_eq!(lines.len() - scroll - 1, 7);
    assert!(lines[scroll + 1..].iter().all(|l| l.starts_with("~ ")));
}

#[test]
fn an_override_shows_and_an_unbound_action_has_no_key_and_still_runs() {
    let config = Config::parse(
        "[keys]\nnew_panel = \"t\"\ndetach = []\npanel_1 = \"F1\"\nnew_terminal = \"T\"",
    )
    .unwrap()
    .config;
    let mut a = app_with(&config, SIZE, mockup());
    let p = a.bindings.prefix_label();
    open(&mut a);
    let lines = outline(&a);
    assert!(lines.contains(&format!("New panel | {p} t")), "{lines:#?}");
    assert!(lines.contains(&"Detach from the session | ".to_string()));
    assert!(lines.contains(&format!("~ Focus panel N | {p} F1 2 3 4 5 6 7 8 9")));
    // The unbound action runs from the palette as its key would.
    typed(&mut a, "detach");
    assert_eq!(selected_action(&a), Action::Detach);
    let outs = press(&mut a, ct::KeyCode::Enter);
    assert!(outs.contains(&Out::Send(ClientMsg::Detach)), "{outs:?}");
    assert!(a.palette.is_none());
}

#[test]
fn the_filter_matches_every_word_in_the_text_or_the_keys_and_hides_suggested() {
    let b = Bindings::from_config(&Config::default());
    let p = b.prefix_label();
    let lines = |query| listing(&b, query).items.outline();
    // One word.
    assert_eq!(
        lines("ren"),
        [
            "# Session".to_string(),
            "Rename the session | ".to_string(),
            String::new(),
            "# Panels".to_string(),
            format!("Rename the panel | {p} r"),
            String::new(),
            "# Spaces".to_string(),
            format!("Rename the space | {p} R"),
        ]
    );
    // Two words, in any order and case.
    assert_eq!(
        lines("PANEL close"),
        ["# Panels".to_string(), format!("Close the panel | {p} X")]
    );
    // A key.
    assert_eq!(
        lines("tab"),
        [
            "# Sidebar".to_string(),
            format!("Move focus into the sidebar | {p} Tab"),
        ]
    );
    assert_eq!(
        lines("1-9"),
        ["# Panels".to_string(), format!("~ Focus panel N | {p} 1-9")]
    );
    assert!(listing(&b, "1-9").actions.is_empty());
    // Scroll mode's keys filter too.
    assert_eq!(
        lines("copy"),
        [
            "# Scroll mode".to_string(),
            "~ Move the copy cursor | h j k l".to_string(),
            "~ Select, select lines, other end, copy | v V o y Enter".to_string(),
        ]
    );
    // No match.
    assert_eq!(lines("zzz"), ["(No commands)"]);
    // Blanks alone are no filter.
    assert_eq!(lines("  ")[0], "# Suggested");
}

#[test]
fn typing_filters_selects_the_first_match_and_no_commands_shows() {
    let mut a = filled(app());
    open(&mut a);
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected(&a), 1);
    typed(&mut a, "ren");
    assert_eq!(selected(&a), 0);
    let buf = buffer(&a);
    assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 3), "ren");
    assert_eq!(text(&buf, LIST, TEXT_X, TEXT_X + 7), "Session");
    assert_eq!(
        text(&buf, LIST + 1, TEXT_X, TEXT_X + 18),
        "Rename the session"
    );
    assert_eq!(buf[(TEXT_X, LIST + 1)].bg, SELECT);
    typed(&mut a, "zzz");
    let buf = buffer(&a);
    assert_eq!(text(&buf, LIST, TEXT_X, TEXT_X + 11), "No commands");
    assert_eq!(buf[(TEXT_X, LIST)].fg, MUTED);
    // Enter with nothing to run does nothing.
    assert!(press(&mut a, ct::KeyCode::Enter).is_empty());
    assert!(a.palette.is_some());
}

#[test]
fn enter_runs_an_action_that_opens_a_dialog() {
    let mut a = app();
    open(&mut a);
    typed(&mut a, "ren");
    assert!(press(&mut a, ct::KeyCode::Enter).is_empty());
    assert!(a.palette.is_none());
    let Some(Modal::Prompt(prompt)) = &a.modal else {
        panic!("{:?}", a.modal)
    };
    assert!(matches!(prompt.kind, PromptKind::RenameSession { .. }));
}

#[test]
fn enter_runs_an_action_that_acts_at_once() {
    let mut a = app();
    open(&mut a);
    typed(&mut a, "next panel");
    assert_eq!(selected_action(&a), Action::NextPanel);
    let outs = press(&mut a, ct::KeyCode::Enter);
    assert_eq!(outs, [act(Act::CyclePanel { delta: 1 })]);
    assert!(a.palette.is_none() && a.modal.is_none());
}

#[test]
fn an_action_that_needs_a_space_says_so_when_there_is_none() {
    let view = SessionView {
        projects: vec![],
        active_project: None,
        active_panel: None,
        ..mockup()
    };
    let mut a = app_with(&Config::default(), SIZE, view);
    open(&mut a);
    // The first row, `New session: terminal or agent`.
    assert_eq!(selected_action(&a), Action::NewMenu);
    assert!(press(&mut a, ct::KeyCode::Enter).is_empty());
    assert!(a.palette.is_none() && a.menu.is_none());
    assert_eq!(a.flash().unwrap().text, "no space");
}

#[test]
fn the_selection_skips_the_fixed_rows() {
    let mut a = app();
    open(&mut a);
    let actions = a.palette_listing().unwrap().actions;
    let prev = actions
        .iter()
        .position(|x| *x == Action::PrevPanel)
        .unwrap();
    for _ in 0..prev {
        press(&mut a, ct::KeyCode::Down);
    }
    assert_eq!(selected_action(&a), Action::PrevPanel);
    // `Focus panel N` comes next on screen; the selection goes over it.
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected_action(&a), Action::RenamePanel);
    // `End` goes to the last row that runs an action, above scroll mode's keys.
    press(&mut a, ct::KeyCode::End);
    assert_eq!(selected_action(&a), Action::Help);
    // Around the end to the top.
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected(&a), 0);
    // `j`, `k` and `?` type: they never move or close.
    typed(&mut a, "jk?");
    assert_eq!(a.palette.as_ref().unwrap().filter.text(), "jk?");
}

#[test]
fn a_click_runs_a_row_the_pointer_selects_and_a_press_outside_closes() {
    let mut a = app();
    open(&mut a);
    // Line 6 is the first row of `Session`, `Detach from the session`; line 15 is
    // `Focus panel N`.
    let row = |line: u16| LIST + line;
    assert!(mouse(&mut a, ct::MouseEventKind::Moved, 50, row(7)).is_empty());
    assert_eq!(selected_action(&a), Action::Sessions);
    assert!(click(&mut a, 50, row(15)).is_empty());
    assert!(a.palette.is_some());
    // The wheel scrolls the list.
    mouse(&mut a, ct::MouseEventKind::ScrollDown, 50, row(3));
    assert!(a.palette.as_ref().unwrap().cursor.offset > 0);
    mouse(&mut a, ct::MouseEventKind::ScrollUp, 50, row(3));
    assert_eq!(a.palette.as_ref().unwrap().cursor.offset, 0);
    // A press outside closes it and goes no further.
    assert!(click(&mut a, 2, 2).is_empty());
    assert!(a.palette.is_none());
    // A click on a row runs it.
    open(&mut a);
    let outs = click(&mut a, 50, row(6));
    assert!(outs.contains(&Out::Send(ClientMsg::Detach)), "{outs:?}");
    assert!(a.palette.is_none());
    // A click on `esc` closes.
    open(&mut a);
    assert!(click(&mut a, RIGHT - 2, HEADER).is_empty());
    assert!(a.palette.is_none());
}

#[test]
fn the_last_row_brings_the_scroll_mode_keys_into_view() {
    for keys in [
        vec![ct::KeyCode::End],
        vec![ct::KeyCode::PageDown, ct::KeyCode::PageDown],
        vec![ct::KeyCode::Up],
    ] {
        let mut a = app();
        open(&mut a);
        for key in &keys {
            press(&mut a, *key);
        }
        assert_eq!(selected_action(&a), Action::Help, "{keys:?}");
        // The list's last line, scroll mode's last key, is on the list's last row (36).
        let buf = buffer(&a);
        let last = text(&buf, LIST + 23, TEXT_X, TEXT_X + 31);
        assert_eq!(last, "Clear the selection, then leave", "{keys:?}");
        // The bordered look: the selected row is the reversed one.
        let selected = (LIST..LIST + 24)
            .find(|y| buf[(TEXT_X, *y)].modifier.contains(Modifier::REVERSED))
            .unwrap();
        assert_eq!(
            text(&buf, selected, TEXT_X, TEXT_X + 17),
            "Show the commands"
        );
        // Moving off the last row and back keeps the selection in view.
        press(&mut a, ct::KeyCode::Up);
        assert_eq!(selected_action(&a), Action::FocusSidebar);
    }
}

#[test]
fn the_prefix_is_not_matched_by_the_filter() {
    let b = Bindings::from_config(&Config::default());
    let lines = listing(&b, "pa").items.outline();
    let shown: Vec<&String> = lines
        .iter()
        .filter(|l| !l.is_empty() && !l.starts_with("# "))
        .collect();
    assert!(!shown.is_empty());
    // Every row has `pa` in its text: no row is there for the `Space` of its prefix.
    for line in &shown {
        let text = line.trim_start_matches("~ ").split(" | ").next().unwrap();
        assert!(text.to_lowercase().contains("pa"), "{line:?}");
    }
    assert!(!lines.iter().any(|l| l.starts_with("Detach")), "{lines:#?}");
    // The key without the prefix still matches.
    let p = b.prefix_label();
    for (query, line) in [
        ("=", format!("Reset the panel's terminal sizes | {p} =")),
        ("tab", format!("Move focus into the sidebar | {p} Tab")),
    ] {
        assert!(
            listing(&b, query).items.outline().contains(&line),
            "{query}"
        );
    }
}

#[test]
fn a_window_shorter_than_the_list_scrolls_it_to_the_selection() {
    let mut a = app_with(&Config::default(), (100, 24), mockup());
    open(&mut a);
    // 24 rows: 12 lines, the dialog centred from row 4 to row 19.
    let layout = a.palette_layout().unwrap();
    assert_eq!(layout.shown(), 12);
    assert_eq!(layout.frame.rect, Rect::new(20, 4, 60, 16));
    press(&mut a, ct::KeyCode::End);
    let buf = buffer(&a);
    let rows: Vec<String> = (7..19).map(|y| text(&buf, y, 24, 76)).collect();
    assert!(
        rows.iter().any(|r| r.starts_with("Show the commands")),
        "{rows:#?}"
    );
    // The list went to its end: scroll mode's last key shows under the last row.
    assert!(
        rows[11].starts_with("Clear the selection, then leave"),
        "{rows:#?}"
    );
    // `Home` scrolls back to where the list opens: `Suggested` on the first line.
    press(&mut a, ct::KeyCode::Home);
    assert_eq!(a.palette.as_ref().unwrap().cursor.offset, 0);
    let buf = buffer(&a);
    let rows: Vec<String> = (7..19).map(|y| text(&buf, y, 24, 76)).collect();
    assert!(rows[0].starts_with("Suggested"), "{rows:#?}");
    assert!(
        rows[1].starts_with("New session: terminal or agent"),
        "{rows:#?}"
    );
    // A window resize keeps the selection in view.
    press(&mut a, ct::KeyCode::End);
    a.on_event(ct::Event::Resize(100, 16), Instant::now());
    let listing = a.palette_listing().unwrap();
    let shown = a.palette_layout().unwrap().shown();
    assert!(
        a.palette
            .as_ref()
            .unwrap()
            .cursor
            .in_view(&listing.items, shown)
    );
}

#[test]
fn the_filled_look_draws_the_cells_of_the_reference() {
    let mut a = filled(app());
    open(&mut a);
    let p = a.bindings.prefix_label();
    let layout = a.palette_layout().unwrap();
    assert_eq!(layout.frame.rect, Rect::new(X, TOP, 60, 28));
    assert_eq!(layout.shown(), 24);
    let buf = buffer(&a);
    // The search field's placeholder and `esc`, muted; the cursor on the first cell.
    assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 15), "Search commands");
    assert!(buf[(TEXT_X, HEADER)].modifier.contains(Modifier::REVERSED));
    assert_eq!(buf[(TEXT_X + 1, HEADER)].fg, MUTED);
    assert_eq!(text(&buf, HEADER, RIGHT - 3, RIGHT), "esc");
    assert_eq!(buf[(RIGHT - 3, HEADER)].fg, MUTED);
    // The first heading, muted and bold.
    assert_eq!(text(&buf, LIST, TEXT_X, TEXT_X + 9), "Suggested");
    assert_eq!(buf[(TEXT_X, LIST)].fg, MUTED);
    assert!(buf[(TEXT_X, LIST)].modifier.contains(Modifier::BOLD));
    // The selected row: the `selected` shade across the dialog, the bar in its first cell,
    // the key right-aligned in muted.
    let key = format!("{p} s");
    let w = u16::try_from(key.chars().count()).unwrap();
    let y = LIST + 1;
    assert_eq!(
        text(&buf, y, TEXT_X, TEXT_X + 30),
        "New session: terminal or agent"
    );
    assert_eq!(text(&buf, y, RIGHT - w, RIGHT), key);
    assert_eq!(buf[(RIGHT - w, y)].fg, MUTED);
    assert_ne!(buf[(TEXT_X, y)].fg, MUTED);
    assert_eq!(buf[(X, y)].symbol(), "┃");
    for x in X..X + 60 {
        assert_eq!(buf[(x, y)].bg, SELECT, "{x}");
    }
    // The next row is on the panel.
    assert_eq!(buf[(TEXT_X, y + 1)].bg, PANEL);
    // `Focus panel N`, a fixed row: muted text and key.
    let fixed = LIST + 15;
    assert_eq!(text(&buf, fixed, TEXT_X, TEXT_X + 13), "Focus panel N");
    assert_eq!(buf[(TEXT_X, fixed)].fg, MUTED);
    assert_eq!(text(&buf, fixed, RIGHT - 3, RIGHT), "1-9");
    assert_eq!(buf[(RIGHT - 3, fixed)].fg, MUTED);
    // The backdrop darkens what is around it.
    assert_ne!(buf[(X - 1, y)].bg, PANEL);
}

#[test]
fn the_bordered_look_draws_the_same_rect_with_a_border_and_a_reversed_selection() {
    let mut a = app();
    assert!(!a.filled());
    open(&mut a);
    assert_eq!(
        a.palette_layout().unwrap().frame.rect,
        Rect::new(X, TOP, 60, 28)
    );
    let buf = buffer(&a);
    assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 15), "Search commands");
    let y = LIST + 1;
    assert_eq!(
        text(&buf, y, TEXT_X, TEXT_X + 30),
        "New session: terminal or agent"
    );
    assert!(buf[(TEXT_X, y)].modifier.contains(Modifier::REVERSED));
    assert!(!buf[(TEXT_X, y + 1)].modifier.contains(Modifier::REVERSED));
    // A border on the outer ring.
    assert_ne!(buf[(X, TOP)].symbol(), " ");
}

#[test]
fn a_paste_goes_into_the_filter() {
    let mut a = app();
    open(&mut a);
    a.on_event(ct::Event::Paste("rename panel".into()), Instant::now());
    assert_eq!(selected_action(&a), Action::RenamePanel);
    assert!(press(&mut a, ct::KeyCode::Enter).is_empty());
    assert!(matches!(
        &a.modal,
        Some(Modal::Prompt(p)) if p.kind == PromptKind::RenamePanel(PanelId(3))
    ));
}
