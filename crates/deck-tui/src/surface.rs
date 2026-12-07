//! The two looks and what every surface is drawn with.
//!
//! The filled look paints shaded surfaces mixed from the outer terminal's own background and
//! text colours. The bordered look draws the same cells with lines and the theme's roles, for
//! a terminal without truecolor or one that does not report its colours. This is the one
//! module that mixes a colour: drawing code asks [`App::surface`] for the shades, the muted
//! grey and the shared pieces.

use deck_core::protocol;
use deck_core::theme::{Look, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::{Clear, Widget};

use crate::app::App;
use crate::colors::{Palette, Rgb};
use crate::convert::{self, Resolved};

/// The text colour assumed when the terminal did not answer OSC 10.
pub(crate) const DEFAULT_FG: Rgb = (0xc0, 0xc0, 0xc0);
/// The background assumed when the terminal did not answer OSC 11.
pub(crate) const DEFAULT_BG: Rgb = (0, 0, 0);

/// The standard xterm values of the 16 base colours, for an index the terminal did not give.
const XTERM: [Rgb; 16] = [
    (0x00, 0x00, 0x00),
    (0xcd, 0x00, 0x00),
    (0x00, 0xcd, 0x00),
    (0xcd, 0xcd, 0x00),
    (0x00, 0x00, 0xee),
    (0xcd, 0x00, 0xcd),
    (0x00, 0xcd, 0xcd),
    (0xe5, 0xe5, 0xe5),
    (0x7f, 0x7f, 0x7f),
    (0xff, 0x00, 0x00),
    (0x00, 0xff, 0x00),
    (0xff, 0xff, 0x00),
    (0x5c, 0x5c, 0xff),
    (0xff, 0x00, 0xff),
    (0x00, 0xff, 0xff),
    (0xff, 0xff, 0xff),
];

/// How far each shade is from the background toward the text colour, in thousandths.
const PANEL: i32 = 40;
const ELEMENT: i32 = 85;
const SELECTED: i32 = 135;
/// How far muted text is from the background toward the text colour, in thousandths: a grey
/// with the terminal's own hue, which a neutral grey on a tinted background is not.
const MUTED: i32 = 667;
/// How far the sidebar's edge under the pointer is from the background toward the text
/// colour, in thousandths.
const EDGE: i32 = 350;

/// The accent bar in the first cell of a selected row, in the filled look.
pub(crate) const BAR: &str = "┃";

/// The outer terminal's own colours, as far as it answered: the start-up probe's, and the
/// answers that came after it gave up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Outer {
    /// The text colour (OSC 10).
    pub fg: Option<Rgb>,
    /// The background (OSC 11).
    pub bg: Option<Rgb>,
    /// The 16 base colours (OSC 4).
    pub palette: Palette,
}

impl Outer {
    pub(crate) fn new(fg: Option<Rgb>, bg: Option<Rgb>, palette: Palette) -> Self {
        Self { fg, bg, palette }
    }

    /// Takes in colours that came late: each one replaces the fallback, and what did not
    /// come stays. Returns whether anything changed.
    pub(crate) fn learn(&mut self, fg: Option<Rgb>, bg: Option<Rgb>, palette: &Palette) -> bool {
        let before = *self;
        self.fg = fg.or(self.fg);
        self.bg = bg.or(self.bg);
        for (slot, late) in self.palette.iter_mut().zip(palette) {
            *slot = late.or(*slot);
        }
        before != *self
    }

    /// The text colour, or its fallback.
    pub(crate) fn text(&self) -> Rgb {
        self.fg.unwrap_or(DEFAULT_FG)
    }

    /// The background, or its fallback.
    pub(crate) fn back(&self) -> Rgb {
        self.bg.unwrap_or(DEFAULT_BG)
    }

    /// `color` as RGB, as a text colour: its own value, the terminal's text colour for
    /// `default`, its answer (else xterm's value) for the 16 base colours, and xterm's cube
    /// and grey ramp above them.
    pub(crate) fn resolve(&self, color: Color) -> Rgb {
        self.resolve_or(color, self.text())
    }

    /// `color` as RGB, as a background: `default` is the terminal's background.
    pub(crate) fn resolve_bg(&self, color: Color) -> Rgb {
        self.resolve_or(color, self.back())
    }

    fn resolve_or(&self, color: Color, default: Rgb) -> Rgb {
        match convert::classify(color) {
            Resolved::Rgb(r, g, b) => (r, g, b),
            Resolved::Default => default,
            Resolved::Indexed(n @ 0..=15) => {
                let n = usize::from(n);
                self.palette
                    .get(n)
                    .copied()
                    .flatten()
                    .or_else(|| XTERM.get(n).copied())
                    .unwrap_or(DEFAULT_FG)
            }
            Resolved::Indexed(n @ 16..=231) => cube(n),
            Resolved::Indexed(n) => {
                let v = 8 + 10 * (n - 232);
                (v, v, v)
            }
        }
    }
}

/// An entry of the 6x6x6 cube (16 to 231).
fn cube(n: u8) -> Rgb {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let i = usize::from(n - 16);
    let level = |k: usize| LEVELS.get(k).copied().unwrap_or(0);
    (level(i / 36), level(i / 6 % 6), level(i % 6))
}

/// `bg` moved `permille` thousandths of the way to `fg`, per channel, rounded to the nearest
/// value (a half rounds toward `fg`).
pub(crate) fn mix(bg: Rgb, fg: Rgb, permille: i32) -> Rgb {
    let channel = |from: u8, to: u8| {
        let (a, b) = (i32::from(from), i32::from(to));
        let moved = ((b - a).abs() * permille + 500) / 1000;
        u8::try_from(if b >= a { a + moved } else { a - moved }).unwrap_or(to)
    };
    (
        channel(bg.0, fg.0),
        channel(bg.1, fg.1),
        channel(bg.2, fg.2),
    )
}

/// The relative luminance of a colour, as WCAG 2 defines it (0 to 1).
fn luminance(color: Rgb) -> f64 {
    let linear = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.040_45 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.0) + 0.7152 * linear(color.1) + 0.0722 * linear(color.2)
}

/// The WCAG 2 contrast ratio of two colours, 1 to 21.
pub(crate) fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The three shaded backgrounds of the filled look, each a step further from the terminal's
/// background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shade {
    /// The sidebar, dialogs and unfocused title rows.
    Panel,
    /// Inputs, action bands, the floating bar, toasts, right-click menus, the focused title row
    /// and the row under the pointer.
    Element,
    /// The selected row.
    Selected,
}

/// What a draw takes its colours and shared pieces from: the theme, the outer terminal's
/// colours and the look they give.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Surface<'a> {
    theme: &'a Theme,
    outer: &'a Outer,
    /// The filled look is on: `look` is `auto`, the outer terminal does truecolor and it
    /// told both its background and its text colour. Otherwise the look is bordered.
    pub filled: bool,
}

impl<'a> Surface<'a> {
    pub(crate) fn new(theme: &'a Theme, outer: &'a Outer, truecolor: bool) -> Self {
        let filled =
            theme.look == Look::Auto && truecolor && outer.fg.is_some() && outer.bg.is_some();
        Self {
            theme,
            outer,
            filled,
        }
    }
}

impl Surface<'_> {
    /// A shade of the filled look: the theme's colour when it sets one, else mixed from the
    /// terminal's background and text colours. The bordered look has no shades; each surface
    /// has its own role there.
    pub(crate) fn shade(&self, shade: Shade) -> Color {
        let (set, permille) = match shade {
            Shade::Panel => (self.theme.panel, PANEL),
            Shade::Element => (self.theme.element, ELEMENT),
            Shade::Selected => (self.theme.selected, SELECTED),
        };
        match set {
            Some(color) => convert::color(color),
            None => convert::rgb(mix(self.outer.back(), self.outer.text(), permille)),
        }
    }

    /// The colour of muted text: the theme's `muted` when the config sets it or the look is
    /// bordered (bright black by default), else the terminal's text colour a third of the way
    /// to its background (`#9399b2` for `#cdd6f4` on `#1e1e2e`), since bright black is too
    /// dark on the shades and a neutral grey looks warm on a tinted background.
    pub(crate) fn muted(&self) -> Color {
        if self.filled && !self.theme.muted_set {
            convert::rgb(mix(self.outer.back(), self.outer.text(), MUTED))
        } else {
            convert::color(self.theme.muted)
        }
    }

    /// The `accent` role: the bar of a selected row, the focused terminal, the session name.
    pub(crate) fn accent(&self) -> Color {
        convert::color(self.theme.accent)
    }

    /// Blanks `rect` and gives it its background: `shade` in the filled look, and in the
    /// bordered look `bordered`, the role that surface has there (`sidebar_bg`, `overlay_bg`,
    /// `status_bg`).
    pub(crate) fn fill(
        &self,
        buf: &mut Buffer,
        rect: Rect,
        shade: Shade,
        bordered: protocol::Color,
    ) {
        let bg = if self.filled {
            self.shade(shade)
        } else {
            convert::color(bordered)
        };
        Clear.render(rect, buf);
        buf.set_style(rect, Style::new().bg(bg));
    }

    /// Marks the rows of `rect` as selected, over what is drawn there. Filled look: the
    /// `selected` background, the text as it is, and [`BAR`] in `accent` in the first cell of
    /// each row. Bordered look: the band of [`crate::draw::selection`], with no bar.
    pub(crate) fn selected_row(&self, buf: &mut Buffer, rect: Rect) {
        if !self.filled {
            buf.set_style(rect, crate::draw::selection(self.theme, Style::new()));
            return;
        }
        buf.set_style(rect, Style::new().bg(self.shade(Shade::Selected)));
        if rect.width == 0 {
            return;
        }
        let accent = convert::color(self.theme.accent);
        for y in rect.top()..rect.bottom() {
            if let Some(cell) = buf.cell_mut((rect.x, y)) {
                cell.set_symbol(BAR).set_fg(accent);
            }
        }
    }

    /// Gives the rows of `rect` the background of the row under the pointer, over what is
    /// drawn there: `element` in the filled look, the `hover` role in the bordered look.
    pub(crate) fn hover_row(&self, buf: &mut Buffer, rect: Rect) {
        let bg = if self.filled {
            self.shade(Shade::Element)
        } else {
            convert::color(self.theme.hover)
        };
        buf.set_style(rect, Style::new().bg(bg));
    }

    /// The style of the sidebar's cells before a row is marked: the text colour on the
    /// `panel` shade in the filled look, `sidebar_fg` on `sidebar_bg` in the bordered look.
    pub(crate) fn sidebar(&self) -> Style {
        if self.filled {
            // The terminal's own text colour: the default foreground.
            let text: protocol::Color = Default::default();
            Style::new()
                .fg(convert::color(text))
                .bg(self.shade(Shade::Panel))
        } else {
            Style::new()
                .fg(convert::color(self.theme.sidebar_fg))
                .bg(convert::color(self.theme.sidebar_bg))
        }
    }

    /// Paints the sidebar's surface: `area` (its columns) blank in [`Self::sidebar`], and the
    /// edge column after it. Filled look: the edge has the `panel` shade and is blank, with
    /// `│` in `muted` under the pointer. Bordered look: `│` in `border`, always, on the
    /// default background. While the edge is dragged it is [`BAR`] in `accent` in both. The
    /// line sets no background: a selected or hovered row drawn after it
    /// ([`RowStyle::paint`]) gives the edge cell its shade and keeps the line.
    pub(crate) fn paint_sidebar(&self, buf: &mut Buffer, area: Rect, edge: Edge) {
        self.fill(buf, area, Shade::Panel, self.theme.sidebar_bg);
        buf.set_style(area, self.sidebar());
        let column = Rect::new(area.right(), area.y, 1, area.height).intersection(buf.area);
        if self.filled {
            self.fill(buf, column, Shade::Panel, self.theme.sidebar_bg);
        }
        let (line, color) = match edge {
            Edge::Dragged => (BAR, self.accent()),
            // Heavy, and a third of the way from the background to the text colour: a line
            // that shows where to grab without standing out like text.
            Edge::Hover if self.filled => (
                BAR,
                convert::rgb(mix(self.outer.back(), self.outer.text(), EDGE)),
            ),
            Edge::Idle if self.filled => return,
            Edge::Hover | Edge::Idle => ("│", convert::color(self.theme.border)),
        };
        for y in column.top()..column.bottom() {
            buf.set_string(column.x, y, line, Style::new().fg(color));
        }
    }

    /// The styles of a sidebar row in `state`, over the sidebar's `base` style.
    pub(crate) fn row(&self, base: Style, state: RowState) -> RowStyle<'_> {
        let style = match state {
            RowState::Plain => base,
            RowState::Hover if self.filled => base.bg(self.shade(Shade::Element)),
            RowState::Hover => base.bg(convert::color(self.theme.hover)),
            RowState::Selected if self.filled => base.bg(self.shade(Shade::Selected)),
            RowState::Selected => crate::draw::selection(self.theme, base),
            RowState::Dimmed => base.fg(self.muted()),
        };
        RowStyle {
            surface: *self,
            state,
            style,
        }
    }

    /// The style of a text of the hover tooltip, drawn in `style` on its row: on the
    /// `element` shade in the filled look, as on its row in the bordered look.
    pub(crate) fn tip(&self, style: Style) -> Style {
        if self.filled {
            style.bg(self.shade(Shade::Element))
        } else {
            style
        }
    }
}

impl Surface<'_> {
    /// An `accent` fill and the colour of text on it, as a pair so the two cannot disagree.
    /// The fill is the accent as RGB, resolved through the palette deck knows
    /// ([`Outer::resolve`]: the terminal's answer for an indexed colour, else xterm's value),
    /// never the palette index: a terminal that did not tell its palette would paint its own
    /// blue under text chosen for another. The text is the terminal's background or its text
    /// colour, whichever contrasts more with that fill (the background when they tie). Only
    /// the filled look fills with the accent; as a foreground (the bar of a selected row, the
    /// session name) the accent stays [`Self::accent`], the terminal's own colour.
    pub(crate) fn accent_fill(&self) -> (Color, Color) {
        let fill = self.rgb(self.theme.accent);
        let (back, text) = (self.outer.back(), self.outer.text());
        let on = if contrast(text, fill) > contrast(back, fill) {
            text
        } else {
            back
        };
        (convert::rgb(fill), convert::rgb(on))
    }

    /// A protocol colour as RGB, as text: see [`Outer::resolve`].
    pub(crate) fn rgb(&self, color: protocol::Color) -> Rgb {
        self.outer.resolve(convert::color(color))
    }

    /// A key hint, in the floating bar's format: the key bold in the text colour, a space,
    /// the label muted. Keys are written lower case and joined by `+` (`enter`, `esc`, `tab`,
    /// `ctrl+r`); the arrows are `←` `→` `↑` `↓`.
    pub(crate) fn hint<'s>(&self, key: &'s str, label: &'s str) -> [Span<'s>; 3] {
        [
            Span::styled(key, Style::new().add_modifier(Modifier::BOLD)),
            Span::raw(" "),
            Span::styled(label, Style::new().fg(self.muted())),
        ]
    }
}

impl Surface<'_> {
    /// A protocol colour as RGB, as a background: see [`Outer::resolve_bg`].
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing draws with it yet"))]
    pub(crate) fn rgb_bg(&self, color: protocol::Color) -> Rgb {
        self.outer.resolve_bg(convert::color(color))
    }

    /// An action, in the action band's format: the label in the text colour, a space, the
    /// key muted. Keys are written as for [`Self::hint`].
    pub(crate) fn action<'s>(&self, label: &'s str, key: &'s str) -> [Span<'s>; 3] {
        [
            Span::raw(label),
            Span::raw(" "),
            Span::styled(key, Style::new().fg(self.muted())),
        ]
    }
}

/// What the pointer does to the sidebar's edge column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edge {
    /// The pointer is elsewhere.
    Idle,
    /// The pointer is on it.
    Hover,
    /// It is dragged, to resize the sidebar.
    Dragged,
}

/// How a row of the sidebar is marked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowState {
    Plain,
    /// Under the pointer, or the row a context menu belongs to.
    Hover,
    /// The active row: the active panel's, or in sidebar focus the selected one.
    Selected,
    /// Dragged, and left in its place.
    Dimmed,
}

/// The styles of the cells of one sidebar row: its background and the colour of each kind
/// of text on it. Every style carries the row's background, which an icon drawn as an image
/// needs in its cells.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RowStyle<'a> {
    surface: Surface<'a>,
    state: RowState,
    /// The row's text colour on its background.
    style: Style,
}

impl RowStyle<'_> {
    /// Marks the row's cells, before its texts are drawn: [`Surface::hover_row`] under the
    /// pointer, [`Surface::selected_row`] (with the bar in the filled look) when selected,
    /// nothing otherwise. `rect` is the row's cells in the sidebar's columns, up to the
    /// sidebar's last one. In the filled look the mark goes one column further, through the
    /// separator column, so the shade reaches the surface's edge; only the background
    /// changes there, and the separator's line, when it shows, stays. In the bordered look
    /// the mark stops before the separator's `│`.
    pub(crate) fn paint(&self, buf: &mut Buffer, rect: Rect) {
        let rect = if self.surface.filled {
            Rect::new(rect.x, rect.y, rect.width.saturating_add(1), rect.height)
                .intersection(buf.area)
        } else {
            rect
        };
        match self.state {
            RowState::Hover => self.surface.hover_row(buf, rect),
            RowState::Selected => self.surface.selected_row(buf, rect),
            RowState::Plain | RowState::Dimmed => {}
        }
    }

    /// The colour every coloured text of the row is replaced with, if any: `muted` on a
    /// dragged row; on the bordered look's band `selection_fg` when it is set, and the
    /// sidebar's text colour when the band is reversed (a colour would show as a block).
    fn fixed(&self) -> Option<Color> {
        let theme = self.surface.theme;
        let none: protocol::Color = Default::default();
        match self.state {
            RowState::Dimmed => Some(self.surface.muted()),
            RowState::Selected if self.surface.filled => None,
            RowState::Selected if theme.selection_fg != none => {
                Some(convert::color(theme.selection_fg))
            }
            RowState::Selected if theme.selection_bg == none => {
                Some(convert::color(theme.sidebar_fg))
            }
            RowState::Selected | RowState::Plain | RowState::Hover => None,
        }
    }

    /// The row's style with its text in `color`, unless the row has one colour for all.
    fn tinted(&self, color: Color) -> Style {
        self.style.fg(self.fixed().unwrap_or(color))
    }

    /// The colour of secondary text on the row. On the bordered look's hover background,
    /// which is the muted colour by default, it is the sidebar's text colour.
    fn muted_color(&self) -> Color {
        if self.state == RowState::Hover && !self.surface.filled {
            convert::color(self.surface.theme.sidebar_fg)
        } else {
            self.surface.muted()
        }
    }

    /// The name of a panel or terminal row, and its icon. `active` is the active panel's row
    /// or the focused terminal's: bold, and in `accent` when the row is not the selected
    /// one. The selected row's name is bold in the filled look.
    pub(crate) fn name(&self, active: bool) -> Style {
        let bold = match self.state {
            RowState::Dimmed => return self.style,
            RowState::Selected => active || self.surface.filled,
            RowState::Plain | RowState::Hover if active => {
                return self
                    .style
                    .fg(self.surface.accent())
                    .add_modifier(Modifier::BOLD);
            }
            RowState::Plain | RowState::Hover => false,
        };
        if bold {
            self.style.add_modifier(Modifier::BOLD)
        } else {
            self.style
        }
    }

    /// The name of a space row: bold in the filled look, and for the active space in the
    /// bordered look.
    pub(crate) fn heading(&self, active: bool) -> Style {
        if self.state != RowState::Dimmed && (active || self.surface.filled) {
            self.style.add_modifier(Modifier::BOLD)
        } else {
            self.style
        }
    }

    /// Secondary text: chips, carets, counts, tree glyphs, notes, `no panels`.
    pub(crate) fn muted(&self) -> Style {
        self.tinted(self.muted_color())
    }

    /// Text in the `accent` role: the session name, the unseen marker.
    pub(crate) fn accent(&self) -> Style {
        self.tinted(self.surface.accent())
    }

    /// Text in the `warning` role: the count of waiting panels.
    pub(crate) fn warning(&self) -> Style {
        self.tinted(convert::color(self.surface.theme.warning))
    }

    /// A status mark whose own style (foreground and weight, from `agent.rs`) is `mark`: it
    /// keeps its colour, and a mark in the `muted` role follows [`Self::muted`].
    pub(crate) fn status(&self, mark: Style) -> Style {
        let style = self.style.patch(mark);
        if mark.fg == Some(convert::color(self.surface.theme.muted)) {
            style.fg(self.fixed().unwrap_or_else(|| self.muted_color()))
        } else {
            self.fixed().map_or(style, |color| style.fg(color))
        }
    }

    /// The activity line: `muted`, or `warning` while the agent waits. On the bordered
    /// look's band it is part of the band, in the band's colours.
    pub(crate) fn activity(&self, waiting: bool) -> Style {
        if self.state == RowState::Selected && !self.surface.filled {
            self.style
        } else if waiting {
            self.warning()
        } else {
            self.muted()
        }
    }
}

impl App {
    /// What this draw takes its colours from.
    pub(crate) fn surface(&self) -> Surface<'_> {
        Surface::new(&self.theme, &self.outer, self.truecolor)
    }

    /// Whether the filled look is on (see [`Surface::filled`]). It is worked out on every
    /// call, so late colours and a reloaded config show at the next draw.
    pub(crate) fn filled(&self) -> bool {
        self.surface().filled
    }

    /// The colours programs are told when they ask (OSC 10 and 11): in the filled look the
    /// text colour on the `panel` shade their screens are drawn on, in the bordered look the
    /// outer terminal's own, `None` when it did not tell both.
    pub(crate) fn told_colors(&self) -> Option<protocol::OuterColors> {
        let surface = self.surface();
        if surface.filled {
            Some(protocol::OuterColors {
                fg: self.outer.text(),
                bg: self.outer.resolve_bg(surface.shade(Shade::Panel)),
            })
        } else {
            self.outer
                .fg
                .zip(self.outer.bg)
                .map(|(fg, bg)| protocol::OuterColors { fg, bg })
        }
    }

    /// `ClientMsg::Colors` with [`App::told_colors`] when they differ from what the daemon
    /// was last told (late probe answers, a reload that changed the look or the shades).
    pub(crate) fn colors_changed(&mut self) -> Option<crate::app::Out> {
        let colors = self.told_colors();
        (colors != self.told).then(|| {
            self.told = colors;
            crate::app::Out::Send(protocol::ClientMsg::Colors(colors))
        })
    }
}
