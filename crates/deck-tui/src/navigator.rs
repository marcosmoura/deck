//! The directory picker of a new space, laid out as yazi: the parent folder, the current
//! folder with the highlight, and the folders inside the highlighted one, side by side.
//! Folders are listed off the input thread ([`crate::listing`]); keys never wait for a read.
//! The cells are those of `scr_navigator` in
//! `docs/specs/2026-12-06-uniform-tui/reference/mock.py`.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use deck_core::action::{Action as Act, MAX_NAME_LEN, default_project_name};
use deck_core::icons::Icon;
use deck_core::keys::{KeyCode, KeyEvent, KeyEventKind, Modifiers};
use deck_core::protocol::{ClientMsg, Request};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};

use crate::app::{App, Out};
use crate::dialog::{Frame, edit_text};
use crate::draw::{color, selection, truncate, width};
use crate::listing::{Folder, Folders, Listing, MAX_FOLDERS};
use crate::modal::{Editor, resolve_dir};
use crate::sidebar::{ICON_CELLS, icon_slot};
use crate::surface::Shade;

/// The dialog's title.
pub(crate) const TITLE: &str = "New space";
/// The dialog's widest, in columns.
const MAX_WIDTH: u16 = 100;
/// The list rows of the dialog, in a window that has them.
const MAX_ROWS: u16 = 14;
/// The list rows of the dialog at least.
const MIN_ROWS: u16 = 3;
/// The dialog's rows around its list: blank, header, blank, path, blank, then a blank row
/// and the band's three under the list.
const CHROME: u16 = 9;
/// The narrowest window the dialog is drawn in.
const MIN_COLS: u16 = 24;
/// Under this many window columns the parent column is left out.
const THREE_COLS: u16 = 70;
/// Under this many window columns only the current column shows.
const TWO_COLS: u16 = 50;
/// Columns between two columns.
const GAP: u16 = 2;
/// How long the highlight rests on a row before the inside column's read starts.
pub(crate) const REST: Duration = Duration::from_millis(100);
/// Lines the wheel scrolls a column a notch.
const WHEEL: isize = 3;
/// How long `not a directory` shows after `Enter` on a typed path.
pub(crate) const REFUSED: Duration = Duration::from_secs(4);
/// The band's actions while browsing, the filter and the recent list.
pub(crate) const ACTIONS: [(&str, &str); 7] = [
    ("create space", "enter"),
    ("open", "→"),
    ("up", "←"),
    ("filter", "/"),
    ("type a path", "tab"),
    ("recent", "ctrl+r"),
    ("hidden", "."),
];
/// The band's actions while a path is typed.
pub(crate) const TYPE_ACTIONS: [(&str, &str); 3] = [
    ("create space", "enter"),
    ("complete", "tab"),
    ("browse", "esc"),
];
/// The label before the filter's text on the path row.
const FILTER_LABEL: &str = "filter: ";
/// The path row's text in the recent list.
const RECENT_TITLE: &str = "Recent";
/// The refusal of a typed path that is not a directory.
pub(crate) const NOT_A_DIRECTORY: &str = "not a directory";

/// A column of the picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Col {
    /// The parent folder's folders, the current folder marked.
    Parent,
    /// The current folder's folders, with the highlight.
    Current,
    /// The highlighted folder's folders.
    Inside,
}

impl DirPicker {
    /// The first line `col` shows.
    pub(crate) fn offset(&self, col: Col) -> usize {
        let [parent, current, inside] = self.offsets;
        match col {
            Col::Parent => parent,
            Col::Current => current,
            Col::Inside => inside,
        }
    }

    fn offset_mut(&mut self, col: Col) -> &mut usize {
        let [parent, current, inside] = &mut self.offsets;
        match col {
            Col::Parent => parent,
            Col::Current => current,
            Col::Inside => inside,
        }
    }
}

/// What the picker is doing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    #[default]
    Browse,
    /// `/`: the filter of the current column is being typed.
    Filter,
    /// `Tab`: the path row is an input.
    Type(Typed),
    /// `Ctrl+r`: the current column lists the recent directories.
    Recent(Recent),
}

/// Where browsing was, to go back to it from a typed path or the recent list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Back {
    highlight: Option<OsString>,
    offsets: [usize; 3],
}

/// A typed path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Typed {
    pub editor: Editor,
    /// Since when `not a directory` shows; it goes after [`REFUSED`].
    pub refused: Option<Instant>,
    /// `Enter` asked to create the space in this directory, and whether it is one is still
    /// being read.
    pub pending: Option<PathBuf>,
    back: Back,
}

/// The recent directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Recent {
    /// The daemon's answer, as rows whose names are the full paths; `None` until it comes.
    pub roots: Option<Vec<Folder>>,
    back: Back,
}

/// What the current column's folders must match: a filter's text anywhere in the name, or
/// a typed path's last segment at its start, both ignoring case.
enum Match {
    Contains(String),
    Prefix(String),
}

impl Match {
    fn accepts(&self, folder: &Folder) -> bool {
        let label = folder.label.to_lowercase();
        match self {
            Self::Contains(text) => label.contains(text.as_str()),
            Self::Prefix(text) => label.starts_with(text.as_str()),
        }
    }
}

/// A typed path's text split at its last `/`: the folder part, with the `/`, and the last
/// segment.
fn split_typed(text: &str) -> (&str, &str) {
    match text.rfind('/') {
        Some(at) => text.split_at(at + 1),
        None => ("", text),
    }
}

/// The longest start the labels share, ignoring case, in the first one's characters.
fn common_prefix(labels: &[&str]) -> String {
    let Some((first, rest)) = labels.split_first() else {
        return String::new();
    };
    let mut out = String::new();
    for (i, c) in first.chars().enumerate() {
        let lower: String = c.to_lowercase().collect();
        let same = rest.iter().all(|l| {
            l.chars()
                .nth(i)
                .is_some_and(|d| d.to_lowercase().collect::<String>() == lower)
        });
        if !same {
            break;
        }
        out.push(c);
    }
    out
}

/// The open directory picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirPicker {
    /// The current folder.
    pub(crate) cwd: PathBuf,
    /// The highlighted folder's name; `None` until the current folder's first folder is
    /// known, or in a folder with none.
    pub(crate) highlight: Option<OsString>,
    /// Folders whose names start with `.` show.
    pub(crate) hidden: bool,
    /// The listings that came, by folder; `Err` for a folder that cannot be read.
    pub(crate) listings: HashMap<PathBuf, Result<Folders, ()>>,
    /// The folders whose listing is a first answer, its last one still to come.
    pub(crate) partial: HashSet<PathBuf>,
    /// The first line each column shows.
    pub(crate) offsets: [usize; 3],
    /// Since when the highlight rests where it is; `None` until the event that opened the
    /// picker or moved it is over ([`App::settle_dirs`]).
    pub(crate) rest_from: Option<Instant>,
    /// A `g` was pressed: a second one goes to the first folder.
    g_pending: bool,
    /// The highlight was given by [`Self::settle`] (the first folder), not moved by the user.
    picked: bool,
    pub(crate) mode: Mode,
    /// The filter of the current column; empty for none.
    pub(crate) filter: Editor,
    /// The home directory, for `~` in a typed path.
    pub(crate) home: Option<PathBuf>,
}

/// What a column shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shows<'a> {
    /// Nothing: the parent of `/`, the inside of no folder.
    Blank,
    Loading,
    Unreadable,
    /// Its folders and whether a `…` line follows them.
    Folders(Vec<&'a Folder>, bool),
}

impl DirPicker {
    /// The picker on `start`: the current folder is its parent, with `start` highlighted;
    /// on `/` itself, `/` with its first folder highlighted.
    pub(crate) fn new(start: &Path) -> Self {
        let (cwd, highlight) = match (start.parent(), start.file_name()) {
            (Some(parent), Some(name)) => (parent.to_path_buf(), Some(name.to_os_string())),
            _ => (start.to_path_buf(), None),
        };
        Self {
            cwd,
            highlight,
            hidden: false,
            listings: HashMap::new(),
            partial: HashSet::new(),
            offsets: [0; 3],
            rest_from: None,
            g_pending: false,
            picked: false,
            mode: Mode::Browse,
            filter: Editor::default(),
            home: None,
        }
    }

    /// Browsing, with or without the filter being typed: the current folder is `cwd`.
    pub(crate) fn browsing(&self) -> bool {
        matches!(self.mode, Mode::Browse | Mode::Filter)
    }

    /// The folder a typed path's text names up to its last `/`, and its last segment.
    fn typed(&self, editor: &Editor) -> (PathBuf, String) {
        let text = editor.text();
        let (dir, last) = split_typed(&text);
        let dir = resolve_dir(dir, &self.cwd, self.home.as_deref());
        (dir, last.to_string())
    }

    /// The directory a typed path names.
    pub(crate) fn typed_target(&self) -> Option<PathBuf> {
        let Mode::Type(t) = &self.mode else {
            return None;
        };
        Some(resolve_dir(
            &t.editor.text(),
            &self.cwd,
            self.home.as_deref(),
        ))
    }

    /// The folder `col` lists, if any. A typed path lists its folder in the current column
    /// and that folder's parent in the parent one; the recent list lists the highlighted
    /// directory in the inside column.
    pub(crate) fn path(&self, col: Col) -> Option<PathBuf> {
        match (&self.mode, col) {
            (Mode::Type(t), Col::Parent) => self.typed(&t.editor).0.parent().map(Path::to_path_buf),
            (Mode::Type(t), Col::Current) => Some(self.typed(&t.editor).0),
            (Mode::Type(_), Col::Inside) | (Mode::Recent(_), Col::Parent | Col::Current) => None,
            (Mode::Recent(_), Col::Inside) => self.highlight.as_ref().map(PathBuf::from),
            (_, Col::Parent) => self.cwd.parent().map(Path::to_path_buf),
            (_, Col::Current) => Some(self.cwd.clone()),
            (_, Col::Inside) => self.highlight.as_ref().map(|name| self.cwd.join(name)),
        }
    }

    /// The name `col` marks: the current folder in the parent column, the highlight in the
    /// current one. A typed path's current column marks none.
    fn mark(&self, col: Col) -> Option<OsString> {
        match (&self.mode, col) {
            (Mode::Type(_), Col::Parent) => self
                .path(Col::Current)
                .and_then(|p| p.file_name().map(OsStr::to_os_string)),
            (Mode::Type(_), Col::Current) | (Mode::Recent(_), Col::Parent) | (_, Col::Inside) => {
                None
            }
            (_, Col::Parent) => self.cwd.file_name().map(OsStr::to_os_string),
            (_, Col::Current) => self.highlight.clone(),
        }
    }

    /// What the current column's folders must match, if anything.
    fn matcher(&self, col: Col) -> Option<Match> {
        if col != Col::Current {
            return None;
        }
        match &self.mode {
            Mode::Type(t) => Some(Match::Prefix(self.typed(&t.editor).1.to_lowercase())),
            Mode::Browse | Mode::Filter if !self.filter.text().is_empty() => {
                Some(Match::Contains(self.filter.text().to_lowercase()))
            }
            _ => None,
        }
    }

    /// What `col` shows. Folders whose names start with `.` are left out unless they show,
    /// but the marked one is always in; at most [`MAX_FOLDERS`] are, and the marked one
    /// past them. With a filter or a typed path, the current column shows only the folders
    /// that match, the marked one too; a typed segment that starts with `.` shows the
    /// folders whose names do.
    pub(crate) fn shows(&self, col: Col) -> Shows<'_> {
        if let (Mode::Recent(recent), Col::Current) = (&self.mode, col) {
            return match &recent.roots {
                None => Shows::Loading,
                Some(roots) => Shows::Folders(roots.iter().collect(), false),
            };
        }
        let Some(path) = self.path(col) else {
            return Shows::Blank;
        };
        let Some(listing) = self.listings.get(&path) else {
            return Shows::Loading;
        };
        let Ok(folders) = listing else {
            return Shows::Unreadable;
        };
        let matcher = self.matcher(col);
        let mark = self.mark(col);
        let marked = |f: &Folder| mark.as_ref().is_some_and(|m| *m == f.name);
        let dotted = matches!(&matcher, Some(Match::Prefix(seg)) if seg.starts_with('.'));
        let mut rows: Vec<&Folder> = Vec::new();
        let mut past = None;
        for folder in &folders.folders {
            if let Some(m) = &matcher {
                if !m.accepts(folder) || (folder.hidden() && !self.hidden && !dotted) {
                    continue;
                }
            } else if folder.hidden() && !self.hidden && !marked(folder) {
                continue;
            }
            if rows.len() < MAX_FOLDERS {
                rows.push(folder);
            } else if marked(folder) {
                past = Some(folder);
            }
        }
        let more = if self.hidden {
            folders.cut_all
        } else {
            folders.cut_shown
        };
        let more = more || past.is_some();
        rows.extend(past);
        Shows::Folders(rows, more)
    }

    /// The folders `col` shows; none while it shows none.
    fn rows(&self, col: Col) -> Vec<&Folder> {
        match self.shows(col) {
            Shows::Folders(rows, _) => rows,
            _ => Vec::new(),
        }
    }

    /// The lines of `col`: its folders and the `…` line.
    fn lines(&self, col: Col) -> usize {
        match self.shows(col) {
            Shows::Folders(rows, more) => rows.len() + usize::from(more),
            _ => 0,
        }
    }

    /// The row `col` marks, among its rows.
    pub(crate) fn marked(&self, col: Col) -> Option<usize> {
        let mark = self.mark(col)?;
        self.rows(col).iter().position(|f| f.name == mark)
    }

    /// The note of the current column when it has no row: by what it lists.
    fn empty_note(&self) -> &'static str {
        match &self.mode {
            Mode::Recent(_) => "no recent directories",
            _ if self.matcher(Col::Current).is_some() => "no match",
            _ => "no folders",
        }
    }

    /// The highlighted row of the current column and how many rows it has.
    pub(crate) fn position(&self) -> (Option<usize>, usize) {
        (self.marked(Col::Current), self.rows(Col::Current).len())
    }

    /// Gives the current column a highlight once its folders are known: the first folder
    /// when none is highlighted or the highlighted one is gone.
    fn settle(&mut self) {
        if matches!(self.mode, Mode::Type(_)) {
            return;
        }
        let Shows::Folders(rows, _) = self.shows(Col::Current) else {
            return;
        };
        let found = self
            .highlight
            .as_ref()
            .is_some_and(|h| rows.iter().any(|f| f.name == *h));
        if !found {
            let first = rows.first().map(|f| f.name.clone());
            self.set_highlight(first);
            self.picked = true;
        }
    }

    /// The current folder's last answer replaced its first: a highlight [`Self::settle`]
    /// picked from the first goes to the first folder again, which a link may now be.
    fn repick(&mut self) {
        if !self.picked {
            return;
        }
        let first = self.rows(Col::Current).first().map(|f| f.name.clone());
        self.set_highlight(first);
        self.picked = true;
    }

    /// Moves the highlight to the folder `name`: the inside column starts over and its read
    /// waits for the highlight to rest.
    fn set_highlight(&mut self, name: Option<OsString>) {
        self.picked = false;
        if self.highlight != name {
            self.highlight = name;
            *self.offset_mut(Col::Inside) = 0;
            self.rest_from = None;
        }
    }

    /// Moves the highlight to row `row` of the current column, kept inside it.
    fn highlight_row(&mut self, row: usize) {
        let name = {
            let rows = self.rows(Col::Current);
            let Some(last) = rows.len().checked_sub(1) else {
                return;
            };
            rows.get(row.min(last)).map(|f| f.name.clone())
        };
        self.set_highlight(name);
    }

    /// Moves the highlight `delta` rows, stopping at the ends.
    fn step(&mut self, delta: isize) {
        let (at, count) = self.position();
        if count == 0 {
            return;
        }
        self.highlight_row(at.unwrap_or(0).saturating_add_signed(delta));
    }

    /// Goes into the highlighted folder, with `name` highlighted there, or its first folder.
    fn go_in(&mut self, name: Option<OsString>) -> bool {
        let Some(path) = self.path(Col::Inside) else {
            return false;
        };
        self.mode = Mode::Browse;
        self.cwd = path;
        self.highlight = name;
        self.after_move();
        true
    }

    /// Goes up: the parent becomes the current folder, with `name` highlighted there, or
    /// the folder that was current.
    fn go_up(&mut self, name: Option<OsString>) -> bool {
        let Some(parent) = self.cwd.parent().map(Path::to_path_buf) else {
            return false;
        };
        let here = self.cwd.file_name().map(OsStr::to_os_string);
        self.cwd = parent;
        self.highlight = name.or(here);
        self.after_move();
        true
    }

    fn after_move(&mut self) {
        // Going into or out of a folder clears the filter.
        self.filter = Editor::default();
        if self.mode == Mode::Filter {
            self.mode = Mode::Browse;
        }
        self.picked = false;
        self.offsets = [0; 3];
        self.rest_from = None;
        self.settle();
    }

    /// Shows or hides the folders whose names start with `.`. The highlight stays on its
    /// folder when it still shows, else it goes to the next folder that does.
    fn toggle_hidden(&mut self) {
        let next = {
            let all = match self.listings.get(&self.cwd) {
                Some(Ok(folders)) => folders.folders.as_slice(),
                _ => &[],
            };
            let at = self
                .highlight
                .as_ref()
                .and_then(|h| all.iter().position(|f| f.name == *h));
            // Leaving `.`-folders out, a highlighted one gives way to the next one that
            // stays, else the last one before it.
            at.filter(|_| self.hidden).and_then(|at| {
                let stays = |f: &&Folder| !f.hidden();
                all.get(at)
                    .filter(|f| f.hidden())
                    .and_then(|_| {
                        all.iter()
                            .skip(at)
                            .find(stays)
                            .or_else(|| all.iter().take(at).rev().find(stays))
                    })
                    .map(|f| f.name.clone())
            })
        };
        self.hidden = !self.hidden;
        if let Some(name) = next {
            self.set_highlight(Some(name));
        }
        self.settle();
    }

    /// Scrolls each column the least that shows its marked row in `shown` lines.
    pub(crate) fn fit(&mut self, shown: usize) {
        for col in [Col::Parent, Col::Current, Col::Inside] {
            self.fit_col(col, shown);
        }
    }

    /// Scrolls `col` the least that shows its marked row in `shown` lines.
    fn fit_col(&mut self, col: Col, shown: usize) {
        let shown = shown.max(1);
        let lines = self.lines(col);
        let marked = self.marked(col);
        let offset = self.offset_mut(col);
        if let Some(row) = marked {
            if row < *offset {
                *offset = row;
            } else if row >= *offset + shown {
                *offset = row + 1 - shown;
            }
        }
        *offset = (*offset).min(lines.saturating_sub(shown));
    }

    /// Scrolls `col` `delta` lines, as far as it goes.
    fn scroll(&mut self, col: Col, delta: isize, shown: usize) {
        let last = self.lines(col).saturating_sub(shown.max(1));
        let offset = self.offset_mut(col);
        *offset = offset.saturating_add_signed(delta).min(last);
    }

    /// The folders shown now, the recent directories (for their git marks) and the typed
    /// directory being checked: the answers for others are dropped.
    fn shown_paths(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = [Col::Parent, Col::Current, Col::Inside]
            .into_iter()
            .filter_map(|col| self.path(col))
            .collect();
        match &self.mode {
            Mode::Recent(Recent {
                roots: Some(roots), ..
            }) => paths.extend(roots.iter().map(|f| PathBuf::from(&f.name))),
            Mode::Type(Typed {
                pending: Some(p), ..
            }) => paths.push(p.clone()),
            _ => {}
        }
        paths
    }

    /// Where browsing is, to come back to.
    fn back(&self) -> Back {
        Back {
            highlight: self.highlight.clone(),
            offsets: self.offsets,
        }
    }

    /// Back to browsing where it was, from a typed path or the recent list.
    fn browse(&mut self) {
        let back = match std::mem::take(&mut self.mode) {
            Mode::Type(t) => t.back,
            Mode::Recent(r) => r.back,
            Mode::Browse | Mode::Filter => return,
        };
        self.set_highlight(back.highlight);
        self.offsets = back.offsets;
        self.picked = false;
        self.settle();
    }

    /// The filter's text changed: the highlight goes to the first folder that matches.
    fn refilter(&mut self) {
        *self.offset_mut(Col::Current) = 0;
        let first = self.rows(Col::Current).first().map(|f| f.name.clone());
        self.set_highlight(first);
    }

    /// Clears the filter; the highlight stays on its folder.
    fn clear_filter(&mut self) {
        self.filter = Editor::default();
        self.mode = Mode::Browse;
        self.settle();
    }

    /// `Tab` while browsing: the path row becomes an input holding the current folder's path.
    fn start_typing(&mut self) {
        let text = display_dir(&self.cwd, self.home.as_deref());
        self.mode = Mode::Type(Typed {
            editor: Editor::new(&text),
            refused: None,
            pending: None,
            back: self.back(),
        });
        self.offsets = [0; 3];
    }

    /// An editing key on the typed path; whether it changed the text.
    fn type_key(&mut self, key: &KeyEvent) -> bool {
        let Mode::Type(t) = &mut self.mode else {
            return false;
        };
        let before = t.editor.text();
        t.editor.on_key(key);
        let changed = t.editor.text() != before;
        if changed {
            t.pending = None;
            t.refused = None;
            self.offsets = [0; 3];
        }
        changed
    }

    /// `Tab` while typing: the last segment becomes the longest start the folders that match
    /// it share, and a folder's whole name with a `/` when one matches.
    fn complete(&mut self) {
        let Mode::Type(t) = &self.mode else { return };
        let text = t.editor.text();
        let (dir, last) = split_typed(&text);
        let labels: Vec<String> = self
            .rows(Col::Current)
            .iter()
            .map(|f| f.label.clone())
            .collect();
        let new = match labels.as_slice() {
            [] => return,
            [one] => format!("{one}/"),
            many => common_prefix(&many.iter().map(String::as_str).collect::<Vec<_>>()),
        };
        if new.chars().count() <= last.chars().count() {
            return;
        }
        let text = format!("{dir}{new}");
        if let Mode::Type(t) = &mut self.mode {
            t.editor = Editor::new(&text);
            t.pending = None;
            t.refused = None;
        }
        self.offsets = [0; 3];
    }

    /// Whether `target` is known to be a directory: `Some(true)` when its own listing or its
    /// parent's says so, `Some(false)` when it cannot be read and its parent's complete
    /// listing does not have it, `None` while that is not known.
    fn known_dir(&self, target: &Path) -> Option<bool> {
        let Some((parent, name)) = target.parent().zip(target.file_name()) else {
            return Some(true);
        };
        if let Some(Ok(_)) = self.listings.get(target) {
            return Some(true);
        }
        let in_parent = match self.listings.get(parent) {
            Some(Ok(f)) if !self.partial.contains(parent) => {
                if f.folders.iter().any(|f| f.name == name) {
                    return Some(true);
                }
                (!f.cut_all).then_some(false)
            }
            _ => None,
        };
        match self.listings.get(target) {
            Some(Err(())) => Some(false),
            _ => in_parent,
        }
    }

    /// `Ctrl+r`: the current column lists the recent directories, once they come.
    fn start_recent(&mut self) {
        self.mode = Mode::Recent(Recent {
            roots: None,
            back: self.back(),
        });
        self.highlight = None;
        self.offsets = [0; 3];
        self.rest_from = None;
    }

    /// The daemon's recent directories, while the recent list shows.
    fn set_recent(&mut self, roots: Vec<PathBuf>) {
        let home = self.home.clone();
        let Mode::Recent(recent) = &mut self.mode else {
            return;
        };
        let rows = roots
            .into_iter()
            .map(|root| {
                let label = display_path(&root, home.as_deref());
                let mut folder = Folder::new(root.into_os_string(), false);
                folder.label = label
                    .chars()
                    .map(|c| if c.is_control() { '?' } else { c })
                    .collect();
                folder
            })
            .collect();
        recent.roots = Some(rows);
        // Those listed already have their marks at once.
        let known: Vec<PathBuf> = self.shown_paths();
        for path in known {
            self.mark_recent(&path);
        }
        self.settle();
    }

    /// A recent directory's listing came: it is a repository when it holds a `.git` folder.
    fn mark_recent(&mut self, path: &Path) {
        let git = match self.listings.get(path) {
            Some(Ok(f)) => f.folders.iter().any(|f| f.name == ".git"),
            _ => return,
        };
        if let Mode::Recent(Recent {
            roots: Some(roots), ..
        }) = &mut self.mode
        {
            for row in roots.iter_mut().filter(|r| r.name == path.as_os_str()) {
                row.git = git;
            }
        }
    }

    /// When the inside column's read is due: the highlight rested [`REST`] on a folder whose
    /// folders are not known.
    fn inside_due(&self) -> Option<Instant> {
        let path = self.path(Col::Inside)?;
        if self.listings.contains_key(&path) {
            return None;
        }
        self.rest_from.map(|at| at + REST)
    }
}

/// The current folder's path with a trailing `/`, `~` for the home directory.
pub(crate) fn display_dir(dir: &Path, home: Option<&Path>) -> String {
    if let Some(rest) = home.and_then(|h| dir.strip_prefix(h).ok()) {
        if rest.as_os_str().is_empty() {
            return "~/".into();
        }
        return format!("~/{}/", rest.to_string_lossy());
    }
    let text = dir.to_string_lossy();
    if text.ends_with('/') {
        text.into_owned()
    } else {
        format!("{text}/")
    }
}

/// A directory's full path, `~` for the home directory, without a trailing `/` (but `/`).
pub(crate) fn display_path(dir: &Path, home: Option<&Path>) -> String {
    let text = display_dir(dir, home);
    match text.strip_suffix('/') {
        Some(rest) if !rest.is_empty() => rest.to_string(),
        _ => text,
    }
}

/// `text` cut from the left with `…` to `max` columns.
pub(crate) fn cut_left(text: &str, max: u16) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut tail: Vec<char> = Vec::new();
    for c in text.chars().rev() {
        tail.insert(0, c);
        if width(&tail.iter().collect::<String>()) + 1 > max {
            tail.remove(0);
            break;
        }
    }
    format!("…{}", tail.into_iter().collect::<String>())
}

/// The name a new space in `root` gets: [`default_project_name`], with ` 2`, ` 3`, …
/// appended while a space of the session has it. The name is cut so the number fits in
/// [`MAX_NAME_LEN`] characters.
pub(crate) fn free_name(root: &Path, home: Option<&Path>, taken: &[&str]) -> String {
    let base = default_project_name(root, home);
    if !taken.contains(&base.as_str()) {
        return base;
    }
    (2..)
        .map(|n| {
            let suffix = format!(" {n}");
            let room = MAX_NAME_LEN.saturating_sub(suffix.chars().count());
            let cut: String = base.chars().take(room).collect();
            format!("{}{suffix}", cut.trim_end())
        })
        .find(|name| !taken.contains(&name.as_str()))
        .unwrap_or(base)
}

/// The picker as it is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DirLayout {
    pub frame: Frame,
    /// The list rows.
    pub rows: u16,
    /// The columns shown, each with its first column and its width.
    pub cols: Vec<(Col, u16, u16)>,
}

impl DirLayout {
    /// The picker in `window`: `min(100, columns − 4)` wide, 14 list rows (fewer in a window
    /// under 27 rows, at least 3), its top a third of the free height down. `None` in a
    /// window too small for it.
    pub(crate) fn new(window: (u16, u16)) -> Option<Self> {
        let (w, h) = window;
        if w < MIN_COLS {
            return None;
        }
        let rows = h.saturating_sub(CHROME + 4).clamp(MIN_ROWS, MAX_ROWS);
        let dh = rows + CHROME;
        if h < dh {
            return None;
        }
        let dw = MAX_WIDTH.min(w - 4);
        let rect = Rect::new((w - dw) / 2, (h - dh) / 3, dw, dh);
        let frame = Frame::at(rect, true);
        let (x, iw) = (frame.text_x(), frame.text_width());
        let cols = if w >= THREE_COLS {
            let (pw, cw) = (iw * 3 / 10, iw * 4 / 10);
            let vw = iw.saturating_sub(pw + cw + 2 * GAP);
            let cx = x + pw + GAP;
            vec![
                (Col::Parent, x, pw),
                (Col::Current, cx, cw),
                (Col::Inside, cx + cw + GAP, vw),
            ]
        } else if w >= TWO_COLS {
            let cw = iw * 4 / 7;
            let vw = iw.saturating_sub(cw + GAP);
            vec![(Col::Current, x, cw), (Col::Inside, x + cw + GAP, vw)]
        } else {
            vec![(Col::Current, x, iw)]
        };
        Some(Self { frame, rows, cols })
    }

    /// The path row.
    pub(crate) fn path_y(&self) -> u16 {
        self.frame.body_y()
    }

    /// The first list row.
    pub(crate) fn list_y(&self) -> u16 {
        self.frame.body_y() + 2
    }

    /// The column whose cells hold `x`: its own and the two before it, where a marked row
    /// starts.
    fn col_at(&self, x: u16) -> Option<Col> {
        self.cols
            .iter()
            .find(|(_, cx, cw)| x + GAP >= *cx && x < cx + cw)
            .map(|(col, _, _)| *col)
    }
}

impl App {
    /// Opens the directory picker on the directory deck was started in.
    pub(crate) fn open_new_project(&mut self) {
        self.dirs = Some(DirPicker {
            home: self.home.clone(),
            ..DirPicker::new(&self.cwd)
        });
        self.hover = None;
        self.dirty = true;
        self.dirs_ask();
    }

    /// The picker as it is drawn; `None` when it is closed, and in a window too small for
    /// it, where nothing of it is drawn and only its keys work.
    pub(crate) fn dirs_layout(&self) -> Option<DirLayout> {
        self.dirs.as_ref()?;
        DirLayout::new(self.size)
    }

    fn dirs_shown(&self) -> usize {
        self.dirs_layout().map_or(1, |l| usize::from(l.rows))
    }

    /// Keeps each column's marked row in view, after a move or a resize.
    pub(crate) fn dirs_fit(&mut self) {
        let shown = self.dirs_shown();
        if let Some(dirs) = &mut self.dirs {
            dirs.fit(shown);
        }
    }

    /// Asks for the parent's and the current folder's folders when they are not known.
    fn dirs_ask(&mut self) {
        let Some(dirs) = &self.dirs else { return };
        let mut wants: Vec<(PathBuf, Option<OsString>)> = [Col::Parent, Col::Current]
            .into_iter()
            .filter_map(|col| Some((dirs.path(col)?, dirs.mark(col))))
            .collect();
        // The recent directories are read for their git marks, and a typed directory to
        // know whether it is one.
        match &dirs.mode {
            Mode::Recent(Recent {
                roots: Some(roots), ..
            }) => wants.extend(roots.iter().map(|f| (PathBuf::from(&f.name), None))),
            Mode::Type(Typed {
                pending: Some(p), ..
            }) => wants.push((p.clone(), None)),
            _ => {}
        }
        wants.retain(|(path, _)| !dirs.listings.contains_key(path));
        for (path, keep) in wants {
            self.dir_reads.ask(path, keep);
        }
    }

    /// Notes since when the highlight rests, once the event that moved it is over.
    pub(crate) fn settle_dirs(&mut self, now: Instant) {
        if let Some(dirs) = &mut self.dirs
            && dirs.rest_from.is_none()
        {
            dirs.rest_from = Some(now);
        }
    }

    /// When the inside column's read is due, for the loop's timer; none while it runs, or
    /// when it cannot be asked for (its read could not start).
    pub(crate) fn dirs_deadline(&self) -> Option<Instant> {
        self.inside_deadline()
            .into_iter()
            .chain(self.refused_until())
            .min()
    }

    fn inside_deadline(&self) -> Option<Instant> {
        let dirs = self.dirs.as_ref()?;
        let path = dirs.path(Col::Inside)?;
        if self.dir_reads.asked(&path) || !self.dir_reads.can_ask(&path) {
            return None;
        }
        dirs.inside_due()
    }

    /// When a typed path's `not a directory` goes.
    fn refused_until(&self) -> Option<Instant> {
        match &self.dirs.as_ref()?.mode {
            Mode::Type(Typed {
                refused: Some(at), ..
            }) => Some(*at + REFUSED),
            _ => None,
        }
    }

    /// Starts the inside column's read once the highlight has rested; takes a typed path's
    /// `not a directory` down after [`REFUSED`].
    pub(crate) fn dirs_tick(&mut self, now: Instant) {
        if self.refused_until().is_some_and(|at| now >= at)
            && let Some(DirPicker {
                mode: Mode::Type(t),
                ..
            }) = &mut self.dirs
        {
            t.refused = None;
            self.dirty = true;
        }
        if self.inside_deadline().is_none_or(|at| now < at) {
            return;
        }
        let Some(path) = self.dirs.as_ref().and_then(|d| d.path(Col::Inside)) else {
            return;
        };
        self.dir_reads.ask(path, None);
    }

    /// A read answered at `now`: kept when its folder is shown, dropped otherwise. A first
    /// answer is replaced by the last one; when the last one is dropped, the first is
    /// forgotten too, so the folder is read again when it shows. A highlight the answer
    /// moves rests from `now`, and only the columns that show the folder scroll.
    pub(crate) fn on_listing(&mut self, listing: Listing, now: Instant) -> Vec<Out> {
        let path = listing.path.clone();
        self.apply_listing(listing, now);
        if let Some(dirs) = &mut self.dirs
            && matches!(dirs.mode, Mode::Recent(_))
        {
            dirs.mark_recent(&path);
        }
        self.typed_checked(now)
    }

    /// A typed path waiting to be created: created once it is known to be a directory,
    /// else refused with `not a directory`.
    fn typed_checked(&mut self, now: Instant) -> Vec<Out> {
        let Some(dirs) = &mut self.dirs else {
            return Vec::new();
        };
        let Mode::Type(Typed {
            pending: Some(target),
            ..
        }) = &dirs.mode
        else {
            return Vec::new();
        };
        let target = target.clone();
        match dirs.known_dir(&target) {
            Some(true) => self.create_in(target),
            Some(false) => {
                if let Mode::Type(t) = &mut dirs.mode {
                    t.pending = None;
                    t.refused = Some(now);
                }
                self.dirty = true;
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    fn apply_listing(&mut self, listing: Listing, now: Instant) {
        let shown = self
            .dirs
            .as_ref()
            .map(DirPicker::shown_paths)
            .unwrap_or_default();
        let wanted = |p: &Path| shown.iter().any(|s| s == p);
        let keep = wanted(&listing.path);
        self.dir_reads.answered(&listing.path, listing.last, wanted);
        let shown_rows = self.dirs_shown();
        let Some(dirs) = &mut self.dirs else { return };
        if !keep {
            if listing.last && dirs.partial.remove(&listing.path) {
                dirs.listings.remove(&listing.path);
            }
            return;
        }
        let was_partial = if listing.last {
            dirs.partial.remove(&listing.path)
        } else {
            dirs.partial.insert(listing.path.clone());
            false
        };
        let path = listing.path;
        dirs.listings.insert(path.clone(), listing.result);
        if was_partial && path == dirs.cwd && dirs.browsing() {
            dirs.repick();
        }
        dirs.settle();
        for col in [Col::Parent, Col::Current, Col::Inside] {
            if dirs.path(col).as_ref() == Some(&path) {
                dirs.fit_col(col, shown_rows);
            }
        }
        self.dirty = true;
        self.settle_dirs(now);
        self.dirs_ask();
    }

    fn close_dirs(&mut self) {
        if self.dirs.take().is_some() {
            self.dirty = true;
        }
        self.dir_reads.clear_queue();
    }

    /// Creates the space in the highlighted folder and closes the picker.
    fn dirs_create(&mut self) -> Vec<Out> {
        let Some(root) = self.dirs.as_ref().and_then(|d| d.path(Col::Inside)) else {
            return Vec::new();
        };
        self.create_in(root)
    }

    /// `Enter` on a typed path: the space is created there once it is known to be a
    /// directory (at once when its listing or its parent's came), else it is read first.
    fn typed_create(&mut self, now: Instant) -> Vec<Out> {
        let Some(dirs) = &mut self.dirs else {
            return Vec::new();
        };
        let Some(target) = dirs.typed_target() else {
            return Vec::new();
        };
        if let Mode::Type(t) = &mut dirs.mode {
            t.pending = Some(target);
        }
        let outs = self.typed_checked(now);
        self.dirs_ask();
        outs
    }

    /// Creates the space in `root` and closes the picker.
    fn create_in(&mut self, root: PathBuf) -> Vec<Out> {
        let taken: Vec<String> = self
            .mirror
            .view()
            .map(|v| v.projects.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default();
        let taken: Vec<&str> = taken.iter().map(String::as_str).collect();
        let name = free_name(&root, self.home.as_deref(), &taken);
        self.close_dirs();
        vec![self.act(Act::NewProject { name, root }, None)]
    }

    /// After the picker moved: its reads, its scroll and a redraw.
    fn dirs_moved(&mut self) {
        self.dirs_ask();
        self.dirs_fit();
        self.dirty = true;
    }

    /// The band's actions now: those of a typed path, or [`ACTIONS`].
    pub(crate) fn dirs_actions(&self) -> &'static [(&'static str, &'static str)] {
        match self.dirs.as_ref().map(|d| &d.mode) {
            Some(Mode::Type(_)) => &TYPE_ACTIONS,
            _ => &ACTIONS,
        }
    }

    /// Runs the band's action `i` of [`App::dirs_actions`]: what its key does.
    fn dirs_action(&mut self, i: usize, now: Instant) -> Vec<Out> {
        // While the filter is typed, a click browses with it kept, as `Enter` does: the
        // action's key must not go to the filter.
        if let Some(dirs) = &mut self.dirs
            && dirs.mode == Mode::Filter
        {
            dirs.mode = Mode::Browse;
        }
        let typing = matches!(self.dirs.as_ref().map(|d| &d.mode), Some(Mode::Type(_)));
        let code = if typing {
            [KeyCode::Enter, KeyCode::Tab, KeyCode::Esc].get(i).copied()
        } else {
            [
                KeyCode::Enter,
                KeyCode::Right,
                KeyCode::Left,
                KeyCode::Char('/'),
                KeyCode::Tab,
                KeyCode::Char('r'),
                KeyCode::Char('.'),
            ]
            .get(i)
            .copied()
        };
        let Some(code) = code else {
            return Vec::new();
        };
        let mut key = KeyEvent::new(code, Modifiers::NONE);
        key.mods.ctrl = !typing && i == 5;
        self.dirs_key(key, KeyEventKind::Press, now)
    }

    /// The daemon's recent directories (`Response::RecentRoots`): shown while the recent list
    /// is open, else dropped.
    pub(crate) fn on_recent_roots(&mut self, roots: Vec<PathBuf>) {
        let Some(dirs) = &mut self.dirs else { return };
        if !matches!(dirs.mode, Mode::Recent(_)) {
            return;
        }
        dirs.set_recent(roots);
        self.dirs_moved();
    }

    /// Pasted text goes to the filter or the typed path.
    pub(crate) fn dirs_paste(&mut self, text: &str) {
        let Some(dirs) = &mut self.dirs else { return };
        match &mut dirs.mode {
            Mode::Filter => {
                dirs.filter.insert_str(text);
                dirs.refilter();
            }
            Mode::Type(t) => {
                t.editor.insert_str(text);
                t.pending = None;
                t.refused = None;
                dirs.offsets = [0; 3];
            }
            _ => return,
        }
        self.dirs_moved();
    }

    /// A key while the filter is typed: the arrows move, the rest edit it.
    fn filter_key(&mut self, key: KeyEvent) -> Vec<Out> {
        let page = isize::try_from(self.dirs_shown()).unwrap_or(1);
        let Some(dirs) = &mut self.dirs else {
            return Vec::new();
        };
        let plain = !key.mods.ctrl && !key.mods.alt;
        match key.code {
            KeyCode::Enter if plain => dirs.mode = Mode::Browse,
            KeyCode::Esc if plain => dirs.clear_filter(),
            KeyCode::Up if plain => dirs.step(-1),
            KeyCode::Down if plain => dirs.step(1),
            KeyCode::PageUp if plain => dirs.step(-page),
            KeyCode::PageDown if plain => dirs.step(page),
            KeyCode::Right if plain => {
                dirs.go_in(None);
            }
            KeyCode::Left if plain => {
                dirs.go_up(None);
            }
            _ => {
                let before = dirs.filter.text();
                dirs.filter.on_key(&key);
                if dirs.filter.text() != before {
                    dirs.refilter();
                }
            }
        }
        self.dirs_moved();
        Vec::new()
    }

    /// A key while a path is typed: `Enter` creates, `Tab` completes, `Esc` goes back to
    /// browsing, the rest edit the path.
    fn type_key(&mut self, key: KeyEvent, kind: KeyEventKind, now: Instant) -> Vec<Out> {
        let Some(dirs) = &mut self.dirs else {
            return Vec::new();
        };
        let plain = !key.mods.ctrl && !key.mods.alt;
        match key.code {
            KeyCode::Enter if kind == KeyEventKind::Repeat => {}
            KeyCode::Enter if plain => return self.typed_create(now),
            KeyCode::Tab if plain => dirs.complete(),
            KeyCode::Esc if plain => dirs.browse(),
            _ => {
                dirs.type_key(&key);
            }
        }
        self.dirs_moved();
        Vec::new()
    }

    /// A key while the picker is open; it never goes anywhere else.
    pub(crate) fn dirs_key(&mut self, key: KeyEvent, kind: KeyEventKind, now: Instant) -> Vec<Out> {
        match self.dirs.as_ref().map(|d| &d.mode) {
            Some(Mode::Filter) => return self.filter_key(key),
            Some(Mode::Type(_)) => return self.type_key(key, kind, now),
            Some(Mode::Browse | Mode::Recent(_)) => {}
            None => return Vec::new(),
        }
        let page = isize::try_from(self.dirs_shown()).unwrap_or(1);
        let Some(dirs) = &mut self.dirs else {
            return Vec::new();
        };
        let recent = matches!(dirs.mode, Mode::Recent(_));
        if key.code == KeyCode::Char('r') && key.mods.ctrl && !key.mods.alt {
            dirs.g_pending = false;
            if recent {
                dirs.browse();
                self.dirs_moved();
                return Vec::new();
            }
            dirs.start_recent();
            self.dirs_moved();
            return vec![Out::Send(ClientMsg::Request(Request::RecentRoots))];
        }
        if key.mods.ctrl || key.mods.alt {
            return Vec::new();
        }
        let g = std::mem::take(&mut dirs.g_pending);
        match key.code {
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Esc if recent => dirs.browse(),
            KeyCode::Backspace | KeyCode::Char('.' | '/') | KeyCode::Tab if recent => {}
            KeyCode::Char('/') => dirs.mode = Mode::Filter,
            KeyCode::Tab => dirs.start_typing(),
            KeyCode::Esc if !dirs.filter.text().is_empty() => dirs.clear_filter(),
            KeyCode::Up | KeyCode::Char('k') => dirs.step(-1),
            KeyCode::Down | KeyCode::Char('j') => dirs.step(1),
            KeyCode::PageUp => dirs.step(-page),
            KeyCode::PageDown => dirs.step(page),
            KeyCode::Home => dirs.highlight_row(0),
            KeyCode::Char('g') if g => dirs.highlight_row(0),
            KeyCode::Char('g') => dirs.g_pending = true,
            KeyCode::End | KeyCode::Char('G') => dirs.highlight_row(usize::MAX),
            KeyCode::Right | KeyCode::Char('l') => {
                dirs.go_in(None);
            }
            KeyCode::Left | KeyCode::Char('h') | KeyCode::Backspace => {
                dirs.go_up(None);
            }
            KeyCode::Char('.') => dirs.toggle_hidden(),
            // A repeat never creates: an `Enter` held on another dialog must not.
            KeyCode::Enter if kind == KeyEventKind::Repeat => {}
            KeyCode::Enter => return self.dirs_create(),
            KeyCode::Esc | KeyCode::Char('q') => {
                self.close_dirs();
                self.refresh_hover();
                return Vec::new();
            }
            _ => {}
        }
        self.dirs_moved();
        Vec::new()
    }

    /// The mouse while the picker is open; nothing reaches what is under it.
    pub(crate) fn dirs_mouse(&mut self, event: ct::MouseEvent) -> Vec<Out> {
        let Some(layout) = self.dirs_layout() else {
            return Vec::new();
        };
        let at = (event.column, event.row);
        let cell = Position::from(at);
        let frame = &layout.frame;
        let inside = frame.rect.contains(cell);
        let list = Rect::new(frame.rect.x, layout.list_y(), frame.rect.width, layout.rows);
        let shown = usize::from(layout.rows);
        match event.kind {
            ct::MouseEventKind::Moved => {
                // The band's actions light up under the pointer.
                self.dirty = true;
                Vec::new()
            }
            ct::MouseEventKind::Down(button) => {
                // The rest of the click is the picker's, even once it is gone.
                self.swallow_release = true;
                let left = button == ct::MouseButton::Left;
                if !inside || (left && frame.esc().contains(cell)) {
                    self.close_dirs();
                    self.hover = None;
                    return Vec::new();
                }
                if !left {
                    return Vec::new();
                }
                if let Some(i) = frame.action_at(self.dirs_actions(), at) {
                    return self.dirs_action(i, Instant::now());
                }
                let typing = matches!(self.dirs.as_ref().map(|d| &d.mode), Some(Mode::Type(_)));
                if !list.contains(cell) || typing {
                    return Vec::new();
                }
                let Some(col) = layout.col_at(event.column) else {
                    return Vec::new();
                };
                let Some(dirs) = &mut self.dirs else {
                    return Vec::new();
                };
                let line = dirs.offset(col) + usize::from(event.row - list.y);
                let Some(name) = dirs.rows(col).get(line).map(|f| f.name.clone()) else {
                    return Vec::new();
                };
                match col {
                    Col::Current if dirs.highlight.as_ref() == Some(&name) => {
                        dirs.go_in(None);
                    }
                    Col::Current => dirs.set_highlight(Some(name)),
                    Col::Parent => {
                        dirs.go_up(Some(name));
                    }
                    Col::Inside => {
                        dirs.go_in(Some(name));
                    }
                }
                self.dirs_moved();
                Vec::new()
            }
            ct::MouseEventKind::ScrollUp | ct::MouseEventKind::ScrollDown => {
                let delta = if event.kind == ct::MouseEventKind::ScrollUp {
                    -WHEEL
                } else {
                    WHEEL
                };
                let col = list
                    .contains(cell)
                    .then(|| layout.col_at(event.column))
                    .flatten();
                if let (Some(col), Some(dirs)) = (col, &mut self.dirs) {
                    dirs.scroll(col, delta, shown);
                    self.dirty = true;
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

/// How a row is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowMark {
    Plain,
    /// The current column's highlighted row.
    Highlight,
    /// The parent column's row of the current folder.
    Path,
}

/// Draws the picker `layout` (see [`App::dirs_layout`]) over what is on screen; `top` when no
/// dialog is over it.
pub(crate) fn draw(buf: &mut Buffer, app: &App, layout: &DirLayout, top: bool) {
    let Some(dirs) = &app.dirs else { return };
    let kit = app.dialog_kit();
    let frame = &layout.frame;
    kit.frame(buf, frame);
    kit.header(buf, frame, TITLE);
    draw_path(buf, app, layout, dirs);
    for &(col, x, w) in &layout.cols {
        draw_column(buf, app, layout, dirs, col, (x, w));
    }
    let pointer = if top { app.pointer } else { None };
    kit.band(buf, frame, app.dirs_actions(), pointer);
}

/// The path row: the current folder in `muted`, the highlighted folder's name bold, and
/// `<position>/<count>` at the right.
fn draw_path(buf: &mut Buffer, app: &App, layout: &DirLayout, dirs: &DirPicker) {
    let kit = app.dialog_kit();
    let frame = &layout.frame;
    let y = layout.path_y();
    let style = kit.field_style();
    buf.set_style(Rect::new(frame.text_x(), y, frame.text_width(), 1), style);
    let muted = style.fg(kit.muted());
    let start = frame.text_x() + 2;
    let mut end = (frame.text_x() + frame.text_width()).saturating_sub(2);
    if let Mode::Type(t) = &dirs.mode {
        if t.refused.is_some() {
            let x = end.saturating_sub(width(NOT_A_DIRECTORY));
            buf.set_string(x, y, NOT_A_DIRECTORY, style.fg(color(app.theme.error)));
            end = x.saturating_sub(2);
        }
        edit_text(buf, start, y, end.saturating_sub(start), &t.editor, style);
        return;
    }
    if let (Some(at), count @ 1..) = dirs.position() {
        let counter = format!("{}/{count}", at + 1);
        let x = end.saturating_sub(width(&counter));
        buf.set_string(x, y, &counter, muted);
        end = x.saturating_sub(2);
    }
    if matches!(dirs.mode, Mode::Recent(_)) {
        let room = end.saturating_sub(start);
        buf.set_stringn(
            start,
            y,
            RECENT_TITLE,
            usize::from(room),
            style.add_modifier(Modifier::BOLD),
        );
        return;
    }
    let editing = dirs.mode == Mode::Filter;
    if editing || !dirs.filter.text().is_empty() {
        // `filter: <text>` and, while it is typed, the cursor, before the counter; it takes
        // at most half the row.
        let text = dirs.filter.text();
        let half = end.saturating_sub(start) / 2;
        let label = width(FILTER_LABEL);
        let want = label + width(&text) + u16::from(editing);
        let w = want.min(half);
        let x = end.saturating_sub(w);
        buf.set_stringn(x, y, FILTER_LABEL, usize::from(w), muted);
        let room = w.saturating_sub(label);
        if editing {
            edit_text(buf, x + label, y, room, &dirs.filter, style);
        } else {
            buf.set_stringn(
                x + label,
                y,
                truncate(&text, room),
                usize::from(room),
                style,
            );
        }
        end = x.saturating_sub(2);
    }
    let room = end.saturating_sub(start);
    let name = dirs
        .highlight
        .as_ref()
        .map(|h| crate::listing::Folder::new(h.clone(), false).label)
        .unwrap_or_default();
    let name = truncate(&name, room);
    let path = cut_left(
        &display_dir(&dirs.cwd, app.home.as_deref()),
        room.saturating_sub(width(&name)),
    );
    let (x, _) = buf.set_stringn(start, y, &path, usize::from(room), muted);
    let left = room.saturating_sub(x - start);
    buf.set_stringn(
        x,
        y,
        &name,
        usize::from(left),
        style.add_modifier(Modifier::BOLD),
    );
}

/// One column: its rows from its offset, or its note.
fn draw_column(
    buf: &mut Buffer,
    app: &App,
    layout: &DirLayout,
    dirs: &DirPicker,
    col: Col,
    (x, w): (u16, u16),
) {
    let kit = app.dialog_kit();
    let base = kit.base();
    let muted = base.fg(kit.muted());
    let top = layout.list_y();
    let note = |buf: &mut Buffer, text: &str, style: Style| {
        buf.set_stringn(x, top, truncate(text, w), usize::from(w), style);
    };
    let (rows, more) = match dirs.shows(col) {
        Shows::Blank => return,
        Shows::Loading => return note(buf, "loading…", muted),
        Shows::Unreadable => return note(buf, "cannot read", base.fg(color(app.theme.warning))),
        Shows::Folders(rows, _) if rows.is_empty() => {
            let text = if col == Col::Current {
                dirs.empty_note()
            } else {
                "no folders"
            };
            return note(buf, text, muted);
        }
        Shows::Folders(rows, more) => (rows, more),
    };
    let marked = dirs.marked(col);
    let offset = dirs.offset(col);
    let lines = rows.len() + usize::from(more);
    for (line, y) in (offset..lines).zip(top..top + layout.rows) {
        let Some(folder) = rows.get(line) else {
            buf.set_string(x, y, "…", muted);
            continue;
        };
        let mark = match col {
            _ if marked != Some(line) => RowMark::Plain,
            Col::Current => RowMark::Highlight,
            Col::Parent | Col::Inside => RowMark::Path,
        };
        // A recent directory is a full path: cut from the left, its folder's name stays.
        let paths = col == Col::Current && matches!(dirs.mode, Mode::Recent(_));
        draw_row(buf, app, folder, (mark, paths), (x, y, w));
    }
}

/// A row: the folder icon, a space and the name, and the git mark at its right end.
fn draw_row(
    buf: &mut Buffer,
    app: &App,
    folder: &Folder,
    (mark, path): (RowMark, bool),
    (x, y, w): (u16, u16, u16),
) {
    let kit = app.dialog_kit();
    let surface = app.surface();
    let base = kit.base();
    let span = Rect::new(x.saturating_sub(GAP), y, w + GAP, 1);
    let filled = surface.filled;
    let style = match mark {
        RowMark::Plain => base,
        RowMark::Highlight if filled => base.bg(surface.shade(Shade::Selected)),
        RowMark::Highlight => selection(&app.theme, base),
        RowMark::Path if filled => base.bg(surface.shade(Shade::Element)),
        RowMark::Path => base.add_modifier(Modifier::BOLD),
    };
    match mark {
        RowMark::Plain => {}
        RowMark::Highlight => surface.selected_row(buf, span),
        RowMark::Path if filled => buf.set_style(span, style),
        RowMark::Path => {}
    }
    // On the bordered look's band a colour of its own would show as a block.
    let banded = mark == RowMark::Highlight && !filled;
    let muted = if banded { style } else { style.fg(kit.muted()) };
    let icon = if mark == RowMark::Plain {
        Icon::Folder
    } else {
        Icon::FolderOpen
    };
    let icon_style = if mark == RowMark::Plain { muted } else { style };
    let cells = usize::from(ICON_CELLS);
    let (slot, slot_style) = icon_slot(app, icon, icon_style.remove_modifier(Modifier::BOLD));
    buf.set_stringn(x, y, slot, cells, slot_style);
    let name_x = x + ICON_CELLS + 1;
    let room = w.saturating_sub(ICON_CELLS + 1 + ICON_CELLS + 2);
    let name_style = match mark {
        RowMark::Highlight if filled => style.add_modifier(Modifier::BOLD),
        _ => style,
    };
    let label = if path {
        cut_left(&folder.label, room)
    } else {
        truncate(&folder.label, room)
    };
    buf.set_stringn(name_x, y, label, usize::from(room), name_style);
    if folder.git && w > ICON_CELLS + 1 {
        let (slot, slot_style) =
            icon_slot(app, Icon::GitMark, muted.remove_modifier(Modifier::BOLD));
        buf.set_stringn(x + w - ICON_CELLS - 1, y, slot, cells, slot_style);
    }
}

#[cfg(test)]
#[path = "navigator_tests.rs"]
mod tests;
