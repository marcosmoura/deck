//! Several terminals in a panel, end to end: the real `deck` in a PTY. Each terminal's shell
//! reports its size with `stty size`; the screen shows the grid: a title row per terminal and
//! a gap column between neighbours, read through the harness's `tiles`.

#![allow(
    clippy::unwrap_used,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use alacritty_terminal::vte::ansi::{NamedColor, Rgb};
use support::{ACCENT, Color, Harness, TIMEOUT, Tile, wait_until};

/// The window of the spec's mockup: a 100×24 panel area, every row of the window.
const SIZE: (u16, u16) = (100, 24);

const DEFAULT_BG: Color = Color::Named(NamedColor::Background);
const DEFAULT_FG: Color = Color::Named(NamedColor::Foreground);

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Spec(Rgb { r, g, b })
}

/// `deck` on the product's defaults: the padding inside the blocks is on.
fn attached(size: (u16, u16)) -> Harness {
    let h = Harness::builder(size).config_unset("padding").deck();
    h.wait_for_text("$", TIMEOUT);
    h
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(b"\x1b ");
    h.send_keys(key);
}

const LEFT: &str = "\x1b[D";
const RIGHT: &str = "\x1b[C";
const UP: &str = "\x1b[A";
const DOWN: &str = "\x1b[B";

/// Adds terminals until the panel has `n`, waiting for the title row of each.
fn grow(h: &mut Harness, n: usize) {
    for count in 2..=n {
        prefixed(h, "t");
        h.wait_for_tiles(count, TIMEOUT);
    }
}

/// The `(rows, cols)` of the focused terminal's PTY, as its shell sees them.
fn size_of(h: &mut Harness, tag: &str) -> (u16, u16) {
    h.send_keys(&format!("echo {tag}=$(stty size)\r"));
    let marker = format!("{tag}=");
    let find = |h: &Harness| -> Option<(u16, u16)> {
        h.screen_text().lines().find_map(|line| {
            let rest = line.split(&marker).nth(1)?;
            let mut nums = rest
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty());
            let rows = nums.next()?.parse().ok()?;
            let cols = nums.next()?.parse().ok()?;
            // The echoed command line has `$(stty` after the marker, not numbers.
            (rest.starts_with(|c: char| c.is_ascii_digit())).then_some((rows, cols))
        })
    };
    wait_until(&format!("{tag} size"), TIMEOUT, || find(h).is_some());
    find(h).unwrap()
}

/// The prefix and a focus key, then waits until terminal `to` is the focused one.
fn focus(h: &mut Harness, key: &str, to: usize) {
    prefixed(h, key);
    h.wait_for_focused_tile(to, TIMEOUT);
}

/// The title row and the inner rect of each terminal of the grid:
/// `(row, column, columns, rows)`, the rows being those of the screen under the title row.
fn shape(tiles: &[Tile]) -> Vec<(usize, usize, usize, usize)> {
    tiles
        .iter()
        .map(|t| (t.row, t.col, t.width, t.height))
        .collect()
}

/// Waits until `check` finds nothing wrong (it lists what is not yet as wanted); panics with
/// that list and the screen after the time-out. Every asserted cell is read inside the wait.
fn wait_for_cells(h: &Harness, what: &str, check: impl Fn(&Harness) -> Vec<String>) {
    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        let wrong = check(h);
        if wrong.is_empty() {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for {what}: {wrong:?}; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The rows of terminal `tile`'s screen that start with `text`, as window rows.
fn rows_starting(h: &Harness, tile: &Tile, text: &str) -> Vec<usize> {
    let (top, left, width, height) = tile.inner();
    (top..top + height)
        .filter(|&row| h.text_at(row, left, width).starts_with(text))
        .collect()
}

#[test]
fn three_four_and_five_terminals_get_the_grid_and_their_own_pty_sizes() {
    let mut h = attached(SIZE);
    assert_eq!(
        size_of(&mut h, "S0"),
        (22, 94),
        "one terminal: the panel area less the two gap columns on its left and the padding \
         (two columns on either side, a row above and below)"
    );
    assert!(h.tiles().is_empty(), "one terminal has no title row");

    // Two side by side in the 98 columns right of the gap: blocks of 47 and 49 columns with
    // two gap columns between them, each a title row and the rows down to the window's last.
    prefixed(&mut h, "t");
    let two = h.wait_for_tiles(2, TIMEOUT);
    assert_eq!(shape(&two), [(0, 2, 47, 23), (0, 51, 49, 23)]);
    assert_eq!(two[0].gap(100), Some(49));
    assert_eq!(two[1].gap(100), None, "it reaches the window's edge");
    // The PTY is the block less its title row and its padding.
    assert_eq!(two[1].inner(), (2, 53, 45, 21));
    assert_eq!(size_of(&mut h, "S2"), (21, 45));
    h.capture("two");

    prefixed(&mut h, "t");
    let three = h.wait_for_tiles(3, TIMEOUT);
    // Terminal 1 keeps the left half at full height; 3 starts under 2 on the right half,
    // past the gap row. The bottom track keeps the odd row.
    assert_eq!(
        shape(&three),
        [(0, 2, 47, 23), (0, 51, 49, 10), (12, 51, 49, 11)]
    );
    assert_eq!(three[0].title, "1 ❯  sh");
    assert_eq!(three[1].title, "2 ❯  sh");
    assert_eq!(three[2].title, "3 ❯  sh");
    // No box is drawn anywhere.
    let screen = h.screen_text();
    assert!(!screen.contains(['╭', '╮', '╰', '╯', '│', '─']), "{screen}");

    // The new terminal has focus: its PTY is the lower right block less its title row and
    // its padding.
    assert_eq!(h.focused_tile(), Some(3));
    assert_eq!(size_of(&mut h, "S3"), (9, 45));
    h.capture("three");
    focus(&mut h, LEFT, 1);
    assert_eq!(size_of(&mut h, "S1"), (21, 43));
    focus(&mut h, RIGHT, 2);
    assert_eq!(size_of(&mut h, "T2"), (8, 45));

    // A fourth gives the 2x2 grid.
    prefixed(&mut h, "t");
    let four = h.wait_for_tiles(4, TIMEOUT);
    assert_eq!(
        shape(&four),
        [
            (0, 2, 47, 10),
            (0, 51, 49, 10),
            (12, 2, 47, 11),
            (12, 51, 49, 11)
        ]
    );
    assert_eq!(size_of(&mut h, "S4"), (9, 45));
    focus(&mut h, LEFT, 3);
    assert_eq!(size_of(&mut h, "T3"), (9, 43));
    h.capture("four");

    // A fifth: terminal 1 at full height, then a 2x2 grid of half widths.
    prefixed(&mut h, "t");
    let five = h.wait_for_tiles(5, TIMEOUT);
    assert_eq!(
        shape(&five),
        [
            (0, 2, 47, 23),
            (0, 51, 22, 10),
            (0, 75, 25, 10),
            (12, 51, 22, 11),
            (12, 75, 25, 11)
        ]
    );
    assert_eq!(size_of(&mut h, "S5"), (9, 21));
    h.capture("five");
    focus(&mut h, LEFT, 4);
    focus(&mut h, LEFT, 1);
    assert_eq!(size_of(&mut h, "T1"), (21, 43));
}

#[test]
fn a_100_by_30_panel_area_gives_the_ptys_their_block_sizes() {
    let mut h = attached((100, 30));
    // One terminal on the defaults: 94 columns from column 4 and 28 rows from row 1, the
    // gap beside the sidebar and the padding taken off.
    assert_eq!(size_of(&mut h, "P1"), (28, 94));
    h.capture("stty-one");
    // Two side by side: 43 and 45 columns, from columns 4 and 53, 27 rows from row 2.
    grow(&mut h, 2);
    let two = h.wait_for_tiles(2, TIMEOUT);
    assert_eq!(
        (two[0].inner(), two[1].inner()),
        ((2, 4, 43, 27), (2, 53, 45, 27))
    );
    assert_eq!(size_of(&mut h, "P2"), (27, 45));
    focus(&mut h, LEFT, 1);
    assert_eq!(size_of(&mut h, "Q1"), (27, 43));
    // Three: the right half split in two blocks of 14 and 15 rows around the gap row.
    prefixed(&mut h, "t");
    h.wait_for_tiles(3, TIMEOUT);
    assert_eq!(size_of(&mut h, "P3"), (12, 45));
    focus(&mut h, UP, 2);
    assert_eq!(size_of(&mut h, "Q2"), (11, 45));
    focus(&mut h, LEFT, 1);
    assert_eq!(size_of(&mut h, "R1"), (27, 43));
    h.capture("stty-three");
}

#[test]
fn on_catppuccin_a_single_terminal_is_a_block_on_the_shade_right_of_the_gap() {
    let mut h = Harness::builder(SIZE)
        .config_unset("padding")
        .colors((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e))
        .deck();
    h.wait_for_text("$", TIMEOUT);
    let panel = rgb(0x25, 0x25, 0x36);
    // A default cell, a cell with its own background (red), and a reversed default cell.
    h.send_keys("clear; printf 'ab\\033[41mR\\033[0m\\033[7mV\\033[0m\\n'\r");
    // Each asserted cell is part of the wait: the screen's top row, row 1 from column 4,
    // inside the block's padding.
    let row = 1;
    let drawn = |h: &Harness| {
        let (a, red, rev) = (h.cell(row, 4), h.cell(row, 6), h.cell(row, 7));
        let (left, right, past) = (h.cell(row, 1), h.cell(row, 99), h.cell(row, 60));
        let (top, under) = (h.cell(0, 50), h.cell(23, 50));
        a.ch == 'a'
            && a.bg == panel
            && a.fg == DEFAULT_FG
            && red.ch == 'R'
            && red.bg == Color::Indexed(1)
            && rev.ch == 'V'
            && rev.inverse()
            && rev.fg == DEFAULT_FG
            && rev.bg == panel
            && left.ch == ' '
            && h.is_background(left.bg)
            && (right.ch, right.bg) == (' ', panel)
            && (past.ch, past.bg) == (' ', panel)
            && (top.ch, top.bg) == (' ', panel)
            && (under.ch, under.bg) == (' ', panel)
            // The two gap columns on the terminal's background, the block from column 2 to
            // the window's edge, on every row.
            && (0..24).all(|y| {
                h.is_background(h.cell(y, 0).bg)
                    && h.is_background(h.cell(y, 1).bg)
                    && h.cell(y, 2).bg == panel
                    && h.cell(y, 99).bg == panel
            })
    };
    wait_until("the cells on the shade right of the gap", TIMEOUT, || {
        drawn(&h)
    });
    h.capture("catppuccin-single");
}

#[test]
fn two_terminals_fill_their_rects_to_the_gap_and_to_the_last_row() {
    let mut h = attached(SIZE);
    grow(&mut h, 2);
    // In each terminal, a line of `=` as wide as its PTY: it neither wraps nor leaves a
    // blank column before the padding.
    for (number, key) in [(2, RIGHT), (1, LEFT)] {
        focus(&mut h, key, number);
        let tile = h.tile(number).unwrap();
        h.send_keys("c=$(stty size)\r");
        h.send_keys("printf '%*s\\n' ${c#* } ''|tr ' ' =\r");
        let (_, left, width, _) = tile.inner();
        // One row of `=` exactly as wide as the screen (it did not wrap), the prompt right
        // under it.
        wait_until("the line of = and the prompt under it", TIMEOUT, || {
            let lines = rows_starting(&h, &tile, "=");
            lines.len() == 1
                && h.text_at(lines[0], left, width) == "=".repeat(width)
                && h.text_at(lines[0] + 1, left, 2) == "$ "
        });
    }
    // The gap beside the sidebar and the gap between them are blank on every row, on the
    // default background; the padding inside each block is blank on its shade, as is each
    // terminal's last column.
    let blank = |h: &Harness, row: usize, col: usize| {
        let cell = h.cell(row, col);
        cell.ch == ' ' && h.is_background(cell.bg)
    };
    let padding = [
        (1, 10),
        (23, 10),
        (1, 60),
        (23, 60),
        (5, 2),
        (5, 3),
        (5, 47),
        (5, 48),
        (5, 51),
        (5, 52),
        (5, 98),
        (5, 99),
    ];
    wait_until("the gaps, the padding and the shade", TIMEOUT, || {
        let shade = h.cell(5, 46).bg;
        (0..24).all(|row| [0, 1, 49, 50].iter().all(|&col| blank(&h, row, col)))
            && shade != DEFAULT_BG
            && h.cell(5, 97).bg == shade
            && padding
                .iter()
                .all(|&(row, col)| (h.cell(row, col).ch, h.cell(row, col).bg) == (' ', shade))
    });
    h.capture("full-width");

    // Output scrolls down to the row above the block's bottom padding in both.
    for (number, key) in [(1, LEFT), (2, RIGHT)] {
        focus(&mut h, key, number);
        let tile = h.tile(number).unwrap();
        h.send_keys("seq 101 140\r");
        // The last number above the prompt on the last row (which comes in a later write),
        // and the first row under the title row and the padding is the screen's first row.
        wait_until(&format!("terminal {number} scrolled"), TIMEOUT, || {
            rows_starting(&h, &tile, "140") == [21]
                && rows_starting(&h, &tile, "$") == [22]
                && rows_starting(&h, &tile, "121") == [2]
        });
    }
    h.capture("bottom-row");
}

#[test]
fn the_title_rows_take_their_shades_from_the_terminals_colours() {
    // Catppuccin Mocha, the terminal of `reference/mock.py`.
    let mut h = Harness::builder(SIZE)
        .config_unset("padding")
        .colors((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e))
        .deck();
    h.wait_for_text("$", TIMEOUT);
    grow(&mut h, 2);
    h.send_keys("sleep 30\r");
    let (panel, element) = (rgb(0x25, 0x25, 0x36), rgb(0x2d, 0x2e, 0x3f));
    let muted = rgb(0x93, 0x99, 0xb2);
    // The muted spinner of the running command, in terminal 2's status slot.
    let check = |h: &Harness| {
        let mut wrong = Vec::new();
        let mut want = |ok: bool, what: String| {
            if !ok {
                wrong.push(what);
            }
        };
        let tiles = h.tiles();
        want(
            shape(&tiles) == [(0, 2, 47, 23), (0, 51, 49, 23)],
            format!("the tiles {:?}", shape(&tiles)),
        );
        // Terminal 2 is focused: `element` across its 49 columns, the accent bar, the
        // number muted, the icon in the text colour, the name bold in it.
        for col in 51..100 {
            want(
                h.cell(0, col).bg == element,
                format!("element at column {col}"),
            );
        }
        let bar = h.cell(0, 51);
        want((bar.ch, bar.fg) == ('┃', ACCENT), "the bar".into());
        let (number, icon) = (h.cell(0, 53), h.cell(0, 55));
        want((number.ch, number.fg) == ('2', muted), "number 2".into());
        want((icon.ch, icon.fg) == ('❯', DEFAULT_FG), "icon 2".into());
        want(h.text_at(0, 58, 5) == "sleep", "the name".into());
        for col in 58..63 {
            let cell = h.cell(0, col);
            want(
                cell.bold() && cell.fg == DEFAULT_FG,
                format!("bold name at {col}"),
            );
        }
        // The muted spinner of the running command in the mark's slot, which ends two
        // columns before the row's end, the window's edge.
        let mark = h.cell(0, 96);
        want(
            mark.ch != ' ' && mark.fg == muted && !mark.bold(),
            "the mark".into(),
        );
        want(h.text_at(0, 97, 3) == "   ", "blank after the mark".into());
        want(h.text_at(0, 95, 1) == " ", "blank before the mark".into());
        // Terminal 1 is not: `panel` across its 47 columns, no bar, everything muted: one
        // with its block.
        for col in 2..49 {
            let cell = h.cell(0, col);
            want(
                cell.bg == panel && !cell.bold(),
                format!("panel at column {col}"),
            );
        }
        want(h.text_at(0, 2, 10) == "  1 ❯  sh ", "title 1".into());
        for col in [4, 6, 9, 10] {
            want(h.cell(0, col).fg == muted, format!("muted at column {col}"));
        }
        want(
            h.text_at(0, 11, 38).trim().is_empty(),
            "a shell at its prompt has no mark".into(),
        );
        // The screens' default cells and the padding around them are on the `panel`
        // shade; the gaps on the terminal's own background.
        for (row, col) in [(2, 4), (2, 53), (22, 97), (1, 2), (23, 60), (5, 99)] {
            want(
                h.cell(row, col).bg == panel,
                format!("shade at {row},{col}"),
            );
        }
        for (row, col) in [(0, 49), (0, 50), (12, 50), (5, 0), (5, 1)] {
            want(
                h.is_background(h.cell(row, col).bg),
                format!("gap at {row},{col}"),
            );
        }
        wrong
    };
    wait_for_cells(&h, "the title rows' shades", check);
    h.capture("catppuccin");
}

#[test]
fn the_bordered_look_draws_the_rule_and_the_gap_in_the_same_cells() {
    let mut h = Harness::builder(SIZE)
        .config_unset("padding")
        .silent_colors()
        .deck();
    h.wait_for_text("$", TIMEOUT);
    grow(&mut h, 3);
    h.wait_for_tiles(3, TIMEOUT);
    let check = |h: &Harness| {
        let mut wrong = Vec::new();
        let mut want = |ok: bool, what: String| {
            if !ok {
                wrong.push(what);
            }
        };
        // The same rects as the filled look.
        let tiles = h.tiles();
        want(
            shape(&tiles) == [(0, 2, 47, 23), (0, 51, 49, 10), (12, 51, 49, 11)],
            format!("the tiles {:?}", shape(&tiles)),
        );
        // The line in the first of the two gap columns, a blank in the second, then the
        // title rule.
        for (row, col, width, text) in [
            (0, 2, 11, "─ 1 ❯  sh ─".to_string()),
            (0, 13, 36, "─".repeat(36)),
            (0, 49, 13, "│ ─ 2 ❯  sh ─".to_string()),
            (0, 62, 38, "─".repeat(38)),
            (12, 49, 13, "│ ─ 3 ❯  sh ─".to_string()),
        ] {
            want(
                h.text_at(row, col, width) == text,
                format!("{text:?} at {row},{col}"),
            );
        }
        // The gap's line on every row, the inset area's full height; the gap beside the
        // sidebar and the gap's second column blank, with no fill.
        for row in 0..24 {
            want(h.cell(row, 49).ch == '│', format!("the gap at row {row}"));
            for col in [0, 1, 50] {
                let gap = h.cell(row, col);
                want(
                    gap.ch == ' ' && h.is_background(gap.bg),
                    format!("blank gap at {row},{col}"),
                );
            }
        }
        // The gap row between 2 and 3 is blank: the title rule is the only line. So are the
        // padding rows inside terminal 1's block.
        for (row, col, width) in [(11, 51, 49), (1, 2, 47), (23, 2, 47)] {
            want(
                h.text_at(row, col, width).trim().is_empty(),
                format!("blank row {row} from {col}"),
            );
        }
        // No fills: a screen's default cells keep the terminal's background.
        want(h.cell(5, 10).bg == DEFAULT_BG, "no fill".into());
        // No box and no bar; the focused terminal's name is bold in the accent.
        want(
            !h.screen_text().contains(['╭', '╮', '╰', '╯', '┃']),
            "no box and no bar".into(),
        );
        want(h.focused_tile() == Some(3), "terminal 3 focused".into());
        let name = h.cell(12, 58);
        want(
            name.bold() && name.fg == ACCENT,
            "name 3 in the accent".into(),
        );
        want(!h.cell(0, 58).bold(), "name 2 not bold".into());
        wrong
    };
    wait_for_cells(&h, "the bordered grid", check);
    h.capture("bordered-three");
    // And the same PTY sizes.
    assert_eq!(size_of(&mut h, "B3"), (9, 45));
    focus(&mut h, LEFT, 1);
    assert_eq!(size_of(&mut h, "B1"), (21, 43));
}

#[test]
fn focus_keys_follow_the_layout_and_typing_reaches_only_the_focused_terminal() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    // The shell prints the word at the start of a row of the focused terminal's screen.
    let say = |h: &mut Harness, number: usize, word: &str| {
        // The echoed command line has quotes inside the word.
        let (a, b) = word.split_at(2);
        h.send_keys(&format!("echo {a}''{b}\r"));
        let tile = h.tile(number).unwrap();
        wait_until(word, TIMEOUT, || !rows_starting(h, &tile, word).is_empty());
    };

    assert_eq!(h.focused_tile(), Some(3), "the new terminal");
    // From the lower right: Left goes to the big terminal, Right returns to terminal 2.
    for (key, to, word) in [
        (LEFT, 1, "AAAA"),
        (RIGHT, 2, "BBBB"),
        (DOWN, 3, "CCCC"),
        (UP, 2, "DDDD"),
    ] {
        focus(&mut h, key, to);
        say(&mut h, to, word);
        // The word is printed once, in the focused terminal: the others did not get the
        // keys.
        let counts: Vec<usize> = h
            .tiles()
            .iter()
            .map(|t| rows_starting(&h, t, word).len())
            .collect();
        let mut want = [0, 0, 0];
        want[to - 1] = 1;
        assert_eq!(counts, want, "{word}");
    }
    // The letters work as well, and nothing moves past the edge.
    for (key, to) in [
        ("j", 3),
        ("j", 3),
        ("k", 2),
        ("k", 2),
        ("h", 1),
        ("h", 1),
        ("l", 2),
    ] {
        focus(&mut h, key, to);
    }
    h.capture("focus");
}

#[test]
fn closing_a_terminal_asks_then_reflows_and_focus_follows() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    prefixed(&mut h, "x");
    h.wait_for_text("Close terminal 3?", TIMEOUT);
    h.capture("confirm");
    // `n` keeps it.
    h.send_keys("n");
    wait_until("the question to go", TIMEOUT, || {
        !h.screen_text().contains("Close terminal")
    });
    h.wait_for_tiles(3, TIMEOUT);

    prefixed(&mut h, "x");
    h.wait_for_text("Close terminal 3?", TIMEOUT);
    h.send_keys("y");
    wait_until("the question to go", TIMEOUT, || {
        !h.screen_text().contains("Close terminal")
    });
    let two = h.wait_for_tiles(2, TIMEOUT);
    // Terminal 2 took focus and grew to the full height of the right half.
    assert_eq!(shape(&two), [(0, 2, 47, 23), (0, 51, 49, 23)]);
    h.wait_for_focused_tile(2, TIMEOUT);
    assert_eq!(size_of(&mut h, "C2"), (21, 45));
    h.capture("closed");
    focus(&mut h, LEFT, 1);
    assert_eq!(size_of(&mut h, "C1"), (21, 43));
}

#[test]
fn exit_in_one_of_three_reflows_and_one_of_two_leaves_a_single_terminal_with_no_title_row() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    h.send_keys("exit\r");
    let two = h.wait_for_tiles(2, TIMEOUT);
    assert_eq!(shape(&two), [(0, 2, 47, 23), (0, 51, 49, 23)]);
    h.capture("two-after-exit");
    assert_eq!(size_of(&mut h, "E2"), (21, 45));

    prefixed(&mut h, "x");
    h.wait_for_text("Close terminal 2?", TIMEOUT);
    h.send_keys("y");
    wait_until("no title rows", TIMEOUT, || {
        h.tiles().is_empty() && !h.screen_text().contains("Close terminal")
    });
    assert_eq!(size_of(&mut h, "E1"), (22, 94));
    h.capture("single");
}

#[test]
fn a_second_terminal_and_back_gives_the_first_its_top_row_again() {
    let mut h = attached(SIZE);
    // One terminal: its screen is the window less the gap beside the sidebar and the
    // padding, from row 1 and column 4.
    let screen = |h: &Harness, row: usize| h.text_at(row, 4, 94).trim_end().to_string();
    h.send_keys("seq 201 230\r");
    wait_until("the output", TIMEOUT, || {
        screen(&h, 21) == "230" && screen(&h, 22).starts_with('$') && screen(&h, 1) == "210"
    });
    assert!(h.tiles().is_empty());

    // `prefix t`: two terminals, and the first one's screen starts under its title row and
    // its padding row.
    prefixed(&mut h, "t");
    let two = h.wait_for_tiles(2, TIMEOUT);
    assert_eq!(two[0].inner(), (2, 4, 43, 21));
    assert_eq!(two[0].title, "1 ❯  sh");
    wait_until("terminal 1 a row shorter", TIMEOUT, || {
        h.text_at(2, 4, 3) == "211"
            && h.text_at(21, 4, 3) == "230"
            && h.cell(1, 4).ch == ' '
            && h.cell(1, 4).bg != DEFAULT_BG
    });

    // `prefix x` and yes: one terminal again, with its top row back.
    prefixed(&mut h, "x");
    h.wait_for_text("Close terminal 2?", TIMEOUT);
    h.send_keys("y");
    wait_until("one terminal", TIMEOUT, || {
        h.tiles().is_empty() && !h.screen_text().contains("Close terminal")
    });
    // The gap beside the sidebar on the terminal's background, the block from column 2 on
    // the shade, its top padding row included.
    let shade = h.cell(5, 10).bg;
    wait_until("the top row back", TIMEOUT, || {
        screen(&h, 1) == "210"
            && screen(&h, 21) == "230"
            && [0, 1].iter().all(|&col| h.is_background(h.cell(0, col).bg))
            && [2, 49, 50, 99]
                .iter()
                .all(|&col| h.cell(0, col).bg == shade)
    });
    assert_eq!(size_of(&mut h, "R1"), (22, 94));
    h.capture("back-to-one");
}

#[test]
fn a_window_without_room_refuses_the_fifth_terminal() {
    // 46x16, 44 columns right of the gap: five terminals would leave every column track 14
    // or 15 columns, under the 16 a track needs (10 inside, the padding's 4 and the gap's 2).
    let mut h = attached((46, 16));
    grow(&mut h, 4);
    prefixed(&mut h, "t");
    let toast = h.wait_for_toast("not enough room for another terminal", TIMEOUT);
    h.capture("refused");
    // In a window this small the toast covers title rows: a click takes it away.
    h.click(toast.row + 1, toast.col + 4);
    h.wait_for_no_toast("not enough room", TIMEOUT);
    assert_eq!(h.tiles().len(), 4, "{}", h.screen_text());
    assert_eq!(h.rows().len(), 16);
}

#[test]
fn the_wheel_scrolls_an_unfocused_terminal_without_moving_focus() {
    let mut h = attached(SIZE);
    grow(&mut h, 2);
    focus(&mut h, LEFT, 1);
    let one = h.tile(1).unwrap();
    h.send_keys("seq 1 500\r");
    wait_until("500", TIMEOUT, || {
        !rows_starting(&h, &one, "500").is_empty()
    });
    focus(&mut h, RIGHT, 2);

    // A wheel notch over terminal 1 (cell 10,5, 1-based).
    h.send_keys("\x1b[<64;10;5M");
    wait_until("terminal 1 to scroll back", TIMEOUT, || {
        rows_starting(&h, &one, "500").is_empty()
    });
    assert_eq!(h.focused_tile(), Some(2), "focus did not move");
    let bar = h.rows().pop().unwrap_or_default();
    assert!(!bar.contains("SCROLL"), "{bar}");
    h.capture("wheel");
}

/// Runs a shell snippet that prints `READY` once it waits for `count` bytes, then prints
/// them in hex after `GOT:`.
fn start_reader(h: &mut Harness, setup: &str, count: usize) {
    h.send_keys(&format!(
        "set +m; {setup}; stty raw -echo; printf 'REA%s\\r\\n' DY; \
         x=$(dd bs=1 count={count} 2>/dev/null | od -An -tx1 -v | tr -d ' \\n'); \
         stty sane; printf 'GOT:%s\\r\\n' \"$x\"; sleep 30\r"
    ));
    h.wait_for_text("READY", TIMEOUT);
}

#[test]
fn a_click_focuses_an_unfocused_terminal_and_only_the_next_one_reaches_the_program() {
    let mut h = attached(SIZE);
    grow(&mut h, 2);
    focus(&mut h, LEFT, 1);
    start_reader(&mut h, "printf '\\033[?1000h\\033[?1006h'", 9);
    focus(&mut h, RIGHT, 2);

    // Press and release at (6, 4) of the window, 1-based, inside terminal 1.
    h.send_keys("\x1b[<0;6;4M");
    h.send_keys("\x1b[<0;6;4m");
    h.wait_for_focused_tile(1, TIMEOUT);
    h.capture("clicked");
    assert!(
        !h.screen_text().contains("GOT:1b"),
        "the first click is not forwarded"
    );

    // The second click is the program's: terminal 1's screen starts in the window's fifth
    // column, under its title row and its padding row, so (10, 5) of the window is (6, 3)
    // of it.
    assert_eq!(h.tile(1).unwrap().inner(), (2, 4, 43, 21));
    h.send_keys("\x1b[<0;10;5M");
    h.wait_for_text("GOT:1b5b3c303b363b334d", TIMEOUT);
}

#[test]
fn a_click_on_a_title_row_focuses_its_terminal_and_reaches_no_program() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    // Terminal 1's program asks for the mouse.
    focus(&mut h, LEFT, 1);
    start_reader(&mut h, "printf '\\033[?1000h\\033[?1006h'", 10);
    let tiles = h.wait_for_tiles(3, TIMEOUT);

    // Terminal 3's title row is under the gap row that is the boundary under terminal 2: a
    // press and a release on it are a click.
    let (row, col, _) = tiles[2].title_row();
    h.click(row, col + 20);
    h.wait_for_focused_tile(3, TIMEOUT);
    // Terminal 2's has nothing above it.
    let (row, col, width) = tiles[1].title_row();
    h.click(row, col + width - 1);
    h.wait_for_focused_tile(2, TIMEOUT);
    // Terminal 1's, twice: the click that focuses it, and one on the focused terminal's own
    // title row, which is not the program's either.
    let (row, col, _) = tiles[0].title_row();
    h.click(row, col + 10);
    h.wait_for_focused_tile(1, TIMEOUT);
    h.click(row, col + 10);
    h.capture("title-click");
    // Nothing moved: the clicks resized nothing.
    assert_eq!(
        shape(&h.tiles()),
        [(0, 2, 47, 23), (0, 51, 49, 10), (12, 51, 49, 11)]
    );
    // The first click the program gets is the one in its screen: the row under the title
    // and the padding, (15, 3) of the window.
    h.send_keys("\x1b[<0;15;3M");
    h.wait_for_text("GOT:1b5b3c303b31313b314d", TIMEOUT);
}

#[test]
fn a_smaller_client_sees_the_same_focus_and_the_layout_cropped() {
    let mut big = attached(SIZE);
    grow(&mut big, 3);
    prefixed(&mut big, LEFT);
    prefixed(&mut big, RIGHT);
    big.wait_for_focused_tile(2, TIMEOUT);

    let path = big.home().path().to_string_lossy().into_owned();
    let small = Harness::builder((70, 12)).env("DECK_HOME", &path).deck();
    small.wait_for_tiles(3, TIMEOUT);
    // The newest client sizes the terminals; the big one types, so they are sized for it
    // again, and the small window shows that layout cropped.
    assert_eq!(size_of(&mut big, "B2"), (8, 45));
    wait_until("the cropped layout", TIMEOUT, || {
        small.tile(2).is_some_and(|t| (t.row, t.col) == (0, 51))
    });
    small.capture("cropped");
    // The same focus, the daemon's layout: terminal 2 starts at column 51 and is cut at 70;
    // terminal 1 keeps its 47 columns and its gap, and terminal 3 is below the window (the
    // harness reads a block down to the window's last row).
    assert_eq!(small.focused_tile(), Some(2));
    let tiles = small.tiles();
    assert_eq!(shape(&tiles), [(0, 2, 47, 11), (0, 51, 19, 11)]);
    assert_eq!(small.rows().len(), 12);
    assert_eq!(tiles[0].title, "1 ❯  sh");
    assert!(small.is_background(small.cell(5, 49).bg), "the gap");
}
