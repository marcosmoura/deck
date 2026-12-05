//! The links of a draw: which outer-screen cells carry a link, with its URI and id, for
//! [`DeckBackend`](crate::backend::DeckBackend) to write as OSC 8.
//!
//! The draw code and the backend share one [`LinkTable`] (`App::links`, given to the backend
//! where it is built): the terminal's text adds *candidates*; once the terminal is drawn (text,
//! images, selection), [`LinkTable::mark`] notes the symbol and colours of each candidate's
//! cell and puts the link's code in its modifier ([`crate::backend::with_link_code`]). At the
//! end of the draw, [`LinkTable::settle`] keeps a candidate only where the cell still has the
//! code (an overlay's `Clear` resets it) and the same symbol and colours, so an overlay drawn
//! over a linked cell never carries the link; a kept cell goes in the table the backend reads,
//! and is marked with a dotted underline in the theme's muted colour unless it has its own.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use deck_core::model::TerminalId;
use deck_core::protocol::Underline;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

use crate::backend::{kind_bits, link_code, modifier_of, with_link_code};

/// What [`LinkTable::mark`] keeps of a cell's symbol: a hash, so a draw allocates nothing per
/// linked cell.
fn symbol_hash(symbol: &str) -> u64 {
    fnv(FNV_START, symbol.as_bytes())
}
use crate::diacritics::PLACEHOLDER;

/// The table the draw code fills and the backend reads.
pub type SharedLinks = Rc<RefCell<LinkTable>>;

/// One link on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub uri: String,
    /// At most 32 characters of `[0-9a-z-]`: the same for every cell of the link.
    pub id: String,
    /// 1 to 63, derived from the id: what the cells' modifiers carry.
    pub code: u8,
}

impl Link {
    /// The link of terminal `terminal` to `uri` whose first cell is at `(row, col)` of the
    /// terminal's screen: the same arguments give the same id in every draw.
    pub fn new(terminal: TerminalId, uri: &str, (row, col): (u16, u16)) -> Self {
        let mut hash = FNV_START;
        for part in [
            &terminal.0.to_le_bytes()[..],
            &row.to_le_bytes(),
            &col.to_le_bytes(),
            uri.as_bytes(),
        ] {
            hash = fnv(hash, part);
        }
        Self {
            uri: uri.to_owned(),
            id: format!("deck-{hash:016x}"),
            // Below 64, so the cast keeps it.
            code: u8::try_from(hash % 63).unwrap_or(0) + 1,
        }
    }
}

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// FNV-1a, 64 bits, of `bytes` after `hash`: stable across runs and builds, unlike
/// `DefaultHasher`.
fn fnv(mut hash: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// A cell that may carry a link, and what the cell held once its terminal was drawn.
#[derive(Debug)]
struct Candidate {
    at: (u16, u16),
    link: Rc<Link>,
    /// The hash of the symbol and the colours; `None` until [`LinkTable::mark`] read the cell.
    seen: Option<(u64, Color, Color)>,
}

/// The links of one draw; rebuilt every draw.
#[derive(Debug, Default)]
pub struct LinkTable {
    candidates: Vec<Candidate>,
    cells: HashMap<(u16, u16), Rc<Link>>,
}

impl LinkTable {
    /// Forgets the last draw's links: the start of a draw.
    pub fn clear(&mut self) {
        self.candidates.clear();
        self.cells.clear();
    }

    /// How many candidates the draw has so far: where a terminal's start.
    pub fn pending(&self) -> usize {
        self.candidates.len()
    }

    /// Cell `at` of the buffer being drawn may carry `link`.
    pub fn propose(&mut self, at: (u16, u16), link: &Rc<Link>) {
        self.candidates.push(Candidate {
            at,
            link: Rc::clone(link),
            seen: None,
        });
    }

    /// Notes what the cells of the candidates from index `from` hold in `buf`, now that their
    /// terminal is drawn, and puts the link's code in their modifiers: `Clear` and `reset`
    /// take it away, so a cell an overlay cleared is told from one that still holds the
    /// terminal's text even when both are default-coloured blanks. Image placeholder cells,
    /// and cells outside `buf`, are dropped.
    pub fn mark(&mut self, from: usize, buf: &mut Buffer) {
        let mut i = 0;
        self.candidates.retain_mut(|c| {
            i += 1;
            if i <= from {
                return true;
            }
            let Some(cell) = buf.cell_mut(c.at) else {
                return false;
            };
            if cell.symbol().starts_with(PLACEHOLDER) {
                return false;
            }
            c.seen = Some((symbol_hash(cell.symbol()), cell.fg, cell.bg));
            cell.modifier = with_link_code(cell.modifier, c.link.code);
            true
        });
    }

    /// Moves the candidates from index `from`, drawn in a scratch buffer, to where its top
    /// left `width` by `height` cells are copied: `(x, y)` of the screen. The others go.
    pub fn crop(&mut self, from: usize, (width, height): (u16, u16), (x, y): (u16, u16)) {
        let mut kept = self.candidates.split_off(from.min(self.candidates.len()));
        kept.retain_mut(|c| {
            let (cx, cy) = c.at;
            if cx >= width || cy >= height {
                return false;
            }
            c.at = (cx + x, cy + y);
            true
        });
        self.candidates.append(&mut kept);
    }

    /// The end of the draw: every candidate whose cell still carries its link's code and
    /// holds what it held goes in the table; the others are dropped, and lose the code.
    /// A kept cell without an underline of its own gets the link mark: a dotted underline in
    /// colour `mark` (the theme's `muted`).
    pub fn settle(&mut self, buf: &mut Buffer, mark: Color) {
        for c in self.candidates.drain(..) {
            let Some(cell) = buf.cell_mut(c.at) else {
                continue;
            };
            let same = c.seen.is_some_and(|(symbol, fg, bg)| {
                symbol == symbol_hash(cell.symbol()) && cell.fg == fg && cell.bg == bg
            });
            let coded = link_code(cell.modifier) == c.link.code;
            if same && coded {
                if kind_bits(cell.modifier) == Underline::None {
                    cell.modifier |= modifier_of(Underline::Dotted);
                    cell.underline_color = mark;
                }
                self.cells.insert(c.at, c.link);
            } else if coded {
                cell.modifier = with_link_code(cell.modifier, 0);
            }
        }
    }

    /// The link on the outer-screen cell `(x, y)`, if the last draw put one there.
    pub fn get(&self, x: u16, y: u16) -> Option<&Link> {
        self.cells.get(&(x, y)).map(AsRef::as_ref)
    }

    /// How many cells carry a link.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Takes cell `(x, y)` out of the table, its modifier untouched.
    #[cfg(test)]
    pub fn forget(&mut self, x: u16, y: u16) {
        self.cells.remove(&(x, y));
    }
}

/// Whether `uri` starts with a scheme (`letter (letter | digit | + - .)* :`), so the program
/// that opens it can never read it as an option.
pub fn has_scheme(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else {
        return false;
    };
    let mut chars = scheme.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_short_stable_and_differ_by_terminal_uri_and_place() {
        let a = Link::new(TerminalId(1), "https://example.com", (3, 4));
        assert_eq!(a, Link::new(TerminalId(1), "https://example.com", (3, 4)));
        assert!(a.id.len() <= 32, "{}", a.id);
        assert!(
            a.id.bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'-')
        );
        assert!((1..=63).contains(&a.code));
        for other in [
            Link::new(TerminalId(2), "https://example.com", (3, 4)),
            Link::new(TerminalId(1), "https://example.org", (3, 4)),
            Link::new(TerminalId(1), "https://example.com", (3, 5)),
            Link::new(TerminalId(1), "https://example.com", (4, 4)),
        ] {
            assert_ne!(a.id, other.id);
        }
    }

    #[test]
    fn only_a_uri_with_a_scheme_is_opened() {
        for uri in [
            "https://example.com",
            "file:///etc/hosts",
            "mailto:a@b.c",
            "x-y.z+1:q",
        ] {
            assert!(has_scheme(uri), "{uri}");
        }
        for uri in [
            "-a",
            "-aCalculator",
            "/etc/hosts",
            "1http://x",
            ":x",
            "a b:c",
            "noscheme",
        ] {
            assert!(!has_scheme(uri), "{uri}");
        }
    }
}
