//! Toasts: where they sit, what they draw in both looks, their stack and their queue, their
//! times and the mouse.

use std::time::{Duration, Instant};

use deck_core::config::Config;
use deck_core::model::{PanelId, TerminalId};
use deck_core::protocol::{ClientMsg, Modes, NoticeLevel, ServerMsg};
use ratatui::crossterm::event as ct;
use ratatui::layout::{Position, Rect};
use ratatui::style::Color;

use crate::app::{App, ERROR_FLASH_FOR, FLASH_FOR, Out, TIP_DELAY};
use crate::draw::{color, width};
use crate::grid_tests::{ELEMENT, app_with, ch, filled, mouse, prefix, render, run, text};
use crate::mirror::tests::{frame, line, mockup, no_sidebar};
use crate::modal::Modal;
use crate::surface::BAR;
use crate::toast::KEPT;

const LEFT: ct::MouseButton = ct::MouseButton::Left;
/// The text colour: the terminal's default foreground.
const TEXT: Color = Color::Reset;
/// The config error of `mock.py`'s scroll screen.
const CONFIG_ERROR: &str = "config.toml:12:3: unknown colour \"blu\" (kept the previous config)";

/// A 100×24 window with one terminal and no sidebar, in the bordered look.
fn plain() -> App {
    app_with(1, 1)
}

fn flash(a: &mut App, text: &str, error: bool) {
    a.set_flash(text.into(), Instant::now(), error);
}

fn notice(a: &mut App, level: NoticeLevel, text: &str) {
    a.on_server(ServerMsg::Notice {
        level,
        text: text.into(),
    });
}

/// The rects of the toasts on screen, top first.
fn rects(a: &App) -> Vec<Rect> {
    a.placed_toasts().iter().map(|p| p.rect).collect()
}

/// The texts of the toasts that show, oldest first.
fn showing(a: &App) -> Vec<&str> {
    a.toasts.shown().map(|t| t.text.as_str()).collect()
}

#[test]
fn a_short_message_is_a_block_at_the_top_right_with_a_bar_on_each_side() {
    let mut a = filled(plain());
    assert!(a.placed_toasts().is_empty());
    flash(&mut a, "copied 3 lines", false);
    // 14 columns of text and three on each side; two columns from the right edge; row 1.
    assert_eq!(rects(&a), [Rect::new(78, 1, 20, 3)]);
    let (_, buf, rows) = render(&a);
    assert_eq!(
        text(&buf, 78, 1, 20),
        format!("{BAR}{}{BAR}", " ".repeat(18))
    );
    assert_eq!(
        text(&buf, 78, 2, 20),
        format!("{BAR}  copied 3 lines  {BAR}")
    );
    assert_eq!(
        text(&buf, 78, 3, 20),
        format!("{BAR}{}{BAR}", " ".repeat(18))
    );
    // The whole block has the element shade, the bars the level's colour, the text the
    // terminal's own.
    for y in 1..4 {
        for x in 78..98 {
            assert_eq!(buf[(x, y)].bg, ELEMENT, "{x},{y}");
        }
        for x in [78, 97] {
            assert_eq!(buf[(x, y)].fg, color(a.theme.accent), "{x},{y}");
        }
    }
    assert_eq!(buf[(81, 2)].fg, TEXT);
    for at in [(77, 2), (98, 2), (80, 0), (80, 4)] {
        assert_ne!(buf[at].bg, ELEMENT, "{at:?}");
    }
    // Nothing of it is on the last row: the bar shows no message.
    assert!(!rows[23].contains("copied"), "{}", rows[23]);
}

#[test]
fn a_long_message_wraps_at_spaces_to_sixty_columns() {
    let mut a = filled(plain());
    notice(&mut a, NoticeLevel::Error, CONFIG_ERROR);
    let placed = a.placed_toasts();
    assert_eq!(
        placed[0].lines,
        [
            "config.toml:12:3: unknown colour \"blu\" (kept the",
            "previous config)"
        ]
    );
    // As wide as its longest row and the padding: 48 + 6.
    assert_eq!(placed[0].rect, Rect::new(44, 1, 54, 4));
    let (_, buf, _) = render(&a);
    assert_eq!(
        text(&buf, 44, 2, 54),
        format!("{BAR}  config.toml:12:3: unknown colour \"blu\" (kept the  {BAR}")
    );
    assert_eq!(
        text(&buf, 44, 3, 54),
        format!("{BAR}  previous config){}{BAR}", " ".repeat(34))
    );
    for (x, y) in [(44, 1), (97, 1), (44, 4), (97, 4)] {
        assert_eq!(buf[(x, y)].symbol(), BAR);
        assert_eq!(buf[(x, y)].fg, color(a.theme.error));
        assert_eq!(buf[(x, y)].bg, ELEMENT);
    }
    // A text with 54 columns in a row is 60 wide, the most.
    let mut a = plain();
    flash(&mut a, &"word ".repeat(11), false);
    assert_eq!(rects(&a), [Rect::new(38, 1, 60, 3)]);
}

#[test]
fn an_over_long_message_is_cut_to_four_rows_with_an_ellipsis() {
    let mut a = plain();
    flash(&mut a, &"word ".repeat(100), true);
    let placed = a.placed_toasts();
    assert_eq!(placed[0].rect, Rect::new(38, 1, 60, 6));
    let full = ["word"; 11].join(" ");
    assert_eq!(
        placed[0].lines[..3],
        [full.clone(), full.clone(), full.clone()]
    );
    assert_eq!(placed[0].lines[3], format!("{}…", &full[..53]));
    assert_eq!(width(&placed[0].lines[3]), 54);
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(94, 5)].symbol(), "…");
    assert_eq!(buf[(97, 6)].symbol(), BAR);
    // A word wider than a row is broken, not cut.
    let mut a = plain();
    flash(&mut a, &"x".repeat(120), false);
    let lines = &a.placed_toasts()[0].lines;
    assert_eq!(
        lines.iter().map(|l| width(l)).collect::<Vec<_>>(),
        [54, 54, 12]
    );
}

#[test]
fn wide_characters_wrap_by_their_columns() {
    let mut a = plain();
    flash(&mut a, &"日本".repeat(30), false);
    let placed = a.placed_toasts();
    // 60 characters of two columns: 27 fit a row of 54.
    assert_eq!(
        placed[0]
            .lines
            .iter()
            .map(|l| (l.chars().count(), width(l)))
            .collect::<Vec<_>>(),
        [(27, 54), (27, 54), (6, 12)]
    );
    assert_eq!(placed[0].rect, Rect::new(38, 1, 60, 5));
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(41, 2)].symbol(), "日");
    assert_eq!(buf[(43, 2)].symbol(), "本");
    assert_eq!((buf[(38, 2)].symbol(), buf[(97, 2)].symbol()), (BAR, BAR));
    // A row that a wide character would overflow by one column ends a column short.
    let mut a = plain();
    flash(&mut a, &format!("a{}", "日".repeat(30)), false);
    let placed = a.placed_toasts();
    assert_eq!(width(&placed[0].lines[0]), 53);
    assert_eq!(placed[0].rect, Rect::new(39, 1, 59, 4));
}

#[test]
fn a_wide_character_cut_by_a_toast_does_not_spill_over_it() {
    let mut a = plain();
    let mut f = frame(
        true,
        (100, 24),
        // From the screen's column 75: window columns 77 and 78, after the two gap columns.
        vec![(2, line(&format!("{}日本", " ".repeat(75))))],
    );
    f.terminal = TerminalId(31);
    a.on_server(ServerMsg::Frame(f));
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(77, 2)].symbol(), "日");
    flash(&mut a, "copied 3 lines", false);
    let (_, buf, _) = render(&a);
    assert_eq!(buf[(77, 2)].symbol(), " ");
    assert_eq!(buf[(78, 2)].symbol(), BAR);
}

#[test]
fn each_level_has_its_colour_and_its_time() {
    let t0 = Instant::now();
    // The client's own messages: info, or error.
    for (error, role, span) in [
        (false, "accent", FLASH_FOR),
        (true, "error", ERROR_FLASH_FOR),
    ] {
        let mut a = plain();
        a.set_flash("a message".into(), t0, error);
        let want = if error { a.theme.error } else { a.theme.accent };
        let (_, buf, _) = render(&a);
        let rect = rects(&a)[0];
        assert_eq!(buf[(rect.x, 2)].fg, color(want), "{role}");
        assert_eq!(a.flash().unwrap().until, Some(t0 + span), "{role}");
        assert_eq!(a.wake_deadline(), Some(t0 + span));
        a.tick(t0 + span - Duration::from_millis(1));
        assert_eq!(rects(&a).len(), 1);
        a.tick(t0 + span);
        assert!(a.placed_toasts().is_empty() && a.flash().is_none());
    }
    // The daemon's notices: 2, 4 and 6 seconds.
    for (level, secs) in [
        (NoticeLevel::Info, 2),
        (NoticeLevel::Warning, 4),
        (NoticeLevel::Error, 6),
    ] {
        let mut a = plain();
        a.push_notice(level, "a notice".into(), t0);
        let want = match level {
            NoticeLevel::Info => a.theme.accent,
            NoticeLevel::Warning => a.theme.warning,
            NoticeLevel::Error => a.theme.error,
        };
        let (_, buf, _) = render(&a);
        let rect = rects(&a)[0];
        assert_eq!(
            (buf[(rect.x, 2)].fg, buf[(rect.right() - 1, 2)].fg),
            (color(want), color(want)),
            "{level:?}"
        );
        let until = t0 + Duration::from_secs(secs);
        assert_eq!(a.wake_deadline(), Some(until), "{level:?}");
        a.tick(until - Duration::from_millis(1));
        assert_eq!(a.toasts.len(), 1);
        assert!(a.take_dirty());
        a.tick(until);
        assert_eq!(a.toasts.len(), 0);
        assert!(a.take_dirty(), "the toast leaving redraws");
    }
}

#[test]
fn three_stack_in_the_order_they_came_and_a_fourth_waits_its_turn() {
    let t0 = Instant::now();
    let secs = Duration::from_secs;
    let mut a = plain();
    a.push_notice(NoticeLevel::Error, "one".into(), t0);
    a.push_notice(NoticeLevel::Info, "two".into(), t0);
    a.push_notice(NoticeLevel::Warning, "three".into(), t0);
    a.push_notice(NoticeLevel::Info, "four".into(), t0);
    // Three show, one under the other with no row between; the fourth is not on screen and
    // its time has not started.
    assert_eq!(showing(&a), ["one", "two", "three"]);
    assert_eq!(a.toasts.len(), 4);
    assert_eq!(
        rects(&a),
        [
            Rect::new(89, 1, 9, 3),
            Rect::new(89, 4, 9, 3),
            Rect::new(87, 7, 11, 3)
        ]
    );
    let (_, _, rows) = render(&a);
    assert!(rows[2].contains("one") && rows[5].contains("two") && rows[8].contains("three"));
    assert!(rows.iter().all(|r| !r.contains("four")));
    assert_eq!(a.wake_deadline(), Some(t0 + secs(2)));
    // `two` goes after its 2 seconds: `three` moves up and `four` shows, for 2 seconds
    // from now.
    a.tick(t0 + secs(2));
    assert_eq!(showing(&a), ["one", "three", "four"]);
    assert_eq!(
        rects(&a),
        [
            Rect::new(89, 1, 9, 3),
            Rect::new(87, 4, 11, 3),
            Rect::new(88, 7, 10, 3)
        ]
    );
    let until: Vec<_> = a.toasts.shown().map(|t| t.until.unwrap()).collect();
    assert_eq!(until, [t0 + secs(6), t0 + secs(4), t0 + secs(4)]);
    a.tick(t0 + secs(4));
    assert_eq!(showing(&a), ["one"]);
    a.tick(t0 + secs(6));
    assert!(showing(&a).is_empty() && a.wake_deadline().is_none());
}

#[test]
fn a_flash_replaces_the_flash_in_its_place_and_never_waits_behind_notices() {
    let t0 = Instant::now();
    let secs = Duration::from_secs;
    let later = t0 + secs(1);
    let mut a = plain();
    a.set_flash("no binding for z".into(), t0, false);
    a.push_notice(NoticeLevel::Warning, "a notice".into(), t0);
    a.set_flash("no such thing".into(), later, true);
    // The new flash is where the old one was, and its time starts again.
    assert_eq!(showing(&a), ["no such thing", "a notice"]);
    let flash = a.flash().unwrap();
    assert!(flash.is_error() && a.flash_error());
    assert_eq!(flash.until, Some(later + ERROR_FLASH_FOR));

    // Three notices show and a fourth waits: a flash takes the third place at once, and
    // the notice that was there waits again.
    let mut a = plain();
    a.push_notice(NoticeLevel::Error, "one".into(), t0);
    a.push_notice(NoticeLevel::Error, "two".into(), t0);
    a.push_notice(NoticeLevel::Warning, "three".into(), t0);
    a.push_notice(NoticeLevel::Info, "four".into(), t0);
    a.set_flash("no binding for z".into(), later, false);
    assert_eq!(showing(&a), ["one", "two", "no binding for z"]);
    assert_eq!(a.toasts.len(), 5);
    assert_eq!(a.flash().unwrap().until, Some(later + FLASH_FOR));
    let (_, _, rows) = render(&a);
    assert!(rows[8].contains("no binding for z"), "{}", rows[8]);
    assert!(rows.iter().all(|r| !r.contains("three")));
    // A newer flash replaces it there.
    a.set_flash("Copied 3 lines".into(), later, false);
    assert_eq!(showing(&a), ["one", "two", "Copied 3 lines"]);
    assert_eq!(a.toasts.len(), 5);
    // The flash goes after its 2 seconds. The displaced notice shows again, for its whole
    // 4 seconds from then and not for what was left of them.
    a.tick(later + FLASH_FOR);
    assert_eq!(showing(&a), ["one", "two", "three"]);
    assert_eq!(
        a.toasts.shown().nth(2).unwrap().until,
        Some(later + FLASH_FOR + secs(4))
    );
    // `four` kept waiting all along: its time starts when it shows.
    a.tick(t0 + secs(6));
    assert_eq!(showing(&a), ["three", "four"]);
    assert_eq!(a.toasts.shown().nth(1).unwrap().until, Some(t0 + secs(8)));
}

#[test]
fn a_refusal_in_a_one_line_input_goes_after_four_seconds_whatever_notices_show() {
    let t0 = Instant::now();
    let reason = "name must not be empty";
    let mut a = plain();
    for text in ["one", "two", "three"] {
        a.push_notice(NoticeLevel::Error, text.into(), t0);
    }
    run(&mut a, &[prefix(), ch('R')]);
    assert!(matches!(a.modal, Some(Modal::Prompt(_))), "{:?}", a.modal);
    a.set_flash(reason.into(), t0, true);
    // The dialog shows it at once, under its field, and its time runs from now. It is no
    // toast, but it has the third place: `three` waits.
    assert!(a.dialog_shows_flash());
    assert_eq!(a.flash().unwrap().until, Some(t0 + ERROR_FLASH_FOR));
    let (_, _, rows) = render(&a);
    assert!(rows.iter().any(|r| r.contains(reason)), "{rows:#?}");
    assert_eq!(rects(&a).len(), 2);
    assert!(rows.iter().all(|r| !r.contains("three")));
    a.tick(t0 + ERROR_FLASH_FOR - Duration::from_millis(1));
    assert!(a.flash().is_some());
    // After its 4 seconds it is gone from the dialog, and `three` is back for its whole
    // 6 seconds.
    a.tick(t0 + ERROR_FLASH_FOR);
    assert!(a.flash().is_none() && !a.dialog_shows_flash());
    let (_, _, rows) = render(&a);
    assert!(rows.iter().all(|r| !r.contains(reason)), "{rows:#?}");
    assert_eq!(showing(&a), ["one", "two", "three"]);
    assert_eq!(
        a.toasts.shown().nth(2).unwrap().until,
        Some(t0 + ERROR_FLASH_FOR + Duration::from_secs(6))
    );
}

#[test]
fn a_repeated_notice_restarts_its_time_and_adds_no_toast() {
    let t0 = Instant::now();
    let secs = Duration::from_secs;
    let later = t0 + secs(3);
    let text = "config.toml:1:1: oops";
    let untils = |a: &App| a.toasts.shown().map(|t| t.until).collect::<Vec<_>>();
    let mut a = plain();
    a.push_notice(NoticeLevel::Error, text.into(), t0);
    // Another level, and a flash, are other messages.
    a.push_notice(NoticeLevel::Warning, text.into(), t0);
    a.set_flash(text.into(), t0, true);
    assert_eq!(a.toasts.len(), 3);
    // The same notice again: still three, and its 6 seconds start again.
    a.take_dirty();
    a.push_notice(NoticeLevel::Error, text.into(), later);
    assert_eq!(a.toasts.len(), 3);
    assert!(a.take_dirty());
    assert_eq!(
        untils(&a),
        [
            Some(later + secs(6)),
            Some(t0 + secs(4)),
            Some(t0 + ERROR_FLASH_FOR)
        ]
    );
    // One that waits stays waiting, once.
    a.push_notice(NoticeLevel::Info, "waiting".into(), later);
    a.push_notice(NoticeLevel::Info, "waiting".into(), later + secs(1));
    assert_eq!(a.toasts.len(), 4);
    a.tick(t0 + secs(4));
    assert_eq!(showing(&a), [text, "waiting"]);
    assert_eq!(untils(&a), [Some(later + secs(6)), Some(t0 + secs(6))]);
}

#[test]
fn the_list_keeps_twenty_messages_and_drops_the_oldest_waiting_one() {
    let t0 = Instant::now();
    let mut a = plain();
    for i in 0..25 {
        a.push_notice(NoticeLevel::Info, format!("notice {i}"), t0);
    }
    // The three that show stay; of those that wait, the five oldest gave way.
    assert_eq!(a.toasts.len(), KEPT);
    assert_eq!(showing(&a), ["notice 0", "notice 1", "notice 2"]);
    // A flash still gets its place: the notice it displaces keeps its turn, and the oldest
    // one behind it gives way.
    a.set_flash("no binding for z".into(), t0, false);
    assert_eq!(a.toasts.len(), KEPT);
    assert_eq!(showing(&a), ["notice 0", "notice 1", "no binding for z"]);
    a.tick(t0 + Duration::from_secs(2));
    assert_eq!(showing(&a), ["notice 2", "notice 9", "notice 10"]);
    assert_eq!(a.toasts.len(), 17);
}

/// The focused terminal's program asks for the mouse.
fn reporting(a: &mut App) {
    let mut f = frame(true, (100, 24), vec![]);
    f.terminal = TerminalId(31);
    f.modes = Modes(Modes::MOUSE_CLICK | Modes::MOUSE_MOTION | Modes::SGR_MOUSE);
    a.on_server(ServerMsg::Frame(f));
}

fn sent_input(outs: &[Out]) -> bool {
    matches!(outs, [Out::Send(ClientMsg::Input { .. })])
}

#[test]
fn a_click_on_a_toast_dismisses_it_and_reaches_nothing_under_it() {
    let now = Instant::now();
    let mut a = plain();
    reporting(&mut a);
    notice(&mut a, NoticeLevel::Info, "first");
    notice(&mut a, NoticeLevel::Info, "second");
    assert_eq!(rects(&a).len(), 2);
    // Beside the toast the program hears the click.
    let outs = a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 80, 2), now);
    assert!(sent_input(&outs), "{outs:?}");
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), 80, 2), now);
    // On it, the press dismisses it; the press, a drag and the release reach no program.
    let (x, y) = (95, 2);
    assert!(a.toast_covers(x, y));
    a.take_dirty();
    for kind in [
        ct::MouseEventKind::Down(LEFT),
        ct::MouseEventKind::Drag(LEFT),
        ct::MouseEventKind::Up(LEFT),
    ] {
        let outs = a.on_event(mouse(kind, x, y), now);
        assert!(outs.is_empty(), "{kind:?}: {outs:?}");
    }
    assert!(a.take_dirty());
    assert_eq!(showing(&a), ["second"]);
    // The other one moved up, under the pointer: the next click dismisses it too.
    assert_eq!(rects(&a), [Rect::new(86, 1, 12, 3)]);
    assert!(
        a.on_event(
            mouse(ct::MouseEventKind::Down(ct::MouseButton::Right), x, y),
            now
        )
        .is_empty()
    );
    assert!(
        a.context.is_none(),
        "a right click on a toast opens no menu"
    );
    a.on_event(
        mouse(ct::MouseEventKind::Up(ct::MouseButton::Right), x, y),
        now,
    );
    assert!(a.placed_toasts().is_empty());
    // With no toast there the cell is the program's again.
    let outs = a.on_event(mouse(ct::MouseEventKind::Down(LEFT), x, y), now);
    assert!(sent_input(&outs), "{outs:?}");

    // No selection starts under a toast.
    let mut a = plain();
    flash(&mut a, "copied 3 lines", false);
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 90, 2), now);
    a.on_event(mouse(ct::MouseEventKind::Drag(LEFT), 60, 6), now);
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), 60, 6), now);
    assert!(a.text_sel.is_none() && a.flash().is_none());
}

#[test]
fn a_click_on_a_toast_over_a_dialog_leaves_the_dialog_alone() {
    let now = Instant::now();
    let mut a = App::new(&no_sidebar(), (80, 24), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    a.confirm_close_panel(PanelId(3));
    flash(&mut a, "copied 3 lines", false);
    let rect = rects(&a)[0];
    // A press outside a dialog closes it; one on the toast is the toast's.
    let outs = a.on_event(mouse(ct::MouseEventKind::Down(LEFT), rect.x + 3, 2), now);
    assert!(outs.is_empty());
    a.on_event(mouse(ct::MouseEventKind::Up(LEFT), rect.x + 3, 2), now);
    assert!(a.placed_toasts().is_empty());
    assert!(matches!(a.modal, Some(Modal::Confirm(_))), "{:?}", a.modal);
    // And the same cell closes the dialog once the toast is gone.
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), rect.x + 3, 2), now);
    assert!(a.modal.is_none());
}

#[test]
fn toasts_take_no_keys() {
    let mut a = plain();
    flash(&mut a, "copied 3 lines", false);
    let outs = run(&mut a, &[ch('x')]);
    assert!(sent_input(&outs), "{outs:?}");
    run(
        &mut a,
        &[ct::Event::Key(ct::KeyEvent::new(
            ct::KeyCode::Esc,
            ct::KeyModifiers::NONE,
        ))],
    );
    assert_eq!(showing(&a), ["copied 3 lines"]);
}

#[test]
fn motion_and_the_wheel_over_a_toast_reach_nothing_under_it() {
    let now = Instant::now();
    let kinds = [
        ct::MouseEventKind::Moved,
        ct::MouseEventKind::ScrollUp,
        ct::MouseEventKind::ScrollDown,
    ];
    let mut a = plain();
    reporting(&mut a);
    // With no toast the program hears them.
    let (x, y) = (90, 2);
    for kind in kinds {
        let outs = a.on_event(mouse(kind, x, y), now);
        assert!(sent_input(&outs), "{kind:?}: {outs:?}");
    }
    flash(&mut a, "copied 3 lines", false);
    assert!(a.toast_covers(x, y));
    for kind in kinds {
        let outs = a.on_event(mouse(kind, x, y), now);
        assert!(outs.is_empty(), "{kind:?}: {outs:?}");
    }
    // They dismiss nothing, and beside the toast they are the program's.
    assert_eq!(showing(&a), ["copied 3 lines"]);
    for kind in kinds {
        let outs = a.on_event(mouse(kind, 70, y), now);
        assert!(sent_input(&outs), "{kind:?}: {outs:?}");
    }

    // The wheel over a toast scrolls no terminal back.
    let mut a = plain();
    flash(&mut a, "copied 3 lines", false);
    assert!(
        a.on_event(mouse(ct::MouseEventKind::ScrollUp, x, y), now)
            .is_empty()
    );
    assert!(
        !a.on_event(mouse(ct::MouseEventKind::ScrollUp, 70, y), now)
            .is_empty()
    );

    // A selection that started elsewhere crosses a toast untouched.
    let mut a = plain();
    a.on_event(mouse(ct::MouseEventKind::Down(LEFT), 10, 5), now);
    assert!(a.text_sel.is_some());
    notice(&mut a, NoticeLevel::Info, "a notice");
    assert!(a.toast_covers(x, y));
    a.on_event(mouse(ct::MouseEventKind::Drag(LEFT), x, y), now);
    let sel = a.text_sel.as_ref().unwrap();
    // The window's column 90 is the screen's 88, after the two gap columns.
    assert_eq!((sel.head.col, sel.head.row), (88, 2));
    assert_eq!(showing(&a), ["a notice"]);
}

#[test]
fn the_sidebar_has_no_hover_and_no_tooltip_under_a_toast() {
    let now = Instant::now();
    let mut a = App::new(&Config::default(), (80, 24), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    // A panel's row, under the pointer.
    a.on_event(mouse(ct::MouseEventKind::Moved, 20, 4), now);
    assert!(a.hover.is_some());
    // A toast that comes over the resting pointer ends the hover: 60 columns from column
    // 18, on rows 1 to 6.
    notice(&mut a, NoticeLevel::Error, &"word ".repeat(100));
    assert_eq!(rects(&a), [Rect::new(18, 1, 60, 6)]);
    assert!(a.hover.is_none());
    // Motion over it brings none back, and no tooltip comes.
    a.on_event(mouse(ct::MouseEventKind::Moved, 21, 4), now);
    assert!(a.hover.is_none());
    a.tick(now + TIP_DELAY + Duration::from_millis(1));
    assert!(a.tip_shown().is_none());
    // The daemon's view moving rows under the pointer brings none back either.
    a.on_server(ServerMsg::SessionView(mockup()));
    assert!(a.hover.is_none());
    // Beside the toast the row is under the pointer again.
    a.on_event(mouse(ct::MouseEventKind::Moved, 10, 4), now);
    assert!(a.hover.is_some());
}

#[test]
fn a_toast_with_no_room_keeps_its_time_until_it_is_on_screen() {
    let t0 = Instant::now();
    let secs = Duration::from_secs;
    let untils = |a: &App| a.toasts.shown().map(|t| t.until).collect::<Vec<_>>();
    // 6 rows: one toast of three rows fits under row 0, a second does not.
    let short = || {
        let mut a = App::new(&no_sidebar(), (100, 6), &[]);
        a.on_server(ServerMsg::SessionView(mockup()));
        a.push_notice(NoticeLevel::Info, "first".into(), t0);
        a.push_notice(NoticeLevel::Info, "second".into(), t0);
        a
    };
    let mut a = short();
    assert_eq!(rects(&a), [Rect::new(87, 1, 11, 3)]);
    assert_eq!(showing(&a), ["first", "second"]);
    assert_eq!(untils(&a), [Some(t0 + secs(2)), None]);
    assert_eq!(a.wake_deadline(), Some(t0 + secs(2)));
    // `first` goes: `second` moves up, is drawn, and has its 2 seconds from then.
    a.tick(t0 + secs(2));
    assert_eq!(rects(&a), [Rect::new(86, 1, 12, 3)]);
    assert_eq!(untils(&a), [Some(t0 + secs(4))]);
    a.tick(t0 + secs(4) - Duration::from_millis(1));
    assert_eq!(showing(&a), ["second"]);
    a.tick(t0 + secs(4));
    assert!(showing(&a).is_empty());

    // A window that grows brings the second one on screen, and its time starts then.
    let mut a = short();
    a.on_event(ct::Event::Resize(100, 24), t0 + secs(1));
    assert_eq!(rects(&a).len(), 2);
    assert_eq!(untils(&a), [Some(t0 + secs(2)), Some(t0 + secs(3))]);

    // In a window too small for deck no toast is drawn: a notice waits, and a flash's
    // time runs all the same.
    let mut a = App::new(&no_sidebar(), (19, 5), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    a.push_notice(NoticeLevel::Info, "a notice".into(), t0);
    a.set_flash("no binding for z".into(), t0, false);
    assert_eq!(untils(&a), [None, Some(t0 + FLASH_FOR)]);
    a.tick(t0 + secs(10));
    assert_eq!(showing(&a), ["a notice"]);
    a.on_event(ct::Event::Resize(100, 24), t0 + secs(10));
    assert_eq!(untils(&a), [Some(t0 + secs(12))]);
}

#[test]
fn the_cursor_is_hidden_under_a_toast() {
    let mut a = plain();
    let mut f = frame(true, (100, 24), vec![]);
    f.terminal = TerminalId(31);
    f.cursor.row = 2;
    // Window column 90, after the two gap columns.
    f.cursor.col = 88;
    f.cursor.visible = true;
    a.on_server(ServerMsg::Frame(f));
    let (mut t, _, _) = render(&a);
    t.backend_mut().assert_cursor_position(Position::new(90, 2));
    flash(&mut a, "copied 3 lines", false);
    let (mut t, _, _) = render(&a);
    t.backend_mut().assert_cursor_position(Position::new(0, 0));
}

#[test]
fn a_narrow_window_narrows_the_toast_and_a_too_small_one_draws_none() {
    // 20 columns: at most 14 wide, 8 of them text; 5 rows: two rows of text.
    let mut a = App::new(&no_sidebar(), (20, 5), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    flash(&mut a, "no binding for z", false);
    let placed = a.placed_toasts();
    assert_eq!(placed[0].lines, ["no", "binding…"]);
    assert_eq!(placed[0].rect, Rect::new(4, 1, 14, 4));
    let (_, buf, _) = render(&a);
    assert_eq!(text(&buf, 4, 2, 14), format!("{BAR}  no        {BAR}"));
    assert_eq!(text(&buf, 4, 3, 14), format!("{BAR}  binding…  {BAR}"));
    // Under 20 columns deck draws only its message.
    let mut a = App::new(&no_sidebar(), (19, 5), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    flash(&mut a, "no binding for z", false);
    assert!(a.placed_toasts().is_empty() && !a.toast_covers(10, 2));
    let (_, _, rows) = render(&a);
    assert!(rows.iter().any(|r| r.contains("deck:")), "{rows:#?}");
    assert!(rows.iter().all(|r| !r.contains(BAR)), "{rows:#?}");
    // A toast with no rows left in the window is not drawn; it still has its place.
    let mut a = App::new(&no_sidebar(), (100, 6), &[]);
    a.on_server(ServerMsg::SessionView(mockup()));
    notice(&mut a, NoticeLevel::Info, "first");
    notice(&mut a, NoticeLevel::Info, "second");
    assert_eq!(rects(&a), [Rect::new(87, 1, 11, 3)]);
    assert_eq!(showing(&a), ["first", "second"]);
}

#[test]
fn the_bordered_look_draws_the_same_cells_on_the_overlay_background() {
    let mut bordered = plain();
    let mut shaded = filled(plain());
    for a in [&mut bordered, &mut shaded] {
        notice(a, NoticeLevel::Warning, CONFIG_ERROR);
        flash(a, "copied 3 lines", false);
    }
    assert_eq!(rects(&bordered), rects(&shaded));
    let (_, lines, _) = render(&bordered);
    let (_, shades, _) = render(&shaded);
    let overlay = color(bordered.theme.overlay_bg);
    for rect in rects(&bordered) {
        for y in rect.top()..rect.bottom() {
            for x in rect.left()..rect.right() {
                assert_eq!(lines[(x, y)].symbol(), shades[(x, y)].symbol(), "{x},{y}");
                assert_eq!(lines[(x, y)].fg, shades[(x, y)].fg, "{x},{y}");
                assert_eq!(lines[(x, y)].bg, overlay, "{x},{y}");
                assert_eq!(shades[(x, y)].bg, ELEMENT, "{x},{y}");
            }
        }
    }
    // The bars and the text, and no border line.
    assert_eq!(
        (lines[(44, 1)].symbol(), lines[(44, 1)].fg),
        (BAR, color(bordered.theme.warning))
    );
    assert_eq!(text(&lines, 45, 1, 52).trim(), "");
    assert_eq!(lines[(47, 2)].fg, TEXT);
}
