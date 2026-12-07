//! The floating bar's look and the toasts, end to end: the real `deck` in a PTY whose
//! terminal tells its colours (the filled look) or does not (the bordered look), read back
//! cell by cell.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{NamedColor, Rgb};
use support::{ACCENT, Builder, Color, Harness, TIMEOUT, Toast, ToastLevel, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
/// The window's last row, where the bar floats.
const LAST: usize = 23;

/// The terminal the spec's reference (`mock.py`) is drawn for: Catppuccin Mocha.
const MOCHA: ((u8, u8, u8), (u8, u8, u8)) = ((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e));

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Spec(Rgb { r, g, b })
}

/// `mock.py`'s `ELEMENT` and `MUTED` for that terminal, and its background behind a dialog.
const ELEMENT: Color = rgb(0x2d, 0x2e, 0x3f);
const MUTED: Color = rgb(0x93, 0x99, 0xb2);
/// `mock.py`'s `PANEL`, the shade a terminal's default cells are drawn on, and that shade
/// behind a dialog.
const PANEL: Color = rgb(0x25, 0x25, 0x36);
const DIM_PANEL: Color = rgb(0x0f, 0x0f, 0x16);
/// The `warning` and `error` roles, and the bordered look's `muted`.
const WARNING: Color = Color::Indexed(3);
const ERROR: Color = Color::Indexed(1);
const BRIGHT_BLACK: Color = Color::Indexed(8);

/// The terminal's own text colour and background: what a cell deck does not colour has.
const TEXT: Color = Color::Named(NamedColor::Foreground);
const DEFAULT_BG: Color = Color::Named(NamedColor::Background);

/// `deck` with the sidebar on and a config the daemon looks at often, once its first prompt
/// is up.
fn deck(builder: Builder) -> Harness {
    let h = builder
        .config_unset("sidebar")
        .env("SHELL", "/bin/sh")
        .env("DECK_TEST_CONFIG_POLL_MS", "200")
        .deck();
    h.wait_for_shell(TIMEOUT);
    h
}

/// The filled look, on the terminal of `mock.py`.
fn mocha() -> Harness {
    deck(Harness::builder(SIZE).colors(MOCHA.0, MOCHA.1))
}

/// The bordered look: the terminal does not tell its colours.
fn bordered() -> Harness {
    deck(Harness::builder(SIZE).silent_colors())
}

/// Replaces the config with the harness's own keys and `extra`, the way editors save.
fn write_config(h: &Harness, extra: &str) {
    let path = h.home().path().join("config.toml");
    let tmp = path.with_extension("toml.tmp");
    let base = "shell = \"/bin/sh\"\nshell_args = []\nnotify = \"terminal\"\n";
    fs::write(&tmp, format!("{base}{extra}")).unwrap();
    fs::rename(&tmp, path).unwrap();
}

/// A config the daemon refuses: its error is a notice, 6 seconds long.
fn break_config(h: &Harness) -> Toast {
    write_config(h, "[theme]\naccent = \"blu\"\n");
    h.wait_for_toast("config.toml:5:10:", TIMEOUT)
}

/// The last row, one character per cell.
fn last_row(h: &Harness) -> String {
    h.text_at(LAST, 0, usize::from(SIZE.0))
}

/// The column where `text` starts on the last row.
fn on_bar(h: &Harness, text: &str) -> Option<usize> {
    let row = last_row(h);
    row.find(text).map(|i| row[..i].chars().count())
}

/// Arms the prefix and gives the column of the bar's first cell.
fn arm(h: &mut Harness) -> usize {
    h.send_bytes(PREFIX);
    wait_until("the prefix bar", TIMEOUT, || {
        on_bar(h, "  PREFIX  esc cancel  ? commands  ").is_some()
    });
    on_bar(h, "  PREFIX").unwrap()
}

/// Whether every cell of a toast has the background `bg`.
fn toast_bg(h: &Harness, toast: &Toast, bg: Color) -> bool {
    (toast.row..toast.row + toast.height)
        .all(|y| (toast.col..toast.col + toast.width).all(|x| h.cell(y, x).bg == bg))
}

#[test]
fn an_unbound_key_after_the_prefix_is_a_toast_and_the_bar_shows_only_the_mode() {
    let mut h = mocha();
    let x = arm(&mut h);
    h.capture("prefix-bar");
    // The bar: 34 cells centred in the 71 columns after the sidebar (the odd one on the
    // right), on the element shade.
    assert_eq!(x, 47);
    assert_eq!(h.text_at(LAST, x, 34), "  PREFIX  esc cancel  ? commands  ");
    for at in x..x + 34 {
        assert_eq!(h.cell(LAST, at).bg, ELEMENT, "column {at}");
        assert!(!h.cell(LAST, at).inverse(), "column {at}");
    }
    // Beside it, the terminal's block: its last row is the panel area's.
    assert_eq!(h.cell(LAST, x - 1).bg, PANEL);
    assert_eq!(h.cell(LAST, x + 34).bg, PANEL);
    // The mode's name: bold, in accent, with no fill. A hint: its key bold in the text
    // colour, its label muted.
    let name = h.cell(LAST, x + 2);
    assert_eq!((name.ch, name.fg, name.bold()), ('P', ACCENT, true));
    let key = h.cell(LAST, x + 10);
    assert_eq!((key.ch, key.fg, key.bold()), ('e', TEXT, true));
    let label = h.cell(LAST, x + 14);
    assert_eq!((label.ch, label.fg, label.bold()), ('c', MUTED, false));

    // An unbound key: its message is a toast at the top right, two columns from the edge.
    h.send_keys("z");
    let toast = h.wait_for_toast("no binding for z", TIMEOUT);
    h.capture("info-toast");
    assert_eq!(
        toast,
        Toast {
            row: 1,
            col: 76,
            width: 22,
            height: 3,
            level: ToastLevel::Info,
            lines: vec!["no binding for z".into()],
        }
    );
    assert_eq!(h.text_at(2, 76, 22), "┃  no binding for z  ┃");
    assert!(toast_bg(&h, &toast, ELEMENT), "{}", h.screen_text());
    for y in 1..4 {
        assert_eq!((h.cell(y, 76).ch, h.cell(y, 76).fg), ('┃', ACCENT));
        assert_eq!((h.cell(y, 97).ch, h.cell(y, 97).fg), ('┃', ACCENT));
    }
    let text = h.cell(2, 79);
    assert_eq!((text.ch, text.fg, text.bold()), ('n', TEXT, false));
    // Around it, the terminal's block, which reaches the window's right edge.
    for at in [(2, 75), (2, 98), (2, 99), (0, 80), (4, 80)] {
        assert_eq!(h.cell(at.0, at.1).bg, PANEL, "{at:?}");
    }
    wait_until("the toast to go", TIMEOUT, || {
        h.cell(2, 76).ch == ' ' && h.cell(2, 99).bg == PANEL
    });
    // The bar went with the prefix, and no message was ever its.
    wait_until("the bar to go", TIMEOUT, || on_bar(&h, "PREFIX").is_none());
    assert!(!last_row(&h).contains("no binding"), "{}", last_row(&h));
}

#[test]
fn a_config_error_is_an_error_toast_that_wraps_over_the_scroll_bar() {
    let mut h = mocha();
    // Scroll mode, scrolled back: the bar shows the position, muted, after the name.
    h.send_keys("seq 1 200\r");
    // A number only the output has (the command's own `200` is on screen at once).
    h.wait_for_text("199", TIMEOUT);
    h.send_bytes(PREFIX);
    h.send_keys("v");
    wait_until("the scroll bar", TIMEOUT, || on_bar(&h, "SCROLL").is_some());
    h.send_keys("\x1b[<64;60;6M");
    let hints = "  q exit  v select  / search  y copy  ";
    wait_until("the position", TIMEOUT, || {
        last_row(&h).contains("  SCROLL  3/") && last_row(&h).contains(hints)
    });
    h.capture("scroll-bar");
    let name = on_bar(&h, "SCROLL").unwrap();
    // Two columns after the six of the name.
    let position = h.cell(LAST, name + 8);
    assert_eq!(
        (position.ch, position.fg, position.bold(), position.bg),
        ('3', MUTED, false, ELEMENT)
    );
    let name = h.cell(LAST, name);
    assert_eq!((name.fg, name.bold(), name.bg), (ACCENT, true, ELEMENT));

    // The config error: longer than a toast is wide, so it wraps at spaces.
    let toast = break_config(&h);
    let seen = Instant::now();
    h.capture("error-toast");
    assert_eq!(toast.level, ToastLevel::Error);
    assert_eq!((toast.row, toast.col + toast.width), (1, 98));
    assert!(toast.width <= 60, "{toast:?}");
    assert!(toast.lines.len() > 1, "{toast:?}");
    assert_eq!(toast.height, toast.lines.len() + 2);
    assert!(
        toast.lines.iter().all(|l| l.chars().count() <= 54),
        "{toast:?}"
    );
    assert!(
        toast.text().ends_with("(kept the previous config)"),
        "{toast:?}"
    );
    assert!(toast_bg(&h, &toast, ELEMENT), "{}", h.screen_text());
    for y in toast.row..toast.row + toast.height {
        for x in [toast.col, toast.col + toast.width - 1] {
            assert_eq!((h.cell(y, x).ch, h.cell(y, x).fg), ('┃', ERROR), "{y},{x}");
        }
    }
    assert_eq!(h.cell(toast.row + 1, toast.col + 3).fg, TEXT);
    // The bar keeps its mode and takes nothing of the message.
    assert!(last_row(&h).contains(hints), "{}", last_row(&h));
    assert!(!last_row(&h).contains("config"), "{}", last_row(&h));

    // A click on the toast dismisses it, well before its 6 seconds are over.
    h.click(toast.row + 1, toast.col + 5);
    h.wait_for_no_toast("config.toml", Duration::from_secs(3));
    assert!(seen.elapsed() < Duration::from_secs(5));
    assert!(on_bar(&h, "SCROLL").is_some(), "the click reached no mode");
}

#[test]
fn a_toast_over_an_open_confirmation_is_not_darkened() {
    let mut h = mocha();
    h.send_bytes(PREFIX);
    h.send_keys("x");
    h.wait_for_dialog("Close terminal", TIMEOUT);
    wait_until("the backdrop", TIMEOUT, || h.cell(2, 60).bg == DIM_PANEL);
    let toast = break_config(&h);
    h.capture("toast-over-dialog");
    // The toast has its own colours; the cells around it are the backdrop's (the block's
    // shade, darkened).
    assert!(toast_bg(&h, &toast, ELEMENT), "{}", h.screen_text());
    assert_eq!(h.cell(toast.row, toast.col).fg, ERROR);
    assert_eq!(h.cell(toast.row + 1, toast.col + 3).fg, TEXT);
    assert_eq!(h.cell(toast.row + 1, toast.col - 1).bg, DIM_PANEL);
    assert_eq!(h.cell(toast.row + 1, toast.col + toast.width).bg, DIM_PANEL);
    assert_eq!(h.cell(0, toast.col + 3).bg, DIM_PANEL);
    // The dialog is still open, and a click on the toast leaves it so.
    h.click(toast.row + 1, toast.col + 5);
    h.wait_for_no_toast("config.toml", Duration::from_secs(3));
    assert!(h.dialog("Close terminal").is_some(), "{}", h.screen_text());
    assert_eq!(h.cell(2, 60).bg, DIM_PANEL);
}

#[test]
fn the_bordered_look_draws_the_bar_and_the_toasts_in_the_same_cells() {
    let mut shaded = mocha();
    let mut lined = bordered();
    // The bar: the same cells, on the status background, with the name in warning,
    // reversed through the column on each of its sides.
    let x = arm(&mut lined);
    assert_eq!(arm(&mut shaded), x);
    lined.capture("bordered-bar");
    assert_eq!(lined.text_at(LAST, x, 34), shaded.text_at(LAST, x, 34));
    for at in x..x + 34 {
        let cell = lined.cell(LAST, at);
        assert_eq!(cell.bg, DEFAULT_BG, "column {at}");
        assert_eq!(cell.inverse(), (x + 1..x + 9).contains(&at), "column {at}");
    }
    let name = lined.cell(LAST, x + 2);
    assert_eq!((name.ch, name.fg), ('P', WARNING));
    let key = lined.cell(LAST, x + 10);
    assert_eq!((key.ch, key.bold()), ('e', true));
    let label = lined.cell(LAST, x + 14);
    assert_eq!(
        (label.ch, label.fg, label.bold()),
        ('c', BRIGHT_BLACK, false)
    );

    // A toast: the same block and cells on the overlay background, with the two bars and
    // no border line.
    let toast = break_config(&lined);
    lined.capture("bordered-toast");
    assert_eq!(break_config(&shaded), toast);
    assert!(
        toast_bg(&lined, &toast, DEFAULT_BG),
        "{}",
        lined.screen_text()
    );
    for y in toast.row..toast.row + toast.height {
        for at in toast.col..toast.col + toast.width {
            assert_eq!(lined.cell(y, at).ch, shaded.cell(y, at).ch, "{y},{at}");
            assert_eq!(lined.cell(y, at).fg, shaded.cell(y, at).fg, "{y},{at}");
        }
    }
    assert_eq!(lined.cell(toast.row, toast.col).fg, ERROR);
    assert_eq!(
        lined
            .text_at(toast.row, toast.col + 1, toast.width - 2)
            .trim(),
        ""
    );
}
