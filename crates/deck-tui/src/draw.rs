//! Drawing: the terminal's frame and contents, the overlays and the too-small message.
//! Every colour and glyph of deck's own UI comes from the [`Theme`].

use deck_core::model::{TerminalId, TerminalView};
use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use deck_core::layout::Boundary;
use deck_core::protocol::{CursorShape, ImageScreen, Modes, Placement, PlacementKind};
use deck_core::theme::{BorderStyle, Theme};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::{BorderType, Clear, Widget};

use deck_core::icons::Icon;

use crate::agent;
use crate::app::{App, too_small};
pub(crate) use crate::convert::{color, downsample, style};
use crate::convert::{image_id_color, program_id_color};
use crate::diacritics::{COUNT, DIACRITICS, PLACEHOLDER, diacritic};
use crate::graphics::Images;
use crate::grid::Grid;
use crate::input::Action;
use crate::links::{Link, LinkTable};
use crate::mirror::TermMirror;
use crate::sidebar;
use crate::surface::Shade;

pub const TOO_SMALL: &str = "deck: window too small";

pub(crate) fn width(text: &str) -> u16 {
    u16::try_from(Span::raw(text).width()).unwrap_or(u16::MAX)
}

/// `text` cut to at most `max` columns, with `…` in place of what was cut.
pub(crate) fn truncate(text: &str, max: u16) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    for c in text.chars() {
        let next = format!("{out}{c}");
        if width(&next) + 1 > max {
            break;
        }
        out = next;
    }
    if max > 0 {
        out.push('…');
    }
    out
}

/// Draws the whole screen; the cursor is shown where the focused terminal's cursor is (the
/// client draws through `App::draw_frame`).
#[cfg(test)]
pub fn draw(frame: &mut Frame, app: &App) {
    if let Some(pos) = draw_screen(frame, app) {
        frame.set_cursor_position(pos);
    }
}

/// Draws the whole screen and returns where the cursor goes, if it is shown.
pub(crate) fn draw_screen(frame: &mut Frame, app: &App) -> Option<Position> {
    let theme = &app.theme;
    let area = frame.area();
    app.links.borrow_mut().clear();
    app.detected
        .borrow_mut()
        .retain(|id| app.mirror.terminal(id).is_some());
    app.under_backdrop.set(false);
    if too_small((area.width, area.height)) {
        draw_too_small(frame.buffer_mut(), area);
        return None;
    }
    // The dialogs go over everything else, in this order: the session picker, the restore
    // dialog, the new-panel dialog, the command palette, the directory picker, then a confirmation or a one-line
    // input. In the filled look the rest of the screen is darkened behind the topmost one:
    // the backdrop.
    let picker = app.picker_layout();
    let restore = app.restore_shown();
    let menu = app.menu_layout();
    let palette = app.palette_layout();
    let dirs = app.dirs_layout();
    let dialog = app.shown_dialog();
    let rects = [
        picker.map(|layout| layout.frame.rect),
        restore.as_ref().map(|(layout, _)| layout.frame.rect),
        menu.map(|layout| layout.frame.rect),
        palette.map(|layout| layout.frame.rect),
        dirs.as_ref().map(|layout| layout.frame.rect),
        dialog.as_ref().map(|shown| shown.frame.rect),
    ];
    let top = rects.iter().rposition(Option::is_some);
    app.under_backdrop.set(top.is_some() && app.filled());
    let side = app.sidebar_cols();
    if side > 0 {
        sidebar::draw(
            frame.buffer_mut(),
            Rect::new(0, 0, side - 1, area.height),
            app,
            theme,
        );
    }
    let panel = Rect::new(side, 0, area.width - side, area.height);
    let cursor = if app.panel_area_empty() {
        draw_empty(frame.buffer_mut(), panel, app, theme);
        None
    } else {
        draw_panel(frame.buffer_mut(), panel, app)
    };
    // The hover tooltip of a sidebar row goes over the panels, under every overlay.
    sidebar::draw_tip(frame.buffer_mut(), app);
    crate::context::draw(frame.buffer_mut(), app);
    crate::bar::draw(frame.buffer_mut(), app);
    for (i, rect) in rects.iter().enumerate() {
        let Some(rect) = rect else { continue };
        let buf = frame.buffer_mut();
        // Everything under the topmost dialog is drawn, a dialog under it too: the backdrop
        // darkens it, and the topmost dialog goes over it undarkened.
        if Some(i) == top && app.under_backdrop.replace(false) {
            crate::dialog::darken(buf, &app.outer, *rect);
        }
        let on_top = Some(i) == top;
        match i {
            0 => {
                if let Some(layout) = &picker {
                    crate::picker::draw(buf, app, layout, on_top);
                }
            }
            1 => {
                if let Some((layout, items)) = &restore {
                    crate::restore::draw(buf, app, layout, items, on_top);
                }
            }
            2 => {
                if let Some(layout) = &menu {
                    crate::menu::draw(buf, app, layout, on_top);
                }
            }
            3 => {
                if let Some(layout) = &palette {
                    crate::palette::draw(buf, app, layout, on_top);
                }
            }
            4 => {
                if let Some(layout) = &dirs {
                    crate::navigator::draw(buf, app, layout, on_top);
                }
            }
            _ => {
                if let Some(shown) = &dialog {
                    crate::modal::draw_dialog(buf, app, shown);
                }
            }
        }
    }
    // The toasts go over everything, the dialog and its backdrop included, undarkened.
    crate::toast::draw(frame.buffer_mut(), app);
    // Everything is drawn: a linked cell an overlay covers loses its link; the others get
    // their mark.
    app.links
        .borrow_mut()
        .settle(frame.buffer_mut(), color(theme.muted));
    if !app.truecolor {
        downsample(frame.buffer_mut());
    }
    // The cursor stays hidden on a cell the floating bar or a toast covers.
    cursor.filter(|pos| {
        !app.overlay_open() && !app.bar_covers(pos.x, pos.y) && !app.toast_covers(pos.x, pos.y)
    })
}

/// The ratatui border set of a theme's border style.
pub(crate) fn border_type(style: BorderStyle) -> BorderType {
    match style {
        BorderStyle::Rounded => BorderType::Rounded,
        BorderStyle::Plain => BorderType::Plain,
        BorderStyle::Thick => BorderType::Thick,
        BorderStyle::Double => BorderType::Double,
    }
}

/// `base` as a selected row: the theme's selection colours, or reversed while both are
/// `default`.
pub(crate) fn selection(theme: &Theme, base: Style) -> Style {
    let none = Default::default();
    if theme.selection_fg == none && theme.selection_bg == none {
        base.add_modifier(Modifier::REVERSED)
    } else {
        base.fg(color(theme.selection_fg))
            .bg(color(theme.selection_bg))
    }
}

/// The message centered in a panel area that has no panel.
fn draw_empty(buf: &mut Buffer, panel: Rect, app: &App, theme: &Theme) {
    let label = |action| app.bindings.key_label(action).unwrap_or_default();
    let text = match app.mirror.active_project() {
        Some(p) => format!(
            "No panels in {} — {} to create one",
            p.name,
            label(Action::NewPanel)
        ),
        None => format!("No spaces — {} to add one", label(Action::NewProject)),
    };
    let text = truncate(&text, panel.width);
    let x = panel.x + panel.width.saturating_sub(width(&text)) / 2;
    buf.set_stringn(
        x,
        panel.y + panel.height / 2,
        &text,
        usize::from(panel.width),
        Style::new().fg(color(theme.muted)),
    );
}

fn draw_too_small(buf: &mut Buffer, area: Rect) {
    let mut lines: Vec<String> = Vec::new();
    for word in TOO_SMALL.split(' ') {
        match lines.last_mut() {
            Some(last) if width(last) + 1 + width(word) <= area.width => {
                last.push(' ');
                last.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    let rows = u16::try_from(lines.len())
        .unwrap_or(u16::MAX)
        .min(area.height);
    let top = area.y + (area.height - rows) / 2;
    for (i, line) in lines.iter().take(usize::from(rows)).enumerate() {
        let x = area.x + area.width.saturating_sub(width(line)) / 2;
        let y = top + u16::try_from(i).unwrap_or(0);
        buf.set_stringn(x, y, line, usize::from(area.width), Style::new());
    }
}

/// Lays the terminal out for the size the daemon used, then copies the part that fits the
/// panel area; returns the cursor position when it is visible there.
fn draw_panel(buf: &mut Buffer, panel: Rect, app: &App) -> Option<Position> {
    let (vw, vh) = app
        .mirror
        .view()
        .and_then(|v| v.layout_viewport)
        .unwrap_or((panel.width, panel.height));
    if vw == 0 || vh == 0 {
        return None;
    }
    let mut tmp = Buffer::empty(Rect::new(0, 0, vw, vh));
    // In the filled look the gaps beside the sidebar and between the terminals are the
    // terminal's background written as a colour, not its default: a terminal with a
    // translucent background shows what is behind the window through default cells.
    if app.filled() {
        let back = Style::new().bg(crate::convert::rgb(app.outer.back()));
        tmp.set_style(tmp.area, back);
        buf.set_style(panel, back);
    }
    let from = app.links.borrow().pending();
    let cursor = Grid::of(app).and_then(|grid| draw_grid(&mut tmp, &grid, app));

    let (cw, ch) = (vw.min(panel.width), vh.min(panel.height));
    app.links
        .borrow_mut()
        .crop(from, (cw, ch), (panel.x, panel.y));
    for y in 0..ch {
        for x in 0..cw {
            let cell = std::mem::take(&mut tmp[(x, y)]);
            // A wide character cut in half by the crop would spill over.
            if x + 1 == cw && x + 1 < vw && width(cell.symbol()) > 1 {
                buf[(panel.x + x, panel.y + y)].set_symbol(" ");
            } else {
                buf[(panel.x + x, panel.y + y)] = cell;
            }
        }
    }

    let Position { x, y } = cursor?;
    (x < cw && y < ch).then_some(Position::new(panel.x + x, panel.y + y))
}

/// What a terminal is called in its title row: its title, else its program, after
/// `<kind> · ` when an agent runs in it.
fn terminal_label(view: &TerminalView, kind: Option<&str>) -> String {
    let name = view
        .title
        .as_deref()
        .filter(|t| !t.is_empty())
        .unwrap_or(&view.program);
    match kind {
        Some(kind) => format!("{kind} · {name}"),
        None => name.to_string(),
    }
}

/// The column of a title row its number starts in: after the bar's cell and a blank.
const TITLE_NUMBER_X: u16 = 2;
/// The blank columns a title row ends with, after the status mark or the name.
const TITLE_END: u16 = 2;

/// One terminal's title row: what it shows and how it is marked.
struct Title<'a> {
    view: &'a TerminalView,
    /// The terminal's place in the panel, from 1.
    number: usize,
    focused: bool,
    /// The row boundary above the terminal is being dragged: the bordered look draws its
    /// rule in `accent` (the filled look marks the gap row instead).
    dragged: bool,
}

/// `text` in `style` from column `x` of the title row `row`, cut at the row's end; returns
/// the column after it.
fn title_text(buf: &mut Buffer, row: Rect, x: u16, text: &str, style: Style) -> u16 {
    if x >= row.width {
        return x;
    }
    let (end, _) = buf.set_stringn(row.x + x, row.y, text, usize::from(row.width - x), style);
    end - row.x
}

/// The title row of a terminal of a grid of several, in `row`: the bar of the focused one,
/// the number, the program's icon, the name and, at the right, the status mark (see
/// `docs/features/layout.md#the-grid`). Filled look: on the `element` shade when focused,
/// else `panel` (one with its block). Bordered look: over a rule in the border colours, with
/// no bar, in `accent` while the row boundary above it is dragged.
fn draw_title(buf: &mut Buffer, row: Rect, app: &App, title: &Title<'_>) {
    let (theme, surface, view) = (&app.theme, app.surface(), title.view);
    let muted = surface.muted();
    let exited = view.exit_status.is_some();
    // The row's cells, then the styles of the icon and of the name on them.
    let (base, icon, name) = if surface.filled {
        let shade = if title.focused {
            Shade::Element
        } else {
            Shade::Panel
        };
        // The terminal's own text colour: the default foreground.
        let text: deck_core::protocol::Color = Default::default();
        let base = Style::new().fg(color(text)).bg(surface.shade(shade));
        Clear.render(row, buf);
        buf.set_style(row, base);
        if title.focused {
            buf[(row.x, row.y)]
                .set_symbol(crate::surface::BAR)
                .set_fg(surface.accent());
            (base, base, base.add_modifier(Modifier::BOLD))
        } else {
            (base, base.fg(muted), base.fg(muted))
        }
    } else {
        // An exited kept terminal is muted, focused or not.
        let (line, text) = match (exited, title.focused) {
            (true, _) => (muted, muted),
            (false, true) => (color(theme.border_focused), surface.accent()),
            (false, false) => (color(theme.border), color(theme.title)),
        };
        let line = if title.dragged {
            surface.accent()
        } else {
            line
        };
        let rule = border_type(theme.border_style)
            .to_border_set()
            .horizontal_top;
        for x in row.left()..row.right() {
            let cell = &mut buf[(x, row.y)];
            cell.reset();
            cell.set_symbol(rule).set_fg(line);
        }
        let name = Style::new().fg(text);
        let bold = if title.focused {
            name.add_modifier(Modifier::BOLD)
        } else {
            name
        };
        (Style::new(), name, bold)
    };
    let secondary = base.fg(muted);
    // The bordered look's texts sit over the rule, with a blank on either side.
    let blank = |buf: &mut Buffer, from: u16, to: u16| {
        if !surface.filled {
            for x in from..to.min(row.width) {
                let cell = &mut buf[(row.x + x, row.y)];
                cell.reset();
            }
        }
    };

    let number = title.number.to_string();
    let icon_x = TITLE_NUMBER_X + width(&number) + 1;
    let name_x = icon_x + sidebar::ICON_CELLS + 1;
    // The status mark's slot ends `TITLE_END` columns before the row's end; it shows when
    // the row has room for a name cell and a blank before it.
    let mark = agent::terminal_icon(view, theme)
        .zip(row.width.checked_sub(sidebar::ICON_CELLS + TITLE_END))
        .filter(|(_, x)| *x >= name_x + 2);
    let name_end = match mark {
        Some((_, x)) => x - 1,
        None => row.width.saturating_sub(TITLE_END),
    };
    let room = name_end.saturating_sub(name_x);
    let kind = agent::title_mark(view, theme).map(|(_, _, kind)| kind);
    let suffix = view
        .exit_status
        .map(|code| format!(" · exited {code}"))
        .unwrap_or_default();
    let label = truncate(
        &terminal_label(view, kind),
        room.saturating_sub(width(&suffix)),
    );
    let suffix = truncate(&suffix, room.saturating_sub(width(&label)));

    blank(buf, 1, name_x + width(&label) + width(&suffix) + 1);
    title_text(buf, row, TITLE_NUMBER_X, &number, secondary);
    let (slot, slot_style) =
        sidebar::icon_slot(app, Icon::Kind(sidebar::terminal_icon_kind(view)), icon);
    title_text(buf, row, icon_x, &slot, slot_style);
    let x = title_text(buf, row, name_x, &label, name);
    title_text(buf, row, x, &suffix, secondary);
    if let Some(((mark, style), x)) = mark {
        // A mark in the `muted` role follows the look's muted colour.
        let style = if style.fg == Some(color(theme.muted)) {
            base.patch(style).fg(muted)
        } else {
            base.patch(style)
        };
        blank(buf, x - 1, x + sidebar::ICON_CELLS);
        let (slot, slot_style) = sidebar::icon_slot(app, mark, style);
        title_text(buf, row, x, &slot, slot_style);
    }
}

/// `symbol` in `fg` on every cell of `line` (a gap column or a gap row), over what is there
/// and keeping its background.
fn draw_line(buf: &mut Buffer, line: Rect, symbol: &str, fg: Color) {
    for y in line.top()..line.bottom() {
        for x in line.left()..line.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(symbol).set_fg(fg);
            }
        }
    }
}

/// The gap lines of a grid of two or more. Filled look: the gaps are blank, on the
/// terminal's background (written as a colour by `draw_panel`), like the gap beside the
/// sidebar. Bordered look: the first
/// column of every pair of gap columns is `│` in `border` over its whole height, through
/// the gap rows, which are blank. While a boundary is dragged its gap columns are [`crate::surface::BAR`] in
/// `accent` in both looks, and its gap rows `━` in `accent` in the filled look (the
/// bordered look marks the title rules below it); the dragged line wins a crossing cell.
fn draw_gaps(buf: &mut Buffer, grid: &Grid, app: &App) {
    let surface = app.surface();
    // A line takes the first column of its gap columns.
    let to_rect = |r: deck_core::layout::Rect| Rect::new(r.x, r.y, r.width, r.height);
    let first = |r: deck_core::layout::Rect| Rect::new(r.x, r.y, r.width.min(1), r.height);
    if !surface.filled {
        let line = border_type(app.theme.border_style)
            .to_border_set()
            .vertical_left;
        for gap in (0..grid.rects.len()).filter_map(|i| grid.gap(i)) {
            draw_line(buf, first(gap), line, color(app.theme.border));
        }
    }
    let Some(drag) = &app.drag else { return };
    let symbol = match drag.boundary {
        Boundary::Row(_) if !surface.filled => return,
        Boundary::Row(_) => "━",
        Boundary::Main | Boundary::Col(_) => crate::surface::BAR,
    };
    for rect in grid.boundary_rects(drag.boundary) {
        let rect = match drag.boundary {
            Boundary::Row(_) => to_rect(rect),
            Boundary::Main | Boundary::Col(_) => first(rect),
        };
        draw_line(buf, rect, symbol, surface.accent());
    }
}

/// Every terminal of the active panel in its block: its title row when it has several, and
/// its screen in the inner rect (`layout::inner`, what the daemon sized its PTY from), less
/// its agent column when it has one (`layout::agent_split`), which is drawn beside it; in
/// the filled look the inner rect on the `panel` shade. Then the gap lines ([`draw_gaps`]).
/// The gaps beside the sidebar and between the blocks are left blank, on the terminal's
/// background (`draw_panel` paints it).
/// Returns where the focused terminal's cursor is, when visible.
fn draw_grid(buf: &mut Buffer, grid: &Grid, app: &App) -> Option<Position> {
    let panel = app.mirror.active_panel()?;
    let surface = app.surface();
    let to_rect = |r: deck_core::layout::Rect| Rect::new(r.x, r.y, r.width, r.height);
    // The terminals below a row boundary being dragged: the bordered look marks their
    // title rules.
    let below = app
        .drag
        .as_ref()
        .filter(|drag| matches!(drag.boundary, Boundary::Row(_)))
        .map(|drag| grid.sides(drag.boundary).1)
        .unwrap_or_default();
    let shade = surface.filled.then(|| surface.shade(Shade::Panel));
    let mut cursor = None;
    for (i, rect) in grid.rects.iter().enumerate() {
        if rect.width == 0 || rect.height == 0 {
            continue;
        }
        let focused = grid.focused == Some(i);
        let Some(view) = panel.terminals.get(i) else {
            continue;
        };
        if let Some(row) = grid.title(i) {
            let title = Title {
                view,
                number: i + 1,
                focused,
                dragged: below.contains(&i),
            };
            draw_title(buf, to_rect(row), app, &title);
        }
        let inner = to_rect(grid.inner(i));
        if let Some(shade) = shade {
            // The block under its title row: the screen and the padding around it.
            let block = grid.block(i);
            let top = grid.title(i).map_or(block.y, |row| row.y + 1);
            let body = Rect::new(
                block.x,
                top,
                block.width,
                (block.y + block.height).saturating_sub(top),
            );
            Clear.render(body, buf);
            buf.set_style(body, Style::new().bg(shade));
        }
        let term = app.mirror.terminal(view.id);
        draw_terminal(buf, inner, term, shade);
        if let Some(column) = grid.column(i) {
            crate::agent_column::draw(buf, to_rect(column), app, view);
        }
        draw_images(buf, inner, app, view.id);
        draw_selection(buf, inner, app, view.id);
        {
            let mut links = app.links.borrow_mut();
            let from = links.pending();
            propose_links(&mut links, inner, view.id, term);
            propose_detected(&mut links, inner, view.id, term, app);
            links.mark(from, buf);
        }
        // Scroll mode draws its own cursor.
        let scrolling = app.scroll_mode == Some(view.id);
        if let Some(c) = term
            .map(|t| t.cursor)
            .filter(|c| focused && c.visible && !scrolling)
            && c.col < inner.width
            && c.row < inner.height
        {
            cursor = Some(Position::new(inner.x + c.col, inner.y + c.row));
        }
    }
    if grid.several() {
        draw_gaps(buf, grid, app);
    }
    cursor
}

/// A terminal's lines, from the top left of `area` and not past it. With a `shade` (the
/// filled look), a run on the default background is drawn on it instead; its foreground
/// stays the default, so a reversed default cell shows the text colour behind shade text.
/// A run with its own background keeps it.
fn draw_terminal(buf: &mut Buffer, area: Rect, term: Option<&TermMirror>, shade: Option<Color>) {
    let Some(term) = term else { return };
    for (row, line) in term.lines.iter().enumerate().take(usize::from(area.height)) {
        let y = area.y + u16::try_from(row).unwrap_or(0);
        for run in &line.runs {
            if run.col >= area.width {
                break;
            }
            let (x, max) = (area.x + run.col, usize::from(area.width - run.col));
            let mut cell = style(run.style);
            let default: deck_core::protocol::Color = Default::default();
            if let Some(shade) = shade
                && run.style.bg == default
            {
                cell = cell.bg(shade);
            }
            if !put_ascii(buf, (x, y), &run.text, max, cell) {
                buf.set_stringn(x, y, blank_placeholders(&run.text), max, cell);
            }
        }
    }
}

/// The cells of terminal `id`'s linked runs in `area`, as candidates of `links` (see
/// [`LinkTable`]). The cells of one link, contiguous in reading order and continuing on the
/// row after a wrapped one, share its id, made from the position of its first cell; the first
/// row starts a link even when it continues one above the screen.
fn propose_links(links: &mut LinkTable, area: Rect, id: TerminalId, term: Option<&TermMirror>) {
    let Some(term) = term else { return };
    // The link being continued: the link, and the cell after its last one (row, column), or
    // `None` for the column when its row wraps and it reached that row's last run.
    let mut open: Option<(Rc<Link>, u16, Option<u16>)> = None;
    for (row, line) in term.lines.iter().enumerate().take(usize::from(area.height)) {
        let row = u16::try_from(row).unwrap_or(u16::MAX);
        for (i, run) in line.runs.iter().enumerate() {
            let Some(uri) = &run.link else {
                open = None;
                continue;
            };
            let cols = width(&run.text);
            let joins = open.as_ref().is_some_and(|(link, at, next)| {
                link.uri == *uri
                    && match next {
                        Some(col) => *at == row && *col == run.col,
                        None => *at + 1 == row && run.col == 0,
                    }
            });
            let link = match open.take() {
                Some((link, ..)) if joins => link,
                _ => Rc::new(Link::new(id, uri, (row, run.col))),
            };
            let end = run.col.saturating_add(cols);
            for col in run.col..end.min(area.width) {
                links.propose((area.x + col, area.y + row), &link);
            }
            let last = i + 1 == line.runs.len();
            open = Some(if last && line.wrapped {
                (link, row, None)
            } else {
                (link, row, Some(end))
            });
        }
        // A link ends with its row unless the row wraps.
        if !line.wrapped {
            open = None;
        }
    }
}

/// The cells in `area` of terminal `id`'s plain URLs and paths of existing files, as
/// candidates of `links` (see [`crate::detect`]); a cell a program linked has none.
fn propose_detected(
    links: &mut LinkTable,
    area: Rect,
    id: TerminalId,
    term: Option<&TermMirror>,
    app: &App,
) {
    let Some(term) = term else { return };
    let cwd = app
        .mirror
        .find_terminal(id)
        .and_then(|(_, _, view)| view.cwd.as_deref());
    let mut detected = app.detected.borrow_mut();
    let found = detected.links(
        id,
        term,
        cwd,
        app.home.as_deref(),
        std::time::Instant::now(),
    );
    for f in found {
        for &(row, col) in &f.cells {
            if row < area.height && col < area.width {
                links.propose((area.x + col, area.y + row), &f.link);
            }
        }
    }
}

/// Writes a run of printable ASCII, one cell per byte, without the grapheme segmentation of
/// `set_stringn`, which is most of a draw's time. `false` (nothing written) for any other text.
fn put_ascii(buf: &mut Buffer, (x, y): (u16, u16), text: &str, max: usize, style: Style) -> bool {
    if !text.bytes().all(|b| (0x20..0x7f).contains(&b)) {
        return false;
    }
    for (i, byte) in text.bytes().take(max).enumerate() {
        let Ok(offset) = u16::try_from(i) else { break };
        let Some(col) = x.checked_add(offset) else {
            break;
        };
        let Some(cell) = buf.cell_mut((col, y)) else {
            break;
        };
        cell.set_char(char::from(byte)).set_style(style);
    }
    true
}

/// `text` with every Unicode placeholder cell (U+10EEEE and its diacritics) replaced by a
/// space: a program's own placeholders never reach the outer terminal, where their image id
/// could match one of the client's.
fn blank_placeholders(text: &str) -> Cow<'_, str> {
    if !text.contains(PLACEHOLDER) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut after = false;
    for c in text.chars() {
        if c == PLACEHOLDER {
            out.push(' ');
            after = true;
        } else if !(after && DIACRITICS.contains(&c)) {
            out.push(c);
            after = false;
        }
    }
    Cow::Owned(out)
}

/// The placed images of terminal `id`, over its text and under the selection highlight (which
/// skips them), in `area`: each cell of
/// a placement that has its outer image holds U+10EEEE, the diacritics of its row and column
/// inside the image, and the outer id as its foreground, on the background underneath.
fn draw_images(buf: &mut Buffer, area: Rect, app: &App, id: TerminalId) {
    let (Some(images), Some(term)) = (app.images.as_ref(), app.mirror.terminal(id)) else {
        return;
    };
    draw_program_placeholders(buf, area, images, term, id);
    for p in &term.images {
        let PlacementKind::Placed { col, row } = p.kind else {
            continue;
        };
        let Some((outer, cols, rows)) = images.placed_id(id, p, app.cell) else {
            continue;
        };
        for r in 0..rows {
            let y = row.saturating_add(i32::from(r));
            let Ok(y) = u16::try_from(y) else { continue };
            if y >= area.height {
                break;
            }
            for c in 0..cols {
                let x = col.saturating_add(i32::from(c));
                let Ok(x) = u16::try_from(x) else { continue };
                if x >= area.width {
                    break;
                }
                put_placeholder(buf, area.x, (area.x + x, area.y + y), outer, (r, c));
            }
        }
    }
}

/// Puts the placeholder cell of image row `r` and column `c` of outer image `outer` at the
/// cell `(bx, by)`, keeping the background underneath; `min_x` is the area's left edge.
fn put_placeholder(
    buf: &mut Buffer,
    min_x: u16,
    (bx, by): (u16, u16),
    outer: u32,
    (r, c): (u16, u16),
) {
    // A wide character whose second half this cell takes would spill over it.
    if bx > min_x
        && let Some(left) = buf.cell_mut((bx - 1, by))
        && width(left.symbol()) > 1
    {
        left.set_symbol(" ");
    }
    let Some(cell) = buf.cell_mut((bx, by)) else {
        return;
    };
    let bg = cell.bg;
    cell.reset();
    let symbol: String = [
        PLACEHOLDER,
        diacritic(usize::from(r)),
        diacritic(usize::from(c)),
    ]
    .into_iter()
    .collect();
    cell.set_symbol(&symbol)
        .set_fg(image_id_color(outer))
        .set_bg(bg);
}

/// A program-made placeholder cell, as decoded: the image id, and the image row and column.
#[derive(Debug, Clone, Copy)]
struct Decoded {
    at: u16,
    id: u32,
    row: usize,
    col: usize,
}

/// The program-made placeholder cells of terminal `id` (U+10EEEE with up to three diacritics,
/// the image id in the foreground colour), drawn over the client's outer image of the
/// program's virtual placement. Cells whose image is unknown or not sent stay blank.
fn draw_program_placeholders(
    buf: &mut Buffer,
    area: Rect,
    images: &Images,
    term: &TermMirror,
    id: TerminalId,
) {
    let screen = if term.modes.has(Modes::ALTERNATE_SCREEN) {
        ImageScreen::Alternate
    } else {
        ImageScreen::Primary
    };
    let mut newest: HashMap<u32, &Placement> = HashMap::new();
    for p in &term.images {
        if p.kind == PlacementKind::Virtual
            && p.screen == screen
            && newest
                .get(&p.image)
                .is_none_or(|n| n.generation < p.generation)
        {
            newest.insert(p.image, p);
        }
    }
    if newest.is_empty() {
        return;
    }
    for (row, line) in term.lines.iter().enumerate().take(usize::from(area.height)) {
        let y = area.y + u16::try_from(row).unwrap_or(0);
        let mut left: Option<Decoded> = None;
        for run in &line.runs {
            let mut at = run.col;
            let mut chars = run.text.chars().peekable();
            while let Some(c) = chars.next() {
                if c != PLACEHOLDER {
                    at = at.saturating_add(width(c.encode_utf8(&mut [0; 4])));
                    continue;
                }
                let mut marks = [None; 3];
                let mut n = 0;
                while let Some(&d) = chars.peek()
                    && let Ok(i) = DIACRITICS.binary_search(&d)
                {
                    if let Some(slot) = marks.get_mut(n) {
                        *slot = Some(i);
                    }
                    n += 1;
                    chars.next();
                }
                let cell_at = at;
                at = at.saturating_add(1);
                let low = program_id_color(run.style.fg);
                // The cell to the left, when it is next to this one and has the same colour.
                let near = left.filter(|l| l.at + 1 == cell_at && l.id & 0xFF_FFFF == low);
                // The third diacritic is the high byte of a 32-bit id; a cell with no
                // diacritics at all takes everything from the cell to the left.
                let (image, r, col) = match (marks[0], marks[1], marks[2]) {
                    (None, ..) => match near {
                        Some(l) => (l.id, l.row, l.col + 1),
                        None => (low, 0, 0),
                    },
                    (Some(r), col, high) => {
                        // Without a third diacritic, a cell that continues the one to the
                        // left (same row, the next column) keeps its high byte; else 0.
                        let high = match high {
                            Some(h) => u8::try_from(h).ok(),
                            None => Some(
                                near.filter(|l| l.row == r && col.is_none_or(|c| c == l.col + 1))
                                    .map_or(0, |l| (l.id >> 24) as u8),
                            ),
                        };
                        let Some(high) = high else {
                            left = None;
                            continue;
                        };
                        let image = (u32::from(high) << 24) | low;
                        let col = col.unwrap_or_else(|| {
                            near.filter(|l| l.id == image && l.row == r)
                                .map_or(0, |l| l.col + 1)
                        });
                        (image, r, col)
                    }
                };
                left = Some(Decoded {
                    at: cell_at,
                    id: image,
                    row: r,
                    col,
                });
                if r >= COUNT || col >= COUNT || cell_at >= area.width {
                    continue;
                }
                let Some(outer) = newest.get(&image).and_then(|p| images.virtual_id(id, p)) else {
                    continue;
                };
                // Both are below 297.
                let (r, col) = (
                    u16::try_from(r).unwrap_or(0),
                    u16::try_from(col).unwrap_or(0),
                );
                put_placeholder(buf, area.x, (area.x + cell_at, y), outer, (r, col));
            }
        }
    }
}

/// The text selected in terminal `id`, in the selection colours over its lines in `area`, and
/// the copy cursor.
fn draw_selection(buf: &mut Buffer, area: Rect, app: &App, id: TerminalId) {
    if area.is_empty() {
        return;
    }
    let Some(term) = app.mirror.terminal(id) else {
        return;
    };
    let selected = app
        .text_sel
        .as_ref()
        .filter(|s| s.terminal == id)
        .and_then(|s| s.range());
    // The search's matches go under the selection, whose colours win.
    for hit in crate::search::visible(app, id) {
        let (fg, bg) = if hit.current {
            (app.theme.search_current_fg, app.theme.search_current_bg)
        } else {
            (app.theme.search_match_fg, app.theme.search_match_bg)
        };
        let at = term.top_row + u64::from(hit.row);
        for col in hit.from..=hit.to.min(area.width.saturating_sub(1)) {
            let chosen = selected.is_some_and(|(from, to)| {
                (at, col) >= (from.row, from.col) && (at, col) <= (to.row, to.col)
            });
            if hit.row >= area.height || chosen {
                continue;
            }
            if let Some(cell) = buf.cell_mut((area.x + col, area.y + hit.row))
                && !cell.symbol().starts_with(PLACEHOLDER)
            {
                cell.modifier.remove(Modifier::REVERSED);
                cell.set_fg(color(fg)).set_bg(color(bg));
                if hit.current {
                    cell.modifier.insert(Modifier::BOLD);
                }
            }
        }
    }
    if let Some((from, to)) = selected {
        let style = selection(&app.theme, Style::new());
        let rows = area.height.min(term.size.1);
        for row in 0..rows {
            let at = term.top_row + u64::from(row);
            if at < from.row || at > to.row {
                continue;
            }
            let start = if at == from.row { from.col } else { 0 };
            let end = if at == to.row { to.col } else { u16::MAX };
            for col in start..=end.min(area.width - 1) {
                // An image cell keeps showing the image, without the highlight.
                if let Some(cell) = buf.cell_mut((area.x + col, area.y + row))
                    && !cell.symbol().starts_with(PLACEHOLDER)
                {
                    cell.set_style(style);
                }
            }
        }
    }
    // Not reversed: the accent must show inside a selection drawn reversed.
    if let Some((row, col)) = crate::copy::cursor_cell(app, id)
        && row < area.height
        && col < area.width
        && let Some(cell) = buf.cell_mut((area.x + col, area.y + row))
    {
        cell.modifier.remove(Modifier::REVERSED);
        cell.set_bg(color(app.theme.accent));
    }
}

/// The outer terminal's cursor style for a terminal cursor shape and its blinking. A shape
/// the program never chose stays the outer terminal's own, blinking or not.
pub fn cursor_style(shape: CursorShape, blink: bool) -> ratatui::crossterm::cursor::SetCursorStyle {
    use ratatui::crossterm::cursor::SetCursorStyle;
    match (shape, blink) {
        (CursorShape::Default, _) => SetCursorStyle::DefaultUserShape,
        (CursorShape::Block, false) => SetCursorStyle::SteadyBlock,
        (CursorShape::Block, true) => SetCursorStyle::BlinkingBlock,
        (CursorShape::Bar, false) => SetCursorStyle::SteadyBar,
        (CursorShape::Bar, true) => SetCursorStyle::BlinkingBar,
        (CursorShape::Underline, false) => SetCursorStyle::SteadyUnderScore,
        (CursorShape::Underline, true) => SetCursorStyle::BlinkingUnderScore,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror::tests::{X0, frame, line, no_sidebar, view};
    use deck_core::protocol::{self, Cursor, Line, Run, ServerMsg};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    #[test]
    fn ascii_text_past_the_buffer_edge_is_cut_not_a_panic() {
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 4, 1));
        assert!(put_ascii(&mut buf, (2, 0), "abcdef", 6, Style::default()));
        assert_eq!(buf[(2, 0)].symbol(), "a");
        assert_eq!(buf[(3, 0)].symbol(), "b");
        // A row that is not there writes nothing and does not panic.
        assert!(put_ascii(&mut buf, (0, 5), "x", 1, Style::default()));
    }

    #[test]
    fn the_outer_cursor_blinks_when_the_program_asked() {
        use ratatui::crossterm::cursor::SetCursorStyle as S;
        for (shape, blink, style) in [
            (CursorShape::Block, false, S::SteadyBlock),
            (CursorShape::Block, true, S::BlinkingBlock),
            (CursorShape::Bar, false, S::SteadyBar),
            (CursorShape::Bar, true, S::BlinkingBar),
            (CursorShape::Underline, false, S::SteadyUnderScore),
            (CursorShape::Underline, true, S::BlinkingUnderScore),
            (CursorShape::Default, false, S::DefaultUserShape),
            (CursorShape::Default, true, S::DefaultUserShape),
        ] {
            assert_eq!(cursor_style(shape, blink), style, "{shape:?} blink {blink}");
        }
    }

    fn app(size: (u16, u16), vp: Option<(u16, u16)>, title: Option<&str>) -> App {
        let mut app = App::new(&no_sidebar(), size, &[]);
        let mut v = view(title);
        v.layout_viewport = vp;
        app.on_server(ServerMsg::SessionView(v));
        app
    }

    fn render(app: &App) -> (Terminal<TestBackend>, Vec<String>) {
        let mut t = Terminal::new(TestBackend::new(app.size.0, app.size.1)).unwrap();
        t.draw(|f| draw(f, app)).unwrap();
        let text = rows(&t);
        (t, text)
    }

    fn rows(t: &Terminal<TestBackend>) -> Vec<String> {
        let buf = t.backend().buffer();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect()
    }

    fn put(app: &mut App, size: (u16, u16), lines: Vec<(u16, Line)>) {
        app.on_server(ServerMsg::Frame(frame(true, size, lines)));
    }

    #[test]
    fn the_mockup() {
        let mut a = app((80, 24), Some((80, 24)), None);
        put(
            &mut a,
            (80, 24),
            vec![
                (0, line("$ echo hello")),
                (1, line("hello")),
                (2, line("$ ")),
            ],
        );
        let (mut t, text) = render(&a);
        // The terminal fills the window but for the two gap columns on its left: no border,
        // no title, no status row.
        assert_eq!(text[0], format!("  $ echo hello{}", " ".repeat(66)));
        assert_eq!(text[1], format!("  hello{}", " ".repeat(73)));
        assert!(!text.iter().any(|r| r.contains('╭') || r.contains('│')));
        assert_eq!(text[23].trim(), "");
        // The cursor frame has it at row 0, col 1 of the terminal: column 2 of the window.
        assert_eq!(t.get_cursor_position().unwrap(), Position::new(X0 + 1, 0));
    }

    #[test]
    fn too_small_shows_only_the_message() {
        let a = app((40, 4), Some((40, 4)), None);
        let (mut t, text) = render(&a);
        assert!(text.iter().any(|r| r.trim() == TOO_SMALL), "{text:?}");
        assert!(!text.iter().any(|r| r.contains('╭') || r.contains("main")));
        assert!(t.get_cursor_position().is_ok());

        let a = app((15, 4), None, None);
        let (_, text) = render(&a);
        let all = text.join("\n");
        assert!(
            all.contains("deck: window") && all.contains("too small"),
            "{all}"
        );
    }

    #[test]
    fn wide_and_combining_characters_keep_their_columns() {
        let mut a = app((20, 6), Some((20, 6)), None);
        let run = |col: u16, text: &str| Run {
            col,
            text: text.into(),
            style: protocol::Style::default(),
            link: None,
        };
        let l = Line {
            wrapped: false,
            runs: vec![run(0, "日本"), run(5, "🙂"), run(8, "e\u{301}x")],
        };
        put(&mut a, (20, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        let buf = t.backend().buffer();
        assert_eq!(buf[(X0, 0)].symbol(), "日");
        assert_eq!(buf[(X0 + 2, 0)].symbol(), "本");
        assert_eq!(buf[(X0 + 5, 0)].symbol(), "🙂");
        assert_eq!(buf[(X0 + 8, 0)].symbol(), "e\u{301}");
        assert_eq!(buf[(X0 + 9, 0)].symbol(), "x");
    }

    #[test]
    fn colours_and_attributes_are_kept() {
        let mut a = app((20, 6), Some((20, 6)), None);
        let l = Line {
            wrapped: false,
            runs: vec![Run {
                col: 0,
                text: "red".into(),
                style: protocol::Style {
                    fg: protocol::Color::Indexed(1),
                    bg: protocol::Color::Rgb(1, 2, 3),
                    flags: protocol::Style::BOLD
                        | protocol::Style::REVERSE
                        | protocol::Style::ITALIC,
                    underline: protocol::Underline::Curly,
                    underline_color: protocol::Color::Rgb(9, 8, 7),
                },
                link: None,
            }],
        };
        put(&mut a, (20, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        let cell = &t.backend().buffer()[(X0, 0)];
        assert_eq!(cell.fg, Color::Red);
        assert_eq!(cell.bg, Color::Rgb(1, 2, 3));
        assert!(
            cell.modifier
                .contains(Modifier::BOLD | Modifier::REVERSED | Modifier::ITALIC)
        );
        assert_eq!(
            crate::backend::kind_bits(cell.modifier),
            protocol::Underline::Curly
        );
        assert_eq!(cell.underline_color, Color::Rgb(9, 8, 7));
    }

    #[test]
    fn a_placeholder_cell_carries_no_underline() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        buf[(1, 0)]
            .set_style(style(protocol::Style {
                underline: protocol::Underline::Curly,
                underline_color: protocol::Color::Rgb(1, 2, 3),
                ..protocol::Style::default()
            }))
            .set_bg(Color::Blue);
        put_placeholder(&mut buf, 0, (1, 0), 7, (0, 0));
        let cell = &buf[(1, 0)];
        assert_eq!(cell.underline_color, Color::Reset);
        assert_eq!(cell.modifier, Modifier::empty());
        assert_eq!(cell.bg, Color::Blue);
        assert_eq!(cell.fg, Color::Rgb(0, 0, 7));
    }

    #[test]
    fn a_smaller_client_draws_the_larger_layout_cropped() {
        let mut a = app((30, 8), Some((60, 19)), None);
        put(&mut a, (60, 19), vec![(0, line("0123456789"))]);
        let (mut t, text) = render(&a);
        assert_eq!(text[0].chars().count(), 30);
        assert!(text[0].starts_with("  0123456789"));
        // The cursor is in the visible part.
        assert!(t.get_cursor_position().is_ok());
    }

    #[test]
    fn a_larger_client_pads_with_blanks() {
        let mut a = app((40, 10), Some((20, 6)), None);
        put(&mut a, (20, 5), vec![(0, line("hi"))]);
        let (_, text) = render(&a);
        assert_eq!(text[0].trim_end(), "  hi");
        assert_eq!(text[4].trim(), "");
        assert_eq!(text[6].trim(), "");
    }

    #[test]
    fn a_wide_character_cut_by_the_crop_is_blanked() {
        let mut a = app((20, 6), Some((30, 5)), None);
        let l = Line {
            wrapped: false,
            runs: vec![Run {
                col: 19,
                text: "日".into(),
                style: protocol::Style::default(),
                link: None,
            }],
        };
        put(&mut a, (30, 5), vec![(0, l)]);
        let (_, text) = render(&a);
        assert!(!text[0].contains('日'), "{}", text[0]);
    }

    fn linked(col: u16, text: &str, uri: Option<&str>) -> Run {
        Run {
            col,
            text: text.into(),
            style: protocol::Style::default(),
            link: uri.map(str::to_owned),
        }
    }

    /// An app whose one terminal is `size`: the window is two columns wider, for the padding
    /// columns on either side of it.
    fn term_app((cols, rows): (u16, u16)) -> App {
        app((cols + 2, rows), Some((cols + 2, rows)), None)
    }

    /// The id of the link on cell `(x, y)` of the terminal's screen (which starts at column
    /// [`X0`]), `None` without one; a cell in the table also carries the link's code.
    fn link_id(a: &App, t: &Terminal<TestBackend>, x: u16, y: u16) -> Option<String> {
        let x = X0 + x;
        let links = a.links.borrow();
        let code = crate::backend::link_code(t.backend().buffer()[(x, y)].modifier);
        let link = links.get(x, y);
        assert_eq!(code, link.map_or(0, |l| l.code), "({x}, {y})");
        link.map(|l| l.id.clone())
    }

    const URI: &str = "https://example.com";

    #[test]
    fn a_linked_run_fills_the_table_for_its_cells_only_cut_at_the_width() {
        let mut a = term_app((20, 6));
        let l = Line {
            wrapped: false,
            runs: vec![
                linked(0, "see ", None),
                linked(4, "here", Some(URI)),
                linked(8, " ok ", None),
                linked(16, "abcdefgh", Some("file:///etc/hosts")),
            ],
        };
        put(&mut a, (30, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        let ids: Vec<Option<String>> = (0..20).map(|x| link_id(&a, &t, x, 0)).collect();
        assert!(ids[..4].iter().all(Option::is_none));
        assert!(ids[4..8].iter().all(|id| *id == ids[4] && id.is_some()));
        assert!(ids[8..16].iter().all(Option::is_none));
        assert!(ids[16..20].iter().all(|id| *id == ids[16] && id.is_some()));
        assert_ne!(ids[4], ids[16]);
        // Cut at the area's width: 4 + 4 cells in the table.
        assert_eq!(a.links.borrow().len(), 8);
        assert_eq!(a.links.borrow().get(X0 + 4, 0).unwrap().uri, URI);
    }

    #[test]
    fn a_wrapped_link_has_one_id_on_both_rows_in_every_draw() {
        let mut a = term_app((20, 6));
        let first = Line {
            wrapped: true,
            runs: vec![linked(0, "x", None), linked(17, "abc", Some(URI))],
        };
        let second = Line {
            wrapped: false,
            runs: vec![linked(0, "de", Some(URI)), linked(2, " ", None)],
        };
        // The same URI again, not joined: after plain text.
        let third = Line {
            wrapped: false,
            runs: vec![linked(3, "fg", Some(URI))],
        };
        put(&mut a, (20, 6), vec![(0, first), (1, second), (2, third)]);
        let (t, _) = render(&a);
        let id = link_id(&a, &t, 17, 0).expect("a link");
        for (x, y) in [(18, 0), (19, 0), (0, 1), (1, 1)] {
            assert_eq!(link_id(&a, &t, x, y).as_ref(), Some(&id), "({x}, {y})");
        }
        assert_eq!(link_id(&a, &t, 2, 1), None);
        let other = link_id(&a, &t, 3, 2).expect("a link");
        assert_ne!(other, id);
        // The next draw gives the same ids.
        let (t, _) = render(&a);
        assert_eq!(link_id(&a, &t, 0, 1), Some(id));
        assert_eq!(link_id(&a, &t, 4, 2), Some(other));
    }

    #[test]
    fn the_first_row_starts_a_link_that_continues_one_above() {
        let mut a = term_app((20, 6));
        let l = Line {
            wrapped: false,
            runs: vec![linked(0, "tail", Some(URI))],
        };
        put(&mut a, (20, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        let id = link_id(&a, &t, 0, 0).expect("a link");
        let focused = a.mirror.focused_id().unwrap();
        assert_eq!(id, Link::new(focused, URI, (0, 0)).id);
    }

    #[test]
    fn a_plain_url_that_wraps_is_one_link_on_both_rows() {
        let mut a = term_app((20, 6));
        let first = Line {
            wrapped: true,
            runs: vec![linked(0, "go https://a.com/lon", None)],
        };
        let second = Line {
            wrapped: false,
            runs: vec![linked(0, "g/path. done", None)],
        };
        put(&mut a, (20, 6), vec![(0, first), (1, second)]);
        let (t, _) = render(&a);
        let id = link_id(&a, &t, 3, 0).expect("a link");
        assert_eq!(
            a.links.borrow().get(X0 + 3, 0).unwrap().uri,
            "https://a.com/long/path"
        );
        for (x, y) in (4..20).map(|x| (x, 0)).chain((0..6).map(|x| (x, 1))) {
            assert_eq!(link_id(&a, &t, x, y).as_ref(), Some(&id), "({x}, {y})");
        }
        assert_eq!(link_id(&a, &t, 2, 0), None);
        assert_eq!(link_id(&a, &t, 6, 1), None);
        assert_eq!(a.links.borrow().len(), 17 + 6);
    }

    #[test]
    fn a_program_link_wins_over_a_detected_one() {
        let mut a = term_app((30, 6));
        let l = Line {
            wrapped: false,
            runs: vec![
                linked(0, "https://a.com", Some(URI)),
                linked(13, " https://b.com", None),
            ],
        };
        put(&mut a, (30, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        for x in 0..13 {
            assert_eq!(a.links.borrow().get(X0 + x, 0).unwrap().uri, URI);
        }
        assert!(link_id(&a, &t, 13, 0).is_none());
        assert_eq!(
            a.links.borrow().get(X0 + 14, 0).unwrap().uri,
            "https://b.com"
        );
    }

    /// An app whose file checks answer through `check`, with the channel of the answers.
    fn checked(
        check: crate::detect::Checker,
    ) -> (
        App,
        tokio::sync::mpsc::UnboundedReceiver<crate::detect::Answers>,
    ) {
        let mut a = term_app((30, 6));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        a.start_file_checks(check, tx);
        (a, rx)
    }

    #[test]
    fn a_path_is_linked_once_its_answer_arrives_and_redraws() {
        let (mut a, mut rx) = checked(Box::new(|p| p == std::path::Path::new("/etc/x.conf")));
        put(
            &mut a,
            (30, 6),
            vec![(0, line("/etc/x.conf:3 /etc/no.conf"))],
        );
        let (t, _) = render(&a);
        assert!(link_id(&a, &t, 0, 0).is_none());
        assert!(a.take_dirty());
        let mut answered = 0;
        while answered < 2 {
            let batch = rx.blocking_recv().unwrap();
            answered += batch.len();
            a.on_file_answers(batch, std::time::Instant::now());
            assert!(a.is_dirty());
        }
        let (t, _) = render(&a);
        let id = link_id(&a, &t, 0, 0).expect("a link");
        for x in 1..13 {
            assert_eq!(link_id(&a, &t, x, 0).as_ref(), Some(&id), "{x}");
        }
        assert_eq!(
            a.links.borrow().get(X0 + 12, 0).unwrap().uri,
            "file:///etc/x.conf"
        );
        assert!((13..30).all(|x| link_id(&a, &t, x, 0).is_none()));
    }

    #[test]
    fn a_checker_that_never_answers_never_holds_a_draw() {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let wait = std::sync::Mutex::new(wait);
        let (mut a, _rx) = checked(Box::new(move |_| {
            let _ = wait.lock().map(|w| w.recv());
            true
        }));
        let rows = (0..6)
            .map(|r| (r, line(&format!("/q/{r}.rs /q/{r}b.rs"))))
            .collect();
        put(&mut a, (30, 6), rows);
        for _ in 0..3 {
            let (t, text) = render(&a);
            assert!(text[0].starts_with("  /q/0.rs"));
            assert!(link_id(&a, &t, 0, 0).is_none());
        }
        drop(release);
    }

    #[test]
    fn a_placeholder_cell_has_no_link() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 1));
        buf.set_string(0, 0, "abcd", Style::new());
        let link = Rc::new(Link::new(TerminalId(1), URI, (0, 0)));
        let mut links = LinkTable::default();
        for x in 0..4 {
            links.propose((x, 0), &link);
        }
        put_placeholder(&mut buf, 0, (1, 0), 7, (0, 0));
        links.mark(0, &mut buf);
        links.settle(&mut buf, Color::Rgb(1, 2, 3));
        assert!(links.get(1, 0).is_none());
        assert_eq!(crate::backend::link_code(buf[(1, 0)].modifier), 0);
        assert_eq!(
            crate::backend::kind_bits(buf[(1, 0)].modifier),
            protocol::Underline::None
        );
        assert!(links.get(0, 0).is_some() && links.get(2, 0).is_some());
    }

    /// A symbol the command palette never shows, so a cell that holds it is the terminal's.
    const MARK: &str = "▒";

    #[test]
    fn an_overlay_over_a_linked_cell_drops_its_link() {
        const W: u16 = 160;
        const H: u16 = 12;
        let mut a = term_app((W, H));
        let rows = (0..H)
            .map(|r| {
                let l = Line {
                    wrapped: false,
                    runs: vec![linked(0, &MARK.repeat(usize::from(W)), Some(URI))],
                };
                (r, l)
            })
            .collect();
        put(&mut a, (W, H), rows);
        let _ = render(&a);
        assert_eq!(a.links.borrow().len(), usize::from(W * H));
        // The command palette covers part of the screen.
        a.open_palette();
        let (t, _) = render(&a);
        let buf = t.backend().buffer();
        let covered = (0..H)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .filter(|&(x, y)| buf[(X0 + x, y)].symbol() != MARK)
            .collect::<Vec<_>>();
        assert!(!covered.is_empty());
        for &(x, y) in &covered {
            assert_eq!(link_id(&a, &t, x, y), None, "({x}, {y})");
        }
        // The cells the overlay leaves alone keep the link.
        let open = usize::from(W * H) - covered.len();
        assert!(open > 0);
        assert_eq!(a.links.borrow().len(), open);
    }

    #[test]
    fn an_overlay_over_linked_blanks_drops_their_link_under_the_default_theme() {
        const W: u16 = 160;
        const H: u16 = 12;
        let screen = |text: &str| {
            (0..H)
                .map(|r| {
                    let l = Line {
                        wrapped: false,
                        runs: vec![linked(0, &text.repeat(usize::from(W)), Some(URI))],
                    };
                    (r, l)
                })
                .collect::<Vec<_>>()
        };
        let mut a = term_app((W, H));
        assert_eq!(a.theme.overlay_bg, Default::default());
        a.open_palette();
        // Where the palette goes: the cells that do not show the terminal's `MARK`.
        put(&mut a, (W, H), screen(MARK));
        let (t, _) = render(&a);
        let covered: Vec<(u16, u16)> = (0..H)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .filter(|&(x, y)| t.backend().buffer()[(X0 + x, y)].symbol() != MARK)
            .collect();
        // The same screen of default-coloured blanks, which the palette's own blanks match.
        put(&mut a, (W, H), screen(" "));
        let (t, _) = render(&a);
        let buf = t.backend().buffer();
        let lookalikes = covered
            .iter()
            .filter(|&&(x, y)| {
                let c = &buf[(X0 + x, y)];
                c.symbol() == " " && c.fg == Color::Reset && c.bg == Color::Reset
            })
            .count();
        assert!(lookalikes > 0, "the palette has no blank default cell");
        for &(x, y) in &covered {
            assert_eq!(link_id(&a, &t, x, y), None, "({x}, {y})");
        }
        assert_eq!(a.links.borrow().len(), usize::from(W * H) - covered.len());
    }

    #[test]
    fn a_selected_linked_cell_keeps_its_link() {
        let mut a = term_app((20, 6));
        let l = Line {
            wrapped: false,
            runs: vec![linked(0, "linked text", Some(URI))],
        };
        put(&mut a, (20, 6), vec![(0, l)]);
        let id = a.mirror.focused_id().unwrap();
        let top = a.mirror.terminal(id).unwrap().top_row;
        let at = |col| protocol::Pos { row: top, col };
        let mut sel = crate::select::TextSel::new(id, at(2), crate::select::Unit::Cell, (2, 2));
        sel.set_head(at(6), (6, 6));
        a.text_sel = Some(sel);
        let (t, _) = render(&a);
        let buf = t.backend().buffer();
        // Drawn in the selection's colours, and still linked.
        let look = |x: u16| {
            let c = &buf[(X0 + x, 0)];
            (c.fg, c.bg, c.modifier - crate::backend::LINK_BITS)
        };
        assert_ne!(look(3), look(9));
        let link = link_id(&a, &t, 0, 0).expect("a link");
        for x in 0..11 {
            assert_eq!(link_id(&a, &t, x, 0).as_ref(), Some(&link), "{x}");
        }
    }

    /// Whether cell `(x, y)` of the terminal's screen has the link mark: a dotted underline
    /// in `muted`.
    fn marked(t: &Terminal<TestBackend>, (x, y): (u16, u16), muted: Color) -> bool {
        let c = &t.backend().buffer()[(X0 + x, y)];
        crate::backend::kind_bits(c.modifier) == protocol::Underline::Dotted
            && c.underline_color == muted
    }

    #[test]
    fn a_linked_plain_cell_is_marked_dotted_in_the_muted_colour() {
        let mut a = term_app((40, 6));
        a.truecolor = true;
        let muted = color(a.theme.muted);
        let l = Line {
            wrapped: false,
            runs: vec![
                linked(0, "a link", Some(URI)),
                linked(6, " and https://b.com", None),
            ],
        };
        put(&mut a, (40, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        // The program's link and the detected one.
        for x in (0..6).chain(11..24) {
            assert!(marked(&t, (x, 0), muted), "{x}");
        }
        // Text without a link is drawn as before: no underline at all.
        for x in 6..11 {
            let c = &t.backend().buffer()[(X0 + x, 0)];
            assert_eq!(
                crate::backend::kind_bits(c.modifier),
                protocol::Underline::None,
                "{x}"
            );
            assert_eq!(c.underline_color, Color::Reset, "{x}");
        }
    }

    #[test]
    fn a_linked_cell_keeps_the_programs_own_underline() {
        let mut a = term_app((20, 6));
        a.truecolor = true;
        let l = Line {
            wrapped: false,
            runs: vec![Run {
                col: 0,
                text: "curly".into(),
                style: protocol::Style {
                    underline: protocol::Underline::Curly,
                    underline_color: protocol::Color::Rgb(9, 8, 7),
                    ..protocol::Style::default()
                },
                link: Some(URI.into()),
            }],
        };
        put(&mut a, (20, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        assert!(link_id(&a, &t, 0, 0).is_some());
        for x in 0..5 {
            let c = &t.backend().buffer()[(X0 + x, 0)];
            assert_eq!(
                crate::backend::kind_bits(c.modifier),
                protocol::Underline::Curly
            );
            assert_eq!(c.underline_color, Color::Rgb(9, 8, 7));
        }
    }

    #[test]
    fn an_overlay_over_a_linked_cell_has_no_mark() {
        const W: u16 = 160;
        const H: u16 = 12;
        let mut a = term_app((W, H));
        a.truecolor = true;
        let muted = color(a.theme.muted);
        let rows = (0..H)
            .map(|r| {
                let l = Line {
                    wrapped: false,
                    runs: vec![linked(0, &MARK.repeat(usize::from(W)), Some(URI))],
                };
                (r, l)
            })
            .collect();
        put(&mut a, (W, H), rows);
        a.open_palette();
        let (t, _) = render(&a);
        let buf = t.backend().buffer();
        let mut covered = 0;
        for (x, y) in (0..H).flat_map(|y| (0..W).map(move |x| (x, y))) {
            let ours = buf[(X0 + x, y)].symbol() == MARK;
            assert_eq!(marked(&t, (x, y), muted), ours, "({x}, {y})");
            covered += usize::from(!ours);
        }
        assert!(covered > 0);
    }

    #[test]
    fn the_mark_colour_is_downsampled_without_truecolor() {
        let mut a = term_app((20, 6));
        a.truecolor = false;
        a.theme.muted = protocol::Color::Rgb(255, 0, 0);
        let l = Line {
            wrapped: false,
            runs: vec![linked(0, "link", Some(URI))],
        };
        put(&mut a, (20, 6), vec![(0, l)]);
        let (t, _) = render(&a);
        assert!(marked(&t, (0, 0), Color::Indexed(196)));
    }

    #[test]
    fn a_hidden_cursor_is_not_shown() {
        let mut a = app((20, 6), Some((20, 6)), None);
        let mut f = frame(true, (18, 3), vec![]);
        f.cursor = Cursor {
            visible: false,
            ..f.cursor
        };
        a.on_server(ServerMsg::Frame(f));
        let mut t = Terminal::new(TestBackend::new(20, 6)).unwrap();
        t.draw(|f| draw(f, &a)).unwrap();
        t.backend_mut().assert_cursor_position(Position::new(0, 0));
    }
}
