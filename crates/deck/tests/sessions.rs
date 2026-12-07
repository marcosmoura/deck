//! The session picker and the session commands, end to end: the real `deck` in a PTY.

mod support;

use alacritty_terminal::vte::ansi::{NamedColor, Rgb};
use support::{ACCENT, Color, Harness, ListView, TIMEOUT, stderr, stdout, wait_until};

const SIZE: (u16, u16) = (100, 30);
/// The terminal the spec's reference (`mock.py`) is drawn for: Catppuccin Mocha.
const MOCHA: ((u8, u8, u8), (u8, u8, u8)) = ((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e));

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Spec(Rgb { r, g, b })
}
const PREFIX: &[u8] = b"\x1b ";
const ENTER: &str = "\r";
const CTRL_U: &str = "\x15";
const CTRL_O: &str = "\x0f";
const CTRL_R: &str = "\x12";
const CTRL_X: &str = "\x18";

/// `deck` with the sidebar of the product's defaults, once its first prompt is up.
fn attached() -> Harness {
    let h = Harness::builder(SIZE).config_unset("sidebar").deck();
    h.wait_for_shell(TIMEOUT);
    h
}

/// `deck <args>` in a PTY on the same home as `first`.
fn deck_in_pty(first: &Harness, args: &[&str]) -> Harness {
    let path = first.home().path().to_string_lossy().into_owned();
    let mut argv = vec![env!("CARGO_BIN_EXE_deck")];
    argv.extend_from_slice(args);
    Harness::builder(SIZE)
        .config_unset("sidebar")
        .env("DECK_HOME", &path)
        .spawn(&argv)
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

fn rows(h: &Harness) -> Vec<String> {
    h.rows()
}

/// Waits until the sidebar header (the second row, under the padding row) names the session.
fn wait_for_session(h: &Harness, name: &str) {
    wait_until(&format!("the session {name}"), TIMEOUT, || {
        // The sidebar header has the session's name after the collapse chip.
        rows(h).get(1).is_some_and(|r| {
            r.trim_start()
                .strip_prefix('«')
                .and_then(|r| r.split_whitespace().next())
                == Some(name)
        })
    });
}

fn new_detached(h: &Harness, name: &str) {
    let out = h.run_deck(&["new", name, "-d"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), format!("{name}\n"));
}

fn ls(h: &Harness) -> String {
    stdout(&h.run_deck(&["ls"]))
}

/// Opens the session picker and waits for its dialog: the band with its actions.
fn open_picker(h: &mut Harness) {
    prefixed(h, "S");
    h.wait_for_list("the session picker's band", TIMEOUT, |list| {
        list.band.starts_with("switch enter")
    });
}

/// Types `text` in the picker's search field and waits until the list holds only `only`,
/// with the band right under it.
fn filter(h: &mut Harness, text: &str, only: &str) -> ListView {
    h.send_keys(text);
    h.wait_for_list(&format!("only {only:?}"), TIMEOUT, |list| {
        list.header == text
            && list.labels() == [only]
            && list.band_row == list.first_row + 3
            && list.band.starts_with("switch enter")
    })
}

/// Waits until the picker lists `main` and `other`, the first selected and the band right
/// under them: the whole dialog in its final places, so its rows can be pointed at.
fn wait_for_both(h: &Harness) -> ListView {
    h.wait_for_list("both sessions", TIMEOUT, |list| {
        list.rows.len() == 2
            && list.row("main").is_some()
            && list.row("other").is_some()
            && list.rows.first().is_some_and(|r| r.selected)
            && list.band_row == list.first_row + 4
            && list.band.starts_with("switch enter")
    })
}

#[test]
fn the_picker_lists_every_session_with_the_current_one_marked() {
    let mut h = attached();
    new_detached(&h, "other");
    // A cell of the sidebar, to see the backdrop on.
    let plain = h.cell(1, 2).bg;
    open_picker(&mut h);
    let list = h.wait_for_list("both sessions", TIMEOUT, |list| {
        list.rows.len() == 2
            && list.row("main").is_some_and(|r| r.marked)
            && list.row("other").is_some()
            && list.rows.first().is_some_and(|r| r.selected)
            && list.band_row == list.first_row + 4
            && list.band.trim_end().ends_with("kill ctrl+x")
    });
    // A search field, `esc`, one row per session and the band.
    assert_eq!(list.header, "Search sessions");
    let (main, other) = (list.row("main").unwrap(), list.row("other").unwrap());
    assert_eq!(
        (main.label.as_str(), main.detail.as_str()),
        ("main", "1 space · 1 terminal")
    );
    assert_eq!(other.detail, "1 space · 1 terminal");
    // The attached session has the mark; the first row is the selected one.
    assert!(main.marked && !other.marked, "{list:?}");
    assert_eq!(list.selected(), list.rows.first());
    assert_eq!(h.cell(main.row, main.col - 2).fg, support::ACCENT);
    assert!(
        list.band
            .trim_end()
            .ends_with("new ctrl+o   rename ctrl+r   kill ctrl+x"),
        "{:?}",
        list.band
    );
    // A filled block with no border, and the screen behind it darkened.
    let screen = h.screen_text();
    assert!(!screen.contains('╭') && !screen.contains('╰'), "{screen}");
    assert_eq!(h.cell(main.row, list.col).ch, '┃');
    wait_until("the backdrop on the sidebar", TIMEOUT, || {
        h.cell(1, 2).bg != plain
    });
    h.capture("picker");
    h.send_keys("\x1b");
    h.wait_for_no_list(TIMEOUT);
    wait_until("the sidebar as it was", TIMEOUT, || {
        h.cell(1, 2).bg == plain
    });
}

#[test]
fn on_the_references_terminal_the_picker_has_its_cells_and_its_shades() {
    let mut h = Harness::builder((120, 40))
        .config_unset("sidebar")
        .colors(MOCHA.0, MOCHA.1)
        .deck();
    h.wait_for_shell(TIMEOUT);
    new_detached(&h, "other");
    open_picker(&mut h);
    // The final geometry: a frame read while it is redrawn can have the rows and not the
    // band where they put it.
    let list = h.wait_for_list("both sessions", TIMEOUT, |list| {
        list.rows.len() == 2 && list.band_row == 17 && list.band.starts_with("switch enter")
    });
    // `mock.py`'s `PANEL`, `ELEMENT`, `SELECT` and `MUTED`, and the darkened background.
    let (panel, element) = (rgb(0x25, 0x25, 0x36), rgb(0x2d, 0x2e, 0x3f));
    let (selected, muted) = (rgb(0x36, 0x37, 0x49), rgb(0x93, 0x99, 0xb2));
    let (backdrop, text) = (rgb(0x0c, 0x0c, 0x13), Color::Named(NamedColor::Foreground));
    // 88 columns from column 16, from row 10 (a quarter of 40) to row 18.
    assert_eq!((list.col, list.text_col), (16, 20));
    assert_eq!(
        (list.header_row, list.first_row, list.band_row),
        (11, 13, 17)
    );
    // The terminal's block behind it is its `panel` shade, darkened, to the window's right
    // edge, and so is the sidebar behind the dialog's left part; the gap beside the sidebar
    // is the darkened background.
    let dim_panel = rgb(0x0f, 0x0f, 0x16);
    wait_until("the darkened block, sidebar and gap", TIMEOUT, || {
        [(9, 60), (19, 60), (13, 104), (19, 103), (19, 16), (9, 119)]
            .iter()
            .all(|&(row, col)| h.cell(row, col).bg == dim_panel)
            && h.cell(9, 29).bg == backdrop
            && h.cell(9, 30).bg == backdrop
    });
    for row in [10, 11, 12, 14, 15] {
        for col in [16, 60, 103] {
            assert_eq!(h.cell(row, col).bg, panel, "{row},{col}");
        }
    }
    // The header: the placeholder in muted with the cursor on its first cell, and `esc`.
    assert_eq!(h.text_at(11, 20, 16), "Search sessions ");
    assert!(h.cell(11, 20).inverse() && !h.cell(11, 21).inverse());
    assert_eq!(h.cell(11, 21).fg, muted);
    assert_eq!(h.text_at(11, 96, 8), " esc    ");
    assert_eq!(h.cell(11, 97).fg, muted);
    // The selected row: the lighter row across the dialog, the bar in accent, the mark of
    // the attached session, the name in the text colour and the detail in muted.
    assert_eq!(h.text_at(13, 16, 9), "┃ ● main ");
    assert_eq!(h.text_at(13, 79, 25), " 1 space · 1 terminal    ");
    for col in [16, 18, 20, 60, 99, 103] {
        assert_eq!(h.cell(13, col).bg, selected, "column {col}");
    }
    assert_eq!(h.cell(13, 16).fg, ACCENT);
    assert_eq!(h.cell(13, 18).fg, ACCENT);
    assert_eq!(h.cell(13, 20).fg, text);
    assert_eq!(h.cell(13, 99).fg, muted);
    assert_eq!(h.text_at(14, 16, 10), "    other ");
    // The band: three rows on the element shade, each action in the text colour and its
    // key in muted.
    for row in [16, 17, 18] {
        for col in [16, 60, 103] {
            assert_eq!(h.cell(row, col).bg, element, "{row},{col}");
        }
    }
    assert_eq!(h.text_at(17, 20, 13), "switch enter ");
    assert_eq!(
        h.text_at(17, 59, 41),
        " new ctrl+o   rename ctrl+r   kill ctrl+x"
    );
    assert_eq!((h.cell(17, 20).fg, h.cell(17, 27).fg), (text, muted));
    assert_eq!((h.cell(17, 89).fg, h.cell(17, 94).fg), (text, muted));
    h.capture("picker-mocha");
}

#[test]
fn the_bordered_look_draws_the_picker_with_a_border_and_the_reversed_band() {
    let mut h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .silent_colors()
        .deck();
    h.wait_for_shell(TIMEOUT);
    new_detached(&h, "other");
    let plain = h.cell(1, 2).bg;
    open_picker(&mut h);
    let list = wait_for_both(&h);
    // The same rows inside a border; the selected row is reversed and has no bar.
    let (main, other) = (
        list.row("main").unwrap(),
        list.row("other").unwrap().clone(),
    );
    assert!(main.selected, "{list:?}");
    assert!(main.marked && h.cell(main.row, main.col).inverse());
    assert_eq!(h.cell(list.header_row - 1, list.col).ch, '╭');
    assert_eq!(h.cell(main.row, list.col).ch, '│');
    assert!(!h.cell(main.row, list.col).inverse());
    assert!(!h.cell(other.row, other.col).inverse());
    // The band's rule is joined to the sides, and nothing behind is darkened.
    assert_eq!(h.cell(list.band_row - 1, list.col).ch, '├');
    assert_eq!(h.cell(list.band_row + 1, list.col).ch, '╰');
    assert_eq!(h.cell(1, 2).bg, plain);
    h.capture("picker-bordered");
    // The same cells take the mouse: a click on a session switches to it.
    h.click(other.row, other.col);
    wait_for_session(&h, "other");
    h.wait_for_no_list(TIMEOUT);
}

#[test]
fn filtering_and_enter_switch_the_session_without_leaving_the_screen() {
    let mut h = attached();
    new_detached(&h, "other");
    open_picker(&mut h);
    h.wait_for_list_row("other", TIMEOUT);
    filter(&mut h, "oth", "other");
    h.capture("picker-filtered");
    h.send_keys(ENTER);
    wait_for_session(&h, "other");
    h.wait_for_shell(TIMEOUT);
    h.wait_for_no_list(TIMEOUT);
    let raw = h.raw_output();
    let leave = b"\x1b[?1049l";
    assert!(
        !raw.windows(leave.len()).any(|w| w == leave),
        "the main screen was restored while switching"
    );
    h.capture("switched");
}

#[test]
fn hovering_selects_a_session_and_a_click_switches_to_it() {
    let mut h = attached();
    new_detached(&h, "other");
    open_picker(&mut h);
    let other = wait_for_both(&h).row("other").unwrap().clone();
    assert!(!other.selected);
    // The pointer on the row, at its detail: the row is the selected one.
    h.hover(other.row, other.col + 40);
    h.wait_for_selected_row("other", TIMEOUT);
    h.click(other.row, other.col + 40);
    wait_for_session(&h, "other");
    h.wait_for_shell(TIMEOUT);
    h.wait_for_no_list(TIMEOUT);
    // A click on `esc` and a press outside close the picker and switch nothing.
    open_picker(&mut h);
    let list = wait_for_both(&h);
    let esc = list.text_col + 80 - 2;
    h.click(list.header_row, esc);
    h.wait_for_no_list(TIMEOUT);
    open_picker(&mut h);
    h.wait_for_list_row("main", TIMEOUT);
    h.click(0, 99);
    h.wait_for_no_list(TIMEOUT);
    wait_for_session(&h, "other");
    // The press outside reached no program: typing still works.
    h.send_keys("echo STILL\r");
    h.wait_for_panel_row("STILL", TIMEOUT);
}

#[test]
fn ctrl_o_creates_a_session_from_the_filter_and_switches_to_it() {
    let mut h = attached();
    open_picker(&mut h);
    h.send_keys("third");
    h.send_keys(CTRL_O);
    wait_for_session(&h, "third");
    h.wait_for_shell(TIMEOUT);
    let text = ls(&h);
    assert!(text.contains("third") && text.contains("main"), "{text}");

    // With an empty filter it asks for a name.
    open_picker(&mut h);
    h.send_keys(CTRL_O);
    h.wait_for_dialog("New session", TIMEOUT);
    h.capture("new-session-prompt");
    h.send_keys("fourth");
    h.send_keys(ENTER);
    wait_for_session(&h, "fourth");
}

#[test]
fn ctrl_r_renames_the_selected_session_and_a_duplicate_shows_the_error() {
    let mut h = attached();
    new_detached(&h, "other");
    open_picker(&mut h);
    h.wait_for_list_row("other", TIMEOUT);
    filter(&mut h, "oth", "other");
    h.send_keys(CTRL_R);
    // The one-line input opens over the picker.
    h.wait_for_dialog("Rename session", TIMEOUT);
    h.wait_for_field("other", TIMEOUT);
    h.send_keys(CTRL_U);
    h.send_keys("main");
    h.send_keys(ENTER);
    h.wait_for_text("a session named \"main\" already exists", TIMEOUT);
    h.wait_for_text("Rename session", TIMEOUT);
    h.capture("rename-error");
    h.send_keys(CTRL_U);
    h.send_keys("second");
    h.send_keys(ENTER);
    wait_until("the new name in the list", TIMEOUT, || {
        let t = ls(&h);
        t.contains("second") && !t.contains("other")
    });
    // The picker is back, with its filter: emptied, it lists the session by its new name.
    h.send_keys(CTRL_U);
    let list = h.wait_for_list("the renamed session", TIMEOUT, |list| {
        list.row("second").is_some() && list.row("main").is_some()
    });
    assert_eq!(list.header, "Search sessions");
    assert!(list.row("other").is_none(), "{list:?}");
}

#[test]
fn ctrl_x_kills_the_current_session_and_the_client_moves_to_the_previous_one() {
    let mut h = attached();
    new_detached(&h, "other");
    open_picker(&mut h);
    filter(&mut h, "oth", "other");
    h.send_keys(ENTER);
    wait_for_session(&h, "other");
    h.wait_for_shell(TIMEOUT);

    open_picker(&mut h);
    h.wait_for_selected_row("other", TIMEOUT);
    h.send_keys(CTRL_X);
    h.wait_for_text("Kill session \"other\" and its 1 terminal?", TIMEOUT);
    h.capture("kill-confirm");
    h.send_keys("y");
    wait_for_session(&h, "main");
    h.wait_for_shell(TIMEOUT);
    assert!(!ls(&h).contains("other"));

    // The last session ends the client.
    open_picker(&mut h);
    h.send_keys(CTRL_X);
    h.wait_for_dialog("Kill session", TIMEOUT);
    h.send_keys("y");
    h.wait_for_text("[session main ended]", TIMEOUT);
    assert!(h.wait_for_exit(TIMEOUT).success());
}

#[test]
fn killing_another_session_from_the_picker_keeps_the_picker_open() {
    let mut h = attached();
    new_detached(&h, "other");
    open_picker(&mut h);
    let list = filter(&mut h, "oth", "other");
    // A click on the band's `kill ctrl+x` does what the key does.
    let kill = list.action("kill").expect("the kill action");
    h.click(list.band_row, kill);
    h.wait_for_dialog("Kill session", TIMEOUT);
    h.wait_for_text("Kill session \"other\"", TIMEOUT);
    h.send_keys("y");
    wait_until("other to be gone", TIMEOUT, || !ls(&h).contains("other"));
    // The picker is still open, and its filter lets no session through.
    h.wait_for_list("no session", TIMEOUT, |list| {
        list.notes == ["No sessions"] && list.rows.is_empty() && list.header == "oth"
    });
}

#[test]
fn the_rename_binding_renames_the_current_session() {
    // `rename_session` has no default key; `$`, its old one, comes back from the config.
    let mut h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .config("keys.rename_session", "\"$\"")
        .deck();
    h.wait_for_shell(TIMEOUT);
    prefixed(&mut h, "$");
    h.wait_for_text("Rename session", TIMEOUT);
    h.wait_for_field("main", TIMEOUT);
    h.send_keys(CTRL_U);
    h.send_keys("primary");
    h.send_keys(ENTER);
    wait_for_session(&h, "primary");
    h.wait_for_text(" primary ", TIMEOUT);
    assert!(ls(&h).starts_with("primary"));
    h.capture("renamed");
}

#[test]
fn attach_needs_the_session_unless_asked_to_create_it() {
    let h = attached();
    let mut missing = deck_in_pty(&h, &["attach", "nope"]);
    missing.wait_for_text("no session named nope", TIMEOUT);
    assert!(!missing.wait_for_exit(TIMEOUT).success());
    assert!(!ls(&h).contains("nope"));

    let created = deck_in_pty(&h, &["attach", "-c", "nope"]);
    wait_for_session(&created, "nope");
    assert!(ls(&h).contains("nope"));
}

#[test]
fn kill_session_and_rename_session_work_from_a_second_shell() {
    let h = attached();
    new_detached(&h, "other");
    let out = h.run_deck(&["rename-session", "main", "primary"]);
    assert!(out.status.success(), "{}", stderr(&out));
    wait_for_session(&h, "primary");
    let out = h.run_deck(&["rename-session", "primary", "other"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("already exists"), "{}", stderr(&out));
    let out = h.run_deck(&["kill-session", "other"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let text = ls(&h);
    assert!(
        text.starts_with("primary") && !text.contains("other"),
        "{text}"
    );
    let out = h.run_deck(&["kill-session", "other"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("no session named \"other\""),
        "{}",
        stderr(&out)
    );
}

#[test]
fn killing_the_attached_session_from_a_shell_moves_the_client_on() {
    let h = attached();
    new_detached(&h, "other");
    let out = h.run_deck(&["kill-session", "main"]);
    assert!(out.status.success(), "{}", stderr(&out));
    wait_for_session(&h, "other");
    h.wait_for_shell(TIMEOUT);
    h.capture("moved-on");
}

#[test]
fn without_a_daemon_kill_session_and_rename_session_say_so() {
    let home = support::Home::new();
    for args in [
        &["kill-session", "x"][..],
        &["rename-session", "x", "y"][..],
    ] {
        let out = home.run_deck(args);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(stderr(&out), "no deck daemon running\n");
    }
    assert!(!home.daemon_running());
}

#[test]
fn new_inside_deck_refuses_unless_detached() {
    let h = attached();
    let inside = |args: &[&str]| {
        h.home()
            .deck_command(args)
            .env("DECK", "1")
            .output()
            .expect("run deck")
    };
    let out = inside(&["new", "x"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        stderr(&out).contains("already inside deck"),
        "{}",
        stderr(&out)
    );
    assert!(!ls(&h).contains('x'));
    let out = inside(&["new", "-d", "x"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "x\n");
    assert!(ls(&h).contains("x  "));
}

#[test]
fn new_never_attaches_to_an_existing_session_and_reports_a_bad_directory() {
    let h = attached();
    let mut dup = deck_in_pty(&h, &["new", "main"]);
    dup.wait_for_text("a session named \"main\" already exists", TIMEOUT);
    assert!(!dup.wait_for_exit(TIMEOUT).success());
    assert!(!dup.shell_ready(), "{}", dup.screen_text());

    let mut bad = deck_in_pty(&h, &["new", "-c", "/nope", "x"]);
    bad.wait_for_text("/nope", TIMEOUT);
    assert!(!bad.wait_for_exit(TIMEOUT).success());
    assert!(!ls(&h).contains("x  "));

    // A fresh name creates the session and attaches to it.
    let fresh = deck_in_pty(&h, &["new", "fresh"]);
    wait_for_session(&fresh, "fresh");
    fresh.wait_for_shell(TIMEOUT);
}

#[test]
fn switching_to_a_session_killed_meanwhile_stays_in_the_current_one_with_the_error() {
    let mut h = attached();
    new_detached(&h, "other");
    open_picker(&mut h);
    filter(&mut h, "oth", "other");
    // The picker's list is stale from here on.
    let out = h.run_deck(&["kill-session", "other"]);
    assert!(out.status.success(), "{}", stderr(&out));
    h.send_keys(ENTER);
    h.wait_for_text("no session named", TIMEOUT);
    wait_for_session(&h, "main");
    h.wait_for_shell(TIMEOUT);
    h.capture("refused-switch");
    // The client is alive and typing works.
    h.send_keys("echo STILL\r");
    h.wait_for_panel_row("STILL", TIMEOUT);
}
