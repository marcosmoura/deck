---
type: shippable
status: done
---

# 13 — Terminals as shaded blocks with padding around them

## Scope

After this part, every terminal in the grid is a shaded block: its cells sit on the `panel`
shade (the sidebar's surface), and one cell of the terminal's own background separates it from
its neighbours, from the sidebar and from the window's edges. A panel with one terminal has the
padding only on its left and right. Programs that ask for the background colour get the shade
they are drawn on.

Asked by the user while part 09 was being built: "Between each panel, even when only one, we
should have a 1 char padding", with the terminals on `#242535` and the padding on `#1e1e2f` (the
`panel` shade and the terminal's background on their Catppuccin terminal). Their answers:
padding on every side, except a single terminal, which has it only on the left and right; title
rows stay as each block's top row; programs are told the shade; the bordered look takes the same
geometry with no fills.

This part changes part 05's geometry; part 05's title rows, their texts and their colours stay.

Owning crates: `deck-core` (the layout), `deck-daemon` (PTY sizes, the colours told to
programs), `deck-tui` (drawing, mouse, the colours sent at attach), `deck` (end-to-end tests).

Start from `deck-core/src/layout.rs` (`layout`, `inner`, `track_minimums`, `fits`, `fit`,
`move_boundary`, `resize`, `ratio_at`, `hit_boundary`, `panel_rects`, `has_room_for`,
`MIN_INNER`), the daemon's callers of `inner` (`deck-daemon/src/server.rs` `apply_sizes`, the
add-terminal path, `server/handoff.rs` `adopt`), the daemon's answers to OSC 10, 11 and 4 from
`Hello.colors` (`OuterColors`), `deck-tui/src/grid.rs` (`Grid::several`, `inner`, `title`,
`gap`, `title_at`, `boundary_rects`), `draw::draw_grid`, `draw_title`, `draw_gap`, the cell
conversion that draws a terminal's cells, `deck-tui/src/resize.rs`, `deck-tui/src/colors.rs`
(the probe and `Hello.colors`) and `deck-tui/src/surface.rs`.

## Requirements

### The layout (deck-core, both sides)

1. The **panel area** is the window right of the sidebar, as today. With `n ≥ 2` terminals, the
   grid is laid out in the panel area inset by one cell on every side. With `n = 1`, the
   terminal's block is the panel area without its first and last columns; it keeps the full
   height. Where the panel area is under 3 columns (or, with `n ≥ 2`, under 3 rows), that axis
   is not inset; blocks and inner rects are at least 1×1, as in part 05.
2. A track that ends before the inset area's right edge loses its last column to the gap; one
   that ends before the inset area's bottom edge loses its last row to the gap. The right-most
   and bottom-most tracks lose nothing (the outer padding is outside the inset area). So one
   blank column separates terminals side by side and one blank row terminals one above the
   other.
3. A terminal's **block** is its tile without its gap column and gap row. With `n ≥ 2` the
   block's top row is its title row (part 05) and the rest is the inner rect; with `n = 1` there
   is no title row and the block is the inner rect.
4. New `layout::inset(area: Rect, n: usize) -> Rect`: for `n ≥ 2` the panel area without one
   cell on every side, for `n = 1` without its first and last columns, for `n = 0` the area
   (with requirement 1's small-area rule). Every public `layout` function that takes an `area`
   (`fits`, `fit`, `panel_rects`, `has_room_for`, `resize`, `ratio_at`, `move_boundary`,
   `hit_boundary`, `inner`) takes the panel area and insets it itself; `layout::layout` is
   unchanged and tiles whatever area it is given, so the golden layouts stay. `inner(rect, n,
   area)` keeps part 05's signature, `area` being the panel area, and gives the inner rect; a
   `block(rect, n, area)` beside it gives the block. They depend only on those inputs, never on
   the look; the daemon sizes every PTY from `inner` and the client draws from both. Protocol
   version 34 still holds, with this rule as part of what it means.
5. Track minimums: a column track is at least `MIN_INNER.0 + 1` (the gap), a row track at least
   `MIN_INNER.1 + 2` (the title row and the gap), every track included, as part 05 did for the
   right-most column; `fits`, `fit`, `panel_rects` and `has_room_for` test the tracks of the
   inset area. A panel with one terminal needs `MIN_INNER.0 + 2` columns.
6. `hit_boundary` hits a boundary between columns on the gap column and a boundary between rows
   on the gap row; where a gap column crosses a gap row, the column wins; padding outside the
   inset area hits nothing. A title row no longer resizes: a press on it focuses its terminal
   (part 05's click), a press that moves does nothing more, and a right click opens what it
   opens today (part 05 requirement 9).
7. A live upgrade lays adopted sessions out again (part 05), so PTYs take the new sizes.

### Drawing (deck-tui)

8. **Filled look.** A block's inner rect is first filled with the `panel` shade; then each run
   is drawn with a `Default` background replaced by the shade (the foreground left `Default`,
   so the outer terminal's reverse gives a text-colour background and shade text for a reversed
   default cell). A run with its own background keeps it, so cells past a line's last run, a
   terminal with no screen yet and the rows under a short screen are all on the shade.
   Selection, search and scroll-mode marks draw over as today. Kitty placeholder cells a program
   placed (`draw_images`) and the client's reversed-image colour resolution
   (`convert::classify`) use the shade as the default background. The title rows keep part 05's colours
   (`element` with the accent bar when focused, `panel` otherwise, so an unfocused title row is
   one with its block). Image placeholders a program placed sit on the shade.
9. The padding cells (around the grid, between terminals, beside the sidebar) have the
   terminal's default background and nothing in them.
10. While a boundary is dragged, its gap column shows `┃` in `accent` and its gap row `━` in
    `accent` along the dragged boundary; the dragged line wins a crossing cell. This replaces
    part 05 requirement 10's `selected` title row.
11. A press or a right click on a padding cell does nothing and reaches no program; the wheel
    over padding scrolls nothing. Selection, copy, search, links and mouse reports are inside
    the inner rect, as today.
12. **Bordered look.** The same blocks and rects, no fills: the title rows as part 05's `─`
    rules, a gap column as `│` in `border` from the top of the inset area to its bottom
    (through gap rows, with no joins, as part 05's gap met its title rules), the gap rows and
    the outer padding blank, so a title rule is the only line between two terminals one above
    the other. While dragged, the gap column is `┃` in `accent` and a dragged row boundary's
    title rule is drawn in `accent`.
13. The floating bar keeps its place (part 06: over the panel area's last row, which is now the
    bottom padding of a grid), and toasts keep the top right, over padding and blocks.

### The background programs are told (deck-tui, deck-daemon)

14. In the filled look, a program that asks for the background colour (OSC 11) gets the `panel`
    shade, and OSC 10 the text colour, so programs that follow the terminal (such as OpenCode)
    shade from the colour they are drawn on. In the bordered look they get the terminal's
    background, as today.
15. `Hello.colors` becomes the colours programs are told: in the filled look
    `{ fg: text, bg: panel }`, in the bordered look the outer terminal's own, `None` when
    unknown. A new `ClientMsg::Colors(Option<OuterColors>)`, added at the end of the enum in
    version 34, sends them again when they change: after late probe answers (decision 23), and
    when a config reload changes the look, `[theme] panel` or the shades. The daemon stores them
    on the client and calls `publish_colors`. A session answers with the colours of the client
    it follows (the most recently active), as today, and a program that asked before a change
    keeps its answer until it asks again.

### Changed on 7 Dec 2026, after the build

The user tried the build and changed the spacing three times on 7 Dec 2026. These requirements
replace 1, 2, 4, 5, 9 and 13 above where they disagree; the Screen section below shows the
first version.

16. **Gaps only between terminals and beside the sidebar.** "We should ONLY have gaps between
    the terminals. Top, right and bottom paddings … should be removed. The gaps should be ONLY
    between terminals and from the left sidebar to the panels"; "Make it just as gaps = true.
    Vertically, it should be 1 and horizontally 2." New `layout::Gaps { left, col, row, pad_x,
    pad_y }`. With the top-level config key `gaps = true` (the default): two blank columns
    beside the sidebar (`left`) and between terminals side by side (`col`), one blank row
    between terminals one above the other (`row`); nothing at the top, right or bottom of the
    panel area. `gaps = false`: none; the terminals touch each other and the sidebar, and
    resizing is by key only (no gap to drag). `layout::inset` takes the first `left` columns off
    for any `n ≥ 1`; a track that ends before the inset area's right or bottom edge loses its
    last `col` columns or `row` rows to the gap.
17. **Padding inside the blocks.** "Add paddings INSIDE the panels themselves", its own setting,
    two columns and one row: the top-level key `padding = true` (the default) gives `pad_x` 2 and
    `pad_y` 1; the inner rect is the block without its title row and without two columns on
    either side and a row above and below the screen, those cells on the block's shade and
    reaching no program. An axis too short for its padding keeps one cell.
18. Every `layout` function that takes the panel area also takes the `Gaps`
    (`Gaps::new(config.gaps, config.padding)`), on both sides; `Config.gaps` and
    `Config.padding` are appended at the end of `Config` in version 34, and a config reload that
    changes either sizes every session's terminals again. Track minimums: a column track at
    least `MIN_INNER.0 + 2·pad_x + col`, a row track `MIN_INNER.1 + 2·pad_y + 1 + row`; one
    terminal needs `MIN_INNER.0 + 2·pad_x + left` columns and `MIN_INNER.1 + 2·pad_y` rows.
19. `hit_boundary` hits a boundary on any of its gap columns or on its gap row; the gap beside
    the sidebar hits nothing. In the bordered look the gap's line is drawn in its first column,
    and the drag highlight too.
20. The sidebar's chips have the same margin on both sides (the user's screenshot: "The padding
    on the right is larger than on the left of the sidebar"): the collapse chip moves from
    column 0 to column 1 (as the bottom bar's `New` chip), the session name to column 5, and the
    `New space` and `Resume` chips end at the sidebar's last column, against the separator.
    The list's items move one column right too ("Add an extra padding space on the left of the
    sidebar items"): a space's name and a panel row's icon start at column 2, under the collapse
    chip's icon.
21. **No padding while an agent runs** (asked on 7 Dec 2026: "when agents are running, remove
    the padding of the terminal that its in"): a terminal whose model has an agent is laid out
    without the padding (`Gaps::for_terminal`), on both sides; its block stays, and the padding
    comes back when the agent leaves. The terminal is resized each time.

## Screen

A panel area with two terminals side by side (drawn narrower than scale); `·` marks
the padding (the terminal's background), the rest of each block is the `panel` shade:

```text
·····································································
·┃ 1 ❯  zsh                     ·  2 ❯  zsh                         ·
· deck on main                  · deck on main                      ·
· ❯                             · ❯ just test-crate deck-tui        ·
·                               ·                                   ·
·····································································
```

Three terminals, the main split on the left:

```text
·····································································
·┃ 1 ❯  zsh                     ·  2 ❯  zsh                         ·
·                               ·                                   ·
·                               ·····································
·                               ·  3 ✎  nvim · layout.rs            ·
·                               ·                                   ·
·····································································
```

One terminal: padding only on the left and right, the full height:

```text
· deck on main                                                      ·
· ❯                                                                 ·
·                                                                   ·
```

The bordered look, three terminals: no fills, the gap column `│`, the gap row blank, the outer
padding blank:

```text

 ─ 1 ❯  zsh ────────────────────│─ 2 ❯  zsh ─────────────────────────
                                │
                                │
                                │─ 3 ✎  nvim · layout.rs ────────────
                                │

```

## Acceptance criteria

- [x] With the defaults (`gaps` and `padding` on), in a panel area 100×30: one terminal's screen
      is 94×28 at (4, 1); two side by side are 43×27 at (4, 2) and 45×27 at (53, 2). With
      `padding = false`: 98×30, and 47×29 and 49×29.
- [x] Each block (title row, padding and screen) is on the `panel` shade; the terminal's
      background shows only in the two columns beside the sidebar and in the gaps between
      terminals; `gaps = false` removes them.
- [x] The sidebar's chips sit one column from either edge.
- [x] Dragging a gap column or a gap row resizes; a press on a title row focuses; a press on
      padding does nothing.
- [x] A program asking OSC 11 in the filled look gets the `panel` shade (`#252536` on
      `#1e1e2e`); in the bordered look the terminal's background.
- [x] The daemon and the client compute the same blocks and inner rects; a program's output
      fills its inner rect exactly.
- [x] The bordered look draws the same rects with lines between terminals and no fills.
- [x] `docs/features/layout.md`, `docs/features/config.md` (where the shade shows),
      `docs/architecture.md` (Layout, Protocol, Client) describe the above.
- [x] `just check` passes.

## Tests

- `deck-core`, `layout`: `inset`, blocks and inner rects for `n` = 1 to 6 in 80×24 and 200×60
  areas, and `n` = 1, 2, 3 in 1×1, 2×2 and 3×3 areas; the track minimums, `fits` and
  `has_room_for` at them; `hit_boundary` on a gap column, a main split's gap column, a gap row,
  a crossing (the column wins), a title row (none), padding and the gap column's meeting with
  the outer padding (none); a drag that stops at the minimums; `ratio_at` landing on the
  pointer's cell; the protocol round trip of `ClientMsg::Colors`.
- `deck-daemon`: PTY sizes for one, two and three terminals, after closing one, with two clients
  of different sizes; the OSC 11 answer from the colours a client sent, after `Colors` changes
  them, and with two clients of different looks (the answer follows the most recently active).
- `deck-tui`: the shade under default cells, a cell with its own background, a reversed default
  cell, a placed image, a screen shorter than its inner rect and a line with no trailing runs;
  the padding cells; the dragged states; padding presses; both looks; late colours send
  `Colors`; a reload to `look = "bordered"` sends the outer colours.
- End-to-end: `stty size` in one and in three terminals; the shade and the padding read back on
  the Catppuccin pair; a program's OSC 11 query answered with the shade; a gap-row drag; a
  viewport change during a drag. Part 05's grid tests (`crates/deck/tests/grid.rs`, `look.rs`,
  `resize.rs`) move to the new sizes.

## Notes

- Part 05's acceptance criterion on PTY sizes no longer holds after this part; part 05 stays
  `done` as a record of its own change.
- DECK-59 (agent sidebar) carves its column from the inner rect this part defines; in the filled
  look that column sits on the block's shade.
- Version 34 is unreleased: a daemon built from this branch before part 13 is not supported by a
  part-13 client (the geometry and `ClientMsg::Colors` differ).
- When the session follows a bordered client, programs paint the terminal's background
  explicitly, and a filled client then shows those cells unshaded (requirement 8 keeps explicit
  backgrounds).
- If this runs long, requirements 14 and 15 can be a follow-up commit of the same part; say so
  in the report rather than cutting tests.

## Decisions taken while building

- **The track minimums hold for every track.** The right-most and bottom-most tracks have no gap
  but are held to the same `MIN_INNER.0 + 1` columns and `MIN_INNER.1 + 2` rows, so one rule
  covers every track; their terminals can be one column wider or one row taller than the
  minimum. The same split rounding gives the bottom-most track the odd row: in a 100×24 panel
  area, three terminals put 9 rows in terminal 2's screen and 10 in terminal 3's.
- **The compat suite runs deck in the bordered look, two columns wider.** The filled look draws a
  terminal's default cells on the `panel` shade, which the reference terminal has no reason to
  do; the suite compares the emulation, so its deck side runs with no colours told (the
  bordered look) in a window two columns wider than the case, and the snapshot is cropped to the
  terminal's own columns. Each case keeps its recorded size, and no reference was re-recorded.
- **Every grid goes through one drawing path.** A single terminal is drawn by `draw_grid` like a
  grid of several, with no title row and no gaps, so the fill, the padding and the mouse share
  one set of rects.
- **A drag survives a window resize.** The drag keeps its boundary and follows the pointer in the
  new layout (`drag_to` reads the grid at each motion); it ends only when the panel or its count
  changes. The end-to-end test repeats the motion after the resize, because crossterm can leave
  bytes unread after a `SIGWINCH` until more arrive.
- **The reversed-image colour resolution needs no change.** `cell_for` resolves a `Default`
  background to the outer terminal's, but inside a block every cell's background is already the
  explicit shade (the fill runs first), so placed images and title-row icons never reach it
  with `Default`.
- **The bordered line and the drag's highlight sit in the first gap column.** With two gap
  columns between terminals side by side, the bordered look draws its `border` line in the
  first one and leaves the second blank, and a dragged gap shows its `┃` in `accent` there too;
  a drag lands the first gap column on the pointer's column.
- **The gap beside the sidebar stays when the sidebar is hidden.** The layout gets a panel area
  and knows nothing of the sidebar, so a hidden sidebar leaves the 2 blank columns at the
  window's left edge.
- **Padding is its own setting.** `padding = true` (the default) is 2 columns on either side of
  a terminal's screen and 1 row above and below it, inside its block on the block's shade;
  `padding = false` removes it independently of `gaps`.
- **Tests about terminal content run with `padding = false`.** The end-to-end harness writes
  `padding = false` unless a test brings the default back (`config_unset("padding")`), as do
  the client's tests of terminal content (`mirror::tests::no_sidebar`, `grid_tests::app_with`)
  and the compat suite, so their screens keep simple offsets and each compat case its recorded
  size; the tests of the grid's look and sizes (`grid.rs`, `resize.rs` and the `padded` tests)
  run on the defaults.
