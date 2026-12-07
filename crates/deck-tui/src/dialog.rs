//! The dialog kit: the frame every dialog is drawn in, its header, its buttons, its one-line
//! field and its action band, and the backdrop that darkens the screen behind it.
//!
//! A [`Frame`] holds a dialog's cells and nothing of its colours, so a draw and a hit test
//! agree and the two looks share every rect. A [`Kit`] paints into a frame with the colours of
//! the look in force: a filled block with no border, or the same cells with a line on the
//! frame's outer ring. The positions are those of the spec's reference (`dialog` and `band` in
//! `docs/specs/2026-12-06-uniform-tui/reference/mock.py`).

use deck_core::protocol::{self, Underline};
use deck_core::theme::{BorderStyle, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::symbols::line;
use ratatui::widgets::{Block, Widget};

use crate::app::App;
use crate::backend::modifier_of;
use crate::colors::Rgb;
use crate::convert;
use crate::diacritics::PLACEHOLDER;
use crate::draw::{border_type, color, truncate, width};
use crate::modal::Editor;
use crate::surface::{Outer, Shade, Surface};

/// Columns between a dialog's edge and its text, on each side.
pub(crate) const PAD: u16 = 4;
/// The narrowest window a dialog is drawn in.
const MIN_COLS: u16 = 20;
/// Rows above a dialog's body: a blank one, the header and a blank one.
const HEAD_ROWS: u16 = 3;
/// Rows of the action band: a blank one, the actions and a blank one.
const BAND_ROWS: u16 = 3;
/// Columns between two actions of the band's right-hand group.
const ACTION_GAP: u16 = 3;
/// The columns between two actions of a band's right group that do not fit [`ACTION_GAP`]
/// apart.
const ACTION_GAP_CLOSE: u16 = 2;
/// Columns between a field's edge and its text, on each side.
const FIELD_PAD: u16 = 2;
/// The key at the right of every header.
const ESC: &str = "esc";
/// What is left of a colour under the backdrop, of 255: black at alpha 150 over it.
const DIM: u16 = 105;

/// How wide a dialog is, before the window narrows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Width {
    /// 60 columns: confirmations, one-line inputs.
    Medium,
    /// 88 columns: the lists.
    Large,
}

impl Width {
    fn cols(self) -> u16 {
        match self {
            Self::Medium => 60,
            Self::Large => 88,
        }
    }
}

/// The cells of a dialog: a block horizontally centred in the window, its top a quarter of the
/// way down or, for a dialog too tall for that to look centred, vertically centred, with one
/// blank row, the header row and one blank row above its body, and one
/// blank row or the action band under it. The text starts [`PAD`] columns in from each side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frame {
    pub rect: Rect,
    band: bool,
}

impl Frame {
    /// The columns of text a dialog of `width` has in `window`, to wrap its body with before
    /// its rows are known.
    pub(crate) fn text_cols(window: (u16, u16), width: Width) -> u16 {
        width
            .cols()
            .min(window.0.saturating_sub(2))
            .saturating_sub(2 * PAD)
    }

    /// The frame of a dialog whose body is `body` rows, ending in the action band when
    /// `band`. It is never wider than the window minus 2, starts at a quarter of the window's
    /// height (rounded down, at least row 1) and moves up when it would not fit. `None` in a
    /// window too small for it: under 20 columns, or with fewer rows than the dialog has.
    pub(crate) fn new(window: (u16, u16), width: Width, body: u16, band: bool) -> Option<Self> {
        Self::placed(window, width, body, band, body)
    }

    /// As [`Self::new`], placed for a body of `natural` rows: a dialog that would be taller
    /// with `natural` rows than the room under a quarter of the way down and as much above
    /// starts higher, so that it is vertically centred at that height. A list dialog passes
    /// its unfiltered length, so a filter shrinks it from the bottom without moving its top.
    pub(crate) fn placed(
        window: (u16, u16),
        width: Width,
        body: u16,
        band: bool,
        natural: u16,
    ) -> Option<Self> {
        let (cols, rows) = window;
        if cols < MIN_COLS {
            return None;
        }
        let w = width.cols().min(cols - 2);
        let h = HEAD_ROWS
            .saturating_add(body)
            .saturating_add(if band { BAND_ROWS } else { 1 });
        if rows < h {
            return None;
        }
        let tallest = HEAD_ROWS
            .saturating_add(body.max(natural))
            .saturating_add(if band { BAND_ROWS } else { 1 })
            .min(rows);
        let y = Self::top(rows)
            .min((rows - tallest).div_ceil(2))
            .min(rows - h);
        Some(Self {
            rect: Rect::new((cols - w) / 2, y, w, h),
            band,
        })
    }

    /// A frame at `rect`, ending in the action band when `band`: for a dialog whose size and
    /// place are its own (the directory picker's).
    pub(crate) fn at(rect: Rect, band: bool) -> Self {
        Self { rect, band }
    }

    /// The row a dialog starts on in a window of `rows` rows, when it fits under it: a
    /// quarter of the way down, at least row 1.
    pub(crate) fn top(rows: u16) -> u16 {
        (rows / 4).max(1)
    }

    /// The first column of the text.
    pub(crate) fn text_x(&self) -> u16 {
        self.rect.x + PAD
    }

    /// The columns of the text.
    pub(crate) fn text_width(&self) -> u16 {
        self.rect.width.saturating_sub(2 * PAD)
    }

    /// The header's row.
    pub(crate) fn header_y(&self) -> u16 {
        self.rect.y + 1
    }

    /// The body's first row.
    pub(crate) fn body_y(&self) -> u16 {
        self.rect.y + HEAD_ROWS
    }

    /// The cells of `esc` in the header.
    pub(crate) fn esc(&self) -> Rect {
        let w = width(ESC);
        Rect::new(
            (self.text_x() + self.text_width()).saturating_sub(w),
            self.header_y(),
            w,
            1,
        )
    }

    /// The columns the title (or a search field) has: the text's, less `esc` and a blank.
    pub(crate) fn title_width(&self) -> u16 {
        self.text_width().saturating_sub(width(ESC) + 1)
    }

    /// The three rows of the action band, when the dialog has one.
    pub(crate) fn band(&self) -> Option<Rect> {
        self.band.then(|| {
            Rect::new(
                self.rect.x,
                self.rect.bottom().saturating_sub(BAND_ROWS),
                self.rect.width,
                BAND_ROWS,
            )
        })
    }

    /// The cells of each button of a row of buttons at `y`, in the order of `labels`: they
    /// end at the text's right edge, each its label with one column of padding on each side,
    /// one column apart. A button that does not fit inside the frame has none, and neither
    /// have those at its left.
    pub(crate) fn buttons(&self, y: u16, labels: &[&str]) -> Vec<Option<Rect>> {
        let mut out = vec![None; labels.len()];
        let mut end = self.text_x() + self.text_width();
        for (slot, label) in out.iter_mut().zip(labels).rev() {
            let w = width(label) + 2;
            let Some(x) = end.checked_sub(w).filter(|x| *x > self.rect.x) else {
                break;
            };
            *slot = Some(Rect::new(x, y, w, 1));
            end = x.saturating_sub(1);
        }
        out
    }

    /// The button of [`Self::buttons`] that holds the cell `at`, a column and a row.
    pub(crate) fn button_at(&self, y: u16, labels: &[&str], at: (u16, u16)) -> Option<usize> {
        hit(&self.buttons(y, labels), at)
    }

    /// The cells of each action of the band, in the order of `actions` (label and key
    /// pairs): the first starts at the text's left edge, the others end at its right edge
    /// with three columns between them, or two when that keeps an action that three would
    /// leave out. Each has a column of padding on each side, which the hover background and a
    /// click take in. An action of the right-hand group that does not fit after the first one
    /// has none, and neither have those at its left. Empty without a band.
    pub(crate) fn actions(&self, actions: &[(&str, &str)]) -> Vec<Option<Rect>> {
        let mut out = vec![None; actions.len()];
        let (Some(band), Some((first, others))) = (self.band(), out.split_first_mut()) else {
            return out;
        };
        let y = band.y + 1;
        let cells = |(label, key): &(&str, &str)| width(label) + 1 + width(key);
        let left = actions.first().map_or(0, cells).min(self.text_width());
        *first = Some(Rect::new(self.text_x() - 1, y, left + 2, 1));
        let lay = |gap: u16| {
            let mut rects = vec![None; others.len()];
            let least = self.text_x() + left + gap;
            let mut end = self.text_x() + self.text_width();
            for (slot, action) in rects.iter_mut().zip(actions.iter().skip(1)).rev() {
                let w = cells(action);
                let Some(x) = end.checked_sub(w).filter(|x| *x >= least) else {
                    break;
                };
                *slot = Some(Rect::new(x - 1, y, w + 2, 1));
                end = x.saturating_sub(gap);
            }
            rects
        };
        // A group that does not fit with its gap is laid out again closer, with two columns
        // between the actions (their paddings then touch), before one is left out.
        let mut rects = lay(ACTION_GAP);
        if rects.iter().any(Option::is_none) {
            let close = lay(ACTION_GAP_CLOSE);
            if close.iter().flatten().count() > rects.iter().flatten().count() {
                rects = close;
            }
        }
        others.copy_from_slice(&rects);
        out
    }

    /// The action of [`Self::actions`] that holds the cell `at`, a column and a row.
    pub(crate) fn action_at(&self, actions: &[(&str, &str)], at: (u16, u16)) -> Option<usize> {
        hit(&self.actions(actions), at)
    }
}

/// The terminal's own colour: its text colour as a foreground, its background as one.
fn default_color() -> Color {
    let own: protocol::Color = Default::default();
    color(own)
}

/// The index of the rect that holds the cell `at`.
fn hit(rects: &[Option<Rect>], at: (u16, u16)) -> Option<usize> {
    rects
        .iter()
        .position(|r| r.is_some_and(|r| r.contains(Position::from(at))))
}

/// What a dialog is painted with: the colours of the look in force.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Kit<'a> {
    surface: Surface<'a>,
    theme: &'a Theme,
}

impl App {
    /// What this draw paints its dialogs with.
    pub(crate) fn dialog_kit(&self) -> Kit<'_> {
        Kit {
            surface: self.surface(),
            theme: &self.theme,
        }
    }
}

impl Kit<'_> {
    /// The style of a dialog's cells: the terminal's text colour on the `panel` shade, or on
    /// `overlay_bg` in the bordered look.
    pub(crate) fn base(&self) -> Style {
        Style::new().bg(if self.surface.filled {
            self.surface.shade(Shade::Panel)
        } else {
            color(self.theme.overlay_bg)
        })
    }

    /// The colour of a dialog's secondary text: `esc`, a question, an inactive button.
    pub(crate) fn muted(&self) -> Color {
        self.surface.muted()
    }

    /// Paints the frame over what is drawn there. Filled look: a `panel` block with no
    /// border, and the band as three `element` rows. Bordered look: an `overlay_bg` block with
    /// a `border` line inside the rect on its outer ring, and the band's first row a rule
    /// joined to the sides.
    pub(crate) fn frame(&self, buf: &mut Buffer, frame: &Frame) {
        let theme = self.theme;
        blank_wide_before(buf, frame.rect);
        self.surface
            .fill(buf, frame.rect, Shade::Panel, theme.overlay_bg);
        if self.surface.filled {
            if let Some(band) = frame.band() {
                self.surface
                    .fill(buf, band, Shade::Element, theme.overlay_bg);
            }
            return;
        }
        let border = self.base().fg(color(theme.border));
        Block::bordered()
            .border_type(border_type(theme.border_style))
            .border_style(border)
            .render(frame.rect, buf);
        let Some(band) = frame.band().filter(|b| b.width >= 2) else {
            return;
        };
        let set = match theme.border_style {
            BorderStyle::Rounded => line::ROUNDED,
            BorderStyle::Plain => line::NORMAL,
            BorderStyle::Thick => line::THICK,
            BorderStyle::Double => line::DOUBLE,
        };
        let last = band.right() - 1;
        for x in band.x..=last {
            let symbol = if x == band.x {
                set.vertical_right
            } else if x == last {
                set.vertical_left
            } else {
                set.horizontal
            };
            buf.set_string(x, band.y, symbol, border);
        }
    }

    /// The header: `title` bold in the text colour at the left, cut with `…` when long, and
    /// a muted `esc` at the right.
    pub(crate) fn header(&self, buf: &mut Buffer, frame: &Frame, title: &str) {
        let esc = frame.esc();
        buf.set_string(esc.x, esc.y, ESC, self.base().fg(self.muted()));
        let room = frame.title_width();
        buf.set_stringn(
            frame.text_x(),
            frame.header_y(),
            truncate(title, room),
            usize::from(room),
            self.base().add_modifier(Modifier::BOLD),
        );
    }

    /// The header of a list: a search field at the left in place of the title, and the muted
    /// `esc` at the right. While the query is empty the field shows `placeholder` in `muted`
    /// with the cursor on its first cell; else the query in the text colour, the cursor a
    /// reversed cell, a long query scrolling to keep the cursor in sight.
    pub(crate) fn search(
        &self,
        buf: &mut Buffer,
        frame: &Frame,
        placeholder: &str,
        query: &Editor,
    ) {
        let esc = frame.esc();
        buf.set_string(esc.x, esc.y, ESC, self.base().fg(self.muted()));
        let (x, y, room) = (frame.text_x(), frame.header_y(), frame.title_width());
        if !query.text().is_empty() {
            edit_text(buf, x, y, room, query, self.base());
            return;
        }
        buf.set_stringn(
            x,
            y,
            truncate(placeholder, room),
            usize::from(room),
            self.base().fg(self.muted()),
        );
        let cursor = self
            .base()
            .fg(default_color())
            .add_modifier(Modifier::REVERSED);
        buf.set_style(Rect::new(x, y, room.min(1), 1), cursor);
    }

    /// Lines of text in `color`, one per row from `y`, at the text's left edge.
    pub(crate) fn lines(
        &self,
        buf: &mut Buffer,
        frame: &Frame,
        y: u16,
        lines: &[String],
        color: Color,
    ) {
        let style = self.base().fg(color);
        for (row, text) in (y..frame.rect.bottom()).zip(lines) {
            buf.set_stringn(
                frame.text_x(),
                row,
                text,
                usize::from(frame.text_width()),
                style,
            );
        }
    }

    /// The row of buttons at `y` ([`Frame::buttons`]). The active one is the `accent` fill
    /// and the text chosen for it ([`Surface::accent_fill`]: both RGB, so the terminal cannot
    /// paint another blue under that text), reversed in the bordered look; the others are
    /// muted text with no fill.
    pub(crate) fn buttons(
        &self,
        buf: &mut Buffer,
        frame: &Frame,
        y: u16,
        labels: &[&str],
        active: usize,
    ) {
        let rects = frame.buttons(y, labels);
        for (i, (label, rect)) in labels.iter().zip(rects).enumerate() {
            let Some(rect) = rect else { continue };
            let style = if i != active {
                self.base().fg(self.muted())
            } else if self.surface.filled {
                let (fill, text) = self.surface.accent_fill();
                Style::new().fg(text).bg(fill)
            } else {
                self.base().add_modifier(Modifier::REVERSED)
            };
            buf.set_style(rect, style);
            buf.set_stringn(
                rect.x + 1,
                rect.y,
                label,
                usize::from(rect.width.saturating_sub(2)),
                style,
            );
        }
    }

    /// A one-line input at `y`: a row across the text's columns, with the `element`
    /// background (the default background, underlined, in the bordered look), the editor's
    /// text two columns in and the cursor as a reversed cell. A long text scrolls, keeping
    /// the cursor in sight.
    pub(crate) fn field(&self, buf: &mut Buffer, frame: &Frame, y: u16, editor: &Editor) {
        let rect = Rect::new(frame.text_x(), y, frame.text_width(), 1);
        let style = self.field_style();
        buf.set_style(rect, style);
        let room = rect.width.saturating_sub(2 * FIELD_PAD);
        edit_text(buf, rect.x + FIELD_PAD, y, room, editor, style);
    }

    /// The style of a field's row: the `element` background, or in the bordered look the
    /// default background, underlined.
    pub(crate) fn field_style(&self) -> Style {
        if self.surface.filled {
            Style::new().bg(self.surface.shade(Shade::Element))
        } else {
            Style::new()
                .bg(default_color())
                .add_modifier(modifier_of(Underline::Single))
        }
    }

    /// The actions of the band ([`Frame::actions`]), each in [`Surface::action`]'s format.
    /// The one under `pointer` gets the hover background: a step lighter than the band (the
    /// `selected` shade), or the `hover` role in the bordered look.
    pub(crate) fn band(
        &self,
        buf: &mut Buffer,
        frame: &Frame,
        actions: &[(&str, &str)],
        pointer: Option<(u16, u16)>,
    ) {
        let filled = self.surface.filled;
        let base = if filled {
            Style::new().bg(self.surface.shade(Shade::Element))
        } else {
            self.base()
        };
        for ((label, key), rect) in actions.iter().zip(frame.actions(actions)) {
            let Some(rect) = rect else { continue };
            let hovered = pointer.is_some_and(|at| rect.contains(Position::from(at)));
            let style = if !hovered {
                base
            } else if filled {
                base.bg(self.surface.shade(Shade::Selected))
            } else {
                base.bg(color(self.theme.hover))
            };
            buf.set_style(rect, style);
            let end = rect.right().saturating_sub(1);
            let mut x = rect.x + 1;
            for span in self.surface.action(label, key) {
                let room = usize::from(end.saturating_sub(x));
                let (next, _) = buf.set_stringn(
                    x,
                    rect.y,
                    span.content.as_ref(),
                    room,
                    style.patch(span.style),
                );
                x = next;
            }
        }
    }

    /// The cells a selected row or a hover takes at row `y` of a dialog: the frame's whole
    /// width in the filled look, and inside the side borders in the bordered look.
    pub(crate) fn row(&self, frame: &Frame, y: u16) -> Rect {
        let rect = frame.rect;
        if self.surface.filled {
            Rect::new(rect.x, y, rect.width, 1)
        } else {
            Rect::new(rect.x + 1, y, rect.width.saturating_sub(2), 1)
        }
    }
}

/// An editor's text in `style` in the `room` columns from `x` on row `y`, its cursor a
/// reversed cell: on the character after it, or on a blank at the end of the text. A text
/// too long for the room loses its start, so the cursor stays in sight.
pub(crate) fn edit_text(
    buf: &mut Buffer,
    x: u16,
    y: u16,
    room: u16,
    editor: &Editor,
    style: Style,
) {
    let (before, after) = editor.split();
    let mut rest = after.chars();
    let under = rest.next().map_or_else(|| " ".to_string(), String::from);
    // The start of the text is cut when the cursor would not fit: all of it, a wide
    // character's two columns too.
    let cursor_cols = width(&under).max(1);
    let mut before: Vec<char> = before.chars().collect();
    while width(&before.iter().collect::<String>()) + cursor_cols > room && !before.is_empty() {
        before.remove(0);
    }
    let before: String = before.into_iter().collect();
    let (at, _) = buf.set_stringn(x, y, &before, usize::from(room), style);
    let left = room.saturating_sub(width(&before));
    let cursor = style.add_modifier(Modifier::REVERSED);
    let (next, _) = buf.set_stringn(at, y, under, usize::from(left), cursor);
    let left = left.saturating_sub(next.saturating_sub(at));
    buf.set_stringn(next, y, rest.as_str(), usize::from(left), style);
}

/// Blanks a wide character in the column before `rect`: `rect`'s first column takes its
/// second half, and the character would spill over what is drawn there.
pub(crate) fn blank_wide_before(buf: &mut Buffer, rect: Rect) {
    let Some(x) = rect.x.checked_sub(1) else {
        return;
    };
    for y in rect.top()..rect.bottom() {
        if let Some(cell) = buf.cell_mut((x, y))
            && width(cell.symbol()) > 1
        {
            cell.set_symbol(" ");
        }
    }
}

/// `text` in lines of at most `max` columns, broken at its spaces; a word wider than a line
/// is cut. No line for an empty text.
pub(crate) fn wrap(text: &str, max: u16) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    if max == 0 {
        return lines;
    }
    for word in text.split_whitespace() {
        if let Some(last) = lines.last_mut()
            && width(last) + 1 + width(word) <= max
        {
            last.push(' ');
            last.push_str(word);
            continue;
        }
        let mut line = String::new();
        for c in word.chars() {
            let mut next = line.clone();
            next.push(c);
            if width(&next) > max && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line.push(c);
            } else {
                line = next;
            }
        }
        lines.push(line);
    }
    lines
}

/// A colour under the backdrop: each channel times 105 / 255, rounded to the nearest value
/// (no channel lands on a half), as OpenCode's backdrop comes out.
pub(crate) fn dim(rgb: Rgb) -> Rgb {
    let channel = |v: u8| u8::try_from((u16::from(v) * DIM + 127) / 255).unwrap_or(0);
    (channel(rgb.0), channel(rgb.1), channel(rgb.2))
}

/// The backdrop: darkens every cell of `buf` outside `keep`, the dialog's rect. A cell's
/// foreground, background and underline colours become their RGB values ([`Outer::resolve`],
/// so a default, an indexed and a 256-colour one too) through [`dim`]; a reversed cell stays
/// reversed, with both of its colours darkened. A cell with the default background gets an
/// explicit one. A cell that holds an image placeholder has the image's id in its
/// foreground: only its background is darkened.
pub(crate) fn darken(buf: &mut Buffer, outer: &Outer, keep: Rect) {
    let area = buf.area;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if keep.contains(Position::new(x, y)) {
                continue;
            }
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            cell.bg = convert::rgb(dim(outer.resolve_bg(cell.bg)));
            if cell.symbol().starts_with(PLACEHOLDER) {
                continue;
            }
            cell.fg = convert::rgb(dim(outer.resolve(cell.fg)));
            // An underline with no colour of its own follows the foreground.
            if cell.underline_color != default_color() {
                cell.underline_color = convert::rgb(dim(outer.resolve(cell.underline_color)));
            }
        }
    }
}

/// The tint of an icon's image drawn in `style` under the backdrop: the colour its glyph
/// would show (the background of a reversed cell), from `outer`, darkened. The backdrop
/// cannot darken an image, so the icon is drawn as the image of this colour.
pub(crate) fn dimmed_tint(outer: &Outer, style: Style) -> Rgb {
    let reversed = style.add_modifier.contains(Modifier::REVERSED)
        && !style.sub_modifier.contains(Modifier::REVERSED);
    dim(if reversed {
        outer.resolve_bg(style.bg.unwrap_or_default())
    } else {
        outer.resolve(style.fg.unwrap_or_default())
    })
}

#[cfg(test)]
#[path = "dialog_kit_tests.rs"]
mod tests;
