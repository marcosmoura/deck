---
type: shippable
status: draft
---

# 04 — The dialog kit, confirmations and one-line inputs

## Scope

After this part, closing a terminal, a panel or a space, killing a session, and every one-line
input (rename a panel, a space or a session, name a new session, and the two new-space prompts
until part 10 replaces them) show as OpenCode's dialog: a filled block, the title top left, a
muted `esc` top right, the screen behind darkened, and filled buttons.

It lays down the dialog frame, the action band, the buttons and the backdrop that parts 07 to 11
build their dialogs from.

Owning crates: `deck-tui`, `deck` (end-to-end tests).

Start from `deck-tui/src/modal.rs` (`Modal`, `Prompt`, `PromptKind`, `Confirm`, `modal_key`,
`submit`, `Editor`), `draw::draw_dialog` and `draw_editor` (`DIALOG_ROWS`, `DIALOG_MIN_COLS`),
the overlay order in `draw.rs` and the mouse precedence in `app.rs`, `graphics.rs` (`Images`,
`cell_for`, `draw_frame`, `send_wanted`), `sidebar::icon_slot` (which asks for an icon's
`(icon, colour)` pair when it draws), part 01's `surface.rs`, and
[reference/mock.py](reference/mock.py) (`dialog`, `band`, `scr_confirm`, `scr_rename`).

## Requirements

### The kit (new `deck-tui/src/dialog.rs`)

1. **Frame.** A dialog is a block horizontally centred in the window, its top at a quarter of
   the window's height (rounded down, at least row 1; moved up when it would not fit). Widths:
   `medium` 60 columns, `large` 88; never wider than the window minus 2. Inside: one blank row,
   the header row, one blank row, the body, then either one blank row or the action band. The
   text starts 4 columns in from each side.
2. **Header.** The title in the text colour, bold, at the left (or a search field, part 07);
   `esc` in `muted` at the right. A click on `esc` closes the dialog like the `Esc` key.
3. **Action band.** Three rows at the bottom: blank, the actions, blank. The first action is at
   the left, the others right-aligned with three columns between them, each in
   `surface::action`'s format. An action is clickable and gets the hover background under the
   pointer. Actions that do not fit are dropped from the left of the right-hand group.
4. **Buttons.** A row of right-aligned buttons, each its label with one column of padding on
   each side and one column between buttons. The active one has the `accent` background and
   `on_accent` text; the others are `muted` text with no fill. `Left`, `Right`, `Tab` and
   `Shift+Tab` move the active button, `Enter` presses it, hovering one makes it active and a
   click presses it.
5. **Backdrop.** While a dialog is open in the filled look, every cell outside the topmost
   dialog is darkened: its foreground, background and underline colours become
   `rgb(colour) × 105 / 255` (black at alpha 150). The darkening is a pass over the frame after
   everything under the dialog is drawn and before the dialog itself; it covers the sidebar, the
   terminals, the floating bar and any overlay under the dialog (an older-style one included),
   not toasts (part 06).
   - A cell that holds an image placeholder (an icon or an image a program placed: its
     foreground is the image's id, not a colour) keeps its foreground and underline; only its
     background is darkened.
   - Icons are darkened where they are drawn: while the backdrop is on, `sidebar::icon_slot`
     asks for its icon's pair in the darkened colour (a flag on the draw, set for everything
     under the dialog and cleared for the dialog), so the pair is registered and sent by
     `draw_frame` like any other.
   - Images a program placed in a terminal are not darkened.
   - A cell with the default background gets an explicit colour, so a terminal with a
     translucent background is opaque outside the dialog while one is open.
6. A press outside the dialog closes it like `Esc` and goes no further. The wheel does nothing
   outside a dialog's list. The terminal's cursor is hidden while a dialog is open, except in
   an input field.
7. **Bordered look.** The same rect, rows and columns on `overlay_bg`, with a line in `border`
   (`border_style`) drawn inside the rect on its outer ring: the top blank row and the last row
   become the top and bottom borders, the first and last columns the sides. The band's first
   row is a rule joined to the sides. A selected row and a hover stop inside the side borders.
   No darkening. The active button is reversed.
8. A window too small for the frame (under 20 columns or under the dialog's rows) draws nothing
   new: the dialog's keys still work, as today's dialogs do in a small window.

### Confirmations

9. `Modal::Confirm` draws a `medium` dialog: the title, the question in `muted` (wrapped to the
   inner width), a blank row, and the buttons `Cancel` and the action.

   | Confirmation     | Title            | Question                           | Button  |
   | ---------------- | ---------------- | ---------------------------------- | ------- |
   | Close a terminal | `Close terminal` | today's text (`Close terminal 1?`) | `Close` |
   | Close a panel    | `Close panel`    | today's text                       | `Close` |
   | Close a space    | `Close space`    | today's text                       | `Close` |
   | Kill a session   | `Kill session`   | today's text                       | `Kill`  |

10. The action button is active when the dialog opens. `Enter` presses the active button; `y`
    confirms and `n` or `Esc` cancels, as today; other keys are ignored.

### One-line inputs

11. `Modal::Prompt` draws a `medium` dialog: the title (today's label: `Rename panel`,
    `Rename space`, `Rename session`, `New session`, `Directory`, `Space name`), the field, a
    blank row, and one button, `Save` (`Create` for `New session`). The field is one row with
    the `element` background across the inner width, the text one column in, and the cursor as
    a reversed cell; the editor's keys are unchanged, and a long value scrolls inside the field.
12. `Enter` saves, as today. A click on the button saves.
13. A refusal from the daemon (empty, too long, a duplicate, not a directory) shows its reason
    in `error` on the row under the field for 4 seconds, wrapped to the inner width (the dialog
    grows by the rows it needs), and the prompt stays open with what was typed. The dialog no
    longer widens for a long reason.

## Screen

Confirmation, 56 columns in the mock (60 in the kit), over the darkened screen. `Close` is
filled with the accent colour.

```text

      Close terminal                               esc

      Close terminal 1, claude · Redesign the TUI?

                                       Cancel   Close

```

One-line input. The field's row has the `element` background; `Save` is filled.

```text

      Rename panel                                 esc

        api + tests▏

                                                 Save

```

After a refusal:

```text

      Rename space                                 esc

        deck▏
      a space named "deck" exists

                                                 Save

```

Bordered look:

```text
╭────────────────────────────────────────────────────╮
│   Close terminal                             esc   │
│                                                    │
│   Close terminal 1, claude · Redesign the TUI?     │
│                                                    │
│                                    Cancel   Close  │
╰────────────────────────────────────────────────────╯
```

The exact cells: `scr_confirm` and `scr_rename` in [reference/mock.py](reference/mock.py);
the confirm and rename screens of `reference/compare.html`, beside OpenCode's rename dialog.

## Acceptance criteria

- [ ] A confirmation and a one-line input are filled blocks with no border, the title at the
      left and `esc` at the right of the second row, at a quarter of the window's height.
- [ ] Outside the dialog every cell's colours are multiplied by 105/255, the sidebar's icon
      images included; inside nothing is darkened; closing the dialog restores the screen.
- [ ] The active button has the `accent` background with `on_accent` text; `Left`, `Right`,
      `Tab` and `Shift+Tab` switch, `Enter` presses the active one, `y`, `n` and `Esc` work as
      today, hover and click work.
- [ ] `Enter` and a click on `Save` save a one-line input; a refusal shows in `error` under the
      field for 4 seconds and keeps the text.
- [ ] A click on `esc` and a press outside close the dialog; the press does nothing else.
- [ ] The bordered look draws the same rows with a border and no darkening.
- [ ] `docs/features/sidebar.md` (prompts, closing), `docs/features/sessions.md` (kill, rename,
      new session) and `docs/architecture.md` (Client: the dialog kit, the backdrop, icons under
      it) describe the above.
- [ ] `just check` passes.

## Tests

- `deck-tui`, `dialog`: the frame's rect for window sizes (tiny, 80×24, 300×80), both widths;
  the header, band and button cells; which button a column hits; the active button's colours on
  a dark and on a light theme; the darkening of default, indexed, RGB and reversed cells; an
  icon cell under the backdrop holds the id of its darkened pair, which the pass leaves alone; a
  program's image cell keeps its foreground; the bordered frame.
- `deck-tui`, modal (`dialog_tests`): each confirmation's title, question and button; keys
  (`y`, `n`, `Esc`, `Enter` on each button, arrows, `Tab`); each prompt's title and button; the
  refusal row and its expiry; a long value scrolling in the field; wide characters in a title
  and a value.
- End-to-end: close a terminal with the buttons and with `y`; cancel with `Esc`, `n`, a click
  on `Cancel` and a press outside; rename a panel; a refused space name; a cell of the sidebar
  is darker while the dialog is open and back after; the bordered look with `silent_colors()`;
  a light terminal through `colors(fg, bg)`, where the filled button's text is the lighter of
  the two colours.

## Notes

- The help overlay, the session picker, the restore dialog and the menus keep their old drawing
  until parts 07 to 09. Opened alone they have no backdrop yet.
- The kill and rename dialogs open over the session picker, as today; the picker under them is
  darkened with the rest of the screen, before and after part 07 moves it to the kit.
- `DIALOG_ROWS` and `DIALOG_MIN_COLS` go away with `draw_dialog`.
