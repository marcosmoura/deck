//! The end-to-end harness: the real `deck` (or any program) in a PTY, mirrored in an
//! alacritty_terminal emulator, on a temp `DECK_HOME` that is cleaned up on drop.

#![allow(dead_code)]
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "shared integration-test helpers require a working PTY and screen"
)]

pub mod compat;
pub mod record;
pub mod sys;

use std::ffi::OsString;
use std::fs::{self, File, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term, TermMode};
pub use alacritty_terminal::vte::ansi::Color;
use alacritty_terminal::vte::ansi::{NamedColor, Processor, Rgb};
use portable_pty::{Child, CommandBuilder, ExitStatus, MasterPty, PtySize, native_pty_system};

/// The default theme's `accent`: the bar of the focused title row and of a selected row.
pub const ACCENT: Color = Color::Indexed(4);

/// Marks a config key to be left out.
const UNSET: &str = "\0unset";

/// The two gap columns between the sidebar and a panel's terminals (`layout::inset`): a
/// panel's only terminal starts in the panel area's third column, reaches its right edge,
/// and is two columns narrower than the panel area.
pub const PAD: &str = "  ";

/// A row of the panel area of a single terminal, from the gap beside the sidebar: the row of
/// the terminal's screen, without the gap. `None` when the gap is not blank.
pub fn screen_row(row: &str) -> Option<&str> {
    row.strip_prefix(PAD)
}

pub const TIMEOUT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(10);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A short base directory: socket paths must stay under 100 bytes.
fn short_tmp() -> PathBuf {
    let tmp = PathBuf::from("/tmp");
    if tmp.is_dir() {
        tmp
    } else {
        std::env::temp_dir()
    }
}

/// A temp `DECK_HOME` with its config and the environment every process of a test gets.
/// Dropping it stops the daemon with `deck kill-server`.
#[derive(Debug)]
pub struct Home {
    dir: Arc<tempfile::TempDir>,
    env: Vec<(OsString, OsString)>,
    /// False for an [`Home::alias`], which leaves the daemon running when it is dropped.
    owner: bool,
    /// The directory programs start in, when not the home itself ([`Builder::start_in`]).
    start: Option<PathBuf>,
}

impl Home {
    pub fn new() -> Self {
        Self::with(&[], &[])
    }

    /// `config` overrides or adds top-level config keys (the value is a TOML literal);
    /// `env` sets a variable, or removes it with `None`.
    pub fn with(config: &[(&str, &str)], env: &[(&str, Option<&str>)]) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("dk")
            .tempdir_in(short_tmp())
            .expect("temp DECK_HOME");
        let mut keys: Vec<(String, String)> = vec![
            ("shell".into(), "\"/bin/sh\"".into()),
            ("shell_args".into(), "[]".into()),
            // The sidebar is off unless a test turns it on (`config_unset("sidebar")` brings
            // back the product default), so the panel area keeps the whole window.
            ("sidebar".into(), "false".into()),
            // No padding inside a terminal's block unless a test turns it on
            // (`config_unset("padding")` brings back the product default): a terminal's screen
            // starts right after the gap beside the sidebar ([`PAD`]) and under its title row.
            // The tests of the grid's look and sizes run on the default.
            ("padding".into(), "false".into()),
            // Tests never show a real desktop notification: the terminal's OSC 9 unless a test
            // asks for deck's own, with a fake notifier on its `PATH`.
            ("notify".into(), "\"terminal\"".into()),
        ];
        for (key, value) in config {
            if *value == UNSET {
                keys.retain(|(k, _)| k != key);
                continue;
            }
            match keys.iter_mut().find(|(k, _)| k == key) {
                Some(slot) => slot.1 = (*value).into(),
                None => keys.push(((*key).into(), (*value).into())),
            }
        }
        let text: String = keys.iter().map(|(k, v)| format!("{k} = {v}\n")).collect();
        fs::write(dir.path().join("config.toml"), text).expect("config.toml");

        // The environment of this process, minus `ENV` and every `DECK*`.
        let mut vars: Vec<(OsString, OsString)> = std::env::vars_os()
            .filter(|(k, _)| k != "ENV" && !k.to_string_lossy().starts_with("DECK"))
            .collect();
        let mut set = |key: &str, value: Option<&str>| {
            vars.retain(|(k, _)| k != key);
            if let Some(value) = value {
                vars.push((key.into(), value.into()));
            }
        };
        set("PS1", Some("$ "));
        set("COLORTERM", Some("truecolor"));
        set("TERM", Some("xterm-256color"));
        // The terminal of the developer running the tests must not change the results (the
        // client draws logos as images in Ghostty and kitty); a test opts in with `.env(...)`.
        for key in [
            "TERM_PROGRAM",
            // macOS names the terminal app here; with Ghostty's id the client would ask the
            // developer's Ghostty to bring a window forward (`deck focus --raise`).
            "__CFBundleIdentifier",
            // Inside Deck.app the client would open Deck.app instead.
            "DECK_APP",
            "KITTY_WINDOW_ID",
            "GHOSTTY_RESOURCES_DIR",
            "WEZTERM_EXECUTABLE",
            "TMUX",
            "ZELLIJ",
            "DECK",
        ] {
            set(key, None);
        }
        // The fonts installed on a developer's machine must not change the results either: the
        // client skips its font checks (`defaults`, `fc-list`).
        set("DECK_TEST_NO_FONT_CHECK", Some("1"));
        // No test adds a job to the developer's `launchd` session: the client spawns the
        // daemon itself. The test of the fallback removes it (`env_remove`).
        set("DECK_TEST_NO_LAUNCHD", Some("1"));
        // The daemon gets the developer's `PATH` and `HOME`: it must never run their own
        // `claude` for the usage limits. A test of the usage command removes this and puts a
        // fake `claude` on its `PATH`.
        set("DECK_TEST_NO_USAGE", Some("1"));
        set("DECK_HOME", Some(&dir.path().to_string_lossy()));
        set(
            "DECK_TEST_PARENT_PID",
            Some(&std::process::id().to_string()),
        );
        for (key, value) in env {
            set(key, *value);
        }
        Self {
            dir: Arc::new(dir),
            env: vars,
            owner: true,
            start: None,
        }
    }

    /// The directory programs start in: the home, or the one [`Builder::start_in`] made.
    pub fn start_dir(&self) -> PathBuf {
        self.start
            .clone()
            .unwrap_or_else(|| self.dir.path().to_path_buf())
    }

    /// The same directory and environment, as a second handle: dropping it stops nothing
    /// (a harness that is dropped between runs on one daemon and one state).
    pub fn alias(&self) -> Self {
        Self {
            dir: Arc::clone(&self.dir),
            env: self.env.clone(),
            owner: false,
            start: self.start.clone(),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn socket(&self) -> PathBuf {
        self.path().join("run").join("deck.sock")
    }

    pub fn lock_file(&self) -> PathBuf {
        self.path().join("run").join("deck.lock")
    }

    pub fn log_file(&self) -> PathBuf {
        self.path().join("state").join("daemon.log")
    }

    /// True while a daemon holds `deck.lock`. It takes the lock itself for an instant to
    /// find out, so do not call it while a daemon is starting.
    pub fn daemon_running(&self) -> bool {
        lock_held(&self.lock_file())
    }

    /// The pid the daemon wrote into `deck.lock`.
    pub fn daemon_pid(&self) -> Option<i32> {
        fs::read_to_string(self.lock_file())
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    /// The environment of the processes of this home.
    pub fn env(&self) -> &[(OsString, OsString)] {
        &self.env
    }

    /// `deck <args>`, with the home's environment and stdin on `/dev/null`.
    pub fn deck_command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_deck"));
        cmd.args(args)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null());
        cmd
    }

    /// Runs `deck <args>` to the end.
    pub fn run_deck(&self, args: &[&str]) -> Output {
        self.deck_command(args).output().expect("run deck")
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        // Without its `DECK_HOME`, `kill-server` would reach the user's own daemon.
        if !self.owner || !self.env.iter().any(|(k, _)| k == "DECK_HOME") {
            return;
        }
        let _ = self.deck_command(&["kill-server"]).output();
    }
}

/// True while some process holds the lock file.
pub fn lock_held(path: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    matches!(file.try_lock(), Err(TryLockError::WouldBlock))
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Waits until `done` holds; panics with `what` after `limit`.
pub fn wait_until(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(POLL);
    }
}

/// Whether the terminal is in canonical (cooked) mode or not (raw).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtyMode {
    Cooked,
    Raw,
}

/// One terminal of a grid of several, as the screen shows it: its title row and the cells of
/// its screen under it (its inner rect). See [`Harness::tiles`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// The terminal's place in its panel, from 1: the number in its title row.
    pub number: usize,
    /// The title row: its row, its first column and its width, which is the width of the
    /// terminal's block (the gap columns after it are not part of it).
    pub row: usize,
    pub col: usize,
    pub width: usize,
    /// The rows of the block under the title row.
    pub height: usize,
    /// The padding inside the block, `(columns on either side, rows above and below)`:
    /// `(2, 1)` on the default `padding = true`, `(0, 0)` with `padding = false` (the
    /// harness's default, see [`Home::with`]).
    pub pad: (usize, usize),
    /// Whether it is the focused terminal: its name is bold.
    pub focused: bool,
    /// The title row's text from its number on, without the blanks or the rule at its end.
    pub title: String,
}

impl Tile {
    /// The title row's cells: `(row, first column, width)`.
    pub fn title_row(&self) -> (usize, usize, usize) {
        (self.row, self.col, self.width)
    }

    /// The inner rect, the cells of the terminal's screen: `(first row, first column,
    /// columns, rows)`, the block under its title row without the padding. The PTY has this
    /// many columns and rows.
    pub fn inner(&self) -> (usize, usize, usize, usize) {
        let (x, y) = self.pad;
        (
            self.row + 1 + y,
            self.col + x,
            self.width.saturating_sub(2 * x),
            self.height.saturating_sub(2 * y),
        )
    }

    /// The window cell `(row, col)` of the cell at `row`, `col` of the terminal's screen.
    pub fn at(&self, row: usize, col: usize) -> (usize, usize) {
        let (top, left, _, _) = self.inner();
        (top + row, left + col)
    }

    /// The first of the two gap columns after the terminal, the one the bordered look draws
    /// its line in, when it has a neighbour on its right in a window `columns` wide (the
    /// right-most terminal ends at the window's right edge).
    pub fn gap(&self, columns: usize) -> Option<usize> {
        (self.col + self.width < columns).then_some(self.col + self.width)
    }
}

/// The level of a toast, told by the colour of its bars: `warning` (yellow) and `error`
/// (red) as the default theme has them, and `info` for any other colour, since its bars are
/// in `accent`. A test that makes the accent red or yellow reads the bar's cell instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastLevel {
    Info,
    Warning,
    Error,
}

/// A toast on the mirrored screen (see [`Harness::toasts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// The row of its top and the column of its left bar.
    pub row: usize,
    pub col: usize,
    /// Its columns, the two bars included, and its rows, the two blank ones included.
    pub width: usize,
    pub height: usize,
    pub level: ToastLevel,
    /// The rows of its text, as they are drawn.
    pub lines: Vec<String>,
}

impl Toast {
    /// Its text: its rows joined with a blank, as it was before it was wrapped.
    pub fn text(&self) -> String {
        self.lines.join(" ")
    }
}

/// A row of a list dialog on the mirrored screen (see [`Harness::list`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRow {
    /// Its row on the screen and the column of its label's first cell.
    pub row: usize,
    pub col: usize,
    pub label: String,
    /// What is at its right; empty for none.
    pub detail: String,
    /// It is the selected row: it has the accent bar in the filled look, and is reversed in
    /// the bordered one.
    pub selected: bool,
    /// It has the mark before its label (the session picker's `●`).
    pub marked: bool,
}

/// A list dialog on the mirrored screen (see [`Harness::list`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListView {
    /// The header's left side: the search field's placeholder or query, or the title.
    pub header: String,
    /// The header's row, the list's first row and the row of the band's actions.
    pub header_row: usize,
    pub first_row: usize,
    pub band_row: usize,
    /// The dialog's first column and the first column of its text.
    pub col: usize,
    pub text_col: usize,
    /// The group headings shown, each as its text (`Claude Code 2`).
    pub headings: Vec<(usize, String)>,
    pub rows: Vec<ListRow>,
    /// The lines that are neither: `loading…`, `no sessions`, an error.
    pub notes: Vec<String>,
    /// The band's actions row, as text.
    pub band: String,
}

impl ListView {
    /// The row whose label holds `label`.
    pub fn row(&self, label: &str) -> Option<&ListRow> {
        self.rows.iter().find(|r| r.label.contains(label))
    }

    /// The selected row.
    pub fn selected(&self) -> Option<&ListRow> {
        self.rows.iter().find(|r| r.selected)
    }

    /// The labels of the rows, top to bottom.
    pub fn labels(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.label.as_str()).collect()
    }

    /// The heading that holds `text`, and its row on the screen.
    pub fn heading(&self, text: &str) -> Option<(usize, &str)> {
        self.headings
            .iter()
            .find(|(_, h)| h.contains(text))
            .map(|(row, h)| (*row, h.as_str()))
    }

    /// The column of the first cell of the band's action `label` (`rename`).
    pub fn action(&self, label: &str) -> Option<usize> {
        let cells: Vec<char> = self.band.chars().collect();
        let wanted: Vec<char> = format!("{label} ").chars().collect();
        cells
            .windows(wanted.len())
            .position(|w| w == wanted)
            .map(|at| self.text_col + at)
    }
}

/// One cell of the mirrored screen.
#[derive(Debug, Clone, PartialEq)]
pub struct CellView {
    pub ch: char,
    /// The combining characters after `ch` (a placeholder's diacritics).
    pub zerowidth: Vec<char>,
    pub fg: Color,
    pub bg: Color,
    pub flags: Flags,
    /// The colour of the underline (SGR 58), if one was set.
    pub underline_color: Option<Color>,
}

/// The kind of underline of a cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Underline {
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

impl CellView {
    /// The base character and its combining marks.
    pub fn grapheme(&self) -> String {
        std::iter::once(self.ch)
            .chain(self.zerowidth.iter().copied())
            .collect()
    }

    /// The kind of underline, if the cell has one.
    pub fn underline_kind(&self) -> Option<Underline> {
        [
            (Flags::UNDERLINE, Underline::Single),
            (Flags::DOUBLE_UNDERLINE, Underline::Double),
            (Flags::UNDERCURL, Underline::Curly),
            (Flags::DOTTED_UNDERLINE, Underline::Dotted),
            (Flags::DASHED_UNDERLINE, Underline::Dashed),
        ]
        .into_iter()
        .find(|(flag, _)| self.flags.contains(*flag))
        .map(|(_, kind)| kind)
    }

    pub fn bold(&self) -> bool {
        self.flags.contains(Flags::BOLD)
    }

    pub fn italic(&self) -> bool {
        self.flags.contains(Flags::ITALIC)
    }

    pub fn underline(&self) -> bool {
        self.flags.intersects(Flags::ALL_UNDERLINES)
    }

    pub fn inverse(&self) -> bool {
        self.flags.contains(Flags::INVERSE)
    }
}

#[derive(Clone, Default)]
struct Listener(Arc<Mutex<Vec<Event>>>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        lock(&self.0).push(event);
    }
}

struct Size {
    cols: usize,
    rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

struct Mirror {
    term: Term<Listener>,
    raw: Vec<u8>,
    eof: bool,
}

type Writer = Arc<Mutex<Box<dyn Write + Send>>>;

/// The screen of the harness's terminal, as a watch's test sees it.
pub struct Screen<'a> {
    term: &'a Term<Listener>,
}

impl Screen<'_> {
    /// The character at `row`, `col`.
    pub fn char_at(&self, row: usize, col: usize) -> char {
        let line = Line(i32::try_from(row).unwrap_or(i32::MAX));
        self.term.grid()[line][Column(col)].c
    }

    /// One row of the screen as text, trailing spaces removed.
    pub fn row_text(&self, row: usize) -> String {
        let line = Line(i32::try_from(row).unwrap_or(i32::MAX));
        let grid = self.term.grid();
        let text: String = (0..self.term.columns())
            .map(|col| &grid[line][Column(col)])
            .filter(|cell| !cell.flags.contains(Flags::WIDE_CHAR_SPACER))
            .map(|cell| cell.c)
            .collect();
        text.trim_end().to_string()
    }

    /// The cursor's row.
    pub fn cursor_row(&self) -> usize {
        usize::try_from(self.term.grid().cursor.point.line.0).unwrap_or(0)
    }
}

/// When a watch fired, both instants taken in the PTY reader thread right after `read`
/// returned, so the polling period of the test thread is not in them.
#[derive(Debug, Clone, Copy)]
pub struct Seen {
    /// The first bytes that arrived after the watch was armed, whatever they were.
    pub first_output: Instant,
    /// The bytes after which the watched condition held.
    pub shown: Instant,
}

struct Watch {
    when: Box<dyn Fn(&Screen<'_>) -> bool + Send>,
    first_output: Option<Instant>,
    tx: Sender<Seen>,
}

/// Per switch to the alternate screen: when it arrived and when a `$` first showed after it.
type ScreenEntries = Vec<(Instant, Option<Instant>)>;

type WatchSlot = Arc<Mutex<Option<Watch>>>;

/// The receiving end of [`Harness::watch`] and [`Harness::watch_cell`].
pub struct CellWatch(Receiver<Seen>);

impl CellWatch {
    /// Waits up to `limit` for the condition; `None` when it did not hold in time.
    pub fn wait(&self, limit: Duration) -> Option<Seen> {
        self.0.recv_timeout(limit).ok()
    }
}

/// How the harness's terminal answers a program's OSC 10/11 colour queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorAnswers {
    /// Light grey on black.
    Default,
    /// This foreground and background, as 8-bit channels.
    Fixed((u8, u8, u8), (u8, u8, u8)),
    /// No answer to the colour queries (the device attributes are answered).
    Silent,
    /// No answer to anything: the colour queries and the device attributes.
    Mute,
}

/// Builds a [`Harness`] with extra config keys and environment variables.
#[derive(Debug)]
pub struct Builder {
    size: (u16, u16),
    config: Vec<(String, String)>,
    env: Vec<(String, Option<String>)>,
    colors: ColorAnswers,
    cell_px: (u16, u16),
    xtversion: Option<String>,
    kitty_keyboard: bool,
    start_in: Option<String>,
}

impl Builder {
    /// Starts the program in `rel`, a directory made under the temp home, instead of the
    /// home itself: the directory picker of a new space then lists the test's own tree.
    pub fn start_in(mut self, rel: &str) -> Self {
        self.start_in = Some(rel.into());
        self
    }

    /// Sets a top-level config key; the value is a TOML literal, e.g. `"\"zsh\""`.
    pub fn config(mut self, key: &str, value: &str) -> Self {
        self.config.push((key.into(), value.into()));
        self
    }

    /// Leaves a config key out, so the program's default applies (the harness writes
    /// `shell_args = []` otherwise).
    pub fn config_unset(self, key: &str) -> Self {
        self.config(key, UNSET)
    }

    pub fn env(mut self, key: &str, value: &str) -> Self {
        self.env.push((key.into(), Some(value.into())));
        self
    }

    pub fn env_remove(mut self, key: &str) -> Self {
        self.env.push((key.into(), None));
        self
    }

    /// Makes the terminal answer colour queries with these colours.
    pub fn colors(mut self, fg: (u8, u8, u8), bg: (u8, u8, u8)) -> Self {
        self.colors = ColorAnswers::Fixed(fg, bg);
        self
    }

    /// Gives the PTY a pixel size: every cell is `width` by `height` pixels (0 by default,
    /// like a terminal that does not report one).
    pub fn cell_px(mut self, width: u16, height: u16) -> Self {
        self.cell_px = (width, height);
        self
    }

    /// Makes the outer terminal one that speaks the kitty graphics protocol, in the way
    /// the client detects: Ghostty's `TERM`, 24-bit colour and a cell of 8×16 pixels unless
    /// [`Builder::cell_px`] says otherwise.
    pub fn kitty(mut self) -> Self {
        self.env.push(("TERM".into(), Some("xterm-ghostty".into())));
        if self.cell_px == (0, 0) {
            self.cell_px = (8, 16);
        }
        self
    }

    /// Makes the terminal answer XTVERSION (`CSI > 0 q`) with this name, like Ghostty
    /// (`ghostty 1.2.0`); by default it does not answer.
    pub fn xtversion(mut self, name: &str) -> Self {
        self.xtversion = Some(name.into());
        self
    }

    /// Makes the outer terminal one that speaks the kitty keyboard protocol: it answers
    /// the client's `CSI ? u` and keeps the flag stack the client pushes (see
    /// [`Harness::keyboard_flags`]). Off by default, like a terminal without it.
    pub fn kitty_keyboard(mut self) -> Self {
        self.kitty_keyboard = true;
        self
    }

    /// Makes the terminal answer nothing: no colours, no device attributes.
    pub fn mute(mut self) -> Self {
        self.colors = ColorAnswers::Mute;
        self
    }

    /// Makes the terminal ignore colour queries.
    pub fn silent_colors(mut self) -> Self {
        self.colors = ColorAnswers::Silent;
        self
    }

    pub fn deck(self) -> Harness {
        self.spawn(&[env!("CARGO_BIN_EXE_deck")])
    }

    /// The built `deck` on an existing home (its config and environment stay; this
    /// builder's are ignored).
    pub fn deck_in(self, home: Home) -> Harness {
        Harness::start(
            self.size,
            &[env!("CARGO_BIN_EXE_deck")],
            home,
            self.colors,
            self.cell_px,
            self.xtversion,
            self.kitty_keyboard,
        )
    }

    pub fn spawn(self, argv: &[&str]) -> Harness {
        let config: Vec<(&str, &str)> = self
            .config
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let env: Vec<(&str, Option<&str>)> = self
            .env
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_deref()))
            .collect();
        let mut home = Home::with(&config, &env);
        if let Some(rel) = &self.start_in {
            let dir = home.path().join(rel);
            fs::create_dir_all(&dir).expect("the start directory");
            home.start = Some(dir);
        }
        Harness::start(
            self.size,
            argv,
            home,
            self.colors,
            self.cell_px,
            self.xtversion,
            self.kitty_keyboard,
        )
    }
}

/// A program in a PTY of a fixed size, with its output mirrored in an emulator.
pub struct Harness {
    /// `None` after [`Harness::close_master`].
    master: Option<Box<dyn MasterPty + Send>>,
    child: Box<dyn Child + Send + Sync>,
    writer: Writer,
    /// Stops the PTY reader thread; see [`Harness::close_master`].
    stop_reader: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
    mirror: Arc<Mutex<Mirror>>,
    watch: WatchSlot,
    /// When the program was spawned, and for each switch to the alternate screen the
    /// instant it arrived and the instant a `$` first showed on the screen after it (both
    /// taken in the reader thread).
    spawned: Instant,
    marks: Arc<Mutex<ScreenEntries>>,
    /// Bytes the program wrote so far (all of them, whether or not `raw` keeps them).
    written: Arc<AtomicUsize>,
    size: (u16, u16),
    cell_px: (u16, u16),
    /// The background the harness tells deck, when it tells one: deck paints the gaps of
    /// the filled look in it, written as a colour.
    outer_bg: Option<(u8, u8, u8)>,
    // Last: the home stops the daemon after the child is gone.
    home: Home,
}

impl std::fmt::Debug for Harness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Harness")
            .field("size", &self.size)
            .field("home", &self.home)
            .finish_non_exhaustive()
    }
}

impl Harness {
    pub fn builder(size: (u16, u16)) -> Builder {
        Builder {
            size,
            config: Vec::new(),
            env: Vec::new(),
            colors: ColorAnswers::Default,
            cell_px: (0, 0),
            xtversion: None,
            kitty_keyboard: false,
            start_in: None,
        }
    }

    /// The built `deck`, in a PTY of `size` (columns, rows).
    pub fn deck(size: (u16, u16)) -> Self {
        Self::builder(size).deck()
    }

    /// Any program; `argv[0]` is the program.
    pub fn spawn(size: (u16, u16), argv: &[&str]) -> Self {
        Self::builder(size).spawn(argv)
    }

    fn start(
        size: (u16, u16),
        argv: &[&str],
        home: Home,
        answers: ColorAnswers,
        cell_px: (u16, u16),
        xtversion: Option<String>,
        kitty_keyboard: bool,
    ) -> Self {
        let outer_bg = match &answers {
            ColorAnswers::Default => Some((0, 0, 0)),
            ColorAnswers::Fixed(_, bg) => Some(*bg),
            ColorAnswers::Silent | ColorAnswers::Mute => None,
        };
        // The system has a limited number of PTYs; a heavily parallel run can find them all
        // taken for a moment.
        let mut attempts = 0;
        let pty = loop {
            match native_pty_system().openpty(pty_size(size, cell_px)) {
                Ok(pty) => break pty,
                Err(e) if attempts >= 50 => panic!("open a PTY: {e}"),
                Err(_) => {
                    attempts += 1;
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        };
        let mut cmd = CommandBuilder::new(argv[0]);
        cmd.args(&argv[1..]);
        cmd.env_clear();
        for (k, v) in home.env() {
            cmd.env(k, v);
        }
        cmd.cwd(home.start_dir());
        let spawned = Instant::now();
        let child = pty.slave.spawn_command(cmd).expect("spawn the program");
        drop(pty.slave);

        // A terminal that names itself and has the Ghostty `TERM` also answers the graphics
        // query `OK`, as Ghostty does.
        let graphics_ok = xtversion.is_some()
            && home
                .env()
                .iter()
                .any(|(k, v)| k == "TERM" && v.to_string_lossy().contains("ghostty"));
        let events = Listener::default();
        let term = Term::new(
            Config {
                kitty_keyboard,
                ..Config::default()
            },
            &Size {
                cols: usize::from(size.0),
                rows: usize::from(size.1),
            },
            events.clone(),
        );
        let mirror = Arc::new(Mutex::new(Mirror {
            term,
            raw: Vec::new(),
            eof: false,
        }));
        let writer: Writer = Arc::new(Mutex::new(pty.master.take_writer().expect("PTY writer")));
        let mut reader = pty.master.try_clone_reader().expect("PTY reader");
        let master_fd = pty.master.as_raw_fd().expect("the PTY's descriptor");
        let stop_reader = Arc::new(AtomicBool::new(false));
        let watch: WatchSlot = Arc::new(Mutex::new(None));
        let marks = Arc::new(Mutex::new(Vec::new()));
        let written = Arc::new(AtomicUsize::new(0));
        let reader_thread = {
            let (mirror, writer) = (Arc::clone(&mirror), Arc::clone(&writer));
            let (watch, written) = (Arc::clone(&watch), Arc::clone(&written));
            let marks = Arc::clone(&marks);
            let stop = Arc::clone(&stop_reader);
            std::thread::spawn(move || {
                let mut parser: Processor = Processor::new();
                let mut buf = [0u8; 16 * 1024];
                loop {
                    // The master stays open until this thread is joined, so its descriptor
                    // number is safe to poll; a stop flag is looked at every 50 ms.
                    if stop.load(Ordering::Acquire) {
                        return;
                    }
                    if !sys::wait_readable(master_fd, 50) {
                        continue;
                    }
                    let n = match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    // Taken before anything else is done with the bytes.
                    let arrived = Instant::now();
                    written.fetch_add(n, Ordering::Relaxed);
                    {
                        let mut m = lock(&mirror);
                        m.raw.extend_from_slice(&buf[..n]);
                        parser.advance(&mut m.term, &buf[..n]);
                        {
                            let mut marks = lock(&marks);
                            if buf[..n].windows(8).any(|w| w == b"\x1b[?1049h") {
                                marks.push((arrived, None));
                            }
                            if let Some(last) = marks.last_mut()
                                && last.1.is_none()
                                && (0..m.term.screen_lines())
                                    .any(|r| Screen { term: &m.term }.row_text(r).contains('$'))
                            {
                                last.1 = Some(arrived);
                            }
                        }
                        let mut slot = lock(&watch);
                        if let Some(w) = slot.as_mut() {
                            let first_output = *w.first_output.get_or_insert(arrived);
                            if (w.when)(&Screen { term: &m.term }) {
                                let _ = w.tx.send(Seen {
                                    first_output,
                                    shown: arrived,
                                });
                                *slot = None;
                            }
                        }
                    }
                    // Answer the queries the program makes of its terminal.
                    let replies: Vec<String> = lock(&events.0)
                        .drain(..)
                        .filter_map(|event| match event {
                            Event::PtyWrite(text) => {
                                (answers != ColorAnswers::Mute).then_some(text)
                            }
                            Event::ColorRequest(index, format) => {
                                let (fg, bg) = match answers {
                                    ColorAnswers::Silent | ColorAnswers::Mute => return None,
                                    ColorAnswers::Default => ((0xcc, 0xcc, 0xcc), (0, 0, 0)),
                                    ColorAnswers::Fixed(fg, bg) => (fg, bg),
                                };
                                // The text colour (OSC 10) and the background (OSC 11). The
                                // 16 base colours (OSC 4) get no answer, like a terminal that
                                // does not tell them: the client falls back to xterm's.
                                let (r, g, b) = match index {
                                    256 => fg,
                                    257 => bg,
                                    _ => return None,
                                };
                                Some(format(Rgb { r, g, b }))
                            }
                            _ => None,
                        })
                        .collect();
                    let mut replies = replies;
                    if let Some(name) = &xtversion
                        && buf[..n]
                            .windows(4)
                            .any(|w| w == b"\x1b[>q" || w == b"\x1b[>0")
                    {
                        // A real terminal answers in order: XTVERSION before the DA1 that
                        // follows it in the client's query.
                        let at = replies
                            .iter()
                            .position(|r| r.starts_with("\x1b[?"))
                            .unwrap_or(replies.len());
                        replies.insert(at, format!("\x1bP>|{name}\x1b\\"));
                    }
                    if graphics_ok && buf[..n].windows(7).any(|w| w == b"\x1b_Gi=31") {
                        let at = replies
                            .iter()
                            .position(|r| r.starts_with("\x1b[?"))
                            .unwrap_or(replies.len());
                        replies.insert(at, "\x1b_Gi=31;OK\x1b\\".into());
                    }
                    for reply in replies {
                        let _ = lock(&writer).write_all(reply.as_bytes());
                    }
                }
                lock(&mirror).eof = true;
            })
        };
        Self {
            master: Some(pty.master),
            child,
            writer,
            stop_reader,
            reader: Some(reader_thread),
            mirror,
            watch,
            spawned,
            marks,
            written,
            size,
            outer_bg,
            cell_px,
            home,
        }
    }

    /// When the program was spawned.
    pub fn spawned_at(&self) -> Instant {
        self.spawned
    }

    /// Every switch to the alternate screen so far: when it arrived, and when a `$` first
    /// showed on the screen after it.
    pub fn screen_entries(&self) -> Vec<(Instant, Option<Instant>)> {
        lock(&self.marks).clone()
    }

    pub fn home(&self) -> &Home {
        &self.home
    }

    /// The pid of the program in the PTY.
    pub fn pid(&self) -> u32 {
        self.child.process_id().expect("the program's pid")
    }

    /// Sends `SIGTERM` to the program.
    pub fn terminate(&self) {
        sys::terminate(i32::try_from(self.pid()).expect("a pid"));
    }

    pub fn send_keys(&mut self, keys: &str) {
        self.send_bytes(keys.as_bytes());
    }

    pub fn send_bytes(&mut self, bytes: &[u8]) {
        let mut writer = lock(&self.writer);
        writer.write_all(bytes).expect("write to the PTY");
        writer.flush().expect("flush the PTY");
    }

    /// Writes `bytes` on a thread of its own; `false` when the write has not finished after
    /// `limit` (deck stopped reading its input), so the test fails instead of hanging.
    pub fn send_bytes_within(&mut self, bytes: &[u8], limit: Duration) -> bool {
        let writer = Arc::clone(&self.writer);
        let bytes = bytes.to_vec();
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut writer = lock(&writer);
            let written = writer.write_all(&bytes).and_then(|()| writer.flush());
            let _ = done.send(written.is_ok());
        });
        finished.recv_timeout(limit).unwrap_or(false)
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        self.size = (cols, rows);
        // The mirror stays locked until the PTY is resized too, so the reader never applies
        // output for the new size to the old grid.
        let mut mirror = lock(&self.mirror);
        mirror.term.resize(Size {
            cols: usize::from(cols),
            rows: usize::from(rows),
        });
        self.master
            .as_ref()
            .expect("the PTY is open")
            .resize(pty_size(self.size, self.cell_px))
            .expect("resize");
    }

    /// Waits until `text` is on the screen; panics with the screen after `limit`.
    pub fn wait_for_text(&self, text: &str, limit: Duration) {
        let deadline = Instant::now() + limit;
        while !self.screen_text().contains(text) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {text:?}; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// Waits until a row of the screen starts with `prefix`; unlike `wait_for_text`, this
    /// skips a command line that echoes the text. A prompt before the text is allowed: a
    /// line typed before the shell printed its prompt has its output on the prompt's row,
    /// which starts wherever the last command left the cursor. In deck, a panel's only
    /// terminal starts after the gap beside the sidebar ([`PAD`]): the row may start with it.
    pub fn wait_for_row_start(&self, prefix: &str, limit: Duration) {
        let deadline = Instant::now() + limit;
        let starts = |r: &str| {
            let r = r.strip_prefix(PAD).unwrap_or(r);
            let after_prompt = r.trim_start().strip_prefix("$ ");
            r.starts_with(prefix) || after_prompt.is_some_and(|rest| rest.starts_with(prefix))
        };
        while !self.screen_text().lines().any(starts) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a row starting with {prefix:?}; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// Waits for the program to exit.
    pub fn wait_for_exit(&mut self, limit: Duration) -> ExitStatus {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for the program") {
                self.drain();
                return status;
            }
            assert!(
                Instant::now() < deadline,
                "the program did not exit; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// After the program exited: its last output may still be in the PTY. Waits for the
    /// end of the output, or until nothing came for 100 ms (another process can hold the
    /// PTY open), at most 2 s.
    fn drain(&self) {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut len = lock(&self.mirror).raw.len();
        let mut quiet_since = Instant::now();
        while Instant::now() < deadline {
            let m = lock(&self.mirror);
            if m.eof {
                return;
            }
            if m.raw.len() != len {
                len = m.raw.len();
                quiet_since = Instant::now();
            } else if quiet_since.elapsed() >= Duration::from_millis(100) {
                return;
            }
            drop(m);
            std::thread::sleep(POLL);
        }
    }

    /// The screen, one line per row, trailing spaces removed.
    pub fn screen_text(&self) -> String {
        let mirror = lock(&self.mirror);
        let grid = mirror.term.grid();
        let mut lines = Vec::new();
        for row in 0..mirror.term.screen_lines() {
            let mut line = String::new();
            for col in 0..mirror.term.columns() {
                let cell = &grid[Line(i32::try_from(row).unwrap_or(i32::MAX))][Column(col)];
                if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    line.push(cell.c);
                }
            }
            lines.push(line.trim_end().to_string());
        }
        lines.join("\n")
    }

    /// The scrollback and the screen, one line per row, trailing spaces removed, and the
    /// empty rows at the end dropped: what `deck capture --history` prints for the other side.
    pub fn history_text(&self) -> String {
        let mirror = lock(&self.mirror);
        let grid = mirror.term.grid();
        let top = grid.topmost_line().0;
        let bottom = i32::try_from(mirror.term.screen_lines()).unwrap_or(i32::MAX);
        let mut lines = Vec::new();
        for row in top..bottom {
            let mut line = String::new();
            for col in 0..mirror.term.columns() {
                let cell = &grid[Line(row)][Column(col)];
                if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    line.push(cell.c);
                    line.extend(cell.zerowidth().into_iter().flatten());
                }
            }
            lines.push(line.trim_end().to_string());
        }
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines.join("\n")
    }

    /// Whether `color` is the terminal's background: its default, or (in the filled look,
    /// which paints the gaps with it) the background the harness told deck, as RGB.
    pub fn is_background(&self, color: Color) -> bool {
        color == Color::Named(NamedColor::Background)
            || self
                .outer_bg
                .is_some_and(|(r, g, b)| color == Color::Spec(Rgb { r, g, b }))
    }

    /// Whether a shell's prompt (`$`) is in the first column of the terminal's screen, on any
    /// row: after the sidebar's separator column and the two gap columns (see
    /// [`Harness::panel_row_starts`]).
    pub fn shell_ready(&self) -> bool {
        self.panel_row_starts("$")
    }

    /// Whether `text` is at the start of the terminal's screen on some row of the panel
    /// area: after the sidebar's separator column (`│`, or in the filled look a blank cell
    /// with the sidebar's shade) and the two gap columns beside the sidebar (blanks on the
    /// terminal's background, [`Harness::is_background`]). What the bordered look's tests wrote as `│text`
    /// before the gaps.
    pub fn panel_row_starts(&self, text: &str) -> bool {
        let want: Vec<char> = text.chars().collect();
        let mirror = lock(&self.mirror);
        let grid = mirror.term.grid();
        let columns = mirror.term.columns();
        (0..mirror.term.screen_lines()).any(|row| {
            let line = &grid[Line(i32::try_from(row).unwrap_or(i32::MAX))];
            (3..columns.saturating_sub(want.len()) + 1).any(|col| {
                let edge = &line[Column(col - 3)];
                let gap = [&line[Column(col - 2)], &line[Column(col - 1)]];
                let after_edge = (edge.c == '│' || (edge.c == ' ' && !self.is_background(edge.bg)))
                    && gap.iter().all(|c| c.c == ' ' && self.is_background(c.bg));
                after_edge
                    && want
                        .iter()
                        .enumerate()
                        .all(|(i, ch)| line[Column(col + i)].c == *ch)
            })
        })
    }

    /// Waits for [`Harness::panel_row_starts`].
    pub fn wait_for_panel_row(&self, text: &str, limit: Duration) {
        let deadline = Instant::now() + limit;
        while !self.panel_row_starts(text) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {text:?} at the start of the panel area; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// Waits for [`Harness::shell_ready`].
    pub fn wait_for_shell(&self, limit: Duration) {
        let deadline = Instant::now() + limit;
        while !self.shell_ready() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a shell prompt after the sidebar; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// The column of the sidebar's separator on `row`, read from the row's first cell on the
    /// terminal's background ([`Harness::is_background`]) (a program that colours the first cell of the panel
    /// area hides it):
    ///
    /// - the filled look: the separator is the last cell of the sidebar's shade, blank or
    ///   with its line, so it is the column before that cell;
    /// - the bordered look with a `sidebar_bg`, or on a hovered or coloured-band row: the
    ///   separator's line (`│`, or `┃` while dragged) is that cell itself. A line there is
    ///   the separator's only when the top row has one in the same column: the box of a
    ///   grid's terminal starts with a corner;
    /// - the bordered look on the default background, where that cell is column 0: the
    ///   first line of the row.
    pub fn separator_column(&self, row: usize) -> Option<usize> {
        let is_line = |ch: char| ch == '│' || ch == '┃';
        let mirror = lock(&self.mirror);
        let grid = mirror.term.grid();
        let line = &grid[Line(i32::try_from(row).unwrap_or(i32::MAX))];
        let columns = mirror.term.columns();
        let first = (0..columns).find(|col| self.is_background(line[Column(*col)].bg))?;
        if first == 0 {
            return (0..columns).find(|col| is_line(line[Column(*col)].c));
        }
        let top = &grid[Line(0)];
        if is_line(line[Column(first)].c) && is_line(top[Column(first)].c) {
            Some(first)
        } else {
            Some(first - 1)
        }
    }

    /// Whether the sidebar row `row` is the selected one: the active panel's row outside
    /// sidebar focus. In the filled look (the harness's default) it has the accent bar in
    /// its first cell; in the bordered look ([`Builder::silent_colors`]) it is the band,
    /// reversed with the default colours.
    pub fn is_active_row(&self, row: usize) -> bool {
        let first = self.cell(row, 0);
        first.ch == '┃' || first.inverse()
    }

    /// Every row of the screen as text, trailing spaces removed, with the texts the two
    /// looks share: the filled look's bar in the first cell of a selected sidebar row (a
    /// `┃` on a shaded background) is given back as the blank it covers, so a prefix such
    /// as `" ❯  sh"` holds in both looks. The bar itself is asserted through
    /// [`Harness::is_active_row`] and [`Harness::cell`]. Unlike `screen_text().lines()`, a
    /// blank last row is not dropped.
    pub fn rows(&self) -> Vec<String> {
        let default_bg = Color::Named(NamedColor::Background);
        self.screen_text()
            .split('\n')
            .enumerate()
            .map(|(y, r)| match r.strip_prefix('┃') {
                Some(rest) if self.cell(y, 0).bg != default_bg => format!(" {rest}"),
                _ => r.to_string(),
            })
            .collect()
    }

    /// The sidebar rows that are selected ([`Harness::is_active_row`]), as
    /// [`Harness::rows`] gives them.
    pub fn active_rows(&self) -> Vec<String> {
        self.rows()
            .into_iter()
            .enumerate()
            .filter(|(y, _)| self.is_active_row(*y))
            .map(|(_, r)| r)
            .collect()
    }

    /// Waits for a selected row that starts with `prefix` (see [`Harness::active_rows`]).
    pub fn wait_for_active_row(&self, prefix: &str, limit: Duration) {
        let deadline = Instant::now() + limit;
        loop {
            let screen = self.screen_text();
            if self.active_rows().iter().any(|r| r.starts_with(prefix)) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the band on a row starting with {prefix:?}; the screen is:\n{screen}"
            );
            std::thread::sleep(POLL);
        }
    }

    pub fn cell(&self, row: usize, col: usize) -> CellView {
        let mirror = lock(&self.mirror);
        let cell = &mirror.term.grid()[Line(i32::try_from(row).expect("row"))][Column(col)];
        CellView {
            ch: cell.c,
            zerowidth: cell.zerowidth().map(<[char]>::to_vec).unwrap_or_default(),
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags,
            underline_color: cell.underline_color(),
        }
    }

    /// Every row of the screen as its cells' characters, so an index is a column (the
    /// second cell of a wide character is there, as a blank).
    fn cell_rows(&self) -> Vec<Vec<char>> {
        let mirror = lock(&self.mirror);
        let grid = mirror.term.grid();
        (0..mirror.term.screen_lines())
            .map(|row| {
                let line = &grid[Line(i32::try_from(row).unwrap_or(i32::MAX))];
                (0..mirror.term.columns())
                    .map(|col| line[Column(col)].c)
                    .collect()
            })
            .collect()
    }

    /// The row and column of the title of a dialog titled `title`, when one is open: the
    /// header row of a dialog has its title at the left and `esc` at the right, with blanks
    /// between them, in both looks.
    pub fn dialog(&self, title: &str) -> Option<(usize, usize)> {
        let title: Vec<char> = title.chars().collect();
        self.cell_rows().iter().enumerate().find_map(|(y, row)| {
            let x = row.windows(title.len()).position(|w| w == title)?;
            let rest: String = row.get(x + title.len()..)?.iter().collect();
            let header = rest.starts_with(' ') && rest.trim_start().starts_with("esc");
            (x > 0 && row.get(x - 1) == Some(&' ') && header).then_some((y, x))
        })
    }

    /// Waits for a dialog titled `title` ([`Harness::dialog`]) and gives its title's row and
    /// column; panics with the screen after `limit`.
    pub fn wait_for_dialog(&self, title: &str, limit: Duration) -> (usize, usize) {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(at) = self.dialog(title) {
                return at;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for the dialog {title:?}; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// Waits until no dialog titled `title` is open.
    pub fn wait_for_no_dialog(&self, title: &str, limit: Duration) {
        wait_until(&format!("the dialog {title:?} to close"), limit, || {
            self.dialog(title).is_none()
        });
    }

    /// The row and column of the first letter of a dialog's button `label`: the lowest place
    /// on the screen where the label has a blank before it and two blanks (its padding and
    /// what follows a button) after it.
    pub fn dialog_button(&self, label: &str) -> Option<(usize, usize)> {
        let wanted: Vec<char> = format!(" {label}  ").chars().collect();
        let rows = self.cell_rows();
        rows.iter().enumerate().rev().find_map(|(y, row)| {
            let x = row.windows(wanted.len()).rposition(|w| w == wanted)?;
            Some((y, x + 1))
        })
    }

    /// Whether a dialog's button `label` is the active one: it is filled in the filled look
    /// (its background is not the dialog's, which the cell before its padding has) and
    /// reversed in the bordered look.
    pub fn button_is_active(&self, label: &str) -> bool {
        self.dialog_button(label).is_some_and(|(row, col)| {
            let cell = self.cell(row, col);
            cell.inverse() || (col >= 2 && cell.bg != self.cell(row, col - 2).bg)
        })
    }

    /// Whether a one-line input shows `value` in its field with its cursor right after it:
    /// the text, not reversed, after a blank, and then the reversed cell of the cursor.
    pub fn field_shows(&self, value: &str) -> bool {
        let wanted: Vec<char> = format!(" {value}").chars().collect();
        assert!(!value.is_empty(), "an empty field has no text to find");
        self.cell_rows().iter().enumerate().any(|(y, row)| {
            row.windows(wanted.len())
                .enumerate()
                .filter(|(_, w)| *w == wanted)
                .any(|(x, _)| {
                    let end = x + wanted.len();
                    end < row.len()
                        && self.cell(y, end).inverse()
                        && (x + 1..end).all(|col| !self.cell(y, col).inverse())
                })
        })
    }

    /// Waits until a one-line input shows `value` ([`Harness::field_shows`]).
    pub fn wait_for_field(&self, value: &str, limit: Duration) {
        let deadline = Instant::now() + limit;
        while !self.field_shows(value) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a field with {value:?}; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// The terminals of the grid on screen, by number: empty for a panel with one terminal,
    /// which has no title row. A title row is found by its cells, the same in both looks:
    /// the bar, a blank or the rule, a blank, the number, a blank, the icon's two cells, a
    /// blank and the name, on a shaded background (the filled look) or starting with the
    /// rule (the bordered look).
    pub fn tiles(&self) -> Vec<Tile> {
        let pad = self.padding();
        let mirror = lock(&self.mirror);
        let grid = mirror.term.grid();
        let (lines, columns) = (mirror.term.screen_lines(), mirror.term.columns());
        let cell = |row: usize, col: usize| {
            &grid[Line(i32::try_from(row).unwrap_or(i32::MAX))][Column(col)]
        };
        let mut tiles = Vec::new();
        for row in 0..lines {
            for col in 0..columns {
                let first = cell(row, col);
                let (shaded, ruled) = (!self.is_background(first.bg), first.c == '─');
                let starts = matches!(first.c, '┃' | ' ' | '─') && (shaded || ruled);
                if !starts || col + 2 >= columns || cell(row, col + 1).c != ' ' {
                    continue;
                }
                let digits: String = (col + 2..columns)
                    .map(|x| cell(row, x).c)
                    .take_while(char::is_ascii_digit)
                    .collect();
                // The blank after the number, the icon's two cells, a blank, the name.
                let icon = col + 2 + digits.len() + 1;
                let name = icon + 3;
                let Ok(number) = digits.parse::<usize>() else {
                    continue;
                };
                if name >= columns
                    || cell(row, icon - 1).c != ' '
                    || cell(row, icon).c == ' '
                    || cell(row, name - 1).c != ' '
                    || cell(row, name).c == ' '
                {
                    continue;
                }
                // The row ends at the gap columns or the window's edge: the end of its shade,
                // or of its rule (a line, or the blank gap after its last `─`).
                let run = (col..columns)
                    .take_while(|&x| {
                        let c = cell(row, x);
                        if ruled {
                            !matches!(c.c, '│' | '┃')
                        } else {
                            c.bg == first.bg
                        }
                    })
                    .count();
                let width = if ruled {
                    (col..col + run)
                        .rposition(|x| cell(row, x).c == '─')
                        .map_or(run, |last| last + 1)
                } else {
                    run
                };
                let title: String = (col + 2..col + width).map(|x| cell(row, x).c).collect();
                tiles.push(Tile {
                    number,
                    row,
                    col,
                    width,
                    height: 0,
                    focused: cell(row, name).flags.contains(Flags::BOLD),
                    title: title.trim_end_matches([' ', '─']).to_string(),
                    pad,
                });
            }
        }
        // A terminal's screen goes down to the gap row above the next title row in its
        // column, else to the window's last row.
        let starts: Vec<(usize, usize)> = tiles.iter().map(|t| (t.row, t.col)).collect();
        for tile in &mut tiles {
            let below = starts
                .iter()
                .filter(|(row, col)| *col == tile.col && *row > tile.row)
                .map(|(row, _)| *row)
                .min()
                // The next title row less the gap row, or the row past the window's last.
                .unwrap_or(lines + 1);
            tile.height = below.saturating_sub(tile.row + 2);
        }
        tiles.sort_by_key(|t| t.number);
        tiles
    }

    /// The padding inside a terminal's block, `(columns on either side, rows above and
    /// below)`, from the config file: none with `padding = false`, else the default's.
    pub fn padding(&self) -> (usize, usize) {
        let config = fs::read_to_string(self.home().path().join("config.toml")).unwrap_or_default();
        let off = config
            .lines()
            .any(|l| l.split_whitespace().collect::<String>() == "padding=false");
        if off { (0, 0) } else { (2, 1) }
    }

    /// The terminal numbered `number` in the grid on screen (see [`Harness::tiles`]).
    pub fn tile(&self, number: usize) -> Option<Tile> {
        self.tiles().into_iter().find(|t| t.number == number)
    }

    /// Waits for the grid to show exactly `count` terminals, numbered 1 to `count`, and
    /// gives them back in order.
    pub fn wait_for_tiles(&self, count: usize, limit: Duration) -> Vec<Tile> {
        let deadline = Instant::now() + limit;
        loop {
            let tiles = self.tiles();
            if tiles.iter().map(|t| t.number).eq(1..=count) {
                return tiles;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a grid of {count} terminals; found {tiles:?}; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// The number of the focused terminal of the grid on screen: the one whose name is
    /// bold. `None` without a grid.
    pub fn focused_tile(&self) -> Option<usize> {
        let tiles = self.tiles();
        let mut focused = tiles.iter().filter(|t| t.focused);
        match (focused.next(), focused.next()) {
            (Some(tile), None) => Some(tile.number),
            _ => None,
        }
    }

    /// Waits until terminal `number` is the focused one of the grid on screen.
    pub fn wait_for_focused_tile(&self, number: usize, limit: Duration) {
        let deadline = Instant::now() + limit;
        while self.focused_tile() != Some(number) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for terminal {number} to be focused; the grid is {:?}; the screen is:\n{}",
                self.tiles(),
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// The text of `width` cells of `row` from `col`, one character per cell.
    pub fn text_at(&self, row: usize, col: usize, width: usize) -> String {
        self.cell_rows()
            .get(row)
            .map(|cells| cells.iter().skip(col).take(width).collect())
            .unwrap_or_default()
    }

    /// The toasts on screen, top first. A toast is found by its cells, the same in both
    /// looks: from row 1 down, a `┃` in the third column from the window's right edge and
    /// one at its left in a level's colour, with a blank row, the rows of its text and a
    /// blank row between them.
    pub fn toasts(&self) -> Vec<Toast> {
        let rows = self.cell_rows();
        let mut out = Vec::new();
        let mut y = 1;
        while let Some(toast) = self.toast_from(&rows, y) {
            y += toast.height;
            out.push(toast);
        }
        out
    }

    /// The toast whose top is on row `y`, if one is.
    fn toast_from(&self, rows: &[Vec<char>], y: usize) -> Option<Toast> {
        const BAR: char = '┃';
        let top = rows.get(y)?;
        let right = top.len().checked_sub(3)?;
        if top.get(right) != Some(&BAR) {
            return None;
        }
        let left = top.get(..right)?.iter().rposition(|c| *c == BAR)?;
        // An info toast's bars are in `accent`, which a test may set to any colour.
        let level = match self.cell(y, right).fg {
            Color::Indexed(3) | Color::Named(NamedColor::Yellow) => ToastLevel::Warning,
            Color::Indexed(1) | Color::Named(NamedColor::Red) => ToastLevel::Error,
            _ => ToastLevel::Info,
        };
        // What is between the bars of a row, when the row has both.
        let inner = |row: usize| -> Option<String> {
            let cells = rows.get(row)?;
            let bars = cells.get(left) == Some(&BAR) && cells.get(right) == Some(&BAR);
            let text: String = cells.get(left + 1..right)?.iter().collect();
            bars.then(|| text.trim().to_string())
        };
        if !inner(y)?.is_empty() {
            return None;
        }
        let mut lines = Vec::new();
        let mut end = y + 1;
        loop {
            let text = inner(end)?;
            end += 1;
            if text.is_empty() {
                break;
            }
            lines.push(text);
        }
        (!lines.is_empty()).then_some(Toast {
            row: y,
            col: left,
            width: right - left + 1,
            height: end - y,
            level,
            lines,
        })
    }

    /// The toast on screen whose text holds `text` (see [`Toast::text`]).
    pub fn toast(&self, text: &str) -> Option<Toast> {
        self.toasts().into_iter().find(|t| t.text().contains(text))
    }

    /// Waits for a toast whose text holds `text` ([`Harness::toast`]) and gives it; panics
    /// with the screen after `limit`.
    pub fn wait_for_toast(&self, text: &str, limit: Duration) -> Toast {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(toast) = self.toast(text) {
                return toast;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a toast with {text:?}; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// Waits until no toast holds `text`.
    pub fn wait_for_no_toast(&self, text: &str, limit: Duration) {
        wait_until(&format!("the toast {text:?} to go"), limit, || {
            self.toast(text).is_none()
        });
    }

    /// The list dialog on screen (the session picker, the restore dialog, the command
    /// palette), when one is open. It is found by its cells, the same in both looks: a
    /// `large` dialog (88 columns, or the window less 2) or a `medium` one (60) is centred,
    /// so its `esc` is at a known column; under the header and a blank row come the list's
    /// lines, up to the blank row before the band or the dialog's end (two blank rows in the
    /// filled look, a blank row and a rule or the bottom line in the bordered one). A heading
    /// is bold; a row's
    /// label is in the terminal's text colour; any other line is a note (the palette's fixed
    /// keys among them). A row's detail is what follows the last two blanks of its text, so
    /// a label with two blanks in a row is not told from one with a detail.
    ///
    /// Do not read it while a confirmation or a one-line input is open over it: that
    /// dialog covers part of the list.
    pub fn list(&self) -> Option<ListView> {
        [88, 60].into_iter().find_map(|width| self.list_of(width))
    }

    /// [`Harness::list`] for a dialog `width` columns wide before the window narrows it.
    fn list_of(&self, width: usize) -> Option<ListView> {
        let rows = self.cell_rows();
        let cols = rows.first()?.len();
        let width = cols.checked_sub(2)?.min(width);
        let col = (cols - width) / 2;
        let (text_col, right) = (col + 4, col + width - 4);
        let text = |y: usize, from: usize, to: usize| -> String {
            rows.get(y)
                .and_then(|r| r.get(from..to))
                .map(|cells| cells.iter().collect())
                .unwrap_or_default()
        };
        let header_row = (0..rows.len()).find(|y| {
            text(*y, right - 4, right) == " esc" && text(*y, right, right + 3).trim().is_empty()
        })?;
        let first_row = header_row + 2;
        let blank = |y: usize| text(y, text_col, right).trim().is_empty();
        // The rule of the band, in any `border_style`.
        let rule = |y: usize| ["─", "━", "═"].contains(&text(y, text_col, text_col + 1).as_str());
        // A dialog without a band ends, in the bordered look, in its bottom line right
        // under the list.
        let end = (first_row..rows.len())
            .find(|y| rule(*y) || (blank(*y) && (blank(y + 1) || rule(y + 1))))?;
        let default_fg = Color::Named(NamedColor::Foreground);
        let mut view = ListView {
            header: text(header_row, text_col, right - 4).trim().to_string(),
            header_row,
            first_row,
            band_row: end + 2,
            col,
            text_col,
            headings: Vec::new(),
            rows: Vec::new(),
            notes: Vec::new(),
            band: text(end + 2, text_col, right),
        };
        for y in first_row..end {
            let line = text(y, text_col, right);
            let Some(indent) = line.chars().position(|c| c != ' ') else {
                continue;
            };
            // A heading with an icon starts with the icon: its name, three cells on, is bold.
            let named = line
                .chars()
                .skip(indent + 3)
                .position(|c| c != ' ')
                .map_or(indent, |at| indent + 3 + at);
            let first = self.cell(y, text_col + indent);
            if self.cell(y, text_col + named).bold() || first.bold() {
                let words: Vec<&str> = line.split_whitespace().collect();
                view.headings.push((y, words.join(" ")));
            } else if first.fg == default_fg {
                let trimmed = line.trim();
                // The label ends at the first run of blanks; the detail can hold runs of its
                // own (the restore dialog's directory and age columns).
                let (label, detail) = trimmed.split_once("  ").unwrap_or((trimmed, ""));
                view.rows.push(ListRow {
                    row: y,
                    col: text_col + indent,
                    label: label.trim().to_string(),
                    detail: detail.trim().to_string(),
                    selected: self.cell(y, col).ch == '┃' || first.inverse(),
                    marked: self.cell(y, text_col - 2).ch == '●',
                });
            } else {
                view.notes.push(line.trim().to_string());
            }
        }
        Some(view)
    }

    /// Waits for a list dialog ([`Harness::list`]) for which `done` holds, and gives it;
    /// panics with the screen after `limit`.
    pub fn wait_for_list(
        &self,
        what: &str,
        limit: Duration,
        done: impl Fn(&ListView) -> bool,
    ) -> ListView {
        let deadline = Instant::now() + limit;
        loop {
            if let Some(view) = self.list().filter(|view| done(view)) {
                return view;
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for a list dialog with {what}; the screen is:\n{}",
                self.screen_text()
            );
            std::thread::sleep(POLL);
        }
    }

    /// Waits for a row of a list dialog whose label holds `label`, and gives it.
    pub fn wait_for_list_row(&self, label: &str, limit: Duration) -> ListRow {
        let view = self.wait_for_list(&format!("the row {label:?}"), limit, |view| {
            view.row(label).is_some()
        });
        view.row(label).cloned().expect("the row was found")
    }

    /// Waits until the selected row of a list dialog is one whose label holds `label`.
    pub fn wait_for_selected_row(&self, label: &str, limit: Duration) -> ListRow {
        let view = self.wait_for_list(&format!("{label:?} selected"), limit, |view| {
            view.selected().is_some_and(|r| r.label.contains(label))
        });
        view.selected().cloned().expect("the row was found")
    }

    /// Waits until no list dialog is open.
    pub fn wait_for_no_list(&self, limit: Duration) {
        wait_until("the list dialog to close", limit, || self.list().is_none());
    }

    /// Moves the pointer, with no button held, to the cell at `row`, `col`.
    pub fn hover(&mut self, row: usize, col: usize) {
        self.send_keys(&format!("\x1b[<35;{};{}M", col + 1, row + 1));
    }

    /// A left click on the cell at `row`, `col`: the press and its release.
    pub fn click(&mut self, row: usize, col: usize) {
        self.send_keys(&format!("\x1b[<0;{};{}M", col + 1, row + 1));
        self.send_keys(&format!("\x1b[<0;{};{}m", col + 1, row + 1));
    }

    /// Arms a watch that fires on the first bytes after which `when` holds for the screen.
    /// The instants are taken in the PTY reader thread (see [`Seen`]); arm it before the
    /// keys that should cause the change. One watch at a time: a new one replaces the old.
    pub fn watch(&self, when: impl Fn(&Screen<'_>) -> bool + Send + 'static) -> CellWatch {
        let (tx, rx) = channel();
        *lock(&self.watch) = Some(Watch {
            when: Box::new(when),
            first_output: None,
            tx,
        });
        CellWatch(rx)
    }

    /// [`Harness::watch`] for the cell at `row`, `col` to show `ch`.
    pub fn watch_cell(&self, row: usize, col: usize, ch: char) -> CellWatch {
        self.watch(move |screen| screen.char_at(row, col) == ch)
    }

    /// How many bytes the program wrote to its terminal so far.
    pub fn output_bytes(&self) -> usize {
        self.written.load(Ordering::Relaxed)
    }

    /// The screen's size in columns and rows.
    pub fn size(&self) -> (u16, u16) {
        self.size
    }

    /// The cursor's row and column, and whether it is shown.
    pub fn cursor(&self) -> (usize, usize, bool) {
        let mirror = lock(&self.mirror);
        let point = mirror.term.grid().cursor.point;
        let row = usize::try_from(point.line.0).unwrap_or(0);
        let shown = mirror.term.mode().contains(TermMode::SHOW_CURSOR);
        (row, point.column.0, shown)
    }

    /// The cursor's shape and whether it blinks, as text (`"Beam blinking"`).
    pub fn cursor_style(&self) -> String {
        let style = lock(&self.mirror).term.cursor_style();
        format!(
            "{:?} {}",
            style.shape,
            if style.blinking { "blinking" } else { "steady" }
        )
    }

    /// The kitty keyboard flags in force on the screen now (1 disambiguate, 2 event types,
    /// 4 alternate keys, 8 all keys, 16 text), as the client pushed them; 0 without
    /// [`Builder::kitty_keyboard`].
    pub fn keyboard_flags(&self) -> u8 {
        let mode = *lock(&self.mirror).term.mode();
        [
            (TermMode::DISAMBIGUATE_ESC_CODES, 1),
            (TermMode::REPORT_EVENT_TYPES, 2),
            (TermMode::REPORT_ALTERNATE_KEYS, 4),
            (TermMode::REPORT_ALL_KEYS_AS_ESC, 8),
            (TermMode::REPORT_ASSOCIATED_TEXT, 16),
        ]
        .iter()
        .filter(|(flag, _)| mode.contains(*flag))
        .fold(0, |acc, (_, bit)| acc | bit)
    }

    /// Every byte the program wrote so far.
    pub fn raw_output(&self) -> Vec<u8> {
        lock(&self.mirror).raw.clone()
    }

    /// Cooked while the terminal is in canonical mode, raw otherwise.
    pub fn tty_mode(&self) -> TtyMode {
        let fd = self
            .master
            .as_ref()
            .expect("the PTY is open")
            .as_raw_fd()
            .expect("the PTY's descriptor");
        if sys::canonical(fd).expect("tcgetattr") {
            TtyMode::Cooked
        } else {
            TtyMode::Raw
        }
    }

    /// Closes the PTY master, as closing a terminal's tab does: the program's terminal hangs
    /// up. The PTY reader thread (which holds a clone of the master and the writer) is
    /// stopped and joined first, and then the harness's master and writer go. The child
    /// handle stays, for `pid` and `wait_for_exit`.
    pub fn close_master(&mut self) {
        self.stop_reader.store(true, Ordering::Release);
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        *lock(&self.writer) = Box::new(std::io::sink());
        self.master = None;
    }

    /// Runs `deck <args>` on this harness's `DECK_HOME`.
    pub fn run_deck(&self, args: &[&str]) -> Output {
        self.home.run_deck(args)
    }

    /// Writes `screen_text()` to `target/e2e-captures/<test>/<name>.txt` and returns the path.
    pub fn capture(&self, name: &str) -> PathBuf {
        let test = std::thread::current()
            .name()
            .filter(|n| *n != "main")
            .map_or_else(
                || {
                    std::env::current_exe()
                        .ok()
                        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                        .unwrap_or_else(|| "test".into())
                },
                str::to_string,
            )
            .replace("::", "__");
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("e2e-captures")
            .join(test);
        fs::create_dir_all(&dir).expect("capture directory");
        let path = dir.join(format!("{name}.txt"));
        // Written aside then renamed: another run of the same test (a second suite in this
        // checkout) may be reading it.
        let tmp = dir.join(format!("{name}.txt.{}.tmp", std::process::id()));
        fs::write(&tmp, self.screen_text() + "\n").expect("capture file");
        fs::rename(&tmp, &path).expect("capture file");
        path
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        // The reader keeps draining the PTY: an exiting program waits for its output to be read.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn pty_size((cols, rows): (u16, u16), (cw, ch): (u16, u16)) -> PtySize {
    PtySize {
        rows,
        cols,
        pixel_width: cols.saturating_mul(cw),
        pixel_height: rows.saturating_mul(ch),
    }
}
