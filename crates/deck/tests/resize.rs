//! Resizing, end to end: the real `deck` in a PTY. The resize keys and their repeat, the
//! reset, dragging a gap column or a gap row with the mouse, and the sizes surviving count
//! and window changes.

#![allow(
    clippy::unwrap_used,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::thread::sleep;
use std::time::Duration;

use support::{ACCENT, Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
const LEFT: &str = "\x1b[D";
const RIGHT: &str = "\x1b[C";
const DOWN: &str = "\x1b[B";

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

/// The (row, column) of the first cell of terminal `n`'s title row: the top-left corner of
/// its rect.
fn corner(h: &Harness, n: usize) -> Option<(usize, usize)> {
    h.tile(n).map(|t| (t.row, t.col))
}

fn wait_corner(h: &Harness, n: usize, at: (usize, usize)) {
    let deadline = std::time::Instant::now() + TIMEOUT;
    while corner(h, n) != Some(at) {
        assert!(
            std::time::Instant::now() < deadline,
            "timed out waiting for terminal {n} at {at:?}: it is at {:?}; the screen is:\n{}",
            corner(h, n),
            h.screen_text()
        );
        sleep(Duration::from_millis(10));
    }
}

/// The window's last row, where the floating bar shows.
fn status(h: &Harness) -> String {
    h.screen_text()
        .split('\n')
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// Adds terminals until the panel has `n`.
fn grow(h: &mut Harness, n: usize) {
    for count in 2..=n {
        prefixed(h, "t");
        wait_until(&format!("box {count}"), TIMEOUT, || {
            corner(h, count).is_some()
        });
    }
}

/// Moves focus to terminal `n` of three (the layout of the spec's mockup).
fn focus_of_three(h: &mut Harness, n: usize) {
    let moves: &[&str] = match n {
        1 => &[LEFT],
        2 => &[LEFT, RIGHT],
        _ => &[],
    };
    for key in moves {
        prefixed(h, key);
    }
    h.wait_for_focused_tile(n, TIMEOUT);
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
            (rest.starts_with(|c: char| c.is_ascii_digit())).then_some((rows, cols))
        })
    };
    wait_until(&format!("{tag} size"), TIMEOUT, || find(h).is_some());
    find(h).unwrap()
}

#[test]
fn a_resize_key_grows_the_terminal_and_the_next_one_repeats_without_the_prefix() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    focus_of_three(&mut h, 1);
    // The grid starts after the two gap columns beside the sidebar: the title rows are on
    // row 0, terminal 2's after terminal 1's 47 columns and the two gap columns.
    assert_eq!(corner(&h, 2), Some((0, 51)));

    // A step is 5% of the 98 columns right of the gap, rounded down: 4 columns.
    prefixed(&mut h, "L");
    wait_corner(&h, 2, (0, 55));
    wait_until("the resize badge", TIMEOUT, || {
        let status = status(&h);
        status.contains(" RESIZE ") && status.contains("H J K L resize  = reset")
    });
    assert!(
        status(&h).contains("H J K L resize  = reset"),
        "{}",
        status(&h)
    );
    h.capture("repeating");
    // No prefix: within a second the same key resizes again.
    h.send_keys("L");
    wait_corner(&h, 2, (0, 59));
    // Any other key ends the repeat and goes to the terminal.
    h.send_keys("echo OK\r");
    wait_until("the badge to go", TIMEOUT, || {
        !status(&h).contains("RESIZE")
    });
    wait_until("the shell's answer", TIMEOUT, || {
        h.rows().iter().any(|r| r.trim() == "OK")
    });
    assert_eq!(corner(&h, 2), Some((0, 59)));
    assert_eq!(
        size_of(&mut h, "R1"),
        (21, 51),
        "47 columns and two steps of 4, less the padding; the rows less the title row and \
         the padding"
    );
    h.capture("resized");
}

#[test]
fn the_key_moves_the_boundary_on_the_side_it_points_to() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    focus_of_three(&mut h, 2);
    // J on terminal 2 moves the boundary between 2 and 3, the gap row above terminal 3's
    // title row, down.
    assert_eq!(corner(&h, 3), Some((12, 51)));
    prefixed(&mut h, "J");
    wait_corner(&h, 3, (13, 51));
    // L on terminal 2: its left edge is the main boundary, which moves right (2 shrinks).
    prefixed(&mut h, "L");
    wait_corner(&h, 2, (0, 55));
    wait_corner(&h, 3, (13, 55));
    // J on terminal 3: the row boundary moves down (3 shrinks).
    focus_of_three_by_keys(&mut h);
    prefixed(&mut h, "J");
    wait_corner(&h, 3, (14, 55));
    h.capture("moved");
}

fn focus_of_three_by_keys(h: &mut Harness) {
    prefixed(h, DOWN);
    h.wait_for_focused_tile(3, TIMEOUT);
}

#[test]
fn resizing_stops_at_the_minimum_without_errors_and_keys_never_leak_to_the_terminal() {
    let mut h = attached(SIZE);
    grow(&mut h, 2);
    prefixed(&mut h, LEFT);
    h.wait_for_focused_tile(1, TIMEOUT);
    prefixed(&mut h, "L");
    for _ in 0..14 {
        sleep(Duration::from_millis(60));
        h.send_keys("L");
    }
    // Terminal 2 keeps 16 columns, the least a column track has: 10 inside, the padding's 4
    // and, as every track does, the gap's 2.
    wait_corner(&h, 2, (0, 84));
    sleep(Duration::from_millis(200));
    assert!(!status(&h).contains("layout"), "{}", status(&h));
    h.capture("minimum");
    // Wait out the repeat, then ask the shell: the Ls were all keys, none text.
    wait_until("the repeat to end", TIMEOUT, || {
        !status(&h).contains("RESIZE")
    });
    assert_eq!(size_of(&mut h, "M1"), (21, 76));
    assert_eq!(h.tile(2).unwrap().inner(), (2, 86, 12, 21));
    assert!(!h.screen_text().contains("LL"), "{}", h.screen_text());
}

#[test]
fn a_paste_during_the_repeat_ends_it_and_reaches_the_terminal() {
    let mut h = attached(SIZE);
    grow(&mut h, 2);
    prefixed(&mut h, LEFT);
    prefixed(&mut h, "L");
    // A step of 5% of the 98 columns right of the gap, rounded down: 4 columns.
    wait_corner(&h, 2, (0, 55));
    h.send_bytes(b"\x1b[200~PASTED\x1b[201~");
    h.wait_for_text("PASTED", TIMEOUT);
    assert!(!status(&h).contains("RESIZE"), "{}", status(&h));
    // The repeat is over: the key is text now.
    h.send_keys("L");
    h.wait_for_text("PASTEDL", TIMEOUT);
    assert_eq!(corner(&h, 2), Some((0, 55)));
}

#[test]
fn the_reset_restores_the_default_split() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    focus_of_three(&mut h, 1);
    prefixed(&mut h, "L");
    wait_corner(&h, 2, (0, 55));
    h.send_keys("L");
    wait_corner(&h, 2, (0, 59));
    prefixed(&mut h, "=");
    wait_corner(&h, 2, (0, 51));
    assert_eq!(size_of(&mut h, "D1"), (21, 43));
    h.capture("reset");
}

#[test]
fn dragging_the_gap_column_and_the_gap_row_moves_them_with_the_pointer_and_the_program_sees_none_of_it()
 {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    focus_of_three(&mut h, 1);
    // Terminal 1's program asks for the mouse and waits for one 9-byte click.
    h.send_keys(
        "set +m; printf '\\033[?1000h\\033[?1002h\\033[?1006h'; stty raw -echo; printf 'REA%s\\r\\n' DY; \
         x=$(dd bs=1 count=9 2>/dev/null | od -An -tx1 -v | tr -d ' \\n'); \
         stty sane; printf 'GOT:%s\\r\\n' \"$x\"; sleep 30\r",
    );
    h.wait_for_text("READY", TIMEOUT);

    // Press on the first of terminal 1's two gap columns (1-based 50), then move and
    // release: the gap lands on the pointer's column and the next, so terminal 2 starts two
    // columns on.
    assert_eq!(h.tile(1).unwrap().gap(100), Some(49));
    h.send_keys("\x1b[<0;50;6M");
    sleep(Duration::from_millis(50));
    h.send_keys("\x1b[<32;60;6M");
    wait_corner(&h, 2, (0, 61));
    sleep(Duration::from_millis(50));
    h.send_keys("\x1b[<32;70;6M");
    wait_corner(&h, 2, (0, 71));
    assert_eq!(h.tile(1).unwrap().gap(100), Some(69));
    h.capture("dragging");
    h.send_keys("\x1b[<0;70;6m");
    sleep(Duration::from_millis(200));
    assert_eq!(corner(&h, 2), Some((0, 71)));
    assert!(!h.screen_text().contains("GOT:1b"), "{}", h.screen_text());

    // A press on terminal 3's title row (row 12, 1-based 13) focuses it; moving it resizes
    // nothing.
    assert_eq!(corner(&h, 3), Some((12, 71)));
    h.send_keys("\x1b[<0;81;13M");
    h.wait_for_focused_tile(3, TIMEOUT);
    h.send_keys("\x1b[<32;81;17M");
    sleep(Duration::from_millis(50));
    h.send_keys("\x1b[<0;81;17m");
    sleep(Duration::from_millis(200));
    assert_eq!(corner(&h, 3), Some((12, 71)), "a title row does not resize");
    focus_of_three(&mut h, 1);
    // The gap row above it (row 11, 1-based 12) is the boundary under terminal 2: a press
    // on it that moves drags it, and it lands on the pointer's row.
    h.send_keys("\x1b[<0;81;12M");
    sleep(Duration::from_millis(50));
    h.send_keys("\x1b[<32;81;17M");
    wait_corner(&h, 3, (17, 71));
    h.capture("dragging-gap-row");
    sleep(Duration::from_millis(50));
    h.send_keys("\x1b[<32;81;9M");
    wait_corner(&h, 3, (9, 71));
    h.send_keys("\x1b[<0;81;9m");
    sleep(Duration::from_millis(200));
    assert_eq!(corner(&h, 3), Some((9, 71)));
    assert_eq!(h.tile(2).unwrap().inner(), (2, 73, 25, 5));
    assert_eq!(h.tile(3).unwrap().inner(), (11, 73, 25, 12));
    // No drag moved the focus or reached the program.
    assert_eq!(h.focused_tile(), Some(1));
    assert!(!h.screen_text().contains("GOT:1b"), "{}", h.screen_text());

    // The program does get a click inside its terminal: the screen starts in the window's
    // fifth column under the title row and the padding row, so (10, 5) of the window is
    // (6, 3) of it.
    h.send_keys("\x1b[<0;10;5M");
    h.wait_for_text("GOT:1b5b3c303b363b334d", TIMEOUT);
}

#[test]
fn a_window_resized_during_a_drag_keeps_the_gap_on_the_pointer() {
    let mut h = attached(SIZE);
    grow(&mut h, 2);
    // Press on the gap column (1-based 50) and move: the gap follows.
    h.send_keys("\x1b[<0;50;6M");
    sleep(Duration::from_millis(50));
    h.send_keys("\x1b[<32;60;6M");
    wait_corner(&h, 2, (0, 61));
    // The window grows under the drag: the layout is the new window's, and the next motion
    // puts the gap on the pointer's column in it.
    h.resize(120, 30);
    wait_until("the wider window", TIMEOUT, || {
        h.tile(2).is_some_and(|t| t.col + t.width == 120)
    });
    // The same motion again until the gap moves: this works around input the client's
    // reader can hold after a window resize until more bytes arrive, a reader issue tracked
    // separately and not part of what this test checks.
    let deadline = std::time::Instant::now() + TIMEOUT;
    while corner(&h, 2) != Some((0, 81)) {
        assert!(
            std::time::Instant::now() < deadline,
            "the gap never followed: terminal 2 at {:?}",
            corner(&h, 2)
        );
        h.send_keys("\x1b[<32;80;6M");
        sleep(Duration::from_millis(100));
    }
    h.capture("drag-after-resize");
    h.send_keys("\x1b[<0;80;6m");
    sleep(Duration::from_millis(200));
    assert_eq!(corner(&h, 2), Some((0, 81)));
    assert_eq!(h.tile(1).unwrap().gap(120), Some(79));
    // The PTYs have the new window's sizes: terminal 1's 77 columns less the padding, 30
    // rows less the title row and the padding.
    prefixed(&mut h, LEFT);
    h.wait_for_focused_tile(1, TIMEOUT);
    assert_eq!(size_of(&mut h, "W1"), (27, 73));
}

#[test]
fn a_dragged_gap_column_is_the_accent_bar_and_a_dragged_gap_row_the_accent_line() {
    let mut h = attached(SIZE);
    grow(&mut h, 3);
    focus_of_three(&mut h, 2);
    let accent = ACCENT;
    let bar = |h: &Harness, row: usize| {
        let cell = h.cell(row, 49);
        cell.ch == '┃' && cell.fg == accent
    };
    // The gap is blank until it is dragged; then its first column is the bar in the accent
    // on every row of the grid but the last, where the floating bar shows the badge, and its
    // second stays blank.
    assert_eq!(h.cell(5, 49).ch, ' ');
    h.send_keys("\x1b[<0;50;6M");
    wait_until("the accent bar", TIMEOUT, || {
        (0..23).all(|row| bar(&h, row) && h.cell(row, 50).ch == ' ')
    });
    // The badge alone ends its row: the harness drops the blank after it.
    wait_until("the badge", TIMEOUT, || status(&h).contains(" RESIZE"));
    h.capture("dragged-gap");
    h.send_keys("\x1b[<0;50;6m");
    wait_until("the gap blank again", TIMEOUT, || {
        (0..24).all(|row| h.cell(row, 49).ch == ' ')
    });

    // A press on terminal 3's title row focuses it, marks nothing, and moving it is no
    // drag.
    let line = |h: &Harness, row: usize| {
        (51..100).all(|col| {
            let cell = h.cell(row, col);
            cell.ch == '━' && cell.fg == accent
        })
    };
    h.send_keys("\x1b[<0;61;13M");
    h.wait_for_focused_tile(3, TIMEOUT);
    let title = h.cell(12, 60).bg;
    h.send_keys("\x1b[<32;61;15M");
    sleep(Duration::from_millis(100));
    assert_eq!(corner(&h, 3), Some((12, 51)), "a title row does not resize");
    assert!(!status(&h).contains("RESIZE"), "{}", status(&h));
    h.send_keys("\x1b[<0;61;15m");
    // A press on the gap row above it: the line in the accent along the boundary, under
    // terminal 2 only; it follows the pointer.
    h.send_keys("\x1b[<0;61;12M");
    wait_until("the accent line", TIMEOUT, || line(&h, 11));
    h.send_keys("\x1b[<32;61;15M");
    // The title row under it keeps its shade: the drag marks only the gap row.
    wait_until("the line on the pointer's row", TIMEOUT, || {
        corner(&h, 3) == Some((15, 51))
            && line(&h, 14)
            && h.cell(14, 30).ch == ' '
            && h.cell(15, 60).bg == title
    });
    h.capture("dragged-gap-row");
    h.send_keys("\x1b[<0;61;15m");
    wait_until("the gap row blank again", TIMEOUT, || {
        (51..100).all(|col| h.cell(14, col).ch == ' ')
    });
    assert_eq!(h.focused_tile(), Some(3), "a drag does not focus");
}

#[test]
fn custom_sizes_survive_adding_and_closing_terminals() {
    let mut h = attached(SIZE);
    grow(&mut h, 2);
    prefixed(&mut h, LEFT);
    // Two steps of 4 columns (5% of the 98 right of the gap, rounded down).
    prefixed(&mut h, "L");
    wait_corner(&h, 2, (0, 55));
    h.send_keys("L");
    wait_corner(&h, 2, (0, 59));
    // A third terminal: the big one keeps its share.
    prefixed(&mut h, "t");
    wait_until("three boxes", TIMEOUT, || corner(&h, 3).is_some());
    assert_eq!(corner(&h, 2), Some((0, 59)));
    h.capture("added");
    // Closing it returns to the same split.
    prefixed(&mut h, "x");
    h.wait_for_text("Close terminal 3?", TIMEOUT);
    h.send_keys("y");
    wait_until("two boxes", TIMEOUT, || corner(&h, 3).is_none());
    wait_corner(&h, 2, (0, 59));
}

#[test]
fn default_sizes_follow_the_shape_rule_with_no_resize_at_all() {
    let mut h = attached(SIZE);
    grow(&mut h, 5);
    assert_eq!(
        corner(&h, 2),
        Some((0, 51)),
        "terminal 1 has half the width"
    );
    assert_eq!(corner(&h, 3), Some((0, 75)));
}

#[test]
fn a_narrow_window_draws_a_clamped_copy_and_the_exact_sizes_come_back() {
    let mut h = attached((200, 24));
    grow(&mut h, 2);
    prefixed(&mut h, LEFT);
    prefixed(&mut h, "L");
    // Steps of 5% of the 198 columns right of the gap, rounded down: 9 columns.
    wait_corner(&h, 2, (0, 110));
    for at in [119, 128, 137, 146, 155, 164, 173] {
        sleep(Duration::from_millis(60));
        h.send_keys("L");
        wait_corner(&h, 2, (0, at));
    }
    // Terminal 2 is 27 columns to the window's edge, 23 of them its screen's inside the
    // padding.
    wait_corner(&h, 2, (0, 173));
    wait_until("the repeat to end", TIMEOUT, || {
        !status(&h).contains("RESIZE")
    });
    prefixed(&mut h, RIGHT);
    h.wait_for_focused_tile(2, TIMEOUT);
    assert_eq!(size_of(&mut h, "N1"), (21, 23));

    h.resize(40, 24);
    wait_until("the narrow layout", TIMEOUT, || {
        corner(&h, 2).is_some_and(|(_, c)| c < 40)
    });
    // The clamped copy: terminal 2 keeps 16 columns, the least a column track has (10
    // inside, the padding's 4 and the gap's 2, as every track does).
    assert_eq!(corner(&h, 2), Some((0, 24)));
    h.capture("narrow");
    assert_eq!(size_of(&mut h, "N2"), (21, 12));

    h.resize(200, 24);
    wait_corner(&h, 2, (0, 173));
    assert_eq!(size_of(&mut h, "N3"), (21, 23));
}
