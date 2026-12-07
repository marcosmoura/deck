//! The two looks of the sidebar, end to end: the real `deck` in a PTY whose terminal tells
//! its colours (the filled look) or does not (the bordered look), read back cell by cell.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::thread::sleep;
use std::time::Duration;

use alacritty_terminal::vte::ansi::{NamedColor, Rgb};
use support::{ACCENT, Builder, Color, Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
/// The sidebar's width, and so the column of its separator.
const W: usize = 28;
/// The header's row, the space's and its first panel's; the bottom bar's.
const HEAD: usize = 1;
const SPACE: usize = 3;
const PANEL: usize = 4;
const BAR: usize = 22;

/// The terminal the spec's reference (`mock.py`) is drawn for: Catppuccin Mocha.
const MOCHA: ((u8, u8, u8), (u8, u8, u8)) = ((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e));

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Spec(Rgb { r, g, b })
}

/// The terminal's own text colour and background: what a cell deck does not colour has.
const TEXT: Color = Color::Named(NamedColor::Foreground);
const DEFAULT_BG: Color = Color::Named(NamedColor::Background);

/// `deck` with the sidebar on and two panels, the second one active: the space on row 3,
/// the first panel on row 4 and the active one on row 5.
fn two_panels(builder: Builder) -> Harness {
    let mut h = builder.config_unset("sidebar").deck();
    h.wait_for_shell(TIMEOUT);
    h.send_bytes(PREFIX);
    h.send_keys("c");
    wait_until("two panels, the second active", TIMEOUT, || {
        h.is_active_row(PANEL + 1) && !h.is_active_row(PANEL)
    });
    h
}

/// Pointer motion with no button held, to the 0-based cell.
fn hover_at(h: &mut Harness, column: usize, row: usize) {
    h.send_keys(&format!("\x1b[<35;{};{}M", column + 1, row + 1));
}

fn click_at(h: &mut Harness, column: usize, row: usize) {
    h.send_keys(&format!("\x1b[<0;{};{}M", column + 1, row + 1));
    h.send_keys(&format!("\x1b[<0;{};{}m", column + 1, row + 1));
}

/// Whether the cells of `row` from column 0 to `to` (exclusive) all have the background `bg`.
fn row_bg(h: &Harness, row: usize, to: usize, bg: Color) -> bool {
    (0..to).all(|x| h.cell(row, x).bg == bg)
}

/// The character and foreground of the separator column, when every row has the same.
fn separator(h: &Harness, column: usize) -> Option<(char, Color)> {
    let at = |y: usize| (h.cell(y, column).ch, h.cell(y, column).fg);
    (1..usize::from(SIZE.1))
        .all(|y| at(y) == at(0))
        .then(|| at(0))
}

#[test]
fn the_filled_sidebar_has_the_shades_the_bar_and_the_grey_of_the_reference() {
    let (panel, element, selected) = (
        rgb(0x25, 0x25, 0x36),
        rgb(0x2d, 0x2e, 0x3f),
        rgb(0x36, 0x37, 0x49),
    );
    let muted = rgb(0x93, 0x99, 0xb2);
    let mut h = two_panels(Harness::builder(SIZE).colors(MOCHA.0, MOCHA.1));
    h.capture("filled-expanded");
    // The sidebar and its separator column: the `panel` shade on every row but the active
    // one, whose `selected` shade reaches the surface's edge, the separator column included.
    // The separator is blank, and the terminals keep the default background.
    for y in 0..usize::from(SIZE.1) {
        let bg = if y == PANEL + 1 { selected } else { panel };
        assert!(row_bg(&h, y, W + 1, bg), "row {y}");
        assert_eq!(h.cell(y, W).ch, ' ', "row {y}");
        assert!(h.is_background(h.cell(y, W + 1).bg), "row {y}");
        assert_eq!(h.separator_column(y), Some(W), "row {y}");
    }
    // The active row: the accent bar in column 0 and its name bold in the text colour.
    let bar = h.cell(PANEL + 1, 0);
    assert_eq!((bar.ch, bar.fg), ('┃', ACCENT));
    let name = h.cell(PANEL + 1, 5);
    assert_eq!((name.ch, name.fg, name.bold()), ('s', TEXT, true));
    // The other panel: no bar, its name in the text colour.
    let name = h.cell(PANEL, 5);
    assert_eq!((name.ch, name.fg, name.bold()), ('s', TEXT, false));
    assert_eq!(h.cell(PANEL, 0).ch, ' ');
    // The session name in the accent colour, bold; a space's name bold in the text colour.
    let session = h.cell(HEAD, 5);
    assert_eq!(
        (session.ch, session.fg, session.bold()),
        ('m', ACCENT, true)
    );
    let space = h.cell(SPACE, 2);
    assert_eq!((space.fg, space.bold()), (TEXT, true));
    // Secondary text is the computed grey (the space's caret); the chips are the text colour
    // two thirds of the way from the background.
    let chip = muted;
    for (y, x, ch, fg) in [
        (HEAD, 2, '«', chip),
        (HEAD, 18, 'N', chip),
        (SPACE, 25, '▾', muted),
        (BAR, 5, 'N', chip),
        (BAR, 21, 'R', chip),
    ] {
        let cell = h.cell(y, x);
        assert_eq!((cell.ch, cell.fg, cell.bold()), (ch, fg, false), "{y},{x}");
    }

    // The row under the pointer: the `element` shade to the surface's edge (through the
    // separator column, which stays blank), its text as it was.
    hover_at(&mut h, 10, PANEL);
    wait_until("the hover shade", TIMEOUT, || {
        row_bg(&h, PANEL, W + 1, element)
    });
    assert_eq!(h.cell(PANEL, 5).fg, TEXT);
    assert_eq!(h.cell(PANEL, W).ch, ' ');
    assert!(h.is_background(h.cell(PANEL, W + 1).bg));
    assert!(
        row_bg(&h, PANEL + 1, W + 1, selected),
        "the active row keeps its shade"
    );
    h.capture("filled-hover");
    // A chip under the pointer: the same shade on its own cells.
    hover_at(&mut h, 3, BAR);
    wait_until("the chip's shade", TIMEOUT, || h.cell(BAR, 3).bg == element);
    assert_eq!(h.cell(BAR, 5).fg, chip);
    assert_eq!(h.cell(BAR, 20).bg, panel, "the other chip");
    assert!(row_bg(&h, PANEL, W + 1, panel), "the row's hover ended");

    // The separator shows its line only under the pointer, in the grey.
    assert_eq!(separator(&h, W), Some((' ', TEXT)));
    hover_at(&mut h, W, 10);
    wait_until("the line under the pointer", TIMEOUT, || {
        separator(&h, W) == Some(('┃', rgb(91, 94, 115)))
    });
    // The line is drawn on the background its row has there: the selected row's shade.
    assert_eq!(h.cell(10, W).bg, panel);
    assert_eq!(h.cell(PANEL + 1, W).bg, selected);
    h.capture("filled-separator-hover");
    // Dragged, it is the bar in the accent colour.
    h.send_keys(&format!("\x1b[<0;{};11M", W + 1));
    wait_until("the dragged separator", TIMEOUT, || {
        separator(&h, W) == Some(('┃', ACCENT))
    });
    assert_eq!(h.cell(10, W).bg, panel);
    assert_eq!(h.cell(PANEL + 1, W).bg, selected);
    h.capture("filled-separator-dragged");
    h.send_keys(&format!("\x1b[<0;{};11m", W + 1));
    wait_until("the line again", TIMEOUT, || {
        separator(&h, W) == Some(('┃', rgb(91, 94, 115)))
    });
    hover_at(&mut h, 60, 10);
    wait_until("the line to go", TIMEOUT, || {
        separator(&h, W).is_some_and(|(ch, _)| ch == ' ')
    });

    // Collapsed: the strip and its separator on the `panel` shade, the focused terminal's
    // entry selected with the bar, its number bold.
    click_at(&mut h, 1, HEAD);
    wait_until("the collapsed strip", TIMEOUT, || {
        h.separator_column(0) == Some(9) && h.cell(PANEL, 0).ch == '┃'
    });
    // The pointer leaves the expand chip, which it is on after the click.
    hover_at(&mut h, 40, 10);
    wait_until("the chip's hover to end", TIMEOUT, || {
        h.cell(HEAD, 1).bg == panel
    });
    for y in 0..usize::from(SIZE.1) {
        let bg = if y == PANEL { selected } else { panel };
        assert!(row_bg(&h, y, 10, bg), "row {y}");
        assert_eq!(h.cell(y, 9).ch, ' ', "row {y}");
        assert!(h.is_background(h.cell(y, 10).bg), "row {y}");
        assert_eq!(h.separator_column(y), Some(9), "row {y}");
    }
    assert_eq!(h.cell(PANEL, 0).fg, ACCENT);
    let number = h.cell(PANEL, 6);
    assert_eq!((number.ch, number.fg, number.bold()), ('2', TEXT, true));
    let number = h.cell(SPACE, 6);
    assert_eq!((number.ch, number.fg, number.bold()), ('1', TEXT, false));
    assert_eq!((h.cell(HEAD, 4).ch, h.cell(HEAD, 4).fg), ('»', chip));
    h.capture("filled-collapsed");
}

#[test]
fn a_terminal_that_cannot_show_shades_gets_the_bordered_sidebar() {
    // Each reason: it does not tell its colours, it has no truecolor, or the config asks.
    let silent = Harness::builder(SIZE).silent_colors();
    let no_truecolor = Harness::builder(SIZE)
        .colors(MOCHA.0, MOCHA.1)
        .env_remove("COLORTERM");
    let forced = Harness::builder(SIZE)
        .colors(MOCHA.0, MOCHA.1)
        .config("theme", r#"{ look = "bordered" }"#);
    for (name, builder) in [
        ("silent", silent),
        ("no-truecolor", no_truecolor),
        ("forced", forced),
    ] {
        let mut h = two_panels(builder);
        // The same cells: the separator line on every row, in the `border` colour.
        let line = separator(&h, W).unwrap_or_else(|| panic!("{name}: {}", h.screen_text()));
        assert_eq!(line.0, '│', "{name}");
        assert_ne!(line.1, ACCENT, "{name}");
        // The reversed band across the active row, with no bar; no shade anywhere else.
        assert!((0..W).all(|x| h.cell(PANEL + 1, x).inverse()), "{name}");
        assert_eq!(h.cell(PANEL + 1, 0).ch, ' ', "{name}");
        assert!(h.cell(PANEL + 1, 5).bold(), "{name}");
        for y in [0, HEAD, SPACE, PANEL, BAR, 23] {
            assert!(row_bg(&h, y, W + 1, DEFAULT_BG), "{name}, row {y}");
            assert!(!h.cell(y, 0).inverse(), "{name}, row {y}");
        }
        // Muted text is the `muted` role, bright black.
        assert_eq!(h.cell(BAR, 5).fg, Color::Indexed(8), "{name}");
        // The row under the pointer: the `hover` role, bright black too, across the sidebar.
        hover_at(&mut h, 10, PANEL);
        wait_until("the hover background", TIMEOUT, || {
            row_bg(&h, PANEL, W, Color::Indexed(8))
        });
        // It stops before the separator's line, which keeps the default background.
        let edge = h.cell(PANEL, W);
        assert_eq!((edge.ch, edge.bg), ('│', DEFAULT_BG), "{name}");
        assert_eq!(h.separator_column(PANEL), Some(W), "{name}");
        // The pointer on the separator changes nothing; dragged, it is the accent bar.
        hover_at(&mut h, W, 10);
        wait_until("the hover to end", TIMEOUT, || {
            row_bg(&h, PANEL, W, DEFAULT_BG)
        });
        assert_eq!(separator(&h, W), Some(line), "{name}");
        h.send_keys(&format!("\x1b[<0;{};11M", W + 1));
        wait_until("the dragged separator", TIMEOUT, || {
            separator(&h, W) == Some(('┃', ACCENT))
        });
        // The harness finds the dragged line too, on a plain row and on the band's.
        for y in [0, PANEL, PANEL + 1] {
            assert_eq!(h.separator_column(y), Some(W), "{name}, row {y}");
        }
        h.send_keys(&format!("\x1b[<0;{};11m", W + 1));
        wait_until("the line again", TIMEOUT, || separator(&h, W) == Some(line));
        h.capture(&format!("bordered-{name}"));
        // Collapsed: the strip keeps its line and its band.
        click_at(&mut h, 1, HEAD);
        wait_until("the collapsed strip", TIMEOUT, || {
            h.separator_column(0) == Some(9) && h.is_active_row(PANEL)
        });
        assert!((0..9).all(|x| h.cell(PANEL, x).inverse()), "{name}");
        assert_eq!(h.cell(PANEL, 0).ch, ' ', "{name}");
        assert_eq!(separator(&h, 9), Some(line), "{name}");
        h.capture(&format!("bordered-{name}-collapsed"));
    }
}

/// The darkness of a colour deck wrote as RGB: the sum of its channels.
fn sum(color: Color) -> u32 {
    match color {
        Color::Spec(Rgb { r, g, b }) => u32::from(r) + u32::from(g) + u32::from(b),
        other => panic!("{other:?} is not an RGB colour"),
    }
}

#[test]
fn a_light_terminal_gets_shades_darker_than_its_background() {
    let mut h = two_panels(Harness::builder(SIZE).colors((0, 0, 0), (255, 255, 255)));
    hover_at(&mut h, 10, PANEL);
    wait_until("the hover shade", TIMEOUT, || {
        h.cell(PANEL, 10).bg != h.cell(SPACE, 10).bg
    });
    let (panel, element, selected) = (
        h.cell(SPACE, 10).bg,
        h.cell(PANEL, 10).bg,
        h.cell(PANEL + 1, 10).bg,
    );
    assert_eq!(
        (panel, element, selected),
        (rgb(245, 245, 245), rgb(233, 233, 233), rgb(221, 221, 221))
    );
    // Each step is darker than the one before, and all are darker than the white background.
    assert!(sum(selected) < sum(element) && sum(element) < sum(panel) && sum(panel) < 3 * 255);
    assert_eq!(h.cell(0, W).bg, panel, "the separator column");
    assert_eq!(h.cell(PANEL, W).bg, element, "of the hovered row");
    assert_eq!(h.cell(PANEL + 1, W).bg, selected, "of the selected row");
    assert!(h.is_background(h.cell(0, W + 1).bg));
    // Names stay in the terminal's own text colour (black here), and secondary text is a
    // dark grey that reads on the shades.
    assert_eq!(h.cell(PANEL, 5).fg, TEXT);
    assert_eq!(h.cell(PANEL + 1, 5).fg, TEXT);
    assert_eq!(h.cell(BAR, 5).fg, rgb(85, 85, 85), "a chip");
    assert_eq!(
        (h.cell(PANEL + 1, 0).ch, h.cell(PANEL + 1, 0).fg),
        ('┃', ACCENT)
    );
    // Let the last frame settle before the capture.
    sleep(Duration::from_millis(100));
    h.capture("filled-light");
}
