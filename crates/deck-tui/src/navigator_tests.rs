//! The directory picker: its columns, keys, mouse, reads and both looks, on temporary
//! directory trees.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use deck_core::action::Action as Act;
use deck_core::config::Config;
use deck_core::model::SessionView;
use deck_core::protocol::{ClientMsg, ServerMsg};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::style::{Color, Modifier};
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::app::{App, Out};
use crate::draw::{color, draw};
use crate::listing::{Folder, Folders, Lister, Listing, MAX_READS, Sink, list, sort_and_cut};
use crate::mirror::tests::{mockup, project};
use crate::surface::{Outer, mix};

const BG: (u8, u8, u8) = (0x1e, 0x1e, 0x2e);
const FG: (u8, u8, u8) = (0xcd, 0xd6, 0xf4);

fn rgb(c: (u8, u8, u8)) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

fn muted() -> Color {
    rgb(mix(BG, FG, 667))
}

fn shade(permille: i32) -> Color {
    rgb(mix(BG, FG, permille))
}

/// A directory of its own under the system's temporary one, removed when dropped. Its
/// tree is one level down, in `r`, so going up never lists the system's directory.
struct TempDir {
    dir: PathBuf,
    root: PathBuf,
}

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "deck-nav-{}-{name}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("r")).unwrap();
        // The canonical path: macOS's temporary directory is under a symbolic link.
        let dir = dir.canonicalize().unwrap();
        let root = dir.join("r");
        Self { dir, root }
    }

    fn path(&self) -> &Path {
        &self.root
    }

    /// Makes the folders `paths`, relative to the tree.
    fn dirs(&self, paths: &[&str]) {
        for p in paths {
            std::fs::create_dir_all(self.root.join(p)).unwrap();
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The tree of the spec's screen, under `home`: deck started in `~/Projects/deck`.
fn tree(home: &TempDir) {
    home.dirs(&[
        "Applications",
        "Desktop",
        "Projects/analytics-site/.git",
        "Projects/deck/.git",
        "Projects/deck/crates",
        "Projects/deck/docs",
        "Projects/landing-page",
    ]);
    std::fs::write(home.path().join("Projects/notes.txt"), "x").unwrap();
}

fn app_in(size: (u16, u16), cwd: &Path, home: &Path, view: SessionView) -> App {
    let mut a = App::new(&Config::default(), size, &[])
        .with_dirs(cwd.to_path_buf(), Some(home.to_path_buf()));
    a.on_server(ServerMsg::SessionView(view));
    a.outer = Outer::new(Some(FG), Some(BG), [None; 16]);
    a
}

/// Starts the reads with `lister`; their answers come on the receiver.
fn reads(a: &mut App, lister: Lister) -> UnboundedReceiver<Listing> {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    a.dir_reads.start(lister, tx);
    rx
}

/// Hands the answers to the app until no read runs.
fn pump(a: &mut App, rx: &mut UnboundedReceiver<Listing>) {
    pump_at(a, rx, Instant::now());
}

/// Hands the answers to the app, as come at `now`, until no read runs.
fn pump_at(a: &mut App, rx: &mut UnboundedReceiver<Listing>, now: Instant) {
    while a.dir_reads.running() > 0 {
        let listing = rx.blocking_recv().expect("an answer");
        a.on_listing(listing, now);
    }
}

/// Opens the picker at `t0` and lets every read, the inside column's too, answer. The
/// `settle_dirs` is what the end of the event that opened it does.
fn open(a: &mut App, rx: &mut UnboundedReceiver<Listing>, t0: Instant) {
    a.open_new_project();
    a.settle_dirs(t0);
    pump_at(a, rx, t0);
    settle(a, rx, t0);
}

/// Lets the highlight rest from `t0`, as the loop's timer would, and the inside column's
/// read answer.
fn settle(a: &mut App, rx: &mut UnboundedReceiver<Listing>, t0: Instant) {
    if let Some(at) = a.dirs_deadline() {
        assert!(at <= t0 + REST, "the timer is armed for the rest");
    }
    a.tick(t0 + REST);
    pump_at(a, rx, t0);
}

fn key_at(a: &mut App, code: ct::KeyCode, now: Instant) -> Vec<Out> {
    let mods = match code {
        ct::KeyCode::Char(c) if c.is_uppercase() => ct::KeyModifiers::SHIFT,
        _ => ct::KeyModifiers::NONE,
    };
    a.on_event(ct::Event::Key(ct::KeyEvent::new(code, mods)), now)
}

/// A key, then the reads it started.
fn step(a: &mut App, rx: &mut UnboundedReceiver<Listing>, code: ct::KeyCode) -> Vec<Out> {
    let t = Instant::now();
    let outs = key_at(a, code, t);
    pump_at(a, rx, t);
    settle(a, rx, t);
    outs
}

fn mouse(a: &mut App, kind: ct::MouseEventKind, column: u16, row: u16) -> Vec<Out> {
    mouse_at(a, kind, (column, row), Instant::now())
}

fn mouse_at(a: &mut App, kind: ct::MouseEventKind, at: (u16, u16), now: Instant) -> Vec<Out> {
    a.on_event(
        ct::Event::Mouse(ct::MouseEvent {
            kind,
            column: at.0,
            row: at.1,
            modifiers: ct::KeyModifiers::NONE,
        }),
        now,
    )
}

fn click(a: &mut App, rx: &mut UnboundedReceiver<Listing>, column: u16, row: u16) -> Vec<Out> {
    let t = Instant::now();
    let left = ct::MouseButton::Left;
    let outs = mouse_at(a, ct::MouseEventKind::Down(left), (column, row), t);
    mouse_at(a, ct::MouseEventKind::Up(left), (column, row), t);
    pump_at(a, rx, t);
    settle(a, rx, t);
    outs
}

fn screen(a: &App) -> Buffer {
    let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
    t.draw(|f| draw(f, a)).unwrap();
    t.backend().buffer().clone()
}

/// The text of `buf`'s cells `from..to` on row `y`.
fn text(buf: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| buf[(x, y)].symbol()).collect()
}

fn dirs(a: &App) -> &DirPicker {
    a.dirs.as_ref().expect("the picker is open")
}

fn names(a: &App, col: Col) -> Vec<String> {
    match dirs(a).shows(col) {
        Shows::Folders(rows, more) => rows
            .iter()
            .map(|f| f.label.clone())
            .chain(more.then(|| "…".to_string()))
            .collect(),
        other => vec![format!("{other:?}")],
    }
}

fn highlight(a: &App) -> Option<&str> {
    dirs(a).highlight.as_deref().and_then(OsStr::to_str)
}

fn action(a: Act) -> Out {
    Out::Send(ClientMsg::Action(a))
}

/// A lister that answers once, with what `f` gives.
fn once(
    f: impl Fn(&Path, Option<&OsStr>) -> Result<Folders, ()> + Send + Sync + 'static,
) -> Lister {
    Arc::new(move |path: &Path, keep: Option<&OsStr>, send: Sink<'_>| send(f(path, keep), true))
}

/// Every answer `list` sends for `path`, in order.
fn answers(path: &Path) -> Vec<(Result<Folders, ()>, bool)> {
    let got = Mutex::new(Vec::new());
    list(path, None, &|result, last| {
        got.lock().unwrap().push((result, last))
    });
    got.into_inner().unwrap()
}

/// The labels and git marks of a listing.
fn labels(folders: &Folders) -> Vec<(String, bool)> {
    folders
        .folders
        .iter()
        .map(|f| (f.label.clone(), f.git))
        .collect()
}

/// A lister of a fixed tree: each folder's folders, with whether each is a repository.
fn fake(tree: &[(&str, &[(&str, bool)])]) -> Lister {
    let map: HashMap<PathBuf, Vec<Folder>> = tree
        .iter()
        .map(|(dir, folders)| {
            let folders = folders
                .iter()
                .map(|(name, git)| Folder::new(OsString::from(name), *git))
                .collect();
            (PathBuf::from(dir), folders)
        })
        .collect();
    once(move |path: &Path, keep: Option<&OsStr>| {
        map.get(path)
            .cloned()
            .map(|folders| sort_and_cut(folders, keep))
            .ok_or(())
    })
}

#[test]
fn the_three_columns_show_the_parent_the_current_and_the_inside_folders() {
    let home = TempDir::new("cols");
    tree(&home);
    let start = home.path().join("Projects/deck");
    let mut a = app_in((120, 40), &start, home.path(), mockup());
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    // The current folder is the parent of the start directory, which is highlighted; folders
    // only, sorted ignoring case, `.git` left out.
    assert_eq!(dirs(&a).cwd, home.path().join("Projects"));
    assert_eq!(highlight(&a), Some("deck"));
    assert_eq!(
        names(&a, Col::Parent),
        ["Applications", "Desktop", "Projects"]
    );
    assert_eq!(
        names(&a, Col::Current),
        ["analytics-site", "deck", "landing-page"]
    );
    assert_eq!(names(&a, Col::Inside), ["crates", "docs"]);
    assert_eq!(dirs(&a).marked(Col::Parent), Some(2));
    let git: Vec<bool> = match dirs(&a).shows(Col::Current) {
        Shows::Folders(rows, _) => rows.iter().map(|f| f.git).collect(),
        _ => vec![],
    };
    assert_eq!(git, [true, true, false]);

    let buf = screen(&a);
    // The dialog: 100 by 23 at column 10, row 5; the header, `esc`, the path row.
    let layout = a.dirs_layout().unwrap();
    assert_eq!(
        layout.frame.rect,
        ratatui::layout::Rect::new(10, 5, 100, 23)
    );
    assert_eq!(text(&buf, 6, 14, 23), "New space");
    assert!(buf[(14, 6)].modifier.contains(Modifier::BOLD));
    assert_eq!(
        (text(&buf, 6, 103, 106), buf[(103, 6)].fg),
        ("esc".into(), muted())
    );
    // The path row: `element` across the text columns, `~/Projects/` muted, `deck` bold,
    // `2/3` muted at the right, two columns in.
    assert_eq!(text(&buf, 8, 14, 31), "  ~/Projects/deck");
    assert_eq!((buf[(14, 8)].bg, buf[(105, 8)].bg), (shade(85), shade(85)));
    assert_eq!(buf[(16, 8)].fg, muted());
    assert!(buf[(27, 8)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(26, 8)].modifier.contains(Modifier::BOLD));
    assert_eq!(text(&buf, 8, 101, 106), "2/3  ");
    assert_eq!(buf[(101, 8)].fg, muted());
    // The columns: parent at 14 (27 wide), current at 43 (36), inside at 81 (25).
    assert_eq!(
        layout.cols,
        [
            (Col::Parent, 14, 27),
            (Col::Current, 43, 36),
            (Col::Inside, 81, 25)
        ]
    );
    assert_eq!(text(&buf, 10, 14, 29), "▪  Applications");
    assert_eq!(buf[(14, 10)].fg, muted());
    assert_eq!(buf[(17, 10)].fg, Color::Reset);
    // The parent's marked row: the open folder in the text colour on `element` from two
    // columns before its icon to the column's end, no bar.
    assert_eq!(text(&buf, 12, 12, 25), "  ▫  Projects");
    assert_eq!(buf[(14, 12)].fg, Color::Reset);
    for x in 12..41 {
        assert_eq!(buf[(x, 12)].bg, shade(85), "x {x}");
    }
    assert_eq!(buf[(41, 12)].bg, shade(40));
    // The highlighted row: the bar at 41, `selected` to the column's end, the name bold.
    assert_eq!(text(&buf, 11, 41, 50), "┃ ▫  deck");
    assert_eq!(buf[(41, 11)].fg, color(a.theme.accent));
    for x in 41..79 {
        assert_eq!(buf[(x, 11)].bg, shade(135), "x {x}");
    }
    assert_eq!(buf[(79, 11)].bg, shade(40));
    assert!(buf[(46, 11)].modifier.contains(Modifier::BOLD));
    // The git mark: two cells ending one column before the column's right edge, muted.
    assert_eq!((buf[(76, 10)].symbol(), buf[(76, 10)].fg), ("±", muted()));
    assert_eq!((buf[(76, 11)].symbol(), buf[(76, 11)].fg), ("±", muted()));
    assert_eq!(buf[(76, 12)].symbol(), " ");
    assert_eq!(text(&buf, 10, 81, 90), "▪  crates");
    // The band: `create space enter` at the left, the others at the right.
    assert_eq!(text(&buf, 26, 14, 32), "create space enter");
    assert_eq!(
        text(&buf, 26, 37, 106),
        "open →   up ←   filter /   type a path tab   recent ctrl+r   hidden ."
    );
    assert_eq!(buf[(14, 25)].bg, shade(85));
}

#[test]
fn the_keys_move_the_highlight_go_in_and_go_up() {
    let home = TempDir::new("keys");
    let many: Vec<String> = (0..30).map(|i| format!("p/d{i:02}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    home.dirs(&many);
    home.dirs(&["p/d05/x", "p/d05/y"]);
    let mut a = app_in((120, 40), &home.path().join("p/d05"), home.path(), mockup());
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    assert_eq!(highlight(&a), Some("d05"));
    step(&mut a, &mut rx, ct::KeyCode::Down);
    assert_eq!(highlight(&a), Some("d06"));
    step(&mut a, &mut rx, ct::KeyCode::Char('k'));
    step(&mut a, &mut rx, ct::KeyCode::Up);
    assert_eq!(highlight(&a), Some("d04"));
    step(&mut a, &mut rx, ct::KeyCode::Char('j'));
    assert_eq!(highlight(&a), Some("d05"));
    // Pages of 14 rows, stopping at the ends; the column scrolls to keep the highlight.
    step(&mut a, &mut rx, ct::KeyCode::PageDown);
    assert_eq!(highlight(&a), Some("d19"));
    assert_eq!(dirs(&a).offset(Col::Current), 6);
    step(&mut a, &mut rx, ct::KeyCode::PageDown);
    step(&mut a, &mut rx, ct::KeyCode::PageDown);
    assert_eq!(highlight(&a), Some("d29"));
    step(&mut a, &mut rx, ct::KeyCode::PageUp);
    assert_eq!(highlight(&a), Some("d15"));
    // `G`, `End`, `g g`, `Home`; a single `g` does nothing.
    step(&mut a, &mut rx, ct::KeyCode::Char('G'));
    assert_eq!(highlight(&a), Some("d29"));
    step(&mut a, &mut rx, ct::KeyCode::Char('g'));
    assert_eq!(highlight(&a), Some("d29"));
    step(&mut a, &mut rx, ct::KeyCode::Char('g'));
    assert_eq!(highlight(&a), Some("d00"));
    assert_eq!(dirs(&a).offset(Col::Current), 0);
    step(&mut a, &mut rx, ct::KeyCode::End);
    step(&mut a, &mut rx, ct::KeyCode::Down);
    assert_eq!(highlight(&a), Some("d29"), "the highlight stops at the end");
    step(&mut a, &mut rx, ct::KeyCode::Home);
    step(&mut a, &mut rx, ct::KeyCode::Up);
    assert_eq!(highlight(&a), Some("d00"));
    // In and up: `Right`/`l` with the first folder highlighted, `Left`/`h`/`Backspace` with
    // the folder left highlighted.
    for _ in 0..5 {
        step(&mut a, &mut rx, ct::KeyCode::Down);
    }
    step(&mut a, &mut rx, ct::KeyCode::Right);
    assert_eq!(dirs(&a).cwd, home.path().join("p/d05"));
    assert_eq!(highlight(&a), Some("x"));
    step(&mut a, &mut rx, ct::KeyCode::Left);
    assert_eq!(
        (dirs(&a).cwd.clone(), highlight(&a)),
        (home.path().join("p"), Some("d05"))
    );
    step(&mut a, &mut rx, ct::KeyCode::Char('l'));
    step(&mut a, &mut rx, ct::KeyCode::Char('h'));
    assert_eq!(highlight(&a), Some("d05"));
    step(&mut a, &mut rx, ct::KeyCode::Backspace);
    assert_eq!(
        (dirs(&a).cwd.clone(), highlight(&a)),
        (home.path().to_path_buf(), Some("p"))
    );
    // `Esc` and `q` close.
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    assert!(a.dirs.is_none());
    a.open_new_project();
    key_at(&mut a, ct::KeyCode::Char('q'), Instant::now());
    assert!(a.dirs.is_none());
    pump(&mut a, &mut rx);
}

#[test]
fn enter_creates_the_space_in_the_highlighted_folder_named_after_it() {
    let home = TempDir::new("enter");
    home.dirs(&["w/budget/sub", "w/other"]);
    // `budget` and `budget 2` are taken: the third is `budget 3`.
    let mut view = mockup();
    view.projects.push(project(20, "budget 2", false, vec![]));
    let mut a = app_in((120, 40), &home.path().join("w/budget"), home.path(), view);
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    let outs = step(&mut a, &mut rx, ct::KeyCode::Enter);
    assert_eq!(
        outs,
        [action(Act::NewProject {
            name: "budget 3".into(),
            root: home.path().join("w/budget"),
        })]
    );
    assert!(a.dirs.is_none(), "the picker closes at once");
    // A free name is the folder's own; the home directory is `~`.
    assert_eq!(free_name(Path::new("/a/b"), None, &["c"]), "b");
    assert_eq!(free_name(Path::new("/a/b"), None, &["b", "b 2"]), "b 3");
    assert_eq!(free_name(Path::new("/h"), Some(Path::new("/h")), &[]), "~");
    // A long name is cut so the number fits in 64 characters, without a blank before it.
    let long = format!("/{}", "x".repeat(64));
    let name = free_name(Path::new(&long), None, &[&"x".repeat(64)]);
    assert_eq!(name, format!("{} 2", "x".repeat(62)));
    let spaced = format!("/{} y{}", "x".repeat(61), "z".repeat(2));
    let base = default_project_name(Path::new(&spaced), None);
    assert_eq!(base.chars().count(), 64);
    let name = free_name(Path::new(&spaced), None, &[&base]);
    assert_eq!(
        name,
        format!("{} 2", "x".repeat(61)),
        "the blank before the cut goes"
    );
    let taken: Vec<String> = (2..10).map(|n| format!("{} {n}", "x".repeat(62))).collect();
    let mut all: Vec<&str> = taken.iter().map(String::as_str).collect();
    let full = "x".repeat(64);
    all.push(&full);
    assert_eq!(
        free_name(Path::new(&long), None, &all),
        format!("{} 10", "x".repeat(61))
    );
    // A held `Enter` creates nothing.
    a.open_new_project();
    pump(&mut a, &mut rx);
    let repeat = ct::KeyEvent::new_with_kind(
        ct::KeyCode::Enter,
        ct::KeyModifiers::NONE,
        ct::KeyEventKind::Repeat,
    );
    assert!(
        a.on_event(ct::Event::Key(repeat), Instant::now())
            .is_empty()
    );
    assert!(a.dirs.is_some());
}

#[test]
fn the_start_in_the_root_and_in_the_home_directory() {
    // The answer that gives `/` its highlight arms the inside column's timer by itself: it
    // comes from the loop's channel, after the event that opened the picker.
    let root = [("/", &[("usr", false), ("bin", false), ("etc", false)][..])];
    let mut a = app_in((120, 40), Path::new("/"), Path::new("/home/me"), mockup());
    let mut rx = reads(&mut a, fake(&root));
    a.open_new_project();
    let t = Instant::now();
    let listing = rx.blocking_recv().unwrap();
    a.on_listing(listing, t);
    assert_eq!(highlight(&a), Some("bin"));
    assert_eq!(a.dirs_deadline(), Some(t + REST));
    assert_eq!(a.wake_deadline().map(|at| at <= t + REST), Some(true));
    a.tick(t + REST);
    pump(&mut a, &mut rx);
    assert_eq!(dirs(&a).shows(Col::Inside), Shows::Unreadable);

    // In `/`: `/` is current, its first folder highlighted, the parent column empty.
    let mut a = app_in((120, 40), Path::new("/"), Path::new("/home/me"), mockup());
    let lister = fake(&root);
    let mut rx = reads(&mut a, lister);
    open(&mut a, &mut rx, Instant::now());
    assert_eq!(dirs(&a).cwd, Path::new("/"));
    assert_eq!(highlight(&a), Some("bin"));
    assert_eq!(dirs(&a).shows(Col::Parent), Shows::Blank);
    let buf = screen(&a);
    assert_eq!(text(&buf, 8, 14, 22), "  /bin  ");
    assert_eq!(text(&buf, 10, 14, 41).trim(), "");
    // `Left` in `/` does nothing.
    step(&mut a, &mut rx, ct::KeyCode::Left);
    assert_eq!(dirs(&a).cwd, Path::new("/"));

    // In the home directory: its parent is current, shown in full, the home highlighted.
    let mut a = app_in(
        (120, 40),
        Path::new("/home/me"),
        Path::new("/home/me"),
        mockup(),
    );
    let lister = fake(&[
        ("/", &[("home", false)]),
        ("/home", &[("me", false), ("you", false)]),
        ("/home/me", &[]),
    ]);
    let mut rx = reads(&mut a, lister);
    open(&mut a, &mut rx, Instant::now());
    assert_eq!(highlight(&a), Some("me"));
    let buf = screen(&a);
    assert_eq!(text(&buf, 8, 16, 24), "/home/me");
    assert_eq!(text(&buf, 10, 81, 91), "no folders");
    assert_eq!(buf[(81, 10)].fg, muted());
    assert_eq!(
        display_dir(Path::new("/home/me"), Some(Path::new("/home/me"))),
        "~/"
    );
    assert_eq!(
        display_dir(Path::new("/home/me/a"), Some(Path::new("/home/me"))),
        "~/a/"
    );
    assert_eq!(
        display_dir(Path::new("/srv"), Some(Path::new("/home/me"))),
        "/srv/"
    );
}

#[test]
fn dot_shows_and_hides_the_hidden_folders() {
    let home = TempDir::new("hidden");
    home.dirs(&["w/.cache", "w/alpha", "w/.zeta", "w/beta"]);
    let mut a = app_in(
        (120, 40),
        &home.path().join("w/alpha"),
        home.path(),
        mockup(),
    );
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    assert_eq!(names(&a, Col::Current), ["alpha", "beta"]);
    step(&mut a, &mut rx, ct::KeyCode::Char('.'));
    assert_eq!(
        names(&a, Col::Current),
        [".cache", ".zeta", "alpha", "beta"]
    );
    assert_eq!(highlight(&a), Some("alpha"));
    step(&mut a, &mut rx, ct::KeyCode::Home);
    assert_eq!(highlight(&a), Some(".cache"));
    // Hiding them moves the highlight off a hidden folder, to the next one that shows.
    step(&mut a, &mut rx, ct::KeyCode::Char('.'));
    assert_eq!(names(&a, Col::Current), ["alpha", "beta"]);
    assert_eq!(highlight(&a), Some("alpha"));
    // A hidden folder deck was started in shows, marked, while the others stay hidden.
    let mut a = app_in(
        (120, 40),
        &home.path().join("w/.zeta"),
        home.path(),
        mockup(),
    );
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    assert_eq!(names(&a, Col::Current), [".zeta", "alpha", "beta"]);
    assert_eq!(highlight(&a), Some(".zeta"));
}

#[test]
fn symbolic_links_to_folders_are_folders_and_files_are_left_out() {
    let home = TempDir::new("links");
    home.dirs(&["w/real", "target/inner"]);
    std::fs::write(home.path().join("w/file"), "x").unwrap();
    std::fs::write(home.path().join("target/f"), "x").unwrap();
    std::os::unix::fs::symlink(home.path().join("target"), home.path().join("w/link")).unwrap();
    std::os::unix::fs::symlink(home.path().join("target/f"), home.path().join("w/flink")).unwrap();
    std::os::unix::fs::symlink(home.path().join("gone"), home.path().join("w/broken")).unwrap();
    home.dirs(&["w/repo/.git"]);
    // The first answer: the real folders from the entries alone, no git marks, the links
    // not followed yet; the last one adds the link to a folder and the marks.
    let got = answers(&home.path().join("w"));
    assert_eq!(got.len(), 2);
    let (first, last) = (&got[0], &got[1]);
    assert!(!first.1 && last.1);
    assert_eq!(
        labels(first.0.as_ref().unwrap()),
        [("real".into(), false), ("repo".into(), false)]
    );
    assert_eq!(
        labels(last.0.as_ref().unwrap()),
        [
            ("link".into(), false),
            ("real".into(), false),
            ("repo".into(), true)
        ]
    );
    // A folder that cannot be read: one `Err`, the last; an empty one: one answer.
    assert_eq!(answers(&home.path().join("nowhere")), [(Err(()), true)]);
    home.dirs(&["empty"]);
    let got = answers(&home.path().join("empty"));
    assert_eq!(got.len(), 1);
    assert!(got[0].1 && got[0].0.as_ref().unwrap().folders.is_empty());
    // The marked folder is in the first answer even when it is a link.
    let got = Mutex::new(Vec::new());
    list(
        &home.path().join("w"),
        Some(OsStr::new("link")),
        &|r, last| got.lock().unwrap().push((r, last)),
    );
    let got = got.into_inner().unwrap();
    assert!(labels(got[0].0.as_ref().unwrap()).contains(&("link".into(), false)));
}

#[test]
fn a_folder_of_links_only_has_no_first_answer() {
    let home = TempDir::new("onlylinks");
    home.dirs(&["target", "l"]);
    std::os::unix::fs::symlink(home.path().join("target"), home.path().join("l/to-dir")).unwrap();
    std::os::unix::fs::symlink(home.path().join("gone"), home.path().join("l/broken")).unwrap();
    let got = answers(&home.path().join("l"));
    assert_eq!(got.len(), 1, "only the last answer");
    assert!(got[0].1);
    assert_eq!(
        labels(got[0].0.as_ref().unwrap()),
        [("to-dir".into(), false)]
    );
    // Links to nothing that is a folder: one last answer, empty.
    std::fs::remove_file(home.path().join("l/to-dir")).unwrap();
    let got = answers(&home.path().join("l"));
    assert_eq!(got.len(), 1);
    assert!(got[0].1 && got[0].0.as_ref().unwrap().folders.is_empty());
}

/// A lister whose `/w` answers `b`, `c` first, then, once the test sends on the returned
/// channel, `a` (a link, say), `b`, `c`.
fn gated_w() -> (Lister, std::sync::mpsc::Sender<()>) {
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let quick = fake(&[("/", &[("w", false)])]);
    let lister: Lister = Arc::new(move |path: &Path, keep: Option<&OsStr>, send: Sink<'_>| {
        if path != Path::new("/w") {
            return quick(path, keep, send);
        }
        let of = |names: &[&str]| {
            let folders = names
                .iter()
                .map(|n| Folder::new((*n).into(), false))
                .collect();
            sort_and_cut(folders, keep)
        };
        send(Ok(of(&["b", "c"])), false);
        let _ = gate.lock().unwrap().recv();
        send(Ok(of(&["a", "b", "c"])), true);
    });
    (lister, release)
}

#[test]
fn going_in_highlights_the_first_folder_of_the_last_answer() {
    for moved in [false, true] {
        let (lister, release) = gated_w();
        let mut a = app_in((120, 40), Path::new("/w"), Path::new("/h"), mockup());
        let mut rx = reads(&mut a, lister);
        let t0 = Instant::now();
        a.open_new_project();
        a.settle_dirs(t0);
        let listing = rx.blocking_recv().unwrap();
        a.on_listing(listing, t0);
        key_at(&mut a, ct::KeyCode::Right, t0);
        let listing = rx.blocking_recv().unwrap();
        assert!(!listing.last);
        a.on_listing(listing, t0);
        assert_eq!(highlight(&a), Some("b"));
        if moved {
            key_at(&mut a, ct::KeyCode::Down, t0);
        }
        release.send(()).unwrap();
        let listing = rx.blocking_recv().unwrap();
        assert!(listing.last);
        a.on_listing(listing, t0);
        // Picked by the picker: the first folder again; moved by the user: it stays.
        let want = if moved { "c" } else { "a" };
        assert_eq!(highlight(&a), Some(want), "moved {moved}");
        assert_eq!(names(&a, Col::Current), ["a", "b", "c"]);
    }
}

#[test]
fn a_read_that_panics_or_sends_no_last_answer_frees_its_place() {
    let lister: Lister = Arc::new(|path: &Path, _: Option<&OsStr>, send: Sink<'_>| {
        if path == Path::new("/boom") {
            panic!("a lister that panics");
        }
        // `/half` sends a first answer and returns.
        send(Ok(Folders::default()), false);
    });
    let mut a = app_in((120, 40), Path::new("/a/b"), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, lister);
    a.dir_reads.ask("/boom".into(), None);
    a.dir_reads.ask("/half".into(), None);
    let mut last = Vec::new();
    while a.dir_reads.running() > 0 {
        let listing = rx.blocking_recv().unwrap();
        if listing.last {
            last.push((listing.path.clone(), listing.result.clone()));
        }
        a.on_listing(listing, Instant::now());
    }
    last.sort_by(|x, y| x.0.cmp(&y.0));
    assert_eq!(
        last,
        [
            (PathBuf::from("/boom"), Err(())),
            (PathBuf::from("/half"), Err(()))
        ]
    );
}

#[test]
fn a_second_answer_that_never_comes_leaves_the_column_listed() {
    // `/w`'s first answer comes at once; its last one waits for the test.
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let quick = fake(&[("/", &[("w", false)]), ("/w/a", &[])]);
    let lister: Lister = Arc::new(move |path: &Path, keep: Option<&OsStr>, send: Sink<'_>| {
        if path != Path::new("/w") {
            return quick(path, keep, send);
        }
        let folders = |git| {
            ["a", "b"]
                .into_iter()
                .map(|n| Folder::new(n.into(), git))
                .collect()
        };
        send(Ok(sort_and_cut(folders(false), keep)), false);
        let _ = gate.lock().unwrap().recv();
        send(Ok(sort_and_cut(folders(true), keep)), true);
    });
    let mut a = app_in((120, 40), Path::new("/w/a"), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, lister);
    let t0 = Instant::now();
    a.open_new_project();
    a.settle_dirs(t0);
    // The parent's answer and `/w`'s first; the read of `/w` keeps its place.
    for _ in 0..2 {
        let listing = rx.blocking_recv().unwrap();
        a.on_listing(listing, t0);
    }
    assert_eq!(names(&a, Col::Current), ["a", "b"]);
    assert_eq!(a.dir_reads.running(), 1);
    assert!(dirs(&a).partial.contains(Path::new("/w")));
    let buf = screen(&a);
    assert_eq!(buf[(76, 10)].symbol(), " ", "no git mark yet");
    // Keys work: the highlight moves, and the inside column reads once it rests.
    key_at(&mut a, ct::KeyCode::Down, t0);
    assert_eq!(highlight(&a), Some("b"));
    key_at(&mut a, ct::KeyCode::Up, t0);
    a.tick(t0 + REST);
    let listing = rx.blocking_recv().unwrap();
    assert_eq!(listing.path, Path::new("/w/a"));
    a.on_listing(listing, t0);
    assert!(names(&a, Col::Inside).is_empty(), "no folders");
    // The last answer replaces the first: the highlight stays, the marks come.
    release.send(()).unwrap();
    let listing = rx.blocking_recv().unwrap();
    assert!(listing.last);
    a.on_listing(listing, t0);
    assert_eq!(highlight(&a), Some("a"));
    assert!(!dirs(&a).partial.contains(Path::new("/w")));
    assert_eq!(a.dir_reads.running(), 0);
    let buf = screen(&a);
    assert_eq!(buf[(76, 10)].symbol(), "±");
}

#[test]
fn a_listing_over_the_cap_ends_in_an_ellipsis_and_keeps_its_marked_folder() {
    let folders: Vec<Folder> = (0..2005)
        .map(|i| Folder::new(OsString::from(format!("f{i:04}")), false))
        .chain([Folder::new(".h".into(), false)])
        .collect();
    let cut = sort_and_cut(folders.clone(), Some(OsStr::new("f2003")));
    assert!(cut.cut_shown && cut.cut_all);
    assert!(cut.folders.iter().any(|f| f.label == "f2003"));
    assert!(!cut.folders.iter().any(|f| f.label == "f2004"));
    let mut picker = DirPicker::new(Path::new("/w/f2003"));
    picker.listings.insert("/w".into(), Ok(cut));
    picker.settle();
    let Shows::Folders(rows, more) = picker.shows(Col::Current) else {
        panic!()
    };
    assert_eq!(rows.len(), 2001);
    assert!(more);
    assert_eq!(rows.last().unwrap().label, "f2003");
    assert_eq!(picker.position(), (Some(2000), 2001));
    // Drawn: the marked folder in view, the `…` muted under it.
    let mut a = app_in((120, 40), Path::new("/w/f2003"), Path::new("/h"), mockup());
    a.dirs = Some(picker);
    a.dirs_fit();
    let buf = screen(&a);
    assert_eq!(text(&buf, 23, 46, 51), "f2003");
    // Scrolled to the end: the `…` muted under it.
    a.dirs.as_mut().unwrap().offsets[1] += 1;
    let buf = screen(&a);
    assert_eq!(text(&buf, 22, 46, 51), "f2003");
    assert_eq!((buf[(43, 23)].symbol(), buf[(43, 23)].fg), ("…", muted()));
    // Under the cap, no ellipsis.
    let few = sort_and_cut(folders[..10].to_vec(), None);
    assert!(!few.cut_shown && !few.cut_all && few.folders.len() == 10);
}

#[test]
fn a_read_that_never_answers_holds_back_only_its_own_column() {
    // `/slow` never answers until the test lets it; `/slow/b` answers at once.
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let quick = fake(&[("/slow/b", &[("x", false)])]);
    let lister: Lister = Arc::new(move |path: &Path, keep: Option<&OsStr>, send: Sink<'_>| {
        if path == Path::new("/slow") {
            let _ = gate.lock().unwrap().recv();
        }
        quick(path, keep, send)
    });
    let mut a = app_in((120, 40), Path::new("/slow/b/c"), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, lister);
    a.open_new_project();
    let t0 = Instant::now();
    a.settle_dirs(t0);
    // The current column's answer comes; the parent's never does.
    let listing = rx.blocking_recv().unwrap();
    assert_eq!(listing.path, Path::new("/slow/b"));
    a.on_listing(listing, t0);
    assert_eq!(dirs(&a).shows(Col::Parent), Shows::Loading);
    assert_eq!(names(&a, Col::Current), ["x"]);
    assert_eq!(a.dir_reads.running(), 1);
    // Keys do not wait for it.
    key_at(&mut a, ct::KeyCode::Down, t0);
    let buf = screen(&a);
    assert_eq!(text(&buf, 10, 14, 22), "loading…");
    assert_eq!(buf[(14, 10)].fg, muted());
    assert_eq!(text(&buf, 10, 46, 47), "x");
    // An unreadable folder: `cannot read` in `warning`.
    a.tick(t0 + REST);
    let listing = rx.blocking_recv().unwrap();
    assert_eq!(listing.path, Path::new("/slow/b/x"));
    a.on_listing(listing, t0);
    let buf = screen(&a);
    assert_eq!(text(&buf, 10, 81, 92), "cannot read");
    assert_eq!(buf[(81, 10)].fg, color(a.theme.warning));
    // Its answer, once the picker is gone, is dropped; the thread's place is free again.
    a.dirs = None;
    release.send(()).unwrap();
    let listing = rx.blocking_recv().unwrap();
    a.on_listing(listing, t0);
    assert_eq!(a.dir_reads.running(), 0);
}

#[test]
fn at_most_four_reads_run_and_those_no_longer_wanted_are_dropped() {
    let (release, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let lister = once(move |_: &Path, _: Option<&OsStr>| {
        let _ = gate.lock().unwrap().recv();
        Err(())
    });
    let mut a = app_in((120, 40), Path::new("/a/b"), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, lister);
    for i in 0..6 {
        a.dir_reads.ask(PathBuf::from(format!("/q{i}")), None);
    }
    assert_eq!(
        (a.dir_reads.running(), a.dir_reads.queued()),
        (MAX_READS, 2)
    );
    // No picker: the answers are dropped, and the queued reads with them.
    for _ in 0..MAX_READS {
        release.send(()).unwrap();
        let listing = rx.blocking_recv().unwrap();
        a.on_listing(listing, Instant::now());
    }
    assert_eq!((a.dir_reads.running(), a.dir_reads.queued()), (0, 0));
}

#[test]
fn the_inside_columns_read_waits_for_the_highlight_to_rest() {
    let lister = fake(&[
        ("/w", &[("a", false), ("b", false)]),
        ("/", &[("w", false)]),
        ("/w/a", &[("in-a", false)]),
        ("/w/b", &[("in-b", false)]),
    ]);
    let mut a = app_in((120, 40), Path::new("/w/a"), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, lister);
    a.open_new_project();
    let t0 = Instant::now();
    a.settle_dirs(t0);
    pump(&mut a, &mut rx);
    assert_eq!(a.dirs_deadline(), Some(t0 + REST));
    a.tick(t0 + REST / 2);
    assert!(!a.dir_reads.asked(Path::new("/w/a")));
    assert_eq!(dirs(&a).shows(Col::Inside), Shows::Loading);
    // A move before it rested starts the wait over.
    key_at(&mut a, ct::KeyCode::Down, t0 + REST / 2);
    a.tick(t0 + REST);
    assert!(!a.dir_reads.asked(Path::new("/w/b")));
    a.tick(t0 + REST / 2 + REST);
    assert!(a.dir_reads.asked(Path::new("/w/b")));
    assert_eq!(a.dirs_deadline(), None);
    pump(&mut a, &mut rx);
    assert_eq!(names(&a, Col::Inside), ["in-b"]);
    assert!(
        !a.dir_reads.asked(Path::new("/w/a")),
        "the first never read"
    );
}

#[test]
fn wide_and_long_names_are_cut_with_an_ellipsis() {
    let long = "a-folder-with-a-name-much-longer-than-its-column";
    let lister = fake(&[
        ("/", &[("日本語の長いフォルダ名です", false)]),
        (
            "/日本語の長いフォルダ名です",
            &[(long, true), ("短い", false)],
        ),
    ]);
    let start = format!("/日本語の長いフォルダ名です/{long}");
    let mut a = app_in((120, 40), Path::new(&start), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, lister);
    open(&mut a, &mut rx, Instant::now());
    let buf = screen(&a);
    // The current column: 36 wide, 29 for the name, then the git mark.
    let row = text(&buf, 10, 46, 76);
    assert!(row.starts_with("a-folder-with-a-name-much-lo…"), "{row}");
    assert_eq!(buf[(76, 10)].symbol(), "±");
    // The parent column: 27 wide, 20 columns of a wide name, cut on a whole character.
    let row = text(&buf, 10, 17, 37).replace(' ', "");
    assert!(row.contains('…') && row.starts_with("日本語"), "{row}");
    // A narrow window: the path is cut from the left.
    let deep = "/aaaa/bbbb/cccc/dddd/eeee/ffff/gggg/h";
    let mut a = app_in((40, 30), Path::new(deep), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, fake(&[]));
    a.open_new_project();
    pump(&mut a, &mut rx);
    let buf = screen(&a);
    assert_eq!(text(&buf, 5, 8, 32), "…c/dddd/eeee/ffff/gggg/h");
    assert_eq!(cut_left("abcdef", 4), "…def");
    assert_eq!(cut_left("ab", 4), "ab");
}

#[test]
fn the_columns_share_the_width_by_the_windows_size() {
    // 100 columns: 96 wide, three columns 3 : 4 : 3.
    let l = DirLayout::new((100, 40)).unwrap();
    assert_eq!(l.frame.rect, ratatui::layout::Rect::new(2, 5, 96, 23));
    assert_eq!(
        l.cols,
        [
            (Col::Parent, 6, 26),
            (Col::Current, 34, 35),
            (Col::Inside, 71, 23)
        ]
    );
    // 69: no parent column; the others 4 : 3.
    let l = DirLayout::new((69, 40)).unwrap();
    assert_eq!(l.frame.rect.width, 65);
    assert_eq!(l.cols, [(Col::Current, 6, 32), (Col::Inside, 40, 23)]);
    // 49: the current column only.
    let l = DirLayout::new((49, 40)).unwrap();
    assert_eq!(l.cols, [(Col::Current, 6, 37)]);
    // 15 rows: 3 list rows (9 + 3 = 12), a third of the 3 free rows down.
    let l = DirLayout::new((120, 15)).unwrap();
    assert_eq!((l.rows, l.frame.rect.y, l.frame.rect.height), (3, 1, 12));
    // 26 rows: 13 list rows; 27 and more: 14.
    assert_eq!(DirLayout::new((120, 26)).unwrap().rows, 13);
    assert_eq!(DirLayout::new((120, 27)).unwrap().rows, 14);
    // Too small: nothing is drawn, the keys still work.
    assert!(DirLayout::new((23, 40)).is_none());
    assert!(DirLayout::new((120, 11)).is_none());
    let mut a = app_in((120, 11), Path::new("/w/a"), Path::new("/h"), mockup());
    a.open_new_project();
    assert!(a.dirs_layout().is_none());
    // No read can be asked for (the reads are not started here): no timer is armed for it.
    a.settle_dirs(Instant::now());
    assert_eq!(a.dirs_deadline(), None);
    key_at(&mut a, ct::KeyCode::Esc, Instant::now());
    assert!(a.dirs.is_none());
}

#[test]
fn the_mouse_highlights_goes_in_goes_up_scrolls_and_closes() {
    let many: Vec<(String, bool)> = (0..20).map(|i| (format!("s{i:02}"), false)).collect();
    let many: Vec<(&str, bool)> = many.iter().map(|(n, g)| (n.as_str(), *g)).collect();
    let lister = fake(&[
        ("/", &[("p", false), ("q", false)]),
        ("/p", &[("a", false), ("b", false), ("c", false)]),
        ("/p/a", &many),
        ("/p/b", &[("b1", false), ("b2", false)]),
        ("/p/b/b1", &[("deep", false)]),
        ("/p/b/b2", &[]),
        ("/q", &[]),
    ]);
    let mut a = app_in((120, 40), Path::new("/p/a"), Path::new("/h"), mockup());
    let mut rx = reads(&mut a, lister);
    open(&mut a, &mut rx, Instant::now());
    // A click on a row of the current column highlights it; on the highlighted row, goes in.
    click(&mut a, &mut rx, 50, 11);
    assert_eq!(highlight(&a), Some("b"));
    click(&mut a, &mut rx, 60, 11);
    assert_eq!(
        (dirs(&a).cwd.as_path(), highlight(&a)),
        (Path::new("/p/b"), Some("b1"))
    );
    // A click on a row of the inside column goes in, that row highlighted.
    assert_eq!(names(&a, Col::Inside), ["deep"]);
    let outs = click(&mut a, &mut rx, 81, 10);
    assert!(outs.is_empty());
    assert_eq!(
        (dirs(&a).cwd.as_path(), highlight(&a)),
        (Path::new("/p/b/b1"), Some("deep"))
    );
    // A click on a row of the parent column goes up, that row highlighted.
    click(&mut a, &mut rx, 20, 11);
    assert_eq!(
        (dirs(&a).cwd.as_path(), highlight(&a)),
        (Path::new("/p/b"), Some("b2"))
    );
    click(&mut a, &mut rx, 20, 10);
    assert_eq!(
        (dirs(&a).cwd.as_path(), highlight(&a)),
        (Path::new("/p"), Some("a"))
    );
    // The wheel scrolls the column under the pointer; the highlight stays.
    mouse(&mut a, ct::MouseEventKind::ScrollDown, 85, 12);
    assert_eq!(dirs(&a).offset(Col::Inside), 3);
    mouse(&mut a, ct::MouseEventKind::ScrollDown, 85, 12);
    mouse(&mut a, ct::MouseEventKind::ScrollDown, 85, 12);
    assert_eq!(dirs(&a).offset(Col::Inside), 6, "as far as it goes");
    mouse(&mut a, ct::MouseEventKind::ScrollUp, 85, 12);
    assert_eq!(dirs(&a).offset(Col::Inside), 3);
    // An answer for another column leaves a scrolled column where it is.
    let parent = sort_and_cut(vec![Folder::new("p".into(), false)], None);
    let listing = Listing {
        path: "/".into(),
        result: Ok(parent),
        last: true,
    };
    a.on_listing(listing, Instant::now());
    assert_eq!(dirs(&a).offset(Col::Inside), 3);
    assert_eq!(highlight(&a), Some("a"));
    // The band: `hidden .`, `up ←`, `open →`, `create space enter`.
    click(&mut a, &mut rx, 100, 26);
    assert!(dirs(&a).hidden);
    click(&mut a, &mut rx, 47, 26);
    assert_eq!(dirs(&a).cwd, Path::new("/"));
    click(&mut a, &mut rx, 39, 26);
    assert_eq!(dirs(&a).cwd, Path::new("/p"));
    let outs = click(&mut a, &mut rx, 15, 26);
    assert_eq!(
        outs,
        [action(Act::NewProject {
            name: "a".into(),
            root: "/p/a".into()
        })]
    );
    assert!(a.dirs.is_none());
    // `esc` closes; a press outside closes and goes no further.
    a.open_new_project();
    pump(&mut a, &mut rx);
    click(&mut a, &mut rx, 104, 6);
    assert!(a.dirs.is_none());
    a.open_new_project();
    pump(&mut a, &mut rx);
    assert!(click(&mut a, &mut rx, 2, 2).is_empty());
    assert!(a.dirs.is_none());
}

#[test]
fn the_bordered_look_underlines_the_path_reverses_the_highlight_and_bolds_the_parent_row() {
    let home = TempDir::new("bordered");
    tree(&home);
    let start = home.path().join("Projects/deck");
    let mut a = app_in((120, 40), &start, home.path(), mockup());
    a.outer = Outer::default();
    assert!(!a.filled());
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    let buf = screen(&a);
    // The border on the outer ring, the band's rule.
    assert_ne!(buf[(10, 5)].symbol(), " ");
    assert_ne!(buf[(10, 25)].symbol(), " ");
    assert_ne!(buf[(50, 25)].symbol(), " ");
    assert!(buf[(20, 8)].modifier.contains(Modifier::UNDERLINED));
    // The highlighted row: the reversed band from two columns before its icon, no bar.
    assert_eq!(text(&buf, 11, 41, 50), "  ▫  deck");
    for x in 41..79 {
        assert!(buf[(x, 11)].modifier.contains(Modifier::REVERSED), "x {x}");
    }
    assert!(!buf[(79, 11)].modifier.contains(Modifier::REVERSED));
    // The parent's marked row: bold, no background of its own.
    assert!(buf[(17, 12)].modifier.contains(Modifier::BOLD));
    assert!(!buf[(17, 10)].modifier.contains(Modifier::BOLD));
    // The columns keep their blank gaps.
    assert_eq!(text(&buf, 10, 41, 43), "  ");
    assert_eq!(text(&buf, 10, 79, 81), "  ");
}

#[path = "navigator_paths_tests.rs"]
mod paths;
