//! The hover tooltip of a sidebar row whose text is cut: shown after `TIP_DELAY`, in full,
//! across the sidebar's edge, and taken down by anything but resting on the row.

use std::time::{Duration, Instant};

use deck_core::agents::{AgentKind, AgentStatus};
use deck_core::config::Config;
use deck_core::model::{PanelId, SessionView, TerminalId};
use deck_core::protocol::ServerMsg;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;

use crate::app::{App, TIP_DELAY};
use crate::draw::draw;
use crate::icons_tests::agent;
use crate::mirror::tests::{frame, mockup};

const NAME: &str = "This is a long session title that we could not display";
const ACTIVITY: &str = "running some long command in here with arguments";

/// The row of the `editor` panel, under the padding row, the header, its blank row and the
/// space's row; and the row of its activity line.
const ROW: u16 = 4;
const LINE: u16 = 5;

/// `mockup()` with the `editor` panel (3, on `ROW`; its activity line on `LINE`) renamed to
/// `name` and running an idle agent (no spinner timer) whose line is `activity`.
fn view(name: &str, activity: &str) -> SessionView {
    let mut view = mockup();
    let panel = view
        .projects
        .iter_mut()
        .flat_map(|p| &mut p.panels)
        .find(|p| p.id == PanelId(3))
        .unwrap();
    panel.name = name.to_string();
    let terminal = panel
        .terminals
        .iter_mut()
        .find(|t| t.id == TerminalId(31))
        .unwrap();
    let mut state = agent(AgentKind::Claude, AgentStatus::Idle);
    state.activity = Some(activity.to_string());
    terminal.agent = Some(state);
    view
}

fn app(view: SessionView) -> App {
    let config = Config {
        sidebar_width: 28,
        ..Config::default()
    };
    let mut app = App::new(&config, (100, 24), &[]);
    app.on_server(ServerMsg::SessionView(view));
    let mut f = frame(true, (40, 10), vec![]);
    f.terminal = TerminalId(31);
    app.on_server(ServerMsg::Frame(f));
    app
}

fn buffer(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

fn line(buf: &Buffer, y: u16) -> String {
    (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
}

/// The column (in cells of one character each) where `needle` starts on `row`.
fn col(row: &str, needle: &str) -> Option<usize> {
    row.find(needle).map(|at| row[..at].chars().count())
}

/// Draws (the sidebar notes which texts it cut, as a real draw before any pointer move
/// does), then moves the pointer onto `row`.
fn hover(a: &mut App, row: u16, now: Instant) {
    buffer(a);
    a.on_event(
        ct::Event::Mouse(ct::MouseEvent {
            kind: ct::MouseEventKind::Moved,
            column: 8,
            row,
            modifiers: ct::KeyModifiers::NONE,
        }),
        now,
    );
}

/// Rests the pointer on `row` and lets `after` pass on the clock.
fn rest(a: &mut App, row: u16, start: Instant, after: Duration) -> Buffer {
    hover(a, row, start);
    a.tick(start + after);
    buffer(a)
}

#[test]
fn a_cut_row_is_shown_in_full_after_the_delay() {
    let mut a = app(view(NAME, ACTIVITY));
    let t0 = Instant::now();
    let before = rest(&mut a, ROW, t0, TIP_DELAY - Duration::from_millis(1));
    assert!(line(&before, ROW).contains('…'), "{}", line(&before, ROW));
    assert!(!line(&before, ROW).contains(NAME));
    a.tick(t0 + TIP_DELAY);
    let after = buffer(&a);
    assert_eq!(
        col(&line(&after, ROW), NAME),
        Some(5),
        "{}",
        line(&after, ROW)
    );
    // Its activity line expands with it, from the same column as in the sidebar.
    assert_eq!(
        col(&line(&after, LINE), ACTIVITY),
        Some(5),
        "{}",
        line(&after, LINE)
    );
}

#[test]
fn the_wake_deadline_is_the_tooltips_while_it_waits() {
    let mut a = app(view(NAME, ACTIVITY));
    let t0 = Instant::now();
    hover(&mut a, ROW, t0);
    assert_eq!(a.wake_deadline(), Some(t0 + TIP_DELAY));
    a.tick(t0 + TIP_DELAY);
    assert!(a.wake_deadline().is_none_or(|at| at != t0 + TIP_DELAY));
}

#[test]
fn a_row_that_fits_has_no_tooltip() {
    let mut a = app(view("editor", "thinking"));
    let t0 = Instant::now();
    let plain = buffer(&a);
    hover(&mut a, ROW, t0);
    // No timer runs for it: nothing to redraw.
    assert_eq!(a.wake_deadline(), None);
    let shown = rest(&mut a, ROW, t0, TIP_DELAY);
    // Only the hover background differs from a draw without the pointer: the panel area
    // past the sidebar is untouched.
    let past = |b: &Buffer| line(b, ROW).chars().skip(30).collect::<String>();
    assert_eq!(past(&shown), past(&plain));
}

#[test]
fn the_tooltip_follows_the_pointer_and_any_other_input_takes_it_down() {
    let mut a = app(view(NAME, ACTIVITY));
    let t0 = Instant::now();
    rest(&mut a, ROW, t0, TIP_DELAY);
    assert!(line(&buffer(&a), ROW).contains(NAME));
    // Moving within the same row keeps it.
    hover(&mut a, LINE, t0 + TIP_DELAY);
    assert!(line(&buffer(&a), ROW).contains(NAME));
    // A key takes it down; resting again on the row starts the delay over.
    a.on_event(
        ct::Event::Key(ct::KeyEvent::new(
            ct::KeyCode::Char('x'),
            ct::KeyModifiers::NONE,
        )),
        t0 + TIP_DELAY,
    );
    assert!(!line(&buffer(&a), ROW).contains(NAME));
    // Another row: the delay starts over there and the first row's tooltip stays down.
    let t1 = t0 + TIP_DELAY * 2;
    rest(&mut a, LINE + 1, t1, TIP_DELAY / 2);
    assert!(a.hover.is_some(), "`claude`, the row under the line");
    assert!(!line(&buffer(&a), ROW).contains(NAME));
}

#[test]
fn leaving_the_row_before_the_delay_shows_nothing() {
    let mut a = app(view(NAME, ACTIVITY));
    let t0 = Instant::now();
    hover(&mut a, ROW, t0);
    buffer(&a);
    hover(&mut a, 20, t0 + TIP_DELAY / 2);
    a.tick(t0 + TIP_DELAY);
    assert!(!line(&buffer(&a), ROW).contains(NAME));
}

/// The words of `row` from column `from` on, trimmed.
fn text_from(row: &str, from: usize) -> String {
    row.chars()
        .skip(from)
        .collect::<String>()
        .trim()
        .to_string()
}

#[test]
fn a_long_text_wraps_at_words_within_sixty_columns() {
    // Texts from column 5: the box is 60 columns at most, so a line holds 59.
    let long = "word ".repeat(30);
    let long = long.trim();
    let mut a = app(view(long, ACTIVITY));
    let shown = rest(&mut a, ROW, Instant::now(), TIP_DELAY);
    let mut lines = Vec::new();
    for y in ROW..ROW + 3 {
        let row = line(&shown, y);
        let text = text_from(&row, 5);
        assert!(text.len() <= 59, "{y}: {row}");
        assert!(text.split(' ').all(|w| w == "word"), "{y}: {row}");
        lines.push(text);
    }
    assert_eq!(lines.join(" "), long);
    // The activity line follows the name's last line, from its own column.
    assert_eq!(
        col(&line(&shown, ROW + 3), ACTIVITY),
        Some(5),
        "{}",
        line(&shown, ROW + 3)
    );
    // Past the box the panels show again.
    assert!(line(&shown, ROW).chars().skip(64).all(|c| c != 'w'));
}

#[test]
fn a_short_text_stays_on_one_line_and_the_box_reaches_the_sidebars_edge() {
    // 24 cells from column 5: cut in the sidebar (27 columns before its separator), and on one
    // line in the box, which covers the row past the separator.
    let name = "Apple-style redesign one";
    let mut a = app(view(name, "build"));
    rest(&mut a, ROW, Instant::now(), TIP_DELAY);
    let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, a.size.0, a.size.1));
    for y in 0..a.size.1 {
        buf.set_string(
            0,
            y,
            "Z".repeat(usize::from(a.size.0)),
            ratatui::style::Style::new(),
        );
    }
    crate::sidebar::draw_tip(&mut buf, &a);
    let row = line(&buf, ROW);
    assert!(row.starts_with(&format!("ZZZZZ{name} ")), "{row}");
    let end = row.chars().skip(5).position(|c| c == 'Z').map(|at| at + 5);
    assert!(end.is_some_and(|end| end >= 27), "{row}");
    assert!(line(&buf, LINE).contains("build"), "{}", line(&buf, LINE));
}

#[test]
fn the_tooltip_shows_five_lines_at_most_and_ends_with_an_ellipsis() {
    let long = "word ".repeat(100);
    let mut a = app(view(long.trim(), ACTIVITY));
    let shown = rest(&mut a, ROW, Instant::now(), TIP_DELAY);
    for y in ROW..ROW + 4 {
        assert!(!line(&shown, y).contains('…'), "{y}: {}", line(&shown, y));
    }
    let last = text_from(&line(&shown, ROW + 4), 5);
    assert!(last.ends_with("word…"), "{last}");
    // The activity line has no room left.
    assert!(!line(&shown, ROW + 5).contains(ACTIVITY));
}

#[test]
fn a_tooltip_near_the_bottom_is_moved_up_into_the_window() {
    let long = "word ".repeat(30);
    let mut a = app(view(long.trim(), ACTIVITY));
    rest(&mut a, ROW, Instant::now(), TIP_DELAY);
    // A window 6 rows tall: the 4 lines from row 4 would end past it, so they start at row 2.
    let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 100, 6));
    crate::sidebar::draw_tip(&mut buf, &a);
    assert!(line(&buf, 2).contains("word word"), "{}", line(&buf, 2));
    assert_eq!(col(&line(&buf, 5), ACTIVITY), Some(5), "{}", line(&buf, 5));
}

#[test]
fn the_tooltip_blanks_what_was_under_it() {
    let mut a = app(view(NAME, ACTIVITY));
    rest(&mut a, ROW, Instant::now(), TIP_DELAY);
    // Whatever the panels drew under the box (text, image placeholders) must not show
    // through: draw the tooltip over a screen full of `Z`.
    let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, a.size.0, a.size.1));
    for y in 0..a.size.1 {
        buf.set_string(
            0,
            y,
            "Z".repeat(usize::from(a.size.0)),
            ratatui::style::Style::new(),
        );
    }
    crate::sidebar::draw_tip(&mut buf, &a);
    // The box runs a cell past the longer text (the name), on both lines. The hovered row
    // keeps what it drew before its text; the row under it is blanked from the window's left.
    let right = 5 + NAME.len() + 1;
    for y in [ROW, LINE] {
        let row = line(&buf, y);
        let from = if y == ROW { 5 } else { 0 };
        let inside: String = row.chars().skip(from).take(right - from).collect();
        assert!(!inside.contains('Z'), "{y}: {row}");
        assert_eq!(row.chars().nth(right), Some('Z'), "{y}: {row}");
    }
    assert!(
        line(&buf, ROW).starts_with("ZZZZZThis"),
        "{}",
        line(&buf, ROW)
    );
    assert!(line(&buf, ROW).contains(&format!("{NAME} Z")));
    assert!(line(&buf, LINE).contains(&format!("{ACTIVITY}       ")));
}

#[test]
fn a_name_deck_cut_when_it_made_it_is_shown_in_full() {
    // The daemon names the panel after its agent's title, cut to 32 cells.
    let title = "Homepage header glass tiles and the pinned rail layout";
    let kept: String = title.chars().take(31).collect();
    let mut v = view(&format!("{kept}…"), ACTIVITY);
    let panel = v
        .projects
        .iter_mut()
        .flat_map(|p| &mut p.panels)
        .find(|p| p.id == PanelId(3))
        .unwrap();
    panel.name_source = deck_core::model::NameSource::Auto;
    panel.terminals[0].title = Some(format!("✳ {title}"));
    let mut a = app(v);
    let shown = rest(&mut a, ROW, Instant::now(), TIP_DELAY);
    assert!(line(&shown, ROW).contains(title), "{}", line(&shown, ROW));
    // A name the user gave stays as given.
    let mut v = view(&format!("{kept}…"), ACTIVITY);
    let panel = v
        .projects
        .iter_mut()
        .flat_map(|p| &mut p.panels)
        .find(|p| p.id == PanelId(3))
        .unwrap();
    panel.name_source = deck_core::model::NameSource::Manual;
    panel.terminals[0].title = Some(title.to_string());
    let mut a = app(v);
    let shown = rest(&mut a, ROW, Instant::now(), TIP_DELAY);
    assert!(!line(&shown, ROW).contains(title));
    assert!(line(&shown, ROW).contains(&format!("{kept}…")));
}
