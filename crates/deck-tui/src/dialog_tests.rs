//! Confirmations and one-line inputs: their rows, their keys, their mouse, the refusal under
//! the field and the backdrop behind them. The kit they are drawn with has its own tests
//! (`dialog_kit_tests`).

use std::time::{Duration, Instant};

use deck_core::action::{Action as Act, ActionError};
use deck_core::config::Config;
use deck_core::model::{PanelId, ProjectId, TerminalId};
use deck_core::protocol::{ClientMsg, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier};

use crate::app::{App, Out};
use crate::colors::Rgb;
use crate::dialog::dim;
use crate::draw::draw;
use crate::mirror::tests::{frame, line, mockup, no_sidebar};
use crate::modal::{Confirm, ENTER_DELAY, Modal, PromptKind, Target};
use crate::picker::Picker;
use crate::sidebar::Sel;
use crate::surface::Outer;

/// The terminal `mock.py` is drawn for: Catppuccin Mocha, whose palette entry 4 is its blue.
const BG: Rgb = (0x1e, 0x1e, 0x2e);
const FG: Rgb = (0xcd, 0xd6, 0xf4);
const BLUE: Rgb = (0x89, 0xb4, 0xfa);
/// `mock.py`'s `PANEL`, `ELEMENT` and `MUTED` for that terminal.
const PANEL: Color = Color::Rgb(PANEL_RGB.0, PANEL_RGB.1, PANEL_RGB.2);
/// The `panel` shade, which the terminals' screens are drawn on in the filled look.
const PANEL_RGB: Rgb = (0x25, 0x25, 0x36);
const ELEMENT: Color = Color::Rgb(0x2d, 0x2e, 0x3f);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);
/// The accent is the terminal's own blue, and the text on it its background.
const ACCENT: Color = Color::Rgb(BLUE.0, BLUE.1, BLUE.2);
const ON_ACCENT: Color = Color::Rgb(BG.0, BG.1, BG.2);
/// The text colour: the terminal's default foreground.
const TEXT: Color = Color::Reset;

// A dialog with one row of text in a window 80 by 24: 60 columns from column 10, 7 rows
// from row 6 (a quarter of 24), as OpenCode's.
const TOP: u16 = 6;
const HEADER: u16 = 7;
const BODY: u16 = 9;
const BUTTONS: u16 = 11;
/// The dialog's last row, blank.
const LAST: u16 = 12;
/// A cell of `Cancel`, of `Close`, of `Save` and of `esc`.
const CANCEL: (u16, u16) = (51, BUTTONS);
const CLOSE: (u16, u16) = (60, BUTTONS);
const SAVE: (u16, u16) = (61, BUTTONS);
const ESC: (u16, u16) = (64, HEADER);

fn rgb(c: Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

/// An app in the bordered look: its terminal told no colours.
fn app(size: (u16, u16)) -> App {
    let mut a = App::new(&no_sidebar(), size, &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    assert!(!a.filled());
    a
}

/// Makes the look filled, on the terminal of `mock.py`.
fn fill(a: &mut App) {
    let mut palette = [None; 16];
    palette[4] = Some(BLUE);
    a.outer = Outer::new(Some(FG), Some(BG), palette);
    assert!(a.filled());
}

fn filled(size: (u16, u16)) -> App {
    let mut a = app(size);
    fill(&mut a);
    a
}

fn screen(a: &App) -> (Terminal<TestBackend>, Vec<String>) {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    let buf = t.backend().buffer();
    let rows = (0..buf.area.height)
        .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
        .collect();
    (t, rows)
}

fn buffer(a: &App) -> Buffer {
    screen(a).0.backend().buffer().clone()
}

/// Columns `from..to` of a row.
fn cols(row: &str, from: usize, to: usize) -> String {
    row.chars()
        .skip(from)
        .take(to.saturating_sub(from))
        .collect()
}

fn press(a: &mut App, code: ct::KeyCode, mods: ct::KeyModifiers) -> Vec<Out> {
    a.on_event(
        ct::Event::Key(ct::KeyEvent::new(code, mods)),
        Instant::now(),
    )
}

fn key(a: &mut App, code: ct::KeyCode) -> Vec<Out> {
    press(a, code, ct::KeyModifiers::NONE)
}

fn ch(a: &mut App, c: char) -> Vec<Out> {
    key(a, ct::KeyCode::Char(c))
}

/// A key of `kind` that comes at `at`.
fn key_at(a: &mut App, code: ct::KeyCode, kind: ct::KeyEventKind, at: Instant) -> Vec<Out> {
    let event = ct::KeyEvent::new_with_kind(code, ct::KeyModifiers::NONE, kind);
    a.on_event(ct::Event::Key(event), at)
}

/// `Enter`, pressed once the delay after a confirmation opened is over. A confirmation a
/// test opened by hand counts as opened now.
fn enter(a: &mut App) -> Vec<Out> {
    let now = Instant::now();
    a.settle_confirm(now);
    key_at(
        a,
        ct::KeyCode::Enter,
        ct::KeyEventKind::Press,
        now + ENTER_DELAY,
    )
}

fn mouse(a: &mut App, kind: ct::MouseEventKind, (column, row): (u16, u16)) -> Vec<Out> {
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

/// A left click: the press and its release.
fn click(a: &mut App, at: (u16, u16)) -> Vec<Out> {
    let mut outs = mouse(a, ct::MouseEventKind::Down(ct::MouseButton::Left), at);
    outs.extend(mouse(a, ct::MouseEventKind::Up(ct::MouseButton::Left), at));
    outs
}

fn hover(a: &mut App, at: (u16, u16)) -> Vec<Out> {
    mouse(a, ct::MouseEventKind::Moved, at)
}

fn action(a: Act) -> Out {
    Out::Send(ClientMsg::Action(a))
}

fn rename(a: &mut App, text: &str) {
    a.open_prompt(
        PromptKind::RenamePanel(PanelId(3)),
        text,
        Some(Target::Panel(PanelId(3), text.into())),
    );
}

fn ask(a: &mut App, question: &str) {
    a.modal = Some(Modal::Confirm(Confirm::new(
        Target::Terminal(TerminalId(31), 1),
        question.into(),
    )));
}

/// Whether `Cancel` is the active button of the open confirmation.
fn cancel_active(a: &App) -> bool {
    match &a.modal {
        Some(Modal::Confirm(c)) => c.cancel,
        other => panic!("no confirmation: {other:?}"),
    }
}

const CLOSE_PANEL: Act = Act::ClosePanel { panel: PanelId(3) };

#[test]
fn a_confirmation_is_a_filled_block_with_the_title_esc_the_question_and_two_buttons() {
    let mut a = filled((80, 24));
    a.confirm_close_panel(PanelId(3));
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    // 60 columns from column 10, 7 rows from row 6: a block of the `panel` shade, but for
    // the active button.
    for y in TOP..=LAST {
        for x in (10..70).filter(|x| y != BUTTONS || !(59..66).contains(x)) {
            assert_eq!(buf[(x, y)].bg, PANEL, "{x},{y}");
        }
        assert_ne!(buf[(9, y)].bg, PANEL, "row {y}");
        assert_ne!(buf[(70, y)].bg, PANEL, "row {y}");
    }
    assert_ne!(buf[(10, TOP - 1)].bg, PANEL);
    assert_ne!(buf[(10, LAST + 1)].bg, PANEL);
    // No border, no hint row: the rows of `scr_confirm`.
    let blank = " ".repeat(60);
    let header = format!("    Close panel{}esc    ", " ".repeat(38));
    let question = "    Close panel \"editor\" and its terminal?";
    let buttons = format!("{}Cancel   Close     ", " ".repeat(41));
    assert_eq!(cols(&rows[6], 10, 70), blank);
    assert_eq!(cols(&rows[usize::from(HEADER)], 10, 70), header);
    assert_eq!(cols(&rows[8], 10, 70), blank);
    assert_eq!(cols(&rows[usize::from(BODY)], 10, 70).trim_end(), question);
    assert_eq!(cols(&rows[10], 10, 70), blank);
    assert_eq!(cols(&rows[usize::from(BUTTONS)], 10, 70), buttons);
    // One blank row under the buttons, and the dialog ends.
    assert_eq!(cols(&rows[12], 10, 70), blank);
    assert!(
        rows.iter()
            .all(|r| !r.contains('╭') && !r.contains("y yes"))
    );
    // The title bold in the text colour, `esc` and the question muted.
    assert_eq!(buf[(14, HEADER)].fg, TEXT);
    assert!(buf[(14, HEADER)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(63, HEADER)].fg, MUTED);
    assert_eq!(buf[(14, BODY)].fg, MUTED);
    assert!(!buf[(14, BODY)].modifier.contains(Modifier::BOLD));
    // The action is the active button when the dialog opens: the accent fill, with the
    // text in the terminal's background. `Cancel` is muted, with no fill.
    for x in 59..66 {
        assert_eq!(
            (buf[(x, BUTTONS)].bg, buf[(x, BUTTONS)].fg),
            (ACCENT, ON_ACCENT)
        );
    }
    assert_eq!((buf[CANCEL].bg, buf[CANCEL].fg), (PANEL, MUTED));
}

#[test]
fn each_confirmation_has_its_title_its_question_and_its_button() {
    let mut a = filled((100, 24));
    let now = Instant::now();
    // The header, the question (its rows joined) and the row of buttons, after a blank row.
    let read = |a: &App| {
        let (_, rows) = screen(a);
        let part = |y: usize| cols(&rows[y], 20, 80).trim().to_string();
        let blank = (9..24).find(|y| part(*y).is_empty()).unwrap();
        let question: Vec<String> = (9..blank).map(part).collect();
        (part(7), question.join(" "), part(blank + 1))
    };
    assert!(a.confirm_close_terminal(TerminalId(31), now).is_empty());
    assert_eq!(
        read(&a),
        (
            format!("Close terminal{}esc", " ".repeat(35)),
            "Close terminal 1?".into(),
            "Cancel   Close".into()
        )
    );
    a.confirm_close_panel(PanelId(3));
    let (title, question, buttons) = read(&a);
    assert!(title.starts_with("Close panel  "), "{title}");
    assert_eq!(question, "Close panel \"editor\" and its terminal?");
    assert_eq!(buttons, "Cancel   Close");
    a.confirm_close_project(ProjectId(1));
    let (title, question, buttons) = read(&a);
    assert!(title.starts_with("Close space  "), "{title}");
    assert_eq!(
        question,
        "Close space \"terminal-multiplexer\" and its 3 terminals?"
    );
    assert_eq!(buttons, "Cancel   Close");
    a.modal = Some(Modal::Confirm(Confirm::new(
        Target::Session("work".into()),
        "Kill session \"work\" and its 2 terminals?".into(),
    )));
    let (title, question, buttons) = read(&a);
    assert!(title.starts_with("Kill session  "), "{title}");
    assert_eq!(question, "Kill session \"work\" and its 2 terminals?");
    assert_eq!(buttons, "Cancel   Kill");
}

#[test]
fn y_confirms_n_and_esc_cancel_and_enter_presses_the_active_button() {
    let mut a = filled((80, 24));
    a.confirm_close_panel(PanelId(3));
    assert_eq!(ch(&mut a, 'y'), [action(CLOSE_PANEL)]);
    assert!(a.modal.is_none());
    for code in [ct::KeyCode::Char('n'), ct::KeyCode::Esc] {
        a.confirm_close_panel(PanelId(3));
        assert!(key(&mut a, code).is_empty());
        assert!(a.modal.is_none(), "{code:?}");
    }
    // The action is active at first: Enter does it, once the dialog has been open a moment.
    a.confirm_close_panel(PanelId(3));
    assert!(!cancel_active(&a));
    assert_eq!(enter(&mut a), [action(CLOSE_PANEL)]);
    assert!(a.modal.is_none());
    // On `Cancel`, Enter closes the dialog and does nothing; `y` still confirms from there.
    a.confirm_close_panel(PanelId(3));
    key(&mut a, ct::KeyCode::Left);
    assert!(cancel_active(&a));
    assert!(enter(&mut a).is_empty());
    assert!(a.modal.is_none());
    a.confirm_close_panel(PanelId(3));
    key(&mut a, ct::KeyCode::Left);
    assert_eq!(ch(&mut a, 'y'), [action(CLOSE_PANEL)]);
}

#[test]
fn the_arrows_and_tab_move_the_active_button_and_other_keys_are_ignored() {
    let mut a = filled((80, 24));
    a.confirm_close_panel(PanelId(3));
    let fills = |a: &App| {
        let buf = buffer(a);
        (buf[CANCEL].bg == ACCENT, buf[CLOSE].bg == ACCENT)
    };
    assert_eq!(fills(&a), (false, true));
    // Left goes to `Cancel` and stays there; Right goes back and stays.
    assert!(key(&mut a, ct::KeyCode::Left).is_empty());
    assert_eq!(fills(&a), (true, false));
    let buf = buffer(&a);
    assert_eq!((buf[CANCEL].fg, buf[CLOSE].fg), (ON_ACCENT, MUTED));
    assert_eq!(buf[CLOSE].bg, PANEL);
    key(&mut a, ct::KeyCode::Left);
    assert!(cancel_active(&a));
    key(&mut a, ct::KeyCode::Right);
    assert!(!cancel_active(&a));
    key(&mut a, ct::KeyCode::Right);
    assert_eq!(fills(&a), (false, true));
    // Tab and Shift+Tab go to the other button, around.
    key(&mut a, ct::KeyCode::Tab);
    assert!(cancel_active(&a));
    key(&mut a, ct::KeyCode::Tab);
    assert!(!cancel_active(&a));
    press(&mut a, ct::KeyCode::BackTab, ct::KeyModifiers::SHIFT);
    assert!(cancel_active(&a));
    press(&mut a, ct::KeyCode::BackTab, ct::KeyModifiers::SHIFT);
    assert!(!cancel_active(&a));
    // Other keys, chords and pastes do nothing, and leave the dialog and its button.
    key(&mut a, ct::KeyCode::Left);
    for code in [
        ct::KeyCode::Char('z'),
        ct::KeyCode::Up,
        ct::KeyCode::Down,
        ct::KeyCode::Char(' '),
    ] {
        assert!(key(&mut a, code).is_empty(), "{code:?}");
    }
    for c in ['y', 'n'] {
        let outs = press(&mut a, ct::KeyCode::Char(c), ct::KeyModifiers::CONTROL);
        assert!(outs.is_empty(), "ctrl+{c}");
    }
    a.on_event(ct::Event::Paste("y".into()), Instant::now());
    assert!(cancel_active(&a));
}

#[test]
fn hovering_a_button_makes_it_active_and_a_click_presses_it() {
    let mut a = filled((80, 24));
    a.confirm_close_panel(PanelId(3));
    a.take_dirty();
    // The pointer on `Cancel` makes it the active one, and redraws once.
    assert!(hover(&mut a, CANCEL).is_empty());
    assert!(cancel_active(&a) && a.take_dirty());
    hover(&mut a, (52, BUTTONS));
    assert!(cancel_active(&a) && !a.is_dirty());
    // Off the buttons, the active one stays; on `Close`, it is `Close` again.
    hover(&mut a, (30, BUTTONS));
    hover(&mut a, (58, BUTTONS));
    hover(&mut a, (5, 5));
    assert!(cancel_active(&a) && !a.is_dirty());
    hover(&mut a, CLOSE);
    assert!(!cancel_active(&a) && a.take_dirty());
    // A click on `Close` does it, whichever button was active.
    key(&mut a, ct::KeyCode::Left);
    assert_eq!(click(&mut a, CLOSE), [action(CLOSE_PANEL)]);
    assert!(a.modal.is_none());
    // A click on `Cancel` closes the dialog and does nothing.
    a.confirm_close_panel(PanelId(3));
    assert!(click(&mut a, CANCEL).is_empty());
    assert!(a.modal.is_none());
    // The buttons' padding is theirs; the column between them is not.
    a.confirm_close_panel(PanelId(3));
    assert!(click(&mut a, (58, BUTTONS)).is_empty());
    assert!(a.modal.is_some());
    assert_eq!(click(&mut a, (65, BUTTONS)), [action(CLOSE_PANEL)]);
    a.confirm_close_panel(PanelId(3));
    assert!(click(&mut a, (50, BUTTONS)).is_empty());
    assert!(a.modal.is_none());
}

#[test]
fn a_click_on_esc_and_a_press_outside_close_the_dialog_and_do_nothing_else() {
    let mut a = filled((80, 24));
    let id = a.mirror.focused_id().unwrap();
    let mut f = frame(true, (80, 24), vec![(0, line("hello"))]);
    f.terminal = id;
    a.on_server(ServerMsg::Frame(f));
    a.confirm_close_panel(PanelId(3));
    assert!(click(&mut a, ESC).is_empty());
    assert!(a.modal.is_none());
    // A press outside the dialog: it closes at the press, and neither the press nor the
    // rest of the click starts a selection or reaches the terminal under it.
    a.confirm_close_panel(PanelId(3));
    let down = ct::MouseEventKind::Down(ct::MouseButton::Left);
    assert!(mouse(&mut a, down, (2, 0)).is_empty());
    assert!(a.modal.is_none());
    let drag = ct::MouseEventKind::Drag(ct::MouseButton::Left);
    assert!(mouse(&mut a, drag, (4, 0)).is_empty());
    let up = ct::MouseEventKind::Up(ct::MouseButton::Left);
    assert!(mouse(&mut a, up, (4, 0)).is_empty());
    assert!(a.text_sel.is_none());
    assert!(!a.swallow_release);
    // The right button outside closes it too, and opens no menu.
    a.confirm_close_panel(PanelId(3));
    let right = ct::MouseEventKind::Down(ct::MouseButton::Right);
    assert!(mouse(&mut a, right, (2, 0)).is_empty());
    assert!(a.modal.is_none() && a.context.is_none());
    mouse(
        &mut a,
        ct::MouseEventKind::Up(ct::MouseButton::Right),
        (2, 0),
    );
    // Inside the dialog, a press on anything but `esc` and the buttons does nothing; the
    // right button presses no button; the wheel does nothing anywhere.
    a.confirm_close_panel(PanelId(3));
    for at in [(10, TOP), (14, BODY), (69, LAST), (30, BUTTONS)] {
        assert!(click(&mut a, at).is_empty(), "{at:?}");
        assert!(a.modal.is_some(), "{at:?}");
    }
    assert!(mouse(&mut a, right, CLOSE).is_empty());
    assert!(mouse(&mut a, right, ESC).is_empty());
    for at in [CLOSE, (2, 0)] {
        assert!(mouse(&mut a, ct::MouseEventKind::ScrollUp, at).is_empty());
        assert!(mouse(&mut a, ct::MouseEventKind::ScrollDown, at).is_empty());
    }
    assert!(a.modal.is_some());
}

#[test]
fn each_prompt_has_its_title_its_field_and_its_button() {
    let mut a = filled((80, 24));
    let session = PromptKind::RenameSession {
        from: "main".into(),
        current: true,
    };
    for (kind, title, button) in [
        (PromptKind::RenamePanel(PanelId(3)), "Rename panel", "Save"),
        (
            PromptKind::RenameProject(ProjectId(1)),
            "Rename space",
            "Save",
        ),
        (session, "Rename session", "Save"),
        (PromptKind::NewSession, "New session", "Create"),
    ] {
        a.open_prompt(kind, "api + tests", None);
        let (_, rows) = screen(&a);
        let part = |y: u16| cols(&rows[usize::from(y)], 10, 70);
        let gap = " ".repeat(49 - title.len());
        assert_eq!(part(HEADER), format!("    {title}{gap}esc    "));
        assert_eq!(part(BODY).trim_end(), "      api + tests", "{title}");
        assert_eq!(part(BODY + 1).trim(), "", "{title}");
        assert_eq!(part(BUTTONS).trim_start(), format!("{button}     "));
        assert_eq!(part(LAST).trim(), "", "{title}");
        assert!(rows.iter().all(|r| !r.contains("save  esc")), "{title}");
    }
}

#[test]
fn the_field_has_the_element_shade_a_reversed_cursor_and_one_filled_button() {
    let mut a = filled((80, 24));
    rename(&mut a, "api + tests");
    let buf = buffer(&a);
    // The rows of `scr_rename`: the field across the text's columns, the text two columns in.
    for x in 14..66 {
        assert_eq!(buf[(x, BODY)].bg, ELEMENT, "column {x}");
    }
    assert_eq!((buf[(13, BODY)].bg, buf[(66, BODY)].bg), (PANEL, PANEL));
    assert_eq!((buf[(16, BODY)].symbol(), buf[(16, BODY)].fg), ("a", TEXT));
    let cursor = &buf[(27, BODY)];
    assert!(cursor.modifier.contains(Modifier::REVERSED));
    assert_eq!(
        (cursor.symbol(), cursor.fg, cursor.bg),
        (" ", TEXT, ELEMENT)
    );
    // ` Save ` is the active button, at the text's right edge.
    for x in 60..66 {
        assert_eq!(
            (buf[(x, BUTTONS)].bg, buf[(x, BUTTONS)].fg),
            (ACCENT, ON_ACCENT)
        );
    }
    assert_eq!(
        (buf[(59, BUTTONS)].bg, buf[(66, BUTTONS)].bg),
        (PANEL, PANEL)
    );
    assert_eq!(buf[SAVE].symbol(), "S");
}

#[test]
fn enter_and_a_click_on_the_button_save_and_esc_cancels() {
    let saved = |name: &str| {
        action(Act::RenamePanel {
            panel: PanelId(3),
            name: name.into(),
        })
    };
    let mut a = filled((80, 24));
    rename(&mut a, "editor");
    ch(&mut a, '2');
    assert_eq!(key(&mut a, ct::KeyCode::Enter), [saved("editor2")]);
    assert!(a.modal.is_none());
    a.on_server(ServerMsg::ActionResult(Ok(())));
    rename(&mut a, "editor");
    ch(&mut a, '3');
    assert_eq!(click(&mut a, SAVE), [saved("editor3")]);
    assert!(a.modal.is_none());
    a.on_server(ServerMsg::ActionResult(Ok(())));
    // The pointer on the button and a press on the field change nothing; `Esc`, a click on
    // `esc` and a press outside cancel.
    rename(&mut a, "editor");
    a.take_dirty();
    hover(&mut a, SAVE);
    assert!(!a.is_dirty());
    assert!(click(&mut a, (20, BODY)).is_empty());
    assert!(a.modal.is_some());
    // Left, Right and Tab are the editor's: they move its cursor and press nothing.
    key(&mut a, ct::KeyCode::Left);
    key(&mut a, ct::KeyCode::Tab);
    ch(&mut a, 'X');
    let Some(Modal::Prompt(p)) = &a.modal else {
        panic!("no prompt")
    };
    assert_eq!(p.editor.text(), "editoXr");
    assert!(key(&mut a, ct::KeyCode::Esc).is_empty());
    assert!(a.modal.is_none());
    rename(&mut a, "editor");
    assert!(click(&mut a, ESC).is_empty());
    assert!(a.modal.is_none());
    rename(&mut a, "editor");
    assert!(click(&mut a, (0, 23)).is_empty());
    assert!(a.modal.is_none());
}

#[test]
fn a_refusal_shows_in_error_under_the_field_for_four_seconds_and_keeps_the_text() {
    let mut a = filled((80, 24));
    a.open_prompt(PromptKind::RenameProject(ProjectId(2)), "deck", None);
    let outs = key(&mut a, ct::KeyCode::Enter);
    assert_eq!(outs.len(), 1);
    assert!(a.modal.is_none());
    let refused = Err(ActionError::ProjectExists("deck".into()));
    let reason = refused.clone().unwrap_err().to_string();
    a.on_server(ServerMsg::ActionResult(refused));
    // The prompt is back with what was typed, and the reason on the row under the field.
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    let part = |y: usize| cols(&rows[y], 10, 70);
    assert_eq!(part(7).trim(), format!("Rename space{}esc", " ".repeat(37)));
    assert_eq!(part(9).trim_end(), "      deck");
    assert_eq!(part(10).trim_end(), format!("    {reason}"));
    assert_eq!(buf[(14, 10)].fg, Color::Red);
    assert_eq!(buf[(14, 10)].bg, PANEL);
    // The dialog grew by that row: a blank row, then the button a row lower, then its
    // last row.
    assert_eq!(part(11).trim(), "");
    assert_eq!(part(12).trim(), "Save");
    assert_eq!(buf[(61, 12)].bg, ACCENT);
    assert_eq!((buf[(10, 13)].bg, buf[(10, 14)].bg != PANEL), (PANEL, true));
    // No toast repeats it.
    assert!(a.placed_toasts().is_empty());
    assert!(!rows[2].contains(&reason), "{}", rows[2]);
    // It goes after 4 seconds; the prompt and its text stay, and the button is back.
    let until = a.flash().and_then(|f| f.until).expect("a live flash");
    let span = until.saturating_duration_since(Instant::now());
    assert!(span > Duration::from_millis(3900) && span <= Duration::from_secs(4));
    a.tick(until - Duration::from_millis(1));
    assert!(screen(&a).1[10].contains(&reason));
    a.tick(until);
    let (_, rows) = screen(&a);
    assert!(rows.iter().all(|r| !r.contains(&reason)));
    assert_eq!(cols(&rows[9], 10, 70).trim_end(), "      deck");
    assert_eq!(cols(&rows[11], 10, 70).trim(), "Save");
}

#[test]
fn a_long_refusal_wraps_and_never_widens_the_dialog() {
    let mut a = filled((80, 24));
    rename(&mut a, "editor");
    let reason = "the name is much too long for a panel and it was refused by the daemon";
    a.set_flash(reason.into(), Instant::now(), true);
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    // Still 60 columns from column 10; two rows of text, 52 columns at most each.
    assert_eq!((buf[(9, 10)].bg != PANEL, buf[(10, 10)].bg), (true, PANEL));
    assert_eq!((buf[(69, 10)].bg, buf[(70, 10)].bg != PANEL), (PANEL, true));
    assert_eq!(
        cols(&rows[10], 10, 70).trim_end(),
        "    the name is much too long for a panel and it was"
    );
    assert_eq!(
        cols(&rows[11], 10, 70).trim_end(),
        "    refused by the daemon"
    );
    assert_eq!(
        (buf[(14, 10)].fg, buf[(14, 11)].fg),
        (Color::Red, Color::Red)
    );
    assert_eq!(cols(&rows[13], 10, 70).trim(), "Save");
    // The button is hit where it is drawn now.
    assert!(click(&mut a, SAVE).is_empty());
    assert!(a.modal.is_some());
    assert_eq!(click(&mut a, (61, 13)).len(), 1);
    // A message that is not an error keeps its colour.
    rename(&mut a, "editor");
    a.set_flash("copied 3 lines".into(), Instant::now(), false);
    assert_eq!(buffer(&a)[(14, 10)].fg, Color::Yellow);
}

#[test]
fn a_long_value_scrolls_in_the_field_and_wide_characters_keep_their_columns() {
    let mut a = filled((80, 24));
    rename(&mut a, &"x".repeat(80));
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    // The editor never widens the dialog: 47 characters and the cursor between the paddings.
    assert_eq!(
        (buf[(9, BODY)].bg != PANEL, buf[(10, BODY)].bg),
        (true, PANEL)
    );
    assert_eq!(
        cols(&rows[usize::from(BODY)], 10, 70),
        format!("      {}       ", "x".repeat(47))
    );
    assert!(buf[(63, BODY)].modifier.contains(Modifier::REVERSED));
    // A wide value, and a question with wide characters.
    rename(&mut a, "日本語");
    let buf = buffer(&a);
    assert_eq!(buf[(16, BODY)].symbol(), "日");
    assert_eq!(buf[(18, BODY)].symbol(), "本");
    assert_eq!(buf[(20, BODY)].symbol(), "語");
    assert!(buf[(22, BODY)].modifier.contains(Modifier::REVERSED));
    ask(&mut a, "Close panel \"日本語のパネル\" and its terminal?");
    let buf = buffer(&a);
    assert_eq!(buf[(27, BODY)].symbol(), "日");
    assert_eq!(buf[(41, BODY)].symbol(), "\"");
    assert_eq!(buf[CLOSE].symbol(), "C");
    assert_eq!(buf[(63, HEADER)].symbol(), "e");
}

#[test]
fn a_long_question_wraps_and_the_dialog_grows_by_its_rows() {
    let mut a = filled((80, 24));
    let question = "Close space \"a-rather-long-space-name-indeed\" and its 12 terminals?";
    ask(&mut a, question);
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    assert_eq!(
        cols(&rows[9], 10, 70).trim_end(),
        "    Close space \"a-rather-long-space-name-indeed\" and"
    );
    assert_eq!(cols(&rows[10], 10, 70).trim_end(), "    its 12 terminals?");
    assert_eq!((buf[(14, 9)].fg, buf[(14, 10)].fg), (MUTED, MUTED));
    assert_eq!(cols(&rows[12], 10, 70).trim(), "Cancel   Close");
    // 8 rows from row 6, and the buttons are hit on their new row.
    assert_eq!((buf[(10, 13)].bg, buf[(10, 14)].bg != PANEL), (PANEL, true));
    assert!(click(&mut a, CLOSE).is_empty());
    assert_eq!(click(&mut a, (60, 12)).len(), 1);
}

#[test]
fn everything_outside_the_dialog_is_darkened_and_closing_it_restores_the_screen() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    fill(&mut a);
    let id = a.mirror.focused_id().unwrap();
    let mut f = frame(true, (71, 24), vec![(0, line("hello"))]);
    f.terminal = id;
    a.on_server(ServerMsg::Frame(f));
    let before = buffer(&a);
    // The sidebar's surface, the gap beside it on the terminal's background as a colour, the block's
    // padding and a terminal's text on its `panel` shade (the screen starts at (33, 1)).
    assert_eq!(before[(5, 0)].bg, PANEL);
    assert_eq!(before[(29, 0)].bg, Color::Rgb(0x1e, 0x1e, 0x2e));
    assert_eq!(before[(30, 0)].bg, Color::Rgb(0x1e, 0x1e, 0x2e));
    assert_eq!(before[(31, 0)].bg, PANEL);
    assert_eq!((before[(33, 1)].symbol(), before[(33, 1)].fg), ("h", TEXT));
    assert_eq!(before[(33, 1)].bg, PANEL);

    a.confirm_close_panel(PanelId(3));
    let buf = buffer(&a);
    let frame = Rect::new(20, 6, 60, 7);
    for y in 0..24 {
        for x in 0..100 {
            let (was, cell) = (&before[(x, y)], &buf[(x, y)]);
            if frame.contains(Position::new(x, y)) {
                continue;
            }
            // Every colour times 105 / 255, rounded, the default ones made explicit.
            assert_eq!(cell.symbol(), was.symbol(), "{x},{y}");
            assert_eq!(cell.bg, rgb(dim(a.outer.resolve_bg(was.bg))), "{x},{y}");
            assert_eq!(cell.fg, rgb(dim(a.outer.resolve(was.fg))), "{x},{y}");
        }
    }
    assert_eq!(buf[(5, 0)].bg, Color::Rgb(15, 15, 22));
    assert_eq!(buf[(33, 1)].fg, Color::Rgb(84, 88, 100));
    assert_eq!(buf[(33, 1)].bg, Color::Rgb(15, 15, 22));
    // OpenCode's backdrop over this background: #0c0c13.
    assert_eq!(buf[(29, 0)].bg, Color::Rgb(12, 12, 19));
    // Inside, nothing is: the `panel` shade and the muted grey as they are.
    assert_eq!(buf[(20, TOP)].bg, PANEL);
    assert_eq!((buf[(24, BODY)].fg, buf[(24, BODY)].bg), (MUTED, PANEL));

    key(&mut a, ct::KeyCode::Esc);
    assert_eq!(buffer(&a), before);
    // A one-line input has the same backdrop.
    rename(&mut a, "editor");
    assert_eq!(buffer(&a)[(5, 0)].bg, Color::Rgb(15, 15, 22));
}

#[test]
fn the_bordered_look_draws_the_same_rows_with_a_border_and_no_darkening() {
    let mut a = app((80, 24));
    let id = a.mirror.focused_id().unwrap();
    let mut f = frame(true, (80, 24), vec![(0, line("hello"))]);
    f.terminal = id;
    a.on_server(ServerMsg::Frame(f));
    a.confirm_close_panel(PanelId(3));
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    let part = |y: usize| cols(&rows[y], 10, 70);
    // The seven rows of the filled look: the first and the last are the border.
    assert_eq!(part(6), format!("╭{}╮", "─".repeat(58)));
    assert_eq!(part(7), format!("│   Close panel{}esc   │", " ".repeat(38)));
    assert_eq!(part(8), format!("│{}│", " ".repeat(58)));
    assert_eq!(
        part(9).trim_end_matches(['│', ' ']),
        "│   Close panel \"editor\" and its terminal?"
    );
    assert_eq!(part(10), format!("│{}│", " ".repeat(58)));
    assert_eq!(part(11), format!("│{}Cancel   Close    │", " ".repeat(40)));
    assert_eq!(part(12), format!("╰{}╯", "─".repeat(58)));
    // No shade, no accent fill: the active button is reversed, and the other is not.
    assert!(buf[CLOSE].modifier.contains(Modifier::REVERSED));
    assert_eq!(buf[CLOSE].bg, Color::Reset);
    assert!(!buf[CANCEL].modifier.contains(Modifier::REVERSED));
    // No darkening: the screen behind keeps the terminal's own colours.
    assert_eq!(rows[0].trim_end(), "  hello");
    assert_eq!(
        (buf[(0, 0)].fg, buf[(0, 0)].bg),
        (Color::Reset, Color::Reset)
    );
    assert_eq!(buf[(40, 20)].bg, Color::Reset);
    // The same cells act: the hit test knows no look.
    hover(&mut a, CANCEL);
    assert!(buffer(&a)[CANCEL].modifier.contains(Modifier::REVERSED));
    assert_eq!(click(&mut a, CLOSE), [action(CLOSE_PANEL)]);
    a.confirm_close_panel(PanelId(3));
    assert!(click(&mut a, ESC).is_empty());
    assert!(a.modal.is_none());
    a.confirm_close_panel(PanelId(3));
    assert!(click(&mut a, (0, 0)).is_empty());
    assert!(a.modal.is_none());
    // A one-line input: the field underlined on the default background.
    rename(&mut a, "editor");
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    assert_eq!(
        cols(&rows[usize::from(BODY)], 10, 70),
        format!("│     editor{}│", " ".repeat(47))
    );
    assert!(buf[(14, BODY)].modifier.contains(Modifier::UNDERLINED));
    assert!(buf[(65, BODY)].modifier.contains(Modifier::UNDERLINED));
    assert!(buf[(22, BODY)].modifier.contains(Modifier::REVERSED));
    assert!(buf[SAVE].modifier.contains(Modifier::REVERSED));
    assert_eq!(click(&mut a, SAVE).len(), 1);
}

#[test]
fn a_window_too_small_for_the_frame_draws_no_dialog_and_its_keys_still_work() {
    // 20 by 6 is one row short of the dialog's seven: nothing of it is drawn, nothing is
    // darkened, and the mouse does nothing.
    let mut a = filled((20, 6));
    rename(&mut a, "editor");
    let (t, rows) = screen(&a);
    assert!(rows.iter().all(|r| r.trim().is_empty()), "{rows:#?}");
    assert_eq!(
        t.backend().buffer()[(0, 0)].bg,
        Color::Rgb(0x1e, 0x1e, 0x2e)
    );
    assert!(click(&mut a, (0, 0)).is_empty());
    assert!(a.modal.is_some());
    assert_eq!(key(&mut a, ct::KeyCode::Enter).len(), 1);
    assert!(a.modal.is_none());
    a.on_server(ServerMsg::ActionResult(Ok(())));
    a.confirm_close_panel(PanelId(3));
    let (_, rows) = screen(&a);
    assert!(rows.iter().all(|r| r.trim().is_empty()), "{rows:#?}");
    assert_eq!(ch(&mut a, 'y'), [action(CLOSE_PANEL)]);
    // With the seventh row it is drawn, 18 columns wide, moved up to the first row.
    let mut a = filled((20, 7));
    rename(&mut a, "editor");
    let (t, rows) = screen(&a);
    assert_eq!(rows[1], "     Renam… esc     ");
    // Six columns between the field's paddings: the value scrolls to keep the cursor in.
    assert_eq!(rows[3], "       ditor        ");
    assert_eq!(rows[5], "          Save      ");
    let buf = t.backend().buffer();
    // The padding column on the left is the terminal's background darkened; the terminal's
    // screen (laid out for a wider window, cut here) its `panel` shade darkened.
    assert_eq!((buf[(0, 0)].bg, buf[(1, 0)].bg), (rgb(dim(BG)), PANEL));
    assert_eq!(
        (buf[(18, 6)].bg, buf[(19, 6)].bg),
        (PANEL, rgb(dim(PANEL_RGB)))
    );
    // Too small for deck: the message, no dialog.
    let mut a = filled((20, 4));
    rename(&mut a, "editor");
    let (_, rows) = screen(&a);
    assert!(rows.iter().all(|r| !r.contains("Rename")), "{rows:#?}");
}

#[test]
fn the_dialog_is_over_the_darkened_picker_and_the_terminal_cursor_is_hidden() {
    // The picker is 88 columns wide and the dialog 60: the picker's search field shows at
    // the dialog's left.
    let mut a = filled((200, 24));
    a.picker = Some(Picker::default());
    let plain = buffer(&a);
    // Alone, the picker is the topmost dialog: it is not darkened.
    let at = (0..24)
        .flat_map(|y| (0..199).map(move |x| (x, y)))
        .find(|at| plain[*at].symbol() == "e" && plain[(at.0 + 1, at.1)].symbol() == "a")
        .expect("the picker's search field");
    assert_eq!(plain[at].bg, PANEL);
    a.modal = Some(Modal::Confirm(Confirm::new(
        Target::Session("work".into()),
        "Kill session \"work\" and its 2 terminals?".into(),
    )));
    let (mut t, rows) = screen(&a);
    assert!(
        rows[usize::from(BODY)].contains("Kill session \"work\" and its 2 terminals?"),
        "{}",
        rows[usize::from(BODY)]
    );
    assert!(rows[usize::from(BUTTONS)].contains("Cancel   Kill"));
    // The picker under it is darkened with the rest of the screen.
    assert!(rows.iter().any(|r| r.contains("Search ses")), "{rows:#?}");
    let buf = t.backend().buffer().clone();
    assert_eq!(buf[at].fg, rgb(dim(a.outer.resolve(plain[at].fg))));
    assert_eq!(buf[at].bg, rgb(dim(a.outer.resolve_bg(plain[at].bg))));
    t.backend_mut().assert_cursor_position(Position::new(0, 0));
    // A press outside the dialog closes it and leaves the picker open.
    assert!(click(&mut a, (0, 0)).is_empty());
    assert!(a.modal.is_none() && a.picker.is_some());
}

#[test]
fn a_prompt_alone_hides_the_cursor_a_focused_terminal_would_show() {
    let mut a = app((80, 24));
    let id = a.mirror.focused_id().unwrap();
    let mut f = frame(true, (40, 10), vec![]);
    f.terminal = id;
    a.on_server(ServerMsg::Frame(f));
    // Without a dialog the cursor is at the terminal's cursor, not at (0, 0).
    let (mut t, _) = screen(&a);
    assert_ne!(t.get_cursor_position().unwrap(), Position::new(0, 0));
    rename(&mut a, "editor");
    let (mut t, _) = screen(&a);
    t.backend_mut().assert_cursor_position(Position::new(0, 0));
}

#[test]
fn a_message_is_an_undarkened_toast_over_a_confirmation_and_shows_in_a_prompt_itself() {
    let mut a = filled((80, 24));
    a.confirm_close_panel(PanelId(3));
    a.set_flash("copied 3 lines".into(), Instant::now(), false);
    let (t, rows) = screen(&a);
    let buf = t.backend().buffer();
    // A confirmation has no row for it: it is a toast at the top right, over the backdrop
    // and not darkened. 80 columns: 20 cells from column 58, on rows 1 to 3.
    assert_eq!(cols(&rows[2], 58, 78), "┃  copied 3 lines  ┃");
    assert!(!rows[usize::from(BODY)].contains("copied") && !rows[23].contains("copied"));
    assert_eq!((buf[(61, 2)].fg, buf[(61, 2)].bg), (TEXT, ELEMENT));
    assert_eq!(buf[(58, 2)].fg, crate::draw::color(a.theme.accent));
    assert_eq!((buf[(58, 1)].bg, buf[(77, 3)].bg), (ELEMENT, ELEMENT));
    // The cells around it are the backdrop's: the terminal's screen, on its shade, darkened,
    // and past the 71 columns the terminal is laid out for, the background darkened.
    for at in [(57, 2), (60, 0), (60, 4)] {
        assert_eq!(buf[at].bg, rgb(dim(PANEL_RGB)), "{at:?}");
    }
    assert_eq!(buf[(78, 2)].bg, rgb(dim(BG)));
    // A one-line input shows it under its field, and no toast does.
    rename(&mut a, "editor");
    let (_, rows) = screen(&a);
    assert!(rows[10].contains("copied 3 lines"), "{}", rows[10]);
    assert!(!rows[2].contains("copied"), "{}", rows[2]);
    assert!(a.placed_toasts().is_empty());
    // With no dialog it is a toast again.
    a.modal = None;
    let (_, rows) = screen(&a);
    assert_eq!(cols(&rows[2], 58, 78), "┃  copied 3 lines  ┃");
}

/// Asks to close the active panel with the prefix and `X`, as events that come at `at`.
fn ask_at(a: &mut App, at: Instant) {
    let prefix = ct::KeyEvent::new(ct::KeyCode::Char(' '), ct::KeyModifiers::ALT);
    let close = ct::KeyEvent::new(ct::KeyCode::Char('X'), ct::KeyModifiers::SHIFT);
    a.on_event(ct::Event::Key(prefix), at);
    a.on_event(ct::Event::Key(close), at);
    assert!(
        matches!(&a.modal, Some(Modal::Confirm(c)) if c.opened == Some(at)),
        "{:?}",
        a.modal
    );
}

#[test]
fn enter_presses_nothing_right_after_a_confirmation_opens_and_never_as_a_repeat() {
    let (press, repeat) = (ct::KeyEventKind::Press, ct::KeyEventKind::Repeat);
    let enter = ct::KeyCode::Enter;
    let ms = Duration::from_millis;
    let mut a = filled((80, 24));
    let t0 = Instant::now();
    ask_at(&mut a, t0);
    // `Enter` in the first 300 ms does nothing: the dialog stays, with `Close` still active.
    for wait in [0, 150, 299] {
        assert!(key_at(&mut a, enter, press, t0 + ms(wait)).is_empty());
        assert!(!cancel_active(&a), "after {wait} ms");
    }
    // A repeat never presses a button, however late it comes.
    assert!(key_at(&mut a, enter, repeat, t0 + ms(5000)).is_empty());
    assert!(!cancel_active(&a));
    // From 300 ms on, a press does.
    assert_eq!(
        key_at(&mut a, enter, press, t0 + ENTER_DELAY),
        [action(CLOSE_PANEL)]
    );
    assert!(a.modal.is_none());
    a.on_server(ServerMsg::ActionResult(Ok(())));
    // `y` works at once, and so do the keys that move the active button and a click.
    ask_at(&mut a, t0);
    let y = ct::KeyCode::Char('y');
    assert_eq!(key_at(&mut a, y, press, t0), [action(CLOSE_PANEL)]);
    a.on_server(ServerMsg::ActionResult(Ok(())));
    ask_at(&mut a, t0);
    key_at(&mut a, ct::KeyCode::Left, press, t0);
    assert!(cancel_active(&a));
    key_at(&mut a, ct::KeyCode::Tab, repeat, t0);
    assert!(!cancel_active(&a));
    assert_eq!(click(&mut a, CLOSE), [action(CLOSE_PANEL)]);
    a.on_server(ServerMsg::ActionResult(Ok(())));
    // On `Cancel` the delay holds too: an early `Enter` does not close the dialog.
    ask_at(&mut a, t0);
    key_at(&mut a, ct::KeyCode::Left, press, t0);
    assert!(key_at(&mut a, enter, press, t0 + ms(100)).is_empty());
    assert!(cancel_active(&a));
    assert!(key_at(&mut a, enter, press, t0 + ms(400)).is_empty());
    assert!(a.modal.is_none());
}

#[test]
fn the_enter_that_chose_close_in_a_menu_does_not_also_confirm_it() {
    let (press, repeat) = (ct::KeyEventKind::Press, ct::KeyEventKind::Repeat);
    let enter = ct::KeyCode::Enter;
    let mut a = filled((80, 24));
    let t0 = Instant::now();
    // The row menu of the active panel, with `Close` highlighted.
    a.open_row_menu(Sel::Panel(ProjectId(1), PanelId(3)), (5, 5));
    key_at(&mut a, ct::KeyCode::Down, press, t0);
    // Enter chooses `Close`: the confirmation opens. The key is still down, so the terminal
    // sends it again, as a repeat (the kitty protocol) or as another press (a legacy one).
    assert!(key_at(&mut a, enter, press, t0).is_empty());
    assert!(a.context.is_none());
    assert!(matches!(a.modal, Some(Modal::Confirm(_))), "{:?}", a.modal);
    let later = t0 + Duration::from_millis(40);
    assert!(key_at(&mut a, enter, repeat, later).is_empty());
    assert!(key_at(&mut a, enter, press, later).is_empty());
    assert!(matches!(a.modal, Some(Modal::Confirm(_))), "{:?}", a.modal);
    // A deliberate `Enter` afterwards confirms.
    assert_eq!(
        key_at(&mut a, enter, press, t0 + ENTER_DELAY),
        [action(CLOSE_PANEL)]
    );

    // A one-line input: a repeat never saves, a press does at once.
    let mut a = filled((80, 24));
    rename(&mut a, "editor");
    assert!(key_at(&mut a, enter, repeat, t0).is_empty());
    assert!(matches!(a.modal, Some(Modal::Prompt(_))));
    assert_eq!(key_at(&mut a, enter, press, t0).len(), 1);
    assert!(a.modal.is_none());
    // The `Enter` held on another dialog does not also create a space in the directory
    // picker; a press does.
    a.cwd = "/work/proj".into();
    a.open_new_project();
    assert!(key_at(&mut a, enter, repeat, t0).is_empty());
    assert!(a.dirs.is_some());
    assert_eq!(key_at(&mut a, enter, press, t0).len(), 1);
    assert!(a.dirs.is_none());
}

#[test]
fn text_too_long_for_the_window_is_cut_to_the_rows_that_fit() {
    let question = "Close space \"a-rather-long-space-name-indeed\" and its 12 terminals?";
    // 30 by 7: 28 columns from column 1, 20 of text, and one row for the question, which
    // wraps to four. The dialog is drawn with its first line, ending in `…`.
    let mut a = filled((30, 7));
    ask(&mut a, question);
    let (t, rows) = screen(&a);
    let part = |rows: &[String], y: usize| cols(&rows[y], 1, 29).trim_end().to_string();
    assert_eq!(part(&rows, 1), "    Close terminal   esc");
    assert_eq!(part(&rows, 3), "    Close space…");
    assert_eq!(part(&rows, 4), "");
    assert_eq!(part(&rows, 5), "         Cancel   Close");
    let buf = t.backend().buffer();
    assert_eq!((buf[(1, 0)].bg, buf[(28, 6)].bg), (PANEL, PANEL));
    assert_eq!(buf[(5, 3)].fg, MUTED);
    // It acts where it is drawn.
    assert_eq!(click(&mut a, (19, 5)).len(), 1);
    assert!(a.modal.is_none());
    // One more row: two lines, the second cut inside the long word to make room for `…`.
    let mut a = filled((30, 8));
    ask(&mut a, question);
    let (_, rows) = screen(&a);
    assert_eq!(part(&rows, 3), "    Close space");
    let second = part(&rows, 4);
    assert_eq!(second, "    \"a-rather-long-spac…");
    assert_eq!(second.trim_start().chars().count(), 20);
    assert_eq!(part(&rows, 6), "         Cancel   Close");
    // With the rows for all of it nothing is cut.
    let mut a = filled((30, 24));
    ask(&mut a, question);
    let (_, rows) = screen(&a);
    let lines: Vec<String> = (9..13).map(|y| part(&rows, y)).collect();
    assert_eq!(
        lines,
        [
            "    Close space",
            "    \"a-rather-long-space",
            "    -name-indeed\" and",
            "    its 12 terminals?"
        ]
    );
    assert!(rows.iter().all(|r| !r.contains('…') || r.contains("esc")));
    // Under 7 rows there is no dialog at all.
    let mut a = filled((30, 6));
    ask(&mut a, question);
    assert!(a.shown_dialog().is_none());
}

#[test]
fn a_refusal_with_no_row_in_the_dialog_is_a_toast_over_it() {
    let reason = "name must not be empty";
    let toast = format!("┃  {reason}  ┃");
    // 7 rows: the one-line input takes them all, and has no row for a message under its
    // field. The dialog stays, and the message is a toast over its top right corner: 28
    // cells from column 50, on rows 1 to 3, with the error's bars.
    let mut a = filled((80, 7));
    rename(&mut a, "editor");
    assert!(a.placed_toasts().is_empty());
    a.set_flash(reason.into(), Instant::now(), true);
    let (t, rows) = screen(&a);
    assert!(rows[1].contains("Rename panel"), "{}", rows[1]);
    assert!(rows[3].contains("editor"), "{}", rows[3]);
    assert!(rows[5].contains("Save"), "{}", rows[5]);
    assert!(!a.dialog_shows_flash() && a.bar().is_none());
    assert_eq!(cols(&rows[2], 50, 78), toast);
    let buf = t.backend().buffer();
    assert_eq!((buf[(50, 2)].fg, buf[(77, 2)].fg), (Color::Red, Color::Red));
    assert_eq!((buf[(53, 2)].fg, buf[(53, 2)].bg), (TEXT, ELEMENT));
    // 8 rows: the row under the field shows it, and no toast does.
    let mut a = filled((80, 8));
    rename(&mut a, "editor");
    a.set_flash(reason.into(), Instant::now(), true);
    let (t, rows) = screen(&a);
    assert_eq!(cols(&rows[4], 10, 70).trim_end(), format!("    {reason}"));
    assert_eq!(t.backend().buffer()[(14, 4)].fg, Color::Red);
    assert!(rows[6].contains("Save") && !rows[2].contains(reason));
    assert!(a.dialog_shows_flash() && a.placed_toasts().is_empty());
    // A reason that wraps is cut to that one row, with `…`.
    let long = "the name is much too long for a panel and it was refused by the daemon";
    a.set_flash(long.into(), Instant::now(), true);
    let (_, rows) = screen(&a);
    assert_eq!(
        cols(&rows[4], 10, 70).trim_end(),
        "    the name is much too long for a panel and it was…"
    );
    assert!(rows[6].contains("Save"), "{}", rows[6]);
    // 6 rows: no dialog is drawn, and the message is a toast as well.
    let mut a = filled((80, 6));
    rename(&mut a, "editor");
    a.set_flash(reason.into(), Instant::now(), true);
    let (t, rows) = screen(&a);
    assert!(a.shown_dialog().is_none());
    assert_eq!(cols(&rows[2], 50, 78), toast);
    assert_eq!(t.backend().buffer()[(50, 2)].fg, Color::Red);
    // And the prompt still takes its keys.
    assert_eq!(key(&mut a, ct::KeyCode::Enter).len(), 1);
}
