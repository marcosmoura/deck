---
type: shippable
status: done
---

# 08 — The new-panel dialog and the right-click menus

## Scope

After this part, asking for a new panel always opens one centred dialog, `New panel in <space>`,
that asks what to run (a terminal or an agent), whether it was asked with `prefix N`, with `n`
in sidebar focus, with the sidebar's `New` chip or with a space's `New panel` menu item. The
anchored New menu is gone. The right-click menus keep their place at the pointer and get the new
look.

Owning crates: `deck-tui`, `deck` (end-to-end tests).

Start from `deck-tui/src/menu.rs` (`NewMenu`, `menu_key`, `menu_mouse`, `menu_rect`,
`menu_item_at`, `item_style`, `draw`), `deck-tui/src/context.rs` (`ContextMenu`,
`ContextTarget`, `context_key`, `context_mouse`, `context_rect`, `context_item_at`, `draw`),
`docs/features/sidebar.md` (the New button and menu, row menus), parts 04 and 07's kits, and
[reference/mock.py](reference/mock.py) (`scr_newdialog`, `scr_scroll`).

## Requirements

### The new-panel dialog

1. One dialog for every way in: `prefix N` (`new_menu`, for the active space), `n` in sidebar
   focus and the `New` chip (for the selected space, as today), the collapsed sidebar's `+`
   chip, and the `New panel` item of a space's menu. With no space each shows the toast
   `no space`: today only the `New` chip says so, and `prefix N` and `n` do nothing.
2. A `medium` dialog on the list kit, with a title in place of the search field:
   `New panel in <space>`, the space's name cut with `…`. Four rows, each its icon (an agent's
   in its brand colour), its name, and its digit right-aligned in `muted`: `Terminal` 1,
   `Claude` 2, `OpenCode` 3, `Antigravity` 4. The first row is selected when it opens.
3. Keys: `Up`/`k`, `Down`/`j`, `Ctrl+p`/`Ctrl+n` move; `Enter` chooses the selected row and `1`
   to `4` that row; `Esc` and `q` close. Hover selects, a click chooses, a click outside closes.
   The prefix key is ordinary while it is open.
4. Choosing does what the New menu does today: `Terminal` adds a panel with a shell in the
   space's directory, the others a panel running the agent's `command`; the new panel becomes
   active and focused; a refusal is an error toast.
5. `NewMenu`'s anchoring (`menu_rect`, the position above the bottom bar and at a right click)
   is removed.

### The right-click menus

6. The menus of a panel row, a space row and a terminal entry keep their items, digits, keys,
   mouse behaviour and position (the top-left corner on the pressed cell, moved to stay in the
   window).
7. Their look: a block with no border and no title, one blank row above and below the items,
   three columns of padding at each side, at least 20 columns wide; each item's name in the text
   colour and its digit right-aligned in `muted`; the selected item drawn with
   `surface::selected_row` across the block. Filled look: the `element` background. No backdrop.
8. The row a menu was opened on keeps its hover background while the menu is open, as today.
9. Bordered look: the same rect and columns on `overlay_bg`, with a `border` line inside the rect
   on its outer ring (the blank rows above and below the items, and the first and last columns);
   the selected item is the reversed band inside the side borders.

## Screen

The new-panel dialog, the second row selected:

```text

      New panel in deck                    esc

      ❯  Terminal                            1
  ┃   ✻  Claude                              2
      ◇  OpenCode                            3
      ✦  Antigravity                         4

```

A right-click menu on a panel row, opened at the pointer over the sidebar's edge:

```text
 ✻  Fix login bug        !
    needs perm
┃❯  api + test┃  Rename       1
  ├ ✻  Redesig   Close        2
  │    editing
```

The exact cells: `scr_newdialog` and `scr_scroll` in [reference/mock.py](reference/mock.py); the
new-panel and scroll screens of `reference/compare.html`.

## Acceptance criteria

- [x] `prefix N`, `n` in sidebar focus, the `New` chip, the collapsed `+` chip and a space's
      `New panel` item all open the same centred dialog over the darkened screen; no anchored
      New menu exists.
- [x] The dialog's four rows have their icons and digits; `Enter`, a digit and a click start the
      choice in the right space; `Esc`, `q` and a click outside close it.
- [x] The right-click menus open at the pointer with no border, the `element` background and the
      selected item's bar, and behave as before.
- [x] The bordered look draws the dialog and the menus with a border in the same rects; a click
      hits the same item in both looks.
- [x] `docs/features/sidebar.md` (the New button, the new-panel dialog, row menus) and
      `docs/features/keys.md` (`new_menu`) describe the above.
- [x] `just check` passes.

## Tests

- `deck-tui` (`menu_tests`): the dialog's rows and title (a long space name, a wide-character
  one); each way in targets the right space; keys, digits, hover, click, close; no space.
- `deck-tui` (`context_tests`): each menu's cells and colours; its position at the window's
  edges; the selected item; the row's hover under it; both looks.
- End-to-end: `prefix N` then `2` starts a fake agent in a new panel; a click on the `New` chip
  opens the centred dialog; a right click on a panel row then `1` opens the rename dialog.

## Notes

- `menu_tests` has 27 tests, many about the anchored position; those go with it.
- Decisions taken while building it:
  - The dialog is the kit's `medium` (60 columns) with its top a quarter of the way down, as
    OpenCode's dialogs; `scr_newdialog`'s 48 columns and top at a third are not followed.
  - It is a list dialog like the session picker: the darkened backdrop, the topmost-dialog
    rules, toasts over it, nothing drawn in a window too small for its 8 rows while its keys
    still work. Its moves go around the ends, as every list of the kit; `Enter` and the digits
    act at once (no 300 ms delay: that rule is for confirmations).
  - The collapsed `+` chip and `n` target the selected space as the `New` chip does;
    `prefix N` the active space.
  - A right-click menu's item takes its whole row for the mouse in both looks (the bordered
    look's border columns too), so a click hits the same item in both. Two columns at least
    separate the longest name from the digit; `Up` and `Down` keep stopping at the ends.
