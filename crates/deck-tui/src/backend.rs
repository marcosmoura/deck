//! deck's own ratatui `Backend`: crossterm's writes a plain `4` for an underline and resets
//! after it, so it cannot draw curly, double, dotted and dashed underlines.
//!
//! A ratatui `Cell` has no field for the underline kind, so the kind travels in the cell's
//! modifier, in bits deck never uses otherwise (blink is a non-goal): the `UNDERLINED` bit says
//! there is an underline, and [`KIND_BITS`] hold its kind (see [`kind_bits`]). `Buffer::diff`
//! compares whole cells, so a change of kind alone redraws the cell. [`DeckBackend::draw`]
//! writes the kind as `4:n` after the other attributes.
//!
//! A program's link travels the same way: [`LINK_BITS`] hold a 6-bit code (0 for no link, else
//! 1 to 63 from the link's id), so a change of link alone redraws the cell, and the URI and id
//! come from the draw's [`LinkTable`] by the cell's position. [`DeckBackend::draw`] writes them
//! as OSC 8.

use std::io::{self, Write};

use ratatui::backend::{Backend, ClearType, IntoCrossterm, WindowSize};
use ratatui::buffer::Cell;
use ratatui::crossterm::cursor::{Hide, MoveTo, Show};
use ratatui::crossterm::style::{
    Attribute, Colors, Print, SetAttribute, SetBackgroundColor, SetColors, SetForegroundColor,
    SetUnderlineColor,
};
use ratatui::crossterm::terminal::{self, Clear};
use ratatui::crossterm::{execute, queue};
use ratatui::layout::{Position, Size};
use ratatui::style::{Color, Modifier};

use deck_core::protocol::Underline;

use crate::links::{Link, LinkTable, SharedLinks};

/// The bits of a cell's modifier that carry the underline kind: the two blink bits and the
/// first bit ratatui leaves unused.
const KIND_SLOW: Modifier = Modifier::SLOW_BLINK;
const KIND_RAPID: Modifier = Modifier::RAPID_BLINK;
const KIND_HIGH: Modifier = Modifier::from_bits_retain(1 << 9);
pub const KIND_BITS: Modifier = Modifier::from_bits_retain(
    Modifier::SLOW_BLINK.bits() | Modifier::RAPID_BLINK.bits() | (1 << 9),
);

/// The bits of a cell's modifier that carry its link code (bits 10 to 15, which ratatui leaves
/// unused). Only [`with_link_code`] writes them.
pub const LINK_BITS: Modifier = Modifier::from_bits_retain(0b11_1111 << LINK_SHIFT);
const LINK_SHIFT: u16 = 10;

/// `modifier` with link code `code` (0 to 63; 0: no link) in its [`LINK_BITS`].
pub fn with_link_code(modifier: Modifier, code: u8) -> Modifier {
    let bits = (u16::from(code) & 0b11_1111) << LINK_SHIFT;
    (modifier - LINK_BITS) | Modifier::from_bits_retain(bits)
}

/// The link code a modifier carries; 0 for none.
pub fn link_code(modifier: Modifier) -> u8 {
    u8::try_from((modifier & LINK_BITS).bits() >> LINK_SHIFT).unwrap_or(0)
}

/// The modifier of a cell with this underline: empty without one, else `UNDERLINED` and the
/// kind. A single underline is kind 0, so it is plain `UNDERLINED`.
pub fn modifier_of(kind: Underline) -> Modifier {
    let (code, high) = match kind {
        Underline::None => return Modifier::empty(),
        Underline::Single => (0, false),
        Underline::Double => (1, false),
        Underline::Curly => (2, false),
        Underline::Dotted => (3, false),
        Underline::Dashed => (4, true),
    };
    let mut out = Modifier::UNDERLINED;
    if code & 1 != 0 {
        out |= KIND_SLOW;
    }
    if code & 2 != 0 {
        out |= KIND_RAPID;
    }
    if high {
        out |= KIND_HIGH;
    }
    out
}

/// The underline a modifier carries.
pub fn kind_bits(modifier: Modifier) -> Underline {
    if !modifier.contains(Modifier::UNDERLINED) {
        return Underline::None;
    }
    let slow = modifier.contains(KIND_SLOW);
    let rapid = modifier.contains(KIND_RAPID);
    match (modifier.contains(KIND_HIGH), rapid, slow) {
        (true, ..) => Underline::Dashed,
        (false, true, true) => Underline::Dotted,
        (false, true, false) => Underline::Curly,
        (false, false, true) => Underline::Double,
        (false, false, false) => Underline::Single,
    }
}

/// The `SGR 4` sub-parameter of an underline kind.
fn sub_parameter(kind: Underline) -> u8 {
    match kind {
        Underline::None => 0,
        Underline::Single => 1,
        Underline::Double => 2,
        Underline::Curly => 3,
        Underline::Dotted => 4,
        Underline::Dashed => 5,
    }
}

/// A [`Backend`] that writes with crossterm, and the underline kind as `4:n`.
#[derive(Debug)]
pub struct DeckBackend<W: Write> {
    writer: W,
    /// Whether a `draw` since the last `take_wrote_cells` had cells to write.
    wrote_cells: bool,
    /// The links of the draw being written; `None`: no cell has a link.
    links: Option<SharedLinks>,
}

impl<W: Write> DeckBackend<W> {
    pub const fn new(writer: W) -> Self {
        Self {
            writer,
            wrote_cells: false,
            links: None,
        }
    }

    /// The backend reads the links of each draw from `links`, which the draw code fills.
    pub fn with_links(mut self, links: SharedLinks) -> Self {
        self.links = Some(links);
        self
    }

    /// Whether a draw wrote any cell since the last call; a draw of nothing writes none.
    pub fn take_wrote_cells(&mut self) -> bool {
        std::mem::take(&mut self.wrote_cells)
    }

    /// What was written so far.
    #[cfg(test)]
    pub fn writer(&self) -> &W {
        &self.writer
    }
}

impl<W: Write> Write for DeckBackend<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

/// Writes what changes between two modifiers: the attributes, without the underline.
fn queue_modifier_diff(w: &mut impl Write, from: Modifier, to: Modifier) -> io::Result<()> {
    let strip = |m: Modifier| m - Modifier::UNDERLINED - KIND_BITS - LINK_BITS;
    let (from, to) = (strip(from), strip(to));
    let removed = from - to;
    if removed.contains(Modifier::REVERSED) {
        queue!(w, SetAttribute(Attribute::NoReverse))?;
    }
    // Bold and dim are both reset by the normal intensity, so what stays is set again.
    let reset_intensity = removed.intersects(Modifier::BOLD | Modifier::DIM);
    if reset_intensity {
        queue!(w, SetAttribute(Attribute::NormalIntensity))?;
        if to.contains(Modifier::DIM) {
            queue!(w, SetAttribute(Attribute::Dim))?;
        }
        if to.contains(Modifier::BOLD) {
            queue!(w, SetAttribute(Attribute::Bold))?;
        }
    }
    if removed.contains(Modifier::ITALIC) {
        queue!(w, SetAttribute(Attribute::NoItalic))?;
    }
    if removed.contains(Modifier::CROSSED_OUT) {
        queue!(w, SetAttribute(Attribute::NotCrossedOut))?;
    }
    if removed.contains(Modifier::HIDDEN) {
        queue!(w, SetAttribute(Attribute::NoHidden))?;
    }
    let added = to - from;
    if added.contains(Modifier::REVERSED) {
        queue!(w, SetAttribute(Attribute::Reverse))?;
    }
    if added.contains(Modifier::BOLD) && !reset_intensity {
        queue!(w, SetAttribute(Attribute::Bold))?;
    }
    if added.contains(Modifier::ITALIC) {
        queue!(w, SetAttribute(Attribute::Italic))?;
    }
    if added.contains(Modifier::DIM) && !reset_intensity {
        queue!(w, SetAttribute(Attribute::Dim))?;
    }
    if added.contains(Modifier::CROSSED_OUT) {
        queue!(w, SetAttribute(Attribute::CrossedOut))?;
    }
    if added.contains(Modifier::HIDDEN) {
        queue!(w, SetAttribute(Attribute::Hidden))?;
    }
    Ok(())
}

/// Writes the change of underline kind: `24` to remove it, plain `4` for a single underline
/// and `4:n` for the others.
fn queue_underline(w: &mut impl Write, from: Underline, to: Underline) -> io::Result<()> {
    if from == to {
        return Ok(());
    }
    match to {
        Underline::None => queue!(w, SetAttribute(Attribute::NoUnderline)),
        Underline::Single => queue!(w, SetAttribute(Attribute::Underlined)),
        other => queue!(w, Print(format!("\x1b[4:{}m", sub_parameter(other)))),
    }
}

/// The link of a written cell: by its position in the table, when its modifier has a code.
fn link_of<'t>(table: Option<&'t LinkTable>, x: u16, y: u16, cell: &Cell) -> Option<&'t Link> {
    if link_code(cell.modifier) == 0 {
        return None;
    }
    table?.get(x, y)
}

impl<W: Write> Backend for DeckBackend<W> {
    type Error = io::Error;

    fn draw<'a, I>(&mut self, content: I) -> io::Result<()>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        let links = self.links.clone();
        let table = links.as_ref().map(|l| l.borrow());
        let table = table.as_deref();
        // The id of the link open on the outer terminal.
        let mut open: Option<(&str, &str)> = None;
        let mut fg = Color::Reset;
        let mut bg = Color::Reset;
        let mut underline_color = Color::Reset;
        let mut modifier = Modifier::empty();
        let mut last_pos: Option<Position> = None;
        for (x, y, cell) in content {
            self.wrote_cells = true;
            // Move the cursor unless the previous cell was just before this one.
            if !matches!(last_pos, Some(p) if x == p.x + 1 && y == p.y) {
                queue!(self.writer, MoveTo(x, y))?;
            }
            last_pos = Some(Position { x, y });
            if cell.modifier != modifier {
                queue_modifier_diff(&mut self.writer, modifier, cell.modifier)?;
                queue_underline(
                    &mut self.writer,
                    kind_bits(modifier),
                    kind_bits(cell.modifier),
                )?;
                modifier = cell.modifier;
            }
            if cell.fg != fg || cell.bg != bg {
                queue!(
                    self.writer,
                    SetColors(Colors::new(
                        cell.fg.into_crossterm(),
                        cell.bg.into_crossterm()
                    ))
                )?;
                fg = cell.fg;
                bg = cell.bg;
            }
            // Only an underlined cell has an underline colour to show.
            let wanted = if kind_bits(cell.modifier) == Underline::None {
                Color::Reset
            } else {
                cell.underline_color
            };
            if wanted != underline_color {
                queue!(self.writer, SetUnderlineColor(wanted.into_crossterm()))?;
                underline_color = wanted;
            }
            let link = link_of(table, x, y, cell).map(|l| (l.id.as_str(), l.uri.as_str()));
            if link != open {
                match link {
                    Some((id, uri)) => write!(self.writer, "\x1b]8;id={id};{uri}\x1b\\")?,
                    None => self.writer.write_all(b"\x1b]8;;\x1b\\")?,
                }
                open = link;
            }
            queue!(self.writer, Print(cell.symbol()))?;
        }
        if open.is_some() {
            self.writer.write_all(b"\x1b]8;;\x1b\\")?;
        }
        queue!(
            self.writer,
            SetForegroundColor(Color::Reset.into_crossterm()),
            SetBackgroundColor(Color::Reset.into_crossterm()),
            SetUnderlineColor(Color::Reset.into_crossterm()),
            SetAttribute(Attribute::Reset),
        )
    }

    fn hide_cursor(&mut self) -> io::Result<()> {
        execute!(self.writer, Hide)
    }

    fn show_cursor(&mut self) -> io::Result<()> {
        execute!(self.writer, Show)
    }

    fn get_cursor_position(&mut self) -> io::Result<Position> {
        ratatui::crossterm::cursor::position()
            .map(|(x, y)| Position { x, y })
            .map_err(io::Error::other)
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> io::Result<()> {
        let Position { x, y } = position.into();
        execute!(self.writer, MoveTo(x, y))
    }

    fn clear(&mut self) -> io::Result<()> {
        self.clear_region(ClearType::All)
    }

    fn clear_region(&mut self, clear_type: ClearType) -> io::Result<()> {
        execute!(
            self.writer,
            Clear(match clear_type {
                ClearType::All => terminal::ClearType::All,
                ClearType::AfterCursor => terminal::ClearType::FromCursorDown,
                ClearType::BeforeCursor => terminal::ClearType::FromCursorUp,
                ClearType::CurrentLine => terminal::ClearType::CurrentLine,
                ClearType::UntilNewLine => terminal::ClearType::UntilNewLine,
            })
        )
    }

    fn append_lines(&mut self, n: u16) -> io::Result<()> {
        for _ in 0..n {
            queue!(self.writer, Print("\n"))?;
        }
        self.writer.flush()
    }

    fn size(&self) -> io::Result<Size> {
        let (width, height) = terminal::size()?;
        Ok(Size { width, height })
    }

    fn window_size(&mut self) -> io::Result<WindowSize> {
        let terminal::WindowSize {
            columns,
            rows,
            width,
            height,
        } = terminal::window_size()?;
        Ok(WindowSize {
            columns_rows: Size {
                width: columns,
                height: rows,
            },
            pixels: Size { width, height },
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    const KINDS: [Underline; 6] = [
        Underline::None,
        Underline::Single,
        Underline::Double,
        Underline::Curly,
        Underline::Dotted,
        Underline::Dashed,
    ];

    fn output(cells: &[Cell]) -> String {
        let mut b = DeckBackend::new(Vec::new());
        let content: Vec<(u16, u16, &Cell)> = cells
            .iter()
            .enumerate()
            .map(|(i, c)| (u16::try_from(i).unwrap(), 0, c))
            .collect();
        b.draw(content.into_iter()).unwrap();
        String::from_utf8(b.writer().clone()).unwrap()
    }

    fn cell(kind: Underline, color: Color) -> Cell {
        let mut c = Cell::new("x");
        c.modifier = modifier_of(kind);
        c.underline_color = color;
        c
    }

    #[test]
    fn only_a_draw_with_cells_counts_as_wrote_cells() {
        let mut b = DeckBackend::new(Vec::new());
        b.draw(std::iter::empty()).unwrap();
        assert!(!b.take_wrote_cells());
        let c = Cell::new("x");
        b.draw(std::iter::once((0, 0, &c))).unwrap();
        assert!(b.take_wrote_cells());
        assert!(!b.take_wrote_cells());
    }

    #[test]
    fn the_kind_bit_is_not_a_ratatui_modifier() {
        assert!(!Modifier::all().intersects(KIND_HIGH));
    }

    #[test]
    fn a_colour_without_an_underline_is_not_written() {
        let out = output(&[cell(Underline::None, Color::Rgb(1, 2, 3))]);
        assert!(!out.contains("58;2;1;2;3"), "{out:?}");
    }

    #[test]
    fn every_kind_survives_the_modifier_bits() {
        for kind in KINDS {
            assert_eq!(kind_bits(modifier_of(kind)), kind);
        }
        let all: Vec<Modifier> = KINDS.iter().map(|k| modifier_of(*k)).collect();
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn a_curly_underline_and_its_colour_are_written() {
        let out = output(&[cell(Underline::Curly, Color::Rgb(255, 0, 0))]);
        assert!(out.contains("\x1b[4:3m"), "{out:?}");
        assert!(out.contains("\x1b[58;2;255;0;0m"), "{out:?}");
        assert!(out.ends_with("\x1b[0m"), "{out:?}");
    }

    #[test]
    fn each_kind_is_written_in_its_own_form() {
        let want = [
            (Underline::Single, "\x1b[4mx"),
            (Underline::Double, "\x1b[4:2mx"),
            (Underline::Curly, "\x1b[4:3mx"),
            (Underline::Dotted, "\x1b[4:4mx"),
            (Underline::Dashed, "\x1b[4:5mx"),
        ];
        for (kind, text) in want {
            let out = output(&[cell(kind, Color::Reset)]);
            assert!(out.contains(text), "{kind:?}: {out:?}");
        }
        let out = output(&[
            cell(Underline::Curly, Color::Indexed(9)),
            cell(Underline::None, Color::Reset),
        ]);
        assert!(out.contains("\x1b[58;5;9m"), "{out:?}");
        assert!(out.contains("\x1b[24m"), "{out:?}");
    }

    const CLOSE: &str = "\x1b]8;;\x1b\\";

    /// The colour of the link mark in [`linked_output`].
    const MARK: Color = Color::Rgb(7, 8, 9);

    fn open(link: &Link) -> String {
        format!("\x1b]8;id={};{}\x1b\\", link.id, link.uri)
    }

    /// The bytes for `cells` from column 0 of row 0, each with the link of the same index
    /// (`None`: none); the table holds the links whose cell is not in `missing`.
    fn linked_output(cells: &[(&str, Option<&Link>)], missing: &[u16]) -> String {
        let table = SharedLinks::default();
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 1));
        for (i, (symbol, link)) in cells.iter().enumerate() {
            let x = u16::try_from(i).unwrap();
            buf[(x, 0)].set_symbol(symbol);
            if let Some(link) = link {
                let link = Rc::new((*link).clone());
                table.borrow_mut().propose((x, 0), &link);
            }
        }
        table.borrow_mut().mark(0, &mut buf);
        table.borrow_mut().settle(&mut buf, MARK);
        for x in missing {
            table.borrow_mut().forget(*x, 0);
        }
        let mut b = DeckBackend::new(Vec::new()).with_links(table);
        let content: Vec<(u16, u16, &Cell)> = (0..cells.len())
            .map(|i| {
                let x = u16::try_from(i).unwrap();
                (x, 0, &buf[(x, 0)])
            })
            .collect();
        b.draw(content.into_iter()).unwrap();
        String::from_utf8(b.writer().clone()).unwrap()
    }

    fn link(uri: &str, col: u16) -> Link {
        Link::new(deck_core::model::TerminalId(1), uri, (0, col))
    }

    #[test]
    fn a_linked_cell_is_written_inside_osc_8() {
        let a = link("https://example.com", 0);
        let out = linked_output(&[("a", Some(&a)), ("b", Some(&a))], &[]);
        assert!(out.contains(&format!("{}ab{CLOSE}", open(&a))), "{out:?}");
        assert_eq!(out.matches("\x1b]8;").count(), 2, "{out:?}");
    }

    #[test]
    fn adjacent_links_each_get_their_own_open() {
        let a = link("https://a.example", 0);
        let b = link("file:///etc/hosts", 1);
        let out = linked_output(&[("a", Some(&a)), ("b", Some(&b))], &[]);
        assert!(
            out.contains(&format!("{}a{}b{CLOSE}", open(&a), open(&b))),
            "{out:?}"
        );
    }

    #[test]
    fn plain_text_after_a_link_closes_it() {
        let a = link("https://example.com", 0);
        let out = linked_output(&[("a", Some(&a)), ("b", None), ("c", None)], &[]);
        // The mark goes with the link: `24` and the default underline colour before `b`.
        assert!(
            out.contains(&format!("{}a\x1b[24m\x1b[59m{CLOSE}bc", open(&a))),
            "{out:?}"
        );
        assert_eq!(out.matches(CLOSE).count(), 1, "{out:?}");
    }

    #[test]
    fn a_link_that_ends_the_draw_is_closed() {
        let a = link("https://example.com", 1);
        let out = linked_output(&[("x", None), ("a", Some(&a))], &[]);
        let at = out.find(&open(&a)).expect("open");
        assert!(out[at..].contains(&format!("a{CLOSE}")), "{out:?}");
        // Before the reset of the attributes.
        assert!(out.ends_with("\x1b[0m"), "{out:?}");
    }

    #[test]
    fn a_link_code_without_a_table_entry_writes_no_osc_8() {
        let a = link("https://example.com", 0);
        let out = linked_output(&[("a", Some(&a))], &[0]);
        assert!(!out.contains("\x1b]8"), "{out:?}");
        // And a backend without a table at all.
        let mut c = Cell::new("a");
        c.modifier = with_link_code(c.modifier, 5);
        assert_eq!(output(&[c]), output(&[Cell::new("a")]));
    }

    #[test]
    fn the_link_bits_never_reach_the_attributes() {
        for code in [1u8, 17, 63] {
            let from = with_link_code(Modifier::BOLD, code);
            assert_eq!(link_code(from), code);
            assert_eq!(from - LINK_BITS, Modifier::BOLD);
            let mut out = Vec::new();
            queue_modifier_diff(
                &mut out,
                Modifier::empty(),
                with_link_code(Modifier::empty(), code),
            )
            .unwrap();
            queue_modifier_diff(
                &mut out,
                with_link_code(Modifier::empty(), code),
                Modifier::empty(),
            )
            .unwrap();
            assert!(out.is_empty(), "{code}: {out:?}");
        }
        assert!(!Modifier::all().intersects(LINK_BITS));
        assert!(!KIND_BITS.intersects(LINK_BITS));
        assert_eq!(link_code(with_link_code(Modifier::empty(), 0)), 0);
    }

    #[test]
    fn a_change_of_link_alone_redraws_the_cell() {
        let area = Rect::new(0, 0, 3, 1);
        let mut old = Buffer::empty(area);
        let mut new = Buffer::empty(area);
        old[(1, 0)].set_symbol("w");
        new[(1, 0)].set_symbol("w");
        old[(1, 0)].modifier = with_link_code(Modifier::empty(), 3);
        new[(1, 0)].modifier = with_link_code(Modifier::empty(), 4);
        let diff = old.diff(&new);
        assert_eq!(diff.len(), 1);
        assert_eq!((diff[0].0, diff[0].1), (1, 0));
    }

    #[test]
    fn a_change_of_kind_alone_redraws_the_cell() {
        let area = Rect::new(0, 0, 3, 1);
        let mut old = Buffer::empty(area);
        let mut new = Buffer::empty(area);
        old[(1, 0)].set_symbol("w").set_style(Style::new());
        new[(1, 0)].set_symbol("w").set_style(Style::new());
        old[(1, 0)].modifier = modifier_of(Underline::Single);
        new[(1, 0)].modifier = modifier_of(Underline::Curly);
        let diff = old.diff(&new);
        assert_eq!(diff.len(), 1);
        assert_eq!((diff[0].0, diff[0].1), (1, 0));
        assert!(old.diff(&old.clone()).is_empty());
    }
}
