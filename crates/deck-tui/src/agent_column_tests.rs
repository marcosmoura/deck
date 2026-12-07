//! The agent column drawn into a buffer in both looks, its folds, its hover and its
//! hit-testing, the key that hides it, and the clock's timer.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use deck_core::action::Action as Act;
use deck_core::agent_info::{AgentInfo, Context, Meter, Part, Provider, Subagent, SubagentStatus};
use deck_core::agents::{AgentKind, AgentStatus};
use deck_core::model::{PanelId, ProjectId, SessionId, SessionView, TerminalId, TerminalView};
use deck_core::protocol::{ClientMsg, Modes, ServerMsg};
use ratatui::crossterm::event as ct;
use ratatui::style::Modifier;

use super::*;
use crate::app::{App, Out};
use crate::grid_tests::{
    ELEMENT, PANEL, action, ch, filled, left, mouse, prefix, render, run, text,
};
use crate::icons_tests::agent;
use crate::mirror::tests::{frame, no_sidebar, panel, project};

#[path = "agent_column_shown_tests.rs"]
mod shown;

const T: TerminalId = TerminalId(31);

/// One terminal (id 31) in a `size` window without the sidebar, running `kind` with deck's
/// hooks in `~/Projects/deck`, in the bordered look.
fn app(size: (u16, u16), kind: AgentKind) -> App {
    let mut p = panel(3, "tests", 1);
    p.focused_terminal = Some(T);
    let t = &mut p.terminals[0];
    t.agent = Some(agent(kind, AgentStatus::Idle));
    t.hooked = true;
    t.cwd = Some(PathBuf::from("/home/u/Projects/deck"));
    let view = SessionView {
        id: SessionId(1),
        name: "main".into(),
        active_project: Some(ProjectId(1)),
        active_panel: Some(PanelId(3)),
        layout_viewport: Some(size),
        attached_clients: 0,
        agent_sidebar_width: None,
        projects: vec![project(1, "deck", false, vec![p])],
    };
    let mut a = App::new(&no_sidebar(), size, &[]);
    a.home = Some(PathBuf::from("/home/u"));
    a.on_server(ServerMsg::SessionView(view));
    a
}

fn edit(a: &mut App, change: impl FnOnce(&mut TerminalView)) {
    let mut view = a.mirror.view().unwrap().clone();
    change(&mut view.projects[0].panels[0].terminals[0]);
    a.on_server(ServerMsg::SessionView(view));
}

fn info(a: &mut App, info: AgentInfo, branch: Option<&str>) {
    a.on_server(ServerMsg::AgentInfo {
        terminal_id: T,
        info: Some(Box::new(info)),
        branch: branch.map(Into::into),
    });
}

/// The column's text rows, from its first text column (122 in 160 columns: the column is
/// 120 to 159, two columns of padding) to its right padding, trimmed.
fn column_rows(a: &App) -> Vec<String> {
    let (_, buf, _) = render(a);
    let x = a.size.0 - 40 + PAD_X + u16::from(!a.filled());
    let w = 40 - 2 * PAD_X - u16::from(!a.filled());
    (0..a.size.1)
        .map(|y| {
            // The cell after a wide character is not text.
            let mut row = String::new();
            let mut skip = false;
            for x in x..x + w {
                let symbol = buf[(x, y)].symbol();
                if !std::mem::take(&mut skip) {
                    row.push_str(symbol);
                    skip = width(symbol) == 2;
                }
            }
            row.trim_end().to_string()
        })
        .collect()
}

#[test]
fn before_the_first_report_the_column_shows_the_pending_sections_and_the_directory() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    info(&mut a, AgentInfo::new(AgentKind::Claude), Some("main"));
    let rows = column_rows(&a);
    // One row of padding on top; the caret is two cells, then a space.
    assert_eq!(rows[0], "");
    assert_eq!(rows[1], "▼ Context");
    assert_eq!(rows[2], "…");
    assert_eq!(rows[3], "");
    assert_eq!(rows[4], "▼ Provider");
    assert_eq!(rows[5], "…");
    assert!(rows[6..29].iter().all(String::is_empty), "{rows:?}");
    assert_eq!(rows[29], "~/Projects/deck:main");
    let (_, buf, _) = render(&a);
    // Every cell of the column is on the `panel` shade, its padding included.
    for y in 0..30 {
        for x in 120..160 {
            assert_eq!(buf[(x, y)].bg, PANEL, "({x}, {y})");
        }
    }
    // Headers bold, the pending row and the directory muted, the branch in the text colour.
    assert!(buf[(125, 1)].modifier.contains(Modifier::BOLD));
    let surface = a.surface();
    assert_eq!(buf[(122, 2)].fg, surface.muted());
    assert_eq!(buf[(122, 29)].fg, surface.muted());
    assert_eq!(buf[(137, 29)].fg, ratatui::style::Color::Reset);
    // The terminal keeps 118 columns: its screen ends where the column begins.
    let grid = crate::grid::Grid::of(&a).unwrap();
    assert_eq!(grid.inner(0).width, 118);
    assert_eq!(grid.column(0).unwrap().x, 120);
}

#[test]
fn with_no_info_yet_the_pending_sections_are_the_ones_the_agent_fills() {
    // OpenCode fills MCP too, which starts folded: its header and no pending row.
    let a = filled(app((160, 30), AgentKind::OpenCode));
    let rows = column_rows(&a);
    assert_eq!(
        &rows[1..9],
        ["▼ Context", "…", "", "▶ MCP", "", "▼ Provider", "…", ""]
    );
    // No branch known: the directory alone.
    assert_eq!(rows[29], "~/Projects/deck");
}

#[test]
fn the_title_takes_two_rows_at_most_and_is_cut_by_cells() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    let mut i = AgentInfo::new(AgentKind::Claude);
    // 36 text columns: "Fix" and the wide characters wrap at a word, the rest is cut.
    i.title =
        Some("Fix the login bug in the 認証 module of the server and then the tests too".into());
    info(&mut a, i, None);
    let rows = column_rows(&a);
    assert_eq!(rows[1], "Fix the login bug in the 認証 module");
    assert_eq!(rows[2], "of the server and then the tests too");
    assert_eq!(rows[3], "");
    assert_eq!(rows[4], "▼ Context");
    let (_, buf, _) = render(&a);
    assert!(buf[(122, 1)].modifier.contains(Modifier::BOLD));

    // Longer: the second row ends in `…`, and a wide character is never split.
    let mut i = AgentInfo::new(AgentKind::Claude);
    i.title = Some(format!("{} {}", "a".repeat(30), "認".repeat(40)));
    info(&mut a, i, None);
    let rows = column_rows(&a);
    assert_eq!(rows[1], "a".repeat(30));
    assert_eq!(rows[2], format!("{}…", "認".repeat(17)));
}

#[test]
fn without_a_title_the_first_prompt_is_the_title_and_control_characters_are_dropped() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    edit(&mut a, |t| {
        t.agent.as_mut().unwrap().first_prompt = Some("make\u{7} it\u{1b} faster".into());
    });
    assert_eq!(column_rows(&a)[1], "make it faster");
    // A title from the info wins over the prompt.
    let mut i = AgentInfo::new(AgentKind::Claude);
    i.title = Some("Speed up the build".into());
    info(&mut a, i, None);
    assert_eq!(column_rows(&a)[1], "Speed up the build");
}

#[test]
fn a_long_directory_is_cut_from_the_left_and_keeps_its_branch() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    edit(&mut a, |t| {
        t.cwd = Some(PathBuf::from(
            "/home/u/Projects/a-very-long-directory-name/with/more/parts",
        ));
    });
    info(
        &mut a,
        AgentInfo::new(AgentKind::Claude),
        Some("feat/agent-sidebar"),
    );
    let last = &column_rows(&a)[29];
    assert_eq!(last, "…/with/more/parts:feat/agent-sidebar");
    assert_eq!(width(last), 36);
    // A branch wider than the row: the directory goes first.
    info(
        &mut a,
        AgentInfo::new(AgentKind::Claude),
        Some(&"b".repeat(40)),
    );
    assert_eq!(column_rows(&a)[29], format!(":{}…", "b".repeat(34)));
    // No directory: no last row, and no branch either.
    edit(&mut a, |t| t.cwd = None);
    assert!(column_rows(&a)[20..].iter().all(String::is_empty));
}

#[test]
fn rows_that_do_not_fit_are_cut_from_the_bottom_and_the_last_row_stays() {
    // Nine rows: the padding, seven rows of sections, the directory.
    let mut a = filled(app((160, 9), AgentKind::Claude));
    let mut i = AgentInfo::new(AgentKind::Claude);
    i.title = Some("a title long enough to take two whole rows of the column".into());
    info(&mut a, i, Some("main"));
    let rows = column_rows(&a);
    assert_eq!(rows[3], "");
    assert_eq!(rows[4], "▼ Context");
    assert_eq!(rows[6], "");
    assert_eq!(rows[7], "▼ Provider", "its `…` is cut");
    assert_eq!(rows[8], "~/Projects/deck:main");
}

#[test]
fn a_reported_section_with_nothing_to_show_is_left_out() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    let mut i = AgentInfo::new(AgentKind::Claude);
    i.pending.retain(|p| *p != Part::Context);
    info(&mut a, i, None);
    let rows = column_rows(&a);
    assert_eq!(&rows[1..4], ["▼ Provider", "…", ""]);
}

#[test]
fn the_bordered_look_draws_a_line_on_the_first_column_and_the_default_background() {
    let a = app((160, 30), AgentKind::Claude);
    assert!(!a.filled());
    let (_, buf, _) = render(&a);
    for y in 0..30 {
        assert_eq!(buf[(120, y)].symbol(), "│", "row {y}");
        assert_eq!(buf[(120, y)].fg, color(a.theme.border));
        assert_eq!(buf[(130, y)].bg, ratatui::style::Color::Reset);
    }
    // The padding counts from the column after the line.
    assert_eq!(text(&buf, 123, 1, 10), "▼ Context ");
    assert_eq!(column_rows(&a)[29], "~/Projects/deck");
}

#[test]
fn no_column_without_hooks_when_hidden_disabled_or_too_narrow() {
    let has = |a: &App| crate::grid::Grid::of(a).unwrap().column(0).is_some();
    let mut a = app((160, 30), AgentKind::Claude);
    assert!(has(&a));
    edit(&mut a, |t| t.hooked = false);
    assert!(!has(&a));
    edit(&mut a, |t| {
        t.hooked = true;
        t.info_hidden = true;
    });
    assert!(!has(&a));
    edit(&mut a, |t| t.info_hidden = false);
    a.config.agent_sidebar.enabled = false;
    assert!(!has(&a));
    // 2 gap columns + 80 + 40: 122 columns are enough, 121 are not.
    assert!(has(&app((122, 30), AgentKind::Claude)));
    let narrow = app((121, 30), AgentKind::Claude);
    assert!(!has(&narrow));
    assert_eq!(crate::grid::Grid::of(&narrow).unwrap().inner(0).width, 119);
}

#[test]
fn the_column_goes_in_a_narrow_window_and_comes_back_in_a_wide_one() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    for cols in [119, 160] {
        run(&mut a, &[ct::Event::Resize(cols, 30)]);
        // Drawn once before the daemon's view for the new size arrives.
        render(&a);
        let mut view = a.mirror.view().unwrap().clone();
        view.layout_viewport = Some((cols, 30));
        a.on_server(ServerMsg::SessionView(view));
        let rows = column_rows(&a);
        assert_eq!(rows[1] == "▼ Context", cols == 160, "{cols}: {rows:?}");
    }
}

#[test]
fn a_click_on_a_header_folds_and_unfolds_its_section_and_reaches_no_program() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    let down = |x, y| left(ct::MouseEventKind::Down, x, y);
    let up = |x, y| left(ct::MouseEventKind::Up, x, y);
    assert!(run(&mut a, &[down(126, 1), up(126, 1)]).is_empty());
    assert!(a.columns.folded(T, Section::Context));
    let rows = column_rows(&a);
    assert_eq!(&rows[1..5], ["▶ Context", "", "▼ Provider", "…"]);
    assert!(run(&mut a, &[down(126, 1), up(126, 1)]).is_empty());
    assert!(!a.columns.folded(T, Section::Context));
    assert_eq!(column_rows(&a)[2], "…");
    // A click, the wheel or motion elsewhere in the column does nothing and reaches nothing.
    let events = [
        down(126, 2),
        up(126, 2),
        mouse(ct::MouseEventKind::ScrollUp, 130, 10),
        mouse(ct::MouseEventKind::Moved, 130, 10),
    ];
    assert!(run(&mut a, &events).is_empty());
    assert_eq!(column_rows(&a)[2], "…");
}

#[test]
fn a_programs_press_released_over_the_column_reaches_the_program() {
    let mut a = filled(app((160, 30), AgentKind::OpenCode));
    let mut f = frame(true, (118, 30), Vec::new());
    f.terminal = T;
    f.modes = Modes(Modes::MOUSE_CLICK | Modes::SGR_MOUSE);
    a.on_server(ServerMsg::Frame(f));
    let input = |bytes: &[u8]| {
        Out::Send(ClientMsg::Input {
            terminal: T,
            bytes: bytes.to_vec(),
        })
    };
    // The press on the screen (column 48 of it, row 5) goes to the program; its release over
    // the column too, on the screen's last column.
    assert_eq!(
        run(&mut a, &[left(ct::MouseEventKind::Down, 50, 5)]),
        [input(b"\x1b[<0;49;6M")]
    );
    assert_eq!(
        run(&mut a, &[left(ct::MouseEventKind::Up, 140, 5)]),
        [input(b"\x1b[<0;118;6m")]
    );
    // A press on the column is the column's, and so is its release.
    assert!(
        run(
            &mut a,
            &[
                left(ct::MouseEventKind::Down, 140, 5),
                left(ct::MouseEventKind::Up, 140, 5)
            ]
        )
        .is_empty()
    );
}

#[test]
fn an_overlay_a_focus_loss_or_moved_rows_end_or_move_the_headers_hover() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    let hover = mouse(ct::MouseEventKind::Moved, 130, 4);
    run(&mut a, std::slice::from_ref(&hover));
    assert_eq!(a.columns.hover, Some((T, Hit::Header(Section::Provider))));
    // The command palette opens over it.
    run(&mut a, &[prefix(), ch('?')]);
    assert!(a.palette.is_some());
    assert_eq!(a.columns.hover, None);
    run(
        &mut a,
        &[ct::Event::Key(ct::KeyEvent::new(
            ct::KeyCode::Esc,
            ct::KeyModifiers::NONE,
        ))],
    );
    assert!(a.palette.is_none());
    // The outer terminal loses focus.
    run(&mut a, std::slice::from_ref(&hover));
    assert_eq!(a.columns.hover, Some((T, Hit::Header(Section::Provider))));
    run(&mut a, &[ct::Event::FocusLost]);
    assert_eq!(a.columns.hover, None);
    run(&mut a, &[ct::Event::FocusGained, hover]);
    assert_eq!(a.columns.hover, Some((T, Hit::Header(Section::Provider))));
    // A report moves Provider up under Context's place: the pointer is on a blank row now,
    // and Provider's header is lit only once the pointer is on it.
    let mut i = AgentInfo::new(AgentKind::Claude);
    i.pending.retain(|p| *p != Part::Context);
    info(&mut a, i, None);
    assert_eq!(a.columns.hover, None);
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 1)]);
    assert_eq!(a.columns.hover, Some((T, Hit::Header(Section::Provider))));
}

#[test]
fn the_header_under_the_pointer_has_the_hover_band() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 4)]);
    assert_eq!(a.columns.hover, Some((T, Hit::Header(Section::Provider))));
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(121, 4)].bg, ELEMENT);
    assert_eq!(buf[(158, 4)].bg, ELEMENT);
    assert_eq!(buf[(121, 1)].bg, PANEL);
    // Off the header, and onto the terminal: no hover.
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 5)]);
    assert_eq!(a.columns.hover, None);
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 4)]);
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 50, 4)]);
    assert_eq!(a.columns.hover, None);
    // The bordered look uses the `hover` role.
    let mut b = app((160, 30), AgentKind::Claude);
    run(&mut b, &[mouse(ct::MouseEventKind::Moved, 130, 1)]);
    let (_, buf, _) = render(&b);
    assert_eq!(buf[(130, 1)].bg, color(b.theme.hover));
    assert_eq!(buf[(120, 1)].symbol(), "│");
}

#[test]
fn header_hit_testing_follows_the_rows_drawn() {
    let mut a = app((160, 30), AgentKind::OpenCode);
    let view = a.mirror.active_panel().unwrap().terminals[0].clone();
    let column = Rect::new(120, 0, 40, 30);
    let at = |a: &App, y| header_at(a, &view, column, y);
    assert_eq!(
        (0..10).map(|y| at(&a, y)).collect::<Vec<_>>(),
        [
            None,
            Some(Section::Context),
            None,
            None,
            Some(Section::Mcp),
            None,
            Some(Section::Provider),
            None,
            None,
            None,
        ]
    );
    a.columns.toggle(T, Section::Context);
    assert_eq!(at(&a, 3), Some(Section::Mcp));
    // The folds are forgotten with the terminal.
    a.columns.retain(|_| false);
    assert!(!a.columns.folded(T, Section::Context));
    assert!(a.columns.folded(T, Section::Mcp));
}

#[test]
fn prefix_i_toggles_the_focused_terminals_column_or_says_there_is_no_agent() {
    let mut a = app((160, 30), AgentKind::Claude);
    assert_eq!(
        run(&mut a, &[prefix(), ch('i')]),
        [action(Act::ToggleAgentSidebar { terminal: T })]
    );
    // An agent found only by its process has no column to hide.
    edit(&mut a, |t| t.hooked = false);
    assert!(run(&mut a, &[prefix(), ch('i')]).is_empty());
    assert_eq!(a.flash().unwrap().text, "no agent in this terminal");
    edit(&mut a, |t| t.agent = None);
    assert!(run(&mut a, &[prefix(), ch('i')]).is_empty());
    assert_eq!(a.flash().unwrap().text, "no agent in this terminal");
    // The command palette lists it in the Panels group.
    let commands = a.bindings.commands();
    let row = commands
        .iter()
        .find(|c| c.text == "Show or hide the agent column of the focused terminal")
        .unwrap();
    assert_eq!(row.group, deck_core::config::HelpGroup::Panels);
    assert_eq!(row.key, "i");
}

#[test]
fn the_clock_ticks_once_a_second_only_while_one_shows() {
    let started = Instant::now();
    let mut c = Columns::default();
    c.arm_clock(started, started);
    assert_eq!(c.clock_at, None, "no clock on screen, no timer");
    c.clock_seen.set(true);
    c.arm_clock(started, started + Duration::from_millis(300));
    assert_eq!(c.clock_at, Some(started + Duration::from_secs(1)));
    assert!(!c.tick_clock(started, started + Duration::from_millis(999)));
    assert!(c.tick_clock(started, started + Duration::from_secs(1)));
    assert_eq!(c.clock_at, Some(started + Duration::from_secs(2)));
    // The next draw showed none: the timer stops.
    c.clock_seen.set(false);
    assert!(!c.tick_clock(started, started + Duration::from_secs(2)));
    assert_eq!(c.clock_at, None);
}

#[test]
fn an_info_is_kept_per_terminal_and_cleared_with_the_agent() {
    let mut a = app((160, 30), AgentKind::Claude);
    info(&mut a, AgentInfo::new(AgentKind::Claude), Some("main"));
    assert!(a.columns.info(T).is_some());
    assert_eq!(a.columns.branch(T), Some("main"));
    a.on_server(ServerMsg::AgentInfo {
        terminal_id: T,
        info: None,
        branch: None,
    });
    assert!(a.columns.info(T).is_none());
}

// The Context and Provider sections (DECK-59 sub-spec 03).

fn meter(label: &str, percent: f32, resets_at_ms: Option<u64>, reset_text: Option<&str>) -> Meter {
    Meter {
        label: label.into(),
        percent,
        resets_at_ms,
        reset_text: reset_text.map(Into::into),
    }
}

/// An info with everything reported: the given context, `Anthropic`, `Opus 5.5` and `high`,
/// and `meters`.
fn reported(context: Option<Context>, meters: Option<Vec<Meter>>) -> AgentInfo {
    AgentInfo {
        title: Some("Fix the login bug".into()),
        context,
        provider: Some(Provider {
            name: Some("Anthropic".into()),
            model: Some("Opus 5.5".into()),
            effort: Some("high".into()),
            id: None,
        }),
        meters,
        ..AgentInfo::default()
    }
}

fn subscription() -> Vec<Meter> {
    vec![
        meter("5h", 12.0, None, Some("Dec 12 at 4pm")),
        meter("7d", 13.0, None, Some("Dec 12 at 9:59am")),
        meter("7d Fable", 0.0, None, Some("Dec 13")),
    ]
}

#[test]
fn token_counts_have_a_short_form() {
    for (n, want) in [
        (0, "0"),
        (950, "950"),
        (999, "999"),
        (1000, "1K"),
        (82_000, "82K"),
        (123_456, "123K"),
        (999_499, "999K"),
        (999_500, "1.0M"),
        (1_000_000, "1.0M"),
        (12_345_678, "12.3M"),
    ] {
        assert_eq!(sections::short_tokens(n), want, "{n}");
    }
}

#[test]
fn the_bar_fills_its_share_and_at_least_one_cell() {
    assert_eq!(sections::bar_cells(0, 200_000, 36), 0);
    assert_eq!(sections::bar_cells(1, 200_000, 36), 1, "1 token shows");
    assert_eq!(sections::bar_cells(100_000, 200_000, 36), 18);
    assert_eq!(sections::bar_cells(200_000, 200_000, 36), 36);
    assert_eq!(
        sections::bar_cells(300_000, 200_000, 36),
        36,
        "never past the end"
    );
}

#[test]
fn a_reset_is_shown_in_its_two_largest_units() {
    let (m, h, d) = (60_000, 3_600_000, 86_400_000);
    assert_eq!(sections::until(6 * d + 8 * h + 5 * m), "6d 8h");
    assert_eq!(sections::until(3 * h + 2 * m + 30_000), "3h 2m");
    assert_eq!(sections::until(12 * m), "12m");
    assert_eq!(sections::until(59_999), "<1m");
}

#[test]
fn claude_codes_column_shows_its_tokens_and_its_provider() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    let context = Context {
        used: 123_456,
        window: 0,
    };
    info(
        &mut a,
        reported(Some(context), Some(subscription())),
        Some("main"),
    );
    let rows = column_rows(&a);
    assert_eq!(
        &rows[1..10],
        [
            "Fix the login bug",
            "",
            "▼ Context",
            "123K tokens",
            "",
            "▼ Provider Anthropic",
            "Opus 5.5 · high",
            "5h 12%  7d 13%  7d Fable 0%",
            "resets Dec 12 at 9:59am",
        ]
    );
    let (_, buf, _) = render(&a);
    // The number bold, ` tokens` not.
    assert!(buf[(122, 4)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(127, 4)].modifier.contains(Modifier::BOLD));
    // The header's name bold; the dots and the meters in `ok`; the reset muted.
    assert!(buf[(125, 6)].modifier.contains(Modifier::BOLD));
    let ok = color(a.theme.ok);
    assert_eq!(buf[(122, 8)].fg, ok);
    assert_eq!(buf[(125, 8)].fg, ok);
    assert_eq!(buf[(122, 9)].fg, a.surface().muted());
}

#[test]
fn with_a_window_the_context_is_a_share_and_a_bar() {
    let mut a = filled(app((160, 30), AgentKind::OpenCode));
    let mut i = reported(
        Some(Context {
            used: 24_600,
            window: 200_000,
        }),
        None,
    );
    i.version = Some("2.4.4".into());
    info(&mut a, i, None);
    let rows = column_rows(&a);
    // The header alone: OpenCode's version is never shown.
    assert_eq!(rows[3], "▼ Context");
    assert_eq!(rows[4], format!("12.3%{}25K / 200K", " ".repeat(21)));
    // 36 cells, 4 of them filled (24 600 / 200 000 of 36, rounded down).
    assert_eq!(rows[5], format!("{}{}", "█".repeat(4), "░".repeat(32)));
    let (_, buf, _) = render(&a);
    let (muted, accent) = (a.surface().muted(), a.surface().accent());
    let element = a.surface().shade(crate::surface::Shade::Element);
    // The header: the caret and the name in the text colour, the name bold.
    assert_eq!(buf[(122, 3)].fg, ratatui::style::Color::Reset);
    assert!(buf[(124, 3)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(124, 3)].fg, ratatui::style::Color::Reset);
    assert!(buf[(122, 4)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(150, 4)].fg, muted);
    assert_eq!(buf[(122, 5)].fg, accent);
    assert_eq!(buf[(126, 5)].fg, element);
    // Past the `Unicode` tier, the bar is cells with a background.
    a.tier = crate::tier::Tier::Nerd;
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 122, 5, 36), " ".repeat(36));
    assert_eq!(buf[(122, 5)].bg, accent);
    assert_eq!(buf[(125, 5)].bg, accent);
    assert_eq!(buf[(126, 5)].bg, element);
    assert_eq!(buf[(157, 5)].bg, element);
}

#[test]
fn the_bar_at_0_1_and_100_percent_in_the_bordered_look() {
    let mut a = app((160, 30), AgentKind::OpenCode);
    assert!(!a.filled());
    // The bordered look's text is one column further right and one narrower: 35 cells.
    let bar = |a: &mut App, used: u64| {
        let context = Context { used, window: 1000 };
        info(a, reported(Some(context), None), None);
        column_rows(a)[5].clone()
    };
    assert_eq!(bar(&mut a, 0), "░".repeat(35));
    assert_eq!(bar(&mut a, 1), format!("█{}", "░".repeat(34)));
    assert_eq!(bar(&mut a, 1000), "█".repeat(35));
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(123, 5)].fg, a.surface().accent());
    bar(&mut a, 0);
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(123, 5)].fg, a.surface().muted());
}

#[test]
fn a_meter_is_ok_under_70_a_warning_from_70_and_an_error_from_90() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    let meters = vec![
        meter("5h", 69.0, None, None),
        meter("7d", 70.0, None, None),
        meter("7d Sonnet 5.5 (1M)", 90.0, None, None),
    ];
    info(&mut a, reported(None, Some(meters)), None);
    let rows = column_rows(&a);
    // Wrapped: the third does not fit beside the first two.
    assert_eq!(rows[3], "▼ Provider Anthropic");
    assert_eq!(rows[5], "5h 69%  7d 70%");
    assert_eq!(rows[6], "7d Sonnet 5.5 (1M) 90%");
    assert_eq!(rows[7], "", "no reset row without a reset");
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(122, 5)].fg, color(a.theme.ok));
    assert_eq!(buf[(130, 5)].fg, color(a.theme.warning));
    assert_eq!(buf[(122, 6)].fg, color(a.theme.error));
    assert_eq!(buf[(125, 6)].fg, color(a.theme.error));
}

#[test]
fn the_reset_shown_is_the_one_of_the_highest_meter_that_has_one() {
    let now = 1_000_000_000_000;
    let hour = 3_600_000;
    let reset_row = |meters: Vec<Meter>| {
        let body = sections::provider(&reported(None, Some(meters)), 36, now).unwrap();
        match body.rows.last() {
            Some(BodyRow::Text { left, .. }) if left[0].tone == Tone::Muted => {
                Some(left[0].text.clone())
            }
            _ => None,
        }
    };
    // From its time, at the client's clock.
    assert_eq!(
        reset_row(vec![
            meter("5h", 12.0, Some(now + 3 * hour + 120_000), None),
            meter("7d", 40.0, Some(now + 150 * hour), None),
        ])
        .as_deref(),
        Some("resets in 6d 6h")
    );
    // A reset that passed is left out: the next highest one shows.
    assert_eq!(
        reset_row(vec![
            meter("5h", 12.0, Some(now + 3 * hour + 120_000), None),
            meter("7d", 40.0, Some(now - hour), None),
        ])
        .as_deref(),
        Some("resets in 3h 2m")
    );
    // From its words, and a meter with no reset passed over.
    assert_eq!(
        reset_row(vec![
            meter("7d", 13.0, None, Some("Dec 12 at 9:59am")),
            meter("7d Fable", 50.0, None, None),
        ])
        .as_deref(),
        Some("resets Dec 12 at 9:59am")
    );
    assert_eq!(
        reset_row(vec![meter("7d", 13.0, Some(now - 1), None)]),
        None
    );
}

#[test]
fn the_provider_has_what_it_was_given_and_no_section_without_anything() {
    let body = |provider: Option<Provider>, meters: Option<Vec<Meter>>| {
        let info = AgentInfo {
            provider,
            meters,
            ..AgentInfo::default()
        };
        sections::provider(&info, 36, 0)
    };
    assert_eq!(body(None, None), None);
    assert_eq!(body(None, Some(Vec::new())), None);
    let model_only = body(
        Some(Provider {
            name: None,
            model: Some("Sonnet 5.5".into()),
            effort: None,
            id: None,
        }),
        None,
    )
    .unwrap();
    assert_eq!(model_only.note, None);
    assert_eq!(
        model_only.rows,
        [BodyRow::text(vec![Piece::new("Sonnet 5.5", Tone::Text)])]
    );
    let effort_only = body(
        Some(Provider {
            name: Some("Anthropic".into()),
            model: None,
            effort: Some("high".into()),
            id: None,
        }),
        None,
    )
    .unwrap();
    assert_eq!(effort_only.note.as_deref(), Some("Anthropic"));
    assert_eq!(
        effort_only.rows,
        [BodyRow::text(vec![Piece::new("high", Tone::Text)])]
    );
    // No context: no Context section.
    assert_eq!(sections::context(&AgentInfo::default()), None);
}

// The MCP section (DECK-59 sub-spec 05).

fn servers() -> Vec<deck_core::agent_info::McpServer> {
    use deck_core::agent_info::{McpServer, McpStatus};
    [
        ("context7", McpStatus::Connected),
        ("deepwiki", McpStatus::Enabled),
        ("grep", McpStatus::Pending),
        ("github", McpStatus::NeedsAuth),
        ("broken", McpStatus::Failed),
        ("old", McpStatus::Disabled),
    ]
    .into_iter()
    .map(|(name, status)| McpServer {
        name: name.into(),
        status,
    })
    .collect()
}

#[test]
fn the_mcp_section_counts_its_active_servers_and_starts_folded() {
    let mut a = filled(app((160, 30), AgentKind::Antigravity));
    let i = AgentInfo {
        mcp: Some(servers()),
        ..AgentInfo::default()
    };
    info(&mut a, i, None);
    let rows = column_rows(&a);
    // No count on the header.
    assert_eq!(rows[1], "▶ MCP");
    assert_eq!(rows[2], "", "folded: no server rows");
    let (_, buf, _) = render(&a);
    assert!(buf[(124, 1)].modifier.contains(Modifier::BOLD));
    // Unfolded by a click on its header.
    let down = left(ct::MouseEventKind::Down, 126, 1);
    let up = left(ct::MouseEventKind::Up, 126, 1);
    assert!(run(&mut a, &[down, up]).is_empty());
    let rows = column_rows(&a);
    let row = |dot_name: &str, words: &str| {
        let gap = 36 - width(dot_name) - width(words);
        format!("{dot_name}{}{words}", " ".repeat(usize::from(gap)))
    };
    assert_eq!(
        &rows[1..8],
        [
            "▼ MCP".to_string(),
            row("• context7", "Connected"),
            row("• deepwiki", "Enabled"),
            row("• grep", "Starting"),
            row("• github", "Needs auth"),
            row("• broken", "Failed"),
            row("• old", "Disabled"),
        ]
    );
    // Each status's dot colour; the words muted, the name bold in the text colour.
    let (_, buf, _) = render(&a);
    let theme = &a.theme;
    let colours = [
        color(theme.ok),
        color(theme.ok),
        color(theme.warning),
        color(theme.warning),
        color(theme.error),
        a.surface().muted(),
    ];
    for (i, want) in colours.into_iter().enumerate() {
        let y = 2 + u16::try_from(i).unwrap();
        assert_eq!(buf[(122, y)].fg, want, "row {y}");
        assert_eq!(buf[(157, y)].fg, a.surface().muted(), "row {y}");
    }
    assert_eq!(buf[(124, 2)].fg, ratatui::style::Color::Reset);
    assert!(buf[(124, 2)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(157, 2)].modifier.contains(Modifier::BOLD));
}

#[test]
fn the_mcp_section_is_left_out_without_a_list_or_with_an_empty_one() {
    assert_eq!(sections::mcp(&AgentInfo::default()), None);
    let empty = AgentInfo {
        mcp: Some(Vec::new()),
        ..AgentInfo::default()
    };
    assert_eq!(sections::mcp(&empty), None);
    // Drawn: no MCP header at all.
    let mut a = filled(app((160, 30), AgentKind::Antigravity));
    info(&mut a, empty, None);
    assert!(column_rows(&a).iter().all(|r| !r.contains("MCP")));
}

#[test]
fn a_narrow_column_cuts_a_long_server_name_by_cells() {
    use deck_core::agent_info::{McpServer, McpStatus};
    // A 20-cell column (`width` 20): 16 cells of text, beside the terminal's 80 columns.
    let mut a = filled(app((110, 30), AgentKind::Antigravity));
    a.config.agent_sidebar.width = 20;
    let i = AgentInfo {
        mcp: Some(vec![McpServer {
            name: "認証サーバーの長い名前".into(),
            status: McpStatus::Connected,
        }]),
        ..AgentInfo::default()
    };
    info(&mut a, i, None);
    a.columns.toggle(T, Section::Mcp);
    let (_, buf, _) = render(&a);
    let grid = crate::grid::Grid::of(&a).unwrap();
    let x = grid.column(0).unwrap().x + PAD_X;
    let row = |y: u16| {
        // The cell after a wide character is not text.
        let mut s = String::new();
        let mut skip = false;
        for x in x..x + 16 {
            let symbol = buf[(x, y)].symbol();
            if !std::mem::take(&mut skip) {
                s.push_str(symbol);
                skip = width(symbol) == 2;
            }
        }
        s
    };
    assert_eq!(row(1), "▼ MCP           ");
    // The server: the dot and its blank, the name cut by cells (wide characters whole) with
    // `…`, one blank cell, then `Connected` at the right edge. 16 cells less `Connected` and
    // its blank: 6 for the dot's two and the name's four, which hold `認` and `…`.
    assert_eq!(row(2), "• 認…  Connected");
}

// The Subagents section (DECK-59 sub-spec 04) and the review fixes of sub-spec 03.

const NOW: u64 = 2_000_000_000_000;

fn sub(n: usize, status: SubagentStatus, started_ago_s: u64, ended_ago_s: Option<u64>) -> Subagent {
    Subagent {
        id: format!("a{n}"),
        depth: 0,
        title: None,
        agent: None,
        model: None,
        effort: None,
        tokens: None,
        status,
        started_ms: NOW - started_ago_s * 1000,
        ended_ms: ended_ago_s.map(|s| NOW - s * 1000),
        conversation: None,
    }
}

/// The Screen's three subagents: one done, two running.
fn screen_subagents() -> Vec<Subagent> {
    let mut one = sub(1, SubagentStatus::Done, 1000, Some(264));
    one.title = Some("Review TUI redesign spec".into());
    one.agent = Some("spec-reviewer".into());
    one.model = Some("Opus 5.5".into());
    one.effort = Some("high".into());
    one.tokens = Some(89_000);
    let mut two = sub(2, SubagentStatus::Running, 185, None);
    two.title = Some("Build sub-spec 01".into());
    two.agent = Some("worker".into());
    two.model = Some("Sonnet 5.5".into());
    two.effort = Some("medium".into());
    two.tokens = Some(41_000);
    let mut three = sub(3, SubagentStatus::Running, 42, None);
    three.title = Some("Explore the layout code".into());
    three.agent = Some("Explore".into());
    three.model = Some("Haiku 5.5".into());
    vec![one, two, three]
}

/// A body's rows as text: a mark is `@` and its blank, the right value after ` | `, and a
/// lane of 34 cells after its two blanks, `·` and `━`.
fn texts(body: &Body) -> Vec<String> {
    body.rows
        .iter()
        .map(|row| match plain(row) {
            BodyRow::Text { left, right, .. } => {
                let mut text: String = left
                    .iter()
                    .map(|p| {
                        if p.marked() {
                            "@ ".into()
                        } else {
                            p.text.clone()
                        }
                    })
                    .collect();
                if let Some(r) = right {
                    text = format!("{text} | {}", r.text.trim_start());
                }
                text
            }
            BodyRow::Bar { used, window } => format!("bar {used}/{window}"),
            BodyRow::Lane { first, cells, .. } => lane(*first, *cells),
            BodyRow::Target { .. } => unreachable!("`plain` unwraps targets"),
        })
        .collect()
}

/// A row without the target it may be.
fn plain(row: &BodyRow) -> &BodyRow {
    match row {
        BodyRow::Target { row, .. } => plain(row),
        row => row,
    }
}

/// What a row is a target of.
fn target(row: &BodyRow) -> Option<&Hit> {
    match row {
        BodyRow::Target { hit, .. } => Some(hit),
        _ => None,
    }
}

/// The Subagents section of `list`, `cols` wide, at [`NOW`].
fn subs_of(list: Vec<Subagent>, cols: u16, expanded: bool) -> Option<Body> {
    sections::subagents(&with_subagents(list), (cols, NOW), expanded)
}

/// A lane of 34 cells as drawn: two blanks, then `·` with `cells` of `━` from `first`.
fn lane(first: u16, cells: u16) -> String {
    let (first, cells) = (usize::from(first), usize::from(cells));
    format!(
        "  {}{}{}",
        "·".repeat(first),
        "━".repeat(cells),
        "·".repeat(34usize.saturating_sub(first + cells))
    )
}

fn with_subagents(list: Vec<Subagent>) -> AgentInfo {
    AgentInfo {
        subagents: Some(list),
        ..AgentInfo::default()
    }
}

#[test]
fn the_subagents_section_has_three_rows_each_newest_first_and_no_tally() {
    let body = subs_of(screen_subagents(), 36, false).unwrap();
    // Newest first, each keeping its number; title, details, then lane. The axis is the
    // first start to now (two run): 1000 s over the lane's 34 cells.
    assert_eq!(
        texts(&body),
        [
            "@ 3: Explore the layout code | 0:42".to_string(),
            "  Explore · Haiku 5.5".into(),
            lane(32, 2),
            "@ 2: Build sub-spec 01 | 3:05".into(),
            "  worker · Sonnet 5.5 · medium | 41K".into(),
            lane(27, 7),
            "@ 1: Review TUI redesign spec | 12:16".into(),
            // 28 cells for it beside its tokens: the model is cut from its left.
            "  spec-reviewer…pus 5.5 · high | 89K".into(),
            lane(0, 25),
        ]
    );
    // Every row of a subagent is a target of its id.
    for (i, id) in [(0, "a3"), (1, "a3"), (2, "a3"), (8, "a1")] {
        assert_eq!(
            target(&body.rows[i]),
            Some(&Hit::Subagent(id.into())),
            "row {i}"
        );
    }
    // The marks and their colours: running, the spinner; done `✓` in ok; the spans in the
    // mark's colour.
    let BodyRow::Text { left, ticks, .. } = plain(&body.rows[3]) else {
        panic!()
    };
    assert_eq!(
        left[0],
        Piece::spinner(Tone::Accent),
        "the sidebar's loader"
    );
    assert_eq!(*ticks, Ticks::EverySecond, "a running clock ticks");
    let BodyRow::Lane { tone, .. } = plain(&body.rows[8]) else {
        panic!()
    };
    assert_eq!(*tone, Tone::Ok);
    let BodyRow::Lane { tone, .. } = plain(&body.rows[5]) else {
        panic!()
    };
    assert_eq!(
        *tone,
        Tone::Accent,
        "a running one's span in its mark's colour"
    );
}

#[test]
fn failed_and_stopped_subagents_have_their_marks() {
    let list = vec![
        sub(1, SubagentStatus::Failed, 60, Some(30)),
        sub(2, SubagentStatus::Stopped, 50, Some(40)),
        sub(3, SubagentStatus::Done, 40, Some(10)),
    ];
    let body = subs_of(list, 60, false).unwrap();
    let rows = texts(&body);
    // Newest first. No title nor agent: `subagent`; no details: two rows each.
    assert_eq!(rows[0], "@ 3: subagent | 0:30");
    assert_eq!(rows[2], "@ 2: subagent | 0:10");
    assert_eq!(rows[4], "@ 1: subagent | 0:30");
    let BodyRow::Text { left, ticks, .. } = plain(&body.rows[4]) else {
        panic!()
    };
    assert_eq!(
        (left[0].mark, left[0].tone),
        (Some(Mark::Cross), Tone::Error)
    );
    assert_eq!(*ticks, Ticks::Never, "nothing runs: nothing ticks");
    let BodyRow::Text { left, .. } = plain(&body.rows[2]) else {
        panic!()
    };
    assert_eq!(
        (left[0].mark, left[0].tone),
        (Some(Mark::Stop), Tone::Muted)
    );
    // No subagent: no section.
    assert_eq!(subs_of(Vec::new(), 36, false), None);
    assert_eq!(
        sections::subagents(&AgentInfo::default(), (36, NOW), false),
        None
    );
}

#[test]
fn the_timeline_spans_the_axis_and_a_zero_length_span_has_one_cell() {
    let axis = (1000, 2000);
    assert_eq!(sections::span_cells((1000, 2000), axis, 34), (0, 34));
    assert_eq!(sections::span_cells((1000, 1000), axis, 34), (0, 1));
    assert_eq!(sections::span_cells((2000, 2000), axis, 34), (33, 1));
    assert_eq!(sections::span_cells((1500, 2000), axis, 34), (17, 17));
    // An axis of no length (everything started now) puts every span at its start.
    assert_eq!(sections::span_cells((1000, 1000), (1000, 1000), 34), (0, 1));
    assert_eq!(sections::span_cells((0, 0), axis, 0), (0, 0));
}

#[test]
fn a_long_detail_row_cuts_the_model_from_the_left_then_its_end() {
    let mut s = sub(1, SubagentStatus::Done, 10, Some(5));
    s.agent = Some("spec-reviewer".into());
    s.model = Some("Opus 5.5".into());
    s.effort = Some("high".into());
    s.tokens = Some(199_000);
    assert_eq!(
        sections::details(&s, 40).as_deref(),
        Some("spec-reviewer · Opus 5.5 · high")
    );
    // The Screen's row: 28 cells, the model with its `·` cut from the left.
    assert_eq!(
        sections::details(&s, 28).as_deref(),
        Some("spec-reviewer…pus 5.5 · high")
    );
    // The model down to `…` and one cell, then the row cut at its end.
    assert_eq!(
        sections::details(&s, 22).as_deref(),
        Some("spec-reviewer…5 · high")
    );
    assert_eq!(sections::details(&s, 12).as_deref(), Some("spec-review…"));
    s.agent = None;
    s.model = None;
    s.effort = None;
    s.tokens = None;
    assert_eq!(sections::details(&s, 34), None);
}

#[test]
fn clocks_are_minutes_and_seconds_then_hours() {
    assert_eq!(sections::clock(0), "0:00");
    assert_eq!(sections::clock(42_999), "0:42");
    assert_eq!(sections::clock(736_000), "12:16");
    assert_eq!(sections::clock(3_600_000), "1:00:00");
    assert_eq!(sections::clock(3_723_000), "1:02:03");
}

#[test]
fn the_short_list_is_the_7_newest_and_the_full_one_ends_with_show_less() {
    let mut list: Vec<Subagent> = (0..14)
        .map(|n| sub(n, SubagentStatus::Done, 100 - n as u64, Some(10)))
        .collect();
    list[13].depth = 1;
    list[13].agent = Some("nested".into());
    let short = subs_of(list.clone(), 36, false).unwrap();
    let rows = texts(&short);
    // The 7 newest (14 to 8), two rows each but the nested one's three, and `7 more…` from
    // the third cell in accent.
    assert_eq!(rows.len(), 7 * 2 + 1 + 1);
    assert_eq!(rows[0], "@ 14: nested | 1:17");
    assert_eq!(rows[1], "  nested", "no indent for depth");
    assert!(rows[2].starts_with("  ·"), "{}", rows[2]);
    assert!(rows[3].starts_with("@ 13: subagent"), "{}", rows[3]);
    assert!(rows[rows.len() - 3].starts_with("@ 8: subagent"));
    assert_eq!(rows.last().map(String::as_str), Some("  7 more…"));
    let more = short.rows.last().unwrap();
    assert_eq!(target(more), Some(&Hit::More));
    let BodyRow::Text { left, .. } = plain(more) else {
        panic!()
    };
    assert_eq!(left[1].tone, Tone::Accent);
    // The full list: all 14, newest first, then `show less`.
    let full = subs_of(list.clone(), 36, true).unwrap();
    let rows = texts(&full);
    assert_eq!(rows.len(), 14 * 2 + 1 + 1);
    assert!(rows[rows.len() - 3].starts_with("@ 1: subagent"));
    assert_eq!(rows.last().map(String::as_str), Some("  show less"));
    assert_eq!(target(full.rows.last().unwrap()), Some(&Hit::Less));
    // Seven or fewer: no `more…` and no `show less`, either way.
    list.truncate(7);
    for expanded in [false, true] {
        let rows = texts(&subs_of(list.clone(), 36, expanded).unwrap());
        assert_eq!(rows.len(), 7 * 2);
        assert!(
            rows.iter()
                .all(|r| !r.contains("more…") && !r.contains("less"))
        );
    }
}

#[test]
fn more_than_7_running_shows_every_running_one() {
    let mut list: Vec<Subagent> = (0..12)
        .map(|n| sub(n, SubagentStatus::Done, 100, Some(90)))
        .collect();
    // 9 running among them, the first two before every done one.
    for i in [0, 1, 3, 5, 7, 8, 9, 10, 11] {
        list[i].status = SubagentStatus::Running;
        list[i].ended_ms = None;
    }
    let rows = texts(&subs_of(list, 36, false).unwrap());
    let numbers: Vec<&str> = rows
        .iter()
        .filter_map(|r| r.strip_prefix("@ ")?.split(':').next())
        .collect();
    assert_eq!(numbers, ["12", "11", "10", "9", "8", "6", "4", "2", "1"]);
    assert_eq!(rows.last().map(String::as_str), Some("  3 more…"));
}

#[test]
fn a_running_subagent_keeps_the_clock_ticking_while_its_column_shows() {
    let mut a = filled(app((160, 30), AgentKind::Claude));
    render(&a);
    assert!(!a.columns.clock_seen.get());
    let mut running = sub(1, SubagentStatus::Running, 5, None);
    running.started_ms = super::unix_ms() - 5000;
    info(&mut a, with_subagents(vec![running]), None);
    render(&a);
    assert!(a.columns.clock_seen.get());
    let rows = column_rows(&a);
    assert_eq!(rows[1], "▼ Subagents");
    assert!(rows[2].contains("1: subagent"), "{}", rows[2]);
    // Folded, nothing of it shows: no clock is seen.
    a.columns.clock_seen.set(false);
    a.columns.toggle(T, Section::Subagents);
    render(&a);
    assert!(!a.columns.clock_seen.get());
}

#[test]
fn a_countdown_redraws_when_its_text_changes() {
    let mut a = filled(app((160, 30), AgentKind::Antigravity));
    // The frame's time: 3 h 0 m 25 s before the reset, `resets in 3h 0m` until 25 s pass.
    a.columns.drawn_ms.set(NOW);
    let reset = NOW + 3 * 3_600_000 + 25_000;
    info(
        &mut a,
        reported(None, Some(vec![meter("7d", 10.0, Some(reset), None)])),
        None,
    );
    render(&a);
    assert_eq!(column_rows(&a)[6], "resets in 3h 0m");
    assert_eq!(a.columns.countdown_in.get(), Some(25_001));
    assert!(!a.columns.clock_seen.get());
    // The `<1m` row goes when the reset passes.
    a.columns.countdown_in.set(None);
    a.columns.drawn_ms.set(reset - 30_000);
    render(&a);
    assert_eq!(column_rows(&a)[6], "resets in <1m");
    assert_eq!(a.columns.countdown_in.get(), Some(30_001));
    // The timer: at the countdown's change, and brought forward by a running clock.
    let started = Instant::now();
    let mut c = Columns::default();
    c.countdown_in.set(Some(25_001));
    c.arm_clock(started, started + Duration::from_secs(5));
    assert_eq!(
        c.clock_at,
        Some(started + Duration::from_secs(5) + Duration::from_millis(25_001))
    );
    c.clock_seen.set(true);
    c.arm_clock(started, started + Duration::from_secs(5));
    assert_eq!(c.clock_at, Some(started + Duration::from_secs(6)));
    assert!(c.tick_clock(started, started + Duration::from_secs(6)));
    // Nothing that moves on screen: the timer stops.
    c.clock_seen.set(false);
    c.countdown_in.set(None);
    assert!(!c.tick_clock(started, started + Duration::from_secs(7)));
    assert_eq!(c.clock_at, None);
    // Claude Code's own words do not move: no countdown.
    let mut b = filled(app((160, 30), AgentKind::Claude));
    info(&mut b, reported(None, Some(subscription())), None);
    render(&b);
    assert_eq!(b.columns.countdown_in.get(), None);
}

#[test]
fn a_running_subagent_has_the_spinner_and_its_clock_from_its_latest_start() {
    let mut a = filled(app((160, 30), AgentKind::OpenCode));
    // Resumed 2 s ago after a first run long before: the clock reads its latest run only.
    let mut running = sub(1, SubagentStatus::Running, 2, None);
    running.title = Some("Resumed".into());
    a.columns.drawn_ms.set(NOW);
    info(&mut a, with_subagents(vec![running]), None);
    render(&a);
    assert!(a.columns.clock_seen.get());
    let rows = column_rows(&a);
    // The sidebar's loader for a working agent, drawn by the sidebar's own slot: its glyph
    // frames and a blank here, in the sidebar's colour for it (`accent`).
    assert_eq!(rows[2], format!("⠋ 1: Resumed{}0:02", " ".repeat(20)));
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(122, 2)].fg, a.surface().accent());
    assert_eq!(buf[(123, 2)].symbol(), " ", "a blank after the mark");
    let slot = |a: &App| {
        let style = ratatui::style::Style::new();
        crate::sidebar::icon_slot(a, Icon::Spinner, style).0
    };
    a.spin = 2;
    assert!(column_rows(&a)[2].starts_with("⠹ 1: Resumed"));
    // In every tier, the same slot as the sidebar's.
    for tier in [crate::tier::Tier::Nerd, crate::tier::Tier::Image] {
        a.tier = tier;
        a.spin_frame = 4;
        let (_, buf, _) = render(&a);
        let drawn = format!("{}{}", buf[(122, 2)].symbol(), buf[(123, 2)].symbol());
        assert_eq!(drawn, slot(&a), "{tier:?}");
    }
}

#[test]
fn the_spinner_turns_only_while_a_running_subagents_row_is_drawn() {
    // An idle Claude Code: the view does not spin.
    let mut a = filled(app((160, 30), AgentKind::Claude));
    let arm = |a: &mut App| {
        a.spin_at = None;
        a.spinner_seen.set(false);
        a.columns.spinning.set(false);
        render(a);
        a.arm_spinner(a.started);
        a.spin_at.is_some()
    };
    let mut done = sub(1, SubagentStatus::Done, 9, Some(5));
    info(&mut a, with_subagents(vec![done.clone()]), None);
    assert!(!arm(&mut a), "no running subagent");
    done.status = SubagentStatus::Running;
    done.ended_ms = None;
    info(&mut a, with_subagents(vec![done]), None);
    assert!(arm(&mut a), "a running subagent's row is drawn");
    // Its timer moves the frame and goes on while the row shows.
    let at = a.spin_at.unwrap();
    let spin = a.spin;
    a.tick(at);
    assert_eq!(a.spin, spin.wrapping_add(1));
    // Folded, the row is not drawn: nothing turns.
    a.columns.toggle(T, Section::Subagents);
    assert!(!arm(&mut a));
    a.columns.toggle(T, Section::Subagents);
    assert!(arm(&mut a));
}

#[test]
fn the_subagents_start_on_the_row_after_the_header() {
    let list = vec![
        sub(1, SubagentStatus::Failed, 60, Some(30)),
        sub(2, SubagentStatus::Stopped, 50, Some(40)),
        sub(3, SubagentStatus::Done, 40, Some(10)),
    ];
    for kind in [
        AgentKind::Antigravity,
        AgentKind::Claude,
        AgentKind::OpenCode,
    ] {
        let mut a = filled(app((160, 50), kind));
        info(&mut a, with_subagents(list.clone()), None);
        let rows = column_rows(&a);
        assert_eq!(rows[1], "▼ Subagents");
        assert!(rows[2].starts_with("✓ 3: subagent"), "{kind:?} {}", rows[2]);
        assert!(rows.iter().all(|r| !r.contains(" run ·")), "no tally");
    }
}

#[test]
fn a_shrinking_content_clamps_the_scroll_so_it_does_not_jump_back() {
    let mut a = reference_app(true, true);
    for _ in 0..40 {
        assert!(run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 130, 20)]).is_empty());
    }
    let end = a.columns.scrolled(T);
    assert!(end > 10);
    // Subagents folded: the content fits, the stored scroll is clamped by the next layout.
    a.columns.toggle(T, Section::Subagents);
    render(&a);
    assert_eq!(a.columns.scrolled(T), 0);
    // Opened again, it starts from the top, not from where it was.
    a.columns.toggle(T, Section::Subagents);
    render(&a);
    assert_eq!(a.columns.scrolled(T), 0);
    assert_eq!(column_rows(&a)[3], "▼ Context");
    // A shorter info clamps it the same way.
    for _ in 0..40 {
        assert!(run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 130, 20)]).is_empty());
    }
    let mut shorter = reference();
    if let Some(list) = &mut shorter.subagents {
        list.truncate(10);
    }
    info(&mut a, shorter, None);
    render(&a);
    let clamped = a.columns.scrolled(T);
    assert!(clamped < end, "{clamped} < {end}");
    info(&mut a, reference(), None);
    render(&a);
    assert_eq!(a.columns.scrolled(T), clamped);
}

#[test]
fn lanes_share_one_axis_and_depth_indents_nothing() {
    let mut top = sub(1, SubagentStatus::Done, 100, Some(50));
    top.title = Some("top".into());
    let mut nested = sub(2, SubagentStatus::Done, 100, Some(50));
    nested.depth = 1;
    nested.title = Some("nested".into());
    let list = vec![top, nested, sub(3, SubagentStatus::Done, 50, Some(0))];
    let body = subs_of(list, 36, false).unwrap();
    let rows = texts(&body);
    // Newest first; no details, so a title and a lane each.
    assert_eq!(rows[2], "@ 2: nested | 0:50");
    assert_eq!(rows[4], "@ 1: top | 0:50");
    // The same span is the same cells; the axis ends with the last end: the first half.
    assert_eq!(rows[3], rows[5]);
    assert_eq!(rows[5], lane(0, 17));
    assert_eq!(rows[1], lane(17, 17));
}

#[test]
fn the_hit_test_lays_the_column_out_at_the_time_of_the_last_draw() {
    let mut a = filled(app((160, 30), AgentKind::Antigravity));
    let mut i = reported(None, Some(vec![meter("7d", 10.0, Some(1_000), None)]));
    i.subagents = Some(vec![sub(1, SubagentStatus::Done, 10, Some(5))]);
    info(&mut a, i, None);
    let view = a.mirror.active_panel().unwrap().terminals[0].clone();
    let column = Rect::new(120, 0, 40, 30);
    // Drawn before the reset passed: the Provider has its `resets in` row, and Subagents
    // starts a row lower than it does now.
    a.columns.drawn_ms.set(500);
    let then: Vec<_> = (0..14).map(|y| header_at(&a, &view, column, y)).collect();
    a.columns.drawn_ms.set(0);
    let now: Vec<_> = (0..14).map(|y| header_at(&a, &view, column, y)).collect();
    let row_of = |rows: &[Option<Section>]| {
        rows.iter()
            .position(|s| *s == Some(Section::Subagents))
            .unwrap()
    };
    assert_eq!(row_of(&then), row_of(&now) + 1);
}

#[test]
fn a_mark_that_does_not_fit_ends_the_row() {
    let a = filled(app((160, 30), AgentKind::Claude));
    let mut buf = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 10, 1));
    let left = [
        Piece::new("abcdefghi", Tone::Text),
        Piece::mark(Mark::Bullet, Tone::Ok),
        Piece::new("X", Tone::Text),
    ];
    put_row(
        &mut buf,
        &a,
        (0, 0),
        10,
        ratatui::style::Style::new(),
        &left,
        None,
    );
    assert_eq!(text(&buf, 0, 0, 10), "abcdefghi ");
}

// The reference look (DECK-59 sub-spec 07).

/// The info of sub-spec 07's Screen: a 1.0M window, three servers, Anthropic, and 19 done
/// subagents over 3400 s ending at `NOW`, the first two the Screen's.
fn reference() -> AgentInfo {
    use deck_core::agent_info::{McpServer, McpStatus};
    let t0 = NOW - 3_400_000;
    let done = |start_s: u64, end_s: u64| {
        let mut s = sub(0, SubagentStatus::Done, 0, None);
        s.started_ms = t0 + start_s * 1000;
        s.ended_ms = Some(t0 + end_s * 1000);
        s
    };
    let mut one = done(0, 89);
    one.title = Some("Deck agent data inventory".into());
    one.agent = Some("explorer".into());
    one.model = Some("Opus 5.5".into());
    one.effort = Some("high".into());
    one.tokens = Some(76_000);
    let mut two = done(600, 642);
    two.title = Some("Review agent-sidebar spec".into());
    two.agent = Some("spec-reviewer".into());
    two.model = Some("Opus 5.5".into());
    two.effort = Some("high".into());
    two.tokens = Some(199_000);
    let mut list = vec![one, two];
    list.extend((0..17).map(|k| done(1000 + k * 140, 1160 + k * 140)));
    for (n, s) in list.iter_mut().enumerate() {
        s.id = format!("r{}", n + 1);
    }
    let server = |name: &str| McpServer {
        name: name.into(),
        status: McpStatus::Connected,
    };
    AgentInfo {
        title: Some("DECK-59 agent sidebar spec workflow".into()),
        context: Some(Context {
            used: 463_000,
            window: 1_000_000,
        }),
        mcp: Some(vec![server("context7"), server("deepwiki"), server("grep")]),
        provider: Some(Provider {
            name: Some("Anthropic".into()),
            model: Some("Opus 5.5".into()),
            effort: Some("high".into()),
            id: None,
        }),
        subagents: Some(list),
        ..AgentInfo::default()
    }
}

/// An OpenCode column of 40 rows with [`reference`], MCP open, laid out at `NOW`, its
/// subagents' full list shown when `expanded`.
fn reference_app(filled_look: bool, expanded: bool) -> App {
    let mut a = app((160, 40), AgentKind::OpenCode);
    if filled_look {
        a = filled(a);
    }
    a.columns.drawn_ms.set(NOW);
    info(&mut a, reference(), None);
    a.columns.toggle(T, Section::Mcp);
    a.columns.set_expanded(T, expanded);
    a
}

/// Scrolls the column to its end with the wheel.
fn scroll_to_end(a: &mut App) {
    for _ in 0..40 {
        assert!(run(a, &[mouse(ct::MouseEventKind::ScrollDown, 130, 20)]).is_empty());
    }
}

#[test]
fn the_filled_column_is_the_screen_cell_for_cell() {
    let a = reference_app(true, false);
    let rows = column_rows(&a);
    assert_eq!(
        &rows[1..18],
        [
            "DECK-59 agent sidebar spec workflow",
            "",
            "▼ Context",
            "46.3%                    463K / 1.0M",
            "████████████████░░░░░░░░░░░░░░░░░░░░",
            "",
            "▼ MCP",
            "• context7                 Connected",
            "• deepwiki                 Connected",
            "• grep                     Connected",
            "",
            "▼ Provider Anthropic",
            "Opus 5.5 · high",
            "",
            "▼ Subagents",
            // No tally: the newest first, on the axis of the 7 shown.
            "✓ 19: subagent                  2:40",
            "  ····························━━━━━━",
        ]
    );
    // The short list: the 7 newest, 19 to 13, then `12 more…`.
    assert!(rows[28].starts_with("✓ 13: subagent"), "{rows:?}");
    assert_eq!(rows[30], "  12 more…");
    let (_, buf, _) = render(&a);
    let (muted, border) = (a.surface().muted(), color(a.theme.border));
    let ok = color(a.theme.ok);
    let reset = ratatui::style::Color::Reset;
    // Headers: the caret and the bold name in the text colour; the provider's name muted.
    assert_eq!((buf[(122, 7)].fg, buf[(124, 7)].fg), (reset, reset));
    assert!(buf[(124, 7)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(133, 12)].fg, muted);
    // MCP: the dot in its colour, the name bold, the status muted.
    assert_eq!(buf[(122, 8)].fg, ok);
    assert!(buf[(124, 8)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(149, 8)].fg, muted);
    // A subagent: the mark in its colour and a blank, the title in the text colour, the
    // clock muted; the lane's dots in `border` and its span in the mark's colour.
    assert_eq!(buf[(122, 16)].fg, ok);
    assert_eq!(buf[(123, 16)].symbol(), " ");
    assert_eq!(buf[(124, 16)].fg, reset);
    assert_eq!(buf[(157, 16)].fg, muted);
    assert_eq!((buf[(124, 17)].symbol(), buf[(124, 17)].fg), ("·", border));
    assert_eq!((buf[(152, 17)].symbol(), buf[(152, 17)].fg), ("━", ok));
    // `more…` from the third cell, in accent.
    assert_eq!(text(&buf, 124, 30, 8), "12 more…");
    assert_eq!(buf[(124, 30)].fg, a.surface().accent());
}

#[test]
fn more_and_show_less_switch_the_list_per_terminal_without_focusing_it() {
    let mut a = reference_app(true, false);
    let click = |a: &mut App, y| {
        let down = left(ct::MouseEventKind::Down, 126, y);
        let up = left(ct::MouseEventKind::Up, 126, y);
        run(a, &[down, up])
    };
    // The pointer on `12 more…`: its hit, and its row lit.
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 30)]);
    assert_eq!(a.columns.hover, Some((T, Hit::More)));
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(121, 30)].bg, ELEMENT);
    // A subagent's row is its id, lit in an OpenCode terminal (a click opens it), with its
    // other rows.
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 16)]);
    assert_eq!(a.columns.hover, Some((T, Hit::Subagent("r19".into()))));
    let (_, buf, _) = render(&a);
    assert_eq!((buf[(121, 16)].bg, buf[(121, 17)].bg), (ELEMENT, ELEMENT));
    assert_eq!(buf[(121, 15)].bg, PANEL);
    // The click shows the full list, and focuses nothing.
    assert!(click(&mut a, 30).is_empty());
    assert!(a.columns.expanded(T));
    // Scrolled to the end, folded MCP or not, `show less` is where it is drawn.
    a.columns.toggle(T, Section::Mcp);
    scroll_to_end(&mut a);
    let rows = column_rows(&a);
    assert_eq!(rows[38], "  show less");
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, 38)]);
    assert_eq!(a.columns.hover, Some((T, Hit::Less)));
    assert!(click(&mut a, 38).is_empty());
    assert!(!a.columns.expanded(T));
    assert!(column_rows(&a).iter().any(|r| r == "  12 more…"));
    // Expanded again, the choice stays while the subagents do; a new session (no
    // subagents) goes back to the short list.
    a.columns.set_expanded(T, true);
    info(&mut a, reference(), None);
    assert!(a.columns.expanded(T));
    let mut new_session = reference();
    new_session.subagents = None;
    info(&mut a, new_session, None);
    assert!(!a.columns.expanded(T));
    // A new agent session in the view resets it too, even when the throttled info that
    // reaches the client already has the new session's subagents (no empty one between).
    let session = |a: &mut App, id: &str| {
        edit(a, |t| {
            t.agent.as_mut().unwrap().session_id = Some(id.into())
        });
    };
    session(&mut a, "s1");
    a.columns.set_expanded(T, true);
    info(&mut a, reference(), None);
    session(&mut a, "s1");
    assert!(a.columns.expanded(T), "the same session keeps it");
    session(&mut a, "s2");
    info(&mut a, reference(), None);
    assert!(!a.columns.expanded(T));
    // Another terminal's choice is its own.
    a.columns.set_expanded(TerminalId(99), true);
    assert!(!a.columns.expanded(T));
}

#[test]
fn more_and_a_subagents_rows_in_an_unfocused_terminals_column_do_not_focus_it() {
    // OpenCode opens it through its plugin (sub-spec 09), Claude Code and Antigravity by
    // keys (sub-spec 10): the client sends the same action.
    for kind in [
        AgentKind::OpenCode,
        AgentKind::Claude,
        AgentKind::Antigravity,
    ] {
        unfocused_column_clicks(kind);
    }
}

fn unfocused_column_clicks(kind: AgentKind) {
    // Two terminals side by side in a wide window, the second focused: the first one's
    // column is an unfocused terminal's.
    let mut a = filled(app((300, 40), kind));
    let mut view = a.mirror.view().unwrap().clone();
    let panel = &mut view.projects[0].panels[0];
    let mut other = panel.terminals[0].clone();
    other.id = TerminalId(32);
    other.agent = None;
    other.hooked = false;
    panel.terminals.push(other);
    panel.focused_terminal = Some(TerminalId(32));
    a.on_server(ServerMsg::SessionView(view));
    a.columns.drawn_ms.set(NOW);
    info(&mut a, reference(), None);
    render(&a);
    let grid = crate::grid::Grid::of(&a).unwrap();
    let column = grid.column(0).expect("the first terminal's column");
    let rect = Rect::new(column.x, column.y, column.width, column.height);
    let view = a.mirror.active_panel().unwrap().terminals[0].clone();
    let row_of = |a: &App, want: &Hit| {
        (rect.y..rect.y + rect.height)
            .find(|&y| hit_at(a, &view, rect, y).as_ref() == Some(want))
            .unwrap()
    };
    let x = rect.x + 6;
    let click = |a: &mut App, y| {
        let down = left(ct::MouseEventKind::Down, x, y);
        let up = left(ct::MouseEventKind::Up, x, y);
        run(a, &[down, up])
    };
    let more = row_of(&a, &Hit::More);
    assert!(click(&mut a, more).is_empty(), "no focus");
    assert!(a.columns.expanded(T));
    for _ in 0..40 {
        let wheel = mouse(ct::MouseEventKind::ScrollDown, x, rect.y + 10);
        assert!(run(&mut a, &[wheel]).is_empty());
    }
    let less = row_of(&a, &Hit::Less);
    assert!(click(&mut a, less).is_empty(), "no focus");
    assert!(!a.columns.expanded(T));
    // A click on each of a subagent's three rows (title, details, lane) asks to open it,
    // with its id, and focuses nothing: the first one, at the full list's end.
    let more = row_of(&a, &Hit::More);
    assert!(click(&mut a, more).is_empty());
    for _ in 0..40 {
        let wheel = mouse(ct::MouseEventKind::ScrollDown, x, rect.y + 10);
        assert!(run(&mut a, &[wheel]).is_empty());
    }
    let id = "r1".to_string();
    let rows: Vec<u16> = (rect.y..rect.y + rect.height)
        .filter(|&y| hit_at(&a, &view, rect, y) == Some(Hit::Subagent(id.clone())))
        .collect();
    assert_eq!(rows.len(), 3, "{rows:?}");
    for y in rows {
        assert_eq!(
            click(&mut a, y),
            [action(Act::OpenSubagent {
                terminal: T,
                id: id.clone()
            })],
            "row {y}"
        );
    }
}

#[test]
fn claude_code_and_antigravity_subagent_rows_light_up_and_ask_to_open_it() {
    for kind in [AgentKind::Claude, AgentKind::Antigravity] {
        let mut a = filled(app((160, 40), kind));
        a.columns.drawn_ms.set(NOW);
        let mut s = sub(1, SubagentStatus::Done, 30, Some(10));
        s.agent = Some("worker".into());
        info(&mut a, with_subagents(vec![s]), None);
        let rows = column_rows(&a);
        let y = rows.iter().position(|r| r.starts_with("✓ 1: ")).unwrap() as u16;
        run(&mut a, &[mouse(ct::MouseEventKind::Moved, 130, y)]);
        assert_eq!(a.columns.hover, Some((T, Hit::Subagent("a1".into()))));
        assert_eq!(render(&a).1[(121, y)].bg, ELEMENT, "{kind:?} lit");
        let down = left(ct::MouseEventKind::Down, 126, y);
        let up = left(ct::MouseEventKind::Up, 126, y);
        assert_eq!(
            run(&mut a, &[down, up]),
            [action(Act::OpenSubagent {
                terminal: T,
                id: "a1".into()
            })],
            "{kind:?}"
        );
    }
}

#[test]
fn the_full_list_ends_as_the_screen_does() {
    let mut a = reference_app(true, true);
    scroll_to_end(&mut a);
    let rows = column_rows(&a);
    // Sub-spec 08's Screen, the full list's last rows: subagent 1 last, its title, its
    // details, its lane, then `show less`.
    assert_eq!(
        &rows[32..39],
        [
            "✓ 2: Review agent-sidebar sp…   0:42",
            "  spec-reviewer…pus 5.5 · high  199K",
            "  ······━···························",
            "✓ 1: Deck agent data invento…   1:29",
            "  explorer · Opus 5.5 · high     76K",
            "  ━·································",
            "  show less",
        ]
    );
    // The details and the tokens muted, `show less` in accent.
    let (_, buf, _) = render(&a);
    let muted = a.surface().muted();
    assert_eq!((buf[(124, 36)].fg, buf[(157, 36)].fg), (muted, muted));
    assert_eq!(buf[(124, 38)].fg, a.surface().accent());
}

#[test]
fn the_bordered_column_has_the_same_rows_one_cell_narrower() {
    let mut a = reference_app(false, true);
    let rows = column_rows(&a);
    assert_eq!(rows[3], "▼ Context");
    assert_eq!(rows[4], "46.3%                   463K / 1.0M");
    assert_eq!(rows[8], "• context7                Connected");
    assert_eq!(rows[12], "▼ Provider Anthropic");
    assert!(rows[16].starts_with("✓ 19: subagent"), "{}", rows[16]);
    scroll_to_end(&mut a);
    let rows = column_rows(&a);
    let end = rows.len() - 2;
    assert_eq!(rows[end - 3], "✓ 1: Deck agent data invent…   1:29");
    assert_eq!(rows[end - 2], "  explorer · Opus 5.5 · high    76K");
    assert_eq!(rows[end - 1], format!("  ━{}", "·".repeat(32)));
    assert_eq!(rows[end], "  show less");
    assert_eq!(rows[end - 5], "  spec-reviewer…us 5.5 · high  199K");
    // The wheel left the pointer on a subagent's rows, which are lit: off the column.
    run(&mut a, &[mouse(ct::MouseEventKind::Moved, 10, 10)]);
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(120, 17)].symbol(), "│");
    assert_eq!(buf[(130, 17)].bg, ratatui::style::Color::Reset);
}

#[test]
fn the_nerd_tier_keeps_one_cell_glyphs_and_their_blank() {
    let mut a = reference_app(true, false);
    a.tier = crate::tier::Tier::Nerd;
    let (_, buf, _) = render(&a);
    for (y, mark) in [(3, Mark::Open), (8, Mark::Bullet), (16, Mark::Tick)] {
        assert_eq!(buf[(122, y)].symbol(), icons::mark(mark, true), "row {y}");
        assert_eq!(buf[(123, y)].symbol(), " ", "row {y}");
    }
    assert_eq!(text(&buf, 124, 3, 7), "Context");
}

#[test]
fn the_wheel_scrolls_the_content_under_the_title_and_headers_still_fold() {
    let mut a = reference_app(true, true);
    let scrollbar = |a: &App| {
        let (_, buf, _) = render(a);
        (0..40)
            .filter(|&y| buf[(159, y)].symbol() == "┃")
            .collect::<Vec<u16>>()
    };
    // At the top: the thumb at the top of the scrolled rows (3 to 38).
    let thumb = scrollbar(&a);
    assert_eq!(thumb.first(), Some(&3), "{thumb:?}");
    assert!(thumb.len() < 36);
    // The wheel over the column reaches no program: nothing to send.
    let wheel = |a: &mut App, kind| assert!(run(a, &[mouse(kind, 130, 20)]).is_empty());
    // Up at the top: nothing moves.
    wheel(&mut a, ct::MouseEventKind::ScrollUp);
    assert_eq!(a.columns.scrolled(T), 0);
    // Down: 3 rows; the title and its blank stay, the folder row too.
    wheel(&mut a, ct::MouseEventKind::ScrollDown);
    assert_eq!(a.columns.scrolled(T), 3);
    let rows = column_rows(&a);
    assert_eq!(rows[1], "DECK-59 agent sidebar spec workflow");
    assert_eq!(rows[2], "");
    assert_eq!(rows[3], "", "the blank under Context's bar");
    assert_eq!(rows[4], "▼ MCP");
    assert_eq!(rows[39], "~/Projects/deck");
    assert!(scrollbar(&a).first() > Some(&3));
    // A click on the header where it shows now folds MCP.
    let down = left(ct::MouseEventKind::Down, 126, 4);
    let up = left(ct::MouseEventKind::Up, 126, 4);
    assert!(run(&mut a, &[down, up]).is_empty());
    assert!(a.columns.folded(T, Section::Mcp));
    assert_eq!(column_rows(&a)[4], "▶ MCP");
    // Down to the end and past it: `show less` is the last row above the folder.
    for _ in 0..40 {
        wheel(&mut a, ct::MouseEventKind::ScrollDown);
    }
    let end = a.columns.scrolled(T);
    wheel(&mut a, ct::MouseEventKind::ScrollDown);
    assert_eq!(a.columns.scrolled(T), end);
    let rows = column_rows(&a);
    assert!(rows[35].starts_with("✓ 1: Deck agent"), "{rows:?}");
    assert_eq!(rows[38], "  show less", "{rows:?}");
    assert_eq!(scrollbar(&a).last(), Some(&38));
    // Its scroll is the terminal's own, forgotten with it.
    a.columns.retain(|_| false);
    assert_eq!(a.columns.scrolled(T), 0);
}
