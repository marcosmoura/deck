//! Plain URLs and paths of existing files in a terminal's mirrored rows, as links for the
//! [`LinkTable`](crate::links::LinkTable).
//!
//! Rows are joined into logical lines while they wrap; [`deck_core::links::detect`] finds the
//! candidates. A path is linked only when it names a file or directory: the `metadata` calls
//! run on one client thread ([`Files::start`]), never in the draw. The draw reads the cache of
//! answers (fresh for 5 seconds; an older one is still used while the path is checked again,
//! and dropped at 10; 4096 entries, the least recently used dropped first) and queues the
//! paths it has no fresh answer for (256 at most); a batch of answers goes to the event loop,
//! which redraws ([`crate::app::App::on_file_answers`]). A terminal's links are found again
//! only when its rows or directory changed, answers arrived or an answer they used aged.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant};

use deck_core::links::{Kind, MAX_URL, detect};
use deck_core::model::TerminalId;
use ratatui::buffer::CellWidth;
use ratatui::style::Style;
use ratatui::text::Span;

use crate::links::Link;
use crate::mirror::TermMirror;

/// How long an answer is fresh; an older one is still used while the path is checked again.
pub(crate) const TTL: Duration = Duration::from_secs(5);
/// How long an answer is kept at all.
pub(crate) const KEEP: Duration = Duration::from_secs(10);
/// How many answers are kept; the least recently used go first.
pub(crate) const CACHE: usize = 4096;
/// How many paths wait to be checked.
pub(crate) const QUEUE: usize = 256;
/// How many path candidates of one terminal are looked up; the rest are not linked.
pub(crate) const PER_TERMINAL: usize = 1024;

/// A batch of answers: each path checked, and whether it exists.
pub(crate) type Answers = Vec<(PathBuf, bool)>;

/// What tells whether a path names a file or directory; runs on the checks' thread.
pub(crate) type Checker = Box<dyn Fn(&Path) -> bool + Send>;

/// `metadata`, which follows a symbolic link.
pub(crate) fn exists(path: &Path) -> bool {
    std::fs::metadata(path).is_ok()
}

/// The file checks: the cache of answers and the queue to the thread.
#[derive(Debug, Default)]
pub(crate) struct Files {
    answers: HashMap<PathBuf, Entry>,
    /// Counts lookups and answers: an entry's `used` is the count when it was last used.
    uses: u64,
    /// The paths sent to the thread and not answered yet.
    waiting: HashSet<PathBuf>,
    /// `None` until [`Files::start`]: then nothing is checked.
    tx: Option<SyncSender<PathBuf>>,
    /// Grows with every batch of answers.
    generation: u64,
}

impl Files {
    /// Starts the thread that runs `check` on each queued path and sends the answers to
    /// `done`, a batch at a time. The thread ends when `self` is dropped.
    pub(crate) fn start(
        &mut self,
        check: Checker,
        done: tokio::sync::mpsc::UnboundedSender<Answers>,
    ) {
        let (tx, rx) = sync_channel::<PathBuf>(QUEUE);
        let spawned = std::thread::Builder::new()
            .name("deck-files".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let batch: Answers = std::iter::once(first)
                        .chain(rx.try_iter())
                        .map(|path| {
                            let found = check(&path);
                            (path, found)
                        })
                        .collect();
                    if done.send(batch).is_err() {
                        break;
                    }
                }
            });
        if spawned.is_ok() {
            self.tx = Some(tx);
        }
    }

    /// The answer for `path`, younger than [`KEEP`], which marks it used: whether the path
    /// exists, whether the answer is still fresh, and when that changes.
    fn lookup(&mut self, path: &Path, now: Instant) -> Option<Lookup> {
        self.uses += 1;
        let uses = self.uses;
        let entry = self.answers.get_mut(path)?;
        let (fresh, stale) = (entry.at + TTL, entry.at + KEEP);
        if now >= stale {
            return None;
        }
        entry.used = uses;
        Some(Lookup {
            exists: entry.exists,
            fresh: now < fresh,
            until: if now < fresh { fresh } else { stale },
        })
    }

    /// Drops the answers older than [`KEEP`], then the least recently used past [`CACHE`].
    fn prune(&mut self, now: Instant) {
        self.answers.retain(|_, e| now < e.at + KEEP);
        if self.answers.len() <= CACHE {
            return;
        }
        let mut by_use: Vec<(u64, PathBuf)> = self
            .answers
            .iter()
            .map(|(path, e)| (e.used, path.clone()))
            .collect();
        by_use.sort_unstable_by_key(|(used, _)| *used);
        let extra = self.answers.len() - CACHE;
        for (_, path) in by_use.into_iter().take(extra) {
            self.answers.remove(&path);
        }
    }

    /// Queues `path`, unless it waits already or the queue is full (a later draw asks again).
    fn ask(&mut self, path: PathBuf) {
        if self.waiting.len() >= QUEUE || self.waiting.contains(&path) {
            return;
        }
        if let Some(tx) = &self.tx
            && tx.try_send(path.clone()).is_ok()
        {
            self.waiting.insert(path);
        }
    }

    /// Keeps a batch of answers.
    pub(crate) fn answer(&mut self, answers: Answers, now: Instant) {
        self.uses += 1;
        for (path, exists) in answers {
            self.waiting.remove(&path);
            let entry = Entry {
                exists,
                at: now,
                used: self.uses,
            };
            self.answers.insert(path, entry);
        }
        self.generation += 1;
        self.prune(now);
    }

    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.waiting.len()
    }

    #[cfg(test)]
    pub(crate) fn cached(&self) -> usize {
        self.answers.len()
    }
}

/// One answer of the cache.
#[derive(Debug)]
struct Entry {
    exists: bool,
    /// When it was answered.
    at: Instant,
    /// [`Files::uses`] when it was last answered or looked up.
    used: u64,
}

/// What [`Files::lookup`] knows of a path.
#[derive(Debug, Clone, Copy)]
struct Lookup {
    exists: bool,
    /// Younger than [`TTL`]; else the path is checked again and this answer used meanwhile.
    fresh: bool,
    /// When the answer stops being fresh, or, past that, stops being used.
    until: Instant,
}

/// A detected link: the link, and its cells (row, column) on the terminal's screen.
#[derive(Debug)]
pub(crate) struct Found {
    pub link: Rc<Link>,
    pub cells: Vec<(u16, u16)>,
}

/// A terminal's links and what they were found from.
#[derive(Debug)]
struct Spans {
    /// [`TermMirror::changes`] when they were found.
    changes: u64,
    cwd: Option<PathBuf>,
    generation: u64,
    /// When the first answer they used stops being fresh, or stops being used.
    expires: Option<Instant>,
    found: Vec<Found>,
}

/// The detected links of every terminal, and the file checks.
#[derive(Debug, Default)]
pub(crate) struct Detected {
    pub files: Files,
    terminals: HashMap<TerminalId, Spans>,
    /// How many times links were found, for the tests of reuse.
    #[cfg(test)]
    pub runs: usize,
}

impl Detected {
    /// Forgets the terminals `alive` does not keep.
    pub(crate) fn retain(&mut self, alive: impl Fn(TerminalId) -> bool) {
        self.terminals.retain(|id, _| alive(*id));
    }

    /// The detected links of terminal `id`, whose directory is `cwd`, found again only when
    /// something they depend on changed.
    pub(crate) fn links(
        &mut self,
        id: TerminalId,
        term: &TermMirror,
        cwd: Option<&Path>,
        home: Option<&Path>,
        now: Instant,
    ) -> &[Found] {
        let generation = self.files.generation;
        let fresh = self.terminals.get(&id).is_some_and(|s| {
            s.generation == generation
                && s.cwd.as_deref() == cwd
                && s.expires.is_none_or(|e| now < e)
                && s.changes == term.changes
        });
        if !fresh {
            #[cfg(test)]
            {
                self.runs += 1;
            }
            let spans = self.find(id, term, cwd, home, now);
            self.terminals.insert(id, spans);
        }
        self.terminals.get(&id).map_or(&[], |s| s.found.as_slice())
    }

    fn find(
        &mut self,
        id: TerminalId,
        term: &TermMirror,
        cwd: Option<&Path>,
        home: Option<&Path>,
        now: Instant,
    ) -> Spans {
        self.files.prune(now);
        let mut found = Vec::new();
        let mut expires: Option<Instant> = None;
        let mut paths = 0;
        for line in logical_lines(term) {
            let chars: Vec<char> = line.iter().map(|c| c.ch).collect();
            for span in detect(&chars) {
                let uri = match span.kind {
                    Kind::Url(uri) => uri,
                    Kind::Path { path, .. } => {
                        // A screen of more candidates than the cache holds would keep the
                        // checks going for ever.
                        paths += 1;
                        if paths > PER_TERMINAL {
                            continue;
                        }
                        let Some(abs) = resolve(&path, cwd, home) else {
                            continue;
                        };
                        let Some(answer) = self.files.lookup(&abs, now) else {
                            self.files.ask(abs);
                            continue;
                        };
                        if !answer.fresh {
                            self.files.ask(abs.clone());
                        }
                        let until = answer.until;
                        expires = Some(expires.map_or(until, |e| e.min(until)));
                        if !answer.exists {
                            continue;
                        }
                        file_uri(&abs)
                    }
                };
                if uri.len() > MAX_URL {
                    continue;
                }
                let chars = line.get(span.start..span.end).unwrap_or_default();
                let Some(first) = chars.first() else { continue };
                let cells = chars
                    .iter()
                    .flat_map(|c| (0..c.width).map(move |w| (c.row, c.col.saturating_add(w))))
                    .collect();
                found.push(Found {
                    link: Rc::new(Link::new(id, &uri, (first.row, first.col))),
                    cells,
                });
            }
        }
        Spans {
            changes: term.changes,
            cwd: cwd.map(Path::to_path_buf),
            generation: self.files.generation,
            expires,
            found,
        }
    }
}

/// A character of a logical line and the cell it starts at; `width` cells (0 for a
/// combining character).
#[derive(Debug, Clone, Copy)]
struct Char {
    ch: char,
    row: u16,
    col: u16,
    width: u16,
}

/// The screen's rows joined while they wrap. Blank cells between runs, and after the last
/// run of a wrapped row (the daemon sends no trailing blanks), are spaces; a character a
/// program linked is a space, so no detected link covers it. The columns follow the draw:
/// a printable ASCII run one cell per byte, any other grapheme by grapheme as ratatui
/// segments and measures it (control and zero-width graphemes take no cell and are left
/// out). The first row starts a line even when it continues one above the screen.
fn logical_lines(term: &TermMirror) -> Vec<Vec<Char>> {
    let mut lines = Vec::new();
    let mut cur = Vec::new();
    let blanks = |cur: &mut Vec<Char>, row: u16, cols: std::ops::Range<u16>| {
        cur.extend(cols.map(|col| Char {
            ch: ' ',
            row,
            col,
            width: 1,
        }));
    };
    for (row, line) in term.lines.iter().enumerate() {
        let row = u16::try_from(row).unwrap_or(u16::MAX);
        let mut next = 0;
        for run in &line.runs {
            blanks(&mut cur, row, next..run.col);
            let mut col = run.col;
            let ch = |c: char| if run.link.is_some() { ' ' } else { c };
            // Printable ASCII, as `put_ascii` draws it: one cell per byte, no segmentation.
            if run.text.bytes().all(|b| (0x20..0x7f).contains(&b)) {
                for c in run.text.chars() {
                    cur.push(Char {
                        ch: ch(c),
                        row,
                        col,
                        width: 1,
                    });
                    col = col.saturating_add(1);
                }
                next = next.max(col);
                continue;
            }
            for g in Span::raw(run.text.as_str()).styled_graphemes(Style::default()) {
                let w = g.symbol.cell_width();
                if w == 0 {
                    continue;
                }
                for (i, c) in g.symbol.chars().enumerate() {
                    cur.push(Char {
                        ch: ch(c),
                        row,
                        col,
                        // The grapheme's cells go with its first character.
                        width: if i == 0 { w } else { 0 },
                    });
                }
                col = col.saturating_add(w);
            }
            next = next.max(col);
        }
        if line.wrapped {
            blanks(&mut cur, row, next..term.size.0);
        } else {
            lines.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// The absolute path `path` names: `~/` against `home`, a relative path against `cwd`,
/// lexically normalised. `None` when the directory it needs is not known.
fn resolve(path: &str, cwd: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    let full = if let Some(rest) = path.strip_prefix("~/") {
        home?.join(rest)
    } else if path.starts_with('/') {
        PathBuf::from(path)
    } else {
        cwd?.join(path)
    };
    if !full.is_absolute() {
        return None;
    }
    let mut out = PathBuf::from("/");
    for part in full.components() {
        match part {
            Component::Normal(name) => out.push(name),
            Component::ParentDir => {
                out.pop();
            }
            _ => {}
        }
    }
    Some(out)
}

/// `file://` and `path`, each byte outside the unreserved set and `/` percent-encoded.
fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &b in OsStr::as_bytes(path.as_os_str()) {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            uri.push(char::from(b));
        } else {
            uri.push_str(&format!("%{b:02X}"));
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::protocol::{Line, Run, Style};
    use std::sync::{Arc, Mutex, atomic::AtomicUsize, atomic::Ordering};

    fn run(col: u16, text: &str, link: Option<&str>) -> Run {
        Run {
            col,
            text: text.into(),
            style: Style::default(),
            link: link.map(str::to_owned),
        }
    }

    fn term(size: (u16, u16), rows: Vec<Line>) -> TermMirror {
        let mut t = TermMirror::default_for_test(size);
        for (slot, row) in t.lines.iter_mut().zip(rows) {
            *slot = row;
        }
        t
    }

    fn row(wrapped: bool, runs: Vec<Run>) -> Line {
        Line { runs, wrapped }
    }

    /// The links of `t` with no directory, each as its URI and cells.
    fn found(
        d: &mut Detected,
        t: &TermMirror,
        cwd: Option<&Path>,
    ) -> Vec<(String, Vec<(u16, u16)>)> {
        d.links(TerminalId(1), t, cwd, None, Instant::now())
            .iter()
            .map(|f| (f.link.uri.clone(), f.cells.clone()))
            .collect()
    }

    /// Files whose checks `check` answers, with the channel of the answers.
    fn files(check: Checker) -> (Detected, tokio::sync::mpsc::UnboundedReceiver<Answers>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let mut d = Detected::default();
        d.files.start(check, tx);
        (d, rx)
    }

    /// Waits for the answers of `n` paths and keeps them.
    fn settle(d: &mut Detected, rx: &mut tokio::sync::mpsc::UnboundedReceiver<Answers>, n: usize) {
        let mut got = 0;
        while got < n {
            let batch = rx.blocking_recv().expect("answers");
            got += batch.len();
            d.files.answer(batch, Instant::now());
        }
    }

    #[test]
    fn wrapped_rows_join_and_map_back_to_cells_past_a_wide_character() {
        let t = term(
            (10, 3),
            vec![
                row(true, vec![run(0, "日 https:/", None)]),
                row(true, vec![run(0, "/a.com/xyz", None)]),
                row(false, vec![run(0, "w. end", None)]),
            ],
        );
        let mut d = Detected::default();
        let links = found(&mut d, &t, None);
        assert_eq!(links.len(), 1);
        let (uri, cells) = &links[0];
        assert_eq!(uri, "https://a.com/xyzw");
        // `日` takes columns 0 and 1, the space 2: the URL starts at 3.
        let mut want: Vec<(u16, u16)> = (3..10).map(|c| (0, c)).collect();
        want.extend((0..10).map(|c| (1, c)));
        want.push((2, 0));
        assert_eq!(*cells, want);
        let link = &d.links(TerminalId(1), &t, None, None, Instant::now())[0].link;
        assert_eq!(**link, Link::new(TerminalId(1), uri, (0, 3)));
    }

    #[test]
    fn a_wrapped_row_ending_in_blanks_is_not_glued_to_the_next() {
        // The daemon sends no trailing blanks: `https://a.com` then blanks to column 20.
        let t = term(
            (20, 2),
            vec![
                row(true, vec![run(0, "https://a.com", None)]),
                row(false, vec![run(0, "evil", None)]),
            ],
        );
        let mut d = Detected::default();
        let links = found(&mut d, &t, None);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].0, "https://a.com");
        assert!(links[0].1.iter().all(|(r, _)| *r == 0));
    }

    #[test]
    fn columns_follow_the_graphemes_the_draw_writes() {
        let text = "\u{26a0}\u{fe0f} \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} x https://a.com";
        let t = term((40, 1), vec![row(false, vec![run(0, text, None)])]);
        // Where the draw puts the `h`.
        let mut buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 40, 1));
        buf.set_stringn(0, 0, text, 40, ratatui::style::Style::default());
        let h = (0..40).find(|&x| buf[(x, 0)].symbol() == "h").unwrap();
        let mut d = Detected::default();
        let links = found(&mut d, &t, None);
        assert_eq!(links.len(), 1);
        let cells = &links[0].1;
        assert_eq!(cells.first(), Some(&(0, h)));
        assert_eq!(cells.last(), Some(&(0, h + 12)));
    }

    #[test]
    fn a_url_cut_at_the_top_row_is_not_linked() {
        // The row above the screen held `https://`.
        let t = term((10, 2), vec![row(false, vec![run(0, "a.com/x", None)])]);
        let mut d = Detected::default();
        assert!(found(&mut d, &t, None).is_empty());
    }

    #[test]
    fn a_program_link_is_not_overridden() {
        let t = term(
            (40, 1),
            vec![row(
                false,
                vec![
                    run(0, "https://a.com/", Some("https://program.example")),
                    run(14, "x https://b.com", None),
                ],
            )],
        );
        let mut d = Detected::default();
        let links = found(&mut d, &t, None);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].0, "https://b.com");
        assert!(links[0].1.iter().all(|(_, c)| *c >= 16));
    }

    /// A directory of its own under the system's temporary one, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "deck-detect-{}-{name}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn paths_are_checked_against_the_directory_and_home() {
        let dir = TempDir::new("cwd");
        let home = TempDir::new("home");
        std::fs::write(dir.path().join("there.rs"), "").unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(home.path().join("dot.toml"), "").unwrap();
        let (mut d, mut rx) = files(Box::new(exists));
        let t = term(
            (80, 1),
            vec![row(
                false,
                vec![run(
                    0,
                    "there.rs:4 gone.rs ./sub ../x/sub ~/dot.toml and/or",
                    None,
                )],
            )],
        );
        let cwd = dir.path();
        let get = |d: &mut Detected| {
            d.links(
                TerminalId(1),
                &t,
                Some(cwd),
                Some(home.path()),
                Instant::now(),
            )
            .iter()
            .map(|f| (f.link.uri.clone(), f.cells.len()))
            .collect::<Vec<_>>()
        };
        // No answer yet: nothing linked, everything queued.
        assert!(get(&mut d).is_empty());
        settle(&mut d, &mut rx, 6);
        // `gone.rs`, `../x/sub` (`<parent>/x/sub`) and `and/or` are missing; the `:4` is in
        // the link, not in the URI.
        assert_eq!(
            get(&mut d),
            vec![
                (file_uri(&dir.path().join("there.rs")), 10),
                (file_uri(&dir.path().join("sub")), 5),
                (file_uri(&home.path().join("dot.toml")), 10),
            ]
        );
        // Without a directory only `~/` and absolute paths are checked.
        let none = d.links(TerminalId(2), &t, None, None, Instant::now()).len();
        assert_eq!(none, 0);
        assert_eq!(d.files.waiting(), 0);
    }

    #[test]
    fn the_uri_is_normalised_and_percent_encoded() {
        let p = resolve("./a b/../caf\u{e9} 1.md", Some(Path::new("/w/x")), None).unwrap();
        assert_eq!(p, PathBuf::from("/w/x/caf\u{e9} 1.md"));
        assert_eq!(file_uri(&p), "file:///w/x/caf%C3%A9%201.md");
        assert_eq!(
            resolve("~/x", Some(Path::new("/w")), Some(Path::new("/h"))),
            Some(PathBuf::from("/h/x"))
        );
        assert_eq!(resolve("~/x", Some(Path::new("/w")), None), None);
        assert_eq!(resolve("x", None, None), None);
        assert_eq!(resolve("/a/../../b", None, None), Some(PathBuf::from("/b")));
    }

    /// A checker that counts its calls, and the count.
    fn counting(found: bool) -> (Checker, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&count);
        let check: Checker = Box::new(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
            found
        });
        (check, count)
    }

    #[test]
    fn answers_are_fresh_for_five_seconds_and_kept_while_checked_again() {
        let (check, count) = counting(true);
        let (mut d, mut rx) = files(check);
        let t = term((20, 1), vec![row(false, vec![run(0, "/x/a.rs", None)])]);
        let start = Instant::now();
        assert!(d.links(TerminalId(1), &t, None, None, start).is_empty());
        settle(&mut d, &mut rx, 1);
        let answered = Instant::now();
        // Another terminal shows the same path: answered from the cache.
        for (id, at) in [(1, 0), (2, 1), (3, 4)] {
            let now = answered + Duration::from_secs(at);
            assert_eq!(
                d.links(TerminalId(id), &t, None, None, now).len(),
                1,
                "{id}"
            );
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert_eq!(d.files.waiting(), 0);
        // Past 5 seconds the spans are found again: the link stays while the path is checked
        // again.
        let late = answered + TTL + Duration::from_secs(1);
        assert_eq!(d.links(TerminalId(1), &t, None, None, late).len(), 1);
        assert_eq!(d.files.waiting(), 1);
        settle(&mut d, &mut rx, 1);
        assert_eq!(count.load(Ordering::SeqCst), 2);
        assert_eq!(
            d.links(TerminalId(1), &t, None, None, Instant::now()).len(),
            1
        );
        // An answer past 10 seconds is not used.
        let mut f = Files::default();
        f.answer(vec![(PathBuf::from("/x"), true)], start);
        assert!(
            f.lookup(Path::new("/x"), start + TTL)
                .is_some_and(|l| !l.fresh)
        );
        assert!(f.lookup(Path::new("/x"), start + KEEP).is_none());
    }

    #[test]
    fn the_cache_drops_the_least_recently_used_and_the_old() {
        let mut f = Files::default();
        let now = Instant::now();
        let paths = |from: usize, to: usize| {
            (from..to)
                .map(|i| (PathBuf::from(format!("/p{i}")), true))
                .collect()
        };
        f.answer(paths(0, CACHE), now);
        // `/p0` is in use; the rest of the first batch is not.
        assert!(f.lookup(Path::new("/p0"), now).is_some());
        f.answer(paths(CACHE, CACHE + 10), now);
        assert_eq!(f.cached(), CACHE);
        assert!(f.lookup(Path::new("/p0"), now).is_some());
        assert!(
            f.lookup(Path::new(&format!("/p{}", CACHE + 9)), now)
                .is_some()
        );
        // Answers past 10 seconds go with the next batch.
        f.answer(vec![], now + KEEP);
        assert_eq!(f.cached(), 0);
    }

    #[test]
    fn a_screen_of_more_paths_than_the_cache_settles() {
        let (check, count) = counting(false);
        let (mut d, mut rx) = files(check);
        let words: Vec<String> = (0..PER_TERMINAL + 500)
            .map(|i| format!("/s/f{i}.rs"))
            .collect();
        let t = term(
            (30_000, 1),
            vec![row(false, vec![run(0, &words.join(" "), None)])],
        );
        let mut rounds = 0;
        loop {
            d.links(TerminalId(1), &t, None, None, Instant::now());
            if d.files.waiting() == 0 {
                break;
            }
            while d.files.waiting() > 0 {
                let batch = rx.blocking_recv().unwrap();
                d.files.answer(batch, Instant::now());
            }
            rounds += 1;
            assert!(rounds < 20, "the checks never settle");
        }
        // Only the first `PER_TERMINAL` were checked, once each; the next draw asks nothing.
        assert_eq!(count.load(Ordering::SeqCst), PER_TERMINAL);
        d.retain(|_| false);
        d.links(TerminalId(1), &t, None, None, Instant::now());
        assert_eq!(d.files.waiting(), 0);
    }

    /// A checker that blocks until the returned sender is dropped.
    fn blocking() -> (Checker, std::sync::mpsc::Sender<()>) {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let rx = Mutex::new(rx);
        let check: Checker = Box::new(move |_| {
            let _ = rx.lock().map(|r| r.recv());
            false
        });
        (check, tx)
    }

    #[test]
    fn a_checker_that_never_answers_leaves_paths_unlinked_and_the_queue_bounded() {
        let (check, release) = blocking();
        let (mut d, _rx) = files(check);
        let words: Vec<String> = (0..300).map(|i| format!("/q/f{i}.rs")).collect();
        let t = term(
            (20_000, 1),
            vec![row(false, vec![run(0, &words.join(" "), None)])],
        );
        for _ in 0..3 {
            // Returns although the checker never answers.
            assert!(
                d.links(TerminalId(1), &t, None, None, Instant::now())
                    .is_empty()
            );
            d.retain(|_| false);
        }
        assert_eq!(d.files.waiting(), QUEUE);
        drop(release);
    }

    #[test]
    fn spans_are_reused_until_something_changes() {
        let (mut d, mut rx) = files(Box::new(|_| true));
        let mut t = term(
            (40, 2),
            vec![row(false, vec![run(0, "https://a.com /x/y", None)])],
        );
        let cwd = Path::new("/w");
        let now = Instant::now();
        let links = |d: &mut Detected, t: &TermMirror, cwd: &Path| {
            d.links(TerminalId(1), t, Some(cwd), None, now).len()
        };
        assert_eq!(links(&mut d, &t, cwd), 1);
        assert_eq!(links(&mut d, &t, cwd), 1);
        assert_eq!(d.runs, 1);
        // Answers arrived.
        settle(&mut d, &mut rx, 1);
        assert_eq!(links(&mut d, &t, cwd), 2);
        assert_eq!(d.runs, 2);
        assert_eq!(links(&mut d, &t, cwd), 2);
        assert_eq!(d.runs, 2);
        // The directory changed.
        assert_eq!(links(&mut d, &t, Path::new("/v")), 2);
        assert_eq!(d.runs, 3);
        // The rows changed.
        t.lines[1] = row(false, vec![run(0, "more", None)]);
        t.changes += 1;
        assert_eq!(links(&mut d, &t, Path::new("/v")), 2);
        assert_eq!(d.runs, 4);
    }
}
