---
type: shippable
status: draft
---

# 02 — The surface anatomy, the backdrop and the dialogs

## Scope

The user can try: renaming a panel, closing one, the help (`prefix ?`) and the session picker
show as filled blocks over a dimmed screen, each with its title at the top left, `esc` at the top
right, padding, an `element` input field where there is one, the selected row filled in the
accent colour, and hints in one format at the bottom. In the bordered look they are rounded boxes
in the same anatomy.

Crate: `deck-tui` (new `surface.rs`; `draw.rs`'s `draw_dialog`, `draw_editor`, `draw_help`,
`help_lines`, `help_room`; `picker.rs`; the hint constants). Sub-spec 03 moves the menus and the
restore dialog onto `surface.rs`.

## Requirements

### `surface.rs`

1. One place draws the chrome of every dialog and menu: given the rect, an optional title, and
   whether `esc` shows, it fills the rect (after `Clear`) and returns the content rect. Filled
   look: the `panel` background; the title at row 1, column 2, bold in `sidebar_fg`; `esc` at
   row 1, ending two columns before the right edge, `muted`; content from row 3 (row 1 without a
   title) and column 2 to two columns before the right edge; one blank row at the bottom.
   Bordered look: `Block::bordered()` in `border_style` and `border`, the title in the top border
   (`<title>`, bold, `accent`) and `esc` at the right of the top border (`esc`, `muted`),
   content inside the border with one column of padding each side.
2. An input field: one row across the content width, `element` background, the text in
   `sidebar_fg`, the cursor as today. Bordered look: no background, prefixed `> ` as the picker
   is today.
3. A list row: selected, the selection colours across the content width plus one column each
   side (into the padding); not selected, the surface background. An "inactive" selection (used
   by 03) is the `element` background.
4. A hint row: `<key> <label>` pairs, two spaces apart, keys bold in `sidebar_fg`, labels
   `muted`; cut with `…` to the content width. The same format the floating bar uses (01).
5. The backdrop (overview decision 10): `surface::dim(buf, except: Rect, colors)` mixes the
   foreground, background and underline colour of every cell outside `except` toward the outer
   background by 60 %, resolving `default` and indexed colours first; cells that hold an image
   placeholder are skipped. Only with the mixed shades (`App::mixed()`, 01), never in the
   bordered look or with a `panel` the user set and no OSC 11 answer. It runs after the screen under the dialog is
   drawn and before the dialog; links under it drop (decision 10).

### The dialogs

6. **Prompt** (rename panel, rename space, new space's `Directory` and `Space name`): title is
   the label (`Rename panel`), `esc` at the right, the input field, a blank row, the hints
   `enter save  esc cancel`. A flash replaces the hint row, in `flash_color`, as today. Width:
   the content plus 4 columns of padding, at least 40, at most the window minus 4. 7 rows in the
   filled look (padding, title, blank, field, blank, hints, padding); the bordered look keeps 5
   (border, field, blank, hints, border, the title in the border).
7. **Confirm**: no title; the question at row 1 in `warning`, bold, with `esc` at the right; a
   blank row; the hints `y yes  n no`. 5 rows filled (padding, question, blank, hints, padding),
   5 bordered.
8. **Help**: title `Help`, `esc`; the group headings `accent`, bold; each binding's keys bold in
   `sidebar_fg` and its text `muted`; when it scrolls, the last content row is the hint row
   `↑ 3 more  ↓ 5 more` (only the parts that apply). Group headings still go when the window is
   too short for them and every binding (`help_room` counts the new chrome).
9. **Session picker**: title `Sessions`, `esc`; the filter as the input field; a blank row; the
   list with the selected row filled; a blank row; the hints
   `enter switch  ctrl+o new  ctrl+r rename  ctrl+x kill  esc close`. Its size rules stay (60 %
   of the width, at least 40; at most 70 % of the height), with the new chrome counted; the
   compact form (too short for the blank rows and hints) stays.
10. The prompt, confirm, help and picker each dim the screen behind them (requirement 5). The
    floating bar keeps today's rule: hidden under the prompt and confirm; over the help and the
    picker, a flash still draws it on top, undimmed.
11. Every hint that used `⏎` or `^x` uses the words of decision 11; `keys.md` and `sessions.md`
    show the new text, and `links.md`'s overlays rule adds the backdrop.
12. **Short windows.** A filled dialog that does not fit the window's height with its padding
    rows drops them (and, for the prompt, the blank rows) before it is cut; when even that does
    not fit, it is drawn bordered at today's size; the help and picker shorten their lists as
    today. Keys and the flash behave the same in every size.

## Screen

Filled look, 120×30 window, renaming a panel. `·` marks dimmed cells, `░` `panel`, `▒` `element`.

```text
··········································································
······························░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░···
······························░░ Rename panel                          esc ░░···
······························░░                                          ░░···
······························░░ ▒Fix login bug█▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒ ░░···
······························░░                                          ░░···
······························░░ enter save  esc cancel                    ░░···
······························░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░···
··········································································
   title bold; esc, labels muted; keys bold; the field is element
```

Confirm, filled:

```text
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
░░ Close panel "build" and its terminal?  esc ░░   question warning, bold
░░                                            ░░
░░ y yes  n no                                ░░
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
```

Session picker, filled (`█` the accent selection, one column into the padding on each side):

```text
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
░░ Sessions                                              esc ░░
░░                                                           ░░
░░ ▒wo█▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒ ░░
░░                                                           ░░
░█ work       2 spaces  5 terminals                        █░
░░ workshop   1 space   1 terminal                           ░░
░░                                                           ░░
░░ enter switch  ctrl+o new  ctrl+r rename  ctrl+x kill  esc close
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
```

Help, filled, scrolled:

```text
░░ Help                                    esc ░░
░░                                             ░░
░░ Panels                                      ░░   heading accent, bold
░░   c        new panel                        ░░   keys bold, text muted
░░   n / p    next, previous panel             ░░
░░ ↑ 3 more  ↓ 12 more                         ░░   muted
```

Bordered look, the prompt:

```text
╭ Rename panel ──────────────────────── esc ╮
│ > Fix login bug█                          │
│                                           │
│ enter save  esc cancel                    │
╰───────────────────────────────────────────╯
```

## Acceptance criteria

- [ ] `surface.rs` draws the chrome, input field, list row, hint row and backdrop; the prompt,
      confirm, help and picker draw no frame of their own.
- [ ] Each dialog matches its mockup in both looks, with the sizes of requirements 6 to 9.
- [ ] The backdrop dims every cell outside the dialog by 60 % toward the outer background,
      leaves image placeholder cells alone, and is absent in the bordered look.
- [ ] Hints use words for keys everywhere this sub-spec touches; the docs show the new text.
- [ ] In a window too short for the filled chrome, each dialog follows requirement 12.
- [ ] Keys, clicks and flashes in the dialogs behave as before (existing tests pass, updated
      only for the drawing).
- [ ] `cargo clippy -p deck-tui --all-targets -- -D warnings`, `just test-crate deck-tui`,
      `just test-crate deck` and `just check` pass.

## Tests

- `deck-tui`: `surface` chrome in both looks (title, `esc`, content rect, padding), the field,
  the selected and inactive rows, the hint row and its cut, the backdrop on `default`, indexed
  and RGB cells and on a placeholder cell; each dialog's buffer in both looks; `help_room` with
  the new chrome; a linked cell under the backdrop loses its link; each dialog in windows of 5,
  6 and 7 rows; no backdrop with a set `panel` and no background answer.
- End-to-end: with OSC 10/11 answered and truecolor, `prefix ,` shows the filled prompt over a
  dimmed screen; without the answers, the bordered prompt. List the screen captures.

## Notes

- The prompt grows from 5 to 7 rows in the filled look (requirement 12 covers short windows).
- The end-to-end tests of the filled look use the harness switch that answers OSC 11 (01).
