---
type: shippable
status: draft
---

# 02 — The sidebar's padding and the gap between spaces

## Scope

After this part, the sidebar has one blank row above its header and one below its bottom bar,
and one blank row between two spaces by default. Its colours are unchanged. This part is kept
apart from the new look because it moves every row of the sidebar, and with it most of the
sidebar's tests.

Owning crates: `deck-core` (the config default), `deck-tui` (the sidebar), `deck` (end-to-end
tests).

Start from `deck-tui/src/sidebar.rs` (`draw`, `draw_collapsed`, `HEADER_ROWS`, `BAR_ROWS`,
`BAR_MIN_HEIGHT`, `rows_with`, `collapsed_rows`, `hover_at`), `deck-core/src/config.rs` and
`config/default.toml` (`sidebar_space_gap`), and [reference/mock.py](reference/mock.py)
(`sidebar`, `sidebar_collapsed`, `PAD`, `GAP`).

## Requirements

1. **Padding.** One blank row above the header and one below the bottom bar: the header is on
   row 1, the list starts on row 3, the chips are on the row before last. `HEADER_ROWS` and
   `BAR_ROWS` become 3. The padding rows draw the sidebar's background and have no hover, click,
   drag target or menu.
2. A sidebar under 10 rows tall draws neither the bottom bar nor the padding rows (the header on
   row 0), as one under 8 rows drops the bar today; `BAR_MIN_HEIGHT` becomes 10.
3. The collapsed strip has the same padding: the expand chip on row 1, its entries from row 3,
   the `+` chip on the row before last.
4. **Gap.** `sidebar_space_gap`'s default becomes 1 (`config.rs`, `config/default.toml`); its
   range stays 0 to 3, and a gap row behaves as today.
5. Everything placed against the sidebar's rows follows: scrolling, the tooltip, the drop
   target, the row menus, and the New menu above the bottom bar (until part 08 removes it).

## Screen

A sidebar 28 columns wide and 30 rows tall, in today's colours:

```text
                                 row 0: padding
 «  main      +  New space       row 1: header
                                 row 2: blank
 deck                    ▾       row 3: the list starts
 ✎  nvim
 ✻  Fix login bug        !
    needs permission: Bash
 ❯  api + tests
  ├ ✻  Redesign the TUI  ⠹
  │    editing sidebar.rs
  └ ❯  zsh               ⠹
                                 sidebar_space_gap = 1
 client                  ▾
   no panels
                                 sidebar_space_gap = 1
 dotfiles              2 ▸
 …
                                 row 27: blank
  +  New         ↻  Resume       row 28: bottom bar
                                 row 29: padding
```

## Acceptance criteria

- [ ] The header is on row 1 and the chips on the row before last, expanded and collapsed; a
      click on a padding row does nothing.
- [ ] A sidebar under 10 rows draws no bottom bar and no padding.
- [ ] `sidebar_space_gap` defaults to 1, and 0 to 3 still work.
- [ ] A click, a right click, a drag and the tooltip still act on the row under the pointer.
- [ ] `docs/features/sidebar.md` (the drawing, the collapsed strip, the configuration) and
      `docs/features/config.md` describe the above.
- [ ] `just check` passes.

## Tests

- `deck-core`: the default of `sidebar_space_gap`.
- `deck-tui`: every sidebar test's rows move down one, and rows after the first space one more
  where the test uses the default gap (`sidebar_tests`, `sidebar_bar_tests`,
  `sidebar_collapsed_tests`, `sidebar_terminal_tests`, `sidebar_activity_tests`,
  `sidebar_drag_tests`, `sidebar_reorder_tests`, `sidebar_tip_tests`, `menu_tests`,
  `context_tests`); new tests for the padding rows (no hover, no click), for a sidebar 9 and 10
  rows tall, and for scrolling with the padding.
- End-to-end (`sidebar.rs`, `sidebar_mouse.rs`, `sidebar_collapsed.rs`, and the scenarios of
  `agents.rs`, `restore.rs`, `context_menu.rs` and `config_reload.rs` that read or click sidebar
  rows): the same shift; a click and a drag still hit the right row.

## Notes

- The shift is mechanical. Change the row constants first, then fix the tests file by file;
  where a test builds its rows from constants, prefer that to literal row numbers.
