//! The sidebar, prompts, confirmations and help, through the client's state machine and
//! the drawing, on the mockup session.

use std::path::PathBuf;
use std::time::Instant;

use deck_core::action::{Action as Act, ActionError};
use deck_core::config::Config;
use deck_core::model::{PanelId, ProjectId, SessionView, TerminalId};
use deck_core::protocol::{ClientMsg, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event as ct;
use ratatui::style::{Color, Modifier};

use crate::app::{App, Out};
use crate::draw::draw;
use crate::mirror::tests::{frame, mockup, no_sidebar, panel, project};
use crate::modal::Modal;
use crate::sidebar::{Row, Sel, rows};

fn app_at(config: &Config, size: (u16, u16), view: SessionView) -> App {
    let mut app = App::new(config, size, &[])
        .with_dirs(PathBuf::from("/work/proj"), Some(PathBuf::from("/home/me")));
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

fn key(code: ct::KeyCode) -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(code, ct::KeyModifiers::NONE))
}

fn ch(c: char) -> ct::Event {
    let mods = if c.is_uppercase() {
        ct::KeyModifiers::SHIFT
    } else {
        ct::KeyModifiers::NONE
    };
    ct::Event::Key(ct::KeyEvent::new(ct::KeyCode::Char(c), mods))
}

fn prefix() -> ct::Event {
    ct::Event::Key(ct::KeyEvent::new(
        ct::KeyCode::Char(' '),
        ct::KeyModifiers::ALT,
    ))
}

/// Runs the events and returns everything they asked for.
fn run(a: &mut App, events: &[ct::Event]) -> Vec<Out> {
    let now = Instant::now();
    events
        .iter()
        .flat_map(|e| a.on_event(e.clone(), now))
        .collect()
}

fn typed(a: &mut App, text: &str) -> Vec<Out> {
    let events: Vec<_> = text.chars().map(ch).collect();
    run(a, &events)
}

/// The prefix, then `c`.
fn pfx(a: &mut App, c: char) -> Vec<Out> {
    run(a, &[prefix(), ch(c)])
}

/// Applies a config that sets `close_space = "Q"`, the key it had before it lost its default.
fn bind_close_space_to_q(a: &mut App) {
    let config = Config::parse("[keys]\nclose_space = \"Q\"").unwrap().config;
    a.on_server(ServerMsg::Config(Box::new(config)));
}

fn action(a: Act) -> Out {
    Out::Send(ClientMsg::Action(a))
}

fn mouse(kind: ct::MouseEventKind, column: u16, row: u16) -> ct::Event {
    ct::Event::Mouse(ct::MouseEvent {
        kind,
        column,
        row,
        modifiers: ct::KeyModifiers::NONE,
    })
}

fn click(column: u16, row: u16) -> ct::Event {
    mouse(ct::MouseEventKind::Down(ct::MouseButton::Left), column, row)
}

fn lift(column: u16, row: u16) -> ct::Event {
    mouse(ct::MouseEventKind::Up(ct::MouseButton::Left), column, row)
}

fn screen(a: &App) -> (Terminal<TestBackend>, Vec<String>) {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    let buf = t.backend().buffer();
    let rows = (0..buf.area.height)
        .map(|y| {
            (0..buf.area.width)
                .map(|x| buf[(x, y)].symbol())
                .collect::<String>()
        })
        .collect();
    (t, rows)
}

fn pad(text: &str, width: usize) -> String {
    format!("{text}{}", " ".repeat(width - text.chars().count()))
}

fn prefix_label() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌥Space"
    } else {
        "M-Space"
    }
}

#[test]
fn the_sidebar_shows_the_session_projects_and_panels() {
    let a = app();
    let (t, rows) = screen(&a);
    let side: Vec<String> = rows.iter().map(|r| r.chars().take(29).collect()).collect();
    let blank = format!("{}│", pad("", 28));
    // The padding row, the header and the blank row under it; one blank row between two
    // spaces (the default `sidebar_space_gap`).
    assert_eq!(side[0], blank);
    assert_eq!(
        side[1],
        format!("{}│", pad("  «  main      +  New space ", 28))
    );
    assert_eq!(side[2], blank);
    assert_eq!(
        side[3],
        format!("{}│", pad("  terminal-multiplexer   ▾", 28))
    );
    assert_eq!(side[4], format!("{}│", pad("  ❯  editor", 28)));
    assert_eq!(side[5], format!("{}│", pad("  ❯  claude", 28)));
    assert_eq!(side[6], format!("{}│", pad("  ❯  tests", 28)));
    assert_eq!(side[7], blank);
    assert_eq!(
        side[8],
        format!("{}│", pad("  budget                 ▾", 28))
    );
    assert_eq!(side[9], format!("{}│", pad("  ❯  api", 28)));
    assert_eq!(side[10], blank);
    assert_eq!(
        side[11],
        format!("{}│", pad("  empty                  ▾", 28))
    );
    assert_eq!(side[12], format!("{}│", pad("    no panels", 28)));
    assert_eq!(side[13], blank);
    assert_eq!(
        side[14],
        format!("{}│", pad("  dotfiles             2 ▸", 28))
    );
    for (y, row) in side.iter().enumerate().take(22).skip(15) {
        assert_eq!(*row, blank, "row {y}");
    }
    // The panel area is the rest: the terminal from column 29 on, with no border.
    assert_eq!(rows[0].chars().count(), 100);
    assert!(!rows.iter().any(|r| r.contains('╭') || r.contains('╰')));
    // The row before last is the sidebar's bottom bar, and the last one its padding.
    assert!(rows[22].starts_with("  +  New "), "{}", rows[22]);
    assert_eq!(side[23], blank);
    assert!(!rows[22].contains("detach"), "{}", rows[22]);
    assert!(!rows[23].contains("detach"), "{}", rows[23]);
    let buf = t.backend().buffer();
    // Styles: header and the active project bold, the active panel a bold band of the
    // selection colours (reversed here), `no panels` and the count muted.
    assert!(buf[(5, 1)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(5, 1)].fg, Color::Blue);
    assert!(buf[(2, 3)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(2, 8)].modifier.contains(Modifier::BOLD));
    for x in [0, 3, 27] {
        assert!(buf[(x, 4)].modifier.contains(Modifier::REVERSED), "{x}");
    }
    assert!(buf[(5, 4)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(28, 4)].modifier.contains(Modifier::REVERSED));
    assert!(!buf[(3, 5)].modifier.contains(Modifier::REVERSED));
    assert_eq!(buf[(3, 5)].fg, Color::Reset);
    assert_eq!(buf[(4, 12)].fg, Color::DarkGray);
    assert_eq!(buf[(23, 14)].fg, Color::DarkGray);
    assert_eq!(buf[(25, 14)].fg, Color::DarkGray);
    assert_eq!(buf[(28, 6)].symbol(), "│");
    // Nothing is reversed outside the sidebar focus.
    assert!(!buf[(3, 5)].modifier.contains(Modifier::REVERSED));
    // The padding rows have the sidebar's background and nothing else.
    for y in [0, 23] {
        for x in 0..28 {
            assert_eq!(buf[(x, y)].symbol(), " ", "({x}, {y})");
            assert_eq!(buf[(x, y)].bg, buf[(x, 2)].bg, "({x}, {y})");
            assert!(buf[(x, y)].modifier.is_empty(), "({x}, {y})");
        }
    }
}

#[test]
fn long_names_end_in_an_ellipsis_and_a_grid_panel_has_no_count() {
    let mut view = mockup();
    view.projects[0].name = "a-very-long-project-name-indeed".into();
    view.projects[0].panels[1].name = "a-very-long-panel-name-indeed-too".into();
    let mut extra = view.projects[0].panels[0].terminals[0].clone();
    extra.id = TerminalId(99);
    view.projects[0].panels[1].terminals.push(extra);
    let a = app_at(&Config::default(), (100, 24), view);
    let (_, rows) = screen(&a);
    assert_eq!(
        rows[3].chars().take(29).collect::<String>(),
        format!("{}│", pad("  a-very-long-project-n… ▾", 28))
    );
    // The panel row of a panel with two terminals has no count.
    assert_eq!(
        rows[5].chars().take(29).collect::<String>(),
        format!("{}│", pad("  ◫  a-very-long-panel-nam…", 28))
    );
}

#[test]
fn sidebar_focus_selects_with_reversed_and_shows_the_hints() {
    let mut a2 = app();
    run(&mut a2, &[prefix(), key(ct::KeyCode::Tab)]);
    assert!(a2.sidebar_focus);
    assert_eq!(a2.selection, Some(Sel::Panel(ProjectId(1), PanelId(3))));
    run(&mut a2, &[ch('j')]);
    assert_eq!(a2.selection, Some(Sel::Panel(ProjectId(1), PanelId(4))));
    let (t, rows) = screen(&a2);
    let buf = t.backend().buffer();
    assert!(buf[(5, 5)].modifier.contains(Modifier::REVERSED));
    assert!(buf[(28 - 1, 5)].modifier.contains(Modifier::REVERSED));
    assert!(!buf[(5, 4)].modifier.contains(Modifier::REVERSED));
    // The floating bar, centered in the panel area, cuts the hints to fit.
    assert!(rows[23].contains(" SIDEBAR  ↑↓ move"), "{}", rows[23]);
    assert!(rows[23].contains("…"), "{}", rows[23]);
    // Keys do not reach the terminal while the sidebar has them.
    let outs = run(&mut a2, &[ch('x'), ch('z')]);
    assert!(
        outs.iter()
            .all(|o| !matches!(o, Out::Send(ClientMsg::Input { .. })))
    );
}

#[test]
fn sidebar_keys_navigate_open_fold_and_act() {
    let mut a = app();
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    // Up/Down and k/j clamp at the ends.
    run(&mut a, &[key(ct::KeyCode::Up), ch('k'), ch('k'), ch('k')]);
    assert_eq!(a.selection, Some(Sel::Project(ProjectId(1))));
    run(&mut a, &[key(ct::KeyCode::Down), ch('j'), ch('j')]);
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(1), PanelId(5))));
    // Enter on a panel focuses it and hands the keyboard back.
    assert_eq!(
        run(&mut a, &[key(ct::KeyCode::Enter)]),
        [action(Act::FocusPanel { panel: PanelId(5) })]
    );
    assert!(!a.sidebar_focus);

    // Collapse and expand: `h` and `l` on a panel act on its project and move the selection.
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    assert_eq!(
        run(&mut a, &[ch('h')]),
        [action(Act::SetProjectCollapsed {
            project: ProjectId(1),
            collapsed: true
        })]
    );
    assert_eq!(a.selection, Some(Sel::Project(ProjectId(1))));
    // `l` on an expanded project and `h` on a collapsed one change nothing.
    assert!(run(&mut a, &[ch('l')]).is_empty());
    typed(&mut a, "jjjjjjj");
    assert_eq!(a.selection, Some(Sel::Project(ProjectId(8))));
    assert!(run(&mut a, &[key(ct::KeyCode::Left)]).is_empty());
    assert_eq!(
        run(&mut a, &[key(ct::KeyCode::Right)]),
        [action(Act::SetProjectCollapsed {
            project: ProjectId(8),
            collapsed: false
        })]
    );
    // Enter on a project row toggles its collapse.
    assert_eq!(
        run(&mut a, &[key(ct::KeyCode::Enter)]),
        [action(Act::SetProjectCollapsed {
            project: ProjectId(8),
            collapsed: false
        })]
    );
    // `c` is a new panel in the selected project; `o` a new project.
    assert_eq!(
        run(&mut a, &[ch('c')]),
        [action(Act::NewPanel {
            project: ProjectId(8),
            name: None
        })]
    );
    // The old letters `n`, `P` and `R` do nothing there.
    for old in ['n', 'P', 'R'] {
        assert!(run(&mut a, &[ch(old)]).is_empty(), "{old}");
        assert!(
            a.dirs.is_none() && a.modal.is_none() && a.menu.is_none(),
            "{old}"
        );
        assert!(a.sidebar_focus, "{old}");
    }
    run(&mut a, &[ch('o')]);
    assert!(a.dirs.is_some());
    run(&mut a, &[key(ct::KeyCode::Esc)]);
    assert!(a.dirs.is_none() && a.modal.is_none() && a.sidebar_focus);
    // Esc and Tab hand the keyboard back.
    run(&mut a, &[key(ct::KeyCode::Esc)]);
    assert!(!a.sidebar_focus);
    run(
        &mut a,
        &[prefix(), key(ct::KeyCode::Tab), key(ct::KeyCode::Tab)],
    );
    assert!(!a.sidebar_focus);
}

#[test]
fn sidebar_rename_and_close_act_on_the_selected_row() {
    let mut a = app();
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab), ch('j')]);
    run(&mut a, &[ch('r')]);
    let Some(Modal::Prompt(p)) = &a.modal else {
        panic!("{:?}", a.modal)
    };
    assert_eq!(
        (p.label(), p.editor.text()),
        ("Rename panel:", "claude".to_string())
    );
    run(&mut a, &[key(ct::KeyCode::Esc), ch('x')]);
    let Some(Modal::Confirm(c)) = &a.modal else {
        panic!("{:?}", a.modal)
    };
    assert_eq!(c.question, "Close panel \"claude\" and its terminal?");
    run(&mut a, &[ch('n'), ch('k'), ch('k'), ch('r')]);
    let Some(Modal::Prompt(p)) = &a.modal else {
        panic!("{:?}", a.modal)
    };
    assert_eq!(
        (p.label(), p.editor.text()),
        ("Rename space:", "terminal-multiplexer".to_string())
    );
}

#[test]
fn prefix_bindings_drive_panels() {
    let mut a = app();
    assert_eq!(
        pfx(&mut a, 'c'),
        [action(Act::NewPanel {
            project: ProjectId(1),
            name: None
        })]
    );
    assert_eq!(pfx(&mut a, 'n'), [action(Act::CyclePanel { delta: 1 })]);
    assert_eq!(pfx(&mut a, 'p'), [action(Act::CyclePanel { delta: -1 })]);
    assert_eq!(
        pfx(&mut a, '2'),
        [action(Act::FocusPanel { panel: PanelId(4) })]
    );
    assert!(pfx(&mut a, '9').is_empty());
}

#[test]
fn renaming_a_panel_prompts_prefilled_and_an_error_reopens_the_prompt() {
    let mut a = app();
    assert!(pfx(&mut a, 'r').is_empty());
    let (_, rows) = screen(&a);
    // The dialog of the bordered look: the title, the field, a blank row and the button.
    assert!(rows[7].contains("│   Rename panel "), "{}", rows[7]);
    assert!(rows[7].contains(" esc   │"), "{}", rows[7]);
    assert!(rows[9].contains("│     editor "), "{}", rows[9]);
    assert!(rows[11].contains(" Save    │"), "{}", rows[11]);
    // Ctrl+u clears; Enter submits an empty name; the daemon refuses.
    let ctrl_u = ct::Event::Key(ct::KeyEvent::new(
        ct::KeyCode::Char('u'),
        ct::KeyModifiers::CONTROL,
    ));
    let outs = run(&mut a, &[ctrl_u, key(ct::KeyCode::Enter)]);
    assert_eq!(
        outs,
        [action(Act::RenamePanel {
            panel: PanelId(3),
            name: String::new()
        })]
    );
    assert!(a.modal.is_none());
    a.on_server(ServerMsg::ActionResult(Err(ActionError::EmptyName)));
    assert_eq!(a.flash().unwrap().text, "name must not be empty");
    assert!(a.flash_error());
    let (t, rows) = screen(&a);
    // The prompt is back, empty as it was sent, with the reason on the row under its field.
    assert!(matches!(&a.modal, Some(Modal::Prompt(p)) if p.editor.text().is_empty()));
    assert!(rows[7].contains("│   Rename panel "), "{}", rows[7]);
    assert!(
        rows[10].contains("│   name must not be empty"),
        "{}",
        rows[10]
    );
    assert!(rows[12].contains(" Save    │"), "{}", rows[12]);
    let at = rows[10].split("name must").next().unwrap().chars().count();
    let red = t.backend().buffer()[(u16::try_from(at).unwrap(), 10)].fg;
    assert_eq!(red, Color::Red);
    // The floating bar does not repeat it.
    assert!(!rows[23].contains("name must not"), "{}", rows[23]);
    // Typing again and saving: success closes it for good.
    typed(&mut a, "docs");
    let outs = run(&mut a, &[key(ct::KeyCode::Enter)]);
    assert_eq!(
        outs,
        [action(Act::RenamePanel {
            panel: PanelId(3),
            name: "docs".into()
        })]
    );
    a.on_server(ServerMsg::ActionResult(Ok(())));
    assert!(a.modal.is_none());
    assert!(a.pending.is_empty());
}

#[test]
fn the_prompt_edits_pastes_and_takes_the_prefix_as_text() {
    let mut a = app();
    pfx(&mut a, 'r');
    run(
        &mut a,
        &[
            key(ct::KeyCode::Home),
            key(ct::KeyCode::Delete),
            key(ct::KeyCode::Right),
        ],
    );
    typed(&mut a, "X");
    run(
        &mut a,
        &[key(ct::KeyCode::Left), key(ct::KeyCode::Backspace)],
    );
    // The prefix inserts nothing and arms nothing.
    assert!(run(&mut a, &[prefix()]).is_empty());
    assert!(!a.armed);
    a.on_event(ct::Event::Paste("a\nb".into()), Instant::now());
    let Some(Modal::Prompt(p)) = &a.modal else {
        panic!()
    };
    assert_eq!(p.editor.text(), "abXitor");
}

#[test]
fn a_new_project_opens_the_picker_and_enter_creates_it_in_the_start_directory() {
    let mut a = app();
    pfx(&mut a, 'o');
    assert!(a.modal.is_none());
    let dirs = a.dirs.as_ref().expect("the directory picker");
    assert_eq!(
        (dirs.cwd.as_path(), dirs.highlight.as_deref()),
        (
            std::path::Path::new("/work"),
            Some(std::ffi::OsStr::new("proj"))
        )
    );
    // Enter at once does what Enter, Enter did before.
    let outs = run(&mut a, &[key(ct::KeyCode::Enter)]);
    assert_eq!(
        outs,
        [action(Act::NewProject {
            name: "proj".into(),
            root: "/work/proj".into()
        })]
    );
    assert!(a.dirs.is_none());
    // A refusal is an error toast; nothing reopens.
    a.on_server(ServerMsg::ActionResult(Err(ActionError::NotADirectory(
        "/work/proj".into(),
    ))));
    assert!(a.modal.is_none() && a.dirs.is_none());
    assert_eq!(a.flash().unwrap().text, "\"/work/proj\" is not a directory");
    assert!(a.flash_error());
}

#[test]
fn closing_asks_first_and_y_or_enter_on_the_action_confirms() {
    let mut a = app();
    pfx(&mut a, 'X');
    let (t, rows) = screen(&a);
    assert!(rows[7].contains("│   Close panel "), "{}", rows[7]);
    assert!(
        rows[9].contains("│   Close panel \"editor\" and its terminal?"),
        "{}",
        rows[9]
    );
    assert!(rows[11].contains(" Cancel   Close    │"), "{}", rows[11]);
    // The question is muted; the bordered look's `muted` is bright black.
    let at = rows[9].split("Close").next().unwrap().chars().count();
    assert_eq!(
        t.backend().buffer()[(u16::try_from(at).unwrap(), 9)].fg,
        Color::DarkGray
    );
    // Other keys, the prefix and pastes are ignored.
    assert!(run(&mut a, &[ch('z'), key(ct::KeyCode::Up), prefix(), ch('d')]).is_empty());
    assert!(matches!(a.modal, Some(Modal::Confirm(_))));
    // Enter right after the dialog opened does nothing; a moment later it presses the
    // active button, which is the action when the dialog opens.
    assert!(run(&mut a, &[key(ct::KeyCode::Enter)]).is_empty());
    assert!(matches!(a.modal, Some(Modal::Confirm(_))));
    let later = Instant::now() + crate::modal::ENTER_DELAY;
    assert_eq!(
        a.on_event(key(ct::KeyCode::Enter), later),
        [action(Act::ClosePanel { panel: PanelId(3) })]
    );
    assert!(a.modal.is_none());
    a.on_server(ServerMsg::ActionResult(Ok(())));
    pfx(&mut a, 'X');
    assert!(run(&mut a, &[ch('n')]).is_empty());
    assert!(a.modal.is_none());
    pfx(&mut a, 'X');
    assert!(run(&mut a, &[key(ct::KeyCode::Esc)]).is_empty());
    assert!(a.modal.is_none());
    pfx(&mut a, 'X');
    assert_eq!(
        run(&mut a, &[ch('y')]),
        [action(Act::ClosePanel { panel: PanelId(3) })]
    );
    assert!(a.modal.is_none());

    // `close_space` has no default key; a config brings `Q` back.
    bind_close_space_to_q(&mut a);
    pfx(&mut a, 'Q');
    let Some(Modal::Confirm(c)) = &a.modal else {
        panic!()
    };
    assert_eq!(
        c.question,
        "Close space \"terminal-multiplexer\" and its 3 terminals?"
    );
    assert_eq!(
        run(&mut a, &[ch('y')]),
        [action(Act::CloseProject {
            project: ProjectId(1)
        })]
    );
}

#[test]
fn a_dialog_whose_target_goes_away_closes_with_a_flash() {
    let mut a = app();
    pfx(&mut a, 'r');
    let mut v = mockup();
    v.projects[0].panels.remove(0);
    v.projects[0].active_panel = Some(PanelId(4));
    v.active_panel = Some(PanelId(4));
    a.on_server(ServerMsg::SessionView(v));
    assert!(a.modal.is_none());
    assert_eq!(a.flash().unwrap().text, "panel \"editor\" was closed");

    let mut a = app();
    bind_close_space_to_q(&mut a);
    pfx(&mut a, 'Q');
    let mut v = mockup();
    v.projects.remove(0);
    v.active_project = Some(ProjectId(2));
    v.active_panel = Some(PanelId(6));
    a.on_server(ServerMsg::SessionView(v));
    assert!(a.modal.is_none());
    assert_eq!(
        a.flash().unwrap().text,
        "space \"terminal-multiplexer\" was closed"
    );

    // A dialog about something that is still there stays open.
    let mut a = app();
    pfx(&mut a, 'r');
    a.on_server(ServerMsg::SessionView(mockup()));
    assert!(a.modal.is_some());
}

#[test]
fn empty_states_and_typing_that_goes_nowhere() {
    let mut view = mockup();
    view.projects = vec![project(7, "empty", false, vec![])];
    view.active_project = Some(ProjectId(7));
    view.active_panel = None;
    let mut a = app_at(&Config::default(), (100, 24), view);
    let (_, rows) = screen(&a);
    let text = format!("No panels in empty — {} c to create one", prefix_label());
    assert!(rows[12].contains(&text), "{rows:#?}");
    assert!(!rows.iter().any(|r| r.contains('╭')));
    // Typing and pasting go nowhere, and are not kept for later either.
    assert!(run(&mut a, &[ch('a'), key(ct::KeyCode::Enter)]).is_empty());
    assert!(
        a.on_event(ct::Event::Paste("p".into()), Instant::now())
            .is_empty()
    );

    let mut view = mockup();
    view.projects.clear();
    view.active_project = None;
    view.active_panel = None;
    let a = app_at(&Config::default(), (100, 24), view);
    let (_, rows) = screen(&a);
    let text = format!("No spaces — {} o to add one", prefix_label());
    assert!(rows[12].contains(&text), "{rows:#?}");
}

#[test]
fn the_sidebar_hides_when_the_window_is_narrow_and_toggles_by_key() {
    let wide = |width| app_at(&Config::default(), (width, 24), mockup());
    // The sidebar narrows with the window (to the 20-column limit); under 41 columns it hides.
    assert_eq!(wide(49).viewport(), (20, 24));
    assert!(wide(48).sidebar_visible());
    assert_eq!(wide(48).sidebar_width, 27);
    assert_eq!(wide(48).viewport(), (20, 24));
    assert!(wide(41).sidebar_visible());
    assert!(!wide(40).sidebar_visible());
    assert_eq!(wide(40).viewport(), (40, 24));
    let wider = Config {
        sidebar_width: 60,
        ..Config::default()
    };
    assert!(app_at(&wider, (81, 24), mockup()).sidebar_visible());
    assert!(app_at(&wider, (80, 24), mockup()).sidebar_visible());

    let mut a = app();
    assert_eq!(a.viewport(), (71, 24));
    assert_eq!(
        pfx(&mut a, 'b'),
        [Out::Send(ClientMsg::Viewport {
            cols: 100,
            rows: 24,
            cell: None,
        })]
    );
    let (_, rows) = screen(&a);
    assert!(!rows[0].contains('│'), "{}", rows[0]);
    assert_eq!(
        pfx(&mut a, 'b'),
        [Out::Send(ClientMsg::Viewport {
            cols: 71,
            rows: 24,
            cell: None
        })]
    );
    // It reappears when the window grows again, and resizing sends the panel area.
    let mut a = app_at(&Config::default(), (100, 24), mockup());
    // Under 41 columns it hides; it comes back at the lower limit, and does not grow.
    let outs = run(&mut a, &[ct::Event::Resize(40, 24)]);
    assert_eq!(
        outs,
        [Out::Send(ClientMsg::Viewport {
            cols: 40,
            rows: 24,
            cell: None
        })]
    );
    assert!(!a.sidebar_visible());
    let outs = run(&mut a, &[ct::Event::Resize(100, 24)]);
    assert_eq!(
        outs,
        [Out::Send(ClientMsg::Viewport {
            cols: 79,
            rows: 24,
            cell: None
        })]
    );
    assert_eq!(a.sidebar_width, 20);
    // A hidden sidebar stays hidden when the window grows.
    let mut a = app_at(&Config::default(), (100, 24), mockup());
    pfx(&mut a, 'b');
    let outs = run(&mut a, &[ct::Event::Resize(120, 30)]);
    assert_eq!(
        outs,
        [Out::Send(ClientMsg::Viewport {
            cols: 120,
            rows: 30,
            cell: None,
        })]
    );
    // Hidden from the config.
    let a = app_at(&no_sidebar(), (100, 24), mockup());
    assert!(!a.sidebar_visible());
}

#[test]
fn clicks_focus_panels_and_fold_projects_and_the_wheel_scrolls() {
    let mut a = app();
    // Rows: padding 0, header 1, blank 2, project 3, editor 4, claude 5, tests 6, a gap 7,
    // budget 8, api 9, a gap 10, empty 11, `no panels` 12, a gap 13, dotfiles 14.
    assert_eq!(
        run(&mut a, &[click(5, 5), lift(5, 5)]),
        [action(Act::FocusPanel { panel: PanelId(4) })]
    );
    assert_eq!(
        run(&mut a, &[click(5, 3), lift(5, 3)]),
        [action(Act::SetProjectCollapsed {
            project: ProjectId(1),
            collapsed: true
        })]
    );
    assert_eq!(
        run(&mut a, &[click(5, 16), lift(5, 16)]),
        [] as [Out; 0],
        "past the last row"
    );
    // The collapsed project of the mockup opens on a click.
    assert_eq!(
        run(&mut a, &[click(5, 14), lift(5, 14)]),
        [action(Act::SetProjectCollapsed {
            project: ProjectId(8),
            collapsed: false
        })]
    );
    // The separator, the header, the blank row and `no panels` do nothing.
    assert!(
        run(
            &mut a,
            &[
                click(28, 5),
                lift(28, 5),
                click(5, 1),
                lift(5, 1),
                click(5, 2),
                lift(5, 2),
                click(5, 12),
                lift(5, 12)
            ]
        )
        .is_empty()
    );
    // Clicks are not sent to the terminal (it did not ask for the mouse anyway).
    assert!(run(&mut a, &[click(40, 4), lift(40, 4)]).is_empty());
}

/// The rows of the list in a window 24 rows tall: without the padding row, the header and the
/// blank row above it, and the blank row, the bar and the padding row under it.
const LIST_24: usize = 24 - 3 - 3;

fn many_panels() -> SessionView {
    let mut view = mockup();
    view.projects = vec![project(
        1,
        "big",
        false,
        (1..=30).map(|n| panel(n, &format!("p{n}"), 1)).collect(),
    )];
    view.active_project = Some(ProjectId(1));
    view.active_panel = Some(PanelId(1));
    view
}

#[test]
fn the_sidebar_scrolls_to_keep_the_active_panel_and_the_selection_visible() {
    let mut a = app_at(&Config::default(), (100, 24), many_panels());
    let (_, rows) = screen(&a);
    assert!(rows[4].starts_with("  ❯  p1"), "{}", rows[4]);
    // The active panel moves down the list.
    let mut view = many_panels();
    view.projects[0].active_panel = Some(PanelId(30));
    view.active_panel = Some(PanelId(30));
    a.on_server(ServerMsg::SessionView(view));
    let (_, rows) = screen(&a);
    let at = rows
        .iter()
        .position(|r| r.starts_with("  ❯  p30"))
        .unwrap_or_else(|| panic!("{rows:#?}"));
    // The list is rows 3 to 20: the blank row, the bar and the padding row are under it.
    assert_eq!(at, 20, "the last row of the list");
    assert!(rows[3].starts_with("  ❯  p13"), "{}", rows[3]);
    assert_eq!(rows[21][..28].trim(), "");
    assert!(rows[22].starts_with("  +  New "), "{}", rows[22]);
    assert_eq!(rows[23][..28].trim(), "");
    // The selection scrolls it back up.
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    for _ in 0..28 {
        run(&mut a, &[ch('k')]);
    }
    let (_, rows) = screen(&a);
    assert!(rows.iter().any(|r| r.starts_with("  ❯  p2 ")), "{rows:#?}");
    // The wheel scrolls by three rows and stops at the ends.
    run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 5, 5)]);
    let first = a.sidebar_offset;
    run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 5, 5)]);
    assert_eq!(a.sidebar_offset, first + 3);
    for _ in 0..20 {
        run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 5, 5)]);
    }
    assert_eq!(a.sidebar_offset, 31 - LIST_24);
    for _ in 0..20 {
        run(&mut a, &[mouse(ct::MouseEventKind::ScrollUp, 5, 5)]);
    }
    assert_eq!(a.sidebar_offset, 0);
}

#[test]
fn the_palette_takes_every_key_and_esc_clears_then_closes() {
    let mut a = app_at(&Config::default(), (100, 40), mockup());
    pfx(&mut a, '?');
    assert!(a.palette.is_some());
    let (_, rows) = screen(&a);
    let all = rows.join("\n");
    let p = prefix_label();
    for line in [
        "Search commands",
        "Suggested",
        "Session",
        "Panels",
        "Detach from the session",
        &format!("{p} d"),
        &format!("{p} s"),
        &format!("{p} S"),
        &format!("{p} u"),
    ] {
        assert!(all.contains(line), "{line:?} missing:\n{all}");
    }
    // Typing goes into the filter, the prefix key and `?` too; nothing reaches the terminal.
    assert!(run(&mut a, &[ch('x'), prefix(), ch('?')]).is_empty());
    let filter = a.palette.as_ref().unwrap().filter.text();
    assert!(
        filter.starts_with('x') && filter.ends_with('?'),
        "{filter:?}"
    );
    // Esc clears the filter, then closes.
    assert!(run(&mut a, &[key(ct::KeyCode::Esc)]).is_empty());
    assert_eq!(a.palette.as_ref().unwrap().filter.text(), "");
    run(&mut a, &[key(ct::KeyCode::Esc)]);
    assert!(a.palette.is_none());
}

#[test]
fn detach_works_in_sidebar_focus_and_scroll_mode_and_a_dialog_blocks_it() {
    let mut a = app();
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    let outs = pfx(&mut a, 'd');
    assert!(outs.contains(&Out::Send(ClientMsg::Detach)));

    let mut a = app();
    pfx(&mut a, 'v');
    assert_eq!(a.scroll_mode, Some(TerminalId(31)));
    let outs = pfx(&mut a, 'd');
    assert!(outs.contains(&Out::Send(ClientMsg::Detach)));

    // Entering the sidebar ends scroll mode.
    let mut a = app();
    pfx(&mut a, 'v');
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    assert_eq!(a.scroll_mode, None);
    assert!(a.sidebar_focus);
}

#[test]
fn sidebar_focus_ends_when_a_resize_hides_the_sidebar() {
    let mut a = app();
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    assert!(a.sidebar_focus);
    run(&mut a, &[ct::Event::Resize(40, 24)]);
    assert!(!a.sidebar_focus);
    run(&mut a, &[ct::Event::Resize(100, 24)]);
    assert!(!a.sidebar_focus);
}

#[test]
fn a_wheel_scrolled_list_stays_put_on_a_view_update_until_the_active_panel_moves() {
    let mut a = app_at(&Config::default(), (100, 24), many_panels());
    run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 5, 5)]);
    assert_eq!(a.sidebar_offset, 3);
    a.on_server(ServerMsg::SessionView(many_panels()));
    assert_eq!(a.sidebar_offset, 3);
    let mut view = many_panels();
    view.projects[0].active_panel = Some(PanelId(30));
    view.active_panel = Some(PanelId(30));
    a.on_server(ServerMsg::SessionView(view));
    assert_eq!(a.sidebar_offset, 31 - LIST_24);
}

#[test]
fn a_click_reaches_the_program_with_the_sidebar_taken_off() {
    use deck_core::protocol::Modes;
    let mut a = app();
    let mut f = frame(true, (40, 10), vec![]);
    f.terminal = a.mirror.focused_id().unwrap();
    f.modes = Modes(Modes::MOUSE_CLICK | Modes::SGR_MOUSE);
    a.on_server(ServerMsg::Frame(f));
    // Columns 29 and 30 are the first of the panel area, the gap beside the sidebar, and 31
    // and 32 the block's padding, over the padding row 0; (33, 1) is the terminal's cell
    // (0, 0), 1-based (1, 1).
    let outs = run(&mut a, &[click(33, 1)]);
    let [Out::Send(ClientMsg::Input { bytes, .. })] = outs.as_slice() else {
        panic!("{outs:?}")
    };
    assert_eq!(bytes, b"\x1b[<0;1;1M");
    // The padding column, the separator column and the sidebar are not the program's.
    assert!(run(&mut a, &[click(29, 0)]).is_empty());
    assert!(run(&mut a, &[click(28, 1), click(10, 1)]).len() <= 1);
    assert!(
        !run(&mut a, &[click(28, 1)])
            .iter()
            .any(|o| matches!(o, Out::Send(ClientMsg::Input { .. })))
    );
}

#[test]
fn toggling_a_sidebar_that_is_too_narrow_to_show_says_so() {
    let mut a = app_at(&Config::default(), (40, 24), mockup());
    a.sidebar_hidden = true;
    pfx(&mut a, 'b');
    assert!(!a.sidebar_hidden);
    assert_eq!(
        a.flash().unwrap().text,
        "sidebar hidden (window too narrow)"
    );
}

fn gap_config(gap: u8) -> Config {
    Config::parse(&format!("sidebar_space_gap = {gap}"))
        .unwrap()
        .config
}

fn kinds(rows: &[Row]) -> String {
    rows.iter()
        .map(|r| match r {
            Row::Project(_) => 'P',
            Row::Panel(..) => 'p',
            Row::Terminal(..) => 't',
            Row::Activity(_) => 'a',
            Row::NoPanels => 'n',
            Row::Gap => '_',
            Row::Rule => '-',
        })
        .collect()
}

#[test]
fn rows_put_the_gap_between_spaces_only() {
    let view = mockup();
    // Expanded, empty and collapsed spaces: P1 with 3 panels, P2 with 1, P7 empty, P8 folded.
    assert_eq!(kinds(&rows(&view, 0)), "PpppPpPnP");
    assert_eq!(kinds(&rows(&view, 1)), "Pppp_Pp_Pn_P");
    assert_eq!(kinds(&rows(&view, 3)), "Pppp___Pp___Pn___P");
    let mut one = mockup();
    one.projects.truncate(1);
    assert_eq!(kinds(&rows(&one, 3)), "Pppp");
    one.projects.clear();
    assert!(rows(&one, 3).is_empty());
}

#[test]
fn a_gap_row_draws_blank_and_does_not_hover_click_or_open_a_menu() {
    let mut a = app_at(&gap_config(1), (100, 24), mockup());
    let (_, screen_rows) = screen(&a);
    // Padding 0, header 1, blank 2, P1 3, editor 4, claude 5, tests 6, gap 7, P2 8.
    assert!(
        screen_rows[6].starts_with("  ❯  tests"),
        "{}",
        screen_rows[6]
    );
    assert_eq!(screen_rows[7][..28].trim(), "");
    assert!(screen_rows[8].contains("budget"), "{}", screen_rows[8]);
    assert!(screen_rows[11].contains("empty") && screen_rows[12].contains("no panels"));
    assert_eq!(screen_rows[13][..28].trim(), "");
    assert!(screen_rows[14].contains("dotfiles"), "{}", screen_rows[14]);
    assert_eq!(a.hover_at(5, 7), None);
    let outs = run(
        &mut a,
        &[
            mouse(ct::MouseEventKind::Moved, 5, 7),
            click(5, 7),
            lift(5, 7),
            mouse(ct::MouseEventKind::Down(ct::MouseButton::Right), 5, 7),
        ],
    );
    assert!(outs.is_empty(), "{outs:?}");
    assert!(a.context.is_none());
    assert_eq!(a.hover, None);
}

#[test]
fn the_selection_skips_gap_rows() {
    let mut a = app_at(&gap_config(2), (100, 24), mockup());
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(1), PanelId(3))));
    run(&mut a, &[ch('j'), ch('j')]);
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(1), PanelId(5))));
    run(&mut a, &[ch('j')]);
    assert_eq!(a.selection, Some(Sel::Project(ProjectId(2))));
    run(&mut a, &[ch('k')]);
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(1), PanelId(5))));
}

#[test]
fn gap_rows_count_for_scrolling() {
    let mut view = mockup();
    view.active_project = Some(ProjectId(2));
    view.active_panel = Some(PanelId(6));
    let a = app_at(&gap_config(3), (100, 12), view);
    // Rows: P1 e c t, 3 gaps, P2 (7), api (8); the list is 6 rows high.
    assert_eq!(a.sidebar_offset, 3);
    let (_, screen_rows) = screen(&a);
    assert!(
        screen_rows.iter().any(|r| r.contains("api")),
        "{screen_rows:#?}"
    );
}

#[test]
fn a_new_gap_redraws_and_keeps_the_offset_in_range() {
    // 12 rows: the list is 6 rows high.
    let mut a = app_at(&gap_config(3), (100, 12), mockup());
    a.sidebar_offset = 100;
    a.dirty = false;
    a.on_server(ServerMsg::Config(Box::new(gap_config(0))));
    assert!(a.dirty);
    assert!(a.sidebar_offset <= rows(&mockup(), 0).len() - 6);
}

#[test]
fn the_default_gap_is_one_row_and_every_gap_from_0_to_3_draws_that_many() {
    assert_eq!(
        kinds(&app().sidebar_rows()),
        kinds(&rows(&mockup(), 1)),
        "the default"
    );
    for gap in 0..=3u8 {
        let a = app_at(&gap_config(gap), (100, 30), mockup());
        let (_, screen_rows) = screen(&a);
        let at = |name: &str| {
            screen_rows
                .iter()
                .position(|r| r[..r.len().min(40)].contains(name))
                .unwrap_or_else(|| panic!("{name}: {screen_rows:#?}"))
        };
        let gap = usize::from(gap);
        // The first space is right under the header's blank row, whatever the gap.
        assert_eq!(at("terminal-multiplexer"), 3);
        assert_eq!(at("budget"), 7 + gap);
        assert_eq!(at(" empty "), 9 + 2 * gap);
        assert_eq!(at("dotfiles"), 11 + 3 * gap);
        for (y, row) in screen_rows.iter().enumerate().skip(7).take(gap) {
            assert_eq!(row[..28].trim(), "", "row {y}");
        }
    }
}

#[test]
fn the_padding_rows_do_not_hover_click_drag_or_open_a_menu() {
    let mut a = app();
    let right = ct::MouseEventKind::Down(ct::MouseButton::Right);
    // Row 0 is above the header, row 23 under the bottom bar; rows 2 and 21 are the blank rows
    // around the list.
    for y in [0, 2, 21, 23] {
        for x in [0, 2, 5, 20, 27] {
            assert_eq!(a.hover_at(x, y), None, "({x}, {y})");
            let outs = run(
                &mut a,
                &[
                    mouse(ct::MouseEventKind::Moved, x, y),
                    click(x, y),
                    lift(x, y),
                    mouse(right, x, y),
                ],
            );
            assert!(outs.is_empty(), "({x}, {y}): {outs:?}");
            assert_eq!(a.hover, None, "({x}, {y})");
            assert!(a.context.is_none() && a.menu.is_none(), "({x}, {y})");
            assert!(a.modal.is_none(), "({x}, {y})");
            assert!(a.row_press.is_none() && a.row_drag.is_none(), "({x}, {y})");
            assert!(a.chip_down.is_none(), "({x}, {y})");
        }
    }
    // The rows next to them still act: the header's chips on row 1, the bar's on row 22.
    assert_eq!(
        a.hover_at(2, 1),
        Some(crate::sidebar::Hover::CollapseSidebar)
    );
    assert_eq!(a.hover_at(20, 1), Some(crate::sidebar::Hover::NewProject));
    assert_eq!(a.hover_at(3, 22), Some(crate::sidebar::Hover::New));
    assert_eq!(a.hover_at(22, 22), Some(crate::sidebar::Hover::Restore));
    assert_eq!(
        a.hover_at(5, 3),
        Some(crate::sidebar::Hover::Row(Sel::Project(ProjectId(1))))
    );
    // A press on a chip released on the padding row next to it is no click.
    run(&mut a, &[click(3, 22), lift(3, 23)]);
    assert!(a.menu.is_none());
    run(&mut a, &[click(2, 1), lift(2, 0)]);
    assert!(!a.sidebar_collapsed);
}

#[test]
fn a_sidebar_under_ten_rows_has_no_bar_and_no_padding() {
    use crate::sidebar::Hover;
    // 9 rows: the header on row 0, the list from row 2 to the last row.
    let mut a = app_at(&gap_config(0), (100, 9), mockup());
    let (_, rows) = screen(&a);
    assert!(
        rows[0].starts_with("  «  main      +  New space │"),
        "{}",
        rows[0]
    );
    assert_eq!(rows[1][..28].trim(), "");
    assert!(
        rows[2].starts_with("  terminal-multiplexer   ▾"),
        "{}",
        rows[2]
    );
    assert!(rows[8].starts_with("  empty "), "{}", rows[8]);
    assert!(
        !rows.iter().any(|r| r.starts_with("  +  New ")),
        "{rows:#?}"
    );
    assert_eq!(a.hover_at(2, 0), Some(Hover::CollapseSidebar));
    assert_eq!(a.hover_at(20, 0), Some(Hover::NewProject));
    assert_eq!(a.hover_at(5, 1), None);
    assert_eq!(
        a.hover_at(5, 2),
        Some(Hover::Row(Sel::Project(ProjectId(1))))
    );
    assert_eq!(
        a.hover_at(5, 8),
        Some(Hover::Row(Sel::Project(ProjectId(7))))
    );
    assert_eq!(
        a.hover_at(5, 7),
        Some(Hover::Row(Sel::Panel(ProjectId(2), PanelId(6))))
    );
    assert_eq!(
        run(&mut a, &[click(5, 4), lift(5, 4)]),
        [action(Act::FocusPanel { panel: PanelId(4) })]
    );

    // 10 rows: the padding rows, the header on row 1, the list on rows 3 to 6, the bar on
    // row 8.
    let mut a = app_at(&gap_config(0), (100, 10), mockup());
    let (_, rows) = screen(&a);
    assert_eq!(rows[0][..28].trim(), "");
    assert!(
        rows[1].starts_with("  «  main      +  New space │"),
        "{}",
        rows[1]
    );
    assert_eq!(rows[2][..28].trim(), "");
    assert!(
        rows[3].starts_with("  terminal-multiplexer   ▾"),
        "{}",
        rows[3]
    );
    assert!(rows[6].starts_with("  ❯  tests"), "{}", rows[6]);
    assert_eq!(rows[7][..28].trim(), "");
    assert!(rows[8].starts_with("  +  New "), "{}", rows[8]);
    assert_eq!(rows[9][..28].trim(), "");
    assert_eq!(a.hover_at(2, 0), None);
    assert_eq!(a.hover_at(2, 1), Some(Hover::CollapseSidebar));
    assert_eq!(
        a.hover_at(5, 3),
        Some(Hover::Row(Sel::Project(ProjectId(1))))
    );
    assert_eq!(
        a.hover_at(5, 6),
        Some(Hover::Row(Sel::Panel(ProjectId(1), PanelId(5))))
    );
    assert_eq!(a.hover_at(5, 7), None);
    assert_eq!(a.hover_at(3, 8), Some(Hover::New));
    assert_eq!(a.hover_at(3, 9), None);
    assert_eq!(
        run(&mut a, &[click(5, 5), lift(5, 5)]),
        [action(Act::FocusPanel { panel: PanelId(4) })]
    );
}

#[test]
fn the_list_scrolls_between_the_padded_header_and_bar() {
    // 12 rows: the list is rows 3 to 8, six rows of the 31.
    let mut a = app_at(&Config::default(), (100, 12), many_panels());
    let list = |a: &App| -> Vec<String> {
        let (_, rows) = screen(a);
        // Nothing of the list is ever drawn on the rows around it.
        assert_eq!(rows[0][..28].trim(), "", "{rows:#?}");
        assert!(rows[1].starts_with("  «  main"), "{rows:#?}");
        assert_eq!(rows[2][..28].trim(), "", "{rows:#?}");
        assert_eq!(rows[9][..28].trim(), "", "{rows:#?}");
        assert!(rows[10].starts_with("  +  New "), "{rows:#?}");
        assert_eq!(rows[11][..28].trim(), "", "{rows:#?}");
        rows[3..9]
            .iter()
            .map(|r| r.chars().take(28).collect::<String>().trim().to_string())
            .collect()
    };
    assert_eq!(
        list(&a),
        [
            "big                    ▾",
            "❯  p1",
            "❯  p2",
            "❯  p3",
            "❯  p4",
            "❯  p5"
        ]
    );
    // The wheel moves it three rows a notch, to the last row and no further.
    run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 5, 5)]);
    assert_eq!(a.sidebar_offset, 3);
    assert_eq!(
        list(&a),
        ["❯  p3", "❯  p4", "❯  p5", "❯  p6", "❯  p7", "❯  p8"]
    );
    // A click acts on the row under the pointer after the scroll.
    assert_eq!(
        run(&mut a, &[click(5, 3), lift(5, 3)]),
        [action(Act::FocusPanel { panel: PanelId(3) })]
    );
    assert_eq!(
        run(&mut a, &[click(5, 8), lift(5, 8)]),
        [action(Act::FocusPanel { panel: PanelId(8) })]
    );
    for _ in 0..20 {
        run(&mut a, &[mouse(ct::MouseEventKind::ScrollDown, 5, 5)]);
    }
    assert_eq!(a.sidebar_offset, 31 - 6);
    assert_eq!(list(&a)[5], "❯  p30");
    // The selection in sidebar focus brings its row back into the list.
    run(&mut a, &[prefix(), key(ct::KeyCode::Tab)]);
    assert_eq!(a.sidebar_offset, 1, "the active panel p1");
    run(&mut a, &[ch('k')]);
    assert_eq!(a.sidebar_offset, 0);
    for _ in 0..7 {
        run(&mut a, &[ch('j')]);
    }
    assert_eq!(a.selection, Some(Sel::Panel(ProjectId(1), PanelId(7))));
    assert_eq!(a.sidebar_offset, 2);
    assert_eq!(list(&a)[5], "❯  p7");
}
