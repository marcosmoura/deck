//! The active panel's grid as the client sees it: the daemon's layout, from the viewport it
//! sized the terminals for, shared by drawing and the mouse.

use deck_core::layout::{self, Boundary, Gaps, Ratios, Rect, Split};
use deck_core::model::{PanelId, TerminalId};

use crate::app::App;

#[derive(Debug)]
pub(crate) struct Grid {
    pub panel: PanelId,
    /// The panel area of the layout viewport, which the rects fill.
    pub area: Rect,
    /// The gaps of the config (`gaps`), which the daemon sizes the PTYs with too.
    pub gaps: Gaps,
    /// The ratios the rects were laid out with: the stored ones, clamped to the viewport.
    pub effective: Ratios,
    pub ids: Vec<TerminalId>,
    /// Per terminal, whether a coding agent runs in it: its screen has no padding
    /// (`Gaps::for_terminal`), as the daemon sized it.
    pub agents: Vec<bool>,
    /// Per terminal, the width of its agent column when it shows one (a hooked agent whose
    /// column is not hidden, `[agent_sidebar] enabled`); the window may still be too small.
    pub columns: Vec<Option<u16>>,
    /// One rect per terminal, in cells of the panel area (the layout viewport).
    pub rects: Vec<Rect>,
    pub focused: Option<usize>,
}

impl Grid {
    /// The grid of the active panel; `None` without one.
    pub fn of(app: &App) -> Option<Self> {
        let panel = app.mirror.active_panel()?;
        let (cols, rows) = app
            .mirror
            .view()
            .and_then(|v| v.layout_viewport)
            .unwrap_or_else(|| app.viewport());
        let n = panel.terminals.len();
        let area = Rect::new(0, 0, cols, rows);
        // The width the user dragged every agent column to, which the daemon keeps.
        let dragged = app.mirror.view().and_then(|v| v.agent_sidebar_width);
        let gaps = Gaps::new(app.config.gaps, app.config.padding);
        let effective = layout::fit(
            area,
            n,
            &panel.ratios,
            layout::MIN_INNER.0,
            layout::MIN_INNER.1,
            gaps,
        );
        let rects = layout::layout(layout::inset(area, n, gaps), n, &effective);
        Some(Self {
            panel: panel.id,
            area,
            gaps,
            effective,
            ids: panel.terminals.iter().map(|t| t.id).collect(),
            agents: panel.terminals.iter().map(|t| t.agent.is_some()).collect(),
            columns: panel
                .terminals
                .iter()
                .map(|t| {
                    let hooked = t.agent.is_some() && t.hooked;
                    app.config
                        .agent_sidebar
                        .column(hooked, t.info_hidden, dragged)
                })
                .collect(),
            rects,
            focused: panel
                .terminals
                .iter()
                .position(|t| Some(t.id) == panel.focused_terminal),
        })
    }

    /// With two or more terminals each one has a title row, and a gap column and a gap row
    /// unless it ends at the grid's right or bottom edge; a single one has none of them.
    pub fn several(&self) -> bool {
        self.ids.len() >= 2
    }

    /// The grid's area: the panel area without the gap beside the sidebar (`layout::inset`).
    pub fn inset(&self) -> Rect {
        layout::inset(self.area, self.ids.len(), self.gaps)
    }

    /// The block of terminal `i`: its title row and its screen, the cells on its shade
    /// (`layout::block`).
    pub fn block(&self, i: usize) -> Rect {
        let r = self.rects.get(i).copied().unwrap_or_default();
        layout::block(r, self.ids.len(), self.area, self.gaps)
    }

    /// The screen of terminal `i` and its agent column (`layout::terminal_split`, what the
    /// daemon sized its PTY from).
    pub fn split(&self, i: usize) -> Split {
        let r = self.rects.get(i).copied().unwrap_or_default();
        let agent = self.agents.get(i).copied().unwrap_or(false);
        let column = self.columns.get(i).copied().flatten();
        layout::terminal_split(r, self.ids.len(), self.area, self.gaps, agent, column)
    }

    /// The cells of terminal `i` that show its screen: `layout::inner`, the rect the daemon
    /// sized its PTY from, without padding while an agent runs in it, and without its agent
    /// column.
    pub fn inner(&self, i: usize) -> Rect {
        self.split(i).term()
    }

    /// The agent column of terminal `i`, right of its screen, when it has one.
    pub fn column(&self, i: usize) -> Option<Rect> {
        self.split(i).column()
    }

    /// The title row of terminal `i`: its block's top row, above its screen. `None` for a
    /// single terminal, and for a block too low to have one.
    pub fn title(&self, i: usize) -> Option<Rect> {
        self.rects.get(i)?;
        let (block, inner) = (self.block(i), self.inner(i));
        // A single terminal's screen can start below its block's top row too: its padding.
        (self.several() && inner.y > block.y && block.width > 0)
            .then(|| Rect::new(block.x, block.y, block.width, 1))
    }

    /// The gap columns of terminal `i`: the last columns of its rect, over the rect's whole
    /// height (its gap row included). `None` for a terminal that ends at the grid's right
    /// edge, and without gaps.
    pub fn gap(&self, i: usize) -> Option<Rect> {
        let r = self.rects.get(i).copied()?;
        let block = self.block(i);
        (self.several() && block.width < r.width)
            .then(|| Rect::new(r.x + block.width, r.y, r.width - block.width, r.height))
    }

    /// The gap row of terminal `i`: the last row of its rect, over the rect's whole width
    /// (where it crosses its gap columns included). `None` for a terminal that ends at the
    /// grid's bottom edge, and without gaps.
    pub fn gap_row(&self, i: usize) -> Option<Rect> {
        let r = self.rects.get(i).copied()?;
        let block = self.block(i);
        (self.several() && block.height < r.height)
            .then(|| Rect::new(r.x, r.y + block.height, r.width, r.height - block.height))
    }

    /// The terminal whose block holds a cell of the panel area: the padding and the gaps
    /// belong to none.
    pub fn hit(&self, x: u16, y: u16) -> Option<usize> {
        (0..self.rects.len()).find(|&i| {
            let b = self.block(i);
            x >= b.x
                && y >= b.y
                && u32::from(x) < u32::from(b.x) + u32::from(b.width)
                && u32::from(y) < u32::from(b.y) + u32::from(b.height)
        })
    }

    /// What `boundary` is drawn on while it is dragged: for a boundary between columns the
    /// gap columns of the terminals left of it, for one between rows the gap rows of the
    /// terminals above it.
    pub fn boundary_rects(&self, boundary: Boundary) -> Vec<Rect> {
        let (before, _) = self.sides(boundary);
        before
            .into_iter()
            .filter_map(|i| match boundary {
                Boundary::Row(_) => self.gap_row(i),
                Boundary::Main | Boundary::Col(_) => self.gap(i),
            })
            .collect()
    }

    /// The terminals on either side of `boundary`: `(before, after)`, left and right of a
    /// boundary between columns, above and below one between rows.
    pub fn sides(&self, boundary: Boundary) -> (Vec<usize>, Vec<usize>) {
        let shape = layout::shape(self.ids.len());
        let off = usize::from(shape.main);
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for i in 0..self.rects.len() {
            let (col, row) = if shape.main && i == 0 {
                (None, None)
            } else {
                let g = i - off;
                (Some(g % shape.cols), Some(g / shape.cols))
            };
            // Whether this rect is before (Some(true)) or after (Some(false)) the boundary.
            let side = match boundary {
                Boundary::Main if i == 0 => Some(true),
                Boundary::Main => (col == Some(0)).then_some(false),
                Boundary::Col(c) => col.and_then(|x| match x {
                    x if x == c => Some(true),
                    x if x == c + 1 => Some(false),
                    _ => None,
                }),
                Boundary::Row(c) => row.and_then(|y| match y {
                    y if y == c => Some(true),
                    y if y == c + 1 => Some(false),
                    _ => None,
                }),
            };
            match side {
                Some(true) => before.push(i),
                Some(false) => after.push(i),
                None => {}
            }
        }
        (before, after)
    }
}
