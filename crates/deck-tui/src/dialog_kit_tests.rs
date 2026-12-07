//! The dialog kit: the frame's cells, the header, the buttons, the field, the band, and the
//! backdrop, against `reference/mock.py` (`dialog`, `band`, `scr_confirm`, `scr_rename`, `dim`).

use deck_core::config::Config;
use deck_core::model::TerminalId;
use deck_core::protocol::ServerMsg;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::graphics::Images;
use crate::mirror::tests::mockup;
use crate::modal::{Confirm, Modal, Target};
use crate::surface::contrast;
use crate::tier::Tier;

/// The terminal `mock.py` is drawn for: Catppuccin Mocha, whose palette entry 4 is its blue.
const BG: Rgb = (0x1e, 0x1e, 0x2e);
const FG: Rgb = (0xcd, 0xd6, 0xf4);
const BLUE: Rgb = (0x89, 0xb4, 0xfa);
/// `mock.py`'s `PANEL`, `ELEMENT`, `SELECT` and `MUTED` for that terminal.
const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
const ELEMENT: Color = Color::Rgb(0x2d, 0x2e, 0x3f);
const SELECT: Color = Color::Rgb(0x36, 0x37, 0x49);
const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);
/// The text colour: the terminal's default foreground.
const TEXT: Color = Color::Reset;

fn rgb(c: Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

fn mocha() -> Outer {
    let mut palette = [None; 16];
    palette[4] = Some(BLUE);
    Outer::new(Some(FG), Some(BG), palette)
}

/// The kit of the filled look on a terminal with the colours of `outer`.
fn filled<'a>(theme: &'a Theme, outer: &'a Outer) -> Kit<'a> {
    let surface = Surface::new(theme, outer, true);
    assert!(surface.filled);
    Kit { surface, theme }
}

/// The kit of the bordered look: `outer` told no colours.
fn bordered<'a>(theme: &'a Theme, outer: &'a Outer) -> Kit<'a> {
    let surface = Surface::new(theme, outer, true);
    assert!(!surface.filled);
    Kit { surface, theme }
}

fn buffer(cols: u16, rows: u16) -> Buffer {
    Buffer::empty(Rect::new(0, 0, cols, rows))
}

/// Columns `from..to` of row `y`.
fn text(buf: &Buffer, y: u16, from: u16, to: u16) -> String {
    (from..to).map(|x| buf[(x, y)].symbol()).collect()
}

/// The 60 by 8 frame of a dialog with four body rows in an 80 by 32 window: from row 8, a
/// quarter of 32, so its header is on row 9, its body from row 11 and its fourth body row 14.
fn small() -> Frame {
    Frame::new((80, 32), Width::Medium, 4, false).unwrap()
}

/// The same frame in the narrowest window: 18 columns from column 1.
fn narrow() -> Frame {
    Frame::new((20, 32), Width::Medium, 4, false).unwrap()
}

/// The 88 by 12 frame of a list with six rows and a band in a 120 by 40 window.
fn list() -> Frame {
    Frame::new((120, 40), Width::Large, 6, true).unwrap()
}

const ACTIONS: [(&str, &str); 4] = [
    ("switch", "enter"),
    ("new", "ctrl+o"),
    ("rename", "ctrl+r"),
    ("kill", "ctrl+x"),
];

#[test]
fn the_frame_is_centred_at_its_top_and_never_wider_than_the_window_minus_two() {
    // 60 columns from column 10, its top a quarter of the window's height down: row 8 of 32
    // rows, row 6 of 24 (and of 27: the quarter is rounded down).
    assert_eq!(small().rect, Rect::new(10, 8, 60, 8));
    let medium = Frame::new((80, 24), Width::Medium, 4, false).unwrap();
    assert_eq!(medium.rect, Rect::new(10, 6, 60, 8));
    let odd = Frame::new((80, 27), Width::Medium, 3, false).unwrap();
    assert_eq!(odd.rect, Rect::new(10, 6, 60, 7));
    // The large width does not fit 80 columns: the window minus 2.
    let large = Frame::new((80, 24), Width::Large, 4, true).unwrap();
    assert_eq!(large.rect, Rect::new(1, 6, 78, 10));
    // 300 by 80: both widths, centred.
    let medium = Frame::new((300, 80), Width::Medium, 4, false).unwrap();
    assert_eq!(medium.rect, Rect::new(120, 20, 60, 8));
    let large = Frame::new((300, 80), Width::Large, 10, true).unwrap();
    assert_eq!(large.rect, Rect::new(106, 20, 88, 16));
    // The rows: three above the body, then one blank row or the three of the band.
    assert_eq!(list().rect, Rect::new(16, 10, 88, 12));
    assert_eq!(list().band(), Some(Rect::new(16, 19, 88, 3)));
    assert_eq!(small().band(), None);
    assert_eq!((small().header_y(), small().body_y()), (9, 11));
    // The text is four columns in from each side.
    assert_eq!((small().text_x(), small().text_width()), (14, 52));
    assert_eq!(Frame::text_cols((80, 24), Width::Medium), 52);
    assert_eq!(Frame::text_cols((300, 80), Width::Large), 80);
    assert_eq!(Frame::text_cols((20, 24), Width::Medium), 10);
}

#[test]
fn a_frame_that_would_not_fit_moves_up_and_a_window_too_small_has_none() {
    // A quarter of 10 rows is row 2, where 8 rows just fit; a quarter of 24 is row 6.
    let fits = Frame::new((80, 24), Width::Medium, 4, false).unwrap();
    assert_eq!(fits.rect, Rect::new(10, 6, 60, 8));
    // Placed for 16 rows of body (a list without its filter), 20 rows are too tall for row 6
    // and the same as much under it: centred, from row 2, and a filter keeps that top.
    let tall = Frame::placed((80, 24), Width::Medium, 16, false, 16).unwrap();
    assert_eq!(tall.rect, Rect::new(10, 2, 60, 20));
    let filtered = Frame::placed((80, 24), Width::Medium, 4, false, 16).unwrap();
    assert_eq!(filtered.rect, Rect::new(10, 2, 60, 8));
    // In 10 rows an 8-row dialog is centred too: row 1.
    let fits = Frame::new((80, 10), Width::Medium, 4, false).unwrap();
    assert_eq!(fits.rect, Rect::new(10, 1, 60, 8));
    // A quarter of 9 rows is row 2 too, where they do not: it moves up to row 1, and in a
    // window exactly as tall as the dialog to row 0.
    let up = Frame::new((80, 9), Width::Medium, 4, false).unwrap();
    assert_eq!(up.rect, Rect::new(10, 1, 60, 8));
    let exact = Frame::new((80, 8), Width::Medium, 4, false).unwrap();
    assert_eq!(exact.rect.y, 0);
    // A dialog with no body, in a window one row taller than it: row 1.
    let least = Frame::new((80, 5), Width::Medium, 0, false).unwrap();
    assert_eq!(least.rect, Rect::new(10, 1, 60, 4));
    // Fewer rows than the dialog has, or under 20 columns: nothing.
    assert_eq!(Frame::new((80, 7), Width::Medium, 4, false), None);
    assert_eq!(Frame::new((19, 24), Width::Medium, 4, false), None);
    // The narrowest window: 18 columns from column 1.
    let tiny = Frame::new((20, 24), Width::Medium, 4, false).unwrap();
    assert_eq!(tiny.rect, Rect::new(1, 6, 18, 8));
    assert_eq!(narrow().rect, Rect::new(1, 8, 18, 8));
}

#[test]
fn the_filled_frame_is_a_panel_block_with_the_title_at_the_left_and_esc_at_the_right() {
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = small();
    let mut buf = buffer(80, 24);
    buf.set_string(0, 9, "x".repeat(80), Style::new());
    kit.frame(&mut buf, &frame);
    kit.header(&mut buf, &frame, "Close terminal");
    // A block of the `panel` shade with no border, blank but for the header.
    for y in 8..16 {
        for x in 10..70 {
            assert_eq!(buf[(x, y)].bg, PANEL, "{x},{y}");
        }
        assert_eq!(buf[(9, y)].bg, Color::Reset, "row {y}");
        assert_eq!(buf[(70, y)].bg, Color::Reset, "row {y}");
        if y != 9 {
            assert_eq!(text(&buf, y, 10, 70).trim(), "", "row {y}");
        }
    }
    assert_eq!(buf[(9, 9)].symbol(), "x");
    // The header: the title bold in the text colour, `esc` muted, each four columns in.
    let header = format!("    Close terminal{}esc    ", " ".repeat(35));
    assert_eq!(text(&buf, 9, 10, 70), header);
    let title = &buf[(14, 9)];
    assert_eq!((title.fg, title.bg), (TEXT, PANEL));
    assert!(title.modifier.contains(Modifier::BOLD));
    assert_eq!(frame.esc(), Rect::new(63, 9, 3, 1));
    let esc = &buf[(63, 9)];
    assert_eq!((esc.symbol(), esc.fg, esc.bg), ("e", MUTED, PANEL));
    assert!(!esc.modifier.contains(Modifier::BOLD));
}

#[test]
fn a_long_title_is_cut_before_esc_and_wide_characters_keep_their_columns() {
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = narrow();
    let mut buf = buffer(20, 24);
    kit.frame(&mut buf, &frame);
    kit.header(&mut buf, &frame, "Close terminal");
    // Ten columns of text from column 5: six for the title, a blank, `esc`.
    assert_eq!(text(&buf, 9, 5, 15), "Close… esc");
    let frame = small();
    let mut buf = buffer(80, 24);
    kit.frame(&mut buf, &frame);
    kit.header(&mut buf, &frame, "名前 を変更");
    assert_eq!(buf[(14, 9)].symbol(), "名");
    assert_eq!(buf[(16, 9)].symbol(), "前");
    assert_eq!(buf[(18, 9)].symbol(), " ");
    assert_eq!(buf[(19, 9)].symbol(), "を");
    assert_eq!(text(&buf, 9, 63, 66), "esc");
}

#[test]
fn the_buttons_end_at_the_text_edge_and_the_active_one_is_the_accent_fill() {
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = small();
    let labels = ["Cancel", "Close"];
    // ` Close ` ends at the text's right edge; ` Cancel ` is one column before it.
    let rects = frame.buttons(13, &labels);
    assert_eq!(
        rects,
        [Some(Rect::new(50, 13, 8, 1)), Some(Rect::new(59, 13, 7, 1))]
    );
    let mut buf = buffer(80, 24);
    kit.frame(&mut buf, &frame);
    kit.buttons(&mut buf, &frame, 13, &labels, 1);
    assert_eq!(text(&buf, 13, 49, 70), "  Cancel   Close     ");
    // The active button: the accent (the terminal's blue) under its label and its padding,
    // the text in the terminal's background, which contrasts more with that blue.
    for x in 59..66 {
        assert_eq!((buf[(x, 13)].bg, buf[(x, 13)].fg), (rgb(BLUE), rgb(BG)));
    }
    // The other one: muted text, no fill; and no fill between them or after them.
    for x in (50..59).chain(66..70) {
        assert_eq!(buf[(x, 13)].bg, PANEL, "column {x}");
    }
    assert_eq!(buf[(51, 13)].fg, MUTED);
    // The other way around.
    kit.frame(&mut buf, &frame);
    kit.buttons(&mut buf, &frame, 13, &labels, 0);
    assert_eq!((buf[(51, 13)].bg, buf[(51, 13)].fg), (rgb(BLUE), rgb(BG)));
    assert_eq!((buf[(60, 13)].bg, buf[(60, 13)].fg), (PANEL, MUTED));
}

#[test]
fn a_column_hits_the_button_whose_cells_hold_it() {
    let frame = small();
    let labels = ["Cancel", "Close"];
    let at = |x: u16, y: u16| frame.button_at(13, &labels, (x, y));
    assert_eq!(at(49, 13), None);
    assert_eq!(at(50, 13), Some(0));
    assert_eq!(at(57, 13), Some(0));
    assert_eq!(at(58, 13), None);
    assert_eq!(at(59, 13), Some(1));
    assert_eq!(at(65, 13), Some(1));
    assert_eq!(at(66, 13), None);
    assert_eq!(at(60, 12), None);
    assert_eq!(at(60, 14), None);
    // The bordered look has the same cells: the hit test knows no look.
    assert_eq!(frame.button_at(13, &["Save"], (60, 13)), Some(0));
    assert_eq!(frame.button_at(13, &["Save"], (59, 13)), None);
    // In a frame too narrow for both, the left one is dropped.
    assert_eq!(
        narrow().buttons(13, &labels),
        [None, Some(Rect::new(8, 13, 7, 1))]
    );
}

#[test]
fn the_active_buttons_text_is_the_colour_that_contrasts_more_with_the_accent() {
    let labels = ["Cancel", "Close"];
    let frame = small();
    let draw = |theme: &Theme, outer: &Outer| {
        let mut buf = buffer(80, 24);
        let kit = filled(theme, outer);
        kit.frame(&mut buf, &frame);
        kit.buttons(&mut buf, &frame, 13, &labels, 1);
        (buf[(60, 13)].fg, buf[(60, 13)].bg)
    };
    let accent = |text: &str| {
        Config::parse(&format!("[theme]\naccent = \"{text}\""))
            .unwrap()
            .config
            .theme
    };
    let (black, white) = ((0, 0, 0), (255, 255, 255));
    let xterm_blue = (0, 0, 0xee);
    let dark = mocha();
    let untold = Outer::new(Some(FG), Some(BG), [None; 16]);
    let light = Outer::new(Some(black), Some(white), [None; 16]);
    let default = Theme::default();
    // The default accent is palette entry 4. A terminal that told it is a pale blue: the
    // fill is that blue, written as RGB, and the text its dark background.
    assert_eq!(draw(&default, &dark), (rgb(BG), rgb(BLUE)));
    // A terminal that told no palette: the fill is the blue the text was chosen against,
    // xterm's #0000ee, as RGB. Written as index 4 the terminal would paint its own blue,
    // which on this one is the pale #89b4fa, under the light text chosen for a dark blue.
    assert_eq!(draw(&default, &untold), (rgb(FG), rgb(xterm_blue)));
    // A light terminal with that dark blue: its white background, the lighter of its two.
    assert_eq!(draw(&default, &light), (rgb(white), rgb(xterm_blue)));
    // A hex accent is the fill as it is: a pale one on a light terminal and a dark one on a
    // dark terminal take the text colour.
    let pale = accent("#f9e2af");
    assert_eq!(draw(&pale, &light), (rgb(black), rgb((0xf9, 0xe2, 0xaf))));
    let deep = accent("#1e3a8a");
    assert_eq!(draw(&deep, &dark), (rgb(FG), rgb((0x1e, 0x3a, 0x8a))));
    // Each reads as it is drawn: the fill and the text are both RGB, so what the terminal
    // paints is what was compared. WCAG's 4.5 to 1 for text, and never the worse of the two.
    for (theme, outer) in [
        (&default, &dark),
        (&default, &untold),
        (&default, &light),
        (&pale, &light),
        (&deep, &dark),
    ] {
        let (Color::Rgb(r, g, b), Color::Rgb(fr, fg, fb)) = draw(theme, outer) else {
            panic!("a filled button's text and fill are RGB colours");
        };
        let fill = (fr, fg, fb);
        let chosen = contrast((r, g, b), fill);
        assert!(chosen >= 4.5, "{chosen} on {fill:?}");
        assert!(chosen >= contrast(outer.text(), fill));
        assert!(chosen >= contrast(outer.back(), fill));
    }
}

#[test]
fn the_field_is_an_element_row_with_the_text_two_columns_in_and_a_reversed_cursor() {
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = small();
    let mut buf = buffer(80, 24);
    kit.frame(&mut buf, &frame);
    kit.field(&mut buf, &frame, 11, &Editor::new("api + tests"));
    // The `element` shade across the text's columns, and not past them.
    for x in 14..66 {
        assert_eq!(buf[(x, 11)].bg, ELEMENT, "column {x}");
    }
    assert_eq!((buf[(13, 11)].bg, buf[(66, 11)].bg), (PANEL, PANEL));
    assert_eq!(text(&buf, 11, 14, 28), "  api + tests ");
    assert_eq!(buf[(16, 11)].fg, TEXT);
    // The cursor: a reversed blank after the text, which shows as the text colour.
    let cursor = &buf[(27, 11)];
    assert_eq!(
        (cursor.symbol(), cursor.fg, cursor.bg),
        (" ", TEXT, ELEMENT)
    );
    assert!(cursor.modifier.contains(Modifier::REVERSED));
    assert!(!buf[(26, 11)].modifier.contains(Modifier::REVERSED));
    assert!(!buf[(28, 11)].modifier.contains(Modifier::REVERSED));
}

#[test]
fn a_long_value_scrolls_in_the_field_and_the_cursor_can_sit_on_a_character() {
    use deck_core::keys::{KeyCode, KeyEvent, Modifiers};
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = small();
    let mut buf = buffer(80, 24);
    kit.frame(&mut buf, &frame);
    let long = format!("start{}end", "x".repeat(80));
    let mut editor = Editor::new(&long);
    kit.field(&mut buf, &frame, 11, &editor);
    // 48 columns between the paddings: the last 47 characters and the cursor.
    assert_eq!(text(&buf, 11, 14, 16), "  ");
    assert_eq!(text(&buf, 11, 16, 63), format!("{}end", "x".repeat(44)));
    assert!(buf[(63, 11)].modifier.contains(Modifier::REVERSED));
    assert_eq!(text(&buf, 11, 64, 66), "  ");
    assert_eq!(buf[(66, 11)].bg, PANEL);
    // At the start, the cursor is on the first character and the end is cut.
    editor.on_key(&KeyEvent::new(KeyCode::Home, Modifiers::NONE));
    kit.frame(&mut buf, &frame);
    kit.field(&mut buf, &frame, 11, &editor);
    assert_eq!(text(&buf, 11, 16, 64), format!("start{}", "x".repeat(43)));
    assert!(buf[(16, 11)].modifier.contains(Modifier::REVERSED));
    assert!(!buf[(17, 11)].modifier.contains(Modifier::REVERSED));
    assert_eq!(text(&buf, 11, 64, 66), "  ");
    // Wide characters take two columns each; the cursor follows them.
    kit.frame(&mut buf, &frame);
    kit.field(&mut buf, &frame, 11, &Editor::new("日本"));
    assert_eq!(buf[(16, 11)].symbol(), "日");
    assert_eq!(buf[(18, 11)].symbol(), "本");
    assert!(buf[(20, 11)].modifier.contains(Modifier::REVERSED));
}

#[test]
fn the_cursor_on_a_wide_character_at_the_scroll_edge_keeps_both_its_columns() {
    use deck_core::keys::{KeyCode, KeyEvent, Modifiers};
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = small();
    let mut buf = buffer(80, 24);
    kit.frame(&mut buf, &frame);
    // A value longer than the field that ends in a wide character, the cursor moved onto it.
    let mut editor = Editor::new(&format!("{}日", "x".repeat(60)));
    editor.on_key(&KeyEvent::new(KeyCode::Left, Modifiers::NONE));
    kit.field(&mut buf, &frame, 11, &editor);
    // 48 columns between the paddings: 46 characters, then the two columns of the character
    // under the cursor, shown whole and reversed. One column would not hold it.
    assert_eq!(text(&buf, 11, 14, 16), "  ");
    assert_eq!(text(&buf, 11, 16, 62), "x".repeat(46));
    let cursor = &buf[(62, 11)];
    assert_eq!((cursor.symbol(), cursor.bg), ("日", ELEMENT));
    assert!(cursor.modifier.contains(Modifier::REVERSED));
    assert!(!buf[(61, 11)].modifier.contains(Modifier::REVERSED));
    // The padding after it is the field's, not the cursor's.
    for x in 64..66 {
        assert_eq!((buf[(x, 11)].symbol(), buf[(x, 11)].bg), (" ", ELEMENT));
        assert!(!buf[(x, 11)].modifier.contains(Modifier::REVERSED));
    }
    // The same in the middle of wide text: the character under the cursor is never cut.
    let mut editor = Editor::new(&"日本".repeat(20));
    for _ in 0..3 {
        editor.on_key(&KeyEvent::new(KeyCode::Left, Modifiers::NONE));
    }
    kit.frame(&mut buf, &frame);
    kit.field(&mut buf, &frame, 11, &editor);
    let under = (16..64)
        .find(|x| buf[(*x, 11)].modifier.contains(Modifier::REVERSED))
        .expect("a cursor in the field");
    assert_eq!(buf[(under, 11)].symbol(), "本");
    assert!(under + 2 <= 64);
}

#[test]
fn a_wide_character_cut_by_the_frames_left_edge_is_blanked() {
    let theme = Theme::default();
    let (colours, none) = (mocha(), Outer::default());
    for kit in [filled(&theme, &colours), bordered(&theme, &none)] {
        let frame = small();
        let mut buf = buffer(80, 24);
        // Wide text under the dialog, on three of its rows: a character that starts on the
        // column before the frame (9) and would spill onto its first column, one that ends
        // there, and a narrow one.
        buf.set_string(1, 8, "日本語日本", Style::new());
        buf.set_string(0, 11, "日本語日本", Style::new());
        buf.set_string(9, 13, "x", Style::new());
        assert_eq!(buf[(9, 8)].symbol(), "本");
        assert_eq!(buf[(8, 11)].symbol(), "本");
        kit.frame(&mut buf, &frame);
        // The half-covered character is a blank; the others are as they were.
        assert_eq!(buf[(9, 8)].symbol(), " ");
        assert_eq!(buf[(7, 8)].symbol(), "日");
        assert_eq!(buf[(8, 11)].symbol(), "本");
        assert_eq!(buf[(9, 13)].symbol(), "x");
        // The frame's own first column is its own: blank, or the border's line.
        let edge = if kit.surface.filled { " " } else { "│" };
        assert_eq!(buf[(10, 11)].symbol(), edge);
        let corner = if kit.surface.filled { " " } else { "╭" };
        assert_eq!(buf[(10, 8)].symbol(), corner);
    }
    // A frame on the window's first column has no cell before it.
    let wide = Frame::new((60, 32), Width::Medium, 4, false).unwrap();
    assert_eq!(wide.rect.x, 1);
    let flush = Frame {
        rect: Rect::new(0, 8, 20, 8),
        band: false,
    };
    let mut buf = buffer(80, 24);
    filled(&theme, &colours).frame(&mut buf, &flush);
    assert_eq!(buf[(0, 8)].bg, PANEL);
}

#[test]
fn the_band_is_three_element_rows_with_the_first_action_left_and_the_others_right() {
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = list();
    let mut buf = buffer(120, 40);
    kit.frame(&mut buf, &frame);
    kit.band(&mut buf, &frame, &ACTIONS, None);
    // Three rows of the `element` shade across the frame; the body above them is `panel`.
    for y in 19..22 {
        for x in 16..104 {
            assert_eq!(buf[(x, y)].bg, ELEMENT, "{x},{y}");
        }
    }
    assert_eq!(buf[(16, 18)].bg, PANEL);
    assert_eq!(text(&buf, 19, 16, 104).trim(), "");
    assert_eq!(text(&buf, 21, 16, 104).trim(), "");
    // The first action at the text's left edge; the others end at its right edge, three
    // columns apart. Each takes a column of padding on each side.
    assert_eq!(
        frame.actions(&ACTIONS),
        [
            Some(Rect::new(19, 20, 14, 1)),
            Some(Rect::new(59, 20, 12, 1)),
            Some(Rect::new(72, 20, 15, 1)),
            Some(Rect::new(88, 20, 13, 1)),
        ]
    );
    let row = format!(
        "    switch enter{}new ctrl+o   rename ctrl+r   kill ctrl+x    ",
        " ".repeat(28)
    );
    assert_eq!(text(&buf, 20, 16, 104), row);
    // The label in the text colour, the key muted.
    assert_eq!((buf[(20, 20)].symbol(), buf[(20, 20)].fg), ("s", TEXT));
    assert_eq!((buf[(27, 20)].symbol(), buf[(27, 20)].fg), ("e", MUTED));
    assert_eq!((buf[(89, 20)].symbol(), buf[(89, 20)].fg), ("k", TEXT));
    assert_eq!((buf[(94, 20)].symbol(), buf[(94, 20)].fg), ("c", MUTED));
}

#[test]
fn the_action_under_the_pointer_is_a_step_lighter_and_a_cell_hits_its_action() {
    let (theme, outer) = (Theme::default(), mocha());
    let kit = filled(&theme, &outer);
    let frame = list();
    let mut buf = buffer(120, 40);
    kit.frame(&mut buf, &frame);
    kit.band(&mut buf, &frame, &ACTIONS, Some((90, 20)));
    for x in 88..101 {
        assert_eq!(buf[(x, 20)].bg, SELECT, "column {x}");
    }
    assert_eq!((buf[(87, 20)].bg, buf[(101, 20)].bg), (ELEMENT, ELEMENT));
    assert_eq!(buf[(73, 20)].bg, ELEMENT);
    assert_eq!((buf[(89, 20)].fg, buf[(94, 20)].fg), (TEXT, MUTED));
    let at = |x: u16, y: u16| frame.action_at(&ACTIONS, (x, y));
    assert_eq!(at(19, 20), Some(0));
    assert_eq!(at(32, 20), Some(0));
    assert_eq!(at(33, 20), None);
    assert_eq!(at(59, 20), Some(1));
    assert_eq!(at(72, 20), Some(2));
    assert_eq!(at(100, 20), Some(3));
    assert_eq!(at(101, 20), None);
    assert_eq!(at(90, 19), None);
    // A frame with no band has no actions.
    assert_eq!(small().actions(&ACTIONS), [None; 4]);
}

#[test]
fn actions_that_do_not_fit_are_dropped_from_the_left_of_the_right_hand_group() {
    // 38 columns: 30 of text from column 5. `kill` fits after `switch enter` and three
    // columns; `rename` would not, so it and `new` at its left are dropped.
    let frame = Frame::new((40, 30), Width::Large, 6, true).unwrap();
    assert_eq!(frame.rect, Rect::new(1, 7, 38, 12));
    assert_eq!(
        frame.actions(&ACTIONS),
        [
            Some(Rect::new(4, 17, 14, 1)),
            None,
            None,
            Some(Rect::new(23, 17, 13, 1)),
        ]
    );
    let (theme, outer) = (Theme::default(), mocha());
    let mut buf = buffer(40, 30);
    filled(&theme, &outer).frame(&mut buf, &frame);
    filled(&theme, &outer).band(&mut buf, &frame, &ACTIONS, None);
    assert_eq!(
        text(&buf, 17, 1, 39),
        "    switch enter       kill ctrl+x    "
    );
}

#[test]
fn the_bordered_frame_has_its_line_on_the_outer_ring_and_the_same_cells_inside() {
    let (theme, outer) = (Theme::default(), Outer::default());
    let kit = bordered(&theme, &outer);
    let frame = small();
    let labels = ["Cancel", "Close"];
    let mut buf = buffer(80, 24);
    kit.frame(&mut buf, &frame);
    kit.header(&mut buf, &frame, "Close terminal");
    kit.buttons(&mut buf, &frame, 13, &labels, 1);
    kit.field(&mut buf, &frame, 11, &Editor::new("deck"));
    // The top blank row and the last row are the borders, the first and last columns the
    // sides: the rect is the filled look's.
    assert_eq!(text(&buf, 8, 10, 70), format!("╭{}╮", "─".repeat(58)));
    assert_eq!(text(&buf, 15, 10, 70), format!("╰{}╯", "─".repeat(58)));
    for y in 9..15 {
        assert_eq!((buf[(10, y)].symbol(), buf[(69, y)].symbol()), ("│", "│"));
    }
    assert_eq!(buf[(10, 8)].fg, color(theme.border));
    assert_eq!(buf[(9, 8)].symbol(), " ");
    // The header and the buttons are in the same cells as in the filled look.
    let header = format!("│   Close terminal{}esc   │", " ".repeat(35));
    assert_eq!(text(&buf, 9, 10, 70), header);
    assert_eq!(buf[(63, 9)].fg, color(theme.muted));
    assert_eq!(text(&buf, 13, 49, 70), "  Cancel   Close    │");
    // No shade and no accent fill: the active button is reversed.
    for x in 59..66 {
        let cell = &buf[(x, 13)];
        assert!(cell.modifier.contains(Modifier::REVERSED), "column {x}");
        assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset));
    }
    assert!(!buf[(51, 13)].modifier.contains(Modifier::REVERSED));
    assert_eq!(buf[(51, 13)].fg, color(theme.muted));
    // The field: the default background, underlined across its columns.
    for x in 14..66 {
        let cell = &buf[(x, 11)];
        assert_eq!(cell.bg, Color::Reset, "column {x}");
        assert!(cell.modifier.contains(Modifier::UNDERLINED), "column {x}");
    }
    assert!(!buf[(13, 11)].modifier.contains(Modifier::UNDERLINED));
    assert_eq!(text(&buf, 11, 16, 20), "deck");
    assert!(buf[(20, 11)].modifier.contains(Modifier::REVERSED));
}

#[test]
fn the_bordered_band_starts_with_a_rule_joined_to_the_sides_and_rows_stop_inside_them() {
    let (theme, outer) = (Theme::default(), Outer::default());
    let kit = bordered(&theme, &outer);
    let frame = list();
    let mut buf = buffer(120, 40);
    kit.frame(&mut buf, &frame);
    kit.band(&mut buf, &frame, &ACTIONS, Some((90, 20)));
    // The band's first row is a rule, its last row the dialog's bottom border.
    assert_eq!(text(&buf, 19, 16, 104), format!("├{}┤", "─".repeat(86)));
    assert_eq!(text(&buf, 21, 16, 104), format!("╰{}╯", "─".repeat(86)));
    assert_eq!(buf[(16, 19)].fg, color(theme.border));
    // The actions are in the filled look's cells, between the sides.
    let row = format!(
        "│   switch enter{}new ctrl+o   rename ctrl+r   kill ctrl+x   │",
        " ".repeat(28)
    );
    assert_eq!(text(&buf, 20, 16, 104), row);
    // The action under the pointer has the `hover` role; no other cell has a background.
    assert_eq!(buf[(90, 20)].bg, color(theme.hover));
    assert_eq!(buf[(73, 20)].bg, Color::Reset);
    // A selected row or a hover stops inside the side borders; the filled look's goes
    // across the frame.
    assert_eq!(kit.row(&frame, 14), Rect::new(17, 14, 86, 1));
    let colours = mocha();
    assert_eq!(
        filled(&theme, &colours).row(&frame, 14),
        Rect::new(16, 14, 88, 1)
    );
    // The other border styles join the rule with their own glyphs.
    for (style, left, line, right) in [
        ("plain", "├", "─", "┤"),
        ("thick", "┣", "━", "┫"),
        ("double", "╠", "═", "╣"),
    ] {
        let theme = Config::parse(&format!("[theme]\nborder_style = \"{style}\""))
            .unwrap()
            .config
            .theme;
        let mut buf = buffer(120, 40);
        bordered(&theme, &outer).frame(&mut buf, &frame);
        assert_eq!(
            text(&buf, 19, 16, 104),
            format!("{left}{}{right}", line.repeat(86)),
            "{style}"
        );
    }
}

#[test]
fn text_wraps_at_its_spaces_and_a_word_wider_than_a_line_is_cut() {
    assert_eq!(
        wrap("Close space \"deck\" and its 12 terminals?", 20),
        ["Close space \"deck\"", "and its 12", "terminals?"]
    );
    assert_eq!(wrap("one line", 20), ["one line"]);
    assert_eq!(wrap("exactly ten", 11), ["exactly ten"]);
    assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
    assert_eq!(
        wrap("a /very/long/path b", 6),
        ["a", "/very/", "long/p", "ath b"]
    );
    // Wide characters count two columns each.
    assert_eq!(wrap("日本語 テスト", 6), ["日本語", "テスト"]);
    assert_eq!(wrap("日本語", 4), ["日本", "語"]);
    assert!(wrap("", 10).is_empty());
    assert!(wrap("text", 0).is_empty());
}

#[test]
fn the_backdrop_multiplies_every_colour_by_105_over_255() {
    // Black at alpha 150 of 255 leaves 105 of 255, rounded to the nearest (`mock.py`'s `dim`).
    assert_eq!(dim((255, 255, 255)), (105, 105, 105));
    assert_eq!(dim((0, 0, 0)), (0, 0, 0));
    assert_eq!(dim((17, 34, 51)), (7, 14, 21));
    // Down under a half and up over it: 1 is 0.41, 2 is 0.82, 3 is 1.24, 4 is 1.65.
    assert_eq!(dim((1, 2, 3)), (0, 1, 1));
    assert_eq!(dim((4, 5, 6)), (2, 2, 2));
    // OpenCode's backdrop over Catppuccin's background is #0c0c13: 46 is 18.94, so 19.
    assert_eq!(dim(BG), (12, 12, 19));
    assert_eq!(dim(FG), (84, 88, 100));
    assert_eq!(dim((0x25, 0x25, 0x36)), (15, 15, 22));
    assert_eq!(dim((0x93, 0x99, 0xb2)), (61, 63, 73));
    assert_eq!(dim(BLUE), (56, 74, 103));
    // Every channel is the nearest whole number to the exact product.
    for v in 0..=255u8 {
        let exact = f64::from(v) * 105.0 / 255.0;
        assert_eq!(f64::from(dim((v, v, v)).0), exact.round(), "{v}");
    }
}

#[test]
fn default_indexed_rgb_and_reversed_cells_are_all_darkened_to_rgb() {
    let outer = mocha();
    let mut buf = buffer(8, 2);
    // Default colours; one of the 16 the terminal told, one it did not, the cube and the
    // grey ramp; RGB; a reversed cell.
    buf[(1, 0)].set_fg(Color::Blue).set_bg(Color::Red);
    buf[(2, 0)]
        .set_fg(Color::Indexed(196))
        .set_bg(Color::Indexed(236));
    buf[(3, 0)]
        .set_fg(Color::Rgb(255, 255, 255))
        .set_bg(Color::Rgb(0, 0, 0));
    buf[(4, 0)].set_style(Style::new().add_modifier(Modifier::REVERSED));
    buf[(5, 0)]
        .set_style(
            Style::new()
                .fg(Color::Rgb(1, 2, 3))
                .bg(Color::Green)
                .add_modifier(Modifier::REVERSED | Modifier::BOLD),
        )
        .set_symbol("x");
    // An underline with its own colour, and one that follows the text.
    buf[(6, 0)].set_style(
        Style::new()
            .add_modifier(Modifier::UNDERLINED)
            .underline_color(Color::Rgb(255, 0, 255)),
    );
    buf[(7, 0)].set_style(Style::new().add_modifier(Modifier::UNDERLINED));
    darken(&mut buf, &outer, Rect::new(0, 1, 8, 1));
    let colours = |x: u16| (buf[(x, 0)].fg, buf[(x, 0)].bg);
    let (text, back) = (rgb(dim(FG)), rgb(dim(BG)));
    // The default background becomes an explicit colour.
    assert_eq!(colours(0), (text, back));
    assert_eq!(
        colours(0),
        (Color::Rgb(84, 88, 100), Color::Rgb(12, 12, 19))
    );
    // Entry 4 is the terminal's own blue; entry 1 it did not tell: xterm's #cd0000.
    assert_eq!(colours(1), (rgb(dim(BLUE)), Color::Rgb(84, 0, 0)));
    assert_eq!(colours(1).0, Color::Rgb(56, 74, 103));
    // 196 is the cube's #ff0000 and 236 the ramp's #303030.
    assert_eq!(colours(2), (Color::Rgb(105, 0, 0), Color::Rgb(20, 20, 20)));
    assert_eq!(colours(3), (Color::Rgb(105, 105, 105), Color::Rgb(0, 0, 0)));
    // A reversed cell stays reversed with both colours darkened: it shows the darkened
    // text colour as its background.
    assert_eq!(colours(4), (text, back));
    assert!(buf[(4, 0)].modifier.contains(Modifier::REVERSED));
    // The standard green (#00cd00) of the terminal that did not tell its own.
    assert_eq!(colours(5), (Color::Rgb(0, 1, 1), Color::Rgb(0, 84, 0)));
    assert_eq!(
        buf[(5, 0)].modifier,
        Modifier::REVERSED | Modifier::BOLD,
        "the attributes stay"
    );
    assert_eq!(buf[(5, 0)].symbol(), "x");
    assert_eq!(buf[(6, 0)].underline_color, Color::Rgb(105, 0, 105));
    assert_eq!(buf[(7, 0)].underline_color, Color::Reset);
    // Inside the dialog's rect nothing is darkened.
    for x in 0..8 {
        let cell = &buf[(x, 1)];
        assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset), "{x}");
    }
}

#[test]
fn an_image_cell_keeps_its_foreground_and_underline_and_only_its_background_darkens() {
    let outer = mocha();
    let mut buf = buffer(3, 1);
    // An image a program placed, and an icon: the foreground is the image's id.
    let symbol = "\u{10EEEE}\u{0305}\u{0305}";
    buf[(0, 0)]
        .set_symbol(symbol)
        .set_fg(Color::Rgb(0xde, 0xc0, 0x01))
        .set_bg(PANEL);
    buf[(1, 0)].set_symbol(symbol).set_fg(Color::Indexed(7));
    buf[(1, 0)].underline_color = Color::Rgb(200, 200, 200);
    darken(&mut buf, &outer, Rect::default());
    assert_eq!(buf[(0, 0)].fg, Color::Rgb(0xde, 0xc0, 0x01));
    assert_eq!(buf[(0, 0)].bg, Color::Rgb(15, 15, 22));
    assert_eq!(buf[(0, 0)].symbol(), symbol);
    assert_eq!(buf[(1, 0)].fg, Color::Indexed(7));
    assert_eq!(buf[(1, 0)].underline_color, Color::Rgb(200, 200, 200));
    assert_eq!(buf[(1, 0)].bg, rgb(dim(BG)));
    // A plain cell beside them is darkened whole.
    assert_eq!(buf[(2, 0)].fg, rgb(dim(FG)));
}

#[test]
fn an_icons_darkened_tint_comes_from_the_colour_its_glyph_would_show() {
    let outer = mocha();
    // The text colour, a role, an RGB colour; a reversed cell shows its background.
    assert_eq!(dimmed_tint(&outer, Style::new()), dim(FG));
    assert_eq!(dimmed_tint(&outer, Style::new().fg(Color::Blue)), dim(BLUE));
    assert_eq!(dimmed_tint(&outer, Style::new().fg(MUTED)), (61, 63, 73));
    let reversed = Style::new().add_modifier(Modifier::REVERSED);
    assert_eq!(dimmed_tint(&outer, reversed), dim(BG));
    assert_eq!(
        dimmed_tint(&outer, reversed.bg(Color::Rgb(0xd9, 0x77, 0x57))),
        dim((0xd9, 0x77, 0x57))
    );
}

/// The image id of the icon whose first cell is `(x, y)`: a placeholder cell and the id in
/// its foreground.
fn icon_id(buf: &Buffer, x: u16, y: u16) -> Option<u32> {
    let cell = buf.cell((x, y))?;
    match cell.fg {
        Color::Rgb(r, g, b) if cell.symbol() == "\u{10EEEE}\u{0305}\u{0305}" => {
            Some(u32::from_be_bytes([0, r, g, b]))
        }
        _ => None,
    }
}

#[test]
fn an_icon_under_the_backdrop_is_the_image_of_its_darkened_colour() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    a.truecolor = true;
    a.tier = Tier::Image;
    a.outer = mocha();
    // The images' own copy of the colours lacks them all: its text colour is the fallback.
    a.images = Some(Images::new(None, None, [None; 16]));
    assert!(a.filled());
    let fallback = crate::surface::DEFAULT_FG;
    let draw = |a: &mut App| {
        let mut sink = Vec::new();
        a.send_images(&mut sink).unwrap();
        let mut t = Terminal::new(TestBackend::new(a.size.0, a.size.1)).unwrap();
        t.draw(|f| crate::draw::draw(f, a)).unwrap();
        let buf = t.backend().buffer().clone();
        let images = a.images.as_ref().unwrap();
        // Every icon of the sidebar: its cell, its tint and its cell's background.
        let mut icons = Vec::new();
        for y in 0..24 {
            for x in 0..28 {
                if let Some(id) = icon_id(&buf, x, y) {
                    let pair = images.order.iter().find(|(i, _)| *i == id);
                    let tint = pair.expect("the id of an image that was sent").1.rgb;
                    icons.push(((x, y), tint, buf[(x, y)].bg));
                }
            }
        }
        icons
    };
    let plain = draw(&mut a);
    assert!(plain.len() >= 4, "{plain:?}");
    assert!(plain.iter().any(|(_, tint, _)| *tint == fallback));
    assert!(plain.iter().any(|(_, tint, _)| *tint == (0x93, 0x99, 0xb2)));

    a.modal = Some(Modal::Confirm(Confirm::new(
        Target::Terminal(TerminalId(31), 1),
        "Close terminal 1?".into(),
    )));
    let dimmed = draw(&mut a);
    // The dialog covers the sidebar's last columns on its own rows; every other icon shows.
    let frame = Rect::new(20, 6, 60, 7);
    let outside = |(at, ..): &&((u16, u16), Rgb, Color)| !frame.contains(Position::from(*at));
    let plain_outside: Vec<_> = plain.iter().filter(outside).collect();
    assert!(plain_outside.len() >= 4 && plain_outside.len() < plain.len());
    assert_eq!(dimmed.len(), plain_outside.len());
    assert!(dimmed.iter().any(|(_, tint, _)| *tint == dim(FG)));
    for ((at, tint, bg), (at_dimmed, tint_dimmed, bg_dimmed)) in
        plain_outside.into_iter().zip(&dimmed)
    {
        assert_eq!(at, at_dimmed);
        // The darkened colour is worked out from the app's colours, which know the text
        // colour the images' copy lacks.
        let shown = if *tint == fallback { FG } else { *tint };
        assert_eq!(*tint_dimmed, dim(shown), "the icon at {at:?}");
        // The cell keeps the id of that image in its foreground; its background is darkened.
        assert_eq!(*bg_dimmed, rgb(dim(a.outer.resolve_bg(*bg))), "{at:?}");
    }
    assert!(!a.under_backdrop.get(), "the flag ends with the draw");

    // Closing the dialog brings the icons back in their own colours.
    a.modal = None;
    assert_eq!(draw(&mut a), plain);
}
