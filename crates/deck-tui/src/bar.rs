//! The floating bar: one row over the bottom of the panel area that shows the modes (prefix,
//! resize, scroll, sidebar, the search prompt) with their hints, only while one is on. It
//! never shows a message: those are toasts ([`crate::toast`]). The positions are those of
//! the spec's reference (`floating` in `docs/specs/2026-12-06-uniform-tui/reference/mock.py`).

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};

use crate::app::{App, too_small};
use crate::draw::{color, truncate, width};
use crate::input::Action;
use crate::sidebar::SIDEBAR_HINTS;
use crate::surface::Shade;

/// The hints while scroll mode is on, as key and label pairs.
pub const SCROLL_HINTS: &[(&str, &str)] = &[
    ("q", "exit"),
    ("v", "select"),
    ("/", "search"),
    ("y", "copy"),
];

/// The hints while a selection is on in scroll mode.
pub const SELECT_HINTS: &[(&str, &str)] = &[("y", "copy"), ("o", "other end"), ("Esc", "clear")];

/// The least columns of the search prompt's bar, so it does not jump while typing.
const SEARCH_WIDTH: u16 = 30;
/// Blank columns at each end of the bar, and between two of its parts.
const GAP: &str = "  ";

/// The bar as it is on screen: its cells and the text in each.
pub(crate) struct Bar {
    pub rect: Rect,
    segments: Vec<(String, Style)>,
}

/// What a mode puts on the bar.
#[derive(Default)]
struct Mode {
    name: String,
    /// What follows the name, muted: `offset/history` of a scrolled-back terminal in scroll
    /// mode, or the size of the selection.
    note: Option<String>,
    hints: Vec<(String, String)>,
}

fn pairs(hints: &[(&str, &str)]) -> Vec<(String, String)> {
    hints
        .iter()
        .map(|(k, l)| (k.to_string(), l.to_string()))
        .collect()
}

impl App {
    /// The mode the bar shows, by the table's precedence.
    fn bar_mode(&self) -> Option<Mode> {
        let dragging = self.drag.is_some();
        let resizing = self.resize_until.is_some() || dragging;
        let plain = self.scroll_mode.is_none() && !self.sidebar_focus;
        if self.sidebar_drag.is_some() {
            return Some(Mode {
                name: format!("SIDEBAR {}", self.sidebar_width),
                ..Mode::default()
            });
        }
        if self.row_drag.is_some() {
            return Some(Mode {
                name: "MOVE".into(),
                hints: vec![("esc".to_string(), "cancel".to_string())],
                ..Mode::default()
            });
        }
        if self.armed {
            let mut hints = vec![("esc".to_string(), "cancel".to_string())];
            if let Some(key) = self.bindings.first_key(Action::Help) {
                hints.push((key, "commands".to_string()));
            }
            return Some(Mode {
                name: "PREFIX".into(),
                hints,
                ..Mode::default()
            });
        }
        if resizing && plain {
            // A key repeat shows its keys; a boundary drag shows none.
            let hints = if self.resize_until.is_some() {
                self.bindings.resize_hints()
            } else {
                Vec::new()
            };
            return Some(Mode {
                name: "RESIZE".into(),
                hints,
                ..Mode::default()
            });
        }
        if let Some(terminal) = self.scroll_mode {
            if let Some(sel) = self.text_sel.as_ref().filter(|s| s.terminal == terminal) {
                let (first, last) = sel.rows();
                let n = last - first + 1;
                return Some(Mode {
                    name: "SELECT".into(),
                    note: Some(format!("{n} {}", if n == 1 { "line" } else { "lines" })),
                    hints: pairs(SELECT_HINTS),
                });
            }
            let note = self
                .mirror
                .focused_id()
                .and_then(|id| self.mirror.terminal(id))
                .filter(|t| t.display_offset > 0)
                .map(|t| format!("{}/{}", t.display_offset, t.history));
            return Some(Mode {
                name: "SCROLL".into(),
                note,
                hints: pairs(SCROLL_HINTS),
            });
        }
        if self.sidebar_focus {
            return Some(Mode {
                name: "SIDEBAR".into(),
                // Left and right fold spaces, which the collapsed sidebar does not show.
                hints: pairs(SIDEBAR_HINTS)
                    .into_iter()
                    .filter(|(k, _)| !(self.sidebar_collapsed && k == "←→"))
                    .collect(),
                ..Mode::default()
            });
        }
        None
    }

    /// The style of the bar's cells: the text colour on the `element` shade in the filled
    /// look, `status_fg` on `status_bg` in the bordered look.
    fn bar_style(&self) -> Style {
        let surface = self.surface();
        if surface.filled {
            Style::new().bg(surface.shade(Shade::Element))
        } else {
            Style::new()
                .fg(color(self.theme.status_fg))
                .bg(color(self.theme.status_bg))
        }
    }

    /// The bar for this frame, when it shows: while a mode is on, in a window large enough
    /// for deck, with no overlay open. Two blank columns, the mode's name, two columns, its
    /// note in `muted` and its hints (each in [`crate::surface::Surface::hint`]'s format)
    /// two columns apart, two blank columns. Filled look: the name bold in `accent` with no
    /// fill. Bordered look: the same cells, with the name in `warning`, reversed, through
    /// the column on each of its sides. Hints that do not fit are cut with `…`.
    pub(crate) fn bar(&self) -> Option<Bar> {
        if too_small(self.size) {
            return None;
        }
        if let Some(bar) = self.prompt_bar() {
            return Some(bar);
        }
        if self.overlay_open() {
            return None;
        }
        let mode = self.bar_mode()?;
        let side = self.sidebar_cols();
        let room = self.size.0.saturating_sub(side);
        if room == 0 || self.size.1 == 0 {
            return None;
        }
        let surface = self.surface();
        let base = self.bar_style();
        // A name that does not fit with its padding is cut and nothing follows it
        // (unreachable at `MIN_SIZE`, kept for safety).
        let name_w = width(&mode.name).min(room.saturating_sub(4));
        let name = truncate(&mode.name, name_w);
        // The blank column on each side of the name is part of the bordered look's badge.
        let (lead, name, name_style, gap) = if surface.filled {
            let style = base.fg(surface.accent()).add_modifier(Modifier::BOLD);
            (GAP, name, style, GAP)
        } else {
            let style = base
                .fg(color(self.theme.warning))
                .add_modifier(Modifier::REVERSED);
            (" ", format!(" {name} "), style, " ")
        };
        let mut tail: Vec<(String, Style)> = Vec::new();
        if let Some(note) = &mode.note {
            tail.push((note.clone(), base.fg(surface.muted())));
        }
        for (key, label) in &mode.hints {
            if !tail.is_empty() {
                tail.push((GAP.into(), base));
            }
            for span in surface.hint(key, label) {
                tail.push((span.content.into_owned(), base.patch(span.style)));
            }
        }
        let tail = cut(tail, room.saturating_sub(name_w + 6));
        let mut segments = vec![(lead.to_string(), base), (name, name_style)];
        if tail.is_empty() {
            segments.push((gap.to_string(), base));
        } else {
            segments.push((gap.to_string(), base));
            segments.extend(tail);
            segments.push((GAP.to_string(), base));
        }
        Some(self.place(segments, room, side))
    }

    /// `segments` as a bar centred in the `room` columns after the sidebar's `side`, on the
    /// window's last row.
    fn place(&self, segments: Vec<(String, Style)>, room: u16, side: u16) -> Bar {
        let w: u16 = segments.iter().map(|(t, _)| width(t)).sum();
        let w = w.min(room);
        let rect = Rect::new(side + (room - w) / 2, self.size.1 - 1, w, 1);
        Bar { rect, segments }
    }

    /// The bar while the search prompt is open: two blank columns, `/` or `?` in `muted`,
    /// the query in the text colour and its cursor, and two blank columns, at least
    /// [`SEARCH_WIDTH`] columns in all.
    fn prompt_bar(&self) -> Option<Bar> {
        let prompt = self.search.prompt.as_ref()?;
        if self.scroll_mode.is_none() || self.overlay_open() {
            return None;
        }
        let side = self.sidebar_cols();
        let room = self.size.0.saturating_sub(side);
        // The pads, the sign and the cursor.
        if room < 6 || self.size.1 == 0 {
            return None;
        }
        let surface = self.surface();
        let base = self.bar_style();
        let (before, after) = prompt.editor.split();
        let sign = if prompt.up { "?" } else { "/" };
        let inner = room - 4;
        // The text keeps the cursor in sight: the start is cut when it does not fit.
        let mut before: Vec<char> = before.chars().collect();
        while width(&before.iter().collect::<String>()) + 2 > inner && !before.is_empty() {
            before.remove(0);
        }
        let before: String = before.into_iter().collect();
        let mut rest = after.chars();
        let (cursor, cursor_style) = match rest.next() {
            Some(c) => (c.to_string(), base.add_modifier(Modifier::REVERSED)),
            None => ("█".to_string(), base.fg(surface.accent())),
        };
        let left = inner.saturating_sub(1 + width(&before) + width(&cursor));
        let tail = truncate(rest.as_str(), left);
        let used = 1 + width(&before) + width(&cursor) + width(&tail);
        let fill = (SEARCH_WIDTH - 4).min(inner).saturating_sub(used);
        let segments = vec![
            (GAP.to_string(), base),
            (sign.to_string(), base.fg(surface.muted())),
            (before, base),
            (cursor, cursor_style),
            (tail, base),
            (" ".repeat(usize::from(fill) + 2), base),
        ];
        Some(self.place(segments, room, side))
    }

    /// Whether a cell of the window is under the bar.
    pub(crate) fn bar_covers(&self, column: u16, row: u16) -> bool {
        self.bar()
            .is_some_and(|bar| bar.rect.contains((column, row).into()))
    }
}

/// `segments` cut to `room` columns, the last one shown ending in `…`.
pub(crate) fn cut(segments: Vec<(String, Style)>, room: u16) -> Vec<(String, Style)> {
    let total: u16 = segments.iter().map(|(t, _)| width(t)).sum();
    if total <= room {
        return segments;
    }
    let mut out: Vec<(String, Style)> = Vec::new();
    let mut left = room;
    for (text, style) in segments {
        let w = width(&text);
        if w <= left {
            left -= w;
            out.push((text, style));
            continue;
        }
        if left > 0 {
            // The text, or what is left of it, with `…` for what is cut.
            out.push((truncate(&text, left), style));
        } else if let Some((last, last_style)) = out.pop() {
            // The segments filled the room exactly: the last one gives a cell to the `…`.
            let w = width(&last);
            out.push((truncate(&format!("{last}…"), w), last_style));
        }
        break;
    }
    out
}

/// Draws the bar, when it shows: on the `element` shade in the filled look, on `status_bg`
/// in the bordered look.
pub(crate) fn draw(buf: &mut Buffer, app: &App) {
    let Some(bar) = app.bar() else { return };
    app.surface()
        .fill(buf, bar.rect, Shade::Element, app.theme.status_bg);
    buf.set_style(bar.rect, app.bar_style());
    let mut x = bar.rect.x;
    let end = bar.rect.x + bar.rect.width;
    for (text, style) in &bar.segments {
        let (next, _) = buf.set_stringn(x, bar.rect.y, text, usize::from(end - x), *style);
        x = next;
    }
}
