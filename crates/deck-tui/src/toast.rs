//! Toasts: every message deck shows (a flash of the client's own, a notice from the daemon)
//! is a block at the top right of the window, drawn over everything else and never darkened.
//! The positions are those of the spec's reference (`toast` in
//! `docs/specs/2026-12-06-uniform-tui/reference/mock.py`).

use std::time::{Duration, Instant};

use deck_core::protocol::NoticeLevel;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};

use crate::app::{App, ERROR_FLASH_FOR, FLASH_FOR, notice_span, too_small};
use crate::dialog::{blank_wide_before, wrap};
use crate::draw::{color, truncate, width};
use crate::surface::{BAR, Shade};

/// The most toasts on screen at once; the others wait their turn.
pub(crate) const SHOWN: usize = 3;
/// The most messages kept, showing and waiting; past it the oldest waiting one is dropped.
pub(crate) const KEPT: usize = 20;
/// The widest a toast is, its two bars included.
const MAX_COLS: u16 = 60;
/// What a narrow window keeps free of a toast: it is at most the window's width less this.
const MARGIN: u16 = 6;
/// The most rows of text a toast has; the last one ends in `…` when more are cut.
const MAX_LINES: usize = 4;
/// The row of the first toast's top.
const TOP: u16 = 1;
/// Blank columns between a toast and the window's right edge.
const RIGHT: u16 = 2;
/// Columns from a toast's edge to its text: the bar and two blank ones.
const PAD: u16 = 3;

/// A message: its text, its level and how long it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Toast {
    pub text: String,
    pub level: NoticeLevel,
    /// A message of the client's own, which the next one replaces; a daemon notice otherwise.
    flash: bool,
    /// How long it shows.
    span: Duration,
    /// When it goes; `None` until its time starts: a notice's when it is first on screen,
    /// a flash's when it is set.
    pub until: Option<Instant>,
}

impl Toast {
    pub(crate) fn is_error(&self) -> bool {
        self.level == NoticeLevel::Error
    }
}

/// The messages that show and those that wait, in the order they came. The first [`SHOWN`]
/// have a place on screen; the others wait and move up as those go. A notice's time starts
/// when it is first drawn ([`Toasts::start`], from [`App::settle_toasts`]), so one that
/// waits, or has no room in a short window, never goes unseen.
#[derive(Debug, Default)]
pub(crate) struct Toasts {
    list: Vec<Toast>,
}

impl Toasts {
    /// A message of the client's own: `info` for 2 s, or `error` for 4 s, from `now`. It
    /// takes the place of the client's message that is there. With none there it never
    /// waits: it goes after the toasts that show, or, when [`SHOWN`] do, into the last of
    /// their places, and the notice that was there waits again, for its whole time.
    pub(crate) fn flash(&mut self, text: String, error: bool, now: Instant) {
        let (level, span) = if error {
            (NoticeLevel::Error, ERROR_FLASH_FOR)
        } else {
            (NoticeLevel::Info, FLASH_FOR)
        };
        let toast = Toast {
            text,
            level,
            flash: true,
            span,
            until: Some(now + span),
        };
        if let Some(old) = self.list.iter_mut().find(|t| t.flash) {
            *old = toast;
        } else if self.list.len() < SHOWN {
            self.list.push(toast);
        } else {
            self.list.insert(SHOWN - 1, toast);
            if let Some(displaced) = self.list.get_mut(SHOWN) {
                displaced.until = None;
            }
            // The displaced notice keeps its turn: one behind it gives way.
            self.trim(SHOWN + 1);
        }
    }

    /// Keeps the list to [`KEPT`] messages: past it, the oldest notice from place `from` on
    /// is dropped.
    fn trim(&mut self, from: usize) {
        while self.list.len() > KEPT {
            let Some(oldest) = self.list.iter().skip(from).position(|t| !t.flash) else {
                return;
            };
            self.list.remove(from + oldest);
        }
    }

    /// A message from the daemon, after the ones that are there: 2, 4 or 6 s by level, from
    /// when it is first on screen. One that repeats a notice that is there (the same level
    /// and text) adds nothing: that notice's time starts again if it is running. Past
    /// [`KEPT`] messages the oldest waiting notice is dropped.
    pub(crate) fn notice(&mut self, level: NoticeLevel, text: String, now: Instant) {
        let same = |t: &&mut Toast| !t.flash && t.level == level && t.text == text;
        if let Some(same) = self.list.iter_mut().find(same) {
            if same.until.is_some() {
                same.until = Some(now + same.span);
            }
            return;
        }
        self.list.push(Toast {
            text,
            level,
            flash: false,
            span: notice_span(level),
            until: None,
        });
        self.trim(SHOWN);
    }

    /// Starts the time of the toast at `index`, which is on screen, if it has not started.
    fn start(&mut self, index: usize, now: Instant) {
        if let Some(toast) = self.list.get_mut(index) {
            toast.until.get_or_insert(now + toast.span);
        }
    }

    /// Drops the toasts whose time is over at `now`; those that waited move up. Returns
    /// whether any went.
    pub(crate) fn expire(&mut self, now: Instant) -> bool {
        let before = self.list.len();
        self.list
            .retain(|t| !t.until.is_some_and(|until| now >= until));
        self.list.len() != before
    }

    /// Drops the toast at `index`, before its time.
    fn dismiss(&mut self, index: usize) {
        if index < self.list.len() {
            self.list.remove(index);
        }
    }

    /// When the next toast goes.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.list.iter().filter_map(|t| t.until).min()
    }

    /// The toasts that have a place on screen, oldest first.
    pub(crate) fn shown(&self) -> impl Iterator<Item = &Toast> {
        self.list.iter().take(SHOWN)
    }

    /// The client's own message, showing or waiting.
    fn the_flash(&self) -> Option<&Toast> {
        self.list.iter().find(|t| t.flash)
    }

    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        self.list.clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }
}

/// A toast as it is on screen: its cells and the rows of its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Placed {
    /// Its place among the toasts.
    index: usize,
    pub rect: Rect,
    pub level: NoticeLevel,
    pub lines: Vec<String>,
}

impl App {
    /// The client's own live message (see [`App::set_flash`]). An open one-line input shows
    /// it under its field ([`App::dialog_shows_flash`]); otherwise it is a toast.
    pub(crate) fn flash(&self) -> Option<&Toast> {
        self.toasts.the_flash()
    }

    /// Whether the client's own live message is an error.
    pub(crate) fn flash_error(&self) -> bool {
        self.flash().is_some_and(Toast::is_error)
    }

    /// The toasts on screen, the oldest on top: none in a window too small for deck. The
    /// first one's top is on row 1 and each next one starts under the one before. A toast's
    /// right edge is two columns from the window's, and it is as wide as its longest row of
    /// text and the three columns on each side (the bar and two blank ones), at most
    /// `min(60, window width - 6)`. Its text wraps at spaces to at most 4 rows (fewer in a
    /// window with no rows for them), the last one ending in `…` when text is cut, between a
    /// blank row above and one below. A toast that does not fit the window's rows is not
    /// drawn, and neither are those after it: a notice's time does not start until it is
    /// ([`App::settle_toasts`]). The message an open one-line input shows itself is left out.
    pub(crate) fn placed_toasts(&self) -> Vec<Placed> {
        let (cols, rows) = self.size;
        if too_small(self.size) {
            return Vec::new();
        }
        let in_dialog = self.dialog_shows_flash();
        let text_cols = MAX_COLS
            .min(cols.saturating_sub(MARGIN))
            .saturating_sub(2 * PAD);
        // The first toast always fits: its text gives way to the window's rows.
        let max_lines = MAX_LINES
            .min(usize::from(rows.saturating_sub(TOP + 2)))
            .max(1);
        let mut out = Vec::new();
        let mut y = TOP;
        for (index, toast) in self.toasts.shown().enumerate() {
            if toast.flash && in_dialog {
                continue;
            }
            let mut lines = wrap(&toast.text, text_cols);
            if lines.len() > max_lines {
                lines.truncate(max_lines);
                if let Some(last) = lines.last_mut() {
                    *last = truncate(&format!("{last}…"), text_cols);
                }
            }
            if lines.is_empty() {
                lines.push(String::new());
            }
            let w = lines.iter().map(|l| width(l)).max().unwrap_or(0) + 2 * PAD;
            let h = u16::try_from(lines.len())
                .unwrap_or(u16::MAX)
                .saturating_add(2);
            if y.saturating_add(h) > rows {
                break;
            }
            out.push(Placed {
                index,
                rect: Rect::new(cols.saturating_sub(RIGHT + w), y, w, h),
                level: toast.level,
                lines,
            });
            y += h;
        }
        out
    }

    /// Whether a cell of the window is under a toast.
    pub(crate) fn toast_covers(&self, column: u16, row: u16) -> bool {
        self.toast_at(column, row).is_some()
    }

    /// The place, among the toasts, of the one on screen that holds a cell of the window.
    fn toast_at(&self, column: u16, row: u16) -> Option<usize> {
        self.placed_toasts()
            .into_iter()
            .find(|p| p.rect.contains(Position::new(column, row)))
            .map(|p| p.index)
    }

    /// Brings the toasts up to date after anything that can change what is on screen (a
    /// message, a toast that went, a resize, a dialog that opened or closed): the time of
    /// each toast that is drawn starts at `now` if it has not started, and the sidebar's
    /// hover ends when the pointer rests under a toast.
    pub(crate) fn settle_toasts(&mut self, now: Instant) {
        let placed = self.placed_toasts();
        for toast in &placed {
            self.toasts.start(toast.index, now);
        }
        let under = self.pointer.is_some_and(|(column, row)| {
            placed
                .iter()
                .any(|p| p.rect.contains(Position::new(column, row)))
        });
        if under {
            self.set_hover(None);
        }
    }

    /// The mouse on the toasts, before anything else has it. A press on a toast dismisses
    /// it, and the rest of that click (its drags and its release) reaches nothing either.
    /// Motion with no button and the wheel over a toast reach nothing under it. A drag that
    /// started elsewhere crosses a toast untouched. Returns whether the event was the
    /// toasts'.
    pub(crate) fn toast_mouse(&mut self, event: ct::MouseEvent) -> bool {
        match event.kind {
            ct::MouseEventKind::Down(_) => {
                self.toast_press = false;
                let Some(index) = self.toast_at(event.column, event.row) else {
                    return false;
                };
                self.toasts.dismiss(index);
                self.toast_press = true;
                self.dirty = true;
                true
            }
            ct::MouseEventKind::Drag(_) => self.toast_press,
            ct::MouseEventKind::Up(_) => std::mem::take(&mut self.toast_press),
            ct::MouseEventKind::Moved
            | ct::MouseEventKind::ScrollUp
            | ct::MouseEventKind::ScrollDown
            | ct::MouseEventKind::ScrollLeft
            | ct::MouseEventKind::ScrollRight => self.toast_covers(event.column, event.row),
        }
    }

    /// The colour of a level: `accent` for `info`, and the `warning` and `error` roles.
    fn level_color(&self, level: NoticeLevel) -> Color {
        match level {
            NoticeLevel::Info => self.surface().accent(),
            NoticeLevel::Warning => color(self.theme.warning),
            NoticeLevel::Error => color(self.theme.error),
        }
    }
}

/// Draws the toasts over what is on screen. Each is a block on the `element` shade
/// (`overlay_bg` in the bordered look) with [`BAR`] in its level's colour in its first and
/// last columns and its text in the text colour.
pub(crate) fn draw(buf: &mut Buffer, app: &App) {
    let surface = app.surface();
    for toast in app.placed_toasts() {
        let rect = toast.rect.intersection(buf.area);
        if rect.width < 2 * PAD {
            continue;
        }
        blank_wide_before(buf, rect);
        surface.fill(buf, rect, Shade::Element, app.theme.overlay_bg);
        let bar = Style::new().fg(app.level_color(toast.level));
        for y in rect.top()..rect.bottom() {
            buf.set_string(rect.x, y, BAR, bar);
            buf.set_string(rect.right() - 1, y, BAR, bar);
        }
        let room = usize::from(rect.width - 2 * PAD);
        for (y, line) in (rect.y + 1..rect.bottom()).zip(&toast.lines) {
            buf.set_stringn(rect.x + PAD, y, line, room, Style::new());
        }
    }
}

#[cfg(test)]
#[path = "toast_tests.rs"]
mod tests;
