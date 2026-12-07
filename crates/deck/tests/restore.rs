//! The Resume button and dialog, end to end: the real `deck` in a PTY, fixture trees in a
//! temp `CLAUDE_CONFIG_DIR`, and fake `claude` and `opencode` `#!/bin/sh` scripts on a
//! `PATH` that holds only them. Every
//! test has its own `HOME`; no real agent runs and nothing of the user's is read.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use alacritty_terminal::vte::ansi::{NamedColor, Rgb};
use support::{Color, Harness, ListView, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
const UUID_A: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
const UUID_B: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";
/// The bar row of the 24-row window, 0-based: the row before the sidebar's padding row.
const BAR_ROW: u16 = 22;
/// The first row of the sidebar's list, under the padding row, the header and its blank row:
/// the first space. Its first panel is on the next row.
const LIST_ROW: u16 = 3;
/// A column on the `Resume` chip of the 28-column sidebar.
const CHIP: u16 = 20;

/// The sandbox of one test: a home, the agents' directories and the fake agents.
struct Sandbox {
    root: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let root = tempfile::Builder::new()
            .prefix("rt")
            .tempdir_in("/tmp")
            .unwrap();
        let root = Self { root };
        for dir in ["home", "claude", "bin"] {
            fs::create_dir_all(root.path(dir)).unwrap();
        }
        root
    }

    /// Paths are canonical: the project roots the daemon sees are.
    fn path(&self, name: &str) -> PathBuf {
        fs::canonicalize(self.root.path()).unwrap().join(name)
    }

    fn builder(&self, size: (u16, u16)) -> support::Builder {
        // Only the fakes: a real `claude` of the machine can never run, and nothing else is found.
        let path = self.path("bin").display().to_string();
        Harness::builder(size)
            .config_unset("sidebar")
            .env("HOME", &self.path("home").to_string_lossy())
            .env("CLAUDE_CONFIG_DIR", &self.path("claude").to_string_lossy())
            .env("XDG_DATA_HOME", &self.path("home/data").to_string_lossy())
            .env(
                "XDG_CONFIG_HOME",
                &self.path("home/config").to_string_lossy(),
            )
            .env("PATH", &path)
    }

    /// A Claude transcript `age` seconds old.
    fn claude(&self, id: &str, title: &str, cwd: &str, age: u64) {
        let dir = self.path("claude/projects/p");
        fs::create_dir_all(&dir).unwrap();
        let line = format!(
            "{{\"type\":\"user\",\"cwd\":\"{cwd}\",\"message\":{{\"content\":\"{title}\"}}}}\n"
        );
        age_file(&dir.join(format!("{id}.jsonl")), &line, age);
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.path("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// What a fake agent runs: records `<directory>|<arguments>` and waits for input.
    fn recording(&self, name: &str) -> String {
        let rec = self.path(&format!("bin/{name}.rec"));
        format!(
            "printf '%s|%s\\n' \"$(pwd -P)\" \"$*\" >> '{}'\nread line\n",
            rec.display()
        )
    }

    /// A fake `claude`.
    fn agent(&self, name: &str) {
        self.script(name, &self.recording(name));
    }

    /// The recorded starts of a fake agent.
    fn starts(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.path(&format!("bin/{name}.rec")))
            .map(|t| t.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }

    fn wait_start(&self, name: &str) -> String {
        wait_until(&format!("a start of {name}"), TIMEOUT, || {
            !self.starts(name).is_empty()
        });
        self.starts(name).remove(0)
    }

    /// A fake `opencode` whose `api session.list` prints `sessions` after `delay` seconds, or
    /// fails. Run otherwise (a resume), it records its start as [`Sandbox::agent`] does.
    fn opencode(&self, sessions: &[(&str, &str, &str, u64)], delay: u32, fail: bool) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let items: Vec<String> = sessions
            .iter()
            .map(|(id, title, dir, age)| {
                format!(
                    "{{\"id\":\"{id}\",\"projectID\":\"p\",\"title\":\"{title}\",\"location\":{{\"directory\":\"{dir}\"}},\"time\":{{\"created\":{ms},\"updated\":{ms}}}}}",
                    ms = (now - age) * 1000
                )
            })
            .collect();
        let sleep = if delay > 0 {
            format!("/bin/sleep {delay}\n")
        } else {
            String::new()
        };
        let body = if fail {
            "exit 1\n".to_string()
        } else {
            format!(
                "printf '%s\\n' '{{\"data\":[{}],\"cursor\":null}}'\n",
                items.join(",")
            )
        };
        let resume = self.recording("opencode");
        self.script(
            "opencode",
            &format!("if [ \"$1\" = api ] && [ \"$2\" = session.list ]; then\n{sleep}{body}exit 0\nfi\n{resume}"),
        );
    }
}

/// Writes `text` to `path` and sets its modification time `age` seconds back.
fn age_file(path: &std::path::Path, text: &str, age: u64) {
    fs::write(path, text).unwrap();
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(age))
        .unwrap();
}

/// The fixtures most tests use: two Claude sessions and two OpenCode ones.
fn fixtures(sb: &Sandbox) {
    let root = sb.path("home").display().to_string();
    sb.claude(UUID_A, "Fix the login redirect", &root, 2 * 3600);
    sb.claude(UUID_B, "Add the rate limit", &root, 5 * 86_400);
    sb.opencode(
        &[
            ("ses_two", "Write the parser", &root, 60),
            ("ses_one", "Rework login form", &root, 3 * 86_400),
        ],
        0,
        false,
    );
    sb.agent("claude");
}

fn start(sb: &Sandbox) -> Harness {
    started(sb.builder(SIZE).deck())
}

/// Waits for the sidebar and its bottom bar of a client just started.
fn started(h: Harness) -> Harness {
    h.wait_for_text("«", TIMEOUT);
    wait_until("the bottom bar", TIMEOUT, || {
        rows(&h)
            .get(usize::from(BAR_ROW))
            .is_some_and(|r| r.contains("Resume"))
    });
    h
}

fn rows(h: &Harness) -> Vec<String> {
    h.rows()
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

fn click_at(h: &mut Harness, column: u16, row: u16) {
    h.send_keys(&format!("\x1b[<0;{};{}M", column + 1, row + 1));
    h.send_keys(&format!("\x1b[<0;{};{}m", column + 1, row + 1));
}

fn hover_at(h: &mut Harness, column: u16, row: u16) {
    h.send_keys(&format!("\x1b[<35;{};{}M", column + 1, row + 1));
}

fn wheel_down(h: &mut Harness, column: u16, row: u16) {
    h.send_keys(&format!("\x1b[<65;{};{}M", column + 1, row + 1));
}

const TAB: &str = "\t";
const DOWN: &str = "\x1b[B";
const ESC: &str = "\x1b";

/// Waits for the restore dialog: a list dialog with its band.
fn wait_open(h: &Harness) -> ListView {
    h.wait_for_list("the restore dialog's band", TIMEOUT, |list| {
        list.band.starts_with("resume enter")
    })
}

fn open_by_click(h: &mut Harness) {
    click_at(h, CHIP, BAR_ROW);
    wait_open(h);
}

/// Waits until every agent answered: no group is loading.
fn wait_loaded(h: &Harness) -> ListView {
    h.wait_for_list("every agent's answer", TIMEOUT, loaded)
}

/// Every agent answered: three headings and no group loading.
fn loaded(list: &ListView) -> bool {
    list.headings.len() == 3 && !list.notes.iter().any(|n| n == "loading…")
}

/// Waits until the list of [`fixtures`] is drawn whole, in its final places: two sessions
/// under Claude Code, two under OpenCode, `no sessions` under Antigravity, and the band under
/// them. A frame read while it is redrawn after a late answer can show every heading with
/// rows still in their old places, so the places are part of the wait.
fn wait_settled(h: &Harness) -> ListView {
    h.wait_for_list("the whole list in place", TIMEOUT, |list| {
        let at = |text| list.heading(text).map(|(row, _)| row - list.first_row);
        loaded(list)
            && list.rows.len() == 4
            && list.notes == ["no sessions"]
            && (at("Claude"), at("OpenCode"), at("Antigravity")) == (Some(0), Some(4), Some(8))
            && list.band_row == list.first_row + 12
            && list.band.starts_with("resume enter")
    })
}

fn wait_gone(h: &Harness, text: &str) {
    wait_until(&format!("{text:?} to go"), TIMEOUT, || {
        !h.screen_text().contains(text)
    });
}

/// Whether a sidebar row (its 28 columns) is a space row: its caret closes it on the right.
fn is_project_row(side: &str) -> bool {
    side.trim_end().ends_with(['▾', '▸'])
}

/// The sidebar's projects and their panel rows, from its 28 columns.
fn projects(h: &Harness) -> Vec<(String, Vec<String>)> {
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for row in rows(h)
        .iter()
        .take(usize::from(BAR_ROW) - 1)
        .skip(usize::from(LIST_ROW))
    {
        let side: String = row.chars().take(28).collect();
        let trimmed = side.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_project_row(&side) {
            found.push((
                side.trim_end()
                    .trim_end_matches(['▾', '▸'])
                    .trim()
                    .to_string(),
                Vec::new(),
            ));
        } else if let Some((_, panels)) = found.last_mut() {
            panels.push(side.trim_end().to_string());
        }
    }
    found
}

fn panel_names(h: &Harness, project: &str) -> Vec<String> {
    projects(h)
        .into_iter()
        .find(|(name, _)| name.contains(project))
        .map(|(_, panels)| panels)
        .unwrap_or_default()
}

#[test]
fn the_dialog_is_one_list_grouped_by_agent_newest_first() {
    let sb = Sandbox::new();
    fixtures(&sb);
    // 30 rows, so the ten lines of the list all show.
    let mut h = sb.builder((100, 30)).deck();
    h.wait_for_text("«", TIMEOUT);
    // A cell of the sidebar, to see the backdrop on.
    let plain = h.cell(1, 2).bg;
    prefixed(&mut h, "u");
    wait_open(&h);
    let list = wait_settled(&h);
    assert_eq!(list.header, "Search agent sessions");
    // Three groups, in this order, each with its icon, its name and its count.
    let headings: Vec<&str> = list.headings.iter().map(|(_, h)| h.as_str()).collect();
    assert_eq!(
        headings,
        ["✻ Claude Code 2", "◇ OpenCode 2", "✦ Antigravity 0"]
    );
    // The sessions of a group are under its heading, the newest first: the title, and at
    // the right the directory and the age.
    assert_eq!(
        list.labels(),
        [
            "Fix the login redirect",
            "Add the rate limit",
            "Write the parser",
            "Rework login form"
        ]
    );
    let details: Vec<&str> = list.rows.iter().map(|r| r.detail.as_str()).collect();
    assert_eq!(details, ["~    2h", "~    5d", "~    1m", "~    3d"]);
    let (claude, _) = list.heading("Claude Code").unwrap();
    let (opencode, _) = list.heading("OpenCode").unwrap();
    assert_eq!(list.rows[0].row, claude + 1);
    assert_eq!(list.rows[2].row, opencode + 1);
    // A title is under its heading's name, three columns in from the icon.
    assert!(list.rows.iter().all(|r| r.col == list.text_col + 3));
    // An agent with no session says so, and the first session of all is selected.
    assert_eq!(list.notes, ["no sessions"]);
    assert_eq!(list.selected(), list.rows.first());
    assert_eq!(h.cell(list.rows[0].row, list.col).ch, '┃');
    assert_eq!(list.band.trim_end().len(), 80, "{:?}", list.band);
    assert!(list.band.trim_end().ends_with("next agent tab"));
    // A filled block with no border, over the darkened screen.
    let screen = h.screen_text();
    assert!(
        !screen.contains('╭') && !screen.contains("Codex"),
        "{screen}"
    );
    assert!(!screen.contains(" ago"), "{screen}");
    wait_until("the backdrop on the sidebar", TIMEOUT, || {
        h.cell(1, 2).bg != plain
    });
    h.capture("restore");
}

#[test]
fn on_the_references_terminal_the_dialog_has_its_cells_and_its_shades() {
    let sb = Sandbox::new();
    fixtures(&sb);
    // Catppuccin Mocha, the terminal `mock.py` is drawn for.
    let mut h = sb
        .builder((120, 40))
        .colors((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e))
        .deck();
    h.wait_for_text("«", TIMEOUT);
    prefixed(&mut h, "u");
    wait_open(&h);
    let list = wait_settled(&h);
    let rgb = |r, g, b| Color::Spec(Rgb { r, g, b });
    // `mock.py`'s `PANEL`, `ELEMENT`, `SELECT` and `MUTED`, and the darkened background.
    let (panel, element) = (rgb(0x25, 0x25, 0x36), rgb(0x2d, 0x2e, 0x3f));
    let (selected, muted) = (rgb(0x36, 0x37, 0x49), rgb(0x93, 0x99, 0xb2));
    let (backdrop, text) = (rgb(0x0c, 0x0c, 0x13), Color::Named(NamedColor::Foreground));
    // 88 columns from column 16, from row 10 (a quarter of 40): ten lines, to row 26.
    assert_eq!((list.col, list.text_col), (16, 20));
    assert_eq!(
        (list.header_row, list.first_row, list.band_row),
        (11, 13, 25)
    );
    // The terminal's block behind it is its `panel` shade, darkened, to the window's right
    // edge; the gap beside the sidebar the darkened background.
    let dim_panel = rgb(0x0f, 0x0f, 0x16);
    wait_until("the darkened block and gap", TIMEOUT, || {
        [(9, 60), (27, 60), (14, 104), (9, 119)]
            .iter()
            .all(|&(row, col)| h.cell(row, col).bg == dim_panel)
            && h.cell(9, 29).bg == backdrop
            && h.cell(9, 30).bg == backdrop
    });
    assert_eq!(h.text_at(11, 20, 22), "Search agent sessions ");
    assert_eq!(h.cell(11, 21).fg, muted);
    assert_eq!(h.text_at(11, 96, 8), " esc    ");
    // A heading: the icon in the agent's colour (muted for OpenCode), the name in bold
    // and the count, both muted.
    assert_eq!(h.text_at(13, 16, 22), "    ✻  Claude Code 2  ");
    assert_eq!(h.cell(13, 20).fg, rgb(0xd9, 0x77, 0x57));
    assert_eq!(h.cell(13, 23).fg, muted);
    assert!(h.cell(13, 23).bold() && !h.cell(13, 35).bold());
    assert_eq!(h.cell(13, 35).fg, muted);
    assert_eq!(h.text_at(17, 20, 14), "◇  OpenCode 2 ");
    assert_eq!(h.cell(17, 20).fg, muted);
    assert_eq!(h.text_at(21, 20, 17), "✦  Antigravity 0 ");
    assert_eq!(h.cell(21, 20).fg, rgb(0x31, 0x86, 0xff));
    assert_eq!(h.cell(13, 60).bg, panel);
    // The selected session: the lighter row with the bar, the title under the heading's
    // name, the directory and the age in muted at the right.
    assert_eq!(h.text_at(14, 16, 30), "┃      Fix the login redirect ");
    assert_eq!(h.text_at(14, 93, 11), "~    2h    ");
    for col in [16, 23, 60, 99, 103] {
        assert_eq!(h.cell(14, col).bg, selected, "column {col}");
    }
    assert_eq!(h.cell(14, 16).fg, support::ACCENT);
    assert_eq!((h.cell(14, 23).fg, h.cell(14, 99).fg), (text, muted));
    assert_eq!(h.cell(15, 23).bg, panel);
    assert_eq!(h.text_at(22, 20, 15), "   no sessions ");
    assert_eq!(h.cell(22, 23).fg, muted);
    // The band.
    for row in [24, 25, 26] {
        for col in [16, 60, 103] {
            assert_eq!(h.cell(row, col).bg, element, "{row},{col}");
        }
    }
    assert_eq!(h.text_at(25, 20, 13), "resume enter ");
    assert_eq!(h.text_at(25, 85, 15), " next agent tab");
    assert_eq!((h.cell(25, 20).fg, h.cell(25, 27).fg), (text, muted));
    assert_eq!((h.cell(25, 86).fg, h.cell(25, 97).fg), (text, muted));
    h.capture("restore-mocha");
}

#[test]
fn the_bordered_look_draws_the_dialog_with_a_border_and_the_reversed_band() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = sb.builder((100, 30)).silent_colors().deck();
    h.wait_for_text("«", TIMEOUT);
    let plain = h.cell(1, 2).bg;
    prefixed(&mut h, "u");
    wait_open(&h);
    let list = wait_settled(&h);
    assert_eq!(list.headings.len(), 3);
    assert_eq!(list.rows.len(), 4);
    assert_eq!(list.notes, ["no sessions"]);
    // The same rows inside a border; the selected row is reversed and has no bar.
    let first = &list.rows[0];
    assert!(first.selected && h.cell(first.row, first.col).inverse());
    assert_eq!(h.cell(list.header_row - 1, list.col).ch, '╭');
    assert_eq!(h.cell(first.row, list.col).ch, '│');
    assert!(!h.cell(list.rows[1].row, list.rows[1].col).inverse());
    assert_eq!(h.cell(list.band_row - 1, list.col).ch, '├');
    assert_eq!(h.cell(list.band_row + 1, list.col).ch, '╰');
    // No darkening behind it.
    assert_eq!(h.cell(1, 2).bg, plain);
    h.capture("restore-bordered");
    // A filter narrows it the same way.
    h.send_keys("login");
    let list = h.wait_for_list("the filtered list", TIMEOUT, |list| {
        list.header == "login"
            && list.rows.len() == 2
            && list.rows.first().is_some_and(|r| r.selected)
            && list.heading("OpenCode 1").is_some()
    });
    assert_eq!(
        list.labels(),
        ["Fix the login redirect", "Rework login form"]
    );
    h.capture("restore-bordered-filtered");
}

#[test]
fn the_button_sits_at_the_right_of_the_bar_and_highlights_on_hover() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = start(&sb);
    let bar = rows(&h)[usize::from(BAR_ROW)].clone();
    let side: String = bar.chars().take(28).collect();
    assert_eq!(side.trim_end(), "  +  New          ↻  Resume", "{bar:?}");
    hover_at(&mut h, CHIP, BAR_ROW);
    // The hovered chip is drawn in the selection colours: its cells change colour.
    let idle = h.cell(usize::from(BAR_ROW), usize::from(CHIP));
    wait_until("the hover colours", TIMEOUT, || {
        let hot = h.cell(usize::from(BAR_ROW), usize::from(CHIP));
        hot.inverse() || hot.bg != idle.bg || hot.fg != idle.fg
    });
    h.capture("restore-button");
    hover_at(&mut h, 60, 5);
    wait_until("the hover to end", TIMEOUT, || {
        let cold = h.cell(usize::from(BAR_ROW), usize::from(CHIP));
        cold.fg == idle.fg && cold.bg == idle.bg && cold.inverse() == idle.inverse()
    });
}

#[test]
fn a_narrow_sidebar_shows_the_button_as_a_glyph() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let h = sb.builder(SIZE).config("sidebar_width", "20").deck();
    wait_until("the glyph", TIMEOUT, || {
        rows(&h)
            .get(usize::from(BAR_ROW))
            .is_some_and(|r| r.chars().take(20).collect::<String>().contains('↻'))
    });
    let bar = rows(&h)[usize::from(BAR_ROW)].clone();
    assert_eq!(
        bar.chars().take(20).collect::<String>().trim_end(),
        "  +              ↻",
        "{bar:?}"
    );
}

#[test]
fn a_slow_opencode_leaves_its_group_loading_while_the_others_fill() {
    let sb = Sandbox::new();
    fixtures(&sb);
    sb.opencode(&[("ses_one", "Rework login form", "/tmp", 60)], 3, false);
    let mut h = start(&sb);
    open_by_click(&mut h);
    wait_until("the other groups and the loading one", TIMEOUT, || {
        let s = h.screen_text();
        s.contains("Fix the login redirect") && s.contains("loading…")
    });
    assert!(!h.screen_text().contains("Rework login form"));
    // It joins in once its list is done.
    h.wait_for_text("Rework login form", Duration::from_secs(8));
    assert!(!h.screen_text().contains("loading…"));
}

#[test]
fn a_failing_opencode_shows_its_error_in_its_group() {
    let sb = Sandbox::new();
    fixtures(&sb);
    sb.opencode(&[], 0, true);
    let mut h = start(&sb);
    open_by_click(&mut h);
    h.wait_for_text("could not run opencode", TIMEOUT);
    h.wait_for_text("Fix the login redirect", TIMEOUT);
}

#[test]
fn typing_filters_all_groups_escape_clears_and_a_second_escape_closes() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = start(&sb);
    open_by_click(&mut h);
    wait_loaded(&h);
    h.send_keys("login");
    // The query is in the search field; every group keeps only what matches, with its count.
    let list = h.wait_for_list("the filtered list", TIMEOUT, |list| {
        list.header == "login"
            && h.field_shows("login")
            && list.rows.len() == 2
            && list.heading("Claude Code 1").is_some()
            && list.heading("OpenCode 1").is_some()
    });
    assert_eq!(
        list.labels(),
        ["Fix the login redirect", "Rework login form"]
    );
    h.capture("restore-filtered");
    // `Esc` clears the filter first: the placeholder and every session are back.
    h.send_keys(ESC);
    h.wait_for_list("the whole list", TIMEOUT, |list| {
        list.rows.len() == 4 && list.header == "Search agent sessions"
    });
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
}

#[test]
fn a_filter_then_enter_resumes_the_session_it_leaves_selected() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = start(&sb);
    open_by_click(&mut h);
    wait_loaded(&h);
    // One session matches, in the second group: it is the selected one.
    h.send_keys("parser");
    let list = h.wait_for_list("the one match", TIMEOUT, |list| {
        list.header == "parser"
            && list.labels() == ["Write the parser"]
            && list.rows.first().is_some_and(|r| r.selected)
            && list.notes == ["no sessions", "no sessions"]
    });
    assert_eq!(list.headings.len(), 3, "{list:?}");
    h.send_keys("\r");
    let start = sb.wait_start("opencode");
    assert_eq!(
        start,
        format!("{}|--session ses_two", sb.path("home").display())
    );
    h.wait_for_no_list(TIMEOUT);
    assert!(sb.starts("claude").is_empty());
}

#[test]
fn tab_down_enter_on_the_opencode_group_resumes_that_session_in_a_new_active_panel() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = start(&sb);
    open_by_click(&mut h);
    wait_loaded(&h);
    // `Tab` goes to the first session of the next agent that has one, and back around.
    h.send_keys(TAB);
    h.wait_for_selected_row("Write the parser", TIMEOUT);
    h.send_keys(TAB);
    h.wait_for_selected_row("Fix the login redirect", TIMEOUT);
    h.send_keys("\x1b[Z");
    h.wait_for_selected_row("Write the parser", TIMEOUT);
    h.send_keys(DOWN);
    h.wait_for_selected_row("Rework login form", TIMEOUT);
    h.send_keys("\r");
    let start = sb.wait_start("opencode");
    assert_eq!(
        start,
        format!("{}|--session ses_one", sb.path("home").display())
    );
    h.wait_for_no_list(TIMEOUT);
    wait_until("the new panel active", TIMEOUT, || {
        rows(&h).iter().enumerate().any(|(y, r)| {
            h.is_active_row(y) && r.chars().take(28).collect::<String>().contains("opencode")
        })
    });
    assert!(sb.starts("claude").is_empty());
}

#[test]
fn a_session_opens_in_the_project_that_holds_its_directory_else_in_the_active_one() {
    let sb = Sandbox::new();
    let site = sb.path("home/site");
    fs::create_dir_all(site.join("pkg")).unwrap();
    fs::create_dir_all(sb.path("home/elsewhere")).unwrap();
    let inside = site.join("pkg").display().to_string();
    let outside = sb.path("home/elsewhere").display().to_string();
    sb.claude(UUID_A, "Fix the login redirect", &inside, 600);
    sb.opencode(&[("ses_two", "Write the parser", &outside, 1200)], 0, false);
    sb.agent("claude");
    let mut h = start(&sb);
    let out = h.run_deck(&["new-space", "zeta-site", "--dir", &site.to_string_lossy()]);
    assert!(out.status.success(), "{}", support::stderr(&out));
    wait_until("both projects", TIMEOUT, || projects(&h).len() == 2);
    // Make the first project active: click its panel.
    click_at(&mut h, 10, LIST_ROW + 1);
    wait_until("the first project active", TIMEOUT, || {
        // The band is on a panel row of the first project, above the next project's row.
        let rows = rows(&h);
        let first = usize::from(LIST_ROW) + 1;
        let next = (first..rows.len())
            .find(|&y| is_project_row(&rows[y].chars().take(28).collect::<String>()))
            .unwrap_or(rows.len());
        (first..next).any(|y| h.is_active_row(y))
    });
    open_by_click(&mut h);
    h.wait_for_text("Fix the login redirect", TIMEOUT);
    h.wait_for_text("Write the parser", TIMEOUT);
    // The Claude session is inside zeta-site's root.
    h.send_keys("\r");
    let start = sb.wait_start("claude");
    assert_eq!(start, format!("{inside}|--resume {UUID_A}"));
    wait_until("the panel in zeta-site", TIMEOUT, || {
        panel_names(&h, "zeta-site")
            .iter()
            .any(|r| r.contains("claude"))
    });
    // The first project, the one that was active, got no panel from the Claude session.
    assert!(!projects(&h)[0].1.iter().any(|r| r.contains("claude")));

    // The OpenCode session is in neither project's root... but the first project holds the
    // home directory, so the session goes where the longest root says: the first project.
    click_at(&mut h, 10, LIST_ROW + 1);
    open_by_click(&mut h);
    wait_loaded(&h);
    h.send_keys(TAB);
    h.wait_for_selected_row("Write the parser", TIMEOUT);
    h.send_keys("\r");
    sb.wait_start("opencode");
    wait_until("the panel in the active project", TIMEOUT, || {
        projects(&h)
            .first()
            .is_some_and(|(_, panels)| panels.iter().any(|r| r.contains("opencode")))
    });
}

#[test]
fn a_session_outside_every_project_opens_in_the_active_project() {
    let sb = Sandbox::new();
    let elsewhere = sb.path("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    sb.opencode(
        &[(
            "ses_two",
            "Write the parser",
            &elsewhere.to_string_lossy(),
            60,
        )],
        0,
        false,
    );
    let mut h = start(&sb);
    open_by_click(&mut h);
    h.wait_for_text("Write the parser", TIMEOUT);
    h.send_keys("\r");
    let start = sb.wait_start("opencode");
    assert_eq!(start, format!("{}|--session ses_two", elsewhere.display()));
    wait_until("the panel in the only project", TIMEOUT, || {
        projects(&h)
            .first()
            .is_some_and(|(_, panels)| panels.iter().any(|r| r.contains("opencode")))
    });
}

#[test]
fn a_directory_that_is_gone_starts_in_the_project_root_with_the_notice() {
    let sb = Sandbox::new();
    let gone = sb.path("home/gone");
    sb.claude(
        UUID_A,
        "Fix the login redirect",
        &gone.to_string_lossy(),
        60,
    );
    sb.opencode(&[], 0, false);
    sb.agent("claude");
    let mut h = start(&sb);
    open_by_click(&mut h);
    h.wait_for_text("Fix the login redirect", TIMEOUT);
    h.send_keys("\r");
    let start = sb.wait_start("claude");
    // The project root is where deck was started: the directory of its home.
    let root = fs::canonicalize(h.home().path()).unwrap();
    assert_eq!(
        start,
        format!("{}|--resume {UUID_A}", root.display()),
        "the session's own directory is gone"
    );
    h.wait_for_toast("no longer exists; started in", TIMEOUT);
}

#[test]
fn the_mouse_selects_resumes_closes_and_the_wheel_scrolls_the_list() {
    let sb = Sandbox::new();
    let root = sb.path("home").display().to_string();
    for i in 0..30u64 {
        let id = format!("{i:08}-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
        sb.claude(&id, &format!("Session {i:02} of many"), &root, 60 * (i + 1));
    }
    sb.opencode(
        &[
            ("ses_two", "Write the parser", &root, 60),
            ("ses_one", "Rework login form", &root, 120),
        ],
        0,
        false,
    );
    sb.agent("claude");
    let mut h = start(&sb);
    open_by_click(&mut h);
    // The list is longer than the dialog: nine lines show, the heading and eight sessions.
    let list = h.wait_for_list("the first sessions", TIMEOUT, |list| {
        list.heading("Claude Code 30").is_some()
            && list.rows.len() == 8
            && list.labels().last() == Some(&"Session 07 of many")
            && list.rows.first().is_some_and(|r| r.selected)
    });
    assert_eq!(list.labels()[0], "Session 00 of many");
    assert!(list.rows[0].selected, "{list:?}");
    // The wheel over the list scrolls it three lines a notch. Claude Code shows its newest
    // ten sessions and a note for the other twenty: nine lines down the last line would be
    // the Antigravity heading without its first row, so the list stops a line short, with
    // three of Claude Code's sessions and the selected one out of sight.
    let (row, col) = (list.first_row + 1, list.text_col + 10);
    for _ in 0..3 {
        wheel_down(
            &mut h,
            u16::try_from(col).unwrap(),
            u16::try_from(row).unwrap(),
        );
    }
    // The wait is on every session and on the note: a frame read while the scroll is
    // redrawn can have the first in place and not the rest.
    let list = h.wait_for_list("the list eight lines down", TIMEOUT, |list| {
        list.labels()
            == [
                "Session 07 of many",
                "Session 08 of many",
                "Session 09 of many",
                "Write the parser",
                "Rework login form",
            ]
            && list.notes == ["20 more, type to search"]
            && list.heading("OpenCode 2").is_some()
    });
    assert!(list.selected().is_none(), "{list:?}");
    // The pointer on a session selects it, anywhere on its row.
    let third = list.rows[2].clone();
    assert_eq!(third.label, "Session 09 of many");
    h.hover(third.row, third.col + 40);
    h.wait_for_selected_row("Session 09 of many", TIMEOUT);
    assert!(sb.starts("claude").is_empty(), "the pointer only selects");
    // A click resumes it at once.
    h.click(third.row, third.col + 40);
    let start = sb.wait_start("claude");
    assert!(
        start.contains("--resume 00000009-aaaa-4aaa-8aaa-aaaaaaaaaaaa"),
        "{start}"
    );
    h.wait_for_no_list(TIMEOUT);

    // A click outside closes.
    open_by_click(&mut h);
    wait_open(&h);
    click_at(&mut h, 1, 1);
    h.wait_for_no_list(TIMEOUT);
    assert_eq!(sb.starts("claude").len(), 1);
}

#[test]
fn fifty_sessions_show_the_newest_ten_and_the_filter_finds_an_older_one() {
    let sb = Sandbox::new();
    let root = sb.path("home").display().to_string();
    // Each title has a word of its own (`q42z`), which no directory has.
    for i in 0..50u64 {
        let id = format!("{i:08}-aaaa-4aaa-8aaa-aaaaaaaaaaaa");
        let title = format!("Session {i:02} of many q{i:02}z");
        sb.claude(&id, &title, &root, 60 * (i + 1));
    }
    sb.opencode(&[], 0, false);
    sb.agent("claude");
    let mut h = start(&sb);
    open_by_click(&mut h);
    // The heading counts all fifty; the dialog shows the heading and eight sessions.
    let list = h.wait_for_list("the newest sessions", TIMEOUT, |list| {
        list.heading("Claude Code 50").is_some() && list.rows.len() == 8
    });
    assert_eq!(list.labels()[0], "Session 00 of many q00z");
    // `End` reaches the last of the newest ten.
    h.send_keys("\x1b[F");
    h.wait_for_list("the tenth", TIMEOUT, |list| {
        list.selected()
            .is_some_and(|r| r.label == "Session 09 of many q09z")
    });
    // Under it, a note for the other forty, which the wheel brings into view.
    let (row, col) = (list.first_row + 1, list.text_col + 10);
    for _ in 0..2 {
        wheel_down(
            &mut h,
            u16::try_from(col).unwrap(),
            u16::try_from(row).unwrap(),
        );
    }
    h.wait_for_list("the note", TIMEOUT, |list| {
        list.notes.iter().any(|n| n == "40 more, type to search")
            && list.labels().last() == Some(&"Session 09 of many q09z")
    });
    // The filter searches all fifty: an older one comes up, selected, and `Enter` resumes it.
    h.send_keys("q42z");
    h.wait_for_list("the older session", TIMEOUT, |list| {
        list.heading("Claude Code 1").is_some()
            && list.labels() == ["Session 42 of many q42z"]
            && list.rows[0].selected
            && !list.notes.iter().any(|n| n.contains("more"))
    });
    h.send_keys("\r");
    let start = sb.wait_start("claude");
    assert!(
        start.ends_with("--resume 00000042-aaaa-4aaa-8aaa-aaaaaaaaaaaa"),
        "{start}"
    );
}

#[test]
fn the_prefix_binding_and_sidebar_focus_u_open_the_dialog() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = start(&sb);
    prefixed(&mut h, "u");
    wait_open(&h);
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
    // Sidebar focus: Tab, then u.
    prefixed(&mut h, "\t");
    h.wait_for_text("c panel", TIMEOUT);
    h.send_keys("u");
    wait_open(&h);
}

#[test]
fn without_a_project_the_binding_and_the_button_flash_and_open_nothing() {
    let sb = Sandbox::new();
    fixtures(&sb);
    // `close_space` has no default key: the config gives it its old one.
    let mut h = started(sb.builder(SIZE).config("keys.close_space", "\"Q\"").deck());
    prefixed(&mut h, "Q");
    h.wait_for_dialog("Close space", TIMEOUT);
    h.send_keys("y");
    wait_until("no project", TIMEOUT, || projects(&h).is_empty());
    prefixed(&mut h, "u");
    h.wait_for_toast("no space to restore into", TIMEOUT);
    assert!(h.list().is_none(), "{}", h.screen_text());
    wait_gone(&h, "no space to restore into");
    click_at(&mut h, CHIP, BAR_ROW);
    h.wait_for_toast("no space to restore into", TIMEOUT);
    assert!(h.list().is_none(), "{}", h.screen_text());
}

#[test]
fn a_missing_claude_flashes_and_creates_no_panel() {
    let sb = Sandbox::new();
    fixtures(&sb);
    fs::remove_file(sb.path("bin/claude")).unwrap();
    let mut h = start(&sb);
    open_by_click(&mut h);
    h.wait_for_text("Fix the login redirect", TIMEOUT);
    h.send_keys("\r");
    h.wait_for_toast("not found in PATH", TIMEOUT);
    h.wait_for_no_list(TIMEOUT);
    sleep(Duration::from_millis(200));
    assert!(projects(&h)[0].1.len() == 1, "{}", h.screen_text());
}

#[test]
fn a_narrow_window_narrows_the_dialog_and_keeps_the_one_list() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = sb.builder((50, 24)).deck();
    h.wait_for_text("«", TIMEOUT);
    prefixed(&mut h, "u");
    // The window less 2: 48 columns from column 1, every group in it.
    let list = h.wait_for_list("every session", TIMEOUT, |list| {
        loaded(list)
            && list.rows.len() == 4
            && list.rows.first().is_some_and(|r| r.detail == "~    2h")
    });
    assert_eq!((list.col, list.text_col), (1, 5));
    assert_eq!(list.headings.len(), 3);
    assert_eq!(list.rows.len(), 4, "{list:?}");
    assert_eq!(list.rows[0].detail, "~    2h");
    h.send_keys(TAB);
    h.wait_for_selected_row("Write the parser", TIMEOUT);
    h.capture("restore-narrow");
}

#[test]
fn closing_with_answers_pending_drops_the_late_ones() {
    let sb = Sandbox::new();
    fixtures(&sb);
    sb.opencode(&[("ses_one", "Rework login form", "/tmp", 60)], 2, false);
    let mut h = start(&sb);
    open_by_click(&mut h);
    h.wait_for_text("loading…", TIMEOUT);
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
    // The slow answer arrives after the dialog is gone, and changes nothing.
    sleep(Duration::from_millis(2800));
    let s = h.screen_text();
    assert!(
        !s.contains("Rework login form") && h.list().is_none(),
        "{s}"
    );
    // The keyboard is the terminal's again.
    h.send_keys("echo ok$((1+2))\r");
    h.wait_for_text("ok3", TIMEOUT);
}

#[test]
fn a_restore_key_override_moves_the_binding_and_shows_in_the_palette() {
    let sb = Sandbox::new();
    fixtures(&sb);
    let mut h = sb.builder(SIZE).config("keys.restore", "\"Z\"").deck();
    h.wait_for_text("«", TIMEOUT);
    prefixed(&mut h, "u");
    h.wait_for_toast("no binding for u", TIMEOUT);
    assert!(h.list().is_none(), "{}", h.screen_text());
    prefixed(&mut h, "Z");
    wait_open(&h);
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
    prefixed(&mut h, "?");
    // The command palette shows the new key.
    h.wait_for_list("restore on Z", TIMEOUT, |list| {
        list.row("Resume an agent session")
            .is_some_and(|r| r.detail.ends_with(" Z"))
    });
}
