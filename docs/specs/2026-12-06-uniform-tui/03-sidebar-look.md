---
type: shippable
status: done
---

# 03 — The sidebar in the new look

## Scope

After this part, `just run` in a truecolor terminal shows the sidebar on a shaded surface with
no edge line, the active row as a lighter row with the accent bar, and muted secondary text. In
a terminal that cannot show shades the sidebar looks as it does after part 02. This is the first
stop point: the user looks at it in their own terminal.

Owning crates: `deck-tui`, `deck` (end-to-end tests).

Start from `deck-tui/src/sidebar.rs` (`draw`, `draw_collapsed`, `base_style`, `panel_style`,
`dimmed_style`, `icon_style`, `draw_tip`, the separator), `draw::selection`, `agent.rs` (the
status marks' colours), part 01's `surface.rs`, and [reference/mock.py](reference/mock.py)
(`sidebar`, `sidebar_collapsed`).

## Requirements

1. The rows keep their columns and their icons: the header (collapse chip, session name,
   `New space` chip), space rows, panel rows with their activity line, terminal rows with their
   tree glyphs, `no panels`, the bottom bar's `New` and `Resume` chips. No text or icon moves.
2. `sidebar.rs` takes every colour from `surface.rs`.
3. **Filled look.** The sidebar's columns and its separator column have the `panel` background.
   The separator column is blank; it shows `│` in `muted` while the pointer is on it and `┃` in
   `accent` while it is dragged, on the background its row has there.
4. **The active row** (the active panel's row, or in sidebar focus the selected row) is drawn
   with `selected_row` across the sidebar's width and its separator column, so the shade
   reaches the surface's edge as in the reference, on both lines of a row that has an activity
   line. Its name is bold; its icon, status mark and activity line keep their own colours. The
   focused terminal's row keeps its accent, bold name.
5. **Hover** is `hover_row`, to the surface's edge like the selected row; chips under the
   pointer get it too. The tooltip of a cut row is
   drawn on `element`.
6. **Colours of the rest**: names in the text colour; the collapse chip, the `New space`, `New`
   and `Resume` chips, carets, counts, tree glyphs, `no panels` and activity lines in `muted`
   (the activity line of an agent that waits stays `warning`); the session name in `accent`,
   bold. A dragged row stays dimmed to `muted`, and the drop target keeps its marker.
7. **The collapsed strip** gets the same: `panel`, `selected_row` on the focused terminal's
   entry, the rule between spaces in `muted`.
8. **Bordered look**: the same cells with today's colours: `sidebar_bg`, the `│` separator
   always drawn in `border`, the band of `draw::selection`, `hover`.

## Screen

A sidebar 28 columns wide, the active panel `api + tests` with two terminals. `┃` is the accent
bar; the row it starts has the `selected` background across the sidebar. The icons are shown in
their Unicode form.

```text

 «  main      +  New space       accent, bold; the chips muted

 deck                    ▾
 ✎  nvim
 ✻  Fix login bug        !
    needs permission: Bash       warning
┃❯  api + tests                  selected, bold
  ├ ✻  Redesign the TUI  ⠹       accent, bold: the focused terminal
  │    editing sidebar.rs        muted
  └ ❯  zsh               ⠹
 ◇  Write tests          ●
    All 12 tests pass, lin…      muted
 ✦  Import transcripts   ○
    quiet

 client                  ▾
   no panels

 dotfiles              2 ▸
 …
  +  New         ↻  Resume

```

Collapsed (8 columns), the third terminal focused:

```text

   »

 ✎  1
 !  2
┃⠹  3       selected
 ⠹  4
 ●  5
 ○  6
 ──────     muted
 ❯  7
 …
   +

```

Bordered look: the same cells; the active row is the reversed band, and `│` in `border` fills
the separator column. The exact cells and colours: `sidebar` and `sidebar_collapsed` in
[reference/mock.py](reference/mock.py), and the main and collapsed screens of
`reference/compare.html`.

## Acceptance criteria

- [x] In a truecolor terminal that answers OSC 10 and OSC 11, the sidebar and its separator
      column have the `panel` background.
- [x] The active row has the `selected` background across the sidebar with `┃` in `accent` in
      column 0, on both of its lines when it has an activity line; in sidebar focus the selected
      row has it and the active panel's row does not.
- [x] The separator column shows `│` only under the pointer and `┃` in `accent` while dragged.
- [x] Secondary text is the computed grey (`#a9a9a9` on `#1e1e2e`) unless `muted` is set.
- [x] Without truecolor, with a terminal that does not answer its colours, or with
      `look = "bordered"`, the sidebar has the same cells with its separator line and the
      reversed band. A late colour answer switches the look once and resizes nothing.
- [x] On a light terminal (`#ffffff` background, `#000000` text) the shades are darker than the
      background and the text stays readable.
- [x] `sidebar.rs` mixes no colour itself.
- [x] `docs/features/sidebar.md` and `docs/features/config.md` (sidebar colours) describe the
      above.
- [x] `just check` passes.

## Tests

- `deck-tui`, sidebar: the bar cell and the backgrounds of an active row with and without an
  activity line, in sidebar focus, and collapsed; the separator's three states; hover on a row
  and on a chip; a dragged row; the tooltip; both looks, with the same texts in the same cells.
- End-to-end (the harness answers OSC 10 and OSC 11 by default, and has `colors(fg, bg)` and
  `silent_colors()`): the filled sidebar's backgrounds and bar cell; `silent_colors()` shows the
  bordered sidebar; a light terminal through `colors(fg, bg)`.

## Notes

- Part 02 placed the rows through helpers (`pad_rows`, `header_rows(height)`, `bar_rows`,
  `bar_row(height)` in `sidebar.rs`), because a sidebar under 10 rows has no padding; use them,
  not the `HEADER_ROWS` and `BAR_ROWS` constants.
- Part 01's test `nothing_on_screen_follows_the_look_yet` (`surface_tests.rs`) is deleted here:
  it holds only while no surface follows the look. The `expect(dead_code)` attributes in
  `surface.rs` go as their code comes into use.

- The existing end-to-end tests run with truecolor and a terminal that answers its colours, so
  they move to the filled look with this part; a test that asserts today's band or separator
  either asserts the new cells or opts into `silent_colors()`.
- The user's terminal has a translucent background. A shaded surface is opaque; the terminals
  keep the default background and stay translucent.
