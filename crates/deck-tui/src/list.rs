//! The list kit: a dialog of the dialog kit ([`crate::dialog`]) whose body is a list. Its
//! header is a search field or a plain title, its rows have an optional icon or mark before
//! their label and a muted detail at the right, its groups have muted bold headings, the
//! selected row is the lighter one with the accent bar, and its actions are in the band.
//!
//! [`Items`] is what a list shows, [`Cursor`] which row is selected and how far the list is
//! scrolled, and [`Layout`] where the dialog is on screen: a draw and a hit test take the same
//! three, so they agree, and the two looks share every cell. The positions are those of the
//! spec's reference (`scr_sessions`, `scr_restore`, `scr_palette` and `scr_newdialog` in
//! `docs/specs/2026-12-06-uniform-tui/reference/mock.py`).

use deck_core::icons::Icon;
use deck_core::keys::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};

use crate::app::App;
use crate::dialog::{Frame, Width};
use crate::draw::{color, selection, truncate, width};
use crate::modal::Editor;
use crate::sidebar::{ICON_CELLS, icon_slot};
use crate::surface::Shade;

/// Rows of a list dialog around its list: the three above the body and the band's three.
const CHROME: u16 = 6;
/// Rows of a list dialog with no action band around its list: the three above the body and
/// the blank one under it.
const BARE_CHROME: u16 = 4;
/// Rows left free under a list dialog that has more lines than it shows.
const BOTTOM: u16 = 2;
/// Lines a list shows at least, when it has them and the window has the rows: a short
/// window gives up the dialog's place a quarter of the way down before it gives up these.
const MIN_SHOWN: u16 = 3;
/// Lines the wheel scrolls a notch.
const WHEEL: isize = 3;
/// Columns between a cut label and the detail at its right.
const DETAIL_GAP: u16 = 2;
/// Columns a row's mark is before the text column.
const MARK_BACK: u16 = 2;

/// What comes before a row's label.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Lead {
    /// Nothing: the label starts at the dialog's text column.
    #[default]
    None,
    /// The columns of an icon, blank: the label is under the name of a heading with an icon.
    Indent,
    /// An icon (two cells and a space).
    Icon(Icon),
}

impl Lead {
    /// The columns it takes before the label.
    pub(crate) fn cols(self) -> u16 {
        match self {
            Self::None => 0,
            Self::Indent | Self::Icon(_) => ICON_CELLS + 1,
        }
    }
}

/// A row of a list: what the selection moves over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub lead: Lead,
    /// A mark in `accent`, two columns before the text column.
    pub mark: Option<&'static str>,
    pub label: String,
    /// Right-aligned in `muted`; empty for none.
    pub detail: String,
}

/// The heading of a group.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Heading {
    pub icon: Option<Icon>,
    pub name: String,
    /// The number after the name.
    pub count: Option<usize>,
}

/// The colour of a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Muted,
    Warning,
}

/// A line of text that is not a row: `loading…`, an error, the line of an empty list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Note {
    pub text: String,
    pub tone: Tone,
    /// Under the name of a heading with an icon, like [`Lead::Indent`].
    pub indent: bool,
}

/// One line of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Blank,
    Heading(Heading),
    Row(Row),
    /// A row the selection skips, all of it in `muted`: a fixed key of the command palette.
    Fixed(Row),
    Note(Note),
}

/// What a list shows: its lines, top to bottom.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Items {
    lines: Vec<Line>,
}

impl Items {
    /// Starts a group: its heading, after one blank line unless it is the first line.
    pub(crate) fn heading(&mut self, heading: Heading) {
        if !self.lines.is_empty() {
            self.lines.push(Line::Blank);
        }
        self.lines.push(Line::Heading(heading));
    }

    pub(crate) fn row(&mut self, row: Row) {
        self.lines.push(Line::Row(row));
    }

    /// A line drawn like a row, its label and detail in `muted`, that is not a row: the
    /// selection skips it and the mouse does nothing on it.
    pub(crate) fn fixed(&mut self, row: Row) {
        self.lines.push(Line::Fixed(row));
    }

    pub(crate) fn note(&mut self, text: &str, tone: Tone, indent: bool) {
        self.lines.push(Line::Note(Note {
            text: text.to_string(),
            tone,
            indent,
        }));
    }

    /// These items, or the one muted line `text` when there is none.
    pub(crate) fn or_empty(mut self, text: &str) -> Self {
        if self.lines.is_empty() {
            self.note(text, Tone::Muted, false);
        }
        self
    }

    /// Each line as text, for tests: a heading `# name`, a row `label | detail`, a fixed row
    /// `~ label | detail`, a note `(text)` and a blank line empty.
    #[cfg(test)]
    pub(crate) fn outline(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| match line {
                Line::Blank => String::new(),
                Line::Heading(h) => format!("# {}", h.name),
                Line::Row(r) => format!("{} | {}", r.label, r.detail),
                Line::Fixed(r) => format!("~ {} | {}", r.label, r.detail),
                Line::Note(n) => format!("({})", n.text),
            })
            .collect()
    }

    /// The lines of the list.
    pub(crate) fn len(&self) -> usize {
        self.lines.len()
    }

    /// The rows of the list.
    pub(crate) fn rows(&self) -> usize {
        self.lines.iter().filter(|l| is_row(l)).count()
    }

    /// The line of row `row`.
    pub(crate) fn line_of(&self, row: usize) -> Option<usize> {
        self.lines
            .iter()
            .enumerate()
            .filter(|(_, l)| is_row(l))
            .nth(row)
            .map(|(line, _)| line)
    }

    /// The row on line `line`, when that line is a row.
    fn row_at(&self, line: usize) -> Option<usize> {
        let before = self.lines.get(..line)?;
        self.lines
            .get(line)
            .filter(|l| is_row(l))
            .map(|_| before.iter().filter(|l| is_row(l)).count())
    }

    /// The first row of each group that has one, top to bottom. Rows before the first
    /// heading are a group.
    pub(crate) fn groups(&self) -> Vec<usize> {
        let mut starts = Vec::new();
        let (mut row, mut fresh) = (0, true);
        for line in &self.lines {
            match line {
                Line::Heading(_) => fresh = true,
                Line::Row(_) => {
                    if std::mem::take(&mut fresh) {
                        starts.push(row);
                    }
                    row += 1;
                }
                Line::Blank | Line::Fixed(_) | Line::Note(_) => {}
            }
        }
        starts
    }
}

fn is_row(line: &Line) -> bool {
    matches!(line, Line::Row(_))
}

/// Which row of a list is selected and how far the list is scrolled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    /// The selected row, among the rows.
    pub selected: usize,
    /// The first line shown.
    pub offset: usize,
}

impl Cursor {
    /// Moves the selection over `rows` rows for a key of the list; false for any other key.
    /// `Up`, `Down`, `Ctrl+p` and `Ctrl+n` step and wrap at the ends; `PageUp` and
    /// `PageDown` move `page` rows and stop at the ends; `Home` and `End` go to them, and
    /// `Home` scrolls the list back to its top.
    pub(crate) fn key(&mut self, rows: usize, key: &KeyEvent, page: usize) -> bool {
        let ctrl = key.mods.ctrl && !key.mods.alt;
        let page = isize::try_from(page.max(1)).unwrap_or(1);
        match key.code {
            KeyCode::Up => self.step(rows, false),
            KeyCode::Down => self.step(rows, true),
            KeyCode::Char('p') if ctrl => self.step(rows, false),
            KeyCode::Char('n') if ctrl => self.step(rows, true),
            KeyCode::PageUp => self.jump(rows, -page),
            KeyCode::PageDown => self.jump(rows, page),
            KeyCode::Home => {
                // The list scrolls back to where it opens.
                self.selected = 0;
                self.offset = 0;
            }
            KeyCode::End => self.selected = rows.saturating_sub(1),
            _ => return false,
        }
        true
    }

    /// One row down or up, around the ends.
    fn step(&mut self, rows: usize, down: bool) {
        let Some(last) = rows.checked_sub(1) else {
            self.selected = 0;
            return;
        };
        let at = self.selected.min(last);
        self.selected = match (down, at) {
            (true, at) if at == last => 0,
            (true, at) => at + 1,
            (false, 0) => last,
            (false, at) => at - 1,
        };
    }

    /// `delta` rows down, stopping at the ends.
    fn jump(&mut self, rows: usize, delta: isize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(rows.saturating_sub(1));
    }

    /// Moves the selection to the first row of the next group that has rows, or of the one
    /// before when `back`, around the ends.
    pub(crate) fn group(&mut self, items: &Items, back: bool) {
        let starts = items.groups();
        let count = starts.len();
        if count == 0 {
            return;
        }
        let at = starts
            .iter()
            .rposition(|start| *start <= self.selected)
            .unwrap_or(0);
        let to = if back { at + count - 1 } else { at + 1 } % count;
        if let Some(start) = starts.get(to) {
            self.selected = *start;
        }
    }

    /// Scrolls the least that shows the selected row in a list of `shown` lines. A row that
    /// comes to the top of the list brings its group's heading with it, and a heading never
    /// shows as the last line without its first row (see [`Self::settle`]).
    pub(crate) fn fit(&mut self, items: &Items, shown: usize) {
        let shown = shown.max(1);
        let before = self.offset;
        let line = items.line_of(self.selected);
        // A list at its top, as it opens, or at its end stays there while it shows the
        // selection: `Home` and the last row bring the whole of the list's first or last
        // lines into view.
        let at_edge = before == 0 || before == items.len().saturating_sub(shown);
        if at_edge && line.is_some_and(|line| (before..before + shown).contains(&line)) {
            return;
        }
        if let Some(line) = line {
            if line < self.offset {
                self.offset = line;
            } else if line >= self.offset + shown {
                self.offset = line + 1 - shown;
            }
        }
        self.settle(items, shown, line, self.offset > before);
    }

    /// Whether the selected row is among the `shown` lines on screen; true without one.
    pub(crate) fn in_view(&self, items: &Items, shown: usize) -> bool {
        items
            .line_of(self.selected)
            .is_none_or(|line| (self.offset..self.offset + shown.max(1)).contains(&line))
    }

    /// Scrolls `delta` lines down, as far as the list goes. The selection stays where it is.
    /// A group's first row never comes to the top without its heading, and a heading never
    /// shows as the last line without its first row (see [`Self::settle`]).
    pub(crate) fn scroll(&mut self, items: &Items, shown: usize, delta: isize) {
        self.offset = self.offset.saturating_add_signed(delta);
        self.settle(items, shown, None, delta > 0);
    }

    /// Moves the offset, clamped to the list, to the nearest one at which no group is cut
    /// from its heading ([`edges_whole`]) and line `keep` shows: first the offset itself,
    /// then one line up (which brings a heading over its first row, and takes a heading off
    /// the bottom), then further in the direction the list moved (`down`), then the other
    /// way. Without such an offset it stays clamped where it is.
    fn settle(&mut self, items: &Items, shown: usize, keep: Option<usize>, down: bool) {
        let shown = shown.max(1);
        let last = items.len().saturating_sub(shown);
        let want = self.offset.min(last);
        self.offset = want;
        let fits = |offset: &usize| {
            edges_whole(items, *offset, shown)
                && keep.is_none_or(|line| (*offset..*offset + shown).contains(&line))
        };
        let first = [Some(want), want.checked_sub(1)].into_iter().flatten();
        let below = want + 1..=last;
        let above = (0..want).rev();
        let found = if down {
            first.chain(below).chain(above).find(fits)
        } else {
            first.chain(above).chain(below).find(fits)
        };
        if let Some(offset) = found {
            self.offset = offset;
        }
    }
}

/// Whether a list of `shown` lines from line `offset` keeps its groups whole at its edges:
/// its top line is not a group's first row or note without the heading above it, and its
/// last line is not a heading whose first line is under the list. Always true for a list
/// of one line.
fn edges_whole(items: &Items, offset: usize, shown: usize) -> bool {
    if shown < 2 {
        return true;
    }
    let line = |at: usize| items.lines.get(at);
    let cut_top = matches!(
        line(offset),
        Some(Line::Row(_) | Line::Fixed(_) | Line::Note(_))
    ) && offset
        .checked_sub(1)
        .is_some_and(|above| matches!(line(above), Some(Line::Heading(_))));
    let bottom = offset + shown - 1;
    let cut_bottom = matches!(line(bottom), Some(Line::Heading(_))) && line(bottom + 1).is_some();
    !cut_top && !cut_bottom
}

/// What a cell of the window is on, while a list dialog is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Outside,
    /// The dialog, on nothing of the kinds below.
    Inside,
    /// `esc` in the header.
    Esc,
    /// An action of the band.
    Action(usize),
    /// A row.
    Row(usize),
    /// A heading: the first row of its group.
    Group(usize),
    /// The list, on a line that is neither.
    List,
}

/// What a mouse event asks of a list dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gesture {
    None,
    /// A press outside the dialog, or a click on `esc`: close it.
    Close,
    /// The pointer is on a row: select it.
    Hover(usize),
    /// A click on a row: select it and do what `Enter` does.
    Press(usize),
    /// A click on a heading: select the first row of its group.
    Group(usize),
    /// A click on an action of the band.
    Action(usize),
    /// The wheel over the list: scroll this many lines down.
    Scroll(isize),
}

/// A list dialog as it is on screen: a `large` dialog with the action band whose body is the
/// lines the list shows and one blank row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Layout {
    pub frame: Frame,
    shown: u16,
}

impl Layout {
    /// The dialog of a list of `lines` lines in `window`. The list shows the lines it has,
    /// as long as the dialog ends two rows above the window's last one; beyond that it
    /// scrolls. A window too short for three lines under the dialog's top moves the dialog
    /// up, and one of 7 rows has no blank row between the list and the band. The dialog is
    /// placed for `natural` lines (the list without its filter, see [`Frame::placed`]), so a
    /// tall list is vertically centred and a filter never moves its top. `None` in a window
    /// too small for the frame (under 20 columns or 7 rows).
    pub(crate) fn new(window: (u16, u16), lines: usize, natural: usize) -> Option<Self> {
        let rows = window.1;
        let pad = u16::from(rows > CHROME + 1);
        let room = rows.saturating_sub(CHROME + pad);
        let most = rows
            .saturating_sub(Frame::top(rows) + BOTTOM + CHROME + pad)
            .max(MIN_SHOWN)
            .min(room);
        let shown = u16::try_from(lines).unwrap_or(u16::MAX).min(most).max(1);
        let natural = u16::try_from(natural).unwrap_or(u16::MAX).min(most).max(1);
        let frame = Frame::placed(window, Width::Large, shown + pad, true, natural + pad)?;
        Some(Self { frame, shown })
    }

    /// A list dialog of `width` with no action band, whose list of `lines` lines shows them
    /// as long as the dialog ends two rows above the window's last one and scrolls beyond
    /// that, as in [`Self::new`], with the frame's blank row under it, placed for `natural`
    /// lines as there. `None` in a window too small for the frame.
    pub(crate) fn scrolling(
        window: (u16, u16),
        width: Width,
        lines: usize,
        natural: usize,
    ) -> Option<Self> {
        let rows = window.1;
        let room = rows.saturating_sub(BARE_CHROME);
        let most = rows
            .saturating_sub(Frame::top(rows) + BOTTOM + BARE_CHROME)
            .max(MIN_SHOWN)
            .min(room);
        let shown = u16::try_from(lines).unwrap_or(u16::MAX).min(most).max(1);
        let natural = u16::try_from(natural).unwrap_or(u16::MAX).min(most).max(1);
        let frame = Frame::placed(window, width, shown, false, natural)?;
        Some(Self { frame, shown })
    }

    /// A list dialog of `width` with no action band, whose list shows all of its `lines` and
    /// one blank row under them. `None` in a window too small for it.
    pub(crate) fn fixed(window: (u16, u16), width: Width, lines: u16) -> Option<Self> {
        let frame = Frame::new(window, width, lines, false)?;
        Some(Self {
            frame,
            shown: lines,
        })
    }

    /// The lines of the list on screen.
    pub(crate) fn shown(&self) -> usize {
        usize::from(self.shown)
    }

    /// The cells of the list: its lines, across the dialog's width in both looks.
    pub(crate) fn list(&self) -> Rect {
        let rect = self.frame.rect;
        Rect::new(rect.x, self.frame.body_y(), rect.width, self.shown)
    }

    /// What the cell `at`, a column and a row, is on, for a list scrolled to `offset` with
    /// `actions` in its band.
    pub(crate) fn hit(
        &self,
        items: &Items,
        offset: usize,
        actions: &[(&str, &str)],
        at: (u16, u16),
    ) -> Hit {
        let cell = Position::from(at);
        if !self.frame.rect.contains(cell) {
            return Hit::Outside;
        }
        if self.frame.esc().contains(cell) {
            return Hit::Esc;
        }
        if let Some(action) = self.frame.action_at(actions, at) {
            return Hit::Action(action);
        }
        let list = self.list();
        if !list.contains(cell) {
            return Hit::Inside;
        }
        let line = offset + usize::from(at.1 - list.y);
        let row = match items.lines.get(line) {
            Some(Line::Row(_)) => items.row_at(line).map(Hit::Row),
            Some(Line::Heading(_)) => items.row_at(line + 1).map(Hit::Group),
            _ => None,
        };
        row.unwrap_or(Hit::List)
    }

    /// What a mouse event asks for. The pointer on a row selects it; a left click on a row
    /// presses it, on a heading selects its group's first row, on an action runs it and on
    /// `esc` closes; any press outside the dialog closes; the wheel over the list scrolls
    /// it three lines a notch. Nothing else does anything.
    pub(crate) fn gesture(
        &self,
        items: &Items,
        offset: usize,
        actions: &[(&str, &str)],
        event: &ct::MouseEvent,
    ) -> Gesture {
        let hit = self.hit(items, offset, actions, (event.column, event.row));
        let on_list = matches!(hit, Hit::Row(_) | Hit::Group(_) | Hit::List);
        match (event.kind, hit) {
            (ct::MouseEventKind::Moved, Hit::Row(row)) => Gesture::Hover(row),
            (ct::MouseEventKind::Down(_), Hit::Outside) => Gesture::Close,
            (ct::MouseEventKind::Down(ct::MouseButton::Left), hit) => match hit {
                Hit::Esc => Gesture::Close,
                Hit::Row(row) => Gesture::Press(row),
                Hit::Group(row) => Gesture::Group(row),
                Hit::Action(action) => Gesture::Action(action),
                Hit::Outside | Hit::Inside | Hit::List => Gesture::None,
            },
            (ct::MouseEventKind::ScrollUp, _) if on_list => Gesture::Scroll(-WHEEL),
            (ct::MouseEventKind::ScrollDown, _) if on_list => Gesture::Scroll(WHEEL),
            _ => Gesture::None,
        }
    }
}

/// What is at the left of a list dialog's header.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Header<'a> {
    /// A search field: `placeholder` while `query` is empty.
    Search {
        placeholder: &'a str,
        query: &'a Editor,
    },
    /// A title, as on every other dialog.
    Title(&'a str),
}

/// A list dialog to draw.
#[derive(Debug, Clone, Copy)]
pub(crate) struct View<'a> {
    pub header: Header<'a>,
    pub items: &'a Items,
    pub cursor: Cursor,
    /// The band's actions, each a label and its key: the first at the left, the others at
    /// the right.
    pub actions: &'a [(&'a str, &'a str)],
    /// The dialog is the topmost one: only then does the action under the pointer light up.
    pub top: bool,
}

/// `text` in `style` from column `x` of row `y`, cut with `…` at column `end`. Returns the
/// column after it.
fn put(buf: &mut Buffer, x: u16, y: u16, end: u16, text: &str, style: Style) -> u16 {
    let room = end.saturating_sub(x);
    let (next, _) = buf.set_stringn(x, y, truncate(text, room), usize::from(room), style);
    next
}

/// Draws a list dialog over what is on screen: the frame, the header, the lines the list
/// shows and the band. A heading is its icon, its name bold and its count, in `muted`. A row
/// is its mark in `accent`, its icon, its label in the text colour and its detail in `muted`
/// at the text's right edge, the label cut two columns before it. The selected row is
/// [`crate::surface::Surface::selected_row`] across the dialog ([`crate::dialog::Kit::row`]):
/// the `selected` shade with the bar, or in the bordered look the reversed band, in whose
/// colours all of the row's text is.
pub(crate) fn draw(buf: &mut Buffer, app: &App, layout: &Layout, view: &View<'_>) {
    let kit = app.dialog_kit();
    let surface = app.surface();
    let frame = &layout.frame;
    kit.frame(buf, frame);
    match view.header {
        Header::Search { placeholder, query } => kit.search(buf, frame, placeholder, query),
        Header::Title(title) => kit.header(buf, frame, title),
    }
    let base = kit.base();
    let muted = base.fg(kit.muted());
    let left = frame.text_x();
    let right = left + frame.text_width();
    let icon_cols = usize::from(ICON_CELLS);
    let offset = view.cursor.offset;
    let lines = &view.items.lines;
    let mut row = lines.iter().take(offset).filter(|l| is_row(l)).count();
    let list = layout.list();
    for (y, line) in (list.top()..list.bottom()).zip(lines.iter().skip(offset)) {
        match line {
            Line::Blank => {}
            Line::Heading(heading) => {
                let mut x = left;
                if let Some(icon) = heading.icon {
                    let (slot, style) = icon_slot(app, icon, muted);
                    buf.set_stringn(x, y, slot, icon_cols, style);
                    x += ICON_CELLS + 1;
                }
                let bold = muted.add_modifier(Modifier::BOLD);
                let after = put(buf, x, y, right, &heading.name, bold);
                if let Some(count) = heading.count {
                    put(buf, after + 1, y, right, &count.to_string(), muted);
                }
            }
            Line::Fixed(item) => {
                let x = left + item.lead.cols();
                let detail = truncate(&item.detail, right.saturating_sub(x));
                let end = if detail.is_empty() {
                    right
                } else {
                    let at = right.saturating_sub(width(&detail));
                    put(buf, at, y, right, &detail, muted);
                    at.saturating_sub(DETAIL_GAP)
                };
                put(buf, x, y, end, &item.label, muted);
            }
            Line::Note(note) => {
                let style = match note.tone {
                    Tone::Muted => muted,
                    Tone::Warning => base.fg(color(app.theme.warning)),
                };
                let x = left + if note.indent { ICON_CELLS + 1 } else { 0 };
                put(buf, x, y, right, &note.text, style);
            }
            Line::Row(item) => {
                let selected = row == view.cursor.selected;
                row += 1;
                let style = match (selected, surface.filled) {
                    (false, _) => base,
                    (true, true) => base.bg(surface.shade(Shade::Selected)),
                    (true, false) => selection(&app.theme, base),
                };
                if selected {
                    surface.selected_row(buf, kit.row(frame, y));
                }
                // On the bordered look's band a colour of its own would show as a block.
                let banded = selected && !surface.filled;
                let tint = |color| if banded { style } else { style.fg(color) };
                if let Some(mark) = item.mark {
                    let x = left.saturating_sub(MARK_BACK);
                    put(buf, x, y, left, mark, tint(surface.accent()));
                }
                if let Lead::Icon(icon) = item.lead {
                    let (slot, slot_style) = icon_slot(app, icon, style);
                    buf.set_stringn(left, y, slot, icon_cols, slot_style);
                }
                let x = left + item.lead.cols();
                let detail = truncate(&item.detail, right.saturating_sub(x));
                let end = if detail.is_empty() {
                    right
                } else {
                    let at = right.saturating_sub(width(&detail));
                    put(buf, at, y, right, &detail, tint(kit.muted()));
                    at.saturating_sub(DETAIL_GAP)
                };
                put(buf, x, y, end, &item.label, style);
            }
        }
    }
    let pointer = if view.top { app.pointer } else { None };
    kit.band(buf, frame, view.actions, pointer);
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
