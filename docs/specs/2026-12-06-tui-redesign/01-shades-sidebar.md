---
type: shippable
status: draft
---

# 01 — Shades, the sidebar, the bar and the grid

## Scope

The user can try: in Ghostty, kitty, WezTerm or iTerm2 (truecolor, OSC 11 answered), the sidebar
is a block a shade off the terminal's background, with no line beside it until the pointer is on
the draggable column; the row under the pointer is a second shade; the active panel's band is
filled with the accent colour; the floating bar is a shaded pill with an accent badge; the grid's
unfocused borders are subtle. In a terminal without truecolor or OSC 11, the sidebar keeps its
line and the default backgrounds of today.

Crates: `deck-core` (`theme.rs`, `config/default.toml`, `protocol.rs`'s version) and `deck-tui`
(`sidebar.rs`, `bar.rs`, `draw.rs`, `app.rs`, `lib.rs`, `colors.rs`, `graphics.rs`). Lays down
the shades and the "filled look" switch that sub-specs 02 and 03 use.

Start from `deck_core::theme` (`ROLES`, `DEFAULTS`, `Theme`, the removed icon keys' warnings),
`graphics::Images::resolve` and `learn_colors`, `draw::selection`, `sidebar::draw` (the separator
at its top), `bar.rs`'s `Bar` building, `draw::draw_grid`.

## Requirements

### Theme (deck-core)

1. New `pub enum Shade { Auto, Color(Color) }` in `deck_core::theme`, serialisable like `Color`.
   `Theme` gains `panel: Shade` and `element: Shade`; `border` becomes a `Shade`. All three
   default to `Auto`.
2. `panel`, `element` and `border` accept `"auto"` and every colour form other roles accept
   (`"default"`, a name, `0`..`255`, `"#rrggbb"`, a role name). A role name resolves to that
   role's colour as today; a role may not name `panel`, `element` or `border` while it is `auto`
   (error: `theme.<key>: "<role>" is "auto" and has no colour on the daemon`). `"auto"` on any
   other key is an error naming the key.
3. `sidebar_bg`, `status_bg`, `overlay_bg` and `hover` are removed from `Theme`, `ROLES` and
   `default.toml`. A config that still has one loads, with one warning each:
   `theme.<key> was replaced by theme.<panel|element>` (`hover` → `element`, the others →
   `panel`), and nothing else changes. A role reference to one of the four names
   (`selection_bg = "hover"`) reads as a reference to its replacement, with the same warning, and
   requirement 2's error when the replacement is `auto`. `crates/deck/tests/theme.rs`'s `THEMED`
   config moves from `sidebar_bg` to `panel`.
4. `selection_bg` defaults to `accent`.
5. `default.toml` documents `panel`, `element` and `border` with `"auto"` and a comment saying
   what auto means (a shade of the outer terminal's background); the reference test still passes.
6. `PROTOCOL_VERSION` goes up by one (33 today; the next free number at merge).

### The client's colours (deck-tui)

7. New client-side resolver (in `deck-tui`, new module `shade.rs`, or `colors.rs` if it stays
   small): it holds the outer foreground, background and 16-colour palette from the start-up
   probe in every tier (not only `Image`), takes the late answers as `Images::learn_colors` does,
   and turns any theme `Color` into RGB (`default` → outer fg or bg by role, indexed 0..15 → the
   palette, 16..255 → the xterm cube and grey ramp). `Images::resolve` uses it instead of its own
   copy. `colors::Probe` gains the background alone (`bg: Option<Rgb>`, like `fg`), since
   `colors` is set only when both were answered.
8. `App::mixed()` is true when the outer background is known and the client has truecolor. Then
   `Auto` resolves to the outer background mixed toward the outer foreground: `panel` 6 %, `element` 12 %, `border` 25 % (per channel,
   `bg + (fg - bg) * p`, rounded). A missing foreground counts as `#ffffff` when the background's
   luma (Rec. 601) is under 128, else `#000000`. When `mixed()` is false, `Auto` resolves to
   `default` (`panel`) and `bright-black` (`element` and `border`, today's `hover` and `border`
   defaults). `App::filled()` (the filled look) is true when the resolved `panel` is not
   `default`: the mixed shade, or a colour the user set. Without truecolor a set colour goes
   through the usual downsampling.
9. A late OSC 11 answer that makes `mixed()` true redraws once; nothing switches back.

### The sidebar

10. Filled look: every cell of the sidebar (header, list, spacer, bottom bar; the collapsed strip
    too) has the `panel` background; text keeps its roles. The row or chip under the pointer has
    the `element` background (today `hover`). The band is in the selection colours (accent fill by
    default).
11. Filled look: the separator column is blank in the terminal's background (no `panel`, no
    line). A new `Hover::Separator` is set while the pointer is on the separator column and the
    sidebar is not collapsed; then the column is `│` in `border`. While dragged it is `┃` in
    `accent`, as today. Entering and leaving the column marks the screen dirty, like other hover
    changes. Collapsed, the column stays blank (a press there does nothing). `Hover::Separator`
    is not a chip: a press on the column never sets `chip_down`, and the separator drag's press
    path in `App::on_mouse` still takes it first.
12. Bordered look: the sidebar is drawn as today: `default` backgrounds, the resolved `element`
    (`bright-black`) for hover, and the separator line always drawn (decision 13).
13. The sidebar's overflow box (the tip shown after 750 ms) has the `element` background.

### The floating bar

14. The bar's cells have the `panel` background and `status_fg` text. The mode badge is
    `selection_fg` on `accent`, bold, with one space on each side inside the fill. Keys in hints
    are bold in `status_fg`, labels `muted`; flashes keep `flash_color`. The search prompt bar
    gets the same background. Its position and width rules do not change. The bar's hints
    (`SCROLL_HINTS`, `SELECT_HINTS` and the others in `bar.rs`) write `esc` for `Esc`, and words
    for keys per overview decision 11.
15. Bordered look: the same, with `panel` resolved to `default` (as today's `status_bg`).

### The grid

16. Unfocused borders and the sidebar's hover line use the resolved `border`; the focused border
    stays `border_focused` (accent). Exited terminals stay muted. Titles are unchanged.

### The end-to-end harness

17. `crates/deck/tests/support/mod.rs` stops answering OSC 11 by default (OSC 10 and the palette
    answers stay; overview decision 14) and gains a switch that answers it (`#000000` as today,
    or a given colour), so existing tests keep the bordered look and the filled-look tests opt
    in. Existing end-to-end tests change only where this sub-spec changes the bordered look (the
    accent band, the badge, `esc` in the bar's hints) or where they needed the background answer.

## Screen

Filled look, dark outer background `#1e1e2e`, foreground `#cdd6f4` (`panel` ≈ `#262637`,
`element` ≈ `#2e2f41`, `border` ≈ `#474a5f`). `░` marks `panel` cells, `▒` `element`, `█` the
accent band; the column after the sidebar is the separator.

```text
░ main             « ░ + New space ░     ← header: session name bold, chips muted
░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░
░ ▾ deck                          ░      ← the active space's name bold
█ ✻  Fix login bug           ⠹ █       ← active panel: band in selection_fg on accent, bold
█    running cargo test         █
▒ ❯  zsh                         ▒      ← the row under the pointer: element
░ ▸ dotfiles                  !1  ░
░                                 ░
░ + New                  ↻ Resume ░      ← bottom bar
```

The pointer on the separator column (filled look):

```text
░ ▸ dotfiles                  !1  ░│ $ cargo test
░                                 ░│ running 12 tests
░ + New                  ↻ Resume ░│
                                   ↑ `│` in border, only while hovered; `┃` in accent while dragged
```

The floating bar, prefix armed (centred over the panel area's last row):

```text
░ █PREFIX█ c new panel  n next  p previous  ? help ░
    badge: selection_fg on accent, bold; keys bold, labels muted; ░ = panel
```

Bordered look: today's screen, with the accent band and `bright-black` hover.

## Acceptance criteria

- [ ] `panel`, `element` and `border` take `"auto"` (default) or a colour; `"auto"` elsewhere is
      an error naming the key; a role naming an `auto` shade is an error.
- [ ] `sidebar_bg`, `status_bg`, `overlay_bg` and `hover` load with one warning each naming
      their replacement; `deck config check` shows them.
- [ ] `selection_bg` defaults to `accent`; `default.toml` documents the new keys and the
      reference test passes.
- [ ] `PROTOCOL_VERSION` is one higher.
- [ ] With OSC 11 answered and truecolor, the sidebar, its hover, the bar and the grid borders
      use the mixed shades (6 %, 12 %, 25 %); without either, `auto` resolves as in requirement 8
      and the screen is today's apart from the accent band and badge.
- [ ] A `panel` set to a colour fills the surfaces without an OSC 11 answer, `element` and
      `border` then take their bordered-look values; `panel = "default"` keeps the bordered look.
- [ ] The separator line shows only while hovered or dragged in the filled look; always in the
      bordered look; never on the collapsed strip's hover. A press on the separator starts the
      drag and never sets `chip_down`.
- [ ] A late OSC 11 answer switches to the mixed shades with one redraw.
- [ ] Old role names used as references (`selection_bg = "hover"`) load with the warning.
- [ ] The harness answers OSC 11 only when a test asks; existing end-to-end tests pass.
- [ ] Image-tier icons keep their colours (the resolver moved without changing a result).
- [ ] `cargo clippy -p deck-core --all-targets -- -D warnings`,
      `cargo clippy -p deck-tui --all-targets -- -D warnings`, `just test-crate deck-core`,
      `just test-crate deck-tui`, `just test-crate deck` and `just check` pass.

## Tests

- `deck-core`: parsing of `auto` and colours for the three shades, the errors, the four removed
  keys' warnings, the new defaults, the wire round trip of `Theme`.
- `deck-tui`: the resolver (default, 0..15, cube, grey ramp; the moved `Images::resolve` cases
  still pass), the mix at 6/12/25 % for a dark and a light background and with no foreground,
  `mixed()` and `filled()` for each input (a set `panel`, `panel = "default"`, no background);
  the sidebar's cell backgrounds, the hover shade, the separator with no hover, hover, drag and
  collapsed, in both looks; a press on the separator (drag, no `chip_down`); the bar's badge,
  hints and backgrounds; the grid's border colour.
- End-to-end (`crates/deck/tests/`): with the new OSC 11 switch, the sidebar has the `panel`
  background and no separator line, and the line shows after a motion onto the separator
  column; `theme.rs` with `THEMED` on `panel`; the existing tests on the default harness keep
  the bordered look. List the screen captures in the report.

## Notes

- The text selection in a terminal uses `selection_fg`/`selection_bg`, so it turns accent too;
  that is intended (decision 9).
- `hover` was the only removed key with a non-`default` default; `element`'s bordered-look value
  (requirement 8) keeps it, so that look does not lose the hover.
