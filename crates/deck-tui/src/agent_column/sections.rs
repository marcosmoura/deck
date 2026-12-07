//! The sections of the agent column, as data: what each one shows of an `AgentInfo`.
//! Pure functions of the info, the width of the text and the client's clock, drawn as the
//! reference sidebar does (DECK-59 sub-spec 07).

use deck_core::agent_info::{AgentInfo, McpStatus, Meter, Subagent, SubagentStatus};
use deck_core::icons::Mark;

use super::{Body, BodyRow, Hit, Piece, Ticks, Tone, clean, width};
use crate::navigator::cut_left;

/// The cells a subagent's clock is right-aligned in; with the blank before it, the row's last
/// 7 to 8 cells (`   1:29`, ` 1:02:03`).
const CLOCK_CELLS: usize = 6;
/// The cells a subagent's tokens are right-aligned in (` 199K`).
const TOKEN_CELLS: usize = 5;
/// Where a subagent's lane and details start: under the text after its mark.
pub(crate) const LANE_INDENT: u16 = 2;

/// A token count in its short form: under 1000 as it is, under 999 500 in thousands
/// (`82K`), else in millions with one decimal (`1.0M`).
pub(crate) fn short_tokens(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else if n < 999_500 {
        format!("{}K", (n + 500) / 1000)
    } else {
        // Tenths of a million, rounded.
        let tenths = (n + 50_000) / 100_000;
        format!("{}.{}M", tenths / 10, tenths % 10)
    }
}

/// The cells of a bar `cols` wide that `used / window` fills: at least one when `used > 0`,
/// at most all of them.
pub(crate) fn bar_cells(used: u64, window: u64, cols: u16) -> u16 {
    if used == 0 || window == 0 || cols == 0 {
        return 0;
    }
    let cells = u128::from(used) * u128::from(cols) / u128::from(window);
    u16::try_from(cells).unwrap_or(cols).clamp(1, cols)
}

/// The used share of a window, with one decimal (`12.3%`).
fn share(used: u64, window: u64) -> String {
    // Thousandths, rounded.
    let permille = (u128::from(used) * 1000 + u128::from(window) / 2) / u128::from(window.max(1));
    format!("{}.{}%", permille / 10, permille % 10)
}

/// `text` right-aligned in `cells` (never cut).
fn pad(text: &str, cells: usize) -> String {
    format!("{text:>cells$}")
}

/// Context: with a window, the used share in bold and `<used> / <window>` muted, then the bar;
/// without one, `<used> tokens`, the number in bold. The agent's version is not shown. Left out
/// without a context.
pub(crate) fn context(info: &AgentInfo) -> Option<Body> {
    let context = info.context?;
    let rows = if context.window > 0 {
        vec![
            BodyRow::Text {
                left: vec![Piece::new(share(context.used, context.window), Tone::Text).bold()],
                right: Some(Piece::new(
                    format!(
                        "{} / {}",
                        short_tokens(context.used),
                        short_tokens(context.window)
                    ),
                    Tone::Muted,
                )),
                ticks: Ticks::Never,
            },
            BodyRow::Bar {
                used: context.used,
                window: context.window,
            },
        ]
    } else {
        vec![BodyRow::text(vec![
            Piece::new(short_tokens(context.used), Tone::Text).bold(),
            Piece::new(" tokens", Tone::Text),
        ])]
    };
    Some(Body { note: None, rows })
}

/// A meter's percent, rounded.
fn percent(meter: &Meter) -> u32 {
    // The daemon keeps it within 0 to 100; the cast is of a rounded value in that range (a
    // NaN becomes 0).
    meter.percent.clamp(0.0, 100.0).round() as u32
}

/// The colour of a meter: `ok` under 70 %, `warning` from 70 %, `error` from 90 %.
fn meter_tone(percent: u32) -> Tone {
    match percent {
        90.. => Tone::Error,
        70.. => Tone::Warning,
        _ => Tone::Ok,
    }
}

/// The time until a reset, in its two largest units: `6d 8h`, `3h 2m`, `12m`, `<1m`.
pub(crate) fn until(ms: u64) -> String {
    let minutes = ms / 60_000;
    let (days, hours, mins) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        "<1m".into()
    }
}

/// The reset of a meter at `now_ms`: `resets in <time>` from its time (none when it passed),
/// else `resets <text>`.
fn reset(meter: &Meter, now_ms: u64) -> Option<String> {
    match meter.resets_at_ms {
        Some(at) => (at > now_ms).then(|| format!("resets in {}", until(at - now_ms))),
        None => meter.reset_text.as_ref().map(|t| format!("resets {t}")),
    }
}

/// Provider: the provider's name muted after the header (`▼ Provider Anthropic`); then
/// `<model> · <effort>` (either alone); then the meters, `<label> <percent>%` two spaces
/// apart, wrapped to the text's width; then the reset of the meter with the highest percent
/// that has one, muted. Left out with neither a provider nor a meter.
pub(crate) fn provider(info: &AgentInfo, cols: u16, now_ms: u64) -> Option<Body> {
    let meters = info.meters.as_deref().unwrap_or_default();
    if info.provider.is_none() && meters.is_empty() {
        return None;
    }
    let provider = info.provider.as_ref();
    let note = provider.and_then(|p| p.name.clone());
    let mut rows = Vec::new();
    let model = provider.and_then(|p| p.model.as_deref());
    let effort = provider.and_then(|p| p.effort.as_deref());
    let line = match (model, effort) {
        (Some(model), Some(effort)) => Some(format!("{model} · {effort}")),
        (Some(one), None) | (None, Some(one)) => Some(one.to_string()),
        (None, None) => None,
    };
    rows.extend(line.map(|l| BodyRow::text(vec![Piece::new(l, Tone::Text)])));
    rows.extend(meter_rows(meters, cols));
    let highest = meters
        .iter()
        .filter_map(|m| reset(m, now_ms).map(|r| (m, r)))
        .max_by(|(a, _), (b, _)| a.percent.total_cmp(&b.percent));
    rows.extend(highest.map(|(m, r)| BodyRow::Text {
        left: vec![Piece::new(r, Tone::Muted)],
        right: None,
        // The text changes when the time left drops under its next whole minute, and the
        // row goes when it passes.
        ticks: match m.resets_at_ms {
            Some(at) => Ticks::EveryMinute(at.saturating_sub(now_ms) % 60_000 + 1),
            None => Ticks::Never,
        },
    }));
    Some(Body { note, rows })
}

/// The meters, `<label> <percent>%` each, two spaces apart, as many on a row as fit in
/// `cols` cells (at least one).
fn meter_rows(meters: &[Meter], cols: u16) -> Vec<BodyRow> {
    let mut rows = Vec::new();
    let mut row: Vec<Piece> = Vec::new();
    let mut used = 0u16;
    for meter in meters {
        let pct = percent(meter);
        let tone = meter_tone(pct);
        let text = Piece::new(format!("{} {pct}%", meter.label), tone);
        let cells = text.cells();
        let gap = if row.is_empty() { 0 } else { 2 };
        if !row.is_empty() && used + gap + cells > cols {
            rows.push(BodyRow::text(std::mem::take(&mut row)));
            used = 0;
        }
        if !row.is_empty() {
            row.push(Piece::new("  ", tone));
            used += 2;
        }
        row.push(text);
        used += cells;
    }
    if !row.is_empty() {
        rows.push(BodyRow::text(row));
    }
    rows
}

/// A server's dot colour and its status in words.
fn mcp_status(status: McpStatus) -> (Tone, &'static str) {
    match status {
        McpStatus::Connected => (Tone::Ok, "Connected"),
        McpStatus::Enabled => (Tone::Ok, "Enabled"),
        McpStatus::Pending => (Tone::Warning, "Starting"),
        McpStatus::NeedsAuth => (Tone::Warning, "Needs auth"),
        McpStatus::Failed => (Tone::Error, "Failed"),
        McpStatus::Disabled => (Tone::Muted, "Disabled"),
    }
}

/// MCP: one row per server, `•` in its status colour, its name in bold, and its status in
/// words at the right, muted (`Connected`). Left out while the agent reported no server.
pub(crate) fn mcp(info: &AgentInfo) -> Option<Body> {
    let servers = info.mcp.as_deref().filter(|s| !s.is_empty())?;
    let rows = servers
        .iter()
        .map(|s| {
            let (tone, words) = mcp_status(s.status);
            BodyRow::Text {
                left: vec![
                    Piece::mark(Mark::Bullet, tone),
                    Piece::new(clean(&s.name), Tone::Text).bold(),
                ],
                right: Some(Piece::new(words, Tone::Muted)),
                ticks: Ticks::Never,
            }
        })
        .collect();
    Some(Body { note: None, rows })
}

/// A subagent's running time: `m:ss`, or `h:mm:ss` from an hour.
pub(crate) fn clock(ms: u64) -> String {
    let secs = ms / 1000;
    let (hours, mins, secs) = (secs / 3600, secs / 60 % 60, secs % 60);
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// A subagent's mark and its colour: the sidebar's loader (`Piece::spinner`) in `accent` while
/// it runs, `✓` done, `✕` failed, `■` stopped.
fn mark(status: SubagentStatus) -> (Piece, Tone) {
    let (mark, tone) = match status {
        // The sidebar's working agent: its loader, in `accent`.
        SubagentStatus::Running => return (Piece::spinner(Tone::Accent), Tone::Accent),
        SubagentStatus::Done => (Mark::Tick, Tone::Ok),
        SubagentStatus::Failed => (Mark::Cross, Tone::Error),
        SubagentStatus::Stopped => (Mark::Stop, Tone::Muted),
    };
    (Piece::mark(mark, tone), tone)
}

/// Where a span lies on a lane `cols` cells wide for the axis `from..to`: its first cell and
/// its cells, at least one, within the lane.
pub(crate) fn span_cells(span: (u64, u64), axis: (u64, u64), cols: u16) -> (u16, u16) {
    if cols == 0 {
        return (0, 0);
    }
    let len = u128::from(axis.1.saturating_sub(axis.0).max(1));
    let at = |t: u64| {
        let t = u128::from(t.clamp(axis.0, axis.1) - axis.0);
        u16::try_from(t * u128::from(cols) / len).unwrap_or(cols)
    };
    let first = at(span.0).min(cols - 1);
    let cells = at(span.1).saturating_sub(first).max(1);
    (first, cells.min(cols - first))
}

/// The details of a subagent in `cols` cells: `<agent> · <model> · <effort>`, the parts that
/// are known. A row too long has its model, with the `·` before it, cut from its left with
/// `…` (`spec-reviewer…pus 5.5 · high`), then is cut at its end. `None` with none of them.
pub(crate) fn details(subagent: &Subagent, cols: u16) -> Option<String> {
    let text = |t: &Option<String>| t.as_deref().map(clean).filter(|t| !t.is_empty());
    let (agent, model, effort) = (
        text(&subagent.agent),
        text(&subagent.model),
        text(&subagent.effort),
    );
    let join = |model: Option<&str>| {
        let mut out = agent.clone().unwrap_or_default();
        if let Some(m) = model {
            out.push_str(m);
        }
        if let Some(e) = &effort {
            if !out.is_empty() {
                out.push_str(" · ");
            }
            out.push_str(e);
        }
        out
    };
    // The model with the separator before it, when something comes before it.
    let segment = model.map(|m| {
        if agent.is_some() {
            format!(" · {m}")
        } else {
            m
        }
    });
    let full = join(segment.as_deref());
    if full.is_empty() {
        return None;
    }
    let over = width(&full).saturating_sub(cols);
    if over == 0 {
        return Some(full);
    }
    let Some(seg) = segment else {
        return Some(crate::draw::truncate(&full, cols));
    };
    // The segment down to `…` and one cell of the model at least, then the whole row.
    let keep = width(&seg).saturating_sub(over).max(2);
    let row = join(Some(&cut_left(&seg, keep)));
    Some(crate::draw::truncate(&row, cols))
}

/// The most subagents the short list shows, unless more than that run.
pub(crate) const SHORT_LIST: usize = 7;

/// The places in `list` (the agent's order) of the subagents the short list shows: the
/// [`SHORT_LIST`] newest (the last in the list), or every running one when more than that run;
/// and the one the agent shows (`shown`) when it is not among them.
fn short_list(list: &[Subagent], shown: Option<&str>) -> Vec<usize> {
    let running: Vec<usize> = (0..list.len())
        .filter(|&i| {
            list.get(i)
                .is_some_and(|s| s.status == SubagentStatus::Running)
        })
        .collect();
    let mut places = if running.len() > SHORT_LIST {
        running
    } else {
        (list.len().saturating_sub(SHORT_LIST)..list.len()).collect()
    };
    if let Some(at) = shown.and_then(|id| list.iter().position(|s| s.id == id))
        && !places.contains(&at)
    {
        places.push(at);
        places.sort_unstable();
    }
    places
}

/// Subagents, as the reference draws them: the subagents newest first (the reverse of the
/// agent's order), each keeping its number in that order:
/// the short list ([`short_list`]) and one `<k> more…` row while some are not shown, or, when
/// `expanded`, all of them and a `show less` row. Each in three rows: its mark (the spinner
/// while it runs), number and title, with its clock right-aligned; its details, muted, with its
/// tokens right-aligned; and its lane, `·` in `border` with its span as `━` in its mark's
/// colour on an axis shared by the ones shown. Left out with no subagent.
pub(crate) fn subagents(
    info: &AgentInfo,
    (cols, now_ms): (u16, u64),
    expanded: bool,
) -> Option<Body> {
    let list = info.subagents.as_deref().filter(|l| !l.is_empty())?;
    let mut rows = Vec::new();
    let short = short_list(list, info.shown.as_deref());
    let hidden = list.len() - short.len();
    let places: Vec<usize> = if expanded {
        (0..list.len()).collect()
    } else {
        short
    };
    let shown: Vec<(usize, &Subagent)> = places
        .iter()
        .rev()
        .filter_map(|&i| list.get(i).map(|s| (i, s)))
        .collect();
    let end = |s: &Subagent| s.ended_ms.unwrap_or(now_ms).max(s.started_ms);
    let axis = (
        shown
            .iter()
            .map(|(_, s)| s.started_ms)
            .min()
            .unwrap_or(now_ms),
        shown.iter().map(|(_, s)| end(s)).max().unwrap_or(now_ms),
    );
    // While one runs, every clock and the lanes move with the time.
    let running = shown
        .iter()
        .any(|(_, s)| s.status == SubagentStatus::Running);
    let ticks = if running {
        Ticks::EverySecond
    } else {
        Ticks::Never
    };
    let lane_cols = cols.saturating_sub(LANE_INDENT);
    let indent = || Piece::new(" ".repeat(usize::from(LANE_INDENT)), Tone::Text);
    for (i, s) in shown {
        let hit = || Hit::Subagent(s.id.clone());
        let (mark, tone) = mark(s.status);
        let name = [&s.title, &s.agent]
            .into_iter()
            .find_map(|t| t.as_deref().map(clean).filter(|t| !t.is_empty()))
            .unwrap_or_else(|| "subagent".into());
        rows.push(
            BodyRow::Text {
                left: vec![mark, Piece::new(format!("{}: {name}", i + 1), Tone::Text)],
                right: Some(Piece::new(
                    pad(&clock(end(s) - s.started_ms), CLOCK_CELLS),
                    Tone::Muted,
                )),
                ticks,
            }
            .hit(hit()),
        );
        let tokens = s
            .tokens
            .map(|t| Piece::new(pad(&short_tokens(t), TOKEN_CELLS), Tone::Muted));
        let room = lane_cols.saturating_sub(tokens.as_ref().map_or(0, |t| t.cells() + 1));
        let text = details(s, room);
        if text.is_some() || tokens.is_some() {
            let mut left = vec![indent()];
            left.extend(text.map(|t| Piece::new(t, Tone::Muted)));
            rows.push(
                BodyRow::Text {
                    left,
                    right: tokens,
                    ticks: Ticks::Never,
                }
                .hit(hit()),
            );
        }
        let (first, cells) = span_cells((s.started_ms, end(s)), axis, lane_cols);
        rows.push(
            BodyRow::Lane {
                first,
                cells,
                tone,
                ticks,
            }
            .hit(hit()),
        );
    }
    if hidden > 0 {
        let (text, hit) = if expanded {
            ("show less".to_string(), Hit::Less)
        } else {
            (format!("{hidden} more…"), Hit::More)
        };
        rows.push(BodyRow::text(vec![indent(), Piece::new(text, Tone::Accent)]).hit(hit));
    }
    Some(Body { note: None, rows })
}
