---
type: foundation
status: done
---

# 01 — The looks, the shades and the shared styles

## Scope

Nothing on screen changes with this part. It lays down what every later part draws with: the
outer terminal's colours kept by the client, the filled and bordered looks, the three shades and
the muted grey, and the shared styles, in one module. Parts 03 to 11 build on it.

Owning crates: `deck-core` (theme, protocol version), `deck-tui` (the surface module).

Start from `deck-core/src/theme.rs` (`Theme`, `ROLES`, `DEFAULTS`, `resolve`),
`deck-core/src/protocol.rs` (`PROTOCOL_VERSION`, 33; `Theme` travels inside `Config` in a
positional payload), `deck-tui/src/colors.rs` (`probe`, `Answers`), `deck-tui/src/lib.rs` (where
the probe's colours go to `graphics::Images::new` only), `App::on_late_colors`,
`deck-tui/src/convert.rs` (`truecolor`, `color`), `graphics::Images::resolve` (which already
turns a colour into RGB from the default text colour, the palette, the cube and the greys), and
[reference/mock.py](reference/mock.py) (`mix`, `PANEL`, `ELEMENT`, `SELECT`, `MUTED`).

## Requirements

### The theme (deck-core)

1. `[theme]` gets four keys, checked like the others (`deck config check` names a bad one):
   - `look`: `"auto"` (default) or `"bordered"`.
   - `panel`, `element`, `selected`: a colour (a name, an index or `#rrggbb`), unset by default,
     which means mixed. They are not roles: they take no role name, and no role may name them.
2. `Theme` records whether `muted` was set in the config, so an unset `muted` can differ by look
   (requirement 6). A `muted` written as its default (`"bright-black"` or `8`) counts as unset:
   the default config deck printed before this spec has that line, and a config copied from it
   must still get the computed grey. To force bright black in the filled look, write it as a
   colour (`"#rrggbb"`). A role that names `muted` keeps resolving as today, to the configured
   or default colour.
3. These fields change `Theme`'s wire form, so `PROTOCOL_VERSION` becomes 34. It is the branch's
   one bump: parts 05 and 11 change the protocol under the same number.

### The colours and the look (deck-tui)

4. The client keeps the outer terminal's colours: the probe's background, text colour and 16
   palette entries are stored on `App` (today they only tint icons), and `on_late_colors`
   updates them. A palette entry the terminal did not answer is xterm's default for that index.
5. New module `deck-tui/src/surface.rs`. `App::filled() -> bool` is true when `look` is `auto`,
   `app.truecolor` is set, and the terminal's background and text colours are known. It is
   computed again when colours arrive late and when the config is reloaded; a change marks the
   screen dirty and resizes nothing.
6. `surface.rs` gives every drawing file its colours, so no other file mixes a colour:
   - `panel`, `element`, `selected`: the theme's value when set, else
     `mix(bg, fg, f) = round(bg + (fg − bg) × f)` per channel with `f` = 0.04, 0.085 and 0.135.
   - `muted`: the theme's value when set; else, in the filled look, a grey `(g, g, g)` from the
     background's luminance `L = 0.299 r + 0.587 g + 0.114 b` (0 to 255): for a dark background
     (`L ≤ 127.5`), `g = 180` when `L < 10`, else `min(floor(160 + 0.3 L), 200)`; for a light
     one, `g = 75` when `L > 245`, else `max(floor(100 − 0.2 (255 − L)), 60)`. In the bordered
     look, the theme's `muted` (bright black by default).
   - `accent_fill` (first named `on_accent`; part 04 made it a pair): the accent as an RGB,
     resolved through the palette deck knows, and the text for it: the terminal's background or
     text colour, whichever has the higher WCAG contrast ratio against that RGB. A fill with
     text on it is always written as this RGB, never as a palette index.
   - `rgb(color)`: any protocol colour as RGB (default colours from the probe, indexes 0 to 15
     from the palette, 16 to 255 by xterm's formula), for the mixing and for part 04's backdrop.
     `graphics::Images::resolve` does this for icon tints today: move it here or call it, so
     there is one.
7. `surface.rs` has the shared pieces. Each draws the right thing for the look, in the same
   cells in both (the overview's table):
   - `fill(buf, rect, Shade)`;
   - `selected_row(buf, rect)`: the row's background and, in the filled look, `┃` in `accent`
     in its first cell; in the bordered look the band of `draw::selection`, with no bar;
   - `hover_row(buf, rect)`;
   - `hint(key, label)`: the key bold in the text colour, a space, the label muted (the
     floating bar's format);
   - `action(label, key)`: the label in the text colour, a space, the key muted (the action
     band's format). Keys are written lower case, joined by `+`: `enter`, `esc`, `tab`,
     `ctrl+r`; arrows are `←` `→` `↑` `↓`.

## Acceptance criteria

- [x] The three shades for `#1e1e2e` and `#cdd6f4` are `#252536`, `#2d2e3f` and `#363749`, and
      the muted grey on `#1e1e2e` is `#a9a9a9`.
- [x] `filled()` is false without truecolor, without the terminal's colours and with
      `look = "bordered"`, and becomes true when the colours arrive late.
- [x] `[theme] panel`, `element` and `selected` replace the mixed shades; a bad `look`, and a
      role name given to `panel`, are errors of `deck config check` naming the key.
- [x] `PROTOCOL_VERSION` is 34, and a client and a daemon of different versions refuse each
      other as they do today.
- [x] Nothing on screen differs from before this part, in either look.
- [x] `docs/features/config.md` (the four keys, which roles apply in which look) and
      `docs/architecture.md` (Client: `surface.rs` and the looks; Protocol: version 34) describe
      the above.
- [x] `just check` passes.

## Tests

- `deck-core`: `[theme]` parsing of `look`, `panel`, `element`, `selected` (each colour form, a
  role name refused, a role naming `panel` refused); whether `muted` was set; the wire round
  trip of a `Theme` with and without the new values.
- `deck-tui`, `surface`: `mix` for the dark example, for a black background and for a light
  terminal (`#ffffff` background, `#000000` text); the muted grey at `L` = 0, 5, 32, 200 and
  250; `accent_fill` for a dark and a light theme; `filled()` for each case above; `rgb` of a
  default, an indexed and a 256-colour value; the cells of `selected_row`, `hover_row`, `hint`
  and `action` in both looks.

## Notes

- `sidebar_bg`, `overlay_bg`, `status_bg` and the other roles that apply only to the bordered
  look (overview decision 24) are still parsed, and still drive every surface a later part has
  not converted yet.
