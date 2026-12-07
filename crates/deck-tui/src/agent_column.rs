//! The agent column: beside a terminal whose agent has deck's hooks, the session's title, the
//! sections the agent reports (Context, MCP, Provider, Subagents) and the directory and branch
//! at the bottom. Its cells come from `layout::agent_split`, the same split the daemon sized
//! the PTY with; this module draws inside them, scrolls what does not fit and says which
//! header a cell is on.
//!
//! The sections' rows are data ([`Body`], with [`Tone`]s for colours) made by [`body`], drawn
//! as the reference sidebar does (DECK-59 sub-spec 07): one-cell text marks, each followed by
//! a blank cell.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use deck_core::agent_info::{self, AgentInfo, Part};
use deck_core::agents::AgentKind;
use deck_core::icons::{self, Icon, Mark};
use deck_core::model::{TerminalId, TerminalView};
use deck_core::protocol;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Clear, Widget};

use crate::app::App;
use crate::draw::{border_type, color, truncate, width};
use crate::navigator::{cut_left, display_path};
use crate::sidebar::icon_slot;
use crate::surface::Shade;

mod sections;

/// Blank columns left and right of the column's text.
pub(crate) const PAD_X: u16 = 2;
/// Blank rows above the column's first row.
pub(crate) const PAD_TOP: u16 = 1;
/// The row of a section the agent has not reported yet.
const PENDING: &str = "…";
/// How often a running subagent's clock moves.
const CLOCK_TICK: Duration = Duration::from_secs(1);
/// The cells of a mark: its glyph and the blank after it.
pub(crate) const MARK_CELLS: u16 = 2;
/// The rows one notch of the wheel scrolls.
pub(crate) const WHEEL_ROWS: i32 = 3;
/// A subagent's lane: the time outside its span, and its span.
const LANE_DOT: &str = "·";
const LANE_SPAN: &str = "━";
/// The scrollbar's thumb.
const THUMB: &str = "┃";
/// The column's resize mark, on its first column.
const EDGE: &str = "│";
/// The text of the row back to the main conversation.
const BACK: &str = "Back to main";

/// A foldable section of the column, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Section {
    Context,
    Mcp,
    Provider,
    Subagents,
}

impl Section {
    pub(crate) const ORDER: [Self; 4] = [Self::Context, Self::Mcp, Self::Provider, Self::Subagents];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Context => "Context",
            Self::Mcp => "MCP",
            Self::Provider => "Provider",
            Self::Subagents => "Subagents",
        }
    }

    /// The part of [`AgentInfo`] whose report the section waits for.
    fn part(self) -> Part {
        match self {
            Self::Context => Part::Context,
            Self::Mcp => Part::Mcp,
            Self::Provider => Part::Provider,
            Self::Subagents => Part::Subagents,
        }
    }

    /// How a terminal's section starts: MCP folded, the others open.
    fn folded_at_first(self) -> bool {
        self == Self::Mcp
    }
}

/// A colour of the column's text, a theme role resolved when it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Text,
    Muted,
    Accent,
    Ok,
    Warning,
    Error,
}

/// A run of text in one tone, a mark and the blank after it (`mark`), or the sidebar's
/// loader in its slot (`spinner`); the text is unused for the last two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Piece {
    pub text: String,
    pub tone: Tone,
    pub bold: bool,
    pub mark: Option<Mark>,
    /// The loader the sidebar draws for a working agent (`Icon::Spinner` through
    /// `sidebar::icon_slot`): a running subagent's mark.
    pub spinner: bool,
}

impl Piece {
    pub(crate) fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
            bold: false,
            mark: None,
            spinner: false,
        }
    }

    /// The sidebar's loader, in its two-cell slot.
    pub(crate) fn spinner(tone: Tone) -> Self {
        Self {
            spinner: true,
            ..Self::new("", tone)
        }
    }

    /// Whether it is a mark or the loader, which a row never cuts.
    pub(crate) fn marked(&self) -> bool {
        self.mark.is_some() || self.spinner
    }

    pub(crate) fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// A mark: its one-cell glyph and a blank cell.
    pub(crate) fn mark(mark: Mark, tone: Tone) -> Self {
        Self {
            mark: Some(mark),
            ..Self::new("", tone)
        }
    }

    /// The cells it takes.
    pub(crate) fn cells(&self) -> u16 {
        if self.marked() {
            MARK_CELLS
        } else {
            width(&clean(&self.text))
        }
    }
}

/// One row of a section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BodyRow {
    /// Pieces on the left, and a value on the right that keeps its cells while the left text
    /// is cut.
    Text {
        left: Vec<Piece>,
        right: Option<Piece>,
        /// How often the row changes by itself while it shows.
        ticks: Ticks,
    },
    /// A bar the width of the text, `used / window` of it filled.
    Bar { used: u64, window: u64 },
    /// A subagent's lane, from the third cell to the row's end: `·` in `border`, and its span
    /// (`cells` from `first`, counted from the lane's start) as `━` in `tone`.
    Lane {
        first: u16,
        cells: u16,
        tone: Tone,
        ticks: Ticks,
    },
    /// A row a click or the hover can land on, and what it is.
    Target { hit: Hit, row: Box<BodyRow> },
}

/// What a cell of the column is, for a click or the hover: a section's header, the
/// Subagents section's `<k> more…` and `show less` rows, or one of a subagent's rows (its id;
/// DECK-59 sub-specs 09 and 10 act on it).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Hit {
    Header(Section),
    More,
    Less,
    Subagent(String),
    /// The `← Back to main` row (DECK-59 sub-spec 11).
    Back,
}

impl Hit {
    /// Whether the row is lit under the pointer: the ones a click acts on, a subagent's in a
    /// terminal of `kind` only when a click opens it there.
    pub(crate) fn lit(&self, kind: Option<AgentKind>) -> bool {
        !matches!(self, Self::Subagent(_)) || opens_subagents(kind)
    }
}

/// Whether a click on a subagent's rows opens it in an agent of `kind`: OpenCode through
/// deck's plugin (DECK-59 sub-spec 09), Claude Code and Antigravity by the keys the daemon
/// types into them (sub-spec 10).
pub(crate) fn opens_subagents(kind: Option<AgentKind>) -> bool {
    kind.is_some()
}

/// How often a row changes with the clock alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Ticks {
    #[default]
    Never,
    /// A running subagent's clock.
    EverySecond,
    /// A `resets in …` countdown, whose text changes in this many milliseconds.
    EveryMinute(u64),
}

impl BodyRow {
    pub(crate) fn text(left: Vec<Piece>) -> Self {
        Self::Text {
            left,
            right: None,
            ticks: Ticks::Never,
        }
    }

    fn ticks(&self) -> Ticks {
        match self {
            Self::Text { ticks, .. } | Self::Lane { ticks, .. } => *ticks,
            Self::Bar { .. } => Ticks::Never,
            Self::Target { row, .. } => row.ticks(),
        }
    }

    /// The row as a target of `hit`.
    pub(crate) fn hit(self, hit: Hit) -> Self {
        Self::Target {
            hit,
            row: Box::new(self),
        }
    }
}

/// What a section shows: a muted note after its header's name (the provider's name), and its
/// rows while it is open.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Body {
    pub note: Option<String>,
    pub rows: Vec<BodyRow>,
}

/// The rows of a section an agent of `kind` reported, for `cols` cells of text at `now_ms`
/// (the client's clock, Unix milliseconds), the Subagents list full when `expanded`; `None`
/// when it has nothing to show (the section is left out).
fn body(
    section: Section,
    info: &AgentInfo,
    (cols, now_ms): (u16, u64),
    expanded: bool,
) -> Option<Body> {
    match section {
        Section::Context => sections::context(info),
        Section::Provider => sections::provider(info, cols, now_ms),
        Section::Subagents => sections::subagents(info, (cols, now_ms), expanded),
        Section::Mcp => sections::mcp(info),
    }
}

/// A row of the column above its last row, top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Row {
    Blank,
    Title(String),
    /// `← Back to main`, while the agent shows a subagent.
    Back,
    Header {
        section: Section,
        folded: bool,
        /// A muted note after the name.
        note: Option<String>,
    },
    Pending,
    Body(BodyRow),
}

/// What the client knows of the terminals' agents, and the column's own state: the folds and
/// the scroll per terminal, the header under the pointer and the clock's timer.
#[derive(Debug, Default)]
pub(crate) struct Columns {
    /// Per terminal, the last `ServerMsg::AgentInfo`: the info and the branch.
    infos: HashMap<TerminalId, (Option<AgentInfo>, Option<String>)>,
    /// Per terminal, the sections folded or unfolded by a click; the others are as they start.
    folds: HashMap<TerminalId, HashMap<Section, bool>>,
    /// Per terminal, the first row of its scrolled content that shows (0 at the top). Every
    /// layout clamps it to the content's end, so a shrinking content never leaves it past
    /// the end to jump back when the content grows again.
    scroll: RefCell<HashMap<TerminalId, usize>>,
    /// The terminals whose Subagents section shows the full list (`<k> more…` clicked).
    expanded: HashSet<TerminalId>,
    /// Per terminal, its agent's session id in the last view: a new one resets `expanded`.
    sessions: HashMap<TerminalId, Option<String>>,
    /// What is under the pointer.
    pub(crate) hover: Option<(TerminalId, Hit)>,
    /// The terminal whose column's left padding (its resize handle) is under the pointer.
    pub(crate) edge: Option<TerminalId>,
    /// The last draw showed a running subagent's clock: while none shows, no timer runs.
    pub(crate) clock_seen: Cell<bool>,
    /// The last draw showed a running subagent's spinner: the spinner turns while it does.
    pub(crate) spinning: Cell<bool>,
    /// The last draw showed a `resets in …` countdown: in how many milliseconds the first of
    /// them changes.
    pub(crate) countdown_in: Cell<Option<u64>>,
    /// When the clocks move next; `None` while no clock shows.
    pub(crate) clock_at: Option<Instant>,
    /// The client's clock (Unix milliseconds) the last frame laid the columns out with, taken
    /// once per frame by `App::draw_frame`: every column of the frame and the hit test lay
    /// them out with it, so the hit test finds the rows that are on screen.
    pub(crate) drawn_ms: Cell<u64>,
}

impl Columns {
    /// A terminal's info and branch, as the daemon sent them.
    pub(crate) fn set_info(
        &mut self,
        terminal: TerminalId,
        info: Option<AgentInfo>,
        branch: Option<String>,
    ) {
        // A new agent session (its subagents cleared) goes back to the short list.
        if info
            .as_ref()
            .and_then(|i| i.subagents.as_ref())
            .is_none_or(Vec::is_empty)
        {
            self.expanded.remove(&terminal);
        }
        if info.is_none() && branch.is_none() {
            self.infos.remove(&terminal);
        } else {
            self.infos.insert(terminal, (info, branch));
        }
    }

    /// A terminal's agent session id in the view: when it changes (a new agent session),
    /// its Subagents section goes back to the short list.
    pub(crate) fn follow_session(&mut self, terminal: TerminalId, session: Option<String>) {
        let before = self.sessions.insert(terminal, session.clone());
        if before.is_some_and(|before| before != session) {
            self.expanded.remove(&terminal);
        }
    }

    /// Whether a terminal's Subagents section shows the full list.
    pub(crate) fn expanded(&self, terminal: TerminalId) -> bool {
        self.expanded.contains(&terminal)
    }

    /// Shows a terminal's full list of subagents, or its short list.
    pub(crate) fn set_expanded(&mut self, terminal: TerminalId, expanded: bool) {
        if expanded {
            self.expanded.insert(terminal);
        } else {
            self.expanded.remove(&terminal);
        }
    }

    pub(crate) fn info(&self, terminal: TerminalId) -> Option<&AgentInfo> {
        self.infos
            .get(&terminal)
            .and_then(|(info, _)| info.as_ref())
    }

    pub(crate) fn branch(&self, terminal: TerminalId) -> Option<&str> {
        self.infos
            .get(&terminal)
            .and_then(|(_, branch)| branch.as_deref())
    }

    /// Forgets the terminals that are not in the session view any more: their infos, folds,
    /// scroll and hover.
    pub(crate) fn retain(&mut self, keep: impl Fn(TerminalId) -> bool) {
        self.infos.retain(|id, _| keep(*id));
        self.folds.retain(|id, _| keep(*id));
        self.scroll.borrow_mut().retain(|id, _| keep(*id));
        self.expanded.retain(|id| keep(*id));
        self.sessions.retain(|id, _| keep(*id));
        if self.hover.as_ref().is_some_and(|(id, _)| !keep(*id)) {
            self.hover = None;
        }
    }

    pub(crate) fn folded(&self, terminal: TerminalId, section: Section) -> bool {
        self.folds
            .get(&terminal)
            .and_then(|f| f.get(&section).copied())
            .unwrap_or_else(|| section.folded_at_first())
    }

    /// Folds an open section or opens a folded one.
    pub(crate) fn toggle(&mut self, terminal: TerminalId, section: Section) {
        let folded = self.folded(terminal, section);
        self.folds
            .entry(terminal)
            .or_default()
            .insert(section, !folded);
    }

    /// The first row of a terminal's scrolled content that shows, as stored (the layout keeps
    /// it within the content's ends).
    pub(crate) fn scrolled(&self, terminal: TerminalId) -> usize {
        self.scroll.borrow().get(&terminal).copied().unwrap_or(0)
    }

    /// The scroll of a terminal within `0..=max`, stored back so: what the layout shows.
    fn clamp_scroll(&self, terminal: TerminalId, max: usize) -> usize {
        let mut scroll = self.scroll.borrow_mut();
        match scroll.get_mut(&terminal) {
            Some(offset) => {
                *offset = (*offset).min(max);
                *offset
            }
            None => 0,
        }
    }

    /// Scrolls a terminal's content by `rows` (down when positive), within `0..=max`; `true`
    /// when it moved.
    pub(crate) fn scroll_by(&mut self, terminal: TerminalId, rows: i32, max: usize) -> bool {
        let from = self.scrolled(terminal).min(max);
        let step = usize::try_from(rows.unsigned_abs()).unwrap_or(usize::MAX);
        let to = if rows < 0 {
            from.saturating_sub(step)
        } else {
            from.saturating_add(step).min(max)
        };
        self.scroll.borrow_mut().insert(terminal, to);
        to != from
    }

    /// Starts the clock's timer when a clock shows: on the next whole second since `started`
    /// for a running subagent's clock, and when the first countdown's text changes (`now`
    /// being about the draw's time); the earlier of the two. A timer already armed for later
    /// is brought forward.
    pub(crate) fn arm_clock(&mut self, started: Instant, now: Instant) {
        let second = self.clock_seen.get().then(|| {
            let tick = CLOCK_TICK.as_nanos();
            let elapsed = now.saturating_duration_since(started).as_nanos();
            let next = (elapsed / tick + 1) * tick;
            started + Duration::from_nanos(u64::try_from(next).unwrap_or(u64::MAX))
        });
        let countdown = self
            .countdown_in
            .get()
            .map(|ms| now + Duration::from_millis(ms));
        let Some(at) = second.into_iter().chain(countdown).min() else {
            return;
        };
        if self.clock_at.is_none_or(|armed| at < armed) {
            self.clock_at = Some(at);
        }
    }

    /// Notes that a drawn countdown's text changes in `ms`: the first of them is kept.
    fn countdown(&self, ms: u64) {
        let first = self.countdown_in.get().map_or(ms, |seen| seen.min(ms));
        self.countdown_in.set(Some(first));
    }

    /// The clock's tick: `true` when the column redraws for it. A clock off screen only stops
    /// the timer; the draw that shows one again starts it.
    pub(crate) fn tick_clock(&mut self, started: Instant, now: Instant) -> bool {
        if !self.clock_at.is_some_and(|at| now >= at) {
            return false;
        }
        self.clock_at = None;
        if self.clock_seen.get() || self.countdown_in.get().is_some() {
            self.arm_clock(started, now);
            true
        } else {
            false
        }
    }
}

/// `text` without control characters: the daemon cleaned it, and the client does not rely on
/// that.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// The title in at most two rows (bold) of `cols` cells: whole words where they fit, the second row
/// cut with `…`. Wide characters are never split.
fn title_rows(text: &str, cols: u16) -> Vec<String> {
    let text = clean(text);
    let text = text.trim();
    if text.is_empty() || cols == 0 {
        return Vec::new();
    }
    if width(text) <= cols {
        return vec![text.to_string()];
    }
    let (mut end, mut cells) = (0, 0u16);
    for (i, c) in text.char_indices() {
        let w = width(c.encode_utf8(&mut [0; 4]));
        if cells + w > cols {
            break;
        }
        cells += w;
        end = i + c.len_utf8();
    }
    let fits = text.get(..end).unwrap_or_default();
    let next = text.get(end..).unwrap_or_default();
    let (first, rest) = match fits.rfind(' ') {
        Some(space) if space > 0 && !next.starts_with(' ') => (
            fits.get(..space).unwrap_or_default(),
            text.get(space + 1..).unwrap_or_default(),
        ),
        _ => (fits, next),
    };
    let mut rows = vec![first.trim_end().to_string()];
    let rest = rest.trim_start();
    if !rest.is_empty() {
        rows.push(truncate(rest, cols));
    }
    rows
}

/// The rows of a terminal's column above its last row, before they are cut to its height:
/// the title, then each section with something to show, one blank row between them. `cols`
/// is the width of the text, `now_ms` the client's clock (Unix milliseconds).
pub(crate) fn rows(
    view: &TerminalView,
    info: Option<&AgentInfo>,
    columns: &Columns,
    cols: u16,
    now_ms: u64,
) -> Vec<Row> {
    let mut out = Vec::new();
    let title = info
        .and_then(|i| i.title.as_deref())
        .or_else(|| view.agent.as_ref().and_then(|a| a.first_prompt.as_deref()));
    out.extend(
        title
            .map(|t| title_rows(t, cols))
            .unwrap_or_default()
            .into_iter()
            .map(Row::Title),
    );
    // While the agent shows a subagent: the way back, under the title.
    if info.is_some_and(|i| i.shown.is_some()) {
        out.push(Row::Back);
    }
    let pending: &[Part] = match (info, &view.agent) {
        (Some(info), _) => &info.pending,
        (None, Some(agent)) => agent_info::fills(agent.kind),
        (None, None) => &[],
    };
    for section in Section::ORDER {
        let waiting = pending.contains(&section.part());
        let body = if waiting {
            None
        } else {
            let expanded = columns.expanded(view.id);
            info.and_then(|i| body(section, i, (cols, now_ms), expanded))
        };
        if !waiting && body.is_none() {
            continue;
        }
        if !out.is_empty() {
            out.push(Row::Blank);
        }
        let folded = columns.folded(view.id, section);
        let Body { note, rows: lines } = body.unwrap_or_default();
        out.push(Row::Header {
            section,
            folded,
            note,
        });
        if folded {
            continue;
        }
        if waiting {
            out.push(Row::Pending);
        } else {
            out.extend(lines.into_iter().map(Row::Body));
        }
    }
    out
}

/// The cells of the column's text: the column without its padding, and without the bordered
/// look's line on its first column.
fn text_area(column: Rect, filled: bool) -> Rect {
    let line = u16::from(!filled);
    let x = column.x + line + PAD_X;
    let w = column.width.saturating_sub(line + 2 * PAD_X);
    Rect::new(
        x,
        column.y + PAD_TOP,
        w,
        column.height.saturating_sub(PAD_TOP),
    )
}

/// The terminal's directory row, when it has a directory.
fn has_dir(view: &TerminalView) -> bool {
    view.cwd.is_some()
}

/// The client's clock, in Unix milliseconds.
pub(crate) fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The time the columns are laid out at: the one `App::draw_frame` took for the frame on
/// screen (`Columns.drawn_ms`), so every column of a frame and the hit test after it use the
/// same; the client's clock before any frame (a test's draw).
fn frame_ms(app: &App) -> u64 {
    match app.columns.drawn_ms.get() {
        0 => unix_ms(),
        drawn => drawn,
    }
}

/// A column's rows as they are laid out in its text area: the fixed ones at the top (the
/// title and the blank row under it), then the scrolled ones, and the scroll.
struct Laid {
    /// The title's rows and the blank under them: they stay when the rest scrolls.
    fixed: Vec<Row>,
    /// Every row under them, scrolled or not.
    body: Vec<Row>,
    /// The first row of `body` that shows.
    offset: usize,
    /// The rows of `body` that fit between the fixed rows and the last row.
    room: usize,
}

impl Laid {
    /// The rows of `body` that show, without a blank row last.
    fn shown(&self) -> &[Row] {
        let end = (self.offset + self.room).min(self.body.len());
        let mut shown = self.body.get(self.offset..end).unwrap_or_default();
        while let Some((Row::Blank, rest)) = shown.split_last() {
            shown = rest;
        }
        shown
    }

    /// How far the content can scroll.
    fn max(&self) -> usize {
        self.body.len().saturating_sub(self.room)
    }
}

/// Lays terminal `view`'s column out in `area` (its text area) at `now_ms`, with its scroll.
fn lay(app: &App, view: &TerminalView, area: Rect, now_ms: u64) -> Laid {
    let info = app.columns.info(view.id);
    let mut body = rows(view, info, &app.columns, area.width, now_ms);
    let titled = body
        .iter()
        .take_while(|r| matches!(r, Row::Title(_) | Row::Back))
        .count();
    let fixed_len = titled + usize::from(titled > 0 && body.get(titled) == Some(&Row::Blank));
    let rest = body.split_off(fixed_len.min(body.len()));
    let mut fixed = body;
    let height = usize::from(area.height.saturating_sub(u16::from(has_dir(view))));
    fixed.truncate(height);
    let room = height - fixed.len();
    let mut laid = Laid {
        fixed,
        body: rest,
        offset: 0,
        room,
    };
    laid.offset = app.columns.clamp_scroll(view.id, laid.max());
    laid
}

/// How far terminal `view`'s column in `column` can scroll: its content's rows past the room.
pub(crate) fn scroll_max(app: &App, view: &TerminalView, column: Rect) -> usize {
    let area = text_area(column, app.filled());
    lay(app, view, area, frame_ms(app)).max()
}

/// What is on window row `y` of terminal `view`'s column (a header, `more…`, `show less` or a
/// subagent's row), laid out at the time of the last draw and with its scroll (so a row the
/// clock alone moved, or one scrolled into view, is where the screen shows it).
pub(crate) fn hit_at(app: &App, view: &TerminalView, column: Rect, y: u16) -> Option<Hit> {
    let area = text_area(column, app.filled());
    let i = usize::from(y.checked_sub(area.y)?);
    let laid = lay(app, view, area, frame_ms(app));
    let row = match i.checked_sub(laid.fixed.len()) {
        None => laid.fixed.get(i)?,
        Some(j) => laid.shown().get(j)?,
    };
    match row {
        Row::Header { section, .. } => Some(Hit::Header(*section)),
        Row::Back => Some(Hit::Back),
        Row::Body(BodyRow::Target { hit, .. }) => Some(hit.clone()),
        _ => None,
    }
}

/// The section whose header is on window row `y` of terminal `view`'s column.
#[cfg(test)]
pub(crate) fn header_at(app: &App, view: &TerminalView, column: Rect, y: u16) -> Option<Section> {
    match hit_at(app, view, column, y)? {
        Hit::Header(section) => Some(section),
        _ => None,
    }
}

/// The style of a tone on the column's `base` style.
fn tone(app: &App, base: Style, tone: Tone, bold: bool) -> Style {
    let surface = app.surface();
    let style = match tone {
        Tone::Text => base,
        Tone::Muted => base.fg(surface.muted()),
        Tone::Accent => base.fg(surface.accent()),
        Tone::Ok => base.fg(color(app.theme.ok)),
        Tone::Warning => base.fg(color(app.theme.warning)),
        Tone::Error => base.fg(color(app.theme.error)),
    };
    if bold {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    }
}

/// Writes `text` (cleaned, cut to `max` cells with `…`) at `x`; returns the cells it took.
fn put(buf: &mut Buffer, (x, y): (u16, u16), text: &str, max: u16, style: Style) -> u16 {
    if max == 0 {
        return 0;
    }
    let text = truncate(&clean(text), max);
    let (end, _) = buf.set_stringn(x, y, &text, usize::from(max), style);
    end.saturating_sub(x)
}

/// A mark's glyph for the client's tier: the Nerd Font one where the font has the symbols.
fn glyph(app: &App, mark: Mark) -> &'static str {
    icons::mark(mark, app.tier != crate::tier::Tier::Unicode)
}

/// Draws terminal `view`'s agent column in `column` (see `layout::agent_split`).
pub(crate) fn draw(buf: &mut Buffer, column: Rect, app: &App, view: &TerminalView) {
    let column = column.intersection(buf.area);
    if column.width == 0 || column.height == 0 {
        return;
    }
    let surface = app.surface();
    let filled = surface.filled;
    // The terminal's own text colour and background: the default ones.
    let default: protocol::Color = Default::default();
    let default = color(default);
    let base = if filled {
        Style::new().fg(default).bg(surface.shade(Shade::Panel))
    } else {
        Style::new().fg(default).bg(default)
    };
    Clear.render(column, buf);
    buf.set_style(column, base);
    if !filled {
        // The line of the gap columns, in the shape of `border_style`.
        let line = border_type(app.theme.border_style)
            .to_border_set()
            .vertical_left;
        for y in column.top()..column.bottom() {
            if let Some(cell) = buf.cell_mut((column.x, y)) {
                cell.set_symbol(line).set_fg(color(app.theme.border));
            }
        }
    }
    let area = text_area(column, filled);
    if area.width == 0 || area.height == 0 {
        return;
    }
    let laid = lay(app, view, area, frame_ms(app));
    let top = area.y + u16::try_from(laid.fixed.len()).unwrap_or(u16::MAX);
    let fixed = laid
        .fixed
        .iter()
        .enumerate()
        .map(|(i, row)| (area.y, i, row));
    let shown = laid
        .shown()
        .iter()
        .enumerate()
        .map(|(i, row)| (top, i, row));
    for (from, i, row) in fixed.chain(shown) {
        let y = from + u16::try_from(i).unwrap_or(u16::MAX);
        draw_row(buf, app, view, (column, area), y, row, base);
    }
    if laid.max() > 0 {
        let track = Rect::new(
            column.x + column.width - 1,
            top,
            1,
            u16::try_from(laid.room).unwrap_or(u16::MAX),
        );
        draw_scrollbar(buf, app, track, (laid.offset, laid.body.len()));
    }
    if has_dir(view) {
        let y = column.y + column.height - 1;
        draw_dir(buf, app, view, (area.x, y), area.width, base);
    }
    let titles = laid
        .fixed
        .iter()
        .filter(|r| matches!(r, Row::Title(_)))
        .count();
    let from = area.y + u16::try_from(titles).unwrap_or(u16::MAX);
    draw_edge(buf, app, view, column, from);
}

/// One row of the column at window row `y` of its text `area`.
fn draw_row(
    buf: &mut Buffer,
    app: &App,
    view: &TerminalView,
    (column, area): (Rect, Rect),
    y: u16,
    row: &Row,
    base: Style,
) {
    // A row that moves with the clock keeps its timer going while it shows.
    if let Row::Body(line) = row {
        match line.ticks() {
            Ticks::EverySecond => app.columns.clock_seen.set(true),
            Ticks::EveryMinute(ms) => app.columns.countdown(ms),
            Ticks::Never => {}
        }
    }
    match row {
        Row::Blank => {}
        Row::Title(text) => {
            put(
                buf,
                (area.x, y),
                text,
                area.width,
                tone(app, base, Tone::Text, true),
            );
        }
        Row::Back => {
            let style = lit(buf, app, (view, &Hit::Back), column, y, base);
            let left = [
                Piece::mark(Mark::Back, Tone::Accent),
                Piece::new(BACK, Tone::Accent),
            ];
            put_row(buf, app, (area.x, y), area.width, style, &left, None);
        }
        Row::Pending => {
            put(
                buf,
                (area.x, y),
                PENDING,
                area.width,
                tone(app, base, Tone::Muted, false),
            );
        }
        Row::Header {
            section,
            folded,
            note,
        } => {
            let style = lit(buf, app, (view, &Hit::Header(*section)), column, y, base);
            let caret = if *folded { Mark::Folded } else { Mark::Open };
            let mut left = vec![
                Piece::mark(caret, Tone::Text),
                Piece::new(section.name(), Tone::Text).bold(),
            ];
            left.extend(
                note.as_ref()
                    .map(|n| Piece::new(format!(" {n}"), Tone::Muted)),
            );
            put_row(buf, app, (area.x, y), area.width, style, &left, None);
        }
        Row::Body(BodyRow::Text { left, right, .. }) => {
            put_row(
                buf,
                app,
                (area.x, y),
                area.width,
                base,
                left,
                right.as_ref(),
            );
        }
        Row::Body(BodyRow::Bar { used, window }) => {
            draw_bar(
                buf,
                app,
                Rect::new(area.x, y, area.width, 1),
                base,
                (*used, *window),
            );
        }
        Row::Body(BodyRow::Lane {
            first,
            cells,
            tone: span,
            ..
        }) => {
            let x = area.x + sections::LANE_INDENT;
            let lane = area.width.saturating_sub(sections::LANE_INDENT);
            let dots = base.fg(color(app.theme.border));
            let span = tone(app, base, *span, false);
            for at in 0..lane {
                let on = at >= *first && at < first.saturating_add(*cells);
                if let Some(cell) = buf.cell_mut((x + at, y)) {
                    if on {
                        cell.set_symbol(LANE_SPAN).set_style(span);
                    } else {
                        cell.set_symbol(LANE_DOT).set_style(dots);
                    }
                }
            }
        }
        Row::Body(BodyRow::Target { hit, row }) => {
            let base = lit(buf, app, (view, hit), column, y, base);
            let base = selected(buf, app, (view, hit), (column, area), y, base);
            draw_row(
                buf,
                app,
                view,
                (column, area),
                y,
                &Row::Body((**row).clone()),
                base,
            );
        }
    }
}

/// Lights row `y` of the column when `hit` is under the pointer (and is lit at all), and
/// returns `base` on the row's background.
fn lit(
    buf: &mut Buffer,
    app: &App,
    (view, hit): (&TerminalView, &Hit),
    column: Rect,
    y: u16,
    base: Style,
) -> Style {
    let surface = app.surface();
    let hovered = app
        .columns
        .hover
        .as_ref()
        .is_some_and(|(id, h)| *id == view.id && h == hit);
    let kind = view.agent.as_ref().map(|a| a.kind);
    if !hit.lit(kind) || !hovered {
        return base;
    }
    let line = u16::from(!surface.filled);
    let band = Rect::new(column.x + line, y, column.width - line, 1);
    surface.hover_row(buf, band);
    buf.cell((band.x + 1, y)).map_or(base, |c| base.bg(c.bg))
}

/// Marks row `y` as the selected row when `hit` is a row of the subagent the agent shows
/// (`AgentInfo.shown`): `Surface::selected_row` from the column's first cell (after the
/// bordered look's line) to the end of the text, and returns `base` on its background.
fn selected(
    buf: &mut Buffer,
    app: &App,
    (view, hit): (&TerminalView, &Hit),
    (column, area): (Rect, Rect),
    y: u16,
    base: Style,
) -> Style {
    let Hit::Subagent(id) = hit else {
        return base;
    };
    let shown = app.columns.info(view.id).and_then(|i| i.shown.as_deref());
    if shown != Some(id.as_str()) {
        return base;
    }
    let surface = app.surface();
    let x = column.x + u16::from(!surface.filled);
    let band = Rect::new(x, y, (area.x + area.width).saturating_sub(x), 1);
    surface.selected_row(buf, band);
    buf.cell((area.x, y)).map_or(base, |c| base.bg(c.bg))
}

/// While the pointer is over the column's left padding or its drag runs: `│` in `accent` on
/// its first column, from below the title to the bottom (`fixed_titles` rows of title from
/// the text's top).
fn draw_edge(buf: &mut Buffer, app: &App, view: &TerminalView, column: Rect, from: u16) {
    if !app.column_edge_marked(view.id) {
        return;
    }
    let accent = app.surface().accent();
    for y in from..column.bottom() {
        if let Some(cell) = buf.cell_mut((column.x, y)) {
            cell.set_symbol(EDGE).set_fg(accent);
        }
    }
}

/// The scrollbar on `track`: its thumb in `border` where the shown rows are, of `len` rows
/// from `offset`.
fn draw_scrollbar(buf: &mut Buffer, app: &App, track: Rect, (offset, len): (usize, usize)) {
    let rows = usize::from(track.height);
    if rows == 0 || len <= rows {
        return;
    }
    let size = (rows * rows / len).clamp(1, rows);
    let start = (offset * (rows - size) + (len - rows) / 2) / (len - rows);
    let fg = color(app.theme.border);
    for i in start..(start + size).min(rows) {
        let y = track.y + u16::try_from(i).unwrap_or(u16::MAX);
        if let Some(cell) = buf.cell_mut((track.x, y)) {
            cell.set_symbol(THUMB).set_fg(fg);
        }
    }
}

/// `left` from `x`, and `right` against the right edge of `cols` cells: the right value
/// takes precedence, with one blank cell between, and the left text is cut with `…`.
fn put_row(
    buf: &mut Buffer,
    app: &App,
    (x, y): (u16, u16),
    cols: u16,
    base: Style,
    left: &[Piece],
    right: Option<&Piece>,
) {
    let right_cells = right.map_or(0, |r| r.cells().min(cols));
    if let Some(r) = right {
        let at = x + cols - right_cells;
        put_piece(buf, app, (at, y), r, right_cells, base);
    }
    let mut room = if right_cells > 0 {
        cols.saturating_sub(right_cells + 1)
    } else {
        cols
    };
    let mut at = x;
    for piece in left {
        // A mark that does not fit ends the row: nothing is drawn past a cut.
        if room == 0 || (piece.marked() && room < MARK_CELLS) {
            break;
        }
        let used = put_piece(buf, app, (at, y), piece, room, base);
        at += used;
        room -= used.min(room);
    }
}

/// One piece at `x`, in at most `max` cells: its text cut with `…`, or its mark and the blank
/// after it when both cells fit (none otherwise; `put_row` stops there). Returns the cells it
/// took.
fn put_piece(
    buf: &mut Buffer,
    app: &App,
    (x, y): (u16, u16),
    piece: &Piece,
    max: u16,
    base: Style,
) -> u16 {
    let style = tone(app, base, piece.tone, piece.bold);
    if piece.spinner {
        if max < MARK_CELLS {
            return 0;
        }
        // A running subagent: the loader the sidebar draws for a working agent, through the
        // sidebar's own slot (its image, or its glyph frames and a blank), which turns while
        // one is drawn.
        app.columns.spinning.set(true);
        let (slot, style) = icon_slot(app, Icon::Spinner, style);
        buf.set_stringn(x, y, &slot, usize::from(MARK_CELLS), style);
        return MARK_CELLS;
    }
    match piece.mark {
        Some(mark) if max >= MARK_CELLS => {
            buf.set_stringn(x, y, glyph(app, mark), 1, style);
            buf.set_stringn(x + 1, y, " ", 1, base);
            MARK_CELLS
        }
        Some(_) => 0,
        None => put(buf, (x, y), &piece.text, max, style),
    }
}

/// A bar across `rect`: `used / window` of its cells filled (at least one when `used > 0`)
/// in `accent`, the rest in `element` (filled look) or `muted` (bordered look). In the
/// `Unicode` tier the cells are `█` and `░` in those colours, else blank cells on them.
fn draw_bar(buf: &mut Buffer, app: &App, rect: Rect, base: Style, (used, window): (u64, u64)) {
    let filled_cells = sections::bar_cells(used, window, rect.width);
    let surface = app.surface();
    let rest = if surface.filled {
        surface.shade(Shade::Element)
    } else {
        surface.muted()
    };
    let glyphs = app.tier == crate::tier::Tier::Unicode;
    for (i, x) in (rect.left()..rect.right()).enumerate() {
        let on = u16::try_from(i).unwrap_or(u16::MAX) < filled_cells;
        let colour = if on { surface.accent() } else { rest };
        let Some(cell) = buf.cell_mut((x, rect.y)) else {
            continue;
        };
        if glyphs {
            cell.set_symbol(if on { BAR_ON } else { BAR_OFF })
                .set_style(base.fg(colour));
        } else {
            cell.set_symbol(" ").set_style(base.bg(colour));
        }
    }
}

/// The bar's glyphs in the `Unicode` tier.
const BAR_ON: &str = "█";
const BAR_OFF: &str = "░";

/// The last row: the directory (`~` for the home directory, cut from the left) in `muted`,
/// then `:<branch>`; a row too narrow loses the directory first.
fn draw_dir(
    buf: &mut Buffer,
    app: &App,
    view: &TerminalView,
    (x, y): (u16, u16),
    cols: u16,
    base: Style,
) {
    let Some(cwd) = &view.cwd else { return };
    let dir = clean(&display_path(cwd, app.home.as_deref()));
    let branch = app
        .columns
        .branch(view.id)
        .map(|b| format!(":{}", clean(b)));
    let tail = branch.as_deref().unwrap_or_default();
    let room = cols.saturating_sub(width(tail));
    let muted = tone(app, base, Tone::Muted, false);
    let used = if room > 0 {
        put(buf, (x, y), &cut_left(&dir, room), room, muted)
    } else {
        0
    };
    if !tail.is_empty() {
        put(buf, (x + used, y), tail, cols - used, base);
    }
}

#[cfg(test)]
#[path = "agent_column_tests.rs"]
mod tests;
