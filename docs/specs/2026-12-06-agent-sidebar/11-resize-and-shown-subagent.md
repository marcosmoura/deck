---
type: shippable
status: done
---

# 11 — A resizable column, the shown subagent and a way back

## Scope

The user's fourth look at the column, on 7 Dec 2026:

> - Make the sidebar resizeable, up to a point that is safe for both the sidebar and the main
>   terminal
> - Remove the header with "0 run . 24 done..."
> - Add a highlighted style to the visible subagent
> - Add a button to return to the main agent when a subagent view is visible

This changes overview decision 17 (the column now has a highlighted row) and drops the tally of
sub-specs 04 and 07. Everything else stays.

The user can try: drag the column's left edge to make it wider or narrower; open a subagent (a
click, or the agent's own keys) and see its rows highlighted and a `Back to main` row at the top
of the column; click it to go back.

Crates: `deck-core` (the action, the remembered width, `AgentInfo.shown`, the pure
recognisers, a mark), `deck-daemon` (the width, the shown subagent for Claude Code and
Antigravity, going back), `deck-tui` (the drag, the highlight, the row), `deck` (the plugin).

## Requirements

### Resizing

1. **One remembered width.** The user asked on 7 Dec 2026 that a dragged width be "remembered for
   good". The daemon keeps one dragged width for every agent column, `agent_sidebar_width:
   Option<u16>` (`None`: `[agent_sidebar] width`), with the data `recent` directories live in:
   saved in `state.json` (`#[serde(default)]`, so an older file reads as `None`), carried by the
   handoff, and kept across daemon restarts. It travels to clients with the session view (a
   field appended to the view; 35 is unreleased), and `AgentSidebar::column` takes it, so the
   daemon (PTY size) and the client (draw) carve the same column (`layout::agent_split`,
   unchanged).
2. **Safe bounds.** A new pure `layout::agent_width_bounds(rect, n, area, gaps) -> Option<(u16,
   u16)>` gives the widths a column may be dragged to in that terminal's rect: at least 24 (the
   config's lower bound), at most the smaller of 80 (the config's upper bound) and what leaves the
   terminal its 80 columns (`AGENT_MIN_COLS`); `None` when even 24 does not fit. The existing
   rule stays: a column whose width no longer fits (the window shrank) hides, and comes back at
   that width when there is room again, even where the default width would still fit (the feature
   doc says so, so a vanished column is not a surprise).
3. **The drag.** A press in the column's left padding (its first two columns) starts a drag;
   horizontal motion sets the width so the column's left edge follows the pointer, clamped to the
   bounds of the dragged terminal; every other agent column takes the same width (one that does
   not fit in its own rect hides, requirement 2). While the pointer is over that padding or a drag runs, its first column draws a `│` in
   `accent` from below the title to the bottom (the column's only resize mark). The client sends
   the new `Action::SetAgentSidebarWidth { terminal, width }` (appended) at most every
   `resize::DRAG_EVERY`, with a held last motion applied once the throttle allows, as the sidebar
   drag does. The daemon clamps the width to that terminal's bounds, stores it,
   saves the state, resizes every agent terminal's PTY and sends the views. A press there does not focus the terminal and reaches no program.
   `SetAgentSidebarWidth` and `ShowMainAgent` (requirement 8) are sent by the client only: not
   bindable to a key and not in the command palette, like `OpenSubagent`.
4. **Config.** Editing `[agent_sidebar] width` in `config.toml` forgets the dragged width (and
   saves that); any other edit keeps it. `prefix i` keeps it.

### The tally

5. The Subagents section loses its tally row (`● n run · ✓ n done · …`), and with it the wrap
   rules of 07 and the tally tests; the subagents start on the row after the header.

### The shown subagent

6. **What is shown.** `AgentInfo` gains `shown: Option<String>`, the id of the subagent the agent
   is showing (a `Change::Shown(Option<String>)`, appended; no protocol bump, 35 is
   unreleased). It is set only to an id in `subagents`, and cleared with the info and when that
   subagent leaves the list.
   - **OpenCode:** the plugin's snapshot gains `shown`: the route's `sessionID` when it is a
     session of the shown root's family other than the root, else absent (whole-state rule:
     absent clears). The plugin sends a snapshot at once after its own navigation (sub-spec 09
     and requirement 9) instead of waiting for the next tick.
   - **Claude Code and Antigravity:** the daemon reads the terminal's screen with sub-spec 10's
     reader and a new pure `open_subagent::shown(kind, cells, subagents) -> Option<id>`, using the
     same recognisers as 10's "already shown" check (Claude Code: the transcript view whose rule
     ends with a subagent's description, only when no other subagent shares it; Antigravity: the
     detail view whose `ID:` is a subagent's bound conversation), the description matched after
     the agent's own `…` cut as in 10. It reads after the terminal's output, at most every 500 ms
     per terminal, with one held read done when the throttle allows so the last screen is always
     read, and only for a hooked Claude Code or Antigravity
     terminal whose column is shown and has subagents; a read that finds no view clears `shown`.
     The screen text is never kept or logged. Reads go on while a sub-spec 10 driver runs, so
     `shown` (and the back row) can drop for a moment while the panel or `/tasks` is open.
7. **The highlight.** The shown subagent's three rows get the selected-row style of DECK-58's
   sidebar (`Surface::selected_row`: the `Selected` shade with its accent bar in the filled look,
   the band in the bordered look). Its rect runs from the column's first cell (the left padding,
   where the filled look's `▌` bar goes) to the end of the text width, so no mark is covered; in
   the bordered look the band starts after the border's line. While the drag's `│` mark
   (requirement 3) shows, it wins in that first cell. The rows' own colours stay. A
   shown subagent folded into `<k> more…` makes the short list show it too (as an eighth row).

### Back to the main agent

8. **The row.** While `shown` is set, a fixed row under the title (the first fixed row when there
   is no title; it counts in the fixed rows for scrolling and hit testing, not scrolled)
   reads `← Back to main` in `accent`: a new `Mark::Back` (`←`; Nerd `nf-fa-arrow_left`) and a
   blank, then the text. It gets the header hover, and a click on it sends the new
   `Action::ShowMainAgent { terminal }` (appended) without focusing the terminal.
9. **Going back.** The daemon checks the terminal is hooked and its info has `shown`, then:
   - **OpenCode:** writes `@main` through sub-spec 09's `open/` file. The plugin, on `@main`,
     navigates to the root of the route it shows (`ctx.data.session.root`), and sends a snapshot.
   - **Claude Code:** a driver like sub-spec 10's, with the same guard (the transcript view's
     prompt must hold only its dim placeholder, unless the panel already has the focus), bounds,
     stop rules and notices, driven by the selection and reading the screen after each key:
     with the prompt focused, `↓`; when that focused a footer item (the footer reads `enter to
     view tasks` and no panel row is selected, cc-18), `↓` again; once a panel row is selected
     (cc-17, cc-19), `↑` until the selected row is `main` (the panel's top row); `Enter` only on
     `main`, never on a footer item. Done when no rule ends with a description (cc-14). The
     panel keeps the focus afterwards (cc-14); the user's next key or `Esc` returns to the
     prompt, which the feature doc says. Never `Esc` from deck.
   - **Antigravity:** `Esc` in the recognised detail view (ag-08 to ag-08b), `Esc` in the
     recognised Agent Manager (ag-08b to ag-08c); done when the prompt shows. Each `Esc` is sent
     only after reading the screen and recognising that view.
     A refused or failed attempt shows 10's notices, except that a failed or timed-out one reads
     `couldn't go back to the main conversation in <agent>`; success clears `shown` at the next read or
     snapshot.

## Screen

The filled look, a subagent shown (`▌` is the selected row's accent bar):

```text
  Review DECK-59 sub-spec 10
  ← Back to main

  ▼ Subagents
  ⠋ 3: Fix review findings, 10    2:05
    worker · Opus 5.5 · medium     98K
    ························━━━━━━━━━━
▌ ✓ 2: Review DECK-59 sub-spec…   3:40
▌   reviewer · Opus 5.5 · high    171K
▌   ·············━━━━━━━━·············
  ✓ 1: DECK-59 sub-spec 10        9:12
    worker · Opus 5.5 · medium    120K
    ━━━━━━━━━·························
```

## Acceptance criteria

- [x] Layout tests: `agent_width_bounds` (fits, only 24 fits, nothing fits, capped at 80); the
      column carved with a dragged width; a dragged width that no longer fits hides the column.
- [x] Through `App`: a drag on the left padding sends throttled `SetAgentSidebarWidth` clamped to
      the bounds, ends on the pointer with no later motion, does not focus or reach the program;
      the `│` mark on hover and drag.
- [x] Daemon tests: the width stored, clamped to the dragged terminal's bounds, every agent PTY
      resized; it is saved and read back after a daemon restart, an older `state.json` reads as
      `None`; it survives a handoff; a config `width` edit forgets it; `prefix i` keeps it.
- [x] The tally gone: drawing tests and the e2e captures updated.
- [x] `shown`: the OpenCode reducer (present, absent, not a subagent); the pure `shown` over the
      fixtures (cc-12, cc-15, cc-17 shown; cc-01, cc-14 not; a shared description not; ag-08
      shown when its `ID:` is bound, not otherwise); a daemon test with a fake agent that
      replays fixtures (shown set, then cleared), the 500 ms throttle on the daemon's clock.
- [x] The highlight drawn on the shown subagent's three rows in both looks; a folded one shown.
- [x] The back row: drawn only while `shown`, hover, click sends the action without focus;
      daemon tests for each agent (OpenCode writes `@main`; Claude Code driven from cc-12, cc-15
      and cc-17 to `main` and `⏎`, never `⏎` on a footer item, none with a draft; Antigravity's two `Esc` from ag-08 and none on an unrecognised
      screen); the plugin's node test navigates to the root on `@main`.
- [x] `docs/features/agent-sidebar.md` (resizing, the shown subagent, the back row, no tally),
      `docs/features/config.md` (a config `width` edit forgets the dragged width),
      `docs/architecture.md` (Protocol and state: the remembered width, `shown`, the two actions; the shown read),
      `docs/features/privacy.md` (the shown read) updated.
- [x] `cargo clippy` with warnings denied and `just test-crate` for each crate touched pass;
      `just check` passes before the commit (lead).

## Notes

- The main sidebar's dragged width belongs to the client (`docs/features/sidebar.md`); the
  column's cannot, because it changes the terminal's PTY size, which the daemon owns (overview
  decision 6, `layout::agent_split`).
- Going back in Claude Code follows the recorded screens cc-12, cc-15, cc-17, cc-18, cc-19 and
  cc-14; the number of keys depends on the screen (a footer item is there only while shells or
  monitors run).
