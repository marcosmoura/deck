---
type: shippable
status: done
---

# 05 — Title rows and gaps in place of boxes

## Scope

After this part, a panel with two or more terminals shows no boxes: each terminal has a shaded
title row with its number, icon, name and status, one blank column separates terminals side by
side, and the focused terminal's title row is lighter, with the accent bar and its name in bold.
A terminal gains the cells its border took: one column on each side but for the gap, and its
bottom row.

Owning crates: `deck-core` (the layout), `deck-daemon` (PTY sizes), `deck-tui` (drawing, mouse),
`deck` (end-to-end tests).

Start from `deck-core/src/layout.rs` (`layout`, `inner`, `fits`, `fit`, `panel_rects`,
`has_room_for`, `MIN_INNER`, `move_boundary`, `resize`, `ratio_at`, `hit_boundary`), the daemon's callers
(`deck-daemon/src/server.rs`, `apply_sizes` and the add-terminal path), `deck-tui/src/grid.rs`
(`Grid::of`, `bordered`, and `inner`, which repeats the border rule with its own arithmetic), `draw::draw_grid`, `terminal_label`,
`agent::title_mark`, `deck-tui/src/resize.rs` (which filters on `Grid::bordered`), and
[reference/mock.py](reference/mock.py) (`term_title`, `terminals`).

## Requirements

### The layout (deck-core, both sides)

1. `layout::layout` is unchanged: it tiles the panel area with one rect per terminal.
2. `layout::inner` takes the panel area and returns the terminal's inner rect, not a size:
   `inner(rect: Rect, n: usize, area: Rect) -> Rect`.
   - `n = 1`: the whole rect.
   - `n ≥ 2`: the rect without its top row (the title row) and, when the rect's right edge is
     left of the area's right edge, without its last column (the gap). At least 1×1.
3. `MIN_INNER` stays 10×3. The smallest track is no longer the minimum plus a border of 2:
   `fit` and `move_boundary` (behind `resize` and `ratio_at`) write that `+ 2` themselves today.
   A row track is at least `min_rows + 1` (the title row); a column track is at least
   `min_cols + 1` (the gap), the right-most one included, so one rule holds for every track and
   the right-most terminal can be one column wider than the minimum. `fits` tests the tracks
   against these minimums, as `fit` does (three terminals in 21 columns, tracks of 11 and 10,
   do not fit); `panel_rects` and `has_room_for` follow.
4. The daemon sizes every PTY from `inner` (`apply_sizes`, the add-terminal path, and any other
   caller of the old function). The inner rect is part of what protocol version 34 (part 01)
   means: a client and a daemon must agree on it.
5. `layout::hit_boundary` hits a boundary between columns on the gap column, and a boundary
   between rows on the title row of the terminal below it. A dragged boundary still lands on the
   pointer's cell.

### Drawing (deck-tui)

6. `Grid::inner` and the mouse hit test call `layout::inner` in place of their own arithmetic;
   `Grid::bordered` goes away, and `resize.rs` asks for two or more terminals instead. A
   terminal's cells, its cursor, selection, scroll-mode marks, links and placed images are drawn
   in the inner rect.
7. **The title row** spans the rect's width without the gap column:
   - column 0: `┃` in `accent` when focused, else blank;
   - from column 2: the terminal's number in `muted`;
   - two columns after the number: the program icon (`sidebar::icon_slot`, two cells), an
     agent's in its brand colour, others in the text colour when focused and `muted` otherwise;
   - one column later: the name, which is today's border title without its status slot and
     number (`zsh`; `claude · Fix login bug` for an agent; ` · exited <code>` in `muted` after it
     for a kept terminal), bold in the text colour when focused, `muted` otherwise, cut with `…`
     before the status;
   - the status mark of an agent or a running command, as in today's border title, in the two
     cells that end two columns before the row's end.
8. Filled look: the row's background is `element` when focused and `panel` otherwise; the gap
   column has the default background. The panel that is not active has no focused title row.
9. A press and release on a title row without moving focuses that terminal; a press that moves
   to another row starts the row-boundary drag of requirement 5, for a terminal that has one
   above it. A right click on a title row opens what a right click on the border opens today.
10. While a boundary is dragged, the gap column shows `┃` in `accent`, and the title row of the
    terminal below a dragged row boundary has the `selected` background. The floating bar's
    `RESIZE` badge is unchanged.
11. A panel with one terminal has no title row and no gap, as today.
12. **Bordered look**: the same rects. The title row is a `─` rule in `border`
    (`border_focused` for the focused terminal) with the same texts over it and no bar; the gap
    column is `│` in `border`, `┃` in `accent` while dragged.

## Screen

A panel area 90 columns wide with two terminals; the first is focused and runs an agent that is
working, the second runs a command.

```text
┃ 1 ✻  claude · Redesign the TUI         ⠹      2 ❯  zsh                                ⠹

 > redesign the sidebar in OpenCode's style    deck on main [!9] is v0.3.0
                                               ❯ just test-crate deck-tui
```

The first title row has the `element` background and bold text; the second has `panel` and
`muted` text. Column 44 is the gap. Three terminals (the main split on the left):

```text
┃ 1 ❯  zsh                                      2 ❯  zsh


                                                3 ✎  nvim · layout.rs

```

Bordered look:

```text
─ 1 ❯  zsh ─────────────────────────────────│─ 2 ❯  zsh ────────────────────────────────────
                                            │
```

The exact cells: `term_title` in [reference/mock.py](reference/mock.py); the main screen of
`reference/compare.html`, beside deck's grid today.

## Acceptance criteria

- [x] In a panel with two terminals side by side in an area `w` columns wide, the PTYs are
      `floor(w / 2) − 1` and `w − floor(w / 2)` columns wide and one row shorter than the area;
      with one terminal the PTY is the whole area.
- [x] No border is drawn. Each terminal of a panel with several has its title row; the focused
      one has the `element` background, the `┃` bar and a bold name, the others `panel` and
      `muted`.
- [x] An agent's title row shows its icon in its brand colour, `<kind> · <name>` and its status
      mark at the right; a kept terminal that exited shows ` · exited <code>`.
- [x] Dragging the gap column resizes the columns and dragging a title row resizes the rows; a
      click on a title row focuses its terminal.
- [x] The daemon and the client compute the same inner rects, and a
      program's output fills its terminal to the gap and to the area's bottom row.
- [x] The bordered look draws the rule and the `│` gap in the same cells.
- [x] `docs/features/layout.md`, `docs/features/agents.md` (grid titles) and
      `docs/architecture.md` (Layout, Protocol) describe the above.
- [x] `just check` passes.

## Tests

- `deck-core`, `layout`: `inner` for `n` = 1 to 6 in an 80×24 and a 200×60 area, for rects at
  and off the right edge; an area so small that an inner rect clamps to 1×1; `fits` and
  `has_room_for` at the new minimum; `hit_boundary` on a gap column, on a title row, on the
  first terminal's title row (no boundary) and one cell off each; `fit` and a key `resize` at
  the new minimum track sizes, and a drag (`ratio_at`) that stops at them.
- `deck-daemon`: the PTY sizes after adding a second and a third terminal, after closing one,
  after a viewport change, and with two clients of different sizes attached to one session.
- `deck-tui` (`grid_tests`, `resize_tests`, the grid tests in `draw.rs`): the title row's cells
  for a shell, an agent in each status, a kept terminal, a number of two digits, a name cut by
  the status, a wide-character name; focus moving between terminals; the dragged states; one
  terminal; both looks.
- End-to-end: two terminals print a line as wide as their PTY and neither wraps nor leaves a
  blank column; a drag of the gap column and of a title row; a click on a title row focuses;
  `prefix t` then `prefix x` goes from one terminal to two and back and the first terminal gets
  its top row back.

## Notes

- Every terminal's size changes with this part, so programs get one resize when a client and a
  daemon of the new version first lay a panel out.
- DECK-59's `layout::agent_split` is specified against the old `inner(rect, n)`; that spec is
  updated after this one is approved (the overview's Affected docs).
- A live upgrade hands the new daemon each terminal's old size, computed with the border rule.
  The new daemon lays every adopted session out again (`apply_sizes` at the end of `adopt`), so
  the PTYs have the new inner sizes before the first client attaches.
- This part touches four crates. If it runs long, requirements 9 and 10 (the title row's mouse
  and the dragged states) can be finished in a follow-up commit of the same part; say so in the
  report rather than cutting tests.
- Part 13 changes this geometry: padding around and between terminals, a gap row, the title row
  no longer a boundary.
