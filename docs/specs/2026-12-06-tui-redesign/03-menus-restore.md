---
type: shippable
status: draft
---

# 03 — The menus and the restore dialog

## Scope

The user can try: the New menu (`+ New`, `prefix N`), the right-click menus of sidebar rows and
terminals, and the restore dialog (`Resume`, `prefix R`) in the anatomy of sub-spec 02: filled
blocks, the accent selection, hints in words. Menus stay anchored where they open today and do
not dim the screen; the restore dialog does. After this sub-spec no surface draws its own frame
and `draw::border_type` is used only by `surface.rs` and the grid.

Crate: `deck-tui` (`menu.rs`, `context.rs`, `restore.rs`, and their `*_rect` / geometry
functions, which the mouse code shares with the drawing).

## Requirements

1. **New menu**: `surface.rs` chrome with the title `New in <space>` (cut as today) and `esc`;
   the four items as list rows: the icon slot, a space, the label, the digit right-aligned and
   `muted` (in the selection colours on the selected row); a blank row; the hints
   `enter choose  esc close`. Its anchoring (above the bottom bar from the sidebar's first
   column, at the pressed cell from a row menu's `New panel`, top right without a sidebar) and
   its clamping to the window stay; its size grows by the padding.
2. **Row and terminal menus** (`context.rs`): the chrome with no title and no `esc`: one blank
   row above and below the items, one column of padding each side, at least 16 columns of
   content; items as list rows with the digit as in requirement 1. Anchored at the pressed cell
   and clamped as today.
3. **Restore dialog**: the chrome with the title `Restore agent session` and `esc`; the filter
   as the input field; the column headers as today (icon, name, count; `‹ ›` in the narrow
   layout); under each header a rule of `─` in `border`, and between columns a `│` in `border`;
   the active column's selected row in the selection colours, the other columns' selected rows
   in the `element` background (the "inactive" row of 02); the hints
   `enter resume  ←→ column  ↑↓ row  type to filter  esc close`, or
   `enter resume  tab column  esc close` in the narrow layout. Its geometry rules stay (90 % by
   80 %, one column under 77 window columns), with the new chrome counted. It dims the screen
   behind it (02 requirement 5). The row under the pointer has the `element` background (today
   reversed `muted`); showing the inactive columns' selection is new (overview decision 15).
4. Hit-testing follows the drawing: `menu_rect`, `context_rect`, the item under the pointer and
   `restore_geometry` are computed with the new padding, so a click on an item's row (its
   padding columns included) chooses it and a click on the padding rows above and below closes
   nothing and chooses nothing.
5. **Short windows.** The New menu grows from 7 rows to 10; in a window too short for it, the
   padding rows go first, then the hint row, then the title, before items are cut (today's
   `HEIGHT.min(rows)` clip); the row menus drop their padding rows first. Hit-testing always
   follows what is drawn.
6. The sidebar row a menu was opened from keeps the `element` background while the menu is open
   (today's `hover`).
7. `sidebar.md` (New menu, row menus), `layout.md` (the terminal menu) and `agents.md` (the
   restore dialog) describe the new look and hints.

## Screen

Filled look. The New menu above the bottom bar (`█` the accent selection; `░` `panel`):

```text
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
░░ New in deck          esc ░░
░░                          ░░
░█ ❯  Terminal            1 █░
░░ ✻  Claude              2 ░░
░░ ◇  OpenCode            3 ░░
░░ ✦  Antigravity         4 ░░
░░                          ░░
░░ enter choose  esc close  ░░
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
░ + New                  ↻ Resume ░   ← the bottom bar, below the menu
```

A panel row's menu at the pointer:

```text
░░░░░░░░░░░░░░░░░░░░
█ Rename         1 █
░ Close          2 ░
░░░░░░░░░░░░░░░░░░░░
```

The restore dialog, wide layout (the screen behind dimmed):

```text
░░ Restore agent session                                                        esc ░░
░░                                                                                  ░░
░░ ▒> █▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒ ░░
░░                                                                                  ░░
░░ ✻  Claude Code (12)       │ ◇  OpenCode (4)          │ ✦  Antigravity (0)        ░░
░░ ───────────────────────── │ ──────────────────────── │ ───────────────────────── ░░
░█ Fix login bug   2h ago   █│▒ Refactor sidebar     ▒ │                           ░░
░░ Add tests       1d ago    │   Spec review            │                           ░░
░░                                                                                  ░░
░░ enter resume  ←→ column  ↑↓ row  type to filter  esc close                       ░░
```

Bordered look: the same anatomy in a rounded box, the titles in the top border as in 02, no
backdrop.

## Acceptance criteria

- [ ] The New menu, the row and terminal menus and the restore dialog match their mockups in
      both looks and draw no frame of their own.
- [ ] Menus do not dim the screen; the restore dialog does (filled look only).
- [ ] Clicks choose the item under the pointer with the new padding; anchoring and clamping
      are unchanged.
- [ ] The inactive columns' selection and the hovered row show in `element`; the active
      selection in the selection colours.
- [ ] In windows too short for a menu, it follows requirement 5 and clicks still choose the item
      drawn under the pointer.
- [ ] Keys, clicks and flashes behave as before (existing tests pass, updated only for the
      drawing and the new geometry).
- [ ] `cargo clippy -p deck-tui --all-targets -- -D warnings`, `just test-crate deck-tui`,
      `just test-crate deck` and `just check` pass.

## Tests

- `deck-tui`: each surface's buffer in both looks; the item under the pointer for every row of
  each menu, the padding rows included; `restore_geometry` in the wide and narrow layouts with
  the new chrome; the clamped positions at the window's edges; the New menu and a row menu in
  windows too short for them, with the item under the pointer on each drawn row; the restore
  dialog's hovered row and inactive selections.
- End-to-end: with OSC 10/11 answered and truecolor, the New menu from `+ New` and a click on
  its second item launches it; the restore dialog over a dimmed screen. List the screen captures.

## Notes
