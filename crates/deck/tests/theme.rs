//! `[theme]`, end to end: the real `deck` in a PTY, read back cell by cell.

mod support;

use alacritty_terminal::vte::ansi::{Color, Rgb};
use support::{Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
const ACCENT: Color = Color::Spec(Rgb {
    r: 0xcb,
    g: 0xa6,
    b: 0xf7,
});
/// The Screen config of the spec.
const THEMED: &str = r##"{ accent = "#cba6f7", border_style = "plain", sidebar_bg = 236 }"##;

/// `deck` with the sidebar and the given `theme` table, once its first prompt is up.
fn themed(theme: &str, env: &[(&str, Option<&str>)]) -> Harness {
    // The roles these tests set (`sidebar_bg`, `border_style`, the band) belong to the
    // bordered look, which a terminal that does not tell its colours gets.
    let mut builder = Harness::builder(SIZE)
        .config_unset("sidebar")
        .silent_colors()
        .config("theme", theme);
    for (key, value) in env {
        builder = match value {
            Some(v) => builder.env(key, v),
            None => builder.env_remove(key),
        };
    }
    let h = builder.deck();
    h.wait_for_shell(TIMEOUT);
    h
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

fn rows(h: &Harness) -> Vec<String> {
    h.screen_text().lines().map(str::to_string).collect()
}

/// The first cell showing `ch`, as (row, col) in the sidebar-or-overlay text rows.
#[expect(clippy::panic, reason = "a missing glyph fails the integration test")]
fn find_char(h: &Harness, ch: char) -> (usize, usize) {
    rows(h)
        .iter()
        .enumerate()
        .find_map(|(y, r)| r.chars().position(|c| c == ch).map(|x| (y, x)))
        .unwrap_or_else(|| panic!("{ch:?} is not on the screen:\n{}", h.screen_text()))
}

fn is_palette(color: Color) -> bool {
    matches!(color, Color::Indexed(n) if n >= 16)
}

#[test]
fn the_screen_config_colours_the_sidebar_and_the_overlays() {
    let mut h = themed(THEMED, &[]);
    h.wait_for_active_row("  ❯  sh", TIMEOUT);
    // The active panel row is a bold band; the session name is in the accent.
    // The header is on row 1, under the sidebar's padding row; the space is on row 3 and its
    // panel on row 4.
    assert!(h.cell(4, 5).bold() && h.cell(4, 5).inverse());
    assert_eq!(h.cell(1, 5).ch, 'm');
    assert_eq!(h.cell(1, 5).fg, ACCENT, "the session name");
    assert_eq!(h.cell(1, 5).fg, ACCENT, "the sidebar header");
    // The sidebar's background, on empty cells of its rows: the padding rows included.
    for row in [0, 2, 8, 15, 23] {
        assert_eq!(h.cell(row, 20).bg, Color::Indexed(236), "row {row}");
    }
    // The terminal area is not painted by the theme.
    assert_ne!(h.cell(8, 60).bg, Color::Indexed(236));

    // The command palette is a dialog of the kit, in the theme's border style.
    prefixed(&mut h, "?");
    let list = h.wait_for_list("the palette", TIMEOUT, |list| {
        list.header == "Search commands" && list.selected().is_some()
    });
    wait_until("the palette's corner", TIMEOUT, || {
        h.screen_text().contains('┌')
    });
    let (row, col) = find_char(&h, '┌');
    assert_eq!((row + 1, col), (list.header_row, list.col));
    assert!(!h.screen_text().contains('╭'));
    h.capture("themed");
}

#[test]
fn without_truecolor_the_theme_and_the_programs_use_the_palette() {
    let mut h = themed(THEMED, &[("COLORTERM", None)]);
    h.wait_for_active_row("  ❯  sh", TIMEOUT);
    assert_eq!(
        h.cell(1, 5).ch,
        'm',
        "the session name, on the header's row"
    );
    assert!(is_palette(h.cell(1, 5).fg));
    assert_eq!(h.cell(2, 20).bg, Color::Indexed(236));

    h.send_keys("printf '\\033[38;2;203;166;247mQ\\033[0m\\n'\r");
    wait_until("the coloured Q", TIMEOUT, || {
        (0..24).any(|y| (29..100).any(|x| h.cell(y, x).ch == 'Q' && is_palette(h.cell(y, x).fg)))
    });
    assert!(
        !(0..24).any(|y| (0..100).any(|x| h.cell(y, x).fg == ACCENT)),
        "no truecolor reaches the outer terminal"
    );
    h.capture("no-truecolor");
}

#[test]
fn with_truecolor_programs_keep_their_rgb_colours() {
    let mut h = themed(THEMED, &[("COLORTERM", Some("truecolor"))]);
    h.send_keys("printf '\\033[38;2;203;166;247mQ\\033[0m\\n'\r");
    wait_until("the coloured Q", TIMEOUT, || {
        (0..24).any(|y| (29..100).any(|x| h.cell(y, x).ch == 'Q' && h.cell(y, x).fg == ACCENT))
    });
}

#[test]
fn a_double_border_style_reaches_the_command_palette_and_the_session_picker() {
    let mut h = themed(r#"{ border_style = "double" }"#, &[]);
    prefixed(&mut h, "?");
    h.wait_for_list("the palette", TIMEOUT, |list| {
        list.header == "Search commands" && list.selected().is_some()
    });
    // The last row of the list can be on screen before the bottom border.
    wait_until("the palette's four corners", TIMEOUT, || {
        let screen = h.screen_text();
        ['╔', '╗', '╚', '╝'].iter().all(|c| screen.contains(*c))
    });
    assert!(!h.screen_text().contains('╭'));
    h.capture("double-palette");
    h.send_keys("\x1b");
    h.wait_for_no_list(TIMEOUT);

    // The session picker is a dialog of the kit: its border and the rule of its band.
    prefixed(&mut h, "S");
    let list = h
        .wait_for_list("main selected and marked", TIMEOUT, |list| {
            list.row("main")
                .is_some_and(|row| row.selected && row.marked)
        })
        .row("main")
        .cloned()
        .unwrap();
    wait_until("the picker's bottom border", TIMEOUT, || {
        h.screen_text().contains('╝')
    });
    let screen = h.screen_text();
    assert!(screen.contains('╔') && screen.contains('╗'), "{screen}");
    assert!(screen.contains('╠') && screen.contains('╣'), "{screen}");
    assert!(screen.contains("Search sessions"), "{screen}");
    assert!(list.selected && list.marked, "{list:?}");
    assert!(!screen.contains('╭'));
    h.capture("double-picker");
}

#[test]
fn a_removed_icon_key_loads_with_a_warning_and_the_default_icons() {
    let h = themed(r#"{ icons = "nerd" }"#, &[]);
    h.wait_for_active_row("  ❯  sh", TIMEOUT);
    h.wait_for_toast("theme.icons was removed: deck ships its own icons", TIMEOUT);
    // The space's row, the first of the list.
    assert!(rows(&h)[3].starts_with("  dk"), "{}", rows(&h)[3]);
    h.capture("removed-icons");
}
