//! The looks, the shades and the shared pieces of `surface.rs`.

use deck_core::config::Config;
use deck_core::protocol::{self, ServerMsg};
use deck_core::theme::Theme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

use crate::app::App;
use crate::colors::{Answers, Rgb};
use crate::surface::{BAR, Outer, Shade, Surface, contrast, mix};

/// The terminal the spec's values were measured on: Catppuccin Mocha.
const BG: Rgb = (0x1e, 0x1e, 0x2e);
const FG: Rgb = (0xcd, 0xd6, 0xf4);
const BLUE: Rgb = (0x89, 0xb4, 0xfa);

fn config(theme: &str) -> Config {
    Config::parse(&format!("[theme]\n{theme}")).unwrap().config
}

fn theme(text: &str) -> Theme {
    config(text).theme
}

fn colors(fg: Rgb, bg: Rgb) -> Outer {
    let mut palette = [None; 16];
    palette[4] = Some(BLUE);
    Outer::new(Some(fg), Some(bg), palette)
}

fn rgb(c: Rgb) -> Color {
    Color::Rgb(c.0, c.1, c.2)
}

/// The three shades a terminal with these colours gets from the default theme.
fn shades(fg: Rgb, bg: Rgb) -> [Color; 3] {
    let (theme, outer) = (Theme::default(), colors(fg, bg));
    let s = Surface::new(&theme, &outer, true);
    [Shade::Panel, Shade::Element, Shade::Selected].map(|shade| s.shade(shade))
}

#[test]
fn the_shades_are_small_steps_from_the_background_to_the_text_colour() {
    // The dark example: #252536, #2d2e3f and #363749.
    assert_eq!(
        shades(FG, BG),
        [(0x25, 0x25, 0x36), (0x2d, 0x2e, 0x3f), (0x36, 0x37, 0x49)].map(rgb)
    );
    // A black background: 4%, 8.5% and 13.5% of white.
    assert_eq!(
        shades((255, 255, 255), (0, 0, 0)),
        [(10, 10, 10), (22, 22, 22), (34, 34, 34)].map(rgb)
    );
    // A light terminal: the steps go down, toward its black text.
    assert_eq!(
        shades((0, 0, 0), (255, 255, 255)),
        [(245, 245, 245), (233, 233, 233), (221, 221, 221)].map(rgb)
    );
    // Equal colours have nowhere to go, and a half rounds toward the text colour.
    assert_eq!(mix((7, 7, 7), (7, 7, 7), 135), (7, 7, 7));
    assert_eq!(mix((0, 100, 0), (100, 0, 0), 85), (9, 91, 0));
    assert_eq!(mix(BG, FG, 0), BG);
    assert_eq!(mix(BG, FG, 1000), FG);
}

#[test]
fn the_theme_shades_replace_the_mixed_ones() {
    let theme = theme("panel = \"#101010\"\nselected = 236");
    let outer = colors(FG, BG);
    let s = Surface::new(&theme, &outer, true);
    assert_eq!(s.shade(Shade::Panel), Color::Rgb(0x10, 0x10, 0x10));
    // The one left unset is still mixed.
    assert_eq!(s.shade(Shade::Element), Color::Rgb(0x2d, 0x2e, 0x3f));
    assert_eq!(s.shade(Shade::Selected), Color::Indexed(236));
    let theme = Theme {
        element: Some(protocol::Color::Default),
        ..Theme::default()
    };
    let s = Surface::new(&theme, &outer, true);
    assert_eq!(s.shade(Shade::Element), Color::Reset);
}

#[test]
fn muted_text_is_the_text_colour_a_third_of_the_way_to_the_background() {
    // The dark example: #9399b2, a grey with the terminal's blue; a light terminal with
    // black text: #555555.
    let muted = |fg: (u8, u8, u8), bg: (u8, u8, u8)| {
        let (theme, outer) = (Theme::default(), colors(fg, bg));
        Surface::new(&theme, &outer, true).muted()
    };
    assert_eq!(muted(FG, BG), Color::Rgb(0x93, 0x99, 0xb2));
    assert_eq!(muted((0, 0, 0), (255, 255, 255)), Color::Rgb(85, 85, 85));
}

#[test]
fn muted_is_the_grey_in_the_filled_look_unless_the_theme_sets_it() {
    let outer = colors(FG, BG);
    let unset = Theme::default();
    assert_eq!(
        Surface::new(&unset, &outer, true).muted(),
        Color::Rgb(0x93, 0x99, 0xb2)
    );
    // Bordered, for each reason: bright black, the role's default.
    assert_eq!(Surface::new(&unset, &outer, false).muted(), Color::DarkGray);
    let unknown = Outer::default();
    assert_eq!(
        Surface::new(&unset, &unknown, true).muted(),
        Color::DarkGray
    );
    let bordered = theme("look = \"bordered\"");
    assert_eq!(
        Surface::new(&bordered, &outer, true).muted(),
        Color::DarkGray
    );
    // Set, it applies in both looks.
    let set = theme("muted = \"#808080\"");
    for truecolor in [true, false] {
        assert_eq!(
            Surface::new(&set, &outer, truecolor).muted(),
            Color::Rgb(0x80, 0x80, 0x80)
        );
    }
    // Written as its default, as in a config copied from the old default one, it is unset:
    // the grey in the filled look, bright black in the bordered look.
    for default in ["muted = \"bright-black\"", "muted = 8"] {
        let same = theme(default);
        assert_eq!(
            Surface::new(&same, &outer, true).muted(),
            Color::Rgb(0x93, 0x99, 0xb2),
            "{default}"
        );
        assert_eq!(Surface::new(&same, &outer, false).muted(), Color::DarkGray);
    }
    // Bright black is forced in the filled look by writing it as a colour.
    let forced = theme("muted = \"#7f7f7f\"");
    assert_eq!(
        Surface::new(&forced, &outer, true).muted(),
        Color::Rgb(0x7f, 0x7f, 0x7f)
    );
}

#[test]
fn text_on_the_accent_is_the_terminal_colour_that_contrasts_more() {
    assert!((contrast((0, 0, 0), (255, 255, 255)) - 21.0).abs() < 1e-9);
    assert!((contrast(BG, BG) - 1.0).abs() < 1e-9);
    assert!((contrast(BG, FG) - contrast(FG, BG)).abs() < 1e-9);
    let pair = |theme: &Theme, outer: &Outer| Surface::new(theme, outer, true).accent_fill();
    // A dark theme: the accent is palette entry 4, which the terminal told is a light blue.
    // The fill is that blue as RGB, and the text the dark background.
    let dark = colors(FG, BG);
    let default = Theme::default();
    assert_eq!(pair(&default, &dark), (rgb(BLUE), rgb(BG)));
    // A terminal that did not tell its palette: the fill is xterm's blue, #0000ee, written
    // as RGB, never the index (the terminal's own blue could be a light one), and the text
    // is the lighter of its two colours.
    let untold = Outer::new(Some(FG), Some(BG), [None; 16]);
    assert_eq!(pair(&default, &untold), (rgb((0, 0, 0xee)), rgb(FG)));
    assert!(contrast(FG, (0, 0, 0xee)) >= 4.5);
    let light_untold = Outer::new(Some((0, 0, 0)), Some((255, 255, 255)), [None; 16]);
    assert_eq!(
        pair(&default, &light_untold),
        (rgb((0, 0, 0xee)), rgb((255, 255, 255)))
    );
    // A hex accent is the fill as it is: a dark one takes the light text colour.
    let dim = theme("accent = \"#313244\"");
    assert_eq!(pair(&dim, &dark), (rgb((0x31, 0x32, 0x44)), rgb(FG)));
    // A light theme (Catppuccin Latte) with a mid blue: its light background.
    let (latte_fg, latte_bg) = ((0x4c, 0x4f, 0x69), (0xef, 0xf1, 0xf5));
    let light = colors(latte_fg, latte_bg);
    let blue = theme("accent = \"#1e66f5\"");
    assert_eq!(
        pair(&blue, &light),
        (rgb((0x1e, 0x66, 0xf5)), rgb(latte_bg))
    );
    // And with a pale accent: its dark text colour.
    let pale = theme("accent = \"#f9e2af\"");
    assert_eq!(pair(&pale, &light).1, rgb(latte_fg));
    // An accent of `default` is the text colour, so the background reads on it.
    let plain = theme("accent = \"default\"");
    assert_eq!(pair(&plain, &dark), (rgb(FG), rgb(BG)));
    // A 256-colour accent is its cube value.
    let cube = theme("accent = 196");
    assert_eq!(pair(&cube, &dark).0, rgb((255, 0, 0)));
    // As a foreground the accent stays the terminal's own colour, by its index.
    assert_eq!(Surface::new(&default, &untold, true).accent(), Color::Blue);
}

#[test]
fn a_protocol_colour_resolves_to_rgb() {
    let outer = colors(FG, BG);
    let theme = Theme::default();
    let s = Surface::new(&theme, &outer, true);
    // `default`: the terminal's text colour, or its background.
    assert_eq!(s.rgb(protocol::Color::Default), FG);
    assert_eq!(s.rgb_bg(protocol::Color::Default), BG);
    // 0 to 15: the terminal's own answer, else xterm's value.
    assert_eq!(s.rgb(protocol::Color::Indexed(4)), BLUE);
    assert_eq!(s.rgb(protocol::Color::Indexed(1)), (0xcd, 0, 0));
    assert_eq!(s.rgb_bg(protocol::Color::Indexed(4)), BLUE);
    // 16 to 255: xterm's cube and grey ramp.
    assert_eq!(s.rgb(protocol::Color::Indexed(110)), (135, 175, 215));
    assert_eq!(s.rgb(protocol::Color::Indexed(244)), (128, 128, 128));
    assert_eq!(s.rgb(protocol::Color::Rgb(5, 6, 7)), (5, 6, 7));
    // Without answers: the fallbacks.
    let unknown = Outer::default();
    let s = Surface::new(&theme, &unknown, true);
    assert_eq!(s.rgb(protocol::Color::Default), (0xc0, 0xc0, 0xc0));
    assert_eq!(s.rgb_bg(protocol::Color::Default), (0, 0, 0));
    assert_eq!(s.rgb(protocol::Color::Indexed(4)), (0, 0, 0xee));
}

#[test]
fn late_colours_replace_the_fallbacks_and_tell_whether_anything_changed() {
    let mut outer = Outer::default();
    let mut palette = [None; 16];
    palette[4] = Some(BLUE);
    assert!(outer.learn(Some(FG), None, &palette));
    assert_eq!((outer.text(), outer.back()), (FG, (0, 0, 0)));
    assert_eq!(outer.resolve(Color::Blue), BLUE);
    assert!(!outer.learn(Some(FG), None, &palette));
    assert!(!outer.learn(None, None, &[None; 16]));
    assert!(outer.learn(None, Some(BG), &[None; 16]));
    assert_eq!(outer, colors(FG, BG));
}

fn late(fg: Option<Rgb>, bg: Option<Rgb>) -> Answers {
    Answers {
        fg,
        bg,
        ..Answers::default()
    }
}

#[test]
fn the_look_is_filled_only_with_truecolor_both_colours_and_the_auto_look() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    assert!(a.truecolor);
    assert!(!a.filled(), "the terminal's colours are not known");
    a.outer = Outer::new(Some(FG), None, [None; 16]);
    assert!(!a.filled(), "the background is not known");
    a.outer = Outer::new(None, Some(BG), [None; 16]);
    assert!(!a.filled(), "the text colour is not known");
    a.outer = Outer::new(Some(FG), Some(BG), [None; 16]);
    assert!(a.filled(), "the palette is not needed");
    a.truecolor = false;
    assert!(!a.filled(), "no truecolor");
    a.truecolor = true;
    assert!(a.filled());
    assert!(a.surface().filled);
}

#[test]
fn a_reloaded_look_switches_with_a_redraw_and_no_resize() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    a.outer = colors(FG, BG);
    // What the `Hello` told the daemon.
    a.told = a.told_colors();
    let viewport = a.viewport();
    assert!(a.filled());
    a.dirty = false;
    // The look changes no size; programs are told the terminal's own background now.
    let outs = a.on_server(ServerMsg::Config(Box::new(config("look = \"bordered\""))));
    assert_eq!(outs, [told(FG, BG)]);
    assert!(!a.filled());
    assert!(a.dirty);
    assert_eq!(a.viewport(), viewport);
    a.dirty = false;
    // Back to the filled look: the `panel` shade again.
    let outs = a.on_server(ServerMsg::Config(Box::new(config("look = \"auto\""))));
    assert_eq!(outs, [told(FG, PANEL)]);
    assert!(a.filled());
    assert!(a.dirty);
    assert_eq!(a.viewport(), viewport);
    // A reload that changes neither the look nor the shades tells nothing.
    let outs = a.on_server(ServerMsg::Config(Box::new(config(
        "look = \"auto\"\nborder = \"red\"",
    ))));
    assert!(outs.is_empty(), "{outs:?}");
    // One that sets `[theme] panel` tells that colour.
    let outs = a.on_server(ServerMsg::Config(Box::new(config("panel = \"#102030\""))));
    assert_eq!(outs, [told(FG, (0x10, 0x20, 0x30))]);
}

/// The `panel` shade on Catppuccin Mocha.
const PANEL: Rgb = (0x25, 0x25, 0x36);

/// `ClientMsg::Colors` with these colours.
fn told(fg: Rgb, bg: Rgb) -> crate::app::Out {
    crate::app::Out::Send(protocol::ClientMsg::Colors(Some(protocol::OuterColors {
        fg,
        bg,
    })))
}

#[test]
fn programs_are_told_the_shade_in_the_filled_look_and_the_background_in_the_bordered_one() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    assert_eq!(a.told_colors(), None, "nothing known");
    a.outer = Outer::new(Some(FG), None, [None; 16]);
    assert_eq!(a.told_colors(), None, "the background unknown");
    a.outer = colors(FG, BG);
    let shade = protocol::OuterColors { fg: FG, bg: PANEL };
    assert_eq!(a.told_colors(), Some(shade));
    // Without truecolor the look is bordered: the terminal's own colours.
    a.truecolor = false;
    assert_eq!(
        a.told_colors(),
        Some(protocol::OuterColors { fg: FG, bg: BG })
    );
}

#[test]
fn late_colours_tell_the_daemon_once() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    // The probe found nothing: the `Hello` told nothing.
    a.told = a.told_colors();
    assert_eq!(a.told, None);
    // One colour alone: the look stays bordered and nothing is known to tell.
    assert!(a.on_late_colors(&late(Some(FG), None)).is_empty());
    // Both: the filled look, and the shade.
    assert_eq!(a.on_late_colors(&late(None, Some(BG))), [told(FG, PANEL)]);
    // A palette entry changes nothing programs are told.
    let mut answers = late(None, None);
    answers.palette[4] = Some(BLUE);
    assert!(a.on_late_colors(&answers).is_empty());
    // With `look = "bordered"`, the terminal's own colours.
    let mut b = App::new(&config("look = \"bordered\""), (100, 24), &[]);
    assert_eq!(b.on_late_colors(&late(Some(FG), Some(BG))), [told(FG, BG)]);
}

#[test]
fn the_look_becomes_filled_when_the_colours_arrive_late() {
    let mut a = App::new(&Config::default(), (100, 24), &[]);
    let viewport = a.viewport();
    a.dirty = false;
    // One colour alone changes nothing that is drawn.
    a.on_late_colors(&late(Some(FG), None));
    assert!(!a.filled());
    assert!(!a.dirty);
    a.on_late_colors(&late(None, Some(BG)));
    assert!(a.filled());
    assert!(a.dirty, "the switch redraws");
    assert_eq!(a.viewport(), viewport, "and resizes nothing");
    // A late palette entry redraws too, since the accent comes from it; a repeat does not.
    let mut answers = late(None, None);
    answers.palette[4] = Some(BLUE);
    a.dirty = false;
    a.on_late_colors(&answers);
    assert!(a.dirty);
    assert_eq!(a.surface().rgb(a.theme.accent), BLUE);
    a.dirty = false;
    a.on_late_colors(&answers);
    assert!(!a.dirty);
    // With `look = "bordered"` the colours are kept and the look stays.
    let mut b = App::new(&config("look = \"bordered\""), (100, 24), &[]);
    b.dirty = false;
    b.on_late_colors(&late(Some(FG), Some(BG)));
    assert!(!b.filled());
    assert!(!b.dirty);
    assert_eq!(b.outer, Outer::new(Some(FG), Some(BG), [None; 16]));
}

/// A buffer of two rows of six cells, with red text on the first.
fn rows() -> Buffer {
    let mut buf = Buffer::empty(Rect::new(0, 0, 6, 2));
    buf.set_string(0, 0, "  abc ", Style::new().fg(Color::Red));
    buf
}

fn text(buf: &Buffer, y: u16) -> String {
    (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
}

#[test]
fn a_selected_row_is_a_lighter_row_with_the_accent_bar_or_the_band() {
    let outer = colors(FG, BG);
    let default = Theme::default();
    let selected = Color::Rgb(0x36, 0x37, 0x49);
    // Filled: the background, the bar in the first cell, the text as it was.
    let mut buf = rows();
    Surface::new(&default, &outer, true).selected_row(&mut buf, Rect::new(0, 0, 6, 1));
    assert_eq!(text(&buf, 0), format!("{BAR} abc "));
    assert_eq!(buf[(0, 0)].fg, Color::Blue);
    for x in 0..6 {
        assert_eq!(buf[(x, 0)].bg, selected, "column {x}");
        assert_eq!(buf[(x, 0)].modifier, Modifier::empty());
        assert_eq!(buf[(x, 1)].bg, Color::Reset, "the next row is untouched");
    }
    assert!((1..6).all(|x| buf[(x, 0)].fg == Color::Red));
    assert_eq!(text(&buf, 1), "      ");
    // A row with an activity line: the bar on both rows. An empty rect draws nothing.
    let mut buf = rows();
    let s = Surface::new(&default, &outer, true);
    s.selected_row(&mut buf, Rect::new(0, 0, 6, 2));
    assert_eq!(buf[(0, 1)].symbol(), BAR);
    assert_eq!(buf[(5, 1)].bg, selected);
    let mut buf = rows();
    s.selected_row(&mut buf, Rect::new(2, 0, 0, 1));
    assert_eq!(buf, rows());
    // `[theme] selected` replaces the mixed shade.
    let themed = theme("selected = \"#404040\"");
    let mut buf = rows();
    Surface::new(&themed, &outer, true).selected_row(&mut buf, Rect::new(0, 0, 6, 1));
    assert_eq!(buf[(3, 0)].bg, Color::Rgb(0x40, 0x40, 0x40));

    // Bordered: the band of `draw::selection`, reversed while both colours are default.
    let mut buf = rows();
    Surface::new(&default, &outer, false).selected_row(&mut buf, Rect::new(0, 0, 6, 1));
    assert_eq!(text(&buf, 0), "  abc ", "no bar");
    for x in 0..6 {
        assert_eq!(buf[(x, 0)].modifier, Modifier::REVERSED, "column {x}");
        assert_eq!((buf[(x, 0)].fg, buf[(x, 0)].bg), (Color::Red, Color::Reset));
        assert_eq!(buf[(x, 1)].modifier, Modifier::empty());
    }
    // With selection colours, those.
    let band = theme("selection_fg = \"black\"\nselection_bg = \"yellow\"");
    let mut buf = rows();
    Surface::new(&band, &Outer::default(), true).selected_row(&mut buf, Rect::new(0, 0, 6, 1));
    assert_eq!(text(&buf, 0), "  abc ");
    for x in 0..6 {
        assert_eq!(
            (buf[(x, 0)].fg, buf[(x, 0)].bg),
            (Color::Black, Color::Yellow)
        );
        assert_eq!(buf[(x, 0)].modifier, Modifier::empty());
    }
}

#[test]
fn a_hovered_row_gets_the_element_shade_or_the_hover_role() {
    let outer = colors(FG, BG);
    let default = Theme::default();
    let mut buf = rows();
    Surface::new(&default, &outer, true).hover_row(&mut buf, Rect::new(1, 0, 4, 1));
    assert_eq!(text(&buf, 0), "  abc ");
    for x in 1..5 {
        assert_eq!(buf[(x, 0)].bg, Color::Rgb(0x2d, 0x2e, 0x3f), "column {x}");
        assert_eq!(buf[(x, 0)].fg, Color::Red);
    }
    assert_eq!(
        (buf[(0, 0)].bg, buf[(5, 0)].bg),
        (Color::Reset, Color::Reset)
    );
    assert_eq!(buf[(2, 1)].bg, Color::Reset);
    // Bordered: the `hover` role, bright black by default.
    let mut buf = rows();
    Surface::new(&default, &outer, false).hover_row(&mut buf, Rect::new(1, 0, 4, 1));
    assert!((1..5).all(|x| buf[(x, 0)].bg == Color::DarkGray));
    assert_eq!(buf[(0, 0)].bg, Color::Reset);
    let themed = theme("hover = \"#102030\"\nlook = \"bordered\"");
    let mut buf = rows();
    Surface::new(&themed, &outer, true).hover_row(&mut buf, Rect::new(1, 0, 4, 1));
    assert!((1..5).all(|x| buf[(x, 0)].bg == Color::Rgb(0x10, 0x20, 0x30)));
    assert_eq!(text(&buf, 0), "  abc ");
}

#[test]
fn a_fill_blanks_its_rect_in_the_shade_or_in_the_role_of_the_bordered_look() {
    let outer = colors(FG, BG);
    let theme = theme("sidebar_bg = 236");
    let panel = Color::Rgb(0x25, 0x25, 0x36);
    let mut buf = rows();
    buf[(3, 0)].modifier = Modifier::BOLD;
    Surface::new(&theme, &outer, true).fill(
        &mut buf,
        Rect::new(2, 0, 3, 2),
        Shade::Panel,
        theme.sidebar_bg,
    );
    assert_eq!(text(&buf, 0), "      ", "the text under it is gone");
    for (x, y) in [(2, 0), (3, 0), (4, 0), (2, 1), (4, 1)] {
        let cell = &buf[(x, y)];
        assert_eq!(cell.bg, panel, "{x},{y}");
        assert_eq!((cell.fg, cell.modifier), (Color::Reset, Modifier::empty()));
    }
    assert_eq!(
        (buf[(1, 0)].bg, buf[(5, 1)].bg),
        (Color::Reset, Color::Reset)
    );
    assert_eq!(
        buf[(1, 0)].fg,
        Color::Red,
        "outside the rect nothing changes"
    );
    // Bordered: the same cells, in the surface's own role.
    let mut buf = rows();
    Surface::new(&theme, &outer, false).fill(
        &mut buf,
        Rect::new(2, 0, 3, 2),
        Shade::Panel,
        theme.sidebar_bg,
    );
    assert_eq!(text(&buf, 0), "      ");
    assert!((2..5).all(|x| buf[(x, 0)].bg == Color::Indexed(236)));
    assert!((2..5).all(|x| buf[(x, 1)].bg == Color::Indexed(236)));
    assert_eq!(buf[(1, 0)].bg, Color::Reset);
    // A rect past the buffer is cut to it.
    let mut buf = rows();
    Surface::new(&theme, &outer, true).fill(
        &mut buf,
        Rect::new(4, 1, 9, 9),
        Shade::Element,
        theme.overlay_bg,
    );
    assert_eq!(buf[(5, 1)].bg, Color::Rgb(0x2d, 0x2e, 0x3f));
    assert_eq!(buf[(3, 1)].bg, Color::Reset);
}

#[test]
fn hints_and_actions_have_one_format_in_both_looks() {
    let outer = colors(FG, BG);
    let theme = Theme::default();
    for (truecolor, muted) in [
        (true, Color::Rgb(0x93, 0x99, 0xb2)),
        (false, Color::DarkGray),
    ] {
        let s = Surface::new(&theme, &outer, truecolor);
        // The floating bar: the key bold in the text colour, a space, the label muted.
        let [key, gap, label] = s.hint("ctrl+r", "rename");
        assert_eq!(
            (
                key.content.as_ref(),
                gap.content.as_ref(),
                label.content.as_ref()
            ),
            ("ctrl+r", " ", "rename")
        );
        assert_eq!(key.style, Style::new().add_modifier(Modifier::BOLD));
        assert_eq!(gap.style, Style::new());
        assert_eq!(label.style, Style::new().fg(muted));
        // The action band: the label in the text colour, a space, the key muted.
        let [label, gap, key] = s.action("create space", "enter");
        assert_eq!(
            (
                label.content.as_ref(),
                gap.content.as_ref(),
                key.content.as_ref()
            ),
            ("create space", " ", "enter")
        );
        assert_eq!(label.style, Style::new());
        assert_eq!(gap.style, Style::new());
        assert_eq!(key.style, Style::new().fg(muted));
        // As cells, on a row that has a background.
        let mut buf = Buffer::empty(Rect::new(0, 0, 8, 1));
        buf.set_style(buf.area, Style::new().bg(Color::Indexed(17)));
        buf.set_line(0, 0, &s.hint("→", "open").into_iter().collect(), 8);
        assert_eq!(text(&buf, 0), "→ open  ");
        assert!(buf[(0, 0)].modifier.contains(Modifier::BOLD));
        assert_eq!(buf[(0, 0)].fg, Color::Reset);
        assert!((2..6).all(|x| buf[(x, 0)].fg == muted));
        assert!((2..6).all(|x| buf[(x, 0)].modifier.is_empty()));
        assert!((0..8).all(|x| buf[(x, 0)].bg == Color::Indexed(17)));
    }
}
