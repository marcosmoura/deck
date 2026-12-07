---
type: shippable
status: done
---

# 02 — The agent column

## Scope

The user can try: with deck's hooks installed, start `claude`, `opencode` or `agy` in a terminal
wider than 120 columns; once the agent's first hook event arrives, a column 40 columns wide
appears on its right with the directory and branch at the bottom, the first prompt as the title
once the agent has one, and a muted `…` for each section the agent will fill once it reports; the
agent redraws narrower. Without the hooks there is no column. `prefix i` hides and shows
it; narrowing the window below 120 columns hides it by itself. In a grid, each agent terminal has
its own column inside its own rect, under its title row. The sections themselves fill in sub-specs 03 to 06.

Crates: `deck-core` (`layout.rs`, `icons.rs`, `config.rs` actions), `deck-daemon` (PTY sizing in
the layout pass), `deck-tui` (new `agent_column.rs`, `draw.rs`, `app.rs`, `graphics.rs`),
and the icon assets.

Start from `layout::panel_rects`, the daemon's layout pass (where PTY sizes come from the rects),
`draw::draw_grid`, DECK-58's `surface.rs` and `App::filled()`, `sidebar::icon_slot`,
`graphics::mask`, `crates/deck-tui/assets/icons/README.md`.

## Requirements

### Carving (deck-core, both sides)

1. New `layout::agent_split(rect: Rect, n: usize, area: Rect, gaps: Gaps, width: u16) -> Split`:
   the terminal's inner rect (DECK-58's `layout::inner(rect, n, area, gaps)`, with the `gaps` a
   terminal running an agent gets, `Gaps::new(config.gaps, config.padding).for_terminal(true)`:
   its block without its title row when `n >= 2` and without padding, DECK-58 part 13
   requirement 21, exactly as the PTY size is computed) loses its rightmost `width` columns to
   the column, which so reaches the block's right edge. The title row still spans the terminal and its column. `Split::Whole(inner)` when
   fewer than 80 columns or 8 rows would remain for the terminal, else `Split::Column { term,
   column }`. Pure, unit-tested with the grid shapes. The client's look (filled or bordered) never
   changes the split: it only changes what is drawn inside the column's fixed width.
2. A terminal has a column when `config.agent_sidebar.enabled`, its view has an agent state and
   `hooked` is set (sub-spec 01 requirement 7; overview decision 10: an agent found only by its
   process gets none, and a hooked state that fell back to the process state keeps its column),
   `!info_hidden`, and `agent_split` gives `Column`. The daemon sizes the PTY to `term` and the
   client draws the terminal in `term`, both from the same inputs (the session view and the
   viewport the daemon follows), as with `layout` today. A change of any input (agent state
   appearing or cleared, `info_hidden`, a config reload, a resize) goes through the existing
   layout pass and its PTY resize checks.
3. Clicks, the wheel and text selection inside `term` map to the terminal as today; inside the
   column they never reach the program. Scroll mode and copy mode use `term`. Boundary drags
   (DECK-58 parts 05 and 13: the gap column and the gap row) are unchanged, since the column is
   inside the terminal's inner rect. In the filled look the column is drawn on the block's
   `panel` shade.

### Drawing (deck-tui, new `agent_column.rs`)

4. The column: one row of padding at the top, two columns of padding left and right (36 text
   columns at the default width). Filled look: every cell has the `panel` background. Bordered
   look: `default` background and a `│` in `border` on its first column (the padding then counts
   from the next one).
5. Top to bottom (sections are separated by one blank row; a section with no data and nothing
   pending is left out, overview decision 2):
   - the title, bold, at most 2 rows, cut with `…` by display cells; `AgentInfo.title`, else the
     agent state's first prompt, else nothing;
   - the sections of sub-specs 03 to 06, in the order Context, MCP, Provider, Subagents; a section
     still in `AgentInfo::pending` is its header and one muted `…` row (sub-spec 01 requirement
     3); with no info yet, the pending sections are `agent_info::fills(kind)`;
   - the last row: the directory (the terminal's `cwd`, `~` for the home directory, cut from the
     left with `…`) in `muted`, then `:<branch>` when the branch is known; a row that does not fit
     loses the directory first. With no `cwd` (`TerminalView.cwd` is `None`) there is no branch
     either, and the row is left out.
     Rows that do not fit the column's height are cut from the bottom of the sections; the last row
     always shows.
6. Section headers: the caret icon (the existing `Expanded`/`Collapsed` icons, two cells, then a
   space) and the name in bold, with a right-aligned muted value when the section has one. A left
   click on a header row folds or unfolds it; the header under the pointer is drawn with DECK-58's
   `surface::hover_row` (`element` in the filled look, the `hover` role in the bordered look). Folds are client state per terminal, start as the overview says (MCP folded, the
   others open), and are forgotten when the terminal leaves the session view.
7. Text in a row is cut by display cells, wide characters never split; a right-aligned value
   takes precedence over the left text, which is cut with `…`. Control characters never reach the
   screen (the daemon cleaned them; the client does not rely on it and drops any that remain).
8. Icons follow the client's tier (DECK-20): images in Ghostty and kitty, glyphs elsewhere, in
   `icon_slot`'s two cells, drawn through `sidebar::icon_slot` so that they darken with the rest
   under a dialog's backdrop (DECK-58 part 04). New icons, Hugeicons 4.4.0 stroke-rounded (MIT) like the others, with
   their masks made by the README's steps and glyphs in `icons::unicode` and `icons::nerd`:
   `Tick` (`tick-02`, glyph `✓`), `Cross` (`cancel-01`, `×`), `Stop` (`stop`, `■`), `Dot`
   (`circle`, filled, `●`). The running mark is the existing spinner. If a named Hugeicon does not
   exist in 4.4.0, the worker picks the closest one and records the name in the README.
9. A redraw is needed only on an info, branch or view change, a fold, a hover change, and the
   once-a-second tick of a running subagent's clock while one is visible (sub-spec 04 adds the
   clock; this sub-spec adds the timer rule, like the spinner's: it stops when no visible column
   shows a running clock).

### The key

10. New action `toggle_agent_sidebar`, default key `i` after the prefix, in `[keys]` and
    `default.toml` ("Show or hide the agent column of the focused terminal"). It sends
    `Action::ToggleAgentSidebar` for the focused terminal; with no agent there it flashes
    `no agent in this terminal` as a toast. DECK-58's command palette lists it in the Panels group: the palette reads
    `DEFAULT_BINDINGS`, so the action's `HelpGroup::Panels` entry is all it needs. `i` is free in
    DECK-58's new default keys (its part 12).

## Screen

Filled look, default width 40, a Claude Code terminal before its first report, then with a title
(`░` is `panel`; the terminal is on the left, the column on the right; `▶`/`▼` are the caret
icons, `…` muted; the `│` only mark where the two rects begin and end, nothing is drawn there):

```text
│ terminal (PTY 80 columns or more) │░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░│
│                                   │░░Fix the login bug                   ░░│  ← title, bold
│                                   │░░                                    ░░│
│                                   │░░▼ Context                           ░░│  ← header, bold
│                                   │░░…                                   ░░│  ← pending, muted
│                                   │░░                                    ░░│
│                                   │░░▼ Provider                          ░░│
│                                   │░░…                                   ░░│
│                                   │░░            (blank rows)            ░░│
│                                   │░░~/Projects/deck:main                ░░│  ← muted
```

A grid of two terminals in the filled look (not to scale): the left one runs an agent, the right
one is a shell and has no column. DECK-58's title row spans the terminal and its column, and the
column ends at the gap column:

```text
┃ 1 ✻  claude · Fix the login bug              ⠹     2 ❯  zsh
 terminal                 ░░Fix the login bug  ░░    $
                          ░░…                  ░░
```

Bordered look (no truecolor, colours not answered, or `[theme] look = "bordered"`): the same rows on the default background, with a
`│` in `border` as the column's first cell.

A window too narrow (the terminal would keep fewer than 80 columns): no column, the terminal
takes its whole inner rect.

## Acceptance criteria

- [x] `agent_split` unit tests: one terminal (no title row), a 2×2 grid (title rows and the gap
      column), the 80-column and
      8-row limits, widths 24 and 80; its `term` equals what the daemon gives the PTY.
- [x] The daemon sizes an agent terminal's PTY to `term` (daemon test: a terminal gets a hook
      agent state, its PTY narrows by 40; `ToggleAgentSidebar` widens it back; the agent leaving
      widens it); a terminal with a process-only agent state keeps its full width; a hooked state
      that falls back to the process state after 60 s keeps the narrow width.
- [x] End-to-end: a fake `claude` (a script found by the `process` rule) with hooks sends a
      `SessionStart`; the capture shows the column with the pending sections and the directory and
      branch of a temp git repository; `prefix i` hides it and the capture shows the full-width
      terminal; a window narrowed under 120 columns shows no column.
- [x] End-to-end: a 2-terminal grid with one agent shows one column, inside that terminal's rect and under
      its title row.
- [x] End-to-end: a click on a section header folds it (the `…` row goes) and a second click
      unfolds it; the click never reaches the program (the fake agent logs no mouse input).
- [x] The new icons have masks and glyphs; the README lists them; `graphics::mask` covers them.
- [x] `docs/features/agent-sidebar.md` exists (the column, the key, the config, the 80-column
      rule, the sections as placeholders for 03 to 06), `docs/index.md` lists it,
      `docs/features/keys.md`, `config.md` and `layout.md` are updated, and `docs/architecture.md`
      Layout and Client describe `agent_split` and the column.
- [x] `cargo clippy -p deck-core -p deck-daemon -p deck-tui --all-targets -- -D warnings` and
      `just test-crate` for each pass; `just check` passes before the commit (lead).

## Tests

- `deck-core`: `agent_split`, the new action and its default key, the icons' glyph tables.
- `deck-daemon`: PTY width with and without the column, toggle, agent cleared.
- `deck-tui`: unit tests of `agent_column` drawing into a buffer (title cut by cells with a wide
  character, directory cut from the left, branch kept, rows cut from the bottom, pending rows,
  folds, bordered look), hit-testing of header rows.
- End-to-end (`crates/deck/tests/`): the scenarios above in the filled look (the harness answers
  its colours by default), plus one in the bordered look (`silent_colors()`).

## Notes

- Edge cases: a window resized under 120 columns while the agent prints (both sides compute
  `agent_split` from the same viewport, so the PTY and the drawing agree); two clients of
  different sizes (the daemon follows one viewport for PTY sizes, as today; the other client draws
  with its own layout, as it already does for grids); the agent exiting (the state clears 3 s
  after it left the foreground with hooks, and the column goes with it); a daemon restart
  (`info_hidden` is lost and every column comes back).
- Starting `claude` in a shell narrows the terminal when its first hook event arrives
  (`SessionStart` for Claude Code and Antigravity, `session.created` or the first status event for
  OpenCode), then the PTY resizes; Claude Code, OpenCode and `agy` all redraw on a resize. An
  agent without hooks keeps the full width (overview decision 10).
- The names used here for DECK-58's look (`panel`, `element`, `App::filled()`, `surface.rs`) were
  checked against its approved spec on 6 Dec 2026. In its bordered look a line is drawn inside
  the same rect, so the column's `│` on its first column fits it.
- Updated on 7 Dec 2026 after DECK-58 merged: `layout::inner` and every layout function that
  takes the panel area now take `layout::Gaps` (DECK-58 part 13 requirements 16 to 21), and a
  terminal running an agent has no padding (`Gaps::for_terminal`), so `agent_split` takes the
  `Gaps` too and carves the column from that unpadded inner rect, on both sides.
