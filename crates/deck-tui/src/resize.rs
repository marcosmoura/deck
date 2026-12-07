//! Resizing a panel's terminals: the resize keys and their repeat, the reset, and dragging a
//! boundary (a gap column or a gap row) with the mouse. Pure, like the rest of the client:
//! it returns what to send.

use std::time::{Duration, Instant};

use deck_core::action::Action as Act;
use deck_core::layout::{self, Boundary, Direction, Ratios};
use deck_core::model::{PanelId, TerminalId};
use ratatui::crossterm::event as ct;

use crate::agent_column::PAD_X;
use crate::app::{App, Out};
use crate::grid::Grid;

/// How long after a resize key the next ones act without the prefix.
pub const REPEAT_FOR: Duration = Duration::from_secs(1);
/// A key's step, in per-mille of the boundary's span.
const STEP: i32 = 50;
/// The least time between two `SetRatios` sent while dragging.
pub const DRAG_EVERY: Duration = Duration::from_millis(33);

/// A boundary being dragged: a gap column, or a gap row.
#[derive(Debug)]
pub(crate) struct Drag {
    pub panel: PanelId,
    /// The terminal count the drag started with.
    pub n: usize,
    pub boundary: Boundary,
    /// Where the pointer grabbed the boundary, relative to the boundary's position.
    grab: i32,
    /// The ratios of the last `SetRatios` sent, and when.
    sent: Option<(Ratios, Instant)>,
    /// The last motion that came too soon after a send: `tick` applies it when the
    /// throttle's time is over, so the boundary ends on the pointer even when no other
    /// motion follows.
    held: Option<ct::MouseEvent>,
}

/// The sidebar's separator being dragged.
#[derive(Debug)]
pub(crate) struct SidebarDrag {
    /// When the width last changed, for the throttle.
    applied: Option<Instant>,
    /// The pointer's column of the last motion that came too soon; see [`Drag::held`].
    held: Option<u16>,
}

/// An agent column's left edge being dragged (DECK-59 sub-spec 11): the one width every agent
/// column takes, which the daemon keeps.
#[derive(Debug)]
pub(crate) struct ColumnDrag {
    /// The terminal whose column was grabbed: the width is clamped to its bounds.
    pub terminal: TerminalId,
    /// The width last sent, and when, for the throttle.
    sent: Option<(u16, Instant)>,
    /// The pointer's column of the last motion that came too soon; see [`Drag::held`].
    held: Option<u16>,
}

/// The position of `boundary` along its axis, in cells of the panel area, and where its span
/// starts (in the grid inside the padding, `layout::inset`).
fn edge(grid: &Grid, boundary: Boundary) -> (i32, i32) {
    let shape = layout::shape(grid.ids.len());
    let off = usize::from(shape.main);
    let inset = grid.inset();
    let at = |i: usize| grid.rects.get(i).copied().unwrap_or_default();
    let right = |i: usize| i32::from(at(i).x) + i32::from(at(i).width);
    match boundary {
        Boundary::Main => (right(0), i32::from(inset.x)),
        Boundary::Col(i) => (
            right(off + i),
            if shape.main {
                right(0)
            } else {
                i32::from(inset.x)
            },
        ),
        Boundary::Row(i) => (
            i32::from(at(off + (i + 1) * shape.cols).y),
            i32::from(inset.y),
        ),
    }
}

impl App {
    /// A resize key, after the prefix or in the repeat: moves the boundary the focused
    /// terminal's edge in that direction is on, and keeps the repeat going.
    pub(crate) fn resize_key(&mut self, dir: Direction, now: Instant) -> Vec<Out> {
        let Some(grid) = Grid::of(self).filter(Grid::several) else {
            return Vec::new();
        };
        // The repeat starts even when nothing moves, so a key held at the limit never
        // reaches the terminal.
        self.resize_until = Some(now + REPEAT_FOR);
        let n = grid.ids.len();
        let Some((boundary, sign)) = grid
            .focused
            .and_then(|from| layout::boundary_for(n, from, dir))
        else {
            return Vec::new();
        };
        let next = layout::resize(
            n,
            &grid.effective,
            boundary,
            sign * STEP,
            grid.area,
            layout::MIN_INNER,
            grid.gaps,
        );
        if next == grid.effective {
            return Vec::new();
        }
        vec![self.set_ratios(grid.panel, n, next)]
    }

    /// `reset_layout`: the default ratios for the panel's count.
    pub(crate) fn reset_layout(&mut self) -> Vec<Out> {
        self.resize_until = None;
        let Some(panel) = self.mirror.active_panel() else {
            return Vec::new();
        };
        let n = panel.terminals.len();
        let default = Ratios::default_for(n);
        if n < 2 || panel.ratios == default {
            return Vec::new();
        }
        vec![self.set_ratios(panel.id, n, default)]
    }

    /// `SetRatios`, whose refusal shows nothing: the next view puts things right.
    fn set_ratios(&mut self, panel: PanelId, n: usize, ratios: Ratios) -> Out {
        self.act_silent(Act::SetRatios { panel, n, ratios })
    }

    /// Whether a sidebar drag is on, or this event starts one on the separator; `Some` with
    /// what to send when the event is the drag's and must go no further.
    pub(crate) fn sidebar_drag_mouse(
        &mut self,
        event: ct::MouseEvent,
        now: Instant,
    ) -> Option<Vec<Out>> {
        use ct::MouseButton::Left;
        use ct::MouseEventKind as Kind;
        if self.sidebar_drag.is_some() {
            match event.kind {
                Kind::Drag(Left) => return Some(self.sidebar_drag_to(event.column, now, false)),
                Kind::Up(Left) => {
                    let outs = self.sidebar_drag_to(event.column, now, true);
                    self.sidebar_drag = None;
                    self.dirty = true;
                    // The separator moved: the pointer may be on it, or on a row now.
                    self.refresh_hover();
                    return Some(outs);
                }
                // The release was lost: the drag is over, and this event is handled as usual.
                Kind::Moved | Kind::Down(_) => {
                    self.sidebar_drag = None;
                    self.dirty = true;
                }
                _ => return Some(Vec::new()),
            }
        }
        if event.kind == Kind::Down(Left) && self.on_separator(event.column, event.row) {
            self.sidebar_drag = Some(SidebarDrag {
                applied: None,
                held: None,
            });
            self.dirty = true;
            return Some(Vec::new());
        }
        None
    }

    /// Moves the separator to the pointer, at most every [`DRAG_EVERY`] except on release,
    /// and tells the daemon the new panel area.
    fn sidebar_drag_to(&mut self, column: u16, now: Instant, release: bool) -> Vec<Out> {
        let width = layout::clamp_sidebar_width(self.size.0, column);
        let Some(drag) = self.sidebar_drag.as_mut() else {
            return Vec::new();
        };
        let due = release
            || drag
                .applied
                .is_none_or(|at| now.saturating_duration_since(at) >= DRAG_EVERY);
        drag.held = (!due).then_some(column);
        if width == self.sidebar_width || !due {
            return Vec::new();
        }
        drag.applied = Some(now);
        self.sidebar_width = width;
        self.dirty = true;
        vec![self.viewport_msg()]
    }

    /// Whether a drag is on, or this event starts one; `Some` with what to send when the
    /// event is the drag's and must go no further.
    pub(crate) fn drag_mouse(&mut self, event: ct::MouseEvent, now: Instant) -> Option<Vec<Out>> {
        use ct::MouseButton::Left;
        use ct::MouseEventKind as Kind;
        if self.drag.is_some() {
            match event.kind {
                Kind::Drag(Left) => return Some(self.drag_to(event, now, false)),
                Kind::Up(Left) => {
                    let outs = self.drag_to(event, now, true);
                    self.drag = None;
                    self.dirty = true;
                    return Some(outs);
                }
                // The release was lost (outside the window, or under an overlay): the drag
                // is over, and this event is handled as usual.
                Kind::Moved | Kind::Down(_) => {
                    self.drag = None;
                    self.dirty = true;
                }
                _ => return Some(Vec::new()),
            }
        }
        if event.kind != Kind::Down(Left) {
            return None;
        }
        let grid = Grid::of(self).filter(Grid::several)?;
        let x = event.column.checked_sub(self.sidebar_cols())?;
        if event.column >= self.size.0
            || event.row >= self.size.1
            || self.bar_covers(event.column, event.row)
        {
            return None;
        }
        let boundary = layout::hit_boundary(
            grid.area,
            grid.ids.len(),
            &grid.effective,
            grid.gaps,
            (x, event.row),
        )?;
        let (at, _) = edge(&grid, boundary);
        let pointer = if matches!(boundary, Boundary::Row(_)) {
            i32::from(event.row)
        } else {
            i32::from(x)
        };
        self.drag = Some(Drag {
            panel: grid.panel,
            n: grid.ids.len(),
            boundary,
            grab: pointer - at,
            sent: None,
            held: None,
        });
        self.dirty = true;
        Some(Vec::new())
    }

    /// Follows the pointer: the boundary goes where it is (the gap column or the gap row
    /// lands on the pointer's cell), at most every [`DRAG_EVERY`] except on release.
    fn drag_to(&mut self, event: ct::MouseEvent, now: Instant, release: bool) -> Vec<Out> {
        let Some(drag) = &self.drag else {
            return Vec::new();
        };
        let (panel, n, boundary, grab) = (drag.panel, drag.n, drag.boundary, drag.grab);
        let grid = Grid::of(self).filter(|g| g.panel == panel && g.ids.len() == n);
        let Some(grid) = grid else {
            // The panel changed under the drag.
            self.drag = None;
            self.dirty = true;
            return Vec::new();
        };
        let column = i32::from(event.column) - i32::from(self.sidebar_cols());
        let pointer = if matches!(boundary, Boundary::Row(_)) {
            i32::from(event.row)
        } else {
            column
        };
        let (_, start) = edge(&grid, boundary);
        let pos = u16::try_from((pointer - grab - start).max(0)).unwrap_or(u16::MAX);
        let next = layout::ratio_at(
            grid.area,
            n,
            &grid.effective,
            boundary,
            pos,
            layout::MIN_INNER,
            grid.gaps,
        );
        let Some(drag) = self.drag.as_mut() else {
            return Vec::new();
        };
        let (last, since) = match &drag.sent {
            Some((r, at)) => (r, Some(*at)),
            None => (&grid.effective, None),
        };
        let due = release || since.is_none_or(|at| now.saturating_duration_since(at) >= DRAG_EVERY);
        drag.held = (!due).then_some(event);
        if next == *last || !due {
            return Vec::new();
        }
        drag.sent = Some((next.clone(), now));
        vec![self.set_ratios(panel, n, next)]
    }

    /// The agent column whose left padding (its first [`PAD_X`] columns) holds the window
    /// cell, and that column's rect and terminal index in `grid`.
    fn column_edge_at(&self, grid: &Grid, column: u16, row: u16) -> Option<TerminalId> {
        let x = column.checked_sub(self.sidebar_cols())?;
        if column >= self.size.0 || row >= self.size.1 || self.bar_covers(column, row) {
            return None;
        }
        let i = grid.hit(x, row)?;
        let rect = grid.column(i)?;
        let on = x >= rect.x && x - rect.x < PAD_X && row >= rect.y && row - rect.y < rect.height;
        on.then(|| grid.ids.get(i).copied()).flatten()
    }

    /// Sets the agent column whose left padding is under the pointer (its resize mark shows).
    pub(crate) fn set_column_edge(&mut self, column: u16, row: u16) {
        let edge = Grid::of(self).and_then(|g| self.column_edge_at(&g, column, row));
        if self.columns.edge != edge {
            self.columns.edge = edge;
            self.dirty = true;
        }
    }

    /// Whether terminal `terminal`'s column shows its resize mark: the pointer on its left
    /// padding, or its drag on.
    pub(crate) fn column_edge_marked(&self, terminal: TerminalId) -> bool {
        self.columns.edge == Some(terminal)
            || self
                .column_drag
                .as_ref()
                .is_some_and(|d| d.terminal == terminal)
    }

    /// Whether an agent column's drag is on, or this event starts one on a column's left
    /// padding; `Some` with what to send when the event is the drag's and must go no further
    /// (a press there focuses nothing and reaches no program).
    pub(crate) fn column_drag_mouse(
        &mut self,
        event: ct::MouseEvent,
        now: Instant,
    ) -> Option<Vec<Out>> {
        use ct::MouseButton::Left;
        use ct::MouseEventKind as Kind;
        if self.column_drag.is_some() {
            match event.kind {
                Kind::Drag(Left) => return Some(self.column_drag_to(event.column, now, false)),
                Kind::Up(Left) => {
                    let outs = self.column_drag_to(event.column, now, true);
                    self.column_drag = None;
                    self.dirty = true;
                    self.set_column_edge(event.column, event.row);
                    return Some(outs);
                }
                // The release was lost: the drag is over, and this event is handled as usual.
                Kind::Moved | Kind::Down(_) => {
                    self.column_drag = None;
                    self.dirty = true;
                }
                _ => return Some(Vec::new()),
            }
        }
        if event.kind != Kind::Down(Left) {
            return None;
        }
        let grid = Grid::of(self)?;
        let terminal = self.column_edge_at(&grid, event.column, event.row)?;
        self.column_drag = Some(ColumnDrag {
            terminal,
            sent: None,
            held: None,
        });
        self.swallow_release = true;
        self.dirty = true;
        Some(Vec::new())
    }

    /// The column's left edge follows the pointer: the width that puts it on the pointer's
    /// column, clamped to the dragged terminal's bounds, sent at most every [`DRAG_EVERY`]
    /// except on release.
    fn column_drag_to(&mut self, column: u16, now: Instant, release: bool) -> Vec<Out> {
        let Some(drag) = &self.column_drag else {
            return Vec::new();
        };
        let terminal = drag.terminal;
        let grid = Grid::of(self);
        let found = grid
            .as_ref()
            .and_then(|g| Some((g, g.ids.iter().position(|t| *t == terminal)?)));
        let Some((grid, i)) = found else {
            // The terminal left the panel under the drag.
            self.column_drag = None;
            self.dirty = true;
            return Vec::new();
        };
        let n = grid.ids.len();
        let rect = grid.rects.get(i).copied().unwrap_or_default();
        let Some((low, high)) = layout::agent_width_bounds(rect, n, grid.area, grid.gaps) else {
            // No room for a column: nothing to send, and no held motion whose time would
            // stay due (the tick would come back at once, for ever).
            if let Some(drag) = self.column_drag.as_mut() {
                drag.held = None;
            }
            return Vec::new();
        };
        // The column reaches the right edge of its terminal's inner rect.
        let inner = layout::inner(rect, n, grid.area, grid.gaps.for_terminal(true));
        let right = i32::from(inner.x) + i32::from(inner.width);
        let pointer = i32::from(column) - i32::from(self.sidebar_cols());
        let width =
            u16::try_from((right - pointer).clamp(i32::from(low), i32::from(high))).unwrap_or(low);
        let current = grid
            .columns
            .get(i)
            .copied()
            .flatten()
            .unwrap_or(self.config.agent_sidebar.width);
        let Some(drag) = self.column_drag.as_mut() else {
            return Vec::new();
        };
        let (last, since) = match drag.sent {
            Some((w, at)) => (w, Some(at)),
            None => (current, None),
        };
        let due = release || since.is_none_or(|at| now.saturating_duration_since(at) >= DRAG_EVERY);
        drag.held = (!due).then_some(column);
        if width == last || !due {
            return Vec::new();
        }
        drag.sent = Some((width, now));
        vec![self.act_silent(Act::SetAgentSidebarWidth { terminal, width })]
    }

    /// When a held drag motion is due: the end of the throttle's time after the last send.
    pub(crate) fn drag_deadline(&self) -> Option<Instant> {
        let grid = self
            .drag
            .as_ref()
            .filter(|d| d.held.is_some())
            .and_then(|d| d.sent.as_ref())
            .map(|(_, at)| *at + DRAG_EVERY);
        let side = self
            .sidebar_drag
            .as_ref()
            .filter(|d| d.held.is_some())
            .and_then(|d| d.applied)
            .map(|at| at + DRAG_EVERY);
        let column = self
            .column_drag
            .as_ref()
            .filter(|d| d.held.is_some())
            .and_then(|d| d.sent)
            .map(|(_, at)| at + DRAG_EVERY);
        grid.into_iter().chain(side).chain(column).min()
    }

    /// Applies the held drag motions whose throttle time is over.
    pub(crate) fn drag_tick(&mut self, now: Instant) -> Vec<Out> {
        let mut outs = Vec::new();
        let due = |at: Option<Instant>| at.is_some_and(|at| now >= at + DRAG_EVERY);
        if let Some(drag) = &self.drag
            && let Some(event) = drag.held
            && due(drag.sent.as_ref().map(|(_, at)| *at))
        {
            outs.extend(self.drag_to(event, now, false));
        }
        if let Some(drag) = &self.sidebar_drag
            && let Some(column) = drag.held
            && due(drag.applied)
        {
            outs.extend(self.sidebar_drag_to(column, now, false));
        }
        if let Some(drag) = &self.column_drag
            && let Some(column) = drag.held
            && due(drag.sent.map(|(_, at)| at))
        {
            outs.extend(self.column_drag_to(column, now, false));
        }
        outs
    }
}
