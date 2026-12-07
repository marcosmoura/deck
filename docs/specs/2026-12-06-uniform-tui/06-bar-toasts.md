---
type: shippable
status: done
---

# 06 — The floating bar's look; messages as toasts

## Scope

After this part, the floating bar is a shaded block that shows only modes (`PREFIX`, `SCROLL`,
`SELECT`, `RESIZE`, `MOVE`, `SIDEBAR`, the search prompt), with the mode's name in accent text,
and every message (`no binding for x`, `copied 3 lines`, a refusal, a daemon notice such as a
config error) is a toast at the top right of the window.

Owning crates: `deck-tui`, `deck` (end-to-end tests).

Start from `deck-tui/src/bar.rs` (`bar_mode`, `App::bar`, `Bar`, `prompt_bar`, `bar_covers`,
`draw`), the flash and notice state in `app.rs` (`flash`, `flash_error`, `flash_level`,
`notices`, `set_flash`, `push_notice`, `notice_span`, `FLASH_FOR`, `ERROR_FLASH_FOR`, `tick`),
`draw::flash_color`, the overlay order in `draw.rs`, part 01's `surface.rs`, and
[reference/mock.py](reference/mock.py) (`floating`, `toast`).

## Requirements

### The floating bar

1. The bar keeps its place (one row over the last row of the panel area, centred), the states
   that show it, their order and their hints (`docs/features/keys.md`).
2. Its look: two blank columns, the mode's name bold in `accent` with no fill, two columns, then
   the hints, each in `surface::hint`'s format with two columns between hints, then two blank
   columns. Filled look: the `element` background. Hints that do not fit are cut with `…`.
3. Scroll mode's position (`120/3400`) is `muted`, after the name. The selection's size is too.
4. The search prompt shows the query in the text colour with its cursor, after `/` or `?` in
   `muted`, in a bar at least 30 columns wide.
5. The bar never shows a message. A message alone no longer opens it.
6. Bordered look: the same cells on `status_bg`, with the mode's name in `warning`, reversed,
   and the hints in today's colours.

### Toasts

7. Every client flash and every daemon notice becomes a toast. A toast is text only. Levels: a
   plain flash and an `Info` notice are `info` (`accent`); a `Warning` notice is `warning`; an
   error flash and an `Error` notice are `error`.
8. Timings are today's: a flash 2 s, an error flash 4 s, notices 2, 4 and 6 s by level. A new
   flash replaces the flash that is showing (as today); notices each keep their own toast.
9. A toast is a block whose top is on row 1 and whose right edge is two columns from the
   window's right edge, at most `min(60, window width − 6)` columns wide: `┃` in the level's
   colour in its first and last columns, a blank row, the text in the text colour two columns in
   from each bar, wrapped at spaces to the width (at most 4 rows, the last cut with `…`), a
   blank row. Filled look: the `element` background.
10. Up to three toasts show, stacked downward in the order they came with no row between them;
    more wait their turn, and a toast's time starts when it is first drawn (one that waits, or
    has no room in a short window, loses none of it). A client flash never waits: with three
    showing it takes the third place and the notice there goes back to waiting. A notice with
    the level and text of one already in the list restarts that one instead of adding another,
    and the list keeps at most 20, dropping the oldest that waits.
11. A click on a toast dismisses it and goes no further; motion and the wheel over a toast
    reach nothing under it either, as over the floating bar. Toasts take no keys.
12. Toasts are drawn over everything, a dialog's backdrop included, and are not darkened. They
    are not drawn in a window too small for deck.
13. A refusal that belongs to an open one-line input shows in that dialog (part 04), not as a
    toast.
14. Bordered look: the same block and cells on `overlay_bg`, with the two bars.

## Screen

Prefix mode, and a toast (the right end of the window):

```text
                              ┃                  ┃
                              ┃  copied 3 lines  ┃
                              ┃                  ┃

  PREFIX  esc cancel  ? commands
```

Scroll mode, and a wrapped error toast:

```text
       ┃                                                    ┃
       ┃  config.toml:12:3: unknown colour "blu" (kept the  ┃
       ┃  previous config)                                  ┃
       ┃                                                    ┃

  SCROLL  120/3400  q exit  v select  / search  y copy
```

The exact cells: `floating` and `toast` in [reference/mock.py](reference/mock.py); the main and
scroll screens of `reference/compare.html`.

## Acceptance criteria

- [x] The bar shows the mode's name in bold `accent` text on the `element` background, and each
      hint with its key in the text colour and its label `muted`.
- [x] No message shows in the bar; `no binding for <key>` after the prefix is a toast.
- [x] A toast is at the top right with a bar in its level's colour on each side, wraps at 60
      columns, and goes after its level's time; three stack and a fourth waits.
- [x] A click on a toast dismisses it and reaches nothing under it.
- [x] A toast shows undarkened over a dialog's backdrop.
- [x] The bordered look draws the bar and the toasts in the same cells, on `status_bg` and
      `overlay_bg`.
- [x] `docs/features/keys.md` (the floating bar) and `docs/features/config.md` (where messages
      show, their timings) describe the above.
- [x] `just check` passes.

## Tests

- `deck-tui` (`bar_tests`): each mode's cells and colours; the cut with `…`; the search prompt;
  no bar for a message alone.
- `deck-tui`, toasts: the rect and cells for a short, a wrapped and an over-long text, and for
  a wide-character text; each level's colour; the stack of three and the queue; expiry by level;
  a flash replacing a flash; the hit test; a window 20 columns wide.
- End-to-end: an unbound key after the prefix shows a toast and no bar text; a config error
  shows an error toast that wraps; a toast over an open confirmation is not darkened.

## Notes

- `prefix ?` is labelled `help` in the bar until part 09 names it `commands`.
