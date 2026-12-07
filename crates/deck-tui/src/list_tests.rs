//! The list kit: the dialog's place, the cells of rows, headings and notes, the selection,
//! scrolling and the mouse, against `reference/mock.py` (`scr_sessions`, `scr_restore`,
//! `scr_palette`, `scr_newdialog`).

use deck_core::icons::IconKind;
use deck_core::keys::Modifiers;
use deck_core::protocol::ServerMsg;
use ratatui::style::Color;

use super::*;
use crate::colors::Rgb;
use crate::mirror::tests::{mockup, no_sidebar};
use crate::surface::Outer;

/// The terminal `mock.py` is drawn for, and its `PANEL`, `ELEMENT`, `SELECT` and `MUTED`.
const BG: Rgb = (0x1e, 0x1e, 0x2e);
const FG: Rgb = (0xcd, 0xd6, 0xf4);
const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
const ELEMENT: Color = Color::Rgb(0x2d, 0x2e, 0x3f);
const SELECT: Color = Color::Rgb(0x36, 0x37, 0x49);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);
/// The text colour: the terminal's default foreground.
const TEXT: Color = Color::Reset;

/// The window of the drawing tests. A list dialog is 88 columns from column 16 and starts on
/// row 10: its header is row 11, its text is in columns 20 to 99 and its list starts on row 13.
const SIZE: (u16, u16) = (120, 40);
const X: u16 = 16;
const TEXT_X: u16 = 20;
const RIGHT: u16 = 100;
const END: u16 = 104;
const HEADER: u16 = 11;
const LIST: u16 = 13;

const ACTIONS: [(&str, &str); 4] = [
    ("switch", "enter"),
    ("new", "ctrl+o"),
    ("rename", "ctrl+r"),
    ("kill", "ctrl+x"),
];

/// An app in the bordered look: its terminal told no colours.
fn app(size: (u16, u16)) -> App {
    let mut a = App::new(&no_sidebar(), size, &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    assert!(!a.filled());
    a
}

/// An app in the filled look, on the terminal of `mock.py`.
fn filled(size: (u16, u16)) -> App {
    let mut a = app(size);
    a.outer = Outer::new(Some(FG), Some(BG), [None; 16]);
    assert!(a.filled());
    a
}

fn row(label: &str, detail: &str) -> Row {
    Row {
        label: label.into(),
        detail: detail.into(),
        ..Row::default()
    }
}

/// `scr_sessions`: three sessions, the first the attached one.
fn sessions() -> Items {
    let mut items = Items::default();
    items.row(Row {
        mark: Some("●"),
        ..row("main", "3 spaces · 8 terminals")
    });
    items.row(row("work", "1 space · 2 terminals"));
    items.row(row("scratch", "1 space · 1 terminal"));
    items
}

fn heading(kind: IconKind, name: &str, count: usize) -> Heading {
    Heading {
        icon: Some(Icon::Kind(kind)),
        name: name.into(),
        count: Some(count),
    }
}

fn under(label: &str, detail: &str) -> Row {
    Row {
        lead: Lead::Indent,
        ..row(label, detail)
    }
}

/// `scr_restore`: two groups with sessions and one with a note. Its lines: a heading on 0,
/// rows on 1 and 2, a heading on 4, rows on 5 to 7, a heading on 9 and a note on 10.
fn groups() -> Items {
    let mut items = Items::default();
    items.heading(heading(IconKind::Claude, "Claude Code", 2));
    items.row(under("Fix login bug", "~/Projects/client · 2h"));
    items.row(under("Write release notes", "~/Projects/deck · 1d"));
    items.heading(heading(IconKind::OpenCode, "OpenCode", 3));
    items.row(under("Redesign the settings page", "~/Projects/deck · now"));
    items.row(under("Add retries to the importer", "~/Projects/deck · 2m"));
    items.row(under("Fix the flaky reconnects", "~/Projects/deck · 7h"));
    items.heading(heading(IconKind::Antigravity, "Antigravity", 0));
    items.note("no sessions", Tone::Muted, true);
    items
}

/// Three groups of ten rows: headings on lines 0, 12 and 24, 35 lines in all.
fn long() -> Items {
    let mut items = Items::default();
    for group in 0..3 {
        items.heading(Heading {
            name: format!("Group {group}"),
            ..Heading::default()
        });
        for i in 0..10 {
            items.row(row(&format!("row {group}.{i}"), ""));
        }
    }
    items
}

fn draw_view(a: &App, header: Header<'_>, items: &Items, cursor: Cursor) -> (Layout, Buffer) {
    let layout = Layout::new(a.size, items.len(), items.len()).unwrap();
    let mut buf = Buffer::empty(Rect::new(0, 0, a.size.0, a.size.1));
    let view = View {
        header,
        items,
        cursor,
        actions: &ACTIONS,
        top: true,
    };
    draw(&mut buf, a, &layout, &view);
    (layout, buf)
}

/// The list drawn under an empty search field.
fn render(a: &App, items: &Items, cursor: Cursor) -> (Layout, Buffer) {
    let query = Editor::default();
    let header = Header::Search {
        placeholder: "Search sessions",
        query: &query,
    };
    draw_view(a, header, items, cursor)
}

/// Columns `from..to` of row `y`.
fn text(buf: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| buf[(x, y)].symbol()).collect()
}

fn at(selected: usize, offset: usize) -> Cursor {
    Cursor { selected, offset }
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, Modifiers::NONE)
}

fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), Modifiers::CTRL)
}

fn mouse(kind: ct::MouseEventKind, column: u16, row: u16) -> ct::MouseEvent {
    ct::MouseEvent {
        kind,
        column,
        row,
        modifiers: ct::KeyModifiers::NONE,
    }
}

const LEFT: ct::MouseEventKind = ct::MouseEventKind::Down(ct::MouseButton::Left);

#[test]
fn home_scrolls_back_to_the_top_where_the_list_opens() {
    // 13 lines from the top end on `Group 1`'s heading, which `settle` would keep off the
    // last line: `Home` still shows the list as it opens, the first heading included.
    let items = long();
    let mut cursor = at(30, 22);
    assert!(cursor.key(30, &key(KeyCode::Home), 13));
    cursor.fit(&items, 13);
    assert_eq!(cursor, at(0, 0));
    // From the top, moving down a row keeps it there.
    assert!(cursor.key(30, &key(KeyCode::Down), 13));
    cursor.fit(&items, 13);
    assert_eq!(cursor, at(1, 0));
}

#[test]
fn the_dialog_is_large_takes_the_lines_it_has_and_ends_two_rows_above_the_bottom() {
    // Three lines: the three rows of the header, the lines, a blank row and the band.
    let small = Layout::new(SIZE, 3, 3).unwrap();
    assert_eq!(small.frame.rect, Rect::new(X, 10, 88, 10));
    assert_eq!(small.list(), Rect::new(X, LIST, 88, 3));
    assert_eq!(small.frame.band(), Some(Rect::new(X, 17, 88, 3)));
    assert_eq!(small.shown(), 3);
    // A list with no line still has a row.
    assert_eq!(Layout::new(SIZE, 0, 0).unwrap().shown(), 1);
    // More lines than fit: 28 rows, as tall as ending two rows above the window's last from
    // a quarter down, and then vertically centred, from row 6.
    let full = Layout::new(SIZE, 300, 300).unwrap();
    assert_eq!(full.frame.rect, Rect::new(X, 6, 88, 28));
    // Filtered to three lines it keeps that top.
    let filtered = Layout::new(SIZE, 3, 300).unwrap();
    assert_eq!(filtered.frame.rect, Rect::new(X, 6, 88, 10));
    assert_eq!(full.shown(), 21);
    // 24 rows: nine lines, centred from row 4.
    let short = Layout::new((100, 24), 300, 300).unwrap();
    assert_eq!(short.frame.rect, Rect::new(6, 4, 88, 16));
    assert_eq!(short.shown(), 9);
    // A window 60 columns wide: the window minus 2.
    let narrow = Layout::new((60, 40), 3, 3).unwrap();
    assert_eq!(narrow.frame.rect, Rect::new(1, 10, 58, 10));
}

#[test]
fn a_short_window_keeps_three_lines_by_moving_up_and_a_tiny_one_has_no_dialog() {
    // Ten rows have no three lines under row 2: the dialog takes the whole height.
    let ten = Layout::new((120, 10), 300, 300).unwrap();
    assert_eq!(ten.frame.rect, Rect::new(X, 0, 88, 10));
    assert_eq!(ten.shown(), 3);
    // A short list that fills most of the window is centred.
    let one = Layout::new((120, 10), 1, 1).unwrap();
    assert_eq!(one.frame.rect, Rect::new(X, 1, 88, 8));
    // Eight rows: one line and the blank row. Seven: the line and no blank row.
    let eight = Layout::new((120, 8), 300, 300).unwrap();
    assert_eq!((eight.frame.rect.height, eight.shown()), (8, 1));
    let seven = Layout::new((120, 7), 300, 300).unwrap();
    assert_eq!(
        (seven.frame.rect, seven.shown()),
        (Rect::new(X, 0, 88, 7), 1)
    );
    assert_eq!(seven.frame.band(), Some(Rect::new(X, 4, 88, 3)));
    // Under 7 rows or 20 columns nothing is drawn.
    assert_eq!(Layout::new((120, 6), 3, 3), None);
    assert_eq!(Layout::new((19, 40), 3, 3), None);
}

#[test]
fn a_row_is_its_mark_its_label_and_its_muted_detail_at_the_right() {
    let a = filled(SIZE);
    let (_, buf) = render(&a, &sessions(), at(1, 0));
    // The header: the placeholder in muted from the text column, `esc` at the right.
    assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 15), "Search sessions");
    assert_eq!(buf[(TEXT_X + 1, HEADER)].fg, MUTED);
    assert_eq!(text(&buf, HEADER, RIGHT - 3, RIGHT), "esc");
    assert_eq!(buf[(RIGHT - 1, HEADER)].fg, MUTED);
    // The attached session: `●` in accent two columns before the name.
    assert_eq!(text(&buf, LIST, X, TEXT_X + 5), "  ● main ");
    assert_eq!(buf[(TEXT_X - 2, LIST)].fg, a.surface().accent());
    assert_eq!(buf[(TEXT_X, LIST)].fg, TEXT);
    // The detail ends at the text's right edge, in muted.
    assert_eq!(
        text(&buf, LIST, RIGHT - 22, RIGHT),
        "3 spaces · 8 terminals"
    );
    assert_eq!(
        text(&buf, LIST + 2, RIGHT - 21, RIGHT),
        " 1 space · 1 terminal"
    );
    assert_eq!(buf[(RIGHT - 1, LIST)].fg, MUTED);
    // Every cell of the dialog is on the panel shade, but the selected row and the band.
    for x in X..END {
        assert_eq!(buf[(x, LIST)].bg, PANEL, "column {x}");
        assert_eq!(buf[(x, LIST + 3)].bg, PANEL, "column {x}");
        assert_eq!(buf[(x, LIST + 5)].bg, ELEMENT, "column {x}");
    }
    assert_eq!(text(&buf, LIST + 5, TEXT_X, TEXT_X + 12), "switch enter");
    assert_eq!(text(&buf, LIST + 5, RIGHT - 11, RIGHT), "kill ctrl+x");
}

#[test]
fn the_selected_row_is_the_lighter_row_across_the_dialog_with_the_accent_bar() {
    let a = filled(SIZE);
    let (_, buf) = render(&a, &sessions(), at(1, 0));
    for x in X..END {
        assert_eq!(buf[(x, LIST + 1)].bg, SELECT, "column {x}");
    }
    assert_eq!(buf[(X - 1, LIST + 1)].bg, Color::Reset);
    assert_eq!(buf[(END, LIST + 1)].bg, Color::Reset);
    assert_eq!(buf[(X, LIST + 1)].symbol(), "┃");
    assert_eq!(buf[(X, LIST + 1)].fg, a.surface().accent());
    // Its text is unchanged: the label in the text colour, the detail in muted.
    assert_eq!(text(&buf, LIST + 1, TEXT_X, TEXT_X + 5), "work ");
    assert_eq!(buf[(TEXT_X, LIST + 1)].fg, TEXT);
    assert_eq!(buf[(RIGHT - 1, LIST + 1)].fg, MUTED);
    // No other row has the bar.
    assert_eq!(buf[(X, LIST)].symbol(), " ");
    assert_eq!(buf[(X, LIST + 2)].symbol(), " ");
}

#[test]
fn a_long_label_is_cut_two_columns_before_the_detail_wide_characters_included() {
    let a = filled(SIZE);
    let detail = "1 space · 1 terminal";
    let mut items = Items::default();
    items.row(row(&"x".repeat(100), detail));
    items.row(row(&"日本".repeat(40), detail));
    items.row(row("short", &"d".repeat(100)));
    items.row(row(&"y".repeat(100), ""));
    let (_, buf) = render(&a, &items, at(0, 0));
    // The detail is 20 columns from column 80; the label ends on column 77 with `…`.
    assert_eq!(text(&buf, LIST, 80, RIGHT), detail);
    assert_eq!(
        text(&buf, LIST, TEXT_X, 80),
        format!("{}…  ", "x".repeat(57))
    );
    // A wide character is never cut in half: 28 of them and `…` are 57 columns.
    assert_eq!(buf[(TEXT_X, LIST + 1)].symbol(), "日");
    assert_eq!(buf[(TEXT_X + 54, LIST + 1)].symbol(), "本");
    assert_eq!(text(&buf, LIST + 1, TEXT_X + 56, 80), "…   ");
    assert_eq!(text(&buf, LIST + 1, 80, RIGHT), detail);
    // A detail wider than the row is cut to it, and leaves the label no room.
    assert_eq!(
        text(&buf, LIST + 2, TEXT_X, RIGHT),
        format!("{}…", "d".repeat(79))
    );
    // Without a detail the label goes to the text's right edge.
    assert_eq!(
        text(&buf, LIST + 3, TEXT_X, RIGHT + 1),
        format!("{}… ", "y".repeat(79))
    );
}

#[test]
fn a_group_is_a_muted_bold_heading_with_a_blank_row_before_all_but_the_first() {
    let a = filled(SIZE);
    let items = groups();
    assert_eq!((items.len(), items.rows()), (11, 5));
    let (layout, buf) = render(&a, &items, at(2, 0));
    assert_eq!(layout.shown(), 11);
    // The heading: the icon's two cells, a blank, the name in bold and the count, muted.
    assert_eq!(text(&buf, LIST, X, TEXT_X + 17), "    ✻  Claude Code 2 ");
    assert_eq!(buf[(TEXT_X, LIST)].fg, Color::Rgb(0xd9, 0x77, 0x57));
    for x in TEXT_X + 3..TEXT_X + 14 {
        assert_eq!(buf[(x, LIST)].fg, MUTED, "column {x}");
        assert!(buf[(x, LIST)].modifier.contains(Modifier::BOLD), "{x}");
    }
    assert_eq!(buf[(TEXT_X + 15, LIST)].fg, MUTED);
    assert!(!buf[(TEXT_X + 15, LIST)].modifier.contains(Modifier::BOLD));
    // An icon with no colour of its own is muted.
    assert_eq!(text(&buf, LIST + 4, TEXT_X, TEXT_X + 14), "◇  OpenCode 3 ");
    assert_eq!(buf[(TEXT_X, LIST + 4)].fg, MUTED);
    // The rows are under the heading's name, their details at the right.
    assert_eq!(
        text(&buf, LIST + 1, X, TEXT_X + 17),
        "       Fix login bug "
    );
    assert_eq!(
        text(&buf, LIST + 1, RIGHT - 22, RIGHT),
        "~/Projects/client · 2h"
    );
    assert!(
        !buf[(TEXT_X + 3, LIST + 1)]
            .modifier
            .contains(Modifier::BOLD)
    );
    // One blank row before the second and the third heading, none before the first.
    for y in [LIST + 3, LIST + 8] {
        assert_eq!(text(&buf, y, X, END).trim(), "", "row {y}");
    }
    // The selected row is the third one, under the second heading; a heading never is.
    assert_eq!(buf[(X, LIST + 5)].symbol(), "┃");
    assert_eq!(buf[(X, LIST + 4)].bg, PANEL);
    // A note is under the heading's name too, in muted.
    assert_eq!(
        text(&buf, LIST + 9, TEXT_X, TEXT_X + 16),
        "✦  Antigravity 0"
    );
    assert_eq!(text(&buf, LIST + 10, X, TEXT_X + 15), "       no sessions ");
    assert_eq!(buf[(TEXT_X + 3, LIST + 10)].fg, MUTED);
}

#[test]
fn a_note_has_its_tone_and_a_list_with_nothing_shows_one_muted_line() {
    let a = filled(SIZE);
    let empty = Items::default().or_empty("No sessions");
    assert_eq!((empty.len(), empty.rows()), (1, 0));
    let (layout, buf) = render(&a, &empty, Cursor::default());
    assert_eq!(layout.frame.rect.height, 8);
    assert_eq!(text(&buf, LIST, X, TEXT_X + 12), "    No sessions ");
    assert_eq!(buf[(TEXT_X, LIST)].fg, MUTED);
    // No row is selected: nothing has the bar.
    assert!((LIST..LIST + 2).all(|y| buf[(X, y)].symbol() == " "));
    // A list with something in it is left alone.
    assert_eq!(sessions().or_empty("No sessions"), sessions());
    // A warning is in the `warning` role.
    let mut items = Items::default();
    items.note("could not run opencode", Tone::Warning, false);
    let (_, buf) = render(&a, &items, Cursor::default());
    assert_eq!(
        text(&buf, LIST, TEXT_X, TEXT_X + 22),
        "could not run opencode"
    );
    assert_eq!(buf[(TEXT_X, LIST)].fg, crate::draw::color(a.theme.warning));
}

#[test]
fn the_search_field_shows_its_placeholder_or_the_query_with_a_reversed_cursor() {
    let a = filled(SIZE);
    let (_, buf) = render(&a, &sessions(), Cursor::default());
    // Empty: the cursor is on the placeholder's first cell, in the text colour.
    assert!(buf[(TEXT_X, HEADER)].modifier.contains(Modifier::REVERSED));
    assert_eq!(buf[(TEXT_X, HEADER)].fg, TEXT);
    assert!(
        !buf[(TEXT_X + 1, HEADER)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    // A query: in the text colour, and the cursor a reversed cell after it.
    let query = Editor::new("wor");
    let header = Header::Search {
        placeholder: "Search sessions",
        query: &query,
    };
    let (_, buf) = draw_view(&a, header, &sessions(), Cursor::default());
    assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 15), "wor            ");
    assert_eq!(buf[(TEXT_X, HEADER)].fg, TEXT);
    assert!(
        !buf[(TEXT_X + 2, HEADER)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    assert!(
        buf[(TEXT_X + 3, HEADER)]
            .modifier
            .contains(Modifier::REVERSED)
    );
    assert_eq!(text(&buf, HEADER, RIGHT - 3, RIGHT), "esc");
    // A query longer than the field scrolls, and never reaches `esc`.
    let query = Editor::new(&"q".repeat(200));
    let header = Header::Search {
        placeholder: "Search sessions",
        query: &query,
    };
    let (_, buf) = draw_view(&a, header, &sessions(), Cursor::default());
    assert_eq!(text(&buf, HEADER, RIGHT - 6, RIGHT), "q  esc");
    assert!(
        buf[(RIGHT - 5, HEADER)]
            .modifier
            .contains(Modifier::REVERSED)
    );
}

#[test]
fn a_plain_title_and_icons_on_rows_are_drawn_as_the_new_panel_dialog_needs() {
    let a = filled(SIZE);
    let mut items = Items::default();
    for (kind, label, key) in [
        (IconKind::Claude, "Claude", "2"),
        (IconKind::OpenCode, "OpenCode", "3"),
    ] {
        items.row(Row {
            lead: Lead::Icon(Icon::Kind(kind)),
            ..row(label, key)
        });
    }
    let (_, buf) = draw_view(&a, Header::Title("New panel in deck"), &items, at(1, 0));
    assert_eq!(
        text(&buf, HEADER, TEXT_X, TEXT_X + 18),
        "New panel in deck "
    );
    assert!(buf[(TEXT_X, HEADER)].modifier.contains(Modifier::BOLD));
    assert_eq!(text(&buf, HEADER, RIGHT - 3, RIGHT), "esc");
    // The icon's two cells, a blank and the label; the key at the right.
    assert_eq!(text(&buf, LIST, X, TEXT_X + 10), "    ✻  Claude ");
    assert_eq!(buf[(TEXT_X, LIST)].fg, Color::Rgb(0xd9, 0x77, 0x57));
    assert_eq!(text(&buf, LIST, RIGHT - 2, RIGHT), " 2");
    // The icon of the selected row is on the row's shade.
    assert_eq!(text(&buf, LIST + 1, X, TEXT_X + 12), "┃   ◇  OpenCode ");
    assert_eq!(buf[(TEXT_X, LIST + 1)].bg, SELECT);
}

#[test]
fn the_bordered_look_has_a_border_and_the_selected_row_is_the_reversed_band() {
    let a = app(SIZE);
    let (layout, buf) = render(&a, &sessions(), at(1, 0));
    // The same rect, with the line on its outer ring and a rule above the actions.
    assert_eq!(layout.frame.rect, Rect::new(X, 10, 88, 10));
    assert_eq!(buf[(X, 10)].symbol(), "╭");
    assert_eq!(buf[(END - 1, 19)].symbol(), "╯");
    assert_eq!(buf[(X, 17)].symbol(), "├");
    assert_eq!(text(&buf, LIST, X, TEXT_X + 5), "│ ● main ");
    // The band stops inside the side borders, and has no bar.
    for x in X + 1..END - 1 {
        let cell = &buf[(x, LIST + 1)];
        assert!(cell.modifier.contains(Modifier::REVERSED), "column {x}");
        // Every text of the band is in the band's colours: none shows as a block.
        assert_eq!(cell.fg, Color::Reset, "column {x}");
    }
    for x in [X, END - 1] {
        assert_eq!(buf[(x, LIST + 1)].symbol(), "│");
        assert!(!buf[(x, LIST + 1)].modifier.contains(Modifier::REVERSED));
    }
    assert_eq!(text(&buf, LIST + 1, X + 1, TEXT_X + 5), "   work ");
    // The other rows keep their colours, on the default background.
    let muted = crate::draw::color(a.theme.muted);
    assert_eq!(buf[(RIGHT - 1, LIST)].fg, muted);
    assert_eq!(buf[(TEXT_X - 2, LIST)].fg, a.surface().accent());
    assert_eq!(buf[(TEXT_X, LIST)].bg, Color::Reset);
    // A heading is bold in the bordered look too.
    let (_, buf) = render(&a, &groups(), at(0, 0));
    assert!(buf[(TEXT_X + 3, LIST)].modifier.contains(Modifier::BOLD));
    assert_eq!(buf[(TEXT_X + 3, LIST)].fg, muted);
}

#[test]
fn the_arrows_and_ctrl_p_n_wrap_and_pages_and_the_ends_stop() {
    let mut c = Cursor::default();
    assert!(c.key(5, &key(KeyCode::Down), 3));
    assert!(c.key(5, &ctrl('n'), 3));
    assert_eq!(c.selected, 2);
    assert!(c.key(5, &ctrl('p'), 3));
    assert!(c.key(5, &key(KeyCode::Up), 3));
    assert_eq!(c.selected, 0);
    // Around the ends.
    c.key(5, &key(KeyCode::Up), 3);
    assert_eq!(c.selected, 4);
    c.key(5, &key(KeyCode::Down), 3);
    assert_eq!(c.selected, 0);
    // A page at a time, stopping at the ends.
    assert!(c.key(5, &key(KeyCode::PageDown), 3));
    assert_eq!(c.selected, 3);
    c.key(5, &key(KeyCode::PageDown), 3);
    assert_eq!(c.selected, 4);
    assert!(c.key(5, &key(KeyCode::PageUp), 3));
    assert_eq!(c.selected, 1);
    c.key(5, &key(KeyCode::PageUp), 3);
    assert_eq!(c.selected, 0);
    assert!(c.key(5, &key(KeyCode::End), 3));
    assert_eq!(c.selected, 4);
    assert!(c.key(5, &key(KeyCode::Home), 3));
    assert_eq!(c.selected, 0);
    // Every other key is not the list's, and changes nothing.
    for other in [
        key(KeyCode::Char('n')),
        key(KeyCode::Left),
        key(KeyCode::Enter),
        key(KeyCode::Tab),
        KeyEvent::new(KeyCode::Char('n'), Modifiers::ALT),
    ] {
        assert!(!c.key(5, &other, 3), "{other:?}");
    }
    assert_eq!(c, Cursor::default());
    // A list with no row has nothing to move over; a stale selection comes back in.
    for code in [KeyCode::Down, KeyCode::Up, KeyCode::End, KeyCode::PageDown] {
        c.key(0, &key(code), 3);
        assert_eq!(c.selected, 0, "{code:?}");
    }
    c.selected = 9;
    c.key(3, &key(KeyCode::Up), 3);
    assert_eq!(c.selected, 1);
}

#[test]
fn movement_is_over_rows_only_and_a_group_key_goes_to_the_first_row_of_the_next_group() {
    let items = groups();
    // The rows are on lines 1, 2, 5, 6 and 7: headings, blanks and notes are stepped over.
    let lines: Vec<_> = (0..6).map(|row| items.line_of(row)).collect();
    assert_eq!(lines, [Some(1), Some(2), Some(5), Some(6), Some(7), None]);
    assert_eq!(items.groups(), [0, 2]);
    let mut c = Cursor::default();
    c.group(&items, false);
    assert_eq!(c.selected, 2);
    // The third group has no row: the next one is the first again.
    c.group(&items, false);
    assert_eq!(c.selected, 0);
    c.group(&items, true);
    assert_eq!(c.selected, 2);
    // From inside a group, back is the group before, not the group's own first row.
    c.selected = 4;
    c.group(&items, true);
    assert_eq!(c.selected, 0);
    c.selected = 1;
    c.group(&items, false);
    assert_eq!(c.selected, 2);
    // One group, or none: nowhere to go.
    let mut c = at(1, 0);
    c.group(&sessions(), false);
    assert_eq!(c.selected, 0);
    c.group(&Items::default(), false);
    assert_eq!(c.selected, 0);
}

#[test]
fn the_list_scrolls_with_the_selection_and_a_first_row_brings_its_heading() {
    let items = long();
    assert_eq!((items.len(), items.rows()), (35, 30));
    let mut c = Cursor::default();
    c.fit(&items, 8);
    assert_eq!(c.offset, 0);
    // Down to the tenth row, on line 10: the least scroll that shows it.
    c.selected = 9;
    c.fit(&items, 8);
    assert_eq!(c.offset, 3);
    assert!(c.in_view(&items, 8));
    // A row in sight moves nothing.
    c.selected = 5;
    c.fit(&items, 8);
    assert_eq!(c.offset, 3);
    // Up to a row above the view: it comes to the top.
    c.selected = 1;
    c.fit(&items, 8);
    assert_eq!(c.offset, 2);
    // The first row of a group comes to the top with its heading over it, never alone.
    c = at(10, 20);
    c.fit(&items, 8);
    assert_eq!(c.offset, 12);
    c = at(0, 20);
    c.fit(&items, 8);
    assert_eq!(c.offset, 0);
    // Coming from above, the row is at the bottom and the heading where it falls.
    c = at(10, 0);
    c.fit(&items, 8);
    assert_eq!(c.offset, 6);
    // The last row: the list never scrolls past its end.
    c.selected = 29;
    c.fit(&items, 8);
    assert_eq!(c.offset, 27);
    c.offset = 100;
    c.fit(&items, 8);
    assert_eq!(c.offset, 27);
    // A list that fits is never scrolled, and one line of room shows the row itself.
    c = at(4, 3);
    c.fit(&groups(), 11);
    assert_eq!(c.offset, 0);
    c = at(10, 0);
    c.fit(&items, 1);
    assert_eq!(c.offset, 13);
}

#[test]
fn a_scrolled_list_draws_from_its_offset_with_the_heading_at_the_top() {
    let a = filled((120, 16));
    let items = long();
    let mut c = at(10, 20);
    let shown = Layout::new(a.size, items.len(), items.len())
        .unwrap()
        .shown();
    assert_eq!(shown, 3);
    c.fit(&items, shown);
    let (layout, buf) = render(&a, &items, c);
    let y = layout.list().y;
    assert_eq!(text(&buf, y, TEXT_X, TEXT_X + 8), "Group 1 ");
    assert_eq!(text(&buf, y + 1, X, TEXT_X + 8), "┃   row 1.0 ");
    assert_eq!(text(&buf, y + 2, X, TEXT_X + 8), "    row 1.1 ");
    // The lines after the last one shown are not drawn over the band.
    assert_eq!(buf[(TEXT_X, y + 3)].symbol(), " ");
    assert_eq!(buf[(TEXT_X, y + 4)].bg, ELEMENT);
}

#[test]
fn the_wheel_scrolls_three_lines_a_notch_and_leaves_the_selection() {
    let items = long();
    let mut c = at(2, 0);
    c.scroll(&items, 8, 3);
    assert_eq!(c, at(2, 3));
    assert!(c.in_view(&items, 8));
    c.scroll(&items, 8, 3);
    // The selected row, on line 3, is no longer in sight: the wheel does not move it.
    assert_eq!(c, at(2, 6));
    assert!(!c.in_view(&items, 8));
    c.scroll(&items, 8, -3);
    c.scroll(&items, 8, -3);
    c.scroll(&items, 8, -3);
    assert_eq!(c, at(2, 0));
    c.scroll(&items, 8, 1000);
    assert_eq!(c.offset, 27);
    // A list with no row has nothing out of sight.
    assert!(Cursor::default().in_view(&Items::default(), 3));
}

#[test]
fn the_wheel_never_leaves_a_first_row_at_the_top_without_its_heading() {
    let items = long();
    // From line 10 three lines down is line 13, the first row of group 1: its heading on
    // line 12 comes with it.
    let mut c = at(0, 10);
    c.scroll(&items, 8, 3);
    assert_eq!(c.offset, 12);
    // Up onto the first row of group 2 (line 25) the same way.
    let mut c = at(0, 28);
    c.scroll(&items, 5, -3);
    assert_eq!(c.offset, 24);
    // A note under a heading is held to it like a row.
    let items = groups();
    assert!(
        !edges_whole(&items, 10, 2),
        "the note on line 10 without its heading"
    );
    assert!(edges_whole(&items, 9, 2));
}

#[test]
fn a_heading_is_never_the_last_line_shown_without_its_first_row() {
    let items = long();
    // The wheel: from line 2 three down would end the view on the heading of line 12.
    let mut c = at(0, 2);
    c.scroll(&items, 8, 3);
    assert_eq!(c.offset, 4, "the view ends on the blank line 11");
    // Up from line 25 to 22, a view of 3 lines would end on the heading of line 24.
    let mut c = at(0, 25);
    c.scroll(&items, 3, -3);
    assert_eq!(c.offset, 21, "lines 21 to 23, not 22 to 24");
    // The selection: up to row 9 (line 10) in a view of 3 would end on the heading of
    // line 12; the view starts a line higher, the row still in it.
    let mut c = at(9, 20);
    c.fit(&items, 3);
    assert_eq!(c.offset, 9);
    assert!(c.in_view(&items, 3));
    // Down to row 9 from the top: it ends the view, no heading under it.
    let mut c = at(9, 0);
    c.fit(&items, 3);
    assert_eq!(c.offset, 8);
    // Every offset the wheel and the selection reach keeps the groups whole at both edges.
    for shown in 2..10 {
        for selected in 0..items.rows() {
            for from in 0..items.len() {
                let mut c = at(selected, from);
                c.fit(&items, shown);
                assert!(c.in_view(&items, shown), "{shown} {selected} {from}");
                assert!(
                    edges_whole(&items, c.offset, shown),
                    "{shown} {selected} {from}"
                );
                c.scroll(&items, shown, 3);
                assert!(
                    edges_whole(&items, c.offset, shown),
                    "{shown} {selected} {from}"
                );
                c.scroll(&items, shown, -3);
                assert!(
                    edges_whole(&items, c.offset, shown),
                    "{shown} {selected} {from}"
                );
            }
        }
    }
}

#[test]
fn the_pointer_selects_a_click_presses_and_a_heading_selects_its_first_row() {
    let items = groups();
    let layout = Layout::new(SIZE, items.len(), items.len()).unwrap();
    let ask = |kind, column, row| layout.gesture(&items, 0, &ACTIONS, &mouse(kind, column, row));
    let moved = ct::MouseEventKind::Moved;
    // A row, anywhere across the dialog's width.
    assert_eq!(ask(moved, TEXT_X + 5, LIST + 1), Gesture::Hover(0));
    assert_eq!(ask(moved, X, LIST + 2), Gesture::Hover(1));
    assert_eq!(ask(moved, END - 1, LIST + 7), Gesture::Hover(4));
    assert_eq!(ask(LEFT, TEXT_X + 5, LIST + 5), Gesture::Press(2));
    // A heading selects the first row of its group, when it has one.
    assert_eq!(ask(LEFT, TEXT_X + 5, LIST), Gesture::Group(0));
    assert_eq!(ask(LEFT, TEXT_X + 5, LIST + 4), Gesture::Group(2));
    assert_eq!(ask(LEFT, TEXT_X + 5, LIST + 9), Gesture::None);
    // The pointer on a heading, a blank row or a note selects nothing.
    for y in [LIST, LIST + 3, LIST + 10] {
        assert_eq!(ask(moved, TEXT_X + 5, y), Gesture::None, "row {y}");
        assert_eq!(ask(LEFT, TEXT_X + 5, LIST + 3), Gesture::None);
    }
    // `esc` and a press outside close; the header and the blank rows do nothing.
    assert_eq!(ask(LEFT, RIGHT - 2, HEADER), Gesture::Close);
    assert_eq!(ask(LEFT, TEXT_X, HEADER), Gesture::None);
    assert_eq!(ask(LEFT, X - 1, LIST + 1), Gesture::Close);
    assert_eq!(ask(LEFT, END, LIST + 1), Gesture::Close);
    assert_eq!(ask(LEFT, 0, 0), Gesture::Close);
    let right = ct::MouseEventKind::Down(ct::MouseButton::Right);
    assert_eq!(ask(right, 0, 0), Gesture::Close);
    // Another button inside the dialog does nothing, on a row or on `esc`.
    assert_eq!(ask(right, TEXT_X + 5, LIST + 1), Gesture::None);
    assert_eq!(ask(right, RIGHT - 2, HEADER), Gesture::None);
    // The pointer outside selects nothing, and a release or a drag does nothing.
    assert_eq!(ask(moved, 0, 0), Gesture::None);
    let up = ct::MouseEventKind::Up(ct::MouseButton::Left);
    assert_eq!(ask(up, TEXT_X + 5, LIST + 1), Gesture::None);
    let drag = ct::MouseEventKind::Drag(ct::MouseButton::Left);
    assert_eq!(ask(drag, TEXT_X + 5, LIST + 1), Gesture::None);
}

#[test]
fn a_click_on_an_action_runs_it_and_the_wheel_is_the_lists_alone() {
    let items = groups();
    let layout = Layout::new(SIZE, items.len(), items.len()).unwrap();
    let ask = |kind, column, row| layout.gesture(&items, 0, &ACTIONS, &mouse(kind, column, row));
    // The band is the last three rows: the actions are on the middle one, row 26.
    let band = layout.frame.band().unwrap().y + 1;
    assert_eq!(band, 26);
    assert_eq!(ask(LEFT, TEXT_X, band), Gesture::Action(0));
    assert_eq!(ask(LEFT, RIGHT - 1, band), Gesture::Action(3));
    assert_eq!(ask(LEFT, RIGHT - 16, band), Gesture::Action(2));
    assert_eq!(ask(LEFT, TEXT_X + 20, band), Gesture::None);
    assert_eq!(ask(LEFT, TEXT_X, band - 1), Gesture::None);
    assert_eq!(ask(ct::MouseEventKind::Moved, TEXT_X, band), Gesture::None);
    // The wheel over a row, a heading, a blank row or a note scrolls three lines.
    let (up, down) = (ct::MouseEventKind::ScrollUp, ct::MouseEventKind::ScrollDown);
    for y in [LIST, LIST + 1, LIST + 3, LIST + 10] {
        assert_eq!(ask(down, TEXT_X, y), Gesture::Scroll(3), "row {y}");
        assert_eq!(ask(up, END - 1, y), Gesture::Scroll(-3), "row {y}");
    }
    // Over the header, the band and what is outside the dialog it does nothing.
    for (x, y) in [(TEXT_X, HEADER), (TEXT_X, band), (0, 0), (X - 1, LIST)] {
        assert_eq!(ask(down, x, y), Gesture::None, "{x},{y}");
        assert_eq!(ask(up, x, y), Gesture::None, "{x},{y}");
    }
}

#[test]
fn a_hit_follows_the_scroll_and_is_the_same_in_both_looks() {
    let items = long();
    let layout = Layout::new((120, 16), items.len(), items.len()).unwrap();
    let y = layout.list().y;
    assert_eq!(layout.shown(), 3);
    // Scrolled to line 12: a heading, then the rows 10 and 11.
    let hit = |row| layout.hit(&items, 12, &ACTIONS, (TEXT_X, row));
    assert_eq!(hit(y), Hit::Group(10));
    assert_eq!(hit(y + 1), Hit::Row(10));
    assert_eq!(hit(y + 2), Hit::Row(11));
    assert_eq!(hit(y + 3), Hit::Inside);
    assert_eq!(hit(y - 1), Hit::Inside);
    assert_eq!(layout.hit(&items, 11, &ACTIONS, (TEXT_X, y)), Hit::List);
    // Past the list's last line there is no row.
    assert_eq!(layout.hit(&items, 34, &ACTIONS, (TEXT_X, y)), Hit::Row(29));
    assert_eq!(layout.hit(&items, 34, &ACTIONS, (TEXT_X, y + 1)), Hit::List);
    // The first and last columns are the border in the bordered look: the same hit.
    assert_eq!(layout.hit(&items, 12, &ACTIONS, (X, y + 1)), Hit::Row(10));
    assert_eq!(
        layout.hit(&items, 12, &ACTIONS, (END - 1, y + 1)),
        Hit::Row(10)
    );
    assert_eq!(layout.hit(&items, 12, &ACTIONS, (END, y + 1)), Hit::Outside);
}
