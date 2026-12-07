//! Agent glyphs: the sidebar's status column, the terminal titles and the spinner's timing.

use std::path::PathBuf;
use std::time::Duration;

use deck_core::agents::{AgentKind, AgentSource, AgentState, AgentStatus};
use deck_core::config::Config;
use deck_core::model::{SessionView, TerminalId};
use deck_core::protocol::ServerMsg;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

use crate::agent::{self, SPIN_EVERY};
use crate::app::App;
use crate::draw::{color, draw};
use crate::mirror::tests::{frame, mockup, panel};

fn state(kind: AgentKind, status: AgentStatus) -> AgentState {
    AgentState {
        kind,
        status,
        source: AgentSource::Hooks,
        session_id: None,
        first_prompt: None,
        since: Duration::ZERO,
        activity: None,
    }
}

fn set_kind(view: &mut SessionView, terminal: u64, kind: AgentKind, status: AgentStatus) {
    let found = view
        .projects
        .iter_mut()
        .flat_map(|p| &mut p.panels)
        .flat_map(|p| &mut p.terminals)
        .find(|t| t.id == TerminalId(terminal))
        .unwrap();
    found.agent = Some(state(kind, status));
}

fn set(view: &mut SessionView, terminal: u64, status: AgentStatus) {
    set_kind(view, terminal, AgentKind::Claude, status);
}

fn app_with(view: SessionView) -> App {
    let mut app =
        App::new(&Config::default(), (100, 24), &[]).with_dirs(PathBuf::from("/work/proj"), None);
    app.on_server(ServerMsg::SessionView(view));
    if let Some(t) = app.mirror.focused_id() {
        let mut f = frame(true, (40, 10), vec![]);
        f.terminal = t;
        app.on_server(ServerMsg::Frame(f));
    }
    app
}

fn render(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn row(buf: &Buffer, y: u16) -> String {
    (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
}

/// The mockup with an agent in each of its first four panels.
fn mixed() -> SessionView {
    let mut view = mockup();
    set(&mut view, 31, AgentStatus::Working);
    set(&mut view, 41, AgentStatus::Waiting);
    set(&mut view, 51, AgentStatus::Idle);
    set(&mut view, 61, AgentStatus::Quiet);
    view
}

#[test]
fn the_sidebar_status_column_shows_each_panels_glyph() {
    let a = app_with(mixed());
    let buf = render(&a);
    let side = |y| row(&buf, y).chars().take(28).collect::<String>();
    // The list starts on row 3 with the space, under the padding row, the header and its
    // blank row; a gap row (10) and the `budget` space (11) come before `api`.
    assert_eq!(side(4), "  ✻  editor              ⠋  ");
    assert_eq!(side(5), "     working                ");
    assert_eq!(side(6), "  ✻  claude              !  ");
    assert_eq!(side(7), "     needs you              ");
    assert_eq!(side(8), "  ✻  tests               ●  ");
    assert_eq!(side(9), "     ready                  ");
    assert_eq!(side(10), " ".repeat(28));
    assert_eq!(side(12), "  ✻  api                 ○  ");
    assert_eq!(side(13), "     quiet                  ");
    // Roles: waiting is a bold warning, idle is ok, quiet is muted; working is the accent, but
    // on the reversed band of the active row it keeps the row's text colour.
    let theme = &a.theme;
    assert_eq!(buf[(25, 4)].fg, buf[(5, 4)].fg);
    assert_eq!(buf[(25, 6)].fg, color(theme.warning));
    assert!(buf[(25, 6)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(25, 8)].fg, color(theme.ok));
    assert_eq!(buf[(25, 12)].fg, color(theme.muted));
    // The line under a waiting agent is a warning, the others' are muted.
    assert_eq!(buf[(5, 7)].fg, color(theme.warning));
    assert_eq!(buf[(5, 9)].fg, color(theme.muted));
}

#[test]
fn a_panel_shows_its_most_urgent_terminal() {
    use AgentStatus::{Active, Idle, Quiet, Waiting, Working};
    let mut p = panel(3, "mixed", 4);
    assert_eq!(agent::panel_status(&p), AgentStatus::None);
    for (t, status) in p.terminals.iter_mut().zip([Quiet, Idle, Quiet, Idle]) {
        t.agent = Some(state(AgentKind::OpenCode, status));
    }
    assert_eq!(agent::panel_status(&p), Idle);
    p.terminals[2].agent = Some(state(AgentKind::OpenCode, Active));
    assert_eq!(agent::panel_status(&p), Active);
    p.terminals[1].agent = Some(state(AgentKind::OpenCode, Working));
    assert_eq!(agent::panel_status(&p), Working);
    p.terminals[0].agent = Some(state(AgentKind::OpenCode, Waiting));
    assert_eq!(agent::panel_status(&p), Waiting);
}

#[test]
fn a_grid_title_carries_the_glyph_and_the_kind() {
    let mut view = mockup();
    view.projects[0].panels[0] = panel(3, "editor", 2);
    set(&mut view, 31, AgentStatus::Waiting);
    let a = app_with(view);
    let buf = render(&a);
    // The title rows are the grid's first row, the panel area's first.
    let top = row(&buf, 0);
    // The title row: the number, the agent's icon, its kind and the name, and the status
    // mark in the slot that ends two columns before the gap.
    assert!(top.contains("─ 1 ✻  claude · sh ─"), "{top}");
    assert!(top.contains("─ ! ──│"), "{top}");
    // The other terminal, after the two gap columns, has its program's icon and no mark,
    // and ends the row.
    assert!(
        top.ends_with(&format!("│ ─ 2 ❯  sh {}", "─".repeat(25))),
        "{top}"
    );
    let at = top.chars().position(|c| c == '!').unwrap();
    assert!(
        buf[(u16::try_from(at).unwrap(), 0)]
            .modifier
            .contains(Modifier::BOLD)
    );
}

#[test]
fn an_antigravity_grid_title_has_its_icon_its_kind_and_the_status_slot() {
    let mut view = mockup();
    view.projects[0].panels[0] = panel(3, "editor", 2);
    set_kind(&mut view, 31, AgentKind::Antigravity, AgentStatus::Working);
    let mut a = app_with(view);
    a.spin = 2;
    let top = row(&render(&a), 0);
    // The agent's icon is beside the name; the status slot at the right holds the spinner.
    assert!(top.contains("─ 1 ✦  antigravity · sh ─"), "{top}");
    assert!(top.contains("─ ⠹ ──│"), "{top}");
}

#[test]
fn a_grid_title_has_a_two_cell_status_slot_in_every_tier() {
    use crate::tier::Tier;
    for (tier, mark) in [
        (Tier::Unicode, "!"),
        (Tier::Nerd, "\u{f06a}"),
        (Tier::Image, "\u{f06a}"),
    ] {
        let mut view = mockup();
        view.projects[0].panels[0] = panel(3, "editor", 2);
        set(&mut view, 31, AgentStatus::Waiting);
        let mut a = app_with(view);
        a.tier = tier;
        let top = row(&render(&a), 0);
        // The mark and a blank, then the two columns that end the title row, then the gap.
        assert!(top.contains(&format!("─ {mark} ──│")), "{tier:?} {top}");
        assert!(top.contains("  claude · sh ─"), "{tier:?} {top}");
    }
}

#[test]
fn in_the_image_tier_a_grid_title_of_an_idle_agent_holds_a_placeholder_pair() {
    use crate::tier::Tier;
    let mut view = mockup();
    view.projects[0].panels[0] = panel(3, "editor", 2);
    set(&mut view, 31, AgentStatus::Idle);
    let mut a = app_with(view);
    a.truecolor = true;
    a.tier = Tier::Image;
    a.images = Some(crate::graphics::Images::new(None, None, [None; 16]));
    let mut sink = Vec::new();
    a.send_images(&mut sink).unwrap();
    assert!(!sink.is_empty());
    let buf = render(&a);
    // Terminal 1's title row is row 0, columns 31 to 62 (the panel area starts at 29, then
    // the two gap columns beside the sidebar): the agent's icon is the two placeholder cells
    // at 35 and 36, and the status mark's the two at 59 and 60, each with a blank before it.
    // Terminal 2's starts at column 65, with its program's icon at 69 and 70.
    // The panel area's cells only: the sidebar's own row has icons too.
    let pairs: Vec<u16> = (29..buf.area.width)
        .filter(|&x| buf[(x, 0)].symbol() == "\u{10EEEE}\u{0305}\u{0305}")
        .collect();
    assert_eq!(pairs, [35, 59, 69], "{}", row(&buf, 0));
    for x in pairs {
        assert_eq!(buf[(x - 1, 0)].symbol(), " ");
        assert_eq!(buf[(x + 1, 0)].symbol(), "\u{10EEEE}\u{0305}\u{030D}");
        // The image cells have the row's background.
        assert_eq!(buf[(x, 0)].bg, buf[(x - 1, 0)].bg);
    }
    assert_ne!(buf[(35, 0)].fg, buf[(59, 0)].fg, "two images");
    assert!(row(&buf, 0).contains("claude · sh "), "{}", row(&buf, 0));
    // The same in the filled look, on the focused row's `element` shade.
    a.outer = crate::surface::Outer::new(
        Some((0xcd, 0xd6, 0xf4)),
        Some((0x1e, 0x1e, 0x2e)),
        [None; 16],
    );
    assert!(a.filled());
    let mut sink = Vec::new();
    a.send_images(&mut sink).unwrap();
    let buf = render(&a);
    let element = ratatui::style::Color::Rgb(0x2d, 0x2e, 0x3f);
    for x in [35, 36, 59, 60] {
        assert!(buf[(x, 0)].symbol().starts_with('\u{10EEEE}'), "{x}");
        assert_eq!(buf[(x, 0)].bg, element, "column {x}");
    }
}

#[test]
fn a_cut_grid_title_keeps_its_status_mark_and_the_rows_end() {
    let mut view = mockup();
    view.projects[0].panels[0] = panel(3, "editor", 2);
    for t in &mut view.projects[0].panels[0].terminals {
        t.title = Some("a very long title that cannot fit in a narrow grid cell".into());
    }
    set(&mut view, 31, AgentStatus::Waiting);
    let a = app_with(view);
    let buf = render(&a);
    let top = row(&buf, 0);
    // Terminal 1: cut before its mark. Terminal 2: cut before the row's last two columns,
    // which end the window's row.
    assert!(top.contains("… ! ──│"), "{top}");
    assert!(top.ends_with("… ─"), "{top}");
}

#[test]
fn the_spinner_advances_every_100_ms_and_only_while_something_spins() {
    let mut a = app_with(mockup());
    a.take_dirty();
    assert_eq!(a.wake_deadline(), None, "no timer while nothing spins");

    a.on_server(ServerMsg::SessionView({
        let mut v = mockup();
        set(&mut v, 31, AgentStatus::Working);
        v
    }));
    a.take_dirty();
    let at = a.wake_deadline().expect("a timer for the spinner");
    a.tick(at - Duration::from_millis(1));
    assert!(!a.take_dirty());
    // `editor` is on row 4.
    assert_eq!(row(&render(&a), 4).chars().nth(25), Some('⠋'));

    a.tick(at);
    assert!(a.take_dirty());
    assert_eq!(row(&render(&a), 4).chars().nth(25), Some('⠙'));
    assert_eq!(a.wake_deadline(), Some(at + SPIN_EVERY));

    // The agent finished: the last tick stops the timer.
    a.on_server(ServerMsg::SessionView({
        let mut v = mockup();
        set(&mut v, 31, AgentStatus::Idle);
        v
    }));
    a.tick(at + SPIN_EVERY);
    assert_eq!(a.wake_deadline(), None);
    assert!(a.take_dirty());
    a.tick(at + SPIN_EVERY * 2);
    assert!(!a.take_dirty());
}

#[test]
fn a_process_detected_agent_spins_in_the_accent_colour() {
    let mut view = mockup();
    set(&mut view, 31, AgentStatus::Active);
    let a = app_with(view);
    let buf = render(&a);
    assert_eq!(buf[(25, 4)].symbol(), "⠋");
    // The active row has the reversed band: the glyph keeps the row's text colour.
    assert_eq!(buf[(25, 4)].fg, buf[(5, 4)].fg);
    assert!(a.wake_deadline().is_some());
}

fn set_busy(view: &mut SessionView, terminal: u64) {
    let found = view
        .projects
        .iter_mut()
        .flat_map(|p| &mut p.panels)
        .flat_map(|p| &mut p.terminals)
        .find(|t| t.id == TerminalId(terminal))
        .unwrap();
    found.busy = true;
}

#[test]
fn a_running_command_spins_in_the_muted_colour() {
    let mut view = mockup();
    set_busy(&mut view, 51);
    let a = app_with(view);
    let buf = render(&a);
    // `tests` is on row 6.
    assert_eq!(buf[(25, 6)].symbol(), "⠋");
    assert_eq!(buf[(25, 6)].fg, color(a.theme.muted));
    assert!(a.wake_deadline().is_some(), "the spinner's timer runs");
}

#[test]
fn a_panel_shows_a_running_command_before_an_idle_or_quiet_agent() {
    let theme = deck_core::theme::Theme::default();
    let icon = |p: &deck_core::model::PanelView| agent::panel_icon(p, &theme).map(|(i, _)| i);
    let mut p = panel(3, "mixed", 2);
    assert_eq!(icon(&p), None);
    p.terminals[1].busy = true;
    assert_eq!(icon(&p), Some(deck_core::icons::Icon::Spinner));
    p.terminals[0].agent = Some(state(AgentKind::OpenCode, AgentStatus::Idle));
    assert_eq!(icon(&p), Some(deck_core::icons::Icon::Spinner));
    p.terminals[0].agent = Some(state(AgentKind::OpenCode, AgentStatus::Waiting));
    assert_eq!(icon(&p), Some(deck_core::icons::Icon::Waiting));
}

#[test]
fn an_unseen_panel_is_bold_with_the_glyph_after_its_name() {
    let mut view = mockup();
    set(&mut view, 41, AgentStatus::Waiting);
    view.projects[0].panels[1].unseen = true;
    let a = app_with(view);
    let buf = render(&a);
    let side = |y| row(&buf, y).chars().take(28).collect::<String>();
    assert_eq!(side(5), "  ✻  claude •            !  ");
    assert_eq!(side(6), "     needs you              ");
    assert_eq!(side(7), "  ❯  tests                  ");
    for x in 5..11 {
        assert!(buf[(x, 5)].modifier.contains(Modifier::BOLD), "{x}");
    }
    assert!(!buf[(5, 7)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(12, 5)].fg, color(a.theme.accent));
    assert_eq!(buf[(13, 5)].symbol(), " ");
}

#[test]
fn a_collapsed_project_counts_its_waiting_panels() {
    let mut view = mockup();
    // `dotfiles` is collapsed with panels 9 and 10.
    set(&mut view, 91, AgentStatus::Waiting);
    set(&mut view, 101, AgentStatus::Working);
    let a = app_with(view);
    let buf = render(&a);
    // The fourth space, after three gap rows: row 14.
    let line = row(&buf, 14).chars().take(28).collect::<String>();
    assert!(line.starts_with("  dotfiles !1"), "{line}");
    assert!(line.ends_with("2 ▸  "), "{line}");
    let at = u16::try_from(line.chars().position(|c| c == '!').unwrap()).unwrap();
    assert_eq!(buf[(at, 14)].fg, color(a.theme.warning));
    // An expanded project shows the panels' own glyphs instead.
    let mut view = mockup();
    set(&mut view, 41, AgentStatus::Waiting);
    let buf = render(&app_with(view));
    assert!(row(&buf, 3).starts_with("  terminal-multiplexer"));
    assert!(!row(&buf, 3).contains("!1"));
}
