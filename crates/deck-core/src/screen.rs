//! A terminal screen read back from its SGR capture (`deck capture --ansi`, the daemon's
//! `Emu::capture` with `ansi`): rows of cells with the few attributes a reader of an agent's
//! screen needs. Pure; the recorded screens under `tests/fixtures/open-subagent/` and a live
//! capture go through the same reader.

/// A cell's foreground colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fg {
    #[default]
    Default,
    /// A palette colour, 0 to 255 (`30`–`37`, `90`–`97` and `38;5;n`).
    Palette(u8),
    /// A truecolor (`38;2;r;g;b`).
    Rgb(u8, u8, u8),
}

/// One character of a row with its attributes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub bold: bool,
    pub dim: bool,
    pub inverse: bool,
    pub fg: Fg,
}

impl Cell {
    /// A space, a no-break space, or nothing drawn.
    pub fn is_blank(&self) -> bool {
        matches!(self.ch, ' ' | '\u{a0}')
    }
}

/// The attributes the SGR sequences set, as they run.
#[derive(Debug, Clone, Copy, Default)]
struct Pen {
    bold: bool,
    dim: bool,
    inverse: bool,
    fg: Fg,
}

/// A screen: its rows, top first, each a list of cells (one per character; a wide character
/// is one cell, as the capture prints it once).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Screen {
    pub rows: Vec<Vec<Cell>>,
}

impl Screen {
    /// Reads a capture: one row per line.
    pub fn parse(text: &str) -> Self {
        Self::from_lines(text.split('\n'))
    }

    /// Reads the lines of a capture, top first.
    pub fn from_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            rows: lines.into_iter().map(parse_row).collect(),
        }
    }

    /// The row `y`; an empty one past the end.
    pub fn row(&self, y: usize) -> &[Cell] {
        self.rows.get(y).map_or(&[], Vec::as_slice)
    }

    /// The text of row `y`, a no-break space read as a space.
    pub fn text(&self, y: usize) -> String {
        text_of(self.row(y))
    }
}

/// The text of some cells, a no-break space read as a space.
pub fn text_of(cells: &[Cell]) -> String {
    cells
        .iter()
        .map(|c| if c.ch == '\u{a0}' { ' ' } else { c.ch })
        .collect()
}

fn parse_row(line: &str) -> Vec<Cell> {
    let mut cells = Vec::new();
    let mut pen = Pen::default();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            if !ch.is_control() {
                cells.push(Cell {
                    ch,
                    bold: pen.bold,
                    dim: pen.dim,
                    inverse: pen.inverse,
                    fg: pen.fg,
                });
            }
            continue;
        }
        // A CSI: its parameters up to the final byte; only `m` (SGR) changes the pen. Any
        // other escape is passed over with the character after it (two for a character set
        // designation, `ESC ( B`).
        match chars.peek() {
            Some('[') => {}
            // An OSC (a title, a hyperlink): its payload up to BEL or ST (`ESC \`).
            Some(']') => {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '\x07' {
                        break;
                    }
                    if c == '\x1b' {
                        chars.next();
                        break;
                    }
                }
                continue;
            }
            Some('(' | ')' | '*' | '+' | '#') => {
                chars.next();
                chars.next();
                continue;
            }
            _ => {
                chars.next();
                continue;
            }
        }
        chars.next();
        let mut params = String::new();
        let mut last = None;
        for c in chars.by_ref() {
            if ('\x40'..='\x7e').contains(&c) {
                last = Some(c);
                break;
            }
            params.push(c);
        }
        if last == Some('m') {
            sgr(&mut pen, &params);
        }
    }
    cells
}

/// One SGR's parameters applied to the pen. Colours with their own parameters (`38;5;n`,
/// `38;2;r;g;b`, and the same for the background and the underline) are read whole, so
/// their numbers are never taken for attributes.
fn sgr(pen: &mut Pen, params: &str) {
    let mut it = params.split(';');
    let num = |s: Option<&str>| s.and_then(|s| s.parse::<u16>().ok());
    while let Some(raw) = it.next() {
        // A sub-parameter (`4:3`) belongs to its parameter.
        let code = raw.split(':').next().unwrap_or("");
        let Ok(code) = (if code.is_empty() {
            Ok(0)
        } else {
            code.parse::<u16>()
        }) else {
            continue;
        };
        match code {
            0 => *pen = Pen::default(),
            1 => pen.bold = true,
            2 => pen.dim = true,
            7 => pen.inverse = true,
            22 => {
                pen.bold = false;
                pen.dim = false;
            }
            27 => pen.inverse = false,
            30..=37 => pen.fg = Fg::Palette(u8::try_from(code - 30).unwrap_or(0)),
            90..=97 => pen.fg = Fg::Palette(u8::try_from(code - 90 + 8).unwrap_or(0)),
            39 => pen.fg = Fg::Default,
            38 | 48 | 58 if !raw.contains(':') => {
                let colour = match num(it.next()) {
                    Some(5) => num(it.next()).map(|n| Fg::Palette(u8::try_from(n).unwrap_or(0))),
                    Some(2) => {
                        let mut part = || u8::try_from(num(it.next()).unwrap_or(0)).unwrap_or(0);
                        Some(Fg::Rgb(part(), part(), part()))
                    }
                    _ => None,
                };
                if code == 38
                    && let Some(colour) = colour
                {
                    pen.fg = colour;
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! fixture {
        ($name:literal) => {
            include_str!(concat!("../tests/fixtures/open-subagent/", $name))
        };
    }

    #[test]
    fn plain_text_and_the_attributes_become_cells() {
        let s = Screen::parse("a\x1b[0;1;2mb\x1b[0;7mc\x1b[0m d\x1b[0;94me\x1b[0;31mf\x1b[0;90mg");
        let row = s.row(0);
        assert_eq!(s.text(0), "abc defg");
        let (a, b, c, e, f, g) = (row[0], row[1], row[2], row[5], row[6], row[7]);
        assert_eq!(
            (a.bold, a.dim, a.inverse, a.fg),
            (false, false, false, Fg::Default)
        );
        assert!(b.bold && b.dim && !b.inverse);
        assert!(c.inverse && !c.dim);
        assert_eq!(e.fg, Fg::Palette(12));
        assert_eq!(f.fg, Fg::Palette(1));
        assert_eq!(g.fg, Fg::Palette(8));
        assert_eq!(Screen::parse("x\ny").rows.len(), 2);
        assert!(s.row(9).is_empty());
    }

    #[test]
    fn extended_colours_are_read_whole() {
        // A truecolor's and a 256-colour's numbers are never attributes (`2` dim, `7`
        // inverse), whether foreground, background or underline.
        let s = Screen::parse(
            "\x1b[0;38;2;7;2;1ma\x1b[0;48;2;2;7;2;38;5;220mb\x1b[0;58;5;2mc\x1b[0;4:3;38;5;2md",
        );
        let row = s.row(0);
        assert_eq!(row[0].fg, Fg::Rgb(7, 2, 1));
        assert!(!row[0].dim && !row[0].inverse);
        assert_eq!(row[1].fg, Fg::Palette(220));
        assert!(!row[1].dim && !row[1].inverse);
        assert!(!row[2].dim);
        assert_eq!(row[3].fg, Fg::Palette(2));
        // Other escapes and control characters leave no cell.
        assert_eq!(Screen::parse("a\x1b[2Kb\x1b(Bc\x07").text(0), "abc");
        // An OSC's payload, ended by BEL or by ST, is no text.
        assert_eq!(
            Screen::parse("a\x1b]8;;https://x.example/\x07b\x1b]8;;\x1b\\c\x1b]0;title\x07d")
                .text(0),
            "abcd"
        );
    }

    #[test]
    fn the_recorded_screens_read_back() {
        // Claude Code's empty prompt: the mark, a no-break space, the inverse cursor.
        let s = Screen::parse(fixture!("cc-01-empty.ansi"));
        let prompt = s.row(47);
        assert_eq!(prompt[0].ch, '❯');
        assert_eq!(prompt[1].ch, '\u{a0}');
        assert!(prompt[1].is_blank());
        assert!(prompt[2].inverse && prompt[2].is_blank());
        // The transcript view's placeholder: the cursor on its first letter, then dim.
        let s = Screen::parse(fixture!("cc-12-transcript-prompt.ansi"));
        let row = s.row(43);
        assert!(row[2].inverse && row[2].ch == 'M' && !row[2].dim);
        assert!(row[3..].iter().all(|c| c.dim && !c.inverse));
        // Claude Code's truecolor codes: the selected panel row and its bold text.
        let s = Screen::parse(fixture!("cc-17-running-transcript.ansi"));
        let row = s.row(48);
        assert_eq!(row[0].ch, '❯');
        assert_eq!(row[0].fg, Fg::Rgb(180, 190, 254));
        assert!(row[2].bold && !row[2].dim && !row[2].inverse);
        assert!(s.text(48).contains("Probe alpha task"));
        // cc-13: the footer item that `↓` focused is drawn inverse in truecolor.
        let s = Screen::parse(fixture!("cc-13-panel-focused.ansi"));
        let footer = s.row(45);
        let item: Vec<&Cell> = footer.iter().filter(|c| c.inverse).collect();
        assert_eq!(item.first().map(|c| c.fg), Some(Fg::Rgb(148, 226, 213)));
        assert_eq!(
            item.iter().map(|c| c.ch).collect::<String>(),
            "2 shells, 1 monitor"
        );
        // Antigravity's prompt mark in palette 94 and its placeholder in 90.
        let s = Screen::parse(fixture!("ag-02-empty.ansi"));
        let row = s.row(21);
        assert_eq!((row[0].ch, row[0].fg), ('>', Fg::Palette(12)));
        assert_eq!(row[2].fg, Fg::Palette(8));
        // The 256-colour `*` of a subagent row of the Agent Manager.
        let s = Screen::parse(fixture!("ag-06-agents-panel.ansi"));
        let star = s.row(34).iter().find(|c| c.ch == '*').copied();
        assert_eq!(star.map(|c| c.fg), Some(Fg::Palette(220)));
    }
}
