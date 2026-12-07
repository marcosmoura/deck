//! The context menus, end to end: the real `deck` in a PTY. Right presses are written to the
//! outer terminal as SGR sequences (1-based cells).

#![allow(
    clippy::unwrap_used,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use support::{Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);

fn attached() -> Harness {
    let h = Harness::builder(SIZE).config_unset("sidebar").deck();
    h.wait_for_shell(TIMEOUT);
    h
}

/// A right click on the 0-based cell (`column`, `row`).
fn right_click(h: &mut Harness, column: u16, row: u16) {
    h.send_keys(&format!("\x1b[<2;{};{}M", column + 1, row + 1));
    h.send_keys(&format!("\x1b[<2;{};{}m", column + 1, row + 1));
}

/// The row of the first space: under the sidebar's padding row, the header and its blank row.
const SPACE: u16 = 3;

/// The sidebar rows of panels: the lines of the first column that are not headers.
fn sidebar_rows(h: &Harness) -> Vec<String> {
    h.screen_text()
        .lines()
        .map(|l| l.chars().take(28).collect::<String>())
        .collect()
}

fn panel_rows(h: &Harness) -> usize {
    sidebar_rows(h)
        .iter()
        .skip(usize::from(SPACE) + 1)
        .filter(|r| !r.trim().is_empty() && !r.contains("New") && !r.contains("Resume"))
        .count()
}

/// `count` cells of row `row` from column `from`, as text (a wide character's second cell is
/// a blank, so an index is a column).
fn cells(h: &Harness, row: u16, from: u16, count: usize) -> String {
    let from = usize::from(from);
    (from..from + count)
        .map(|col| h.cell(usize::from(row), col).ch)
        .collect()
}

/// Waits until the menu opened with its corner on (`column`, `row`) shows item `index` as
/// `name` with its digit: a blank row above the items, the name three columns in, the digit
/// four columns from the right of the menu's 20 columns.
fn wait_for_item(h: &Harness, (column, row): (u16, u16), index: u16, name: &str) {
    let y = row + 1 + index;
    wait_until(&format!("the menu item {name:?}"), TIMEOUT, || {
        cells(h, y, column + 3, name.chars().count()) == name
            && cells(h, y, column + 16, 1) == (index + 1).to_string()
    });
}

/// Waits for the new-panel dialog of a 100 by 24 window: centred, its title on row 7 at
/// column 24 and `esc` at column 73.
fn wait_for_new_panel_dialog(h: &Harness) {
    wait_until("the new-panel dialog", TIMEOUT, || {
        cells(h, 7, 24, 13) == "New panel in " && cells(h, 7, 73, 3) == "esc"
    });
}

#[test]
fn a_space_row_menu_starts_a_panel_through_the_new_panel_dialog() {
    let mut h = attached();
    assert_eq!(panel_rows(&h), 1, "{}", h.screen_text());
    // A right click on the padding row, the header or the blank row under it opens nothing.
    for row in 0..SPACE {
        right_click(&mut h, 10, row);
    }
    // The space row is the fourth line; the menu's corner is on the pressed cell.
    right_click(&mut h, 10, SPACE);
    wait_for_item(&h, (10, SPACE), 1, "New panel");
    // Nothing was open above it, and no border is drawn.
    assert!(!h.screen_text().contains('╭'), "{}", h.screen_text());
    h.capture("space-menu");
    h.send_keys("2");
    wait_for_new_panel_dialog(&h);
    h.capture("space-new-panel-dialog");
    h.send_keys("1");
    wait_until("a second panel row", TIMEOUT, || panel_rows(&h) == 2);
}

#[test]
fn a_panel_row_menu_has_the_new_look_and_its_first_item_renames() {
    let mut h = attached();
    let at = (10, SPACE + 1);
    right_click(&mut h, at.0, at.1);
    wait_for_item(&h, at, 0, "Rename");
    wait_for_item(&h, at, 1, "Close");
    // The menu's cells share one background, the sidebar's under it another, down to the
    // blank row under the items; the selected item has the accent bar in its first cell. One
    // wait for all of it, so a partly drawn frame never fails.
    let top = usize::from(at.1);
    wait_until("the menu's block and its selected item", TIMEOUT, || {
        let (menu, side) = (h.cell(top, 20).bg, h.cell(0, 2).bg);
        menu != side && h.cell(top + 3, 29).bg == menu && h.cell(top + 1, 10).ch == '┃'
    });
    h.capture("panel-menu");
    h.send_keys("1");
    h.wait_for_dialog("Rename panel", TIMEOUT);
}

#[test]
fn the_bordered_look_draws_the_menu_and_the_dialog_with_a_border_in_the_same_cells() {
    let mut h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .silent_colors()
        .deck();
    h.wait_for_shell(TIMEOUT);
    let at = (10, SPACE + 1);
    right_click(&mut h, at.0, at.1);
    wait_for_item(&h, at, 0, "Rename");
    // The border on the outer ring (the blank rows and the first and last columns), and the
    // selected item reversed inside the side borders, in one wait.
    let item = usize::from(at.1) + 1;
    wait_until("the menu's border and its band", TIMEOUT, || {
        cells(&h, at.1, at.0, 1) == "╭"
            && cells(&h, at.1 + 3, at.0 + 19, 1) == "╯"
            && h.cell(item, 12).inverse()
            && !h.cell(item, 10).inverse()
    });
    h.capture("panel-menu-bordered");
    h.send_keys("\x1b");
    wait_until("the menu to close", TIMEOUT, || {
        cells(&h, at.1 + 1, at.0 + 3, 6) != "Rename"
    });
    // `prefix s`: the new-panel dialog in the same cells, with a border.
    h.send_bytes(b"\x1b ");
    h.send_keys("s");
    wait_for_new_panel_dialog(&h);
    // The whole dialog: its corners on rows 6 and 13 and its last row, before the capture.
    wait_until("the dialog's border and its last row", TIMEOUT, || {
        cells(&h, 6, 20, 1) == "╭"
            && cells(&h, 13, 79, 1) == "╯"
            && cells(&h, 12, 27, 11) == "Antigravity"
            && cells(&h, 12, 75, 1) == "4"
    });
    h.capture("new-panel-dialog-bordered");
    h.send_keys("\x1b");
    wait_until("the dialog to close", TIMEOUT, || {
        cells(&h, 7, 24, 13) != "New panel in "
    });
}

#[test]
fn a_terminal_menu_adds_a_terminal() {
    let mut h = attached();
    right_click(&mut h, 60, 10);
    h.wait_for_text("Close terminal", TIMEOUT);
    h.capture("terminal-menu");
    h.send_keys("1");
    // Two terminals are side by side, each under its title row on the window's first row.
    let tiles = h.wait_for_tiles(2, TIMEOUT);
    assert_eq!((tiles[0].row, tiles[1].row), (0, 0));
    h.capture("terminal-added");
}

#[test]
fn a_panel_row_menu_closes_the_panel_after_the_question() {
    let mut h = attached();
    // A second panel first, so closing one leaves a space with a panel.
    h.send_bytes(b"\x1b ");
    h.send_keys("c");
    wait_until("two panel rows", TIMEOUT, || panel_rows(&h) == 2);
    // The first panel's row is under the space's.
    right_click(&mut h, 10, SPACE + 1);
    h.wait_for_text("Rename", TIMEOUT);
    h.send_keys("2");
    h.wait_for_text("Close panel", TIMEOUT);
    h.capture("panel-close-question");
    h.send_keys("y");
    wait_until("one panel row", TIMEOUT, || panel_rows(&h) == 1);
}
