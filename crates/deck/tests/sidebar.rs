//! The sidebar, panels and projects, end to end: the real `deck` in a PTY, through the harness.

mod support;

use std::path::PathBuf;
use std::time::Duration;

use support::{Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
const CTRL_U: &str = "\x15";
const ENTER: &str = "\r";
const ESC: &str = "\x1b";
const TAB: &str = "\t";

/// `deck` with the sidebar of the product's defaults, once its first prompt is up.
fn attached() -> Harness {
    attached_with(SIZE, &[])
}

fn attached_with(size: (u16, u16), config: &[(&str, &str)]) -> Harness {
    let mut builder = Harness::builder(size).config_unset("sidebar");
    for (key, value) in config {
        builder = builder.config(key, value);
    }
    let h = builder.deck();
    h.wait_for_shell(TIMEOUT);
    h
}

/// `deck` whose first panel is named `1` by hand, so panels can be told apart by number.
fn numbered() -> Harness {
    let mut h = attached();
    h.wait_for_active_row("  ❯  sh", TIMEOUT);
    prefixed(&mut h, "r");
    h.wait_for_text("Rename panel", TIMEOUT);
    h.wait_for_field("sh", TIMEOUT);
    h.send_keys(CTRL_U);
    h.send_keys("1");
    h.send_keys(ENTER);
    wait_for_active_row(&h, "  ❯  1");
    h
}

/// The prefix, then `key`.
fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

fn rows(h: &Harness) -> Vec<String> {
    h.rows()
}

/// A new panel, which is named after its shell at once, then named `name` by hand so the
/// tests can tell the panels apart.
fn new_panel(h: &mut Harness, name: &str) {
    prefixed(h, "c");
    wait_for_active_row(h, "  ❯  sh");
    prefixed(h, "r");
    h.wait_for_text("Rename panel", TIMEOUT);
    h.wait_for_field("sh", TIMEOUT);
    h.send_keys(CTRL_U);
    h.send_keys(name);
    h.send_keys(ENTER);
    wait_for_active_row(h, &format!("  ❯  {name}"));
}

/// Waits until some screen row starts with `prefix`.
/// The rows that have the selection band.
fn active_rows(h: &Harness) -> Vec<String> {
    h.active_rows()
}

/// The sidebar's 28 columns of a screen row, without the blanks at their end.
fn side_of(row: &str) -> String {
    let cells: String = row.chars().take(28).collect();
    cells.trim_end().to_string()
}

/// Waits until the active panel's row starts with `prefix`.
fn wait_for_active_row(h: &Harness, prefix: &str) {
    h.wait_for_active_row(prefix, TIMEOUT);
}

fn wait_for_row(h: &Harness, prefix: &str) {
    wait_until(&format!("a row starting {prefix:?}"), TIMEOUT, || {
        rows(h).iter().any(|r| r.starts_with(prefix))
    });
}

fn wait_gone(h: &Harness, text: &str) {
    wait_until(&format!("{text:?} to go"), TIMEOUT, || {
        !h.screen_text().contains(text)
    });
}

fn second_client(first: &Harness, size: (u16, u16)) -> Harness {
    let path = first.home().path().to_string_lossy().into_owned();
    Harness::builder(size).env("DECK_HOME", &path).deck()
}

/// What the shell in the panel area reports for `stty size`, once it answers.
fn stty(h: &mut Harness) -> String {
    h.send_keys("clear; echo S$(stty size)E\r");
    let deadline = std::time::Instant::now() + TIMEOUT;
    loop {
        let text = h.screen_text();
        if let Some(a) = text.find("S2").or_else(|| text.find("S1"))
            && let Some(b) = text[a..].find('E')
        {
            return text[a + 1..a + b].to_string();
        }
        assert!(std::time::Instant::now() < deadline, "no size:\n{text}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn hint_prefix() -> &'static str {
    if cfg!(target_os = "macos") {
        "⌥Space"
    } else {
        "M-Space"
    }
}

#[test]
fn the_sidebar_shows_the_session_project_and_first_panel() {
    let mut h = attached();
    h.wait_for_active_row("  ❯  sh", TIMEOUT);
    let path = h.capture("sidebar");
    assert!(path.is_file());
    let rows = rows(&h);
    // A blank padding row, the header on row 1, a blank row, then the space and its panel.
    let side = |y: usize| rows[y].chars().take(28).collect::<String>();
    assert_eq!(side(0).trim(), "", "{}", rows[0]);
    assert!(rows[1].starts_with("  «  main "), "{}", rows[1]);
    assert_eq!(side(2).trim(), "", "{}", rows[2]);
    assert!(
        rows[3].starts_with("  dk") && side(3).trim_end().ends_with('▾'),
        "{}",
        rows[3]
    );
    assert_eq!(h.cell(3, 25).ch, '▾', "the caret's slot, before the margin");
    // The active panel's row: the accent bar in its first cell, then the row as it was.
    assert!(rows[4].starts_with("  ❯  sh"), "{}", rows[4]);
    assert_eq!(h.cell(4, 0).ch, '┃');
    assert!(h.is_active_row(4));
    // The separator column is blank and has the sidebar's shade on every row.
    let shade = h.cell(0, 10).bg;
    // The padding column right of the separator has the terminal's background.
    wait_until("the padding beside the sidebar", TIMEOUT, || {
        shade != h.cell(0, 29).bg
    });
    for y in 0..24 {
        assert_eq!(h.cell(y, 28).ch, ' ', "row {y}");
        // The shade of its row: the sidebar's, and on the active row the selected one.
        assert_eq!(h.cell(y, 28).bg, h.cell(y, 10).bg, "row {y}");
        assert_eq!(h.cell(y, 10).bg == shade, y != 4, "row {y}");
        assert_eq!(h.separator_column(y), Some(28), "row {y}");
    }
    // The terminal starts after the separator and the two gap columns: no border, no title.
    assert!(
        rows[0]
            .chars()
            .skip(31)
            .collect::<String>()
            .starts_with('$'),
        "{}",
        rows[0]
    );
    // No status row: the row before last is the sidebar's bottom bar, the last one its
    // padding row; both are the terminal's own.
    assert!(rows[22].starts_with("  +  New"), "{}", rows[22]);
    assert_eq!(side(21).trim(), "", "{}", rows[21]);
    assert_eq!(side(23).trim(), "", "{}", rows[23]);
    // The panel area is the window less the sidebar and its separator, 71 columns; the
    // terminal is that less a padding column on either side.
    assert_eq!(stty(&mut h), "24 69");
}

#[test]
fn a_new_panel_is_added_focused_and_switching_shows_the_right_shell() {
    let mut h = numbered();
    h.send_keys("echo ONE\r");
    h.wait_for_panel_row("ONE", TIMEOUT);
    new_panel(&mut h, "2");
    wait_for_active_row(&h, "  ❯  2");
    wait_until("ONE to go", TIMEOUT, || !h.panel_row_starts("ONE"));
    h.send_keys("echo TWO\r");
    h.wait_for_panel_row("TWO", TIMEOUT);
    // `p` goes back, `n` forward, `1` and `2` by number.
    prefixed(&mut h, "p");
    h.wait_for_panel_row("ONE", TIMEOUT);
    wait_for_active_row(&h, "  ❯  1");
    assert!(!h.panel_row_starts("TWO"));
    prefixed(&mut h, "n");
    h.wait_for_panel_row("TWO", TIMEOUT);
    prefixed(&mut h, "1");
    h.wait_for_panel_row("ONE", TIMEOUT);
    wait_for_active_row(&h, "  ❯  1");
    prefixed(&mut h, "2");
    h.wait_for_panel_row("TWO", TIMEOUT);
    h.capture("two-panels");
}

#[test]
fn renaming_a_panel_and_an_empty_name_shows_the_error_and_reopens_the_prompt() {
    let mut h = attached();
    prefixed(&mut h, "r");
    h.wait_for_text("Rename panel", TIMEOUT);
    h.wait_for_field("sh", TIMEOUT);
    h.capture("rename-dialog");
    // A dialog, not the floating bar: the last row has no prompt.
    let screen = h.screen_text();
    assert!(
        !screen.lines().last().unwrap_or("").contains("Rename"),
        "{screen}"
    );
    h.send_keys(CTRL_U);
    h.send_keys(ENTER);
    h.wait_for_text("name must not be empty", TIMEOUT);
    h.wait_for_text("Rename panel", TIMEOUT);
    h.capture("rename-error");
    h.send_keys("work");
    h.send_keys(ENTER);
    wait_for_active_row(&h, "  ❯  work");
    assert!(!h.screen_text().contains("Rename panel"));
}

/// `deck` with the sidebar, started in `work/space/proj` of a tree under its temp home:
/// `work/space/{proj,other}` and `work/zeta/inner`. The directory picker lists only it.
fn in_tree(builder: support::Builder) -> Harness {
    let h = builder
        .config_unset("sidebar")
        .start_in("work/space/proj")
        .deck();
    let root = h.home().path().join("work");
    for dir in ["space/other", "zeta/inner"] {
        assert!(std::fs::create_dir_all(root.join(dir)).is_ok(), "{dir}");
    }
    h.wait_for_shell(TIMEOUT);
    h
}

/// The canonical path of `rel` under the harness's home, as `pwd -P` prints it.
fn tree_path(h: &Harness, rel: &str) -> PathBuf {
    let path = h.home().path().join(rel);
    std::fs::canonicalize(&path).unwrap_or(path)
}

/// Waits until the picker's path row ends in `path` (the current folder and the highlighted
/// one) with `counter` after the blanks: the current folder's listing has come, so a key
/// that moves over it acts.
fn wait_path(h: &Harness, path: &str, counter: &str) {
    wait_until(&format!("the path row {path:?} {counter}"), TIMEOUT, || {
        h.screen_text().lines().any(|row| {
            row.split_once(path).is_some_and(|(_, rest)| {
                rest.starts_with("  ") && rest.trim_start().starts_with(counter)
            })
        })
    });
}

/// Opens the picker and waits until it shows the start directory highlighted in its
/// parent, `work/space` listed.
fn open_picker(h: &mut Harness) {
    prefixed(h, "o");
    h.wait_for_dialog("New space", TIMEOUT);
    wait_path(h, "/work/space/proj", "2/2");
}

/// Waits for the new space's shell and checks the directory it runs in.
fn wait_pwd(h: &mut Harness, mark: &str, dir: &std::path::Path) {
    wait_until("the new shell", TIMEOUT, || h.shell_ready());
    h.send_keys(&format!("echo {mark}:$(pwd -P):E\r"));
    h.wait_for_text(&format!("{mark}:{}:E", dir.display()), TIMEOUT);
}

#[test]
fn a_new_space_is_made_in_the_folder_the_picker_highlights() {
    let mut h = in_tree(Harness::builder(SIZE));
    // The session's first space is `proj`, the start directory's.
    wait_for_row(&h, "  proj ");
    // Enter at once: the start directory, named after its folder, which is taken: ` 2`.
    open_picker(&mut h);
    // The inside column: `proj` has no folders.
    h.wait_for_text("no folders", TIMEOUT);
    h.capture("picker");
    h.send_keys(ENTER);
    h.wait_for_no_dialog("New space", TIMEOUT);
    wait_for_row(&h, "  proj 2 ");
    let proj = tree_path(&h, "work/space/proj");
    wait_pwd(&mut h, "P", &proj);

    // The same folder again: ` 3`.
    open_picker(&mut h);
    h.send_keys(ENTER);
    wait_for_row(&h, "  proj 3 ");
    wait_pwd(&mut h, "Q", &proj);

    // Up, down to another folder, into it, and Enter there.
    open_picker(&mut h);
    h.send_keys("\x1b[D");
    wait_path(&h, "/work/space", "1/2");
    h.capture("picker-up");
    h.send_keys("\x1b[B");
    wait_path(&h, "/work/zeta", "2/2");
    h.send_keys("\x1b[C");
    wait_path(&h, "/work/zeta/inner", "1/1");
    h.send_keys(ENTER);
    h.wait_for_no_dialog("New space", TIMEOUT);
    wait_for_row(&h, "  inner ");
    h.capture("projects");
    let inner = tree_path(&h, "work/zeta/inner");
    wait_pwd(&mut h, "I", &inner);
}

#[test]
fn the_picker_in_the_bordered_look_and_esc_closes_it() {
    let mut h = in_tree(Harness::builder(SIZE).silent_colors());
    open_picker(&mut h);
    h.capture("picker-bordered");
    h.send_keys(ESC);
    h.wait_for_no_dialog("New space", TIMEOUT);
    assert!(!h.screen_text().contains("work/space/proj"));
}

/// Waits until a row of the screen holds all of `parts`.
fn wait_row_with(h: &Harness, parts: &[&str]) {
    wait_until(&format!("a row with {parts:?}"), TIMEOUT, || {
        h.screen_text()
            .lines()
            .any(|row| parts.iter().all(|p| row.contains(p)))
    });
}

#[test]
fn a_filter_narrows_the_folders_and_the_space_is_made_in_the_match() {
    let mut h = in_tree(Harness::builder(SIZE));
    wait_for_row(&h, "  proj ");
    open_picker(&mut h);
    h.send_keys("/");
    h.send_keys("OTH");
    // The cursor's cell is a blank after the text.
    wait_row_with(&h, &["/work/space/other", "filter: OTH   1/1"]);
    h.capture("picker-filter");
    // Enter keeps the filter; a second one creates the space.
    h.send_keys(ENTER);
    wait_row_with(&h, &["/work/space/other", "filter: OTH  1/1"]);
    h.send_keys(ENTER);
    h.wait_for_no_dialog("New space", TIMEOUT);
    wait_for_row(&h, "  other ");
    let other = tree_path(&h, "work/space/other");
    wait_pwd(&mut h, "F", &other);
}

#[test]
fn a_typed_path_is_completed_with_tab_and_the_space_is_made_there() {
    let mut h = in_tree(Harness::builder(SIZE));
    wait_for_row(&h, "  proj ");
    open_picker(&mut h);
    h.send_keys(TAB);
    h.wait_for_text("complete tab", TIMEOUT);
    // A path that is not a directory is refused in the dialog.
    // The harness's home is not `HOME`: absolute paths.
    let work = h.home().path().join("work").display().to_string();
    h.send_keys(CTRL_U);
    h.send_keys(&format!("{work}/nope"));
    h.send_keys(ENTER);
    wait_row_with(&h, &["/work/nope", "not a directory"]);
    h.capture("picker-typed-refused");
    h.send_keys(CTRL_U);
    h.send_keys(&format!("{work}/ze"));
    // `work` is listed: its folders that match, `zeta` alone, and no `space`.
    wait_until("the typed folder's listing", TIMEOUT, || {
        let text = h.screen_text();
        text.contains("/work/ze")
            && text.contains("zeta")
            && !text.lines().any(|l| {
                l.contains("space") && !l.contains("create space") && !l.contains("New space")
            })
    });
    h.capture("picker-typed");
    h.send_keys(TAB);
    wait_row_with(&h, &["/work/zeta/"]);
    h.wait_for_text("inner", TIMEOUT);
    h.send_keys(ENTER);
    h.wait_for_no_dialog("New space", TIMEOUT);
    wait_for_row(&h, "  zeta ");
    let zeta = tree_path(&h, "work/zeta");
    wait_pwd(&mut h, "T", &zeta);
}

#[test]
fn the_recent_directories_come_back_after_a_restart() {
    let mut h = in_tree(Harness::builder(SIZE));
    wait_for_row(&h, "  proj ");
    // `other` from the list, then `inner` typed.
    open_picker(&mut h);
    h.send_keys("\x1b[A");
    wait_path(&h, "/work/space/other", "1/2");
    h.send_keys(ENTER);
    wait_for_row(&h, "  other ");
    open_picker(&mut h);
    h.send_keys(TAB);
    h.wait_for_text("complete tab", TIMEOUT);
    h.send_keys(CTRL_U);
    let inner = h.home().path().join("work/zeta/inner");
    h.send_keys(&inner.display().to_string());
    h.send_keys(ENTER);
    h.wait_for_no_dialog("New space", TIMEOUT);
    wait_for_row(&h, "  inner ");

    let stop = h.run_deck(&["kill-server"]);
    assert!(stop.status.success());
    h.wait_for_exit(TIMEOUT);
    let path = h.home().path().to_string_lossy().into_owned();
    let mut again = Harness::builder(SIZE)
        .config_unset("sidebar")
        .env("DECK_HOME", &path)
        .spawn(&[env!("CARGO_BIN_EXE_deck")]);
    wait_for_row(&again, "  inner ");
    prefixed(&mut again, "o");
    again.wait_for_dialog("New space", TIMEOUT);
    again.send_keys("\x12");
    // Most recent first, with the counter; the session's first space, `proj`, is the oldest.
    wait_until("the recent directories", TIMEOUT, || {
        let text = again.screen_text();
        let rows: Vec<&str> = text.lines().collect();
        rows.iter()
            .any(|r| r.contains("Recent") && r.contains("1/3"))
            && rows.windows(3).any(|w| {
                w[0].contains("/work/zeta/inner")
                    && w[1].contains("/work/space/other")
                    && w[2].contains("/work/space/proj")
            })
    });
    again.capture("picker-recent");
    again.send_keys(ENTER);
    again.wait_for_no_dialog("New space", TIMEOUT);
    wait_for_row(&again, "  inner 2 ");
    let inner = tree_path(&h, "work/zeta/inner");
    wait_pwd(&mut again, "R", &inner);
}

#[test]
fn closing_a_panel_asks_first_and_focus_moves_on() {
    let mut h = numbered();
    new_panel(&mut h, "2");
    prefixed(&mut h, "X");
    h.wait_for_text("Close panel \"2\" and its terminal?", TIMEOUT);
    h.capture("confirm-close");
    h.send_keys("n");
    wait_gone(&h, "Close panel");
    assert!(active_rows(&h).iter().any(|r| r.starts_with("  ❯  2")));
    prefixed(&mut h, "X");
    h.wait_for_dialog("Close panel", TIMEOUT);
    h.send_keys("y");
    wait_for_active_row(&h, "  ❯  1");
    wait_gone(&h, "  ❯  2");
}

#[test]
fn closing_the_last_panel_shows_the_empty_state_and_a_new_panel_recovers() {
    let mut h = attached();
    prefixed(&mut h, "X");
    h.wait_for_dialog("Close panel", TIMEOUT);
    h.send_keys("y");
    h.wait_for_text("No panels in dk", TIMEOUT);
    h.wait_for_text(&format!("{} c to create one", hint_prefix()), TIMEOUT);
    wait_until("the shell to go", TIMEOUT, || !h.shell_ready());
    h.capture("empty-project");
    assert!(!h.screen_text().contains('╭'));
    // Typing goes nowhere.
    h.send_keys("echo lost\r");
    prefixed(&mut h, "c");
    wait_for_active_row(&h, "  ❯  sh");
    h.wait_for_shell(TIMEOUT);
    assert!(!h.screen_text().contains("lost"), "{}", h.screen_text());
}

#[test]
fn sidebar_focus_opens_a_panel_and_folds_a_project() {
    let mut h = numbered();
    new_panel(&mut h, "2");
    h.send_keys("echo TWO\r");
    h.wait_for_panel_row("TWO", TIMEOUT);
    prefixed(&mut h, "1");
    wait_for_active_row(&h, "  ❯  1");
    prefixed(&mut h, TAB);
    h.wait_for_text("SIDEBAR", TIMEOUT);
    h.send_keys("j");
    h.wait_for_text("↑↓ move", TIMEOUT);
    h.capture("sidebar-focus-selected");
    h.send_keys(ENTER);
    wait_for_active_row(&h, "  ❯  2");
    h.wait_for_panel_row("TWO", TIMEOUT);
    wait_gone(&h, "SIDEBAR");
    // Collapse: the panels go. The project row keeps its panel count.
    prefixed(&mut h, TAB);
    h.wait_for_text("SIDEBAR", TIMEOUT);
    h.send_keys("h");
    wait_until("the collapsed project", TIMEOUT, || {
        rows(&h)
            .iter()
            .any(|r| r.starts_with("  dk") && side_of(r).ends_with("2 ▸"))
    });
    assert!(!active_rows(&h).iter().any(|r| r.starts_with("  ❯  2")));
    h.capture("sidebar-focus");
    h.send_keys(ESC);
    // Esc must be handled before the next prefix, or the two merge into one key.
    wait_gone(&h, "SIDEBAR");
    wait_until("the panel count", TIMEOUT, || {
        rows(&h)
            .iter()
            .any(|r| r.starts_with("  dk") && side_of(r).ends_with("2 ▸"))
    });
    prefixed(&mut h, TAB);
    h.wait_for_text("SIDEBAR", TIMEOUT);
    h.send_keys("l");
    // The panels are back; the band is on the selected project row, not on the active panel.
    wait_for_row(&h, "  ❯  2");
    // Esc hands the keyboard back to the shell.
    h.send_keys(ESC);
    wait_gone(&h, "SIDEBAR");
    h.send_keys("echo BACK\r");
    h.wait_for_panel_row("BACK", TIMEOUT);
}

#[test]
fn the_mouse_focuses_panels_and_folds_projects() {
    let mut h = numbered();
    new_panel(&mut h, "2");
    // Panel 1 is on row 5 (1-based), the project on row 4: the padding row, the header and
    // its blank row are above them.
    h.send_keys("\x1b[<0;6;5M\x1b[<0;6;5m");
    wait_for_active_row(&h, "  ❯  1");
    // A click on the padding row (1) or on the blank row under the header (3) does nothing.
    h.send_keys("\x1b[<0;6;1M\x1b[<0;6;1m\x1b[<0;6;3M\x1b[<0;6;3m");
    h.send_keys("\x1b[<0;6;4M\x1b[<0;6;4m");
    wait_until("the collapsed project", TIMEOUT, || {
        rows(&h)
            .iter()
            .any(|r| r.starts_with("  dk") && side_of(r).ends_with('▸'))
    });
    h.send_keys("\x1b[<0;6;4M\x1b[<0;6;4m");
    wait_until("the open project", TIMEOUT, || {
        rows(&h)
            .iter()
            .any(|r| r.starts_with("  dk") && side_of(r).ends_with('▾'))
    });
}

#[test]
fn toggling_the_sidebar_resizes_the_shell_by_its_width_and_separator() {
    let mut h = attached();
    assert_eq!(stty(&mut h), "24 69");
    prefixed(&mut h, "b");
    wait_gone(&h, "▾");
    wait_until("the wider shell", TIMEOUT, || stty(&mut h) == "24 98");
    prefixed(&mut h, "b");
    h.wait_for_text("▾", TIMEOUT);
    wait_until("the narrower shell", TIMEOUT, || stty(&mut h) == "24 69");
}

#[test]
fn the_sidebar_hides_in_a_narrow_window_and_comes_back() {
    // Under 41 columns there is no room for the 20-column sidebar and a 20-column panel area.
    let mut h = attached_with((49, 24), &[]);
    h.wait_for_text("▾", TIMEOUT);
    h.resize(40, 24);
    wait_gone(&h, "▾");
    h.resize(49, 24);
    h.wait_for_text("▾", TIMEOUT);

    // A wide sidebar shrinks with the window instead of hiding (see sidebar_mouse.rs).
    let mut h = attached_with((81, 24), &[("sidebar_width", "60")]);
    h.wait_for_text("▾", TIMEOUT);
    h.resize(80, 24);
    h.resize(40, 24);
    wait_gone(&h, "▾");
}

#[test]
fn the_command_palette_lists_the_actions_filters_and_runs_the_first_match() {
    let mut h = attached_with((120, 40), &[]);
    let p = hint_prefix();
    prefixed(&mut h, "?");
    let new_menu = format!("{p} s");
    let list = h.wait_for_list("the palette with Suggested and Session", TIMEOUT, |list| {
        list.header == "Search commands"
            && list.heading("Suggested").is_some()
            && list.heading("Session").is_some()
            && list.heading("Panels").is_some()
            && list.selected().is_some_and(|r| {
                r.label == "New session: terminal or agent" && r.detail == new_menu
            })
            && list
                .row("Switch, create or kill sessions")
                .is_some_and(|r| r.detail == format!("{p} S"))
            && list
                .row("Resume an agent session")
                .is_some_and(|r| r.detail == format!("{p} u"))
            && list
                .row("Detach from the session")
                .is_some_and(|r| r.detail == format!("{p} d"))
            && list.notes.iter().any(|n| n.starts_with("Focus panel N"))
    });
    h.capture("palette");
    let suggested = list.heading("Suggested").unwrap().0;
    let session = list.heading("Session").unwrap().0;
    assert!(suggested < session);

    // Typing filters: Suggested hides, each match under its group.
    h.send_keys("ren");
    let list = h.wait_for_list("the matches of ren", TIMEOUT, |list| {
        list.header.starts_with("ren")
            && list.labels() == ["Rename the session", "Rename the panel", "Rename the space"]
            && list.headings.len() == 3
            && list
                .selected()
                .is_some_and(|r| r.label == "Rename the session")
    });
    assert!(list.heading("Suggested").is_none());
    h.capture("palette-filtered");
    // Enter runs the first match: the rename dialog opens.
    h.send_keys("\r");
    h.wait_for_dialog("Rename session", TIMEOUT);
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);

    // Esc clears a filter, then closes.
    prefixed(&mut h, "?");
    h.wait_for_list_row("Detach from the session", TIMEOUT);
    h.send_keys("zzz");
    h.wait_for_list("No commands", TIMEOUT, |list| {
        list.rows.is_empty() && list.notes == ["No commands"]
    });
    h.send_keys(ESC);
    h.wait_for_list_row("Detach from the session", TIMEOUT);
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
}

#[test]
fn the_default_keys_open_what_their_letters_say() {
    let mut h = attached();
    // `s` a new session: the new-panel dialog.
    prefixed(&mut h, "s");
    h.wait_for_text("New panel in ", TIMEOUT);
    h.send_keys(ESC);
    wait_gone(&h, "New panel in ");
    // `r` rename the panel, `R` the space.
    prefixed(&mut h, "r");
    h.wait_for_dialog("Rename panel", TIMEOUT);
    h.send_keys(ESC);
    h.wait_for_no_dialog("Rename panel", TIMEOUT);
    prefixed(&mut h, "R");
    h.wait_for_dialog("Rename space", TIMEOUT);
    h.send_keys(ESC);
    h.wait_for_no_dialog("Rename space", TIMEOUT);
    // `v` view the history: scroll mode.
    prefixed(&mut h, "v");
    h.wait_for_text("  SCROLL  ", TIMEOUT);
    h.send_keys("q");
    wait_gone(&h, "  SCROLL  ");
    // `u` resume an agent session: the restore dialog.
    prefixed(&mut h, "u");
    h.wait_for_list("the restore dialog", TIMEOUT, |list| {
        list.band.starts_with("resume enter")
    });
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
    // `S` the session picker, `o` the directory picker.
    prefixed(&mut h, "S");
    h.wait_for_list("the session picker", TIMEOUT, |list| {
        list.band.starts_with("switch enter")
    });
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
    prefixed(&mut h, "o");
    h.wait_for_dialog("New space", TIMEOUT);
    h.send_keys(ESC);
    h.wait_for_no_dialog("New space", TIMEOUT);
}

#[test]
fn the_old_keys_have_no_binding() {
    let mut h = attached();
    for key in ["N", ",", ".", "P", "[", "$", "Q"] {
        prefixed(&mut h, key);
        h.wait_for_toast(&format!("no binding for {key}"), TIMEOUT);
    }
    // Nothing opened.
    assert!(h.list().is_none(), "{}", h.screen_text());
    assert!(h.dialog("Rename panel").is_none(), "{}", h.screen_text());
}

#[test]
fn a_config_brings_an_old_key_back() {
    let mut h = attached_with(SIZE, &[("keys.scroll", "\"[\"")]);
    // `v` lost scroll mode to `[`.
    prefixed(&mut h, "v");
    h.wait_for_toast("no binding for v", TIMEOUT);
    prefixed(&mut h, "[");
    h.wait_for_text("  SCROLL  ", TIMEOUT);
    h.send_keys("q");
    wait_gone(&h, "  SCROLL  ");
}

#[test]
fn an_override_shows_in_the_palette_and_an_unbound_action_runs_from_it() {
    let mut h = attached_with((120, 40), &[("keys", "{ new_panel = \"t\", detach = [] }")]);
    let p = hint_prefix();
    prefixed(&mut h, "?");
    h.wait_for_list("the override and the unbound action", TIMEOUT, |list| {
        list.rows
            .iter()
            .any(|r| r.label == "New panel" && r.detail == format!("{p} t"))
            && list
                .row("Detach from the session")
                .is_some_and(|r| r.detail.is_empty())
    });
    h.send_keys("detach");
    h.wait_for_selected_row("Detach from the session", TIMEOUT);
    h.send_keys("\r");
    assert!(h.wait_for_exit(TIMEOUT).success());
}

#[test]
fn the_bordered_look_draws_the_palette_in_the_same_cells() {
    let mut h = Harness::builder((120, 40))
        .config_unset("sidebar")
        .silent_colors()
        .deck();
    h.wait_for_shell(TIMEOUT);
    prefixed(&mut h, "?");
    let list = h.wait_for_list("the bordered palette", TIMEOUT, |list| {
        list.header == "Search commands"
            && list
                .selected()
                .is_some_and(|r| r.label == "New session: terminal or agent")
    });
    // The same rect as the filled look: 60 columns from column 30, too tall for a quarter of
    // the way down, so centred, the header on row 7.
    assert_eq!((list.col, list.header_row, list.first_row), (30, 7, 9));
    h.capture("palette-bordered");
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
}

#[test]
fn thirty_panels_scroll_the_sidebar_to_the_active_one() {
    let mut h = numbered();
    for n in 2..=30 {
        new_panel(&mut h, &n.to_string());
    }
    wait_for_active_row(&h, "  ❯  30");
    h.capture("sidebar-scrolled");
    assert!(!rows(&h).iter().any(|r| r.starts_with("  ❯  1 ")));
    prefixed(&mut h, "1");
    wait_for_active_row(&h, "  ❯  1");
}

#[test]
fn detach_works_in_sidebar_focus_scroll_mode_and_the_prefix_is_text_in_a_prompt() {
    let mut h = attached();
    prefixed(&mut h, TAB);
    h.wait_for_text("SIDEBAR", TIMEOUT);
    prefixed(&mut h, "d");
    assert!(h.wait_for_exit(TIMEOUT).success());

    let mut h = attached();
    prefixed(&mut h, "v");
    h.wait_for_text("SCROLL", TIMEOUT);
    prefixed(&mut h, "d");
    assert!(h.wait_for_exit(TIMEOUT).success());

    let mut h = attached();
    prefixed(&mut h, "r");
    h.wait_for_text("Rename panel", TIMEOUT);
    h.wait_for_field("sh", TIMEOUT);
    h.send_bytes(PREFIX);
    h.send_keys("Z");
    h.wait_for_text("Rename panel", TIMEOUT);
    h.wait_for_field("shZ", TIMEOUT);
    let screen = h.screen_text();
    assert!(
        !screen.contains("PREFIX") && !screen.contains("no binding"),
        "{screen}"
    );
}

#[test]
fn two_clients_share_the_active_panel_but_not_focus_prompts_or_overlays() {
    let mut a = numbered();
    new_panel(&mut a, "2");
    let mut b = second_client(&a, SIZE);
    wait_for_active_row(&b, "  ❯  2");
    // `n` in A moves the active panel in both.
    prefixed(&mut a, "n");
    wait_for_active_row(&a, "  ❯  1");
    wait_for_active_row(&b, "  ❯  1");
    // Sidebar focus and prompts are local.
    prefixed(&mut a, TAB);
    a.wait_for_text("SIDEBAR", TIMEOUT);
    prefixed(&mut b, "r");
    b.wait_for_text("Rename panel", TIMEOUT);
    b.wait_for_field("1", TIMEOUT);
    assert!(!b.screen_text().contains("SIDEBAR"));
    assert!(!a.screen_text().contains("Rename panel"));
    // A closes the panel B is renaming: B's prompt closes with the flash.
    a.send_keys(ESC);
    wait_gone(&a, "SIDEBAR");
    prefixed(&mut a, "X");
    a.wait_for_dialog("Close panel", TIMEOUT);
    a.send_keys("y");
    b.wait_for_toast("panel \"1\" was closed", TIMEOUT);
    assert!(!b.screen_text().contains("Rename panel"));
    b.capture("closed-target");
}
