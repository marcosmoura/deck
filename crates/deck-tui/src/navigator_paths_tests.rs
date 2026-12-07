//! The directory picker's filter, typed path and recent directories (part 11), on
//! temporary directory trees.

use std::time::Duration;

use deck_core::protocol::Response;

use super::*;

/// A key with Ctrl.
fn ctrl(a: &mut App, rx: &mut UnboundedReceiver<Listing>, c: char) -> Vec<Out> {
    let t = Instant::now();
    let key = ct::KeyEvent::new(ct::KeyCode::Char(c), ct::KeyModifiers::CONTROL);
    let outs = a.on_event(ct::Event::Key(key), t);
    pump_at(a, rx, t);
    settle(a, rx, t);
    outs
}

/// Types `text`, a key a character.
fn type_text(a: &mut App, rx: &mut UnboundedReceiver<Listing>, text: &str) {
    for c in text.chars() {
        step(a, rx, ct::KeyCode::Char(c));
    }
}

/// A key, then the answers of the reads it started, with what they send.
fn key_then_reads(a: &mut App, rx: &mut UnboundedReceiver<Listing>, code: ct::KeyCode) -> Vec<Out> {
    let t = Instant::now();
    let mut outs = key_at(a, code, t);
    while a.dir_reads.running() > 0 {
        let listing = rx.blocking_recv().expect("an answer");
        outs.extend(a.on_listing(listing, t));
    }
    outs
}

fn typed(a: &App) -> String {
    match &dirs(a).mode {
        Mode::Type(t) => t.editor.text(),
        other => panic!("typing a path, not {other:?}"),
    }
}

/// The root of the space `outs` create.
fn created(outs: &[Out]) -> Option<PathBuf> {
    outs.iter().find_map(|o| match o {
        Out::Send(ClientMsg::Action(Act::NewProject { root, .. })) => Some(root.clone()),
        _ => None,
    })
}

/// The text of row `y` of the dialog, inside its text columns.
fn dialog_row(a: &App, y: impl Fn(&DirLayout) -> u16) -> String {
    let layout = a.dirs_layout().expect("drawn");
    let buf = screen(a);
    let x = layout.frame.text_x();
    text(&buf, y(&layout), x, x + layout.frame.text_width())
        .trim_end()
        .to_string()
}

/// The text of the path row.
fn path_row(a: &App) -> String {
    dialog_row(a, DirLayout::path_y)
}

/// The text of the band.
fn band_row(a: &App) -> String {
    dialog_row(a, |l| l.frame.rect.bottom() - 2)
}

/// The text of the first list row.
fn first_row(a: &App) -> String {
    dialog_row(a, DirLayout::list_y)
}

/// The picker on the spec's tree, deck started in `~/Projects/deck`.
fn opened(name: &str, more: &[&str]) -> (TempDir, App, UnboundedReceiver<Listing>) {
    let home = TempDir::new(name);
    tree(&home);
    home.dirs(more);
    let start = home.path().join("Projects/deck");
    let mut a = app_in((120, 40), &start, home.path(), mockup());
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    (home, a, rx)
}

#[test]
fn slash_filters_the_current_column_and_esc_clears_it_before_closing() {
    let (home, mut a, mut rx) = opened("filter", &[]);
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    assert_eq!(dirs(&a).mode, Mode::Filter);
    // Letters go to the filter, `j` and `k` too; ignoring case; the highlight goes to the
    // first that matches.
    type_text(&mut a, &mut rx, "A");
    assert_eq!(names(&a, Col::Current), ["analytics-site", "landing-page"]);
    assert_eq!(highlight(&a), Some("analytics-site"));
    step(&mut a, &mut rx, ct::KeyCode::Backspace);
    type_text(&mut a, &mut rx, "DE");
    assert_eq!(names(&a, Col::Current), ["deck"]);
    assert_eq!(highlight(&a), Some("deck"));
    assert_eq!(names(&a, Col::Inside), ["crates", "docs"]);
    let row = path_row(&a);
    assert!(row.ends_with("filter: DE   1/1"), "{row:?}");
    assert!(row.contains("~/Projects/deck"), "{row:?}");
    // No match: the column says so, and Enter creates nothing.
    type_text(&mut a, &mut rx, "jk");
    assert_eq!(names(&a, Col::Current), Vec::<String>::new());
    assert!(first_row(&a).contains("no match"), "{}", first_row(&a));
    step(&mut a, &mut rx, ct::KeyCode::Backspace);
    step(&mut a, &mut rx, ct::KeyCode::Backspace);
    // Enter keeps the filter and browses: letters move again.
    step(&mut a, &mut rx, ct::KeyCode::Enter);
    assert_eq!(dirs(&a).mode, Mode::Browse);
    assert_eq!(dirs(&a).filter.text(), "DE");
    assert_eq!(names(&a, Col::Current), ["deck"]);
    assert!(path_row(&a).ends_with("filter: DE  1/1"));
    // Esc clears the filter and stays open; the highlight stays.
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    assert!(a.dirs.is_some());
    assert_eq!(dirs(&a).filter.text(), "");
    assert_eq!(names(&a, Col::Current).len(), 3);
    assert_eq!(highlight(&a), Some("deck"));
    // Esc while typing it clears it too.
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    type_text(&mut a, &mut rx, "land");
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    assert_eq!(
        (dirs(&a).mode.clone(), dirs(&a).filter.text()),
        (Mode::Browse, String::new())
    );
    // Going into a folder clears it; the arrows move while it is typed.
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    type_text(&mut a, &mut rx, "e");
    assert_eq!(
        names(&a, Col::Current),
        ["analytics-site", "deck", "landing-page"]
    );
    step(&mut a, &mut rx, ct::KeyCode::Down);
    assert_eq!(highlight(&a), Some("deck"));
    step(&mut a, &mut rx, ct::KeyCode::Right);
    assert_eq!(dirs(&a).cwd, home.path().join("Projects/deck"));
    assert_eq!(
        (dirs(&a).mode.clone(), dirs(&a).filter.text()),
        (Mode::Browse, String::new())
    );
    // And going up.
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    type_text(&mut a, &mut rx, "c");
    step(&mut a, &mut rx, ct::KeyCode::Left);
    assert_eq!(dirs(&a).filter.text(), "");
    // With no filter, Esc closes.
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    assert!(a.dirs.is_none());
}

#[test]
fn a_filter_and_a_typed_path_take_wide_characters() {
    let (home, mut a, mut rx) = opened("wide", &["Projects/日本語", "Projects/日記"]);
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    type_text(&mut a, &mut rx, "本");
    assert_eq!(names(&a, Col::Current), ["日本語"]);
    // The wide character's second cell reads as a blank.
    assert!(
        path_row(&a).ends_with("filter: 本    1/1"),
        "{}",
        path_row(&a)
    );
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    type_text(&mut a, &mut rx, "日");
    assert_eq!(names(&a, Col::Current), ["日本語", "日記"]);
    step(&mut a, &mut rx, ct::KeyCode::Char('本'));
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    assert_eq!(typed(&a), "~/Projects/日本語/");
    let outs = key_then_reads(&mut a, &mut rx, ct::KeyCode::Enter);
    assert_eq!(created(&outs), Some(home.path().join("Projects/日本語")));
}

#[test]
fn tab_types_a_path_completes_it_and_enter_creates_the_space_there() {
    let (home, mut a, mut rx) = opened("typed", &["Projects/alpha-one", "Projects/alpha-two"]);
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    // The current folder's path with a trailing `/`; its folders in the current column, no
    // highlight, its parent's in the parent column.
    assert_eq!(typed(&a), "~/Projects/");
    assert_eq!(
        dirs(&a).path(Col::Current),
        Some(home.path().join("Projects"))
    );
    assert_eq!(dirs(&a).marked(Col::Current), None);
    assert_eq!(dirs(&a).shows(Col::Inside), Shows::Blank);
    assert_eq!(dirs(&a).marked(Col::Parent), Some(2));
    let band = band_row(&a);
    assert!(band.starts_with("create space enter  "), "{band:?}");
    assert!(band.ends_with("  complete tab   browse esc"), "{band:?}");
    // Several match with no longer common start: nothing.
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    assert_eq!(typed(&a), "~/Projects/");
    // Several: the longest start they share.
    type_text(&mut a, &mut rx, "a");
    assert_eq!(
        names(&a, Col::Current),
        ["alpha-one", "alpha-two", "analytics-site"]
    );
    type_text(&mut a, &mut rx, "L");
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    assert_eq!(typed(&a), "~/Projects/alpha-");
    assert_eq!(names(&a, Col::Current), ["alpha-one", "alpha-two"]);
    // None: nothing.
    type_text(&mut a, &mut rx, "z");
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    assert_eq!(typed(&a), "~/Projects/alpha-z");
    assert!(first_row(&a).contains("no match"));
    // One: its whole name and a `/`, then its folders.
    ctrl(&mut a, &mut rx, 'u');
    assert_eq!(typed(&a), "");
    type_text(&mut a, &mut rx, "~/Projects/de");
    assert_eq!(path_row(&a).trim(), "~/Projects/de");
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    assert_eq!(typed(&a), "~/Projects/deck/");
    assert_eq!(names(&a, Col::Current), ["crates", "docs"]);
    let outs = key_then_reads(&mut a, &mut rx, ct::KeyCode::Enter);
    assert_eq!(created(&outs), Some(home.path().join("Projects/deck")));
    assert!(a.dirs.is_none());
}

#[test]
fn a_typed_path_resolves_home_relative_paths_and_the_root() {
    let (home, mut a, mut rx) = opened("resolve", &[]);
    let fresh = |a: &mut App, rx: &mut UnboundedReceiver<Listing>, text: &str| {
        a.open_new_project();
        pump(a, rx);
        step(a, rx, ct::KeyCode::Tab);
        ctrl(a, rx, 'u');
        type_text(a, rx, text);
        key_then_reads(a, rx, ct::KeyCode::Enter)
    };
    assert_eq!(
        created(&fresh(&mut a, &mut rx, "~")),
        Some(home.path().to_path_buf())
    );
    // A relative path is against the folder the picker shows.
    assert_eq!(
        created(&fresh(&mut a, &mut rx, "deck/./crates/../docs")),
        Some(home.path().join("Projects/deck/docs"))
    );
    // `/` itself.
    assert_eq!(
        created(&fresh(&mut a, &mut rx, "/")),
        Some(PathBuf::from("/"))
    );
}

#[test]
fn a_file_or_a_missing_directory_is_refused_in_the_dialog_for_four_seconds() {
    let (home, mut a, mut rx) = opened("refused", &[]);
    for text in [
        "~/Projects/notes.txt",
        "~/Projects/nope",
        "~/Projects/nope/deeper",
    ] {
        a.open_new_project();
        pump(&mut a, &mut rx);
        step(&mut a, &mut rx, ct::KeyCode::Tab);
        ctrl(&mut a, &mut rx, 'u');
        type_text(&mut a, &mut rx, text);
        let t = Instant::now();
        let mut outs = key_at(&mut a, ct::KeyCode::Enter, t);
        while a.dir_reads.running() > 0 {
            let listing = rx.blocking_recv().expect("an answer");
            outs.extend(a.on_listing(listing, t));
        }
        assert_eq!(created(&outs), None, "{text}");
        assert_eq!(typed(&a), text, "the text stays");
        let row = path_row(&a);
        assert!(row.ends_with("not a directory"), "{row:?}");
        let layout = a.dirs_layout().unwrap();
        let buf = screen(&a);
        let x = layout.frame.text_x() + layout.frame.text_width() - 3;
        assert_eq!(buf[(x, layout.path_y())].fg, color(a.theme.error));
        // It goes after four seconds.
        assert_eq!(a.dirs_deadline(), Some(t + REFUSED));
        a.tick(t + REFUSED - Duration::from_millis(1));
        assert!(path_row(&a).ends_with("not a directory"));
        a.tick(t + REFUSED);
        assert!(!path_row(&a).contains("not a directory"));
        assert_eq!(a.dirs_deadline(), None);
        let _ = home.path();
        step(&mut a, &mut rx, ct::KeyCode::Esc);
        assert_eq!(dirs(&a).mode, Mode::Browse);
        step(&mut a, &mut rx, ct::KeyCode::Esc);
    }
}

/// The bordered look underlines the filter and the typed path, the cursor a reversed cell.
#[test]
fn the_bordered_look_underlines_the_filter_and_the_typed_path() {
    let home = TempDir::new("bordered-paths");
    tree(&home);
    let start = home.path().join("Projects/deck");
    let mut a = app_in((120, 40), &start, home.path(), mockup());
    a.outer = Outer::default();
    assert!(!a.filled());
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    type_text(&mut a, &mut rx, "de");
    let row = path_row(&a);
    let layout = a.dirs_layout().unwrap();
    let (y, x0) = (layout.path_y(), layout.frame.text_x());
    let at = x0 + u16::try_from(row.find("filter: de").unwrap()).unwrap();
    let buf = screen(&a);
    for x in at..at + 11 {
        assert!(buf[(x, y)].modifier.contains(Modifier::UNDERLINED), "x {x}");
    }
    assert!(buf[(at + 10, y)].modifier.contains(Modifier::REVERSED));
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    let buf = screen(&a);
    let cursor = x0 + 2 + u16::try_from("~/Projects/".chars().count()).unwrap();
    for x in x0 + 2..cursor {
        assert!(buf[(x, y)].modifier.contains(Modifier::UNDERLINED), "x {x}");
    }
    assert!(buf[(cursor, y)].modifier.contains(Modifier::REVERSED));
}

/// A click on the band's action `i` as it is now.
fn click_action(a: &mut App, rx: &mut UnboundedReceiver<Listing>, i: usize) -> Vec<Out> {
    let layout = a.dirs_layout().expect("drawn");
    let rect = layout.frame.actions(a.dirs_actions())[i].expect("the action shows");
    click(a, rx, rect.x + 1, rect.y)
}

#[test]
fn a_band_click_while_the_filter_is_typed_browses_with_it_and_acts() {
    let (home, mut a, mut rx) = opened("filter-band", &[]);
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    type_text(&mut a, &mut rx, "de");
    // `hidden .`: the folders whose names start with `.` show; the filter stays.
    click_action(&mut a, &mut rx, 6);
    assert!(dirs(&a).hidden);
    assert_eq!(dirs(&a).mode, Mode::Browse);
    assert_eq!(dirs(&a).filter.text(), "de");
    // `create space` while typing it: the space is made in the highlighted match.
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    type_text(&mut a, &mut rx, "c");
    assert_eq!(highlight(&a), Some("deck"));
    let outs = click_action(&mut a, &mut rx, 0);
    assert_eq!(created(&outs), Some(home.path().join("Projects/deck")));
}

#[test]
fn a_paste_goes_to_the_filter_and_to_the_typed_path() {
    let (home, mut a, mut rx) = opened("paste", &[]);
    a.on_event(ct::Event::Paste("x".into()), Instant::now());
    assert_eq!(dirs(&a).filter.text(), "", "browsing: nothing");
    step(&mut a, &mut rx, ct::KeyCode::Char('/'));
    a.on_event(ct::Event::Paste("LAND".into()), Instant::now());
    assert_eq!(dirs(&a).filter.text(), "LAND");
    assert_eq!(names(&a, Col::Current), ["landing-page"]);
    assert_eq!(highlight(&a), Some("landing-page"));
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    a.on_event(ct::Event::Paste("deck/".into()), Instant::now());
    pump(&mut a, &mut rx);
    assert_eq!(typed(&a), "~/Projects/deck/");
    assert_eq!(
        dirs(&a).path(Col::Current),
        Some(home.path().join("Projects/deck"))
    );
}

#[test]
fn a_band_click_while_typing_completes_creates_and_browses() {
    let (home, mut a, mut rx) = opened("type-band", &[]);
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    type_text(&mut a, &mut rx, "lan");
    // `complete tab`.
    click_action(&mut a, &mut rx, 1);
    assert_eq!(typed(&a), "~/Projects/landing-page/");
    // `browse esc`.
    click_action(&mut a, &mut rx, 2);
    assert_eq!(dirs(&a).mode, Mode::Browse);
    assert_eq!(highlight(&a), Some("deck"));
    // `create space enter`.
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    type_text(&mut a, &mut rx, "landing-page");
    let outs = click_action(&mut a, &mut rx, 0);
    assert_eq!(
        created(&outs),
        Some(home.path().join("Projects/landing-page"))
    );
}

#[test]
fn editing_a_refused_path_takes_not_a_directory_down() {
    let (_home, mut a, mut rx) = opened("refused-edit", &[]);
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    type_text(&mut a, &mut rx, "notes.txt");
    let outs = key_then_reads(&mut a, &mut rx, ct::KeyCode::Enter);
    assert_eq!(created(&outs), None);
    assert!(path_row(&a).ends_with("not a directory"));
    key_at(&mut a, ct::KeyCode::Backspace, Instant::now());
    assert!(!path_row(&a).contains("not a directory"));
    assert_eq!(a.dirs_deadline(), None);
}

#[test]
fn the_band_shows_all_seven_actions_in_a_100_column_window() {
    let home = TempDir::new("band-100");
    tree(&home);
    let start = home.path().join("Projects/deck");
    let mut a = app_in((100, 40), &start, home.path(), mockup());
    let mut rx = reads(&mut a, Arc::new(list));
    open(&mut a, &mut rx, Instant::now());
    let band = band_row(&a);
    assert!(
        band.ends_with("open →  up ←  filter /  type a path tab  recent ctrl+r  hidden ."),
        "{band:?}"
    );
    assert!(band.starts_with("create space enter  "), "{band:?}");
    // The hover rects touch and never overlap.
    let layout = a.dirs_layout().unwrap();
    let rects: Vec<_> = layout
        .frame
        .actions(&ACTIONS)
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(rects.len(), 7);
    for pair in rects.windows(2) {
        assert!(pair[0].right() <= pair[1].x, "{pair:?}");
    }
}

#[test]
fn esc_returns_from_a_typed_path_to_browsing_where_it_was() {
    let (home, mut a, mut rx) = opened("back", &[]);
    step(&mut a, &mut rx, ct::KeyCode::Tab);
    type_text(&mut a, &mut rx, "deck/");
    assert_eq!(names(&a, Col::Current), ["crates", "docs"]);
    step(&mut a, &mut rx, ct::KeyCode::Esc);
    assert_eq!(dirs(&a).mode, Mode::Browse);
    assert_eq!(dirs(&a).cwd, home.path().join("Projects"));
    assert_eq!(highlight(&a), Some("deck"));
    assert_eq!(names(&a, Col::Inside), ["crates", "docs"]);
    assert!(a.dirs.is_some());
}

/// The recent list: `Ctrl+r` asks, `loading…` until the answer, none, some, and a directory
/// that cannot be read once listed.
#[test]
fn ctrl_r_lists_the_recent_directories_and_enter_creates_in_one() {
    let (home, mut a, mut rx) = opened("recent", &[]);
    let outs = ctrl(&mut a, &mut rx, 'r');
    assert_eq!(outs, [Out::Send(ClientMsg::Request(Request::RecentRoots))]);
    assert_eq!(dirs(&a).shows(Col::Current), Shows::Loading);
    assert_eq!(dirs(&a).shows(Col::Parent), Shows::Blank);
    assert!(first_row(&a).contains("loading…"));
    a.on_server(ServerMsg::Response(Response::RecentRoots { roots: vec![] }));
    assert!(
        first_row(&a).contains("no recent directories"),
        "{}",
        first_row(&a)
    );
    // Ctrl+r again goes back to browsing.
    ctrl(&mut a, &mut rx, 'r');
    assert_eq!(dirs(&a).mode, Mode::Browse);
    assert_eq!(highlight(&a), Some("deck"));

    ctrl(&mut a, &mut rx, 'r');
    let roots = vec![
        home.path().join("Projects/deck"),
        home.path().join("Applications"),
        home.path().join("gone"),
    ];
    let t = Instant::now();
    a.on_server(ServerMsg::Response(Response::RecentRoots { roots }));
    pump_at(&mut a, &mut rx, t);
    settle(&mut a, &mut rx, t);
    assert_eq!(
        names(&a, Col::Current),
        ["~/Projects/deck", "~/Applications", "~/gone"]
    );
    assert!(
        path_row(&a).trim().starts_with("Recent"),
        "{:?}",
        path_row(&a)
    );
    assert!(path_row(&a).ends_with("1/3"));
    assert_eq!(names(&a, Col::Inside), ["crates", "docs"]);
    // The git mark comes with the directory's own listing.
    let git: Vec<bool> = match dirs(&a).shows(Col::Current) {
        Shows::Folders(rows, _) => rows.iter().map(|f| f.git).collect(),
        other => panic!("{other:?}"),
    };
    assert_eq!(git, [true, false, false]);
    step(&mut a, &mut rx, ct::KeyCode::Down);
    step(&mut a, &mut rx, ct::KeyCode::Down);
    assert_eq!(dirs(&a).shows(Col::Inside), Shows::Unreadable);
    step(&mut a, &mut rx, ct::KeyCode::Up);
    assert_eq!(names(&a, Col::Inside), Vec::<String>::new());
    // Left returns to browsing where it was.
    step(&mut a, &mut rx, ct::KeyCode::Left);
    assert_eq!(
        (dirs(&a).cwd.clone(), highlight(&a)),
        (home.path().join("Projects"), Some("deck"))
    );
    // Right goes into the highlighted one and browses there.
    ctrl(&mut a, &mut rx, 'r');
    a.on_server(ServerMsg::Response(Response::RecentRoots {
        roots: vec![
            home.path().join("Projects/deck"),
            home.path().join("Applications"),
        ],
    }));
    step(&mut a, &mut rx, ct::KeyCode::Right);
    assert_eq!(dirs(&a).mode, Mode::Browse);
    assert_eq!(dirs(&a).cwd, home.path().join("Projects/deck"));
    assert_eq!(highlight(&a), Some("crates"));
    // Enter creates in the highlighted one.
    ctrl(&mut a, &mut rx, 'r');
    a.on_server(ServerMsg::Response(Response::RecentRoots {
        roots: vec![
            home.path().join("Projects/deck"),
            home.path().join("Applications"),
        ],
    }));
    step(&mut a, &mut rx, ct::KeyCode::Down);
    let outs = step(&mut a, &mut rx, ct::KeyCode::Enter);
    assert_eq!(created(&outs), Some(home.path().join("Applications")));
    assert!(a.dirs.is_none());
    // An answer with the picker closed is dropped.
    a.on_server(ServerMsg::Response(Response::RecentRoots { roots: vec![] }));
    assert!(a.dirs.is_none());
}
