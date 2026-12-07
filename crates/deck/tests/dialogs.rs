//! Confirmations and one-line inputs end to end: the real `deck` in a PTY whose terminal
//! tells its colours (the filled look, with the backdrop) or does not (the bordered look),
//! read back cell by cell.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::collections::HashMap;
use std::thread::sleep;
use std::time::Duration;

use alacritty_terminal::vte::ansi::{NamedColor, Rgb};
use support::{ACCENT, Builder, Color, Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
const CTRL_U: &str = "\x15";
const ENTER: &str = "\r";
const ESC: &str = "\x1b";
const LEFT: &str = "\x1b[D";
const RIGHT: &str = "\x1b[C";
const TAB: &str = "\t";

/// The terminal the spec's reference (`mock.py`) is drawn for: Catppuccin Mocha.
const MOCHA: ((u8, u8, u8), (u8, u8, u8)) = ((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e));
/// Its blue, palette entry 4 there. The harness's terminal does not tell its palette, so the
/// tests that compare with `mock.py` set it as the theme's accent.
const MOCHA_ACCENT: &str = r##"{ accent = "#89b4fa" }"##;

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Spec(Rgb { r, g, b })
}

/// `mock.py`'s `PANEL`, `ELEMENT` and `MUTED` for that terminal, and its blue.
const PANEL: Color = rgb(0x25, 0x25, 0x36);
const ELEMENT: Color = rgb(0x2d, 0x2e, 0x3f);
const MUTED: Color = rgb(0x93, 0x99, 0xb2);
const BLUE: Color = rgb(0x89, 0xb4, 0xfa);
/// The same colours behind a dialog: each channel times 105 / 255, rounded to the nearest
/// (`mock.py`'s `dim`; OpenCode's backdrop over this background is `#0c0c13` too).
const DIM_BG: Color = rgb(12, 12, 19);
const DIM_PANEL: Color = rgb(15, 15, 22);
const DIM_MUTED: Color = rgb(61, 63, 73);
const DIM_TEXT: Color = rgb(84, 88, 100);

/// The terminal's own text colour and background: what a cell deck does not colour has.
const TEXT: Color = Color::Named(NamedColor::Foreground);
const DEFAULT_BG: Color = Color::Named(NamedColor::Background);

// A dialog with one row of text in a window 100 by 24: 60 columns from column 20, 7 rows
// from row 6 (a quarter of 24), as OpenCode's; its text starts 4 columns in.
const TOP: usize = 6;
const HEADER: usize = 7;
const BODY: usize = 9;
const BUTTONS: usize = 11;
/// The dialog's last row, blank.
const LAST: usize = 12;
const LEFT_EDGE: usize = 20;
const TEXT_COL: usize = 24;
const RIGHT_EDGE: usize = 80;
/// The first cell of `esc`.
const ESC_COL: usize = 73;
/// The sidebar's bottom bar, whose `New` chip has its label from column 5.
const BAR: usize = 22;

/// `deck` with the sidebar on, once its first prompt is up.
fn deck(builder: Builder) -> Harness {
    let h = builder.config_unset("sidebar").deck();
    h.wait_for_shell(TIMEOUT);
    h
}

fn mocha() -> Harness {
    deck(
        Harness::builder(SIZE)
            .colors(MOCHA.0, MOCHA.1)
            .config("theme", MOCHA_ACCENT),
    )
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

/// Adds terminals until the panel has `n`, waiting for the title row of the last one.
fn grow(h: &mut Harness, n: usize) {
    for count in 2..=n {
        prefixed(h, "t");
        h.wait_for_tiles(count, TIMEOUT);
    }
}

/// Whether the grid shows a terminal numbered `n`: its title row.
fn has_terminal(h: &Harness, n: usize) -> bool {
    h.tile(n).is_some()
}

/// Asks to close the focused terminal and waits for the dialog.
fn ask_to_close(h: &mut Harness) {
    prefixed(h, "x");
    assert_eq!(
        h.wait_for_dialog("Close terminal", TIMEOUT),
        (HEADER, TEXT_COL)
    );
}

/// `Enter` on an open confirmation, once the 300 ms in which it presses nothing are over.
fn enter_after_the_delay(h: &mut Harness) {
    sleep(Duration::from_millis(400));
    h.send_keys(ENTER);
}

/// The WCAG 2 contrast ratio of two RGB colours a cell was written with.
fn contrast(a: Color, b: Color) -> f64 {
    let luminance = |color: Color| {
        let Color::Spec(Rgb { r, g, b }) = color else {
            panic!("{color:?} is not an RGB colour");
        };
        let linear = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.040_45 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The bytes the client wrote for the style of the cell before `text`, the last time it
/// drew it: the SGR sequence right before it, without its `ESC [` and its `m`.
fn style_before(h: &Harness, text: &str) -> String {
    let raw = String::from_utf8_lossy(&h.raw_output()).into_owned();
    let at = raw
        .rfind(text)
        .unwrap_or_else(|| panic!("{text:?} was never written"));
    let before = &raw[..at];
    let start = before.rfind("\x1b[").unwrap();
    let sgr = &before[start + 2..];
    assert!(sgr.ends_with('m'), "the text follows its style: {sgr:?}");
    sgr.trim_end_matches('m').to_string()
}

fn click_button(h: &mut Harness, label: &str) {
    let (row, col) = h
        .dialog_button(label)
        .unwrap_or_else(|| panic!("no button {label:?}:\n{}", h.screen_text()));
    h.click(row, col);
}

/// Whether the cells of `row` from column `from` to `to` (exclusive) all have the
/// background `bg`.
fn row_bg(h: &Harness, row: usize, from: usize, to: usize, bg: Color) -> bool {
    (from..to).all(|x| h.cell(row, x).bg == bg)
}

#[test]
fn a_confirmation_is_a_filled_dialog_over_the_darkened_screen_and_its_buttons_close() {
    let mut h = mocha();
    grow(&mut h, 4);
    // Before: the sidebar's shade and grey, and a blank cell of a terminal, on its block's
    // shade.
    let plain = (22, 95);
    assert_eq!(h.cell(0, 5).bg, PANEL);
    assert_eq!((h.cell(BAR, 5).ch, h.cell(BAR, 5).fg), ('N', MUTED));
    assert_eq!(
        (h.cell(plain.0, plain.1).ch, h.cell(plain.0, plain.1).bg),
        (' ', PANEL)
    );

    ask_to_close(&mut h);
    wait_until("the question", TIMEOUT, || {
        h.screen_text().contains("Close terminal 4?")
    });
    h.capture("confirm");
    // A block of the `panel` shade with no border, a quarter of the way down, 7 rows tall.
    for y in TOP..=LAST {
        let filled = if y == BUTTONS { 69 } else { RIGHT_EDGE };
        assert!(row_bg(&h, y, LEFT_EDGE, filled, PANEL), "row {y}");
        assert_ne!(h.cell(y, LEFT_EDGE - 1).bg, PANEL, "row {y}");
        assert_ne!(h.cell(y, RIGHT_EDGE).bg, PANEL, "row {y}");
    }
    assert_ne!(h.cell(TOP - 1, 40).bg, PANEL);
    assert_ne!(h.cell(LAST + 1, 40).bg, PANEL);
    let rows = h.rows();
    assert!(rows.iter().all(|r| !r.contains("y yes")), "{rows:#?}");
    for y in [TOP, LAST] {
        let blank = (LEFT_EDGE..RIGHT_EDGE).all(|x| h.cell(y, x).ch == ' ');
        assert!(blank, "no border on row {y}: {}", rows[y]);
    }
    // The title bold in the text colour at the left, a muted `esc` at the right.
    let title = h.cell(HEADER, TEXT_COL);
    assert_eq!((title.ch, title.fg, title.bold()), ('C', TEXT, true));
    let esc = h.cell(HEADER, ESC_COL);
    assert_eq!((esc.ch, esc.fg, esc.bold()), ('e', MUTED, false));
    assert_eq!(h.cell(HEADER, ESC_COL + 2).ch, 'c');
    assert_eq!(h.cell(HEADER, ESC_COL + 3).ch, ' ');
    // The question, muted.
    let question = h.cell(BODY, TEXT_COL);
    assert_eq!(
        (question.ch, question.fg, question.bold()),
        ('C', MUTED, false)
    );
    // `Close` is active: the accent fill under its label and its padding, the text in the
    // terminal's background, which contrasts more with that blue. `Cancel` is muted.
    assert_eq!(h.dialog_button("Close"), Some((BUTTONS, 70)));
    assert_eq!(h.dialog_button("Cancel"), Some((BUTTONS, 61)));
    assert!(row_bg(&h, BUTTONS, 69, 76, BLUE));
    assert_eq!(h.cell(BUTTONS, 70).fg, rgb(0x1e, 0x1e, 0x2e));
    assert!(row_bg(&h, BUTTONS, 76, RIGHT_EDGE, PANEL));
    let cancel = h.cell(BUTTONS, 61);
    assert_eq!((cancel.ch, cancel.fg, cancel.bg), ('C', MUTED, PANEL));
    // Outside it every colour is darker: the sidebar's shade and its grey text, and the
    // terminal's default background, which becomes an explicit colour. A block's default
    // cells are on the `panel` shade: darkened like the sidebar.
    assert_eq!(h.cell(0, 5).bg, DIM_PANEL);
    assert_eq!((h.cell(BAR, 5).ch, h.cell(BAR, 5).fg), ('N', DIM_MUTED));
    wait_until("the darkened block", TIMEOUT, || {
        h.cell(plain.0, plain.1).bg == DIM_PANEL
    });
    assert_eq!(h.cell(HEADER, LEFT_EDGE - 1).bg, DIM_PANEL);
    // A terminal's title row is darkened like the sidebar: its shade, and its muted number.
    let (row, col, width) = h.tile(1).expect("terminal 1's title row").title_row();
    assert!(row_bg(&h, row, col, col + width, DIM_PANEL));
    let number = h.cell(row, col + 2);
    assert_eq!((number.ch, number.fg), ('1', DIM_MUTED));
    // The gap column after it has the terminal's darkened background.
    assert_eq!(h.cell(row, col + width).bg, DIM_BG);

    // `Esc` closes it, and the screen is as it was.
    h.send_keys(ESC);
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    wait_until("the screen to be restored", TIMEOUT, || {
        h.cell(0, 5).bg == PANEL
            && h.cell(BAR, 5).fg == MUTED
            && h.cell(plain.0, plain.1).bg == PANEL
    });
    assert!(has_terminal(&h, 4));

    // Enter presses the active button, a click presses `Close`, and `y` confirms. The
    // dialog covers the titles of the lower terminals, so each wait is for it to go first.
    ask_to_close(&mut h);
    enter_after_the_delay(&mut h);
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    wait_until("three terminals", TIMEOUT, || !has_terminal(&h, 4));
    ask_to_close(&mut h);
    click_button(&mut h, "Close");
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    wait_until("two terminals", TIMEOUT, || !has_terminal(&h, 3));
    ask_to_close(&mut h);
    h.send_keys("y");
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    wait_until("one terminal", TIMEOUT, || !has_terminal(&h, 2));
    h.capture("closed");
}

#[test]
fn esc_n_cancel_and_a_press_outside_close_the_dialog_and_keep_the_terminal() {
    let mut h = deck(Harness::builder(SIZE));
    grow(&mut h, 2);
    let cancel = |h: &mut Harness, how: &str, act: &dyn Fn(&mut Harness)| {
        ask_to_close(h);
        act(h);
        h.wait_for_no_dialog("Close terminal", TIMEOUT);
        // What follows the cancel acts on a panel that still has both terminals.
        assert!(has_terminal(h, 2), "{how}: {}", h.screen_text());
    };
    cancel(&mut h, "Esc", &|h| h.send_keys(ESC));
    cancel(&mut h, "n", &|h| h.send_keys("n"));
    cancel(&mut h, "a click on Cancel", &|h| click_button(h, "Cancel"));
    cancel(&mut h, "a click on esc", &|h| h.click(HEADER, ESC_COL + 1));
    // The arrows and Tab move the active button; Enter on `Cancel` cancels.
    ask_to_close(&mut h);
    assert!(h.button_is_active("Close") && !h.button_is_active("Cancel"));
    h.send_keys(LEFT);
    wait_until("Cancel to be active", TIMEOUT, || {
        h.button_is_active("Cancel") && !h.button_is_active("Close")
    });
    h.send_keys(RIGHT);
    wait_until("Close to be active", TIMEOUT, || {
        h.button_is_active("Close") && !h.button_is_active("Cancel")
    });
    h.send_keys(TAB);
    wait_until("Cancel to be active", TIMEOUT, || {
        h.button_is_active("Cancel")
    });
    enter_after_the_delay(&mut h);
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    assert!(has_terminal(&h, 2));
    // The pointer on a button makes it the active one.
    ask_to_close(&mut h);
    let (row, col) = h.dialog_button("Cancel").unwrap();
    h.hover(row, col);
    wait_until("Cancel under the pointer", TIMEOUT, || {
        h.button_is_active("Cancel") && !h.button_is_active("Close")
    });
    h.capture("cancel-active");
    enter_after_the_delay(&mut h);
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    assert!(has_terminal(&h, 2));
    // A press outside the dialog closes it and goes no further: on the `New` chip it opens
    // no menu, and on the other terminal it does not move the focus.
    cancel(&mut h, "a press on the New chip", &|h| h.click(BAR, 5));
    sleep(Duration::from_millis(200));
    assert!(
        !h.screen_text().contains("Antigravity"),
        "{}",
        h.screen_text()
    );
    let focused = |h: &Harness| h.focused_tile() == Some(2);
    assert!(focused(&h), "terminal 2 has the focus");
    cancel(&mut h, "a press on the other terminal", &|h| h.click(4, 40));
    sleep(Duration::from_millis(200));
    assert!(focused(&h), "{}", h.screen_text());
}

#[test]
fn a_panel_is_renamed_in_a_field_and_a_refused_space_name_shows_under_it() {
    let mut h = mocha();
    prefixed(&mut h, "r");
    assert_eq!(
        h.wait_for_dialog("Rename panel", TIMEOUT),
        (HEADER, TEXT_COL)
    );
    h.wait_for_field("sh", TIMEOUT);
    h.capture("rename");
    // The field: the `element` shade across the text's columns, the value two columns in
    // and the cursor a reversed cell after it.
    assert!(row_bg(&h, BODY, TEXT_COL, RIGHT_EDGE - 4, ELEMENT));
    assert_eq!(h.cell(BODY, TEXT_COL - 1).bg, PANEL);
    assert_eq!(h.cell(BODY, RIGHT_EDGE - 4).bg, PANEL);
    let value = h.cell(BODY, TEXT_COL + 2);
    assert_eq!((value.ch, value.fg), ('s', TEXT));
    assert!(h.cell(BODY, TEXT_COL + 4).inverse());
    // One filled button at the text's right edge, and the backdrop behind the dialog.
    assert_eq!(h.dialog_button("Save"), Some((BUTTONS, 71)));
    assert!(row_bg(&h, BUTTONS, 70, 76, BLUE));
    assert_eq!(h.cell(BUTTONS, 71).fg, rgb(0x1e, 0x1e, 0x2e));
    assert_eq!(h.cell(0, 5).bg, DIM_PANEL);
    assert!(h.rows().iter().all(|r| !r.contains("save  esc")));
    // A click on the button saves.
    h.send_keys(CTRL_U);
    h.send_keys("api");
    h.wait_for_field("api", TIMEOUT);
    click_button(&mut h, "Save");
    h.wait_for_active_row("  ❯  api", TIMEOUT);
    h.wait_for_no_dialog("Rename panel", TIMEOUT);
    wait_until("the backdrop to go", TIMEOUT, || h.cell(0, 5).bg == PANEL);

    // A name the daemon refuses: its reason in the error colour on the row under the
    // field, the prompt still open with what was typed, and the button a row lower.
    prefixed(&mut h, "R");
    h.wait_for_dialog("Rename space", TIMEOUT);
    h.send_keys(CTRL_U);
    h.send_keys("a/b");
    h.wait_for_field("a/b", TIMEOUT);
    h.send_keys(ENTER);
    h.wait_for_text("name must not contain /", TIMEOUT);
    h.wait_for_field("a/b", TIMEOUT);
    h.capture("refusal");
    assert_eq!(h.dialog("Rename space"), Some((HEADER, TEXT_COL)));
    let reason = h.cell(BODY + 1, TEXT_COL);
    assert_eq!(
        (reason.ch, reason.fg, reason.bg),
        ('n', Color::Indexed(1), PANEL)
    );
    assert_eq!(h.dialog_button("Save"), Some((BUTTONS + 1, 71)));
    assert!(
        row_bg(&h, LAST + 1, LEFT_EDGE, RIGHT_EDGE, PANEL),
        "a row taller"
    );
    // No toast repeats it, and nothing of it is on the last row.
    assert!(h.toasts().is_empty(), "{:?}", h.toasts());
    assert!(!h.rows()[23].contains("name must"), "{}", h.rows()[23]);
    // Another name is taken.
    h.send_keys(CTRL_U);
    h.send_keys("work");
    h.send_keys(ENTER);
    h.wait_for_no_dialog("Rename space", TIMEOUT);
    h.wait_for_text(" work", TIMEOUT);
}

#[test]
fn the_bordered_look_draws_the_same_dialog_with_a_border_and_no_darkening() {
    let mut h = deck(Harness::builder(SIZE).silent_colors());
    grow(&mut h, 2);
    let muted = Color::Indexed(8);
    assert_eq!((h.cell(BAR, 5).ch, h.cell(BAR, 5).fg), ('N', muted));
    ask_to_close(&mut h);
    wait_until("the question", TIMEOUT, || {
        h.screen_text().contains("Close terminal 2?")
    });
    h.capture("bordered-confirm");
    // The same rect and rows, with a line on its outer ring.
    let rows = h.rows();
    let part = |y: usize| -> String { rows[y].chars().skip(LEFT_EDGE).take(60).collect() };
    assert_eq!(part(TOP), format!("╭{}╮", "─".repeat(58)));
    assert_eq!(
        part(HEADER),
        format!("│   Close terminal{}esc   │", " ".repeat(35))
    );
    assert_eq!(
        part(BODY),
        format!("│   Close terminal 2?{}│", " ".repeat(38))
    );
    assert_eq!(
        part(BUTTONS),
        format!("│{}Cancel   Close    │", " ".repeat(40))
    );
    assert_eq!(part(LAST), format!("╰{}╯", "─".repeat(58)));
    // The active button is reversed; nothing is filled and nothing is darkened.
    assert_eq!(h.dialog_button("Close"), Some((BUTTONS, 70)));
    assert!((69..76).all(|x| h.cell(BUTTONS, x).inverse()));
    assert!(!h.cell(BUTTONS, 61).inverse() && !h.cell(BUTTONS, 76).inverse());
    assert!(h.button_is_active("Close") && !h.button_is_active("Cancel"));
    assert_eq!(h.cell(BODY, TEXT_COL).bg, DEFAULT_BG);
    assert_eq!(h.cell(0, 5).bg, DEFAULT_BG);
    assert_eq!((h.cell(BAR, 5).ch, h.cell(BAR, 5).fg), ('N', muted));
    assert_eq!(h.cell(22, 95).bg, DEFAULT_BG);
    // The same keys and the same cells act.
    h.send_keys(LEFT);
    wait_until("Cancel to be active", TIMEOUT, || {
        h.button_is_active("Cancel") && !h.button_is_active("Close")
    });
    click_button(&mut h, "Close");
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    wait_until("one terminal", TIMEOUT, || !has_terminal(&h, 2));

    // A one-line input: the field underlined on the default background.
    prefixed(&mut h, "r");
    h.wait_for_dialog("Rename panel", TIMEOUT);
    h.wait_for_field("sh", TIMEOUT);
    h.capture("bordered-rename");
    assert!((TEXT_COL..RIGHT_EDGE - 4).all(|x| h.cell(BODY, x).underline()));
    assert!(!h.cell(BODY, TEXT_COL - 1).underline());
    assert_eq!(h.cell(BODY, TEXT_COL).bg, DEFAULT_BG);
    assert!(h.button_is_active("Save"));
    // A press outside closes it, here too.
    h.click(2, 60);
    h.wait_for_no_dialog("Rename panel", TIMEOUT);
}

#[test]
fn on_a_light_terminal_the_filled_buttons_text_is_the_lighter_colour() {
    let (black, white) = ((0, 0, 0), (255, 255, 255));
    let mut h = deck(Harness::builder(SIZE).colors(black, white));
    prefixed(&mut h, "X");
    h.wait_for_dialog("Close panel", TIMEOUT);
    h.capture("light-confirm");
    // The dialog a step darker than the white background; the button filled with the
    // terminal's blue, which is dark: its text is the white of the background, not the
    // black text colour.
    assert_eq!(h.cell(TOP, LEFT_EDGE).bg, rgb(245, 245, 245));
    // The fill is that blue written as RGB (xterm's #0000ee: this terminal told no
    // palette), so what the terminal paints is what the text was chosen against.
    let (row, col) = h.dialog_button("Close").unwrap();
    let close = h.cell(row, col);
    assert_eq!((close.bg, close.fg), (rgb(0, 0, 238), rgb(255, 255, 255)));
    assert!(contrast(close.fg, close.bg) >= 4.5);
    assert!(h.button_is_active("Close"));
    let (row, col) = h.dialog_button("Cancel").unwrap();
    assert_eq!(h.cell(row, col).fg, rgb(85, 85, 85));
    assert_eq!(h.cell(row, col).bg, rgb(245, 245, 245));
    // Behind it, white times 105 / 255 on the gap beside the sidebar, and the shade of the
    // sidebar and of the terminal's block the same way.
    wait_until("the darkened screen", TIMEOUT, || {
        h.cell(22, 29).bg == rgb(105, 105, 105)
            && h.cell(22, 99).bg == rgb(101, 101, 101)
            && h.cell(22, 95).bg == rgb(101, 101, 101)
            && h.cell(0, 5).bg == rgb(101, 101, 101)
    });
    h.send_keys("n");
    h.wait_for_no_dialog("Close panel", TIMEOUT);
    wait_until("the screen to be restored", TIMEOUT, || {
        h.cell(0, 5).bg == rgb(245, 245, 245)
            && h.cell(22, 95).bg == rgb(245, 245, 245)
            && h.cell(22, 99).bg == rgb(245, 245, 245)
            && h.is_background(h.cell(22, 29).bg)
    });
}

#[test]
fn the_active_button_is_filled_with_the_rgb_its_text_was_chosen_against() {
    // The default theme, whose accent is palette entry 4, in terminals that tell their
    // text colour and background but no palette, as a terminal inside deck does.
    let mocha = Harness::builder(SIZE).colors(MOCHA.0, MOCHA.1);
    for (name, builder, text) in [
        ("mocha", mocha, rgb(0xcd, 0xd6, 0xf4)),
        ("default", Harness::builder(SIZE), rgb(0xcc, 0xcc, 0xcc)),
    ] {
        let mut h = deck(builder);
        prefixed(&mut h, "X");
        h.wait_for_dialog("Close panel", TIMEOUT);
        h.capture(&format!("active-button-{name}"));
        let (row, col) = h.dialog_button("Close").unwrap();
        // The label and its padding: an RGB fill, never the palette index, which this
        // terminal could paint as a light blue under the light text. The fill is the blue
        // the text was chosen against: xterm's #0000ee, with the lighter of the two colours.
        for x in col - 1..col + 6 {
            let cell = h.cell(row, x);
            assert_eq!((cell.bg, cell.fg), (rgb(0, 0, 238), text), "{name}, {x}");
            assert_ne!(cell.bg, ACCENT, "{name}");
        }
        let close = h.cell(row, col);
        let ratio = contrast(close.fg, close.bg);
        assert!(ratio >= 4.5, "{name}: {ratio}");
        assert!(h.button_is_active("Close") && !h.button_is_active("Cancel"));
        // The bytes on the wire: both colours as 24-bit SGR parameters, in one sequence.
        let style = style_before(&h, " Close ");
        println!("{name}: the active button's style is ESC [ {style} m");
        let Color::Spec(Rgb { r, g, b }) = text else {
            panic!("the text colour is RGB");
        };
        assert_eq!(style, format!("38;2;{r};{g};{b};48;2;0;0;238"), "{name}");
        // The accent as a foreground stays the terminal's own colour, by its index: the
        // session name, darkened behind the dialog and the index again once it is closed.
        assert_eq!(h.cell(1, 5).fg, rgb(0, 0, 98), "{name}");
        h.send_keys("n");
        h.wait_for_no_dialog("Close panel", TIMEOUT);
        wait_until("the session name in the accent", TIMEOUT, || {
            h.cell(1, 5).fg == ACCENT
        });
    }
}

#[test]
fn an_enter_that_comes_with_the_key_that_opened_a_confirmation_does_not_confirm_it() {
    let mut h = deck(Harness::builder(SIZE));
    grow(&mut h, 2);
    // The prefix, `x` and `Enter` in one write: the `Enter` reaches the dialog the moment
    // it opens, like the one still held from choosing `Close` in a menu.
    h.send_bytes(b"\x1b x\r");
    h.wait_for_dialog("Close terminal", TIMEOUT);
    sleep(Duration::from_millis(150));
    assert!(h.dialog("Close terminal").is_some(), "{}", h.screen_text());
    assert!(h.button_is_active("Close"));
    assert!(has_terminal(&h, 2));
    // A moment later `Enter` presses the active button.
    enter_after_the_delay(&mut h);
    h.wait_for_no_dialog("Close terminal", TIMEOUT);
    wait_until("one terminal", TIMEOUT, || !has_terminal(&h, 2));
}

/// The colour of each icon image the client sent so far, by image id: an icon is sent as
/// 64 by 64 RGBA pixels of one colour, so the first three bytes of its data are its tint.
fn tints(h: &Harness) -> HashMap<u32, (u8, u8, u8)> {
    let sextet = |c: u8| -> u32 {
        match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            _ => 63,
        }
    };
    let raw = String::from_utf8_lossy(&h.raw_output()).into_owned();
    let mut out = HashMap::new();
    for command in raw.split("\x1b_G").filter(|c| c.starts_with("a=T,U=1,")) {
        let Some((params, data)) = command.split_once(';') else {
            continue;
        };
        let id = params
            .split(',')
            .find_map(|p| p.strip_prefix("i="))
            .and_then(|id| id.parse::<u32>().ok());
        let (Some(id), Some(first)) = (id, data.as_bytes().get(..4)) else {
            continue;
        };
        let bits = first.iter().fold(0, |acc, c| (acc << 6) | sextet(*c));
        let [_, r, g, b] = bits.to_be_bytes();
        out.insert(id, (r, g, b));
    }
    out
}

/// The tint of the icon image whose first cell is at `row`, `col`: its placeholder cell has
/// the image's id as its foreground. `None` while the cell holds no image.
fn icon_tint(h: &Harness, row: usize, col: usize) -> Option<(u8, u8, u8)> {
    let cell = h.cell(row, col);
    let Color::Spec(Rgb { r, g, b }) = cell.fg else {
        return None;
    };
    let id = u32::from_be_bytes([0, r, g, b]);
    (cell.ch == '\u{10EEEE}')
        .then(|| tints(h).get(&id).copied())
        .flatten()
}

#[test]
fn an_icon_image_under_the_backdrop_is_sent_and_drawn_in_its_darkened_colour() {
    let mut h = deck(
        Harness::builder(SIZE)
            .kitty()
            .colors(MOCHA.0, MOCHA.1)
            .config("theme", MOCHA_ACCENT),
    );
    // The header's collapse chip, its icon a column in from the chip's start at column 1: an
    // image in the chips' colour, on the `panel` shade.
    let chip = (1, 2);
    wait_until("the chip's image", TIMEOUT, || {
        icon_tint(&h, chip.0, chip.1) == Some((0x93, 0x99, 0xb2))
    });
    assert_eq!(h.cell(chip.0, chip.1).bg, PANEL);
    let plain = h.cell(chip.0, chip.1).fg;

    prefixed(&mut h, "X");
    h.wait_for_dialog("Close panel", TIMEOUT);
    // Under the backdrop the cell holds another image: the same icon in the darkened grey,
    // which the client sent when the dialog opened. Its background is darkened in place.
    wait_until("the darkened image", TIMEOUT, || {
        icon_tint(&h, chip.0, chip.1) == Some((61, 63, 73))
    });
    assert_ne!(h.cell(chip.0, chip.1).fg, plain);
    assert_eq!(h.cell(chip.0, chip.1).bg, DIM_PANEL);
    // Text beside it is darkened by the backdrop itself.
    assert_eq!(
        h.cell(1, 5).fg,
        rgb(56, 74, 103),
        "the session name, in the accent"
    );
    assert_eq!(h.cell(3, 1).fg, DIM_TEXT, "the space's name");

    h.send_keys(ESC);
    h.wait_for_no_dialog("Close panel", TIMEOUT);
    wait_until("the chip's own image", TIMEOUT, || {
        h.cell(chip.0, chip.1).fg == plain && h.cell(chip.0, chip.1).bg == PANEL
    });
    assert_eq!(icon_tint(&h, chip.0, chip.1), Some((0x93, 0x99, 0xb2)));
}
