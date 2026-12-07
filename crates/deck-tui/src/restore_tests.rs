//! The Resume button and dialog: drawing, keys, mouse, project choice and late answers.

use std::path::PathBuf;
use std::time::Instant;

use deck_core::action::{Action as Act, ActionError, PanelLaunch};
use deck_core::agent_sessions::AgentSession;
use deck_core::agents::AgentKind;
use deck_core::config::Config;
use deck_core::model::{PanelId, ProjectId, SessionView};
use deck_core::protocol::{ClientMsg, Request, Response, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

use crate::app::{App, ERROR_FLASH_FOR, Out};
use crate::draw::{color, draw};
use crate::mirror::tests::{frame, mockup, panel, project};
use crate::restore::Load;
use crate::sidebar::Hover;
use crate::surface::Outer;

const LEFT: ct::MouseButton = ct::MouseButton::Left;
/// The window the dialog tests use: the dialog is 88 columns wide from column 6 and starts on
/// row 7. Its header is row 8, its text is in columns 10 to 89 and its list starts on row 10.
const SIZE: (u16, u16) = (100, 30);
const X: u16 = 6;
const TEXT_X: u16 = 10;
/// The column of a session's title: under its heading's name, after the icon.
const TITLE_X: u16 = 13;
const RIGHT: u16 = 90;
const HEADER: u16 = 8;
const LIST: u16 = 10;
/// With the lists of [`opened`]: the rows of the two Claude sessions, the OpenCode heading
/// and its session, the Antigravity heading and its session, and the band's actions.
const C1: u16 = 11;
const C2: u16 = 12;
const OPENCODE: u16 = 14;
const O1: u16 = 15;
const ANTIGRAVITY: u16 = 17;
const A1: u16 = 18;
const BAND: u16 = 21;
const NOW: u64 = 1_700_000_000;
/// `mock.py`'s `PANEL`, `ELEMENT`, `SELECT` and `MUTED` for its terminal.
const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
const ELEMENT: Color = Color::Rgb(0x2d, 0x2e, 0x3f);
const SELECT: Color = Color::Rgb(0x36, 0x37, 0x49);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);

fn two_projects() -> SessionView {
    let mut api = project(1, "api", false, vec![panel(3, "editor", 1)]);
    api.root = "/w/api".into();
    let mut web = project(2, "web", false, vec![panel(6, "site", 1)]);
    web.root = "/w/web".into();
    SessionView {
        projects: vec![api, web],
        active_project: Some(ProjectId(1)),
        active_panel: Some(PanelId(3)),
        ..mockup()
    }
}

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

/// An app in the bordered look: its terminal told no colours.
fn app() -> App {
    app_with(&config(), SIZE, two_projects())
}

/// Makes the look filled, on the terminal of `mock.py`.
fn fill(a: &mut App) {
    a.outer = Outer::new(
        Some((0xcd, 0xd6, 0xf4)),
        Some((0x1e, 0x1e, 0x2e)),
        [None; 16],
    );
    assert!(a.filled());
}

fn session(kind: AgentKind, id: &str, title: &str, cwd: &str, age: u64) -> AgentSession {
    AgentSession {
        kind,
        id: id.into(),
        title: title.into(),
        cwd: cwd.into(),
        updated: NOW - age,
    }
}

fn claude() -> Vec<AgentSession> {
    vec![
        session(
            AgentKind::Claude,
            "c1",
            "Fix the login redirect",
            "/home/me/Projects/budget",
            2 * 3600,
        ),
        session(
            AgentKind::Claude,
            "c2",
            "Add rate limit",
            "/w/web/api",
            5 * 86_400,
        ),
    ]
}

fn opencode() -> Vec<AgentSession> {
    vec![session(
        AgentKind::OpenCode,
        "o1",
        "Rework login form",
        "/home/me/Projects/web",
        3 * 86_400,
    )]
}

fn antigravity() -> Vec<AgentSession> {
    vec![session(
        AgentKind::Antigravity,
        "a1",
        "Import antigravity",
        "/home/me/Projects/deck",
        4 * 3600,
    )]
}

/// `count` sessions of an agent, `<prefix>0` the newest.
fn sessions(kind: AgentKind, prefix: &str, count: usize) -> Vec<AgentSession> {
    (0..count)
        .map(|i| {
            session(
                kind,
                &format!("{prefix}{i}"),
                &format!("Session {prefix}{i:02} of many"),
                "/work/proj",
                60 * (u64::try_from(i).unwrap() + 1),
            )
        })
        .collect()
}

fn answer(a: &mut App, kind: AgentKind, sessions: Vec<AgentSession>, error: Option<&str>) {
    a.on_server(ServerMsg::Response(Response::AgentSessions {
        kind,
        sessions,
        error: error.map(str::to_string),
    }));
}

/// Answers every agent with its sessions of the fixtures.
fn answer_all(a: &mut App) {
    answer(a, AgentKind::Claude, claude(), None);
    answer(a, AgentKind::OpenCode, opencode(), None);
    answer(a, AgentKind::Antigravity, antigravity(), None);
}

/// Opens the dialog by `prefix u` and answers every agent.
fn opened() -> App {
    let mut a = app();
    open(&mut a);
    answer_all(&mut a);
    a
}

fn open(a: &mut App) -> Vec<Out> {
    prefix(a);
    let outs = ch(a, 'u');
    if let Some(r) = a.restore.as_mut() {
        r.now = NOW;
    }
    outs
}

fn key(code: ct::KeyCode, mods: ct::KeyModifiers) -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(code, mods))
}

fn press(a: &mut App, code: ct::KeyCode) -> Vec<Out> {
    a.on_event(key(code, ct::KeyModifiers::NONE), Instant::now())
}

fn shift_tab(a: &mut App) {
    a.on_event(
        key(ct::KeyCode::Tab, ct::KeyModifiers::SHIFT),
        Instant::now(),
    );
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
        ch(a, c);
    }
}

fn ctrl(a: &mut App, c: char) -> Vec<Out> {
    a.on_event(
        key(ct::KeyCode::Char(c), ct::KeyModifiers::CONTROL),
        Instant::now(),
    )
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

fn click(a: &mut App, column: u16, row: u16) -> Vec<Out> {
    let mut outs = mouse(a, ct::MouseEventKind::Down(LEFT), column, row);
    outs.extend(mouse(a, ct::MouseEventKind::Up(LEFT), column, row));
    outs
}

fn wheel(a: &mut App, down: bool, column: u16, row: u16) {
    let kind = if down {
        ct::MouseEventKind::ScrollDown
    } else {
        ct::MouseEventKind::ScrollUp
    };
    assert!(mouse(a, kind, column, row).is_empty());
}

fn buffer(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn screen(a: &App) -> Vec<String> {
    let buf = buffer(a);
    (0..buf.area.height)
        .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
        .collect()
}

/// The screen's text, one string.
fn dialog(a: &App) -> String {
    screen(a).join("\n")
}

/// Columns `from..to` of row `y`.
fn text(buf: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| buf[(x, y)].symbol()).collect()
}

fn row_text(a: &App, y: u16, from: u16, to: u16) -> String {
    text(&buffer(a), y, from, to)
}

fn resume(kind: AgentKind, id: &str, cwd: &str, project: u64) -> Out {
    Out::Send(ClientMsg::Action(Act::NewPanelWith {
        project: ProjectId(project),
        launch: PanelLaunch::Resume {
            kind,
            session_id: id.into(),
            cwd: cwd.into(),
        },
    }))
}

fn selected(a: &App) -> Option<String> {
    a.restore.as_ref()?.selected_session().map(|s| s.id.clone())
}

fn offset(a: &App) -> usize {
    a.restore.as_ref().unwrap().cursor.offset
}

/// The dialog's rect, when it is drawn.
fn rect(a: &App) -> Option<Rect> {
    a.restore_shown().map(|(layout, _)| layout.frame.rect)
}

#[test]
fn opening_asks_each_agent_at_once_and_routes_answers_by_kind_never_by_the_queue() {
    let mut a = app();
    prefix(&mut a);
    let outs = ch(&mut a, 'u');
    let ask = |kind| {
        Out::Send(ClientMsg::Request(Request::ListAgentSessions {
            kind,
            limit: 500,
        }))
    };
    assert_eq!(
        outs,
        [
            ask(AgentKind::Claude),
            ask(AgentKind::OpenCode),
            ask(AgentKind::Antigravity)
        ]
    );
    assert!(a.requests.is_empty(), "the picker's queue is not used");
    // Answers in any order land in their own groups.
    answer(&mut a, AgentKind::Antigravity, antigravity(), None);
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    let restore = a.restore.as_ref().unwrap();
    assert_eq!(restore.loads[0], Load::Loading);
    assert!(matches!(restore.loads[1], Load::Ready(_)));
    assert!(matches!(restore.loads[2], Load::Ready(_)));
    assert!(a.requests.is_empty());
}

#[test]
fn the_dialog_is_one_list_grouped_by_agent_with_title_directory_and_age() {
    let mut a = opened();
    fill(&mut a);
    // Nine lines: the header's three rows, the list, a blank row and the band.
    assert_eq!(rect(&a), Some(Rect::new(X, 7, 88, 16)));
    let buf = buffer(&a);
    assert_eq!(
        text(&buf, HEADER, TEXT_X, TEXT_X + 22),
        "Search agent sessions "
    );
    assert_eq!(buf[(TEXT_X + 1, HEADER)].fg, MUTED);
    assert_eq!(text(&buf, HEADER, RIGHT - 3, RIGHT), "esc");
    // A heading: the agent's icon in its colour, its name in bold and its count, muted.
    assert_eq!(text(&buf, LIST, X, TEXT_X + 17), "    ✻  Claude Code 2 ");
    assert_eq!(buf[(TEXT_X, LIST)].fg, Color::Rgb(0xd9, 0x77, 0x57));
    assert_eq!(buf[(TITLE_X, LIST)].fg, MUTED);
    assert!(buf[(TITLE_X, LIST)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(TITLE_X + 12, LIST)].fg, MUTED);
    assert!(!buf[(TITLE_X + 12, LIST)].modifier.contains(Modifier::BOLD));
    // A session: its title under the heading's name, its directory and age at the right.
    assert_eq!(
        text(&buf, C1, X, TITLE_X + 23),
        "┃      Fix the login redirect "
    );
    // The directories in a column as wide as the longest shown, the ages right-aligned.
    assert_eq!(text(&buf, C1, RIGHT - 23, RIGHT), "~/Projects/budget    2h");
    assert_eq!(text(&buf, C2, X, TITLE_X + 15), "       Add rate limit ");
    assert_eq!(text(&buf, C2, RIGHT - 23, RIGHT), "/w/web/api           5d");
    assert_eq!(buf[(RIGHT - 1, C2)].fg, MUTED);
    assert_eq!(buf[(TITLE_X, C2)].fg, Color::Reset);
    // One blank row before the second and the third group.
    assert_eq!(text(&buf, C2 + 1, X, X + 88).trim(), "");
    assert_eq!(text(&buf, OPENCODE, TEXT_X, TEXT_X + 14), "◇  OpenCode 1 ");
    assert_eq!(buf[(TEXT_X, OPENCODE)].fg, MUTED);
    assert_eq!(text(&buf, O1, TITLE_X, TITLE_X + 18), "Rework login form ");
    assert_eq!(text(&buf, O1, RIGHT - 23, RIGHT), "~/Projects/web       3d");
    assert_eq!(text(&buf, O1 + 1, X, X + 88).trim(), "");
    assert_eq!(
        text(&buf, ANTIGRAVITY, TEXT_X, TEXT_X + 17),
        "✦  Antigravity 1 "
    );
    assert_eq!(text(&buf, A1, TITLE_X, TITLE_X + 19), "Import antigravity ");
    assert_eq!(text(&buf, A1, RIGHT - 23, RIGHT), "~/Projects/deck      4h");
    // The first session of the first group that has one starts selected: the lighter row
    // across the dialog, with the bar.
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    for x in X..X + 88 {
        assert_eq!(buf[(x, C1)].bg, SELECT, "column {x}");
        assert_eq!(buf[(x, C2)].bg, PANEL, "column {x}");
        assert_eq!(buf[(x, BAND)].bg, ELEMENT, "column {x}");
    }
    assert_eq!(buf[(X, C1)].fg, a.surface().accent());
    // The band: `resume` at the left, `next agent` at the right.
    assert_eq!(text(&buf, BAND, TEXT_X, TEXT_X + 13), "resume enter ");
    assert_eq!(text(&buf, BAND, RIGHT - 15, RIGHT), " next agent tab");
    // The screen behind is darkened.
    assert_eq!(buf[(99, 29)].bg, Color::Rgb(0x0c, 0x0c, 0x13));
    let all = dialog(&a);
    assert!(!all.contains("Codex") && !all.contains(" ago"), "{all}");
}

#[test]
fn a_group_shows_loading_its_error_or_no_sessions_on_its_own() {
    let mut a = app();
    open(&mut a);
    answer(&mut a, AgentKind::OpenCode, vec![], Some("opencode: boom"));
    // Two lines a group: its heading, with no count yet, and its state.
    let buf = buffer(&a);
    let (muted, warning) = (color(a.theme.muted), color(a.theme.warning));
    assert_eq!(text(&buf, LIST, TEXT_X, TEXT_X + 16), "✻  Claude Code  ");
    assert_eq!(text(&buf, LIST + 1, TEXT_X, TITLE_X + 9), "   loading… ");
    assert_eq!(buf[(TITLE_X, LIST + 1)].fg, muted);
    assert_eq!(text(&buf, LIST + 3, TEXT_X, TEXT_X + 13), "◇  OpenCode  ");
    assert_eq!(
        text(&buf, LIST + 4, TEXT_X, TITLE_X + 15),
        "   opencode: boom "
    );
    assert_eq!(buf[(TITLE_X, LIST + 4)].fg, warning);
    assert_eq!(text(&buf, LIST + 7, TITLE_X, TITLE_X + 9), "loading… ");
    // Nothing is selected: no row has the band.
    assert_eq!(selected(&a), None);
    let band = (LIST..LIST + 8).any(|y| buf[(TITLE_X, y)].modifier.contains(Modifier::REVERSED));
    assert!(!band);
    answer(&mut a, AgentKind::Claude, vec![], None);
    answer(&mut a, AgentKind::Antigravity, vec![], None);
    let buf = buffer(&a);
    assert_eq!(text(&buf, LIST, TEXT_X, TEXT_X + 17), "✻  Claude Code 0 ");
    assert_eq!(text(&buf, LIST + 1, TITLE_X, TITLE_X + 12), "no sessions ");
    assert_eq!(buf[(TITLE_X, LIST + 1)].fg, muted);
    assert_eq!(
        text(&buf, LIST + 4, TITLE_X, TITLE_X + 14),
        "opencode: boom"
    );
    assert_eq!(
        text(&buf, LIST + 6, TEXT_X, TEXT_X + 17),
        "✦  Antigravity 0 "
    );
    assert_eq!(text(&buf, LIST + 7, TITLE_X, TITLE_X + 12), "no sessions ");
    assert!(!dialog(&a).contains("loading…"));
    // An error that came with sessions shows the sessions.
    answer(&mut a, AgentKind::OpenCode, opencode(), Some("partial"));
    assert!(dialog(&a).contains("Rework login form"));
    assert!(!dialog(&a).contains("partial"));
}

#[test]
fn a_long_error_wraps_to_three_lines_at_most() {
    let mut a = app();
    open(&mut a);
    let long = "could not run opencode ".repeat(30);
    answer(&mut a, AgentKind::OpenCode, vec![], Some(&long));
    let rows = screen(&a);
    let lines: Vec<&String> = rows
        .iter()
        .filter(|r| r.contains("could not run opencode"))
        .collect();
    assert_eq!(lines.len(), 3, "{rows:#?}");
    let last: String = lines[2].chars().take(usize::from(RIGHT)).collect();
    assert!(last.trim_end().ends_with('…'), "{last}");
    // Every line is inside the text's columns, under the heading's name.
    for line in lines {
        let cells: Vec<char> = line.chars().collect();
        assert_eq!(cells[usize::from(TITLE_X) - 1], ' ');
        assert!(
            cells[usize::from(RIGHT)..usize::from(X) + 87]
                .iter()
                .all(|c| *c == ' ')
        );
    }
}

#[test]
fn a_slow_group_never_blocks_the_others() {
    let mut a = app();
    open(&mut a);
    answer(&mut a, AgentKind::Claude, claude(), None);
    assert!(dialog(&a).contains("loading…"));
    // Keys work while it loads, and its late answer joins in.
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected(&a).as_deref(), Some("c2"));
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    assert!(dialog(&a).contains("Rework login form"));
    assert_eq!(selected(&a).as_deref(), Some("c2"));
}

#[test]
fn the_selection_starts_on_the_first_session_and_a_late_answer_keeps_it_on_its_session() {
    let mut a = app();
    open(&mut a);
    assert_eq!(selected(&a), None);
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    // Until the user moves it, it follows the first group that has a session.
    answer(&mut a, AgentKind::Claude, claude(), None);
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    // Once moved it stays on its session, whatever comes.
    press(&mut a, ct::KeyCode::End);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    answer(&mut a, AgentKind::Antigravity, antigravity(), None);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    // A group that fills above the selection pushes it down the list, not off its session.
    let mut a = app();
    open(&mut a);
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    moved(&mut a, 40, LIST + 4);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    answer(&mut a, AgentKind::Claude, claude(), None);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    assert_eq!(a.restore.as_ref().unwrap().place(), Some((1, 0)));
}

#[test]
fn typing_filters_all_groups_and_escape_clears_before_it_closes() {
    let mut a = opened();
    typed(&mut a, "login");
    let buf = buffer(&a);
    // The query is in the search field, with the cursor after it.
    assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 7), "login  ");
    assert!(
        buf[(TEXT_X + 5, HEADER)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    // The counts are those of the rows the filter lets through.
    let all = dialog(&a);
    assert!(
        all.contains("Claude Code 1") && all.contains("OpenCode 1"),
        "{all}"
    );
    assert!(all.contains("Antigravity 0"), "{all}");
    assert!(!all.contains("Add rate limit"), "{all}");
    // A group the filter empties says so; the list is shorter by the rows that went.
    assert_eq!(rect(&a).unwrap().height, 15);
    assert_eq!(text(&buf, LIST + 7, TITLE_X, TITLE_X + 12), "no sessions ");
    // The filter applies to the third group too.
    ctrl(&mut a, 'u');
    typed(&mut a, "antigravity");
    let restore = a.restore.as_ref().unwrap();
    assert_eq!(
        [
            restore.visible(0).len(),
            restore.visible(1).len(),
            restore.visible(2).len()
        ],
        [0, 0, 1]
    );
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // The filter matches the directory too, every word separately.
    ctrl(&mut a, 'u');
    typed(&mut a, "budget fix");
    assert_eq!(a.restore.as_ref().unwrap().visible(0).len(), 1);
    press(&mut a, ct::KeyCode::Backspace);
    assert_eq!(a.restore.as_ref().unwrap().filter.text(), "budget fi");
    press(&mut a, ct::KeyCode::Esc);
    let restore = a.restore.as_ref().unwrap();
    assert_eq!(restore.filter.text(), "");
    assert_eq!(restore.visible(0).len(), 2);
    assert!(dialog(&a).contains("Search agent sessions"));
    press(&mut a, ct::KeyCode::Esc);
    assert!(a.restore.is_none());
}

#[test]
fn the_selection_moves_to_the_nearest_row_when_the_filter_changes() {
    let mut a = opened();
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected(&a).as_deref(), Some("c2"));
    // Only the first session matches: the selection falls back onto it.
    typed(&mut a, "login");
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    // Its group empties: the selection goes to the nearest group with rows.
    ctrl(&mut a, 'u');
    typed(&mut a, "rework");
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    assert_eq!(a.restore.as_ref().unwrap().place(), Some((1, 0)));
    // A selection the user never moved is the first session of what the filter leaves.
    let mut a = opened();
    typed(&mut a, "import");
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    ctrl(&mut a, 'u');
    assert_eq!(selected(&a).as_deref(), Some("c1"));
}

#[test]
fn tab_and_shift_tab_go_to_the_first_session_of_the_next_group_that_has_one() {
    let mut a = app();
    open(&mut a);
    // No group has a session yet: there is nowhere to go.
    press(&mut a, ct::KeyCode::Tab);
    assert_eq!(selected(&a), None);
    answer(&mut a, AgentKind::Claude, vec![], None);
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    // One group has one: it keeps the selection.
    press(&mut a, ct::KeyCode::Tab);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    shift_tab(&mut a);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    // The empty Claude group is stepped over, in both directions and around the ends.
    answer(&mut a, AgentKind::Antigravity, antigravity(), None);
    press(&mut a, ct::KeyCode::Tab);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    press(&mut a, ct::KeyCode::Tab);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    shift_tab(&mut a);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    shift_tab(&mut a);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    // From inside a group, the next group's first session.
    let mut a = opened();
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected(&a).as_deref(), Some("c2"));
    press(&mut a, ct::KeyCode::Tab);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    shift_tab(&mut a);
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    shift_tab(&mut a);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
}

#[test]
fn the_arrows_move_over_every_group_and_left_and_right_edit_the_query() {
    let mut a = opened();
    // Down goes through the groups and around the end; headings are stepped over.
    for want in ["c2", "o1", "a1", "c1"] {
        press(&mut a, ct::KeyCode::Down);
        assert_eq!(selected(&a).as_deref(), Some(want));
    }
    press(&mut a, ct::KeyCode::Up);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    ctrl(&mut a, 'p');
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    ctrl(&mut a, 'n');
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // The ends, and a page (the nine lines of the list), which stops at them.
    press(&mut a, ct::KeyCode::Home);
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    press(&mut a, ct::KeyCode::End);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    press(&mut a, ct::KeyCode::PageUp);
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    press(&mut a, ct::KeyCode::PageDown);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // `Left` and `Right` no longer move between agents: they move in the search field.
    press(&mut a, ct::KeyCode::Left);
    press(&mut a, ct::KeyCode::Right);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    typed(&mut a, "in");
    press(&mut a, ct::KeyCode::Left);
    typed(&mut a, "x");
    assert_eq!(a.restore.as_ref().unwrap().filter.text(), "ixn");
    press(&mut a, ct::KeyCode::Right);
    press(&mut a, ct::KeyCode::Backspace);
    press(&mut a, ct::KeyCode::Backspace);
    assert_eq!(a.restore.as_ref().unwrap().filter.text(), "i");
}

#[test]
fn the_prefix_is_ordinary_text_and_keys_never_reach_the_terminal() {
    let mut a = opened();
    assert!(
        a.on_event(
            key(ct::KeyCode::Char(' '), ct::KeyModifiers::ALT),
            Instant::now()
        )
        .is_empty()
    );
    assert!(!a.armed);
    assert!(ch(&mut a, 'x').is_empty());
    assert!(ch(&mut a, 'u').is_empty());
    assert_eq!(a.restore.as_ref().unwrap().filter.text(), "xu");
    a.on_event(ct::Event::Paste("a\nb".into()), Instant::now());
    assert_eq!(a.restore.as_ref().unwrap().filter.text(), "xuab");
}

#[test]
fn enter_on_an_opencode_session_resumes_it_in_the_active_project() {
    let mut a = opened();
    press(&mut a, ct::KeyCode::Tab);
    let outs = press(&mut a, ct::KeyCode::Enter);
    // The session is outside every project: the active one (1) gets it.
    assert_eq!(
        outs,
        [resume(
            AgentKind::OpenCode,
            "o1",
            "/home/me/Projects/web",
            1
        )]
    );
    assert!(a.restore.is_none());
    assert!(a.requests.is_empty());
}

#[test]
fn a_session_inside_another_projects_root_opens_there() {
    let mut a = opened();
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected(&a).as_deref(), Some("c2"));
    let outs = press(&mut a, ct::KeyCode::Enter);
    assert_eq!(outs, [resume(AgentKind::Claude, "c2", "/w/web/api", 2)]);
}

#[test]
fn a_folded_project_unfolds_for_the_new_panel() {
    let mut view = two_projects();
    view.projects[1].collapsed = true;
    let mut a = app_with(&config(), SIZE, view);
    open(&mut a);
    answer(&mut a, AgentKind::Claude, claude(), None);
    press(&mut a, ct::KeyCode::Down);
    let outs = press(&mut a, ct::KeyCode::Enter);
    assert_eq!(outs.len(), 2);
    assert_eq!(
        outs[1],
        Out::Send(ClientMsg::Action(Act::SetProjectCollapsed {
            project: ProjectId(2),
            collapsed: false
        }))
    );
}

#[test]
fn enter_with_nothing_selected_does_nothing_and_a_refusal_is_an_error_flash() {
    let mut a = app();
    open(&mut a);
    assert!(press(&mut a, ct::KeyCode::Enter).is_empty());
    assert!(a.restore.is_some());
    answer(&mut a, AgentKind::Claude, claude(), None);
    press(&mut a, ct::KeyCode::Enter);
    a.on_server(ServerMsg::ActionResult(Err(ActionError::ProgramNotFound {
        program: "claude".into(),
        kind: AgentKind::Claude,
        key: "resume".into(),
    })));
    assert!(a.flash_error());
    let flash = a.flash().unwrap();
    let (text, until) = (&flash.text, flash.until.unwrap());
    assert!(text.contains("not found"), "{text}");
    assert!(until <= Instant::now() + ERROR_FLASH_FOR);
}

#[test]
fn a_successful_launch_ends_the_sidebar_focus() {
    let mut a = opened();
    a.sidebar_focus = true;
    press(&mut a, ct::KeyCode::Enter);
    assert!(a.sidebar_focus);
    a.on_server(ServerMsg::ActionResult(Ok(())));
    assert!(!a.sidebar_focus);
}

#[test]
fn closing_drops_late_answers_and_changes_nothing() {
    let mut a = app();
    open(&mut a);
    answer(&mut a, AgentKind::Claude, claude(), None);
    press(&mut a, ct::KeyCode::Esc);
    assert!(a.restore.is_none());
    let before = a.flash().cloned();
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    answer(&mut a, AgentKind::OpenCode, vec![], Some("late"));
    answer(&mut a, AgentKind::Antigravity, antigravity(), None);
    answer(&mut a, AgentKind::Antigravity, vec![], Some("late"));
    assert!(a.restore.is_none());
    assert_eq!(a.flash().cloned(), before);
    assert!(a.requests.is_empty());
    // Reopening starts from scratch: nothing of the old answers is there.
    open(&mut a);
    assert_eq!(a.restore.as_ref().unwrap().loads[0], Load::Loading);
}

#[test]
fn fifty_sessions_show_the_newest_ten_and_a_note_and_the_filter_finds_the_rest() {
    let mut a = app();
    open(&mut a);
    answer(
        &mut a,
        AgentKind::Claude,
        sessions(AgentKind::Claude, "c", 50),
        None,
    );
    // 18 lines: the heading, ten sessions and the note, then the two groups still loading;
    // vertically centred, from row 5.
    assert_eq!(rect(&a), Some(Rect::new(X, 5, 88, 21)));
    let first_page = dialog(&a);
    // The heading counts every session; the list shows the newest ten.
    assert!(first_page.contains("Claude Code 50"), "{first_page}");
    assert!(first_page.contains("Session c09 of many"), "{first_page}");
    assert!(!first_page.contains("Session c10"), "{first_page}");
    assert_eq!(
        row_text(&a, LIST + 9, TITLE_X, TITLE_X + 23),
        "40 more, type to search"
    );
    assert_eq!(buffer(&a)[(TITLE_X, LIST + 9)].fg, Color::DarkGray);
    // The note is not a row: the last session is the last one the keys reach.
    press(&mut a, ct::KeyCode::End);
    assert_eq!(selected(&a).as_deref(), Some("c9"));
    // The filter searches all fifty: an older one comes up, and the note goes.
    typed(&mut a, "c42");
    assert_eq!(selected(&a).as_deref(), Some("c42"));
    let found = dialog(&a);
    assert!(found.contains("Session c42 of many"), "{found}");
    assert!(found.contains("Claude Code 1"), "{found}");
    assert!(!found.contains("more, type to search"), "{found}");
    // Cleared, the filter lets all fifty through again: ten rows and the note.
    for _ in 0..3 {
        press(&mut a, ct::KeyCode::Backspace);
    }
    let all = dialog(&a);
    assert!(all.contains("Claude Code 50"), "{all}");
    assert!(all.contains("40 more, type to search"), "{all}");
}

#[test]
fn the_directories_start_in_one_column_and_the_ages_end_in_one() {
    let mut a = app();
    open(&mut a);
    let mut claude = claude();
    claude.push(session(AgentKind::Claude, "c3", "Just now", "/tmp", 0));
    answer(&mut a, AgentKind::Claude, claude, None);
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    answer(&mut a, AgentKind::Antigravity, antigravity(), None);
    let buf = buffer(&a);
    // The longest directory shown is `~/Projects/budget`, 17 columns: the directory column
    // starts 23 columns before the text's right edge (17, two spaces and the age's 4).
    let rows = [
        (C1, "~/Projects/budget", "2h"),
        (C2, "/w/web/api", "5d"),
        (C2 + 1, "/tmp", "now"),
        (O1 + 1, "~/Projects/web", "3d"),
        (A1 + 1, "~/Projects/deck", "4h"),
    ];
    for (y, dir, age) in rows {
        assert_eq!(
            text(&buf, y, RIGHT - 23, RIGHT),
            format!("{dir:<17}  {age:>4}"),
            "row {y}"
        );
    }
}

#[test]
fn a_groups_first_session_never_comes_to_the_top_without_its_heading() {
    let mut a = app();
    open(&mut a);
    answer_many(&mut a, 20);
    // The list is taller than the window: the dialog is centred, its list under its header.
    let list = rect(&a).unwrap().y + 3;
    // From the last session up to OpenCode's first one, which is on line 14 under its
    // heading on line 13.
    press(&mut a, ct::KeyCode::End);
    assert_eq!(selected(&a).as_deref(), Some("a9"));
    for _ in 0..18 {
        press(&mut a, ct::KeyCode::Up);
    }
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    assert_eq!(
        row_text(&a, list, TITLE_X, TITLE_X + 19),
        "Session o01 of many"
    );
    press(&mut a, ct::KeyCode::Up);
    assert_eq!(selected(&a).as_deref(), Some("o0"));
    // The heading comes with it, and the blank line above it: one line lower, the
    // bottom line would be the Antigravity heading without its first session.
    assert_eq!(offset(&a), 12);
    assert_eq!(
        row_text(&a, list + 1, TEXT_X, TEXT_X + 14),
        "◇  OpenCode 20"
    );
    let buf = buffer(&a);
    assert!(
        buf[(TITLE_X, list + 2)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    assert_eq!(
        text(&buf, list + 2, TITLE_X, TITLE_X + 19),
        "Session o00 of many"
    );
}

/// `count` sessions for each agent: 38 lines, each group its heading, ten sessions and the
/// note, with a blank line between two groups.
fn answer_many(a: &mut App, count: usize) {
    for (kind, prefix) in [
        (AgentKind::Claude, "c"),
        (AgentKind::OpenCode, "o"),
        (AgentKind::Antigravity, "a"),
    ] {
        answer(a, kind, sessions(kind, prefix, count), None);
    }
}

#[test]
fn the_pointer_selects_a_click_resumes_and_a_heading_selects_its_first_session() {
    let mut a = opened();
    moved(&mut a, 40, C2);
    assert_eq!(selected(&a).as_deref(), Some("c2"));
    // Anywhere on the row: its first and last columns too.
    moved(&mut a, X, O1);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    moved(&mut a, X + 87, A1);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // A heading and a blank row select nothing.
    moved(&mut a, 40, OPENCODE);
    moved(&mut a, 40, C2 + 1);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // A click on a heading selects the first session of its group and resumes nothing.
    assert!(click(&mut a, 40, LIST).is_empty());
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    assert!(click(&mut a, TEXT_X, OPENCODE).is_empty());
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    assert!(a.restore.is_some());
    // A click on a session resumes it at once.
    let outs = click(&mut a, 40, A1);
    assert_eq!(
        outs,
        [resume(
            AgentKind::Antigravity,
            "a1",
            "/home/me/Projects/deck",
            1
        )]
    );
    assert!(a.restore.is_none());
    assert!(!a.swallow_release, "the release went nowhere");
}

#[test]
fn a_click_on_esc_or_outside_closes_and_a_click_off_a_row_does_nothing() {
    let mut a = opened();
    // The header, a blank row, the row under the list and the band's blank rows.
    for (x, y) in [
        (20, HEADER),
        (20, C2 + 1),
        (20, A1 + 1),
        (20, BAND - 1),
        (50, BAND),
    ] {
        assert!(click(&mut a, x, y).is_empty());
        assert!(a.restore.is_some(), "{x},{y}");
    }
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    // A heading of a group with no session selects nothing.
    typed(&mut a, "login");
    click(&mut a, 40, LIST + 6);
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    assert!(click(&mut a, RIGHT - 2, HEADER).is_empty());
    assert!(a.restore.is_none());

    let mut a = opened();
    assert!(click(&mut a, 1, 1).is_empty());
    assert!(a.restore.is_none());
    // The release of a click that closed the dialog goes nowhere.
    assert!(!a.swallow_release);
    // Any button outside closes; another button inside does nothing.
    let mut a = opened();
    let right = ct::MouseEventKind::Down(ct::MouseButton::Right);
    mouse(&mut a, right, 40, C2);
    assert!(a.restore.is_some());
    mouse(&mut a, right, X - 1, C2);
    assert!(a.restore.is_none());
}

#[test]
fn a_click_on_an_action_of_the_band_does_what_its_key_does() {
    let mut a = opened();
    // `next agent tab`, at the right.
    assert!(click(&mut a, RIGHT - 1, BAND).is_empty());
    assert_eq!(selected(&a).as_deref(), Some("o1"));
    click(&mut a, RIGHT - 14, BAND);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // The pointer on an action lights it and selects nothing.
    moved(&mut a, TEXT_X, BAND);
    let hover = color(a.theme.hover);
    assert_eq!(buffer(&a)[(TEXT_X, BAND)].bg, hover);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // `resume enter`, at the left.
    let outs = click(&mut a, TEXT_X, BAND);
    assert_eq!(
        outs,
        [resume(
            AgentKind::Antigravity,
            "a1",
            "/home/me/Projects/deck",
            1
        )]
    );
}

#[test]
fn the_wheel_scrolls_the_list_three_lines_and_never_reaches_what_is_under() {
    let mut a = app();
    open(&mut a);
    answer_many(&mut a, 30);
    // The list is taller than the window: the dialog is centred, its list under its header.
    let frame = rect(&a).unwrap();
    let list = frame.y + 3;
    // 38 lines, 14 shown: the list scrolls as far as line 24.
    wheel(&mut a, true, 40, C2);
    assert_eq!(offset(&a), 3);
    assert_eq!(
        row_text(&a, list, TITLE_X, TITLE_X + 19),
        "Session c02 of many"
    );
    wheel(&mut a, true, X, list);
    assert_eq!(offset(&a), 6);
    // The selection did not move with the wheel, though it is out of sight.
    assert_eq!(selected(&a).as_deref(), Some("c0"));
    wheel(&mut a, false, 40, C2);
    assert_eq!(offset(&a), 3);
    for _ in 0..20 {
        wheel(&mut a, true, 40, C2);
    }
    assert_eq!(offset(&a), 24);
    assert!(dialog(&a).contains("✦  Antigravity"));
    assert!(dialog(&a).contains("20 more, type to search"));
    // Over the header, the band and the screen behind the wheel does nothing.
    let band = frame.y + frame.height - 2;
    for (x, y) in [(40, frame.y + 1), (40, band), (2, 2), (97, 12)] {
        wheel(&mut a, false, x, y);
        assert_eq!(offset(&a), 24, "{x},{y}");
    }
    // A key brings the selection back in sight.
    press(&mut a, ct::KeyCode::Down);
    assert_eq!(selected(&a).as_deref(), Some("c1"));
    assert_eq!(offset(&a), 2);
}

#[test]
fn an_answer_keeps_the_selection_in_sight_and_does_not_snap_a_wheel_scrolled_list_back() {
    let many = |a: &mut App| {
        answer(
            a,
            AgentKind::OpenCode,
            sessions(AgentKind::OpenCode, "o", 30),
            None,
        );
        answer(
            a,
            AgentKind::Antigravity,
            sessions(AgentKind::Antigravity, "a", 30),
            None,
        );
    };
    // Scrolled away from the selection by the wheel: the answer leaves the view alone.
    let mut a = app();
    open(&mut a);
    many(&mut a);
    for _ in 0..3 {
        wheel(&mut a, true, 40, C2);
    }
    assert_eq!(offset(&a), 8);
    answer(&mut a, AgentKind::Claude, claude(), None);
    assert_eq!(offset(&a), 8);
    // The selection in sight: the lines an answer adds above it scroll the list with it.
    let mut a = app();
    open(&mut a);
    many(&mut a);
    press(&mut a, ct::KeyCode::End);
    assert_eq!((selected(&a).as_deref(), offset(&a)), (Some("a9"), 13));
    answer(&mut a, AgentKind::Claude, claude(), None);
    assert_eq!((selected(&a).as_deref(), offset(&a)), (Some("a9"), 14));
    assert!(dialog(&a).contains("Session a09 of many"));
    // A list that gets shorter never stays scrolled past its end.
    answer(&mut a, AgentKind::Antigravity, antigravity(), None);
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    assert_eq!(offset(&a), 0);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
}

#[test]
fn a_window_sixty_columns_wide_cuts_the_directory_from_the_left_and_the_title_before_it() {
    let mut a = app_with(&config(), (60, 30), two_projects());
    open(&mut a);
    let long = session(
        AgentKind::Claude,
        "c9",
        "Fix the login redirect",
        "/home/me/Projects/a-very-long-directory-name/sub",
        2 * 3600,
    );
    answer(&mut a, AgentKind::Claude, vec![long], None);
    answer(&mut a, AgentKind::OpenCode, opencode(), None);
    // The window minus 2: 58 columns from column 1, the text in columns 5 to 54.
    assert_eq!(rect(&a).map(|r| (r.x, r.width)), Some((1, 58)));
    let buf = buffer(&a);
    assert_eq!(
        text(&buf, 8, 5, 55),
        format!("{:<47}esc", "Search agent sessions")
    );
    // The detail is at most half of the text's 50 columns; the title ends two before it.
    assert_eq!(text(&buf, 11, 30, 55), "…directory-name/sub    2h");
    assert_eq!(text(&buf, 11, 8, 30), "Fix the login redir…  ");
    assert_eq!(
        text(&buf, 14, 8, 55),
        format!("{:<22}{:<20}   3d", "Rework login form", "~/Projects/web")
    );
    // The band's actions both fit.
    let band = rect(&a).unwrap().bottom() - 2;
    assert_eq!(
        text(&buf, band, 5, 55),
        format!("{:<36}next agent tab", "resume enter")
    );
    // The same cells take the mouse.
    moved(&mut a, 40, 14);
    assert_eq!(selected(&a).as_deref(), Some("o1"));
}

#[test]
fn a_window_ten_rows_tall_shows_three_lines_and_scrolls_them() {
    let mut a = app_with(&config(), (100, 10), two_projects());
    open(&mut a);
    answer_all(&mut a);
    // No three lines fit under row 2: the dialog takes the window's ten rows.
    assert_eq!(rect(&a), Some(Rect::new(X, 0, 88, 10)));
    let rows = screen(&a);
    assert!(rows[1].contains("Search agent sessions") && rows[1].contains("esc"));
    assert!(rows[3].contains("✻  Claude Code 2"), "{rows:#?}");
    assert!(rows[4].contains("Fix the login redirect"), "{rows:#?}");
    assert!(rows[5].contains("Add rate limit"), "{rows:#?}");
    assert!(rows[8].contains("resume enter") && rows[8].contains("next agent tab"));
    press(&mut a, ct::KeyCode::Down);
    press(&mut a, ct::KeyCode::Down);
    let rows = screen(&a);
    assert!(rows[4].contains("◇  OpenCode 1"), "{rows:#?}");
    assert!(rows[5].contains("Rework login form"), "{rows:#?}");
    // The first session of a group brings its heading: `Tab` shows both.
    press(&mut a, ct::KeyCode::Tab);
    let rows = screen(&a);
    assert!(rows[4].contains("✦  Antigravity 1"), "{rows:#?}");
    assert!(rows[5].contains("Import antigravity"), "{rows:#?}");
    let outs = click(&mut a, 40, 5);
    assert_eq!(
        outs,
        [resume(
            AgentKind::Antigravity,
            "a1",
            "/home/me/Projects/deck",
            1
        )]
    );
}

/// Every cell outside the dialog's rectangle is the same as in a frame without the dialog
/// (the bordered look has no backdrop), all of them when the dialog is not drawn.
fn nothing_outside(a: &mut App) {
    let inside = rect(a);
    assert!(inside.is_none_or(|r| r.bottom() <= a.size.1 && r.right() <= a.size.0));
    let with = buffer(a);
    let restore = a.restore.take();
    let without = buffer(a);
    a.restore = restore;
    for y in 0..with.area.height {
        for x in 0..with.area.width {
            if !inside.is_some_and(|r| r.contains((x, y).into())) {
                assert_eq!(with[(x, y)], without[(x, y)], "cell {x},{y} changed");
            }
        }
    }
}

#[test]
fn a_short_window_draws_without_panicking_or_leaving_the_dialog() {
    for size in [
        (60, 5),
        (60, 6),
        (60, 7),
        (60, 9),
        (20, 5),
        (20, 6),
        (20, 8),
    ] {
        let mut a = app_with(&config(), size, two_projects());
        open(&mut a);
        // Claude loading, OpenCode failed.
        answer(
            &mut a,
            AgentKind::OpenCode,
            vec![],
            Some("could not run opencode api session.list"),
        );
        nothing_outside(&mut a);
        // Loaded rows too, and every selection.
        answer(&mut a, AgentKind::Claude, claude(), None);
        answer(&mut a, AgentKind::Antigravity, antigravity(), None);
        for _ in 0..4 {
            press(&mut a, ct::KeyCode::Down);
            nothing_outside(&mut a);
        }
        // Under 7 rows nothing of the dialog is drawn.
        assert_eq!(rect(&a).is_some(), size.1 >= 7, "{size:?}");
        // The pointer anywhere does not panic either.
        for y in 0..size.1 {
            for x in 0..size.0 {
                moved(&mut a, x, y);
            }
        }
        // The keys work whether the dialog is drawn or not.
        press(&mut a, ct::KeyCode::Home);
        let outs = press(&mut a, ct::KeyCode::Enter);
        assert_eq!(outs.len(), 1, "{size:?}");
        assert!(a.restore.is_none());
    }
}

#[test]
fn the_bordered_look_draws_the_dialog_with_a_border_and_the_reversed_band() {
    let mut a = opened();
    let buf = buffer(&a);
    assert_eq!(buf[(X, 7)].symbol(), "╭");
    assert_eq!(buf[(X + 87, 22)].symbol(), "╯");
    // The rule above the band's actions, joined to the sides.
    assert_eq!(text(&buf, BAND - 1, X, X + 3), "├──");
    assert_eq!(
        text(&buf, C1, X, TITLE_X + 23),
        "│      Fix the login redirect "
    );
    // The selected row is the band, inside the side borders, with no bar.
    for x in X + 1..X + 87 {
        assert!(buf[(x, C1)].modifier.contains(Modifier::REVERSED), "{x}");
    }
    assert!(!buf[(X, C1)].modifier.contains(Modifier::REVERSED));
    assert!(!buf[(TITLE_X, C2)].modifier.contains(Modifier::REVERSED));
    // Headings are bold, in muted.
    assert!(buf[(TITLE_X, LIST)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(TITLE_X, LIST)].fg, color(a.theme.muted));
    // No darkening: nothing outside the dialog changes.
    nothing_outside(&mut a);
}

#[test]
fn with_images_the_headings_draw_logos_sent_before_the_frame() {
    let mut a = opened();
    a.truecolor = true;
    a.tier = crate::tier::Tier::Image;
    a.images = Some(crate::graphics::Images::new(
        Some((10, 20, 30)),
        Some((1, 1, 1)),
        [None; 16],
    ));
    let whole = |buf: &Buffer, x: u16, y: u16| {
        buf[(x, y)].symbol() == "\u{10EEEE}\u{0305}\u{0305}"
            && buf[(x + 1, y)].symbol() == "\u{10EEEE}\u{0305}\u{030D}"
    };
    // Before the images are sent the headings show text icons.
    assert!(!whole(&buffer(&a), TEXT_X, LIST));
    let mut sink = Vec::new();
    a.send_images(&mut sink).unwrap();
    let buf = buffer(&a);
    // Each heading starts with its logo, and nothing else of the dialog is an image.
    let logos: Vec<(u16, u16)> = (7..23)
        .flat_map(|y| (X..X + 87).map(move |x| (x, y)))
        .filter(|(x, y)| whole(&buf, *x, *y))
        .collect();
    assert_eq!(
        logos,
        [(TEXT_X, LIST), (TEXT_X, OPENCODE), (TEXT_X, ANTIGRAVITY)]
    );
    let sent = &a.images.as_ref().unwrap().order;
    for at in logos {
        let Color::Rgb(r, g, b) = buf[at].fg else {
            panic!("no id colour at {at:?}")
        };
        let id = u32::from_be_bytes([0, r, g, b]);
        assert!(sent.iter().any(|(i, _)| *i == id), "{id:x}");
    }
    // The name follows the icon and a space.
    assert_eq!(text(&buf, LIST, TITLE_X, TITLE_X + 13), "Claude Code 2");
    assert_eq!(
        text(&buf, ANTIGRAVITY, TITLE_X, TITLE_X + 13),
        "Antigravity 1"
    );
}

#[test]
fn in_the_filled_look_the_topmost_dialogs_logos_are_not_darkened() {
    let mut a = opened();
    let (fg, bg) = ((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e));
    a.outer = crate::surface::Outer::new(Some(fg), Some(bg), [None; 16]);
    assert!(a.filled());
    a.truecolor = true;
    a.tier = crate::tier::Tier::Image;
    a.images = Some(crate::graphics::Images::new(Some(fg), Some(bg), [None; 16]));
    let mut sink = Vec::new();
    a.send_images(&mut sink).unwrap();
    let buf = buffer(&a);
    let images = a.images.as_ref().unwrap();
    // Each heading's logo is the image of its own colour, not of the backdrop's darker one:
    // the restore dialog is the topmost dialog.
    for (y, rgb) in [
        (LIST, (0xd9, 0x77, 0x57)),
        (OPENCODE, (0x93, 0x99, 0xb2)),
        (ANTIGRAVITY, (0x31, 0x86, 0xff)),
    ] {
        let Color::Rgb(r, g, b) = buf[(TEXT_X, y)].fg else {
            panic!("no image on row {y}")
        };
        let id = u32::from_be_bytes([0, r, g, b]);
        let (_, pair) = images.order.iter().find(|(i, _)| *i == id).unwrap();
        assert_eq!(pair.rgb, rgb, "row {y}");
    }
}

/// The row of the sidebar's bottom bar: the one before the padding row.
fn chip_row(a: &App) -> u16 {
    a.size.1 - 2
}

#[test]
fn the_button_is_drawn_at_the_right_of_the_bar_and_hovers_like_the_new_chip() {
    let mut a = app();
    let y = chip_row(&a);
    assert_eq!(row_text(&a, y, 0, 29), "  +  New          ↻  Resume │");
    moved(&mut a, 20, y);
    assert_eq!(a.hover, Some(Hover::Restore));
    let buf = buffer(&a);
    let cell = &buf[(20, y)];
    assert_eq!(cell.bg, color(a.theme.hover), "{cell:?}");
    assert_eq!(cell.fg, color(a.theme.sidebar_fg), "{cell:?}");
    // The new project chip is idle meanwhile, and the gap stays plain.
    assert_eq!(buf[(3, y)].fg, color(a.theme.muted));
    assert!(!buf[(16, y)].modifier.contains(Modifier::REVERSED));
    moved(&mut a, 3, y);
    assert_eq!(a.hover, Some(Hover::New));
    moved(&mut a, 10, y);
    assert_eq!(a.hover, None);
    moved(&mut a, 16, y);
    assert_eq!(a.hover, None);
    // Columns 17 to 27: the button ends against the separator.
    moved(&mut a, 17, y);
    assert_eq!(a.hover, Some(Hover::Restore));
    moved(&mut a, 27, y);
    assert_eq!(a.hover, Some(Hover::Restore));
    // The padding row under the bar is not the button.
    moved(&mut a, 20, y + 1);
    assert_eq!(a.hover, None);
    assert!(click(&mut a, 20, y + 1).is_empty());
    assert!(a.restore.is_none());
    assert_eq!(row_text(&a, y + 1, 0, 29), format!("{}│", " ".repeat(28)));
}

#[test]
fn at_a_sidebar_of_twenty_columns_the_button_is_a_single_glyph() {
    let config = Config {
        sidebar_width: 20,
        ..Config::default()
    };
    let mut a = app_with(&config, SIZE, two_projects());
    let y = chip_row(&a);
    assert_eq!(row_text(&a, y, 0, 21), "  +              ↻  │");
    moved(&mut a, 16, y);
    assert_eq!(a.hover, Some(Hover::Restore));
    moved(&mut a, 14, y);
    assert_eq!(a.hover, None);
    let outs = click(&mut a, 17, y);
    assert!(a.restore.is_some());
    assert_eq!(outs.len(), 3);
}

#[test]
fn clicking_the_button_opens_the_dialog_and_a_press_released_elsewhere_does_not() {
    let mut a = app();
    let y = chip_row(&a);
    let outs = click(&mut a, 20, y);
    assert_eq!(outs.len(), 3);
    assert!(a.restore.is_some());
    assert_eq!(a.hover, None);

    let mut a = app();
    mouse(&mut a, ct::MouseEventKind::Down(LEFT), 20, y);
    mouse(&mut a, ct::MouseEventKind::Up(LEFT), 30, y);
    assert!(a.restore.is_none());
}

#[test]
fn u_in_sidebar_focus_and_the_binding_open_the_dialog() {
    let mut a = app();
    a.sidebar_focus = true;
    // `R`, its old key there, does nothing.
    assert!(ch(&mut a, 'R').is_empty());
    assert!(a.restore.is_none() && a.modal.is_none());
    let outs = ch(&mut a, 'u');
    assert_eq!(outs.len(), 3);
    assert!(a.restore.is_some());
    // The dialog has the keyboard, not the sidebar.
    press(&mut a, ct::KeyCode::Esc);
    assert!(a.restore.is_none() && a.sidebar_focus);
}

#[test]
fn without_a_project_the_button_and_the_binding_flash_and_open_nothing() {
    let view = SessionView {
        projects: vec![],
        active_project: None,
        active_panel: None,
        ..mockup()
    };
    let mut a = app_with(&config(), SIZE, view);
    prefix(&mut a);
    assert!(ch(&mut a, 'u').is_empty());
    assert!(a.restore.is_none());
    assert_eq!(a.flash().unwrap().text, "no space to restore into");
    a.toasts.clear();
    let y = chip_row(&a);
    assert!(click(&mut a, 20, y).is_empty());
    assert!(a.restore.is_none());
    assert_eq!(a.flash().unwrap().text, "no space to restore into");
}

#[test]
fn a_configured_key_moves_the_binding_and_the_help_lists_it() {
    let config = Config::parse("[keys]\nrestore = \"Z\"").unwrap().config;
    let mut a = app_with(&config, SIZE, two_projects());
    prefix(&mut a);
    ch(&mut a, 'u');
    assert!(a.restore.is_none());
    prefix(&mut a);
    ch(&mut a, 'Z');
    assert!(a.restore.is_some());
    press(&mut a, ct::KeyCode::Esc);
    prefix(&mut a);
    ch(&mut a, '?');
    let text = dialog(&a);
    assert!(
        text.lines()
            .any(|l| l.contains("Resume an agent session") && l.contains('Z')),
        "{text}"
    );
}

#[test]
fn the_dialog_closes_over_the_hover_and_a_new_session_view_forgets_it() {
    let mut a = app();
    let y = chip_row(&a);
    moved(&mut a, 20, y);
    assert_eq!(a.hover, Some(Hover::Restore));
    open(&mut a);
    assert_eq!(a.hover, None);
    a.reset_session();
    assert!(a.restore.is_none());
}

#[test]
fn the_dialog_is_gone_with_esc_and_a_resize_keeps_the_selection_in_sight() {
    let mut a = opened();
    press(&mut a, ct::KeyCode::End);
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    // Six rows of list at most in 20 rows, centred from row 4: the selection stays the last
    // line shown.
    a.on_event(ct::Event::Resize(100, 20), Instant::now());
    assert_eq!(rect(&a), Some(Rect::new(X, 4, 88, 13)));
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    assert_eq!(offset(&a), 3);
    assert_eq!(
        row_text(&a, 12, TITLE_X, TITLE_X + 18),
        "Import antigravity"
    );
    // Back to a window with room for all of it.
    a.on_event(ct::Event::Resize(100, 30), Instant::now());
    assert_eq!(offset(&a), 0);
    let all = dialog(&a);
    assert!(all.contains("Claude Code 2") && all.contains("Antigravity 1"));
    assert_eq!(selected(&a).as_deref(), Some("a1"));
    press(&mut a, ct::KeyCode::Esc);
    assert!(!dialog(&a).contains("Search agent sessions"));
}
