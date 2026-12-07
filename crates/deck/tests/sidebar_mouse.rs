//! Resizing the sidebar with the mouse, end to end: the real `deck` in a PTY. Mouse events
//! are written to the outer terminal as the SGR sequences a terminal sends (1-based cells).

#![allow(
    clippy::unwrap_used,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use support::{Harness, TIMEOUT, stdout, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
const ENTER: &str = "\r";

fn attached_with(size: (u16, u16), config: &[(&str, &str)]) -> Harness {
    let mut builder = Harness::builder(size).config_unset("sidebar");
    for (key, value) in config {
        builder = builder.config(key, value);
    }
    let h = builder.deck();
    h.wait_for_shell(TIMEOUT);
    h
}

fn attached() -> Harness {
    attached_with(SIZE, &[])
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

fn rows(h: &Harness) -> Vec<String> {
    h.rows()
}

/// What the shell reports for `stty size`, once it answers. Every ask has its own tag, so an
/// earlier answer still on the screen is never taken for this one. The ask is repeated every
/// second: crossterm can leave typed bytes unread after a window resize until the next ones
/// arrive (its poll drops the TTY's readiness when the SIGWINCH is handled first).
fn stty(h: &mut Harness) -> String {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let mut tags = Vec::new();
    let deadline = Instant::now() + TIMEOUT;
    let mut asked = None;
    loop {
        if asked.is_none_or(|at: Instant| at.elapsed() >= Duration::from_secs(1)) {
            let tag = format!("Q{}Q", CALLS.fetch_add(1, Ordering::Relaxed));
            h.send_keys(&format!("echo {tag}$(stty size)E\r"));
            tags.push(tag);
            asked = Some(Instant::now());
        }
        let text = h.screen_text();
        for tag in &tags {
            for line in text.lines() {
                // The echoed command line has `$(stty` after the tag, not numbers.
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
            "wanted {want}, got {got}:\n{}\n{}",
            h.screen_text(),
            std::fs::read_to_string(h.home().log_file()).unwrap_or_default()
        );
    }
}

/// A left press at the 0-based `column` of row 4.
fn press(h: &mut Harness, column: u16) {
    h.send_keys(&format!("\x1b[<0;{};5M", column + 1));
}

/// Motion with the left button held, to the 0-based `column`.
fn motion(h: &mut Harness, column: u16) {
    h.send_keys(&format!("\x1b[<32;{};5M", column + 1));
    sleep(Duration::from_millis(50));
}

fn release(h: &mut Harness, column: u16) {
    h.send_keys(&format!("\x1b[<0;{};5m", column + 1));
}

/// A whole drag of the separator from `from` to `to`.
fn drag(h: &mut Harness, from: u16, to: u16) {
    press(h, from);
    sleep(Duration::from_millis(50));
    motion(h, to);
    release(h, to);
}

fn wait_gone(h: &Harness, text: &str) {
    wait_until(&format!("{text:?} to go"), TIMEOUT, || {
        !h.screen_text().contains(text)
    });
}

fn switch_to(h: &mut Harness, name: &str) {
    prefixed(h, "S");
    h.wait_for_list("the session picker's band", TIMEOUT, |list| {
        list.band.starts_with("switch enter")
    });
    h.send_keys(name);
    h.send_keys(ENTER);
    // The client is attached to the session (the sidebar may be hidden).
    wait_until(&format!("the session {name}"), TIMEOUT, || {
        let ls = String::from_utf8_lossy(&h.run_deck(&["ls"]).stdout).into_owned();
        ls.lines()
            .any(|l| l.starts_with(name) && l.contains("(attached)"))
    });
}

#[test]
fn dragging_the_separator_resizes_the_shell_and_back() {
    let mut h = attached();
    assert_eq!(stty(&mut h), "24 69");
    press(&mut h, 28);
    sleep(Duration::from_millis(50));
    motion(&mut h, 40);
    h.wait_for_text("SIDEBAR 40", TIMEOUT);
    // The session name in the header, on row 1.
    let accent = h.cell(1, 5).fg;
    wait_until("the accent separator", TIMEOUT, || {
        h.cell(5, 40).ch == '┃' && h.cell(5, 40).fg == accent
    });
    h.capture("sidebar-dragged");
    release(&mut h, 40);
    wait_gone(&h, "SIDEBAR 40");
    wait_stty(&mut h, "24 57");
    // The pointer is still on it: the heavy line, not in the accent colour.
    assert_eq!(h.cell(5, 40).ch, '┃');
    assert_ne!(h.cell(5, 40).fg, accent);

    drag(&mut h, 40, 28);
    wait_stty(&mut h, "24 69");
}

#[test]
fn the_width_stops_at_the_limits() {
    let mut h = attached();
    drag(&mut h, 28, 80);
    wait_stty(&mut h, "24 37");
    drag(&mut h, 60, 3);
    wait_stty(&mut h, "24 77");
}

#[test]
fn the_panel_area_keeps_twenty_columns_in_a_narrow_window() {
    let mut h = attached_with((60, 24), &[]);
    drag(&mut h, 28, 58);
    // The panel area's 20 columns, without the padding column on either side.
    wait_stty(&mut h, "24 18");
}

#[test]
fn a_switch_keeps_the_dragged_width_and_a_hidden_sidebar() {
    let mut h = attached();
    let out = h.run_deck(&["new", "other", "-d"]);
    assert!(out.status.success());
    drag(&mut h, 28, 40);
    wait_stty(&mut h, "24 57");
    switch_to(&mut h, "other");
    wait_stty(&mut h, "24 57");
    // Hidden before the switch: the other session's shell has the full width.
    prefixed(&mut h, "b");
    wait_stty(&mut h, "24 98");
    switch_to(&mut h, "main");
    wait_stty(&mut h, "24 98");
}

#[test]
fn a_shrinking_window_shrinks_a_wide_sidebar_and_a_growing_one_does_not_widen_it() {
    let mut h = attached_with((81, 24), &[("sidebar_width", "60")]);
    h.wait_for_text("▾", TIMEOUT);
    h.resize(80, 24);
    let separator = |h: &Harness| h.separator_column(5);
    wait_until("the sidebar at 59", TIMEOUT, || separator(&h) == Some(59));
    wait_stty(&mut h, "24 18");
    h.resize(100, 24);
    wait_stty(&mut h, "24 38");
    assert_eq!(separator(&h), Some(59));
}

#[test]
fn the_drag_never_reaches_a_program_that_asked_for_the_mouse() {
    let mut h = attached();
    h.send_keys(
        "set +m; printf '\\033[?1000h\\033[?1002h\\033[?1006h'; stty raw -echo; printf 'REA%s\\r\\n' DY; \
         x=$(dd bs=1 count=9 2>/dev/null | od -An -tx1 -v | tr -d ' \\n'); \
         stty sane; printf 'GOT:%s\\r\\n' \"$x\"; sleep 30\r",
    );
    h.wait_for_text("READY", TIMEOUT);
    drag(&mut h, 28, 40);
    sleep(Duration::from_millis(300));
    assert!(!h.screen_text().contains("GOT:1b"), "{}", h.screen_text());
    // A click inside the terminal (now at column 43, after the two gap columns) still
    // reaches it: cell (4, 3).
    h.send_keys("\x1b[<0;48;4M");
    h.wait_for_text("GOT:1b5b3c303b353b344d", TIMEOUT);
}

#[test]
fn the_dragged_width_survives_hiding_and_showing_the_sidebar() {
    let mut h = attached();
    drag(&mut h, 28, 40);
    wait_stty(&mut h, "24 57");
    prefixed(&mut h, "b");
    wait_stty(&mut h, "24 98");
    prefixed(&mut h, "b");
    wait_stty(&mut h, "24 57");
}

#[test]
fn a_press_on_the_separator_with_the_sidebar_hidden_does_nothing() {
    let mut h = attached();
    prefixed(&mut h, "b");
    wait_stty(&mut h, "24 98");
    drag(&mut h, 28, 40);
    sleep(Duration::from_millis(200));
    assert!(!h.screen_text().contains("SIDEBAR"));
    prefixed(&mut h, "b");
    wait_stty(&mut h, "24 69");
}

#[test]
fn a_press_on_a_sidebar_row_still_focuses_it() {
    let mut h = attached();
    h.wait_for_active_row("  ❯  sh", TIMEOUT);
    // The project row (row 3, 1-based 4): folding it hides its panel.
    h.send_keys("\x1b[<0;5;4M");
    h.send_keys("\x1b[<0;5;4m");
    wait_gone(&h, "  ❯  sh");
}

#[test]
fn a_drag_keeps_the_ratios_of_the_terminals() {
    let mut h = attached();
    prefixed(&mut h, "t");
    // The first column of terminal 2's rect: its title row's.
    let corner = |h: &Harness| h.tile(2).map(|t| t.col);
    wait_until("two terminals", TIMEOUT, || corner(&h).is_some());
    // Terminal 2 is focused; grow it to the right side's 60%: the left one to 40%.
    prefixed(&mut h, "\x1b[D");
    prefixed(&mut h, "L");
    h.send_keys("L");
    // The left terminal's share of the panel area, in thousandths.
    let share = |at: usize, sidebar: usize, panel: usize| (at - sidebar) * 1000 / panel;
    let wait_share =
        |h: &Harness, what: &str, sidebar: usize, panel: usize, ok: &dyn Fn(usize) -> bool| {
            wait_until(what, TIMEOUT, || {
                corner(h).is_some_and(|c| c > sidebar && c < 100 && ok(share(c, sidebar, panel)))
            });
            corner(h).unwrap()
        };
    // Two resize steps move the split past 520 (the settled layout is 535); the layout
    // passes through smaller shares on the way.
    let before = wait_share(&h, "the split moved by both steps", 29, 71, &|a| a >= 520);
    drag(&mut h, 28, 40);
    let a = share(before, 29, 71);
    let after = wait_share(
        &h,
        &format!("the share after the drag to be within 20 of {a}"),
        41,
        59,
        &|b| a.abs_diff(b) <= 20,
    );
    let b = share(after, 41, 59);
    assert!(a.abs_diff(b) <= 20, "{a} vs {b}");
    assert!(a > 510, "the split was moved: {a}");
}

/// crossterm drops a SIGWINCH that becomes ready together with typed input, so the client
/// also watches the signal itself. Typing while the window changes size must leave the
/// shell at the last size. (Without that, this fails in about half the runs.)
#[test]
fn a_resize_during_typing_is_never_lost() {
    let mut h = attached();
    for i in 0..12 {
        h.send_keys("echo hi\r");
        h.resize(if i % 2 == 0 { 90 } else { 100 }, 24);
    }
    h.resize(100, 24);
    wait_stty(&mut h, "24 69");
    h.resize(90, 24);
    h.send_keys("echo hi\r");
    wait_stty(&mut h, "24 59");
}

/// The bar row of the 24-row window: 0-based row 22, above the sidebar's padding row.
const BAR_ROW: usize = 22;
/// The same row for a click or a hover.
const BAR_Y: u16 = 22;
/// The header's row, under the padding row.
const HEAD: usize = 1;
/// The first space's row, under the header's blank row, and its first panel's row.
const SPACE_Y: u16 = 3;
const PANEL: usize = 4;
const PANEL_Y: u16 = 4;

/// Pointer motion with no button held, at the 0-based `column` and `row`.
fn hover_at(h: &mut Harness, column: u16, row: u16) {
    h.send_keys(&format!("\x1b[<35;{};{}M", column + 1, row + 1));
}

fn wait_bar(h: &Harness) {
    wait_until("the bottom bar", TIMEOUT, || {
        rows(h)
            .get(BAR_ROW)
            .is_some_and(|r| r.starts_with("  +  New "))
    });
}

#[test]
fn a_panel_row_under_the_pointer_has_the_hover_background_and_a_click_moves_the_band() {
    let mut h = attached();
    prefixed(&mut h, "c");
    wait_until("two panels, the second active", TIMEOUT, || {
        panels_in_sidebar(&h) == 2 && h.is_active_row(PANEL + 1)
    });
    // The pointer over the inactive first panel's row: the hover background across it.
    hover_at(&mut h, 10, PANEL_Y);
    wait_until("the hover background", TIMEOUT, || {
        h.cell(PANEL, 10).bg != h.cell(PANEL + 3, 10).bg
    });
    let hover = h.cell(PANEL, 10).bg;
    // To the surface's edge: the sidebar's 28 columns and its separator column.
    assert!((0..29).all(|x| h.cell(PANEL, x).bg == hover));
    assert_ne!(h.cell(PANEL, 29).bg, hover);
    assert!(!h.is_active_row(PANEL));
    h.capture("sidebar-hover");
    // A click focuses it: the band moves there and the hover is gone.
    click_at(&mut h, 10, PANEL_Y);
    wait_until("the band on the first panel", TIMEOUT, || {
        h.is_active_row(PANEL) && !h.is_active_row(PANEL + 1)
    });
    // The selected row: its own shade across the sidebar, lighter than the hover's, and the
    // accent bar in its first cell.
    let selected = h.cell(PANEL, 10).bg;
    assert!((0..29).all(|x| h.cell(PANEL, x).bg == selected));
    assert_ne!(h.cell(PANEL, 29).bg, selected);
    assert_ne!(selected, hover);
    assert_ne!(selected, h.cell(PANEL + 3, 10).bg);
    assert_eq!(h.cell(PANEL, 0).ch, '┃');
    assert_eq!(
        h.cell(PANEL, 0).fg,
        h.cell(1, 5).fg,
        "the bar is the accent"
    );
    assert_eq!(
        h.cell(PANEL, 28).ch,
        ' ',
        "the separator column stays blank"
    );
    h.capture("sidebar-band");
}

#[test]
fn the_bottom_bar_shows_the_new_chip_and_the_resume_chip_at_the_right() {
    let h = attached();
    wait_bar(&h);
    let screen = rows(&h);
    let bar = &screen[BAR_ROW];
    let sidebar: String = bar.chars().take(28).collect();
    assert_eq!(sidebar.trim_end(), "  +  New          ↻  Resume", "{bar:?}");
    // The blank row above the bar, and the padding row under it: the window's last row.
    assert!(screen[BAR_ROW - 1].chars().take(28).all(|c| c == ' '));
    assert!(screen[BAR_ROW + 1].chars().take(28).all(|c| c == ' '));
    assert_eq!(BAR_ROW + 1, usize::from(SIZE.1) - 1);
    h.capture("bottom-bar");
}

#[test]
fn the_header_reads_the_session_name_and_holds_the_new_space_chip() {
    let h = attached();
    wait_bar(&h);
    let header = rows(&h)[HEAD].clone();
    let sidebar: String = header.chars().take(28).collect();
    assert_eq!(
        sidebar.trim_end(),
        "  «  main      +  New space",
        "{header:?}"
    );
    // The padding row above it and the row under it are blank.
    for y in [HEAD - 1, HEAD + 1] {
        assert_eq!(side(&h)[y], "", "row {y}");
    }
    h.capture("header");
}

/// `deck` with the sidebar, started in `work/space/barchip` under its temp home, so the
/// directory picker lists only the test's own tree.
fn in_tree() -> Harness {
    let h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .start_in("work/space/barchip")
        .deck();
    h.wait_for_shell(TIMEOUT);
    h
}

#[test]
fn clicking_the_header_chip_adds_a_project_like_the_prefix_flow() {
    let mut h = in_tree();
    wait_bar(&h);
    // The padding row above the chip (1-based row 1) is not the chip.
    h.send_keys("\x1b[<0;15;1M");
    h.send_keys("\x1b[<0;15;1m");
    sleep(Duration::from_millis(300));
    assert!(h.dialog("New space").is_none(), "{}", h.screen_text());
    // The chip is on the header's row, 1-based row 2: the directory picker, on the start
    // directory; Enter makes the space there.
    h.send_keys("\x1b[<0;15;2M");
    h.send_keys("\x1b[<0;15;2m");
    h.wait_for_dialog("New space", TIMEOUT);
    h.wait_for_text("space/barchip  ", TIMEOUT);
    h.send_keys(ENTER);
    h.wait_for_no_dialog("New space", TIMEOUT);
    // The session's first space is `barchip`, the start directory's: the new one is `barchip 2`.
    wait_until("the barchip 2 space", TIMEOUT, || {
        side(&h).iter().any(|r| r.starts_with("  barchip 2"))
    });
    wait_bar(&h);
}

#[test]
fn a_press_outside_the_directory_picker_closes_it_and_opens_no_other() {
    let mut h = in_tree();
    wait_bar(&h);
    prefixed(&mut h, "o");
    h.wait_for_dialog("New space", TIMEOUT);
    // In 100 by 24 the picker covers all but the two outer columns, the chip too: a press
    // in the first column is outside it, closes it and goes no further.
    h.send_keys("\x1b[<0;1;2M");
    h.send_keys("\x1b[<0;1;2m");
    h.wait_for_no_dialog("New space", TIMEOUT);
    sleep(Duration::from_millis(300));
    let screen = h.screen_text();
    assert!(h.dialog("New space").is_none(), "{screen}");
    assert!(h.dialog("Rename space").is_none(), "{screen}");
}

#[test]
fn the_chip_is_drawn_in_the_selection_colours_under_the_pointer() {
    let mut h = attached();
    wait_bar(&h);
    let idle = h.cell(BAR_ROW, 3);
    hover_at(&mut h, 5, BAR_Y);
    wait_until("the chip to highlight", TIMEOUT, || {
        let c = h.cell(BAR_ROW, 3);
        c.fg != idle.fg || c.bg != idle.bg || c.flags != idle.flags
    });
    h.capture("bottom-bar-hover");
    hover_at(&mut h, 40, 5);
    wait_until("the chip to settle", TIMEOUT, || {
        let c = h.cell(BAR_ROW, 3);
        c.fg == idle.fg && c.bg == idle.bg && c.flags == idle.flags
    });
}

#[test]
fn motion_that_keeps_the_hover_target_draws_nothing() {
    let mut h = attached();
    wait_bar(&h);
    let idle = h.cell(BAR_ROW, 3);
    hover_at(&mut h, 3, BAR_Y);
    wait_until("the chip to highlight", TIMEOUT, || {
        let c = h.cell(BAR_ROW, 3);
        c.fg != idle.fg || c.bg != idle.bg || c.flags != idle.flags
    });
    sleep(Duration::from_millis(300));
    let settled = h.raw_output().len();
    for i in 1..100u16 {
        hover_at(&mut h, 1 + i % 7, BAR_Y);
    }
    sleep(Duration::from_millis(500));
    assert_eq!(h.raw_output().len(), settled, "the screen was redrawn");
}

#[test]
fn motion_over_the_sidebar_never_reaches_a_program() {
    let mut h = attached();
    h.send_keys(
        "set +m; printf '\\033[?1000h\\033[?1003h\\033[?1006h'; stty raw -echo; printf 'REA%s\\r\\n' DY; \
         x=$(dd bs=1 count=9 2>/dev/null | od -An -tx1 -v | tr -d ' \\n'); \
         stty sane; printf 'GOT:%s\\r\\n' \"$x\"; sleep 30\r",
    );
    h.wait_for_text("READY", TIMEOUT);
    hover_at(&mut h, 5, 4);
    hover_at(&mut h, 3, BAR_Y);
    sleep(Duration::from_millis(300));
    assert!(!h.screen_text().contains("GOT:1b"), "{}", h.screen_text());
    // Motion over its terminal (cell 4,3 at column 35, after the two gap columns, row 4) is
    // delivered: `ESC [ < 3 5 ; 5 ; 4`, the first nine bytes.
    hover_at(&mut h, 35, 3);
    h.wait_for_text("GOT:1b5b3c33353b353b34", TIMEOUT);
}

#[test]
fn a_window_under_ten_rows_has_no_bar_and_no_padding() {
    for height in [7, 9] {
        let h = attached_with((100, height), &[]);
        // The header is on the first row and the list starts on the third.
        wait_until("the header on row 0", TIMEOUT, || {
            side(&h)[0].starts_with("  «  main") && side(&h)[3].starts_with("  ❯  sh")
        });
        sleep(Duration::from_millis(300));
        assert!(!h.screen_text().contains("Resume"), "{}", h.screen_text());
        assert_eq!(side(&h)[1], "", "{}", h.screen_text());
        h.capture(&format!("short-{height}"));
    }
    // Ten rows: the padding rows, the header on row 1 and the bar on row 8.
    let mut h = attached_with((100, 10), &[]);
    wait_until("the bar on row 8", TIMEOUT, || {
        side(&h)[8].starts_with("  +  New")
    });
    let rows = side(&h);
    assert_eq!(rows[0], "", "{rows:?}");
    assert!(rows[1].starts_with("  «  main"), "{rows:?}");
    assert_eq!(rows[2], "", "{rows:?}");
    assert!(rows[4].starts_with("  ❯  sh"), "{rows:?}");
    assert_eq!(rows[7], "", "{rows:?}");
    assert_eq!(rows[9], "", "{rows:?}");
    h.capture("short-10");
    // A click on the padding row under the bar opens nothing; one on the bar opens the
    // new-panel dialog.
    click_at(&mut h, 3, 9);
    sleep(Duration::from_millis(200));
    assert!(new_dialog(&h).is_none(), "{}", h.screen_text());
    click_at(&mut h, 3, 8);
    wait_new_dialog(&h, NEW_TITLE);
}

// The New button and menu.

/// A directory with fake `claude` and `opencode` programs: each prints where it runs
/// and with which arguments, then waits for a line.
fn fake_agents() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("ag")
        .tempdir_in("/tmp")
        .unwrap();
    for name in ["claude", "opencode"] {
        let script = dir.path().join(name);
        fs::write(
            &script,
            "#!/bin/sh\necho \"FAKE-$(basename \"$0\")-ready cwd=$(basename \"$PWD\") args=$*\"\nread line\n",
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

/// `deck` whose shell finds the fake agents first, and nothing else that could be an agent.
fn with_agents(bin: &tempfile::TempDir, size: (u16, u16), config: &[(&str, &str)]) -> Harness {
    let mut builder = Harness::builder(size)
        .config_unset("sidebar")
        .env("PATH", &format!("{}:/usr/bin:/bin", bin.path().display()));
    for (key, value) in config {
        builder = builder.config(key, value);
    }
    let h = builder.deck();
    h.wait_for_shell(TIMEOUT);
    h
}

fn home_name(h: &Harness) -> String {
    h.home()
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

/// The sidebar's 28 columns, one string per row.
fn side(h: &Harness) -> Vec<String> {
    rows(h)
        .iter()
        .map(|r| {
            r.chars()
                .take(28)
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

fn click_at(h: &mut Harness, column: u16, row: u16) {
    h.send_keys(&format!("\x1b[<0;{};{}M", column + 1, row + 1));
    h.send_keys(&format!("\x1b[<0;{};{}m", column + 1, row + 1));
}

/// What the new-panel dialog's title starts with.
const NEW_TITLE: &str = "New panel in ";

/// `count` cells of row `row` from column `from`, as text (a wide character's second cell is
/// left out).
fn cells(h: &Harness, row: usize, from: usize, count: usize) -> String {
    (from..from + count)
        .map(|col| h.cell(row, col).ch)
        .collect()
}

/// The new-panel dialog's title when it is open: a `medium` dialog (60 columns, or the window
/// less 2) centred, its top a quarter of the way down and its header the row under it, the
/// title four columns in and `esc` four columns from the right.
fn new_dialog(h: &Harness) -> Option<String> {
    let screen = rows(h);
    let size = h.size();
    let (cols, lines) = (usize::from(size.0), usize::from(size.1));
    let width = cols.checked_sub(2)?.min(60);
    let x = (cols - width) / 2;
    // Its eight rows start a quarter of the way down, or higher, centred, when they would
    // leave less room under them than above.
    let header = (lines / 4).max(1).min(lines.checked_sub(8)?.div_ceil(2)) + 1;
    screen.get(header)?;
    let text = cells(h, header, x + 4, width - 8);
    let title = text.strip_suffix("esc")?.trim_end();
    title.starts_with(NEW_TITLE).then(|| title.to_string())
}

/// Waits for the new-panel dialog whose title starts with `title`, and gives its title.
fn wait_new_dialog(h: &Harness, title: &str) -> String {
    wait_until(&format!("the dialog {title:?}"), TIMEOUT, || {
        new_dialog(h).is_some_and(|t| t.starts_with(title))
    });
    new_dialog(h).unwrap()
}

/// Waits until the new-panel dialog is closed.
fn wait_no_new_dialog(h: &Harness) {
    wait_until("the new-panel dialog to close", TIMEOUT, || {
        new_dialog(h).is_none()
    });
}

/// Clicks the `+ New` chip of the bottom bar: the dialog opens for the active space.
fn open_menu(h: &mut Harness) {
    click_at(h, 3, BAR_Y);
    wait_new_dialog(h, NEW_TITLE);
}

/// The new-panel dialog of a 100 by 24 window: from column 20 and row 6, its title on row 7
/// at column 24, its rows from row 9 with their names at column 27 and digits at column 75.
const DIALOG_X: usize = 20;
const DIALOG_TITLE: usize = 7;
const DIALOG_ROWS: usize = 9;

/// Clicks row `index` of the new-panel dialog of a 100 by 24 window.
fn pick(h: &mut Harness, index: u16) {
    click_at(h, 40, 9 + index);
}

fn panels_in_sidebar(h: &Harness) -> usize {
    let side = side(h);
    side.iter()
        .rev()
        .skip(1)
        .filter(|r| r.contains("❯  sh"))
        .count()
}

fn new_project(h: &Harness, name: &str) -> String {
    let out = h.run_deck(&["new-space", name, "--dir", "/tmp"]);
    assert!(out.status.success(), "{}", support::stderr(&out));
    stdout(&out).trim().to_string()
}

#[test]
fn project_rows_show_no_new_button_under_the_pointer() {
    let mut h = attached();
    new_project(&h, "api");
    h.wait_for_text("api", TIMEOUT);
    // The first space's row, then `api`'s: its panel and a gap row are between them.
    let api = row_of(&h, " api").expect("the api space");
    assert_eq!(api, SPACE_Y + 3, "{:?}", side(&h));
    hover_at(&mut h, 10, SPACE_Y);
    hover_at(&mut h, 10, api);
    sleep(Duration::from_millis(300));
    assert!(!h.screen_text().contains("[ New"), "{}", h.screen_text());
}

#[test]
fn a_click_on_new_opens_the_centred_dialog_and_a_click_on_the_name_folds() {
    let mut h = attached();
    open_menu(&mut h);
    let title = format!("{NEW_TITLE}{}", home_name(&h));
    let items: Vec<&str> = ["Terminal", "Claude", "OpenCode", "Antigravity"].into();
    // The whole dialog and the bar under it, in one wait: a partly drawn frame never fails.
    wait_until("the dialog's title, rows and the bar", TIMEOUT, || {
        let count = title.chars().count();
        let rows_drawn = items.iter().enumerate().all(|(i, item)| {
            let y = DIALOG_ROWS + i;
            // Its icon, its name three columns on, its digit at the text's right edge.
            cells(&h, y, DIALOG_X + 4, 1) != " "
                && cells(&h, y, DIALOG_X + 7, item.len()) == *item
                && cells(&h, y, DIALOG_X + 55, 1) == (i + 1).to_string()
        });
        cells(&h, DIALOG_TITLE, DIALOG_X + 4, count) == title
            && rows_drawn
            // The first row is selected: the accent bar at the dialog's left edge.
            && h.cell(DIALOG_ROWS, DIALOG_X).ch == '┃'
            // The bar is as it was.
            && rows(&h)[BAR_ROW].starts_with("  +  New ")
    });
    h.capture("new-panel-dialog");
    h.send_keys("\x1b");
    wait_no_new_dialog(&h);
    // The name of the project still folds it.
    click_at(&mut h, 6, SPACE_Y);
    wait_gone(&h, "  ❯  sh");
}

#[test]
fn the_terminal_item_adds_a_panel_with_a_shell_in_the_project_root() {
    let mut h = attached();
    open_menu(&mut h);
    pick(&mut h, 0);
    wait_until("two panels", TIMEOUT, || panels_in_sidebar(&h) == 2);
    let side = side(&h);
    // The old panel keeps one terminal (no count), the new one is active.
    assert!(side[PANEL].ends_with("sh"), "{side:?}");
    assert!(side[PANEL + 1].ends_with("sh"), "{side:?}");
    assert!(h.is_active_row(PANEL + 1), "{side:?}");
    wait_until("the new shell", TIMEOUT, || h.shell_ready());
    h.send_keys("echo cwd=$(basename $PWD)\r");
    h.wait_for_text(&format!("cwd={}", home_name(&h)), TIMEOUT);
}

#[test]
fn choosing_on_a_folded_project_unfolds_it_and_shows_the_active_new_panel() {
    let mut h = attached();
    click_at(&mut h, 6, SPACE_Y);
    wait_gone(&h, "  ❯  sh");
    open_menu(&mut h);
    pick(&mut h, 0);
    wait_until("two panels, the new one active", TIMEOUT, || {
        panels_in_sidebar(&h) == 2 && h.is_active_row(PANEL + 1)
    });
}

#[test]
fn the_agent_items_add_panels_running_the_fake_agents_in_the_project_root() {
    let bin = fake_agents();
    let mut h = with_agents(&bin, SIZE, &[]);
    let home = home_name(&h);
    for (i, name) in ["claude", "opencode"].into_iter().enumerate() {
        open_menu(&mut h);
        pick(&mut h, u16::try_from(i).unwrap() + 1);
        h.wait_for_text(&format!("FAKE-{name}-ready cwd={home} args="), TIMEOUT);
    }
    wait_until("the two agent panels", TIMEOUT, || {
        let side = side(&h);
        ["claude", "opencode"]
            .iter()
            .all(|n| side.iter().any(|r| r.contains(n)))
    });
}

#[test]
fn a_missing_program_flashes_closes_the_menu_and_adds_no_panel() {
    let bin = fake_agents();
    fs::remove_file(bin.path().join("opencode")).unwrap();
    let mut h = with_agents(&bin, SIZE, &[]);
    open_menu(&mut h);
    h.send_keys("3");
    h.wait_for_toast("\"opencode\" not found in PATH", TIMEOUT);
    wait_no_new_dialog(&h);
    sleep(Duration::from_millis(200));
    assert_eq!(panels_in_sidebar(&h), 1, "{}", h.screen_text());
    assert!(!side(&h).iter().any(|r| r.contains("opencode")));
}

#[test]
fn a_configured_agent_command_is_honoured() {
    let bin = fake_agents();
    let mut h = with_agents(
        &bin,
        SIZE,
        &[("agents.opencode.command", "\"opencode --fast\"")],
    );
    open_menu(&mut h);
    h.send_keys("3");
    h.wait_for_text("args=--fast", TIMEOUT);
}

#[test]
fn the_keyboard_reaches_the_menu() {
    let bin = fake_agents();
    let mut h = with_agents(&bin, SIZE, &[]);
    prefixed(&mut h, "s");
    wait_new_dialog(&h, NEW_TITLE);
    h.send_keys("\x1b");
    wait_no_new_dialog(&h);
    // `prefix s` then `2` starts the fake Claude in a new panel.
    prefixed(&mut h, "s");
    wait_new_dialog(&h, NEW_TITLE);
    h.send_keys("2");
    h.wait_for_text(&format!("FAKE-claude-ready cwd={}", home_name(&h)), TIMEOUT);
    wait_no_new_dialog(&h);
    // Sidebar focus: Tab, j, s.
    prefixed(&mut h, "\t");
    h.wait_for_text("s session", TIMEOUT);
    h.send_keys("j");
    h.send_keys("s");
    wait_new_dialog(&h, NEW_TITLE);
    h.send_keys("3");
    h.wait_for_text(
        &format!("FAKE-opencode-ready cwd={}", home_name(&h)),
        TIMEOUT,
    );
}

#[test]
fn the_sidebar_hints_list_the_menu() {
    // Wide enough for the whole bar: it cuts what does not fit.
    let mut h = attached_with((130, 24), &[]);
    prefixed(&mut h, "\t");
    h.wait_for_text(
        "↑↓ move  ⏎ open  ←→ fold  s session  c panel  o space  r rename  x close  esc back",
        TIMEOUT,
    );
}

#[test]
fn a_click_outside_closes_the_menu_without_folding_the_row_under_it() {
    let mut h = attached();
    open_menu(&mut h);
    // The project row: a click there would fold the project.
    click_at(&mut h, 3, SPACE_Y);
    wait_no_new_dialog(&h);
    sleep(Duration::from_millis(200));
    assert_eq!(panels_in_sidebar(&h), 1, "{}", h.screen_text());
}

#[test]
fn the_dialog_is_centred_in_a_short_window() {
    let mut h = attached_with((100, 12), &[]);
    // Twelve rows: the bar is on row 10, above the padding row.
    click_at(&mut h, 3, 10);
    wait_new_dialog(&h, NEW_TITLE);
    // The dialog's eight rows centred from row 2: its rows on 5 to 8.
    wait_until("the dialog's rows on 5 to 8 and the bar", TIMEOUT, || {
        cells(&h, 5, 27, 8) == "Terminal"
            && cells(&h, 8, 27, 11) == "Antigravity"
            && rows(&h)[10].starts_with("  +  New")
    });
}

#[test]
fn the_dialog_stays_inside_a_forty_by_twelve_window() {
    // The window is too narrow for the sidebar; the dialog is the window less 2 wide.
    let mut h = Harness::builder((40, 12)).config_unset("sidebar").deck();
    h.wait_for_text("$", TIMEOUT);
    prefixed(&mut h, "s");
    let title = wait_new_dialog(&h, NEW_TITLE);
    // The title has 26 columns: the space's name is cut.
    assert!(title.chars().count() <= 26, "{title:?}");
    // From column 1 and row 2: the rows on 5 to 8, names at column 8, digits at column 34.
    wait_until("the OpenCode row with its digit", TIMEOUT, || {
        cells(&h, 7, 8, 8) == "OpenCode" && cells(&h, 7, 34, 1) == "3"
    });
}

#[test]
fn a_project_closed_by_another_client_closes_the_menu_with_a_flash() {
    let mut h = attached();
    let id = new_project(&h, "api");
    h.wait_for_text("api", TIMEOUT);
    // Sidebar focus on `api`, then the bar's New button.
    prefixed(&mut h, "\t");
    h.wait_for_text("s session", TIMEOUT);
    h.send_keys("jj");
    click_at(&mut h, 3, BAR_Y);
    wait_new_dialog(&h, "New panel in api");
    let out = h.run_deck(&["close", &id]);
    assert!(out.status.success(), "{}", support::stderr(&out));
    h.wait_for_toast("space \"api\" was closed", TIMEOUT);
    wait_no_new_dialog(&h);
}

#[test]
fn a_new_menu_key_override_moves_the_binding_and_shows_in_the_palette() {
    let mut h = attached_with(SIZE, &[("keys.new_menu", "\"M\"")]);
    prefixed(&mut h, "s");
    sleep(Duration::from_millis(300));
    assert!(new_dialog(&h).is_none());
    prefixed(&mut h, "M");
    wait_new_dialog(&h, NEW_TITLE);
    h.send_keys("\x1b");
    wait_no_new_dialog(&h);
    prefixed(&mut h, "?");
    // The command palette shows the new key.
    h.wait_for_list("new_menu on M", TIMEOUT, |list| {
        list.row("New session: terminal or agent")
            .is_some_and(|r| r.detail.ends_with(" M"))
    });
}

#[test]
fn hovering_within_a_row_draws_no_extra_frames() {
    let mut h = attached();
    hover_at(&mut h, 3, SPACE_Y);
    sleep(Duration::from_millis(300));
    let settled = h.raw_output().len();
    for i in 1..100u16 {
        hover_at(&mut h, 1 + i % 14, SPACE_Y);
    }
    sleep(Duration::from_millis(500));
    assert_eq!(h.raw_output().len(), settled, "the screen was redrawn");
}

#[test]
fn the_new_button_adds_a_terminal_panel_to_the_selected_project() {
    let mut h = attached();
    new_project(&h, "api");
    h.wait_for_text("api", TIMEOUT);
    // Sidebar focus on `api` (rows: project, its panel, api), then `+ New`.
    prefixed(&mut h, "\t");
    h.wait_for_text("s session", TIMEOUT);
    h.send_keys("jj");
    // `api` holds its own first panel (read before the dialog covers the sidebar's right).
    let api_panels = |h: &Harness| {
        side(h)
            .iter()
            .skip_while(|r| !(r.starts_with("  api") && r.ends_with("▾")))
            .skip(1)
            .take_while(|r| r.contains('❯'))
            .count()
    };
    wait_until("api's first panel", TIMEOUT, || api_panels(&h) == 1);
    click_at(&mut h, 3, BAR_Y);
    wait_new_dialog(&h, "New panel in api");
    h.send_keys("1");
    wait_until("a second panel in api", TIMEOUT, || api_panels(&h) == 2);
}

/// A left press at 0-based `column` and `row`, motion with the button held to `to`, and the
/// release there.
fn drag_row(h: &mut Harness, column: u16, row: u16, to: u16) {
    h.send_keys(&format!("\x1b[<0;{};{}M", column + 1, row + 1));
    sleep(Duration::from_millis(50));
    h.send_keys(&format!("\x1b[<32;{};{}M", column + 1, to + 1));
    sleep(Duration::from_millis(50));
    h.send_keys(&format!("\x1b[<0;{};{}m", column + 1, to + 1));
}

/// The index of the sidebar row that holds `name`.
fn row_of(h: &Harness, name: &str) -> Option<u16> {
    side(h)
        .iter()
        .position(|r| r.contains(name))
        .map(|i| u16::try_from(i).unwrap())
}

#[test]
fn dragging_a_space_row_above_another_moves_the_space() {
    let mut h = attached();
    new_project(&h, "second");
    wait_until("the second space", TIMEOUT, || {
        row_of(&h, "second").is_some()
    });
    let home = home_name(&h);
    let (first, second) = (row_of(&h, &home).unwrap(), row_of(&h, "second").unwrap());
    assert!(first < second, "{:?}", side(&h));

    // A press alone moves nothing; the drag shows the MOVE bar.
    h.send_keys(&format!("\x1b[<0;6;{}M", second + 1));
    h.send_keys(&format!("\x1b[<32;6;{}M", first + 1));
    h.wait_for_text("MOVE  esc cancel", TIMEOUT);
    h.capture("sidebar-reorder-drag");
    h.send_keys(&format!("\x1b[<0;6;{}m", first + 1));
    wait_until(
        "the second space first",
        TIMEOUT,
        || matches!((row_of(&h, "second"), row_of(&h, &home)), (Some(a), Some(b)) if a < b),
    );
    wait_gone(&h, "MOVE");
    let tree = stdout(&h.run_deck(&["ls", "--tree"]));
    let at = |name: &str| tree.find(&format!("space {name}")).unwrap_or(usize::MAX);
    assert!(at("second") < at(&home), "{tree}");
    h.capture("sidebar-reorder-dropped");
}

#[test]
fn dragging_a_panel_row_above_its_sibling_reorders_the_panel_numbers() {
    let mut h = attached();
    prefixed(&mut h, "c");
    wait_until("two panels, the second active", TIMEOUT, || {
        panels_in_sidebar(&h) == 2 && h.is_active_row(PANEL + 1)
    });
    // The second panel's row dragged onto the first's.
    drag_row(&mut h, 8, PANEL_Y + 1, PANEL_Y);
    // The active panel is the one that moved: it is the first now.
    wait_until("the moved panel first", TIMEOUT, || h.is_active_row(PANEL));
    click_at(&mut h, 10, PANEL_Y + 1);
    wait_until("the other panel active", TIMEOUT, || {
        h.is_active_row(PANEL + 1)
    });
    prefixed(&mut h, "1");
    wait_until("prefix 1 on the moved panel", TIMEOUT, || {
        h.is_active_row(PANEL)
    });
}

/// How many terminal rows (a tree glyph at column 2) the sidebar shows.
fn terminal_rows(h: &Harness) -> usize {
    side(h)
        .iter()
        .filter(|r| r.chars().nth(3).is_some_and(|c| c == '├' || c == '└'))
        .count()
}

/// Whether the grid's terminal numbered `n` has the focused title row.
fn grid_focus_on(h: &Harness, n: usize) -> bool {
    h.focused_tile() == Some(n)
}

#[test]
fn a_grid_panel_shows_a_row_per_terminal_and_a_click_focuses_it() {
    let mut h = attached();
    prefixed(&mut h, "t");
    prefixed(&mut h, "t");
    wait_until("three terminal rows", TIMEOUT, || terminal_rows(&h) == 3);
    let side_rows = side(&h);
    assert!(side_rows[PANEL + 1].starts_with("   ├ "), "{side_rows:?}");
    assert!(side_rows[PANEL + 3].starts_with("   └ "), "{side_rows:?}");
    // The new terminal has focus; its row is not the band, the panel's row is.
    wait_until("focus on 3", TIMEOUT, || grid_focus_on(&h, 3));
    assert!(h.is_active_row(PANEL));
    h.capture("sidebar-terminal-rows");
    // A click on the first terminal's row moves the grid's focused title row to it.
    click_at(&mut h, 10, PANEL_Y + 1);
    wait_until("focus on 1", TIMEOUT, || grid_focus_on(&h, 1));
    h.capture("sidebar-terminal-row-clicked");
}

#[test]
fn a_click_on_a_terminal_row_of_another_panel_makes_that_panel_active() {
    let mut h = attached();
    prefixed(&mut h, "t");
    wait_until("two terminal rows", TIMEOUT, || terminal_rows(&h) == 2);
    prefixed(&mut h, "c");
    // Rows: the space, the grid panel with its two terminals, the new active panel.
    wait_until("the second panel active", TIMEOUT, || {
        h.is_active_row(PANEL + 3)
    });
    assert!(!h.is_active_row(PANEL));
    click_at(&mut h, 10, PANEL_Y + 1);
    wait_until("the grid panel active, terminal 1 focused", TIMEOUT, || {
        h.is_active_row(PANEL) && grid_focus_on(&h, 1)
    });
    h.capture("sidebar-terminal-row-other-panel");
}

#[test]
fn closing_a_terminal_removes_its_row() {
    let mut h = attached();
    prefixed(&mut h, "t");
    prefixed(&mut h, "t");
    wait_until("three terminal rows", TIMEOUT, || terminal_rows(&h) == 3);
    h.send_keys("exit\r");
    wait_until("two terminal rows", TIMEOUT, || terminal_rows(&h) == 2);
    h.capture("sidebar-terminal-row-closed");
}
