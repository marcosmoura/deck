//! The collapsed sidebar, end to end: the real `deck` in a PTY. Mouse events are written to
//! the outer terminal as the SGR sequences a terminal sends (1-based cells).

#![allow(
    clippy::unwrap_used,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use support::{Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
/// The header's row, under the sidebar's padding row; the same row for a click.
const HEAD: usize = 1;
const CHIP_ROW: u16 = 1;
/// The first row of the list: the first entry of the collapsed strip, or the first space.
const LIST: usize = 3;
/// The bottom bar's row in the 24-row window: the row before the padding row.
const BAR: usize = 22;

fn attached_with(config: &[(&str, &str)]) -> Harness {
    let mut builder = Harness::builder(SIZE).config_unset("sidebar");
    for (key, value) in config {
        builder = builder.config(key, value);
    }
    let h = builder.deck();
    h.wait_for_shell(TIMEOUT);
    h
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

fn rows(h: &Harness) -> Vec<String> {
    h.rows()
}

fn row(h: &Harness, y: usize) -> String {
    rows(h).get(y).cloned().unwrap_or_default()
}

/// The collapsed strip's eight columns on row `y`, without the blanks at their end. The
/// separator column after them is blank in the filled look.
fn strip(h: &Harness, y: usize) -> String {
    let cells: String = row(h, y).chars().take(9).collect();
    cells.trim_end().to_string()
}

fn click_at(h: &mut Harness, column: u16, row: u16) {
    h.send_keys(&format!("\x1b[<0;{};{}M", column + 1, row + 1));
    h.send_keys(&format!("\x1b[<0;{};{}m", column + 1, row + 1));
}

/// What the shell reports for `stty size`, asked again every second until it answers; every
/// ask has its own tag, so an earlier answer on the screen is never taken for this one.
fn stty(h: &mut Harness) -> String {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let mut tags = Vec::new();
    let deadline = Instant::now() + TIMEOUT;
    let mut asked = None;
    loop {
        if asked.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(1)) {
            let tag = format!("Q{}Q", CALLS.fetch_add(1, Ordering::Relaxed) + 9000);
            h.send_keys(&format!("echo {tag}$(stty size)E\r"));
            tags.push(tag);
            asked = Some(Instant::now());
        }
        let text = h.screen_text();
        for tag in &tags {
            for line in text.lines() {
                for rest in line.split(tag.as_str()).skip(1) {
                    if rest.starts_with(|c: char| c.is_ascii_digit())
                        && let Some(end) = rest.find('E')
                    {
                        return rest[..end].to_string();
                    }
                }
            }
        }
        assert!(Instant::now() < deadline, "no size:\n{text}");
        sleep(Duration::from_millis(20));
    }
}

fn wait_stty(h: &mut Harness, want: &str) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let got = stty(h);
        if got == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "wanted {want}, got {got}:\n{}",
            h.screen_text()
        );
    }
}

#[test]
fn the_chips_collapse_and_expand_the_sidebar_and_the_terminals_follow() {
    let mut h = attached_with(&[]);
    wait_until("the header chip", TIMEOUT, || {
        row(&h, HEAD).starts_with("  «  main")
    });
    wait_stty(&mut h, "24 69");
    h.capture("expanded");

    click_at(&mut h, 1, CHIP_ROW);
    wait_until("the collapsed sidebar", TIMEOUT, || {
        strip(&h, HEAD) == "    »"
    });
    // The focused terminal of the active panel is the selected entry: the accent bar in
    // its first cell.
    wait_until("the entry", TIMEOUT, || strip(&h, LIST) == "   ❯  1");
    assert_eq!(h.cell(LIST, 0).ch, '┃');
    wait_until("the New chip", TIMEOUT, || strip(&h, BAR) == "    +");
    // The padding rows and the blank rows next to the chips are empty.
    for y in [HEAD - 1, HEAD + 1, BAR - 1, BAR + 1] {
        assert_eq!(strip(&h, y), "", "row {y}: {}", row(&h, y));
    }
    // The strip and its separator column have the sidebar's shade, the selected entry a
    // lighter one across the strip.
    let (shade, selected) = (h.cell(HEAD, 6).bg, h.cell(LIST, 6).bg);
    // The padding column right of the separator has the terminal's background.
    wait_until("the padding beside the strip", TIMEOUT, || {
        shade != h.cell(HEAD, 10).bg
    });
    assert_ne!(selected, shade);
    assert!((0..10).all(|x| h.cell(LIST, x).bg == selected));
    for y in 0..24 {
        assert_eq!(h.separator_column(y), Some(9), "row {y}");
        let edge = if y == LIST { selected } else { shade };
        assert_eq!((h.cell(y, 9).ch, h.cell(y, 9).bg), (' ', edge), "row {y}");
    }
    assert!(h.is_active_row(LIST));
    wait_stty(&mut h, "24 88");
    h.capture("collapsed");

    click_at(&mut h, 3, CHIP_ROW);
    wait_until("the full sidebar", TIMEOUT, || {
        row(&h, HEAD).starts_with("  «  main")
    });
    wait_stty(&mut h, "24 69");
    h.capture("expanded-again");
}

#[test]
fn a_click_on_an_entry_activates_its_panel() {
    let mut h = attached_with(&[]);
    h.wait_for_text("▾", TIMEOUT);
    prefixed(&mut h, "c");
    // Two panels, the second active: its row has the band.
    // Expanded: the space on the list's first row, its two panels under it.
    wait_until("two panels", TIMEOUT, || h.is_active_row(LIST + 2));
    click_at(&mut h, 1, CHIP_ROW);
    wait_until("two entries", TIMEOUT, || {
        strip(&h, LIST + 1).ends_with("❯  2") && strip(&h, LIST).ends_with("❯  1")
    });
    wait_until("the band on entry 2", TIMEOUT, || {
        h.is_active_row(LIST + 1) && !h.is_active_row(LIST)
    });
    h.capture("collapsed-two-panels");
    // A click on the padding row and on the blank row under the chip changes nothing.
    click_at(&mut h, 2, CHIP_ROW - 1);
    click_at(&mut h, 2, CHIP_ROW + 1);
    click_at(&mut h, 2, CHIP_ROW + 2);
    wait_until("the band on entry 1", TIMEOUT, || {
        h.is_active_row(LIST) && !h.is_active_row(LIST + 1)
    });
    assert_eq!(strip(&h, HEAD), "    »", "still collapsed");
    h.capture("collapsed-first-entry-clicked");
    click_at(&mut h, 3, CHIP_ROW);
    wait_until("the first panel active", TIMEOUT, || {
        h.is_active_row(LIST + 1)
    });
}

#[test]
fn it_starts_collapsed_and_the_bound_key_expands_it() {
    let mut h = attached_with(&[
        ("sidebar_collapsed", "true"),
        ("keys", "{ collapse_sidebar = \"B\" }"),
    ]);
    wait_until("collapsed at start", TIMEOUT, || strip(&h, HEAD) == "    »");
    // The daemon sized the terminal for the strip: no reflow after attach.
    wait_stty(&mut h, "24 88");
    prefixed(&mut h, "B");
    wait_until("the full sidebar", TIMEOUT, || {
        row(&h, HEAD).starts_with("  «  main")
    });
    wait_stty(&mut h, "24 69");
    prefixed(&mut h, "B");
    wait_until("collapsed again", TIMEOUT, || strip(&h, HEAD) == "    »");
    wait_stty(&mut h, "24 88");
}
