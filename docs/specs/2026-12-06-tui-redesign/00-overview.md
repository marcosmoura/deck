---
branch: feat/tui-redesign
backlog: DECK-58
---

# A uniform TUI in OpenCode's style

## Goal

Every surface deck draws over the terminals was built by a different spec and looks it: the
prompt and confirm dialogs, the help, the session picker and the restore dialog are rounded boxes
with titles in their top border, in three different styles (`Help`, `─ Sessions `, the prompt's
accent title); the New menu has its title in the border and a hint row, the right-click menu has
neither; hints are written `⏎ save  esc cancel` in one place and `enter`-less in another; the
floating bar's badge is a reversed `warning`; the sidebar is the terminal's own background with a
line beside it. Every background is `default`, so nothing but border lines tells a surface from
what is under it.

Asked on 6 Dec 2026: "I'd like to redesign the TUI, to have a more uniform design. The
inspiration should be OpenCode TUI." Asked how far to go, the user chose OpenCode's filled,
borderless dialogs and menus; a shaded sidebar with its separator line drawn "only when hovering
the draggable area"; the floating bar kept and restyled; the grid's bordered boxes kept with new
colours.

After this spec, deck's own surfaces share one look, taken from OpenCode's TUI:

- **Shades from the outer terminal's background.** deck already asks the outer terminal for its
  background (OSC 11). Two new shades are mixed from it toward its foreground: `panel` (the
  sidebar, every dialog, menu and the floating bar) and `element` (input fields, the row under the
  pointer, an inactive selection). A dark theme gets slightly lighter surfaces, a light theme
  slightly darker ones, with no setting.
- **One dialog and menu anatomy.** A filled block with no border: the title in bold at the top
  left and a muted `esc` at the top right, one row and two columns of padding, input fields as
  `element` rows, the selected row filled in the accent colour, hints in one format at the bottom
  (`enter save  esc cancel`: key in the text colour and bold, label muted). Modal dialogs dim the
  screen behind them; menus, which stay anchored to what opened them, do not.
- **The sidebar** is a `panel` block; the line between it and the panels shows only while the
  pointer is on the draggable column, or while it is dragged.
- **The floating bar** is a `panel` pill with the mode badge filled in the accent colour.
- **The grid's boxes** stay, with a subtle border mixed from the background.

Where the outer terminal's background is unknown (no OSC 11 answer) or there is no truecolor,
the shades cannot be shown faithfully: every surface keeps the bordered look it has today, in the
same anatomy (title, hints, selection).

## Builds on

- [DECK-08 config and theming](../2026-11-22-config-theming/00-overview.md): `[theme]`, its roles,
  role references and `border_style`; the daemon resolves the theme and sends it in `Welcome` and
  `ServerMsg::Config`.
- [DECK-12 agent logos](../2026-11-23-agent-logos/00-overview.md) and
  [DECK-20 builtin icons](../2026-11-23-builtin-icons/00-overview.md): the start-up colour query
  (OSC 10, 11 and 4), its late answers, and `graphics::Images::resolve`, which turns a theme
  colour into RGB from those answers.
- [DECK-10 sidebar mouse](../2026-11-22-sidebar-mouse/00-overview.md),
  [DECK-48 collapsed sidebar](../2026-11-25-collapsed-sidebar/00-overview.md),
  [DECK-17 floating bar and menus](../2026-11-23-floating-bar-menus/00-overview.md): the hover,
  the separator drag, the New menu, the context menu and the floating bar.
- [DECK-11 agent restore](../2026-11-22-agent-restore/00-overview.md): the restore dialog.
- [DECK-56 links](../2026-12-05-links/00-overview.md): `LinkTable::settle`, which drops a link
  whose cell changed colour after it was proposed.

## Non-goals

- Anything inside a terminal: its colours, cursor and contents are the program's. Only the
  backdrop dims them while a modal dialog is open.
- OpenCode's other parts: a command palette, toasts, a permanent footer, a home screen with a
  logo, its theme files. Flashes stay in the floating bar.
- New behaviour: every key, click, menu item and hint keeps what it does today. Sizes change
  only by the new padding.
- Grid boxes without borders, or titles in a shaded row (the user kept the boxes).
- The filled look in a terminal without truecolor or without an OSC 11 answer (tmux without
  passthrough, Terminal.app): the bordered look stays there.
- Named themes, light/dark switching at run time, or watching the outer terminal's background
  change after start-up.

## Decisions

Decisions 1 to 5 come from the user on 6 Dec 2026; the rest are the lead's (`(lead)`), open to
change.

1. **OpenCode is the model (user).** Uniform surfaces in the style of OpenCode's TUI.
2. **Filled, borderless dialogs and menus (user).** Shaded blocks, the selection filled in the
   accent colour, the screen dimmed behind dialogs; the bordered look where the shades cannot be
   computed.
3. **The sidebar's line only on hover (user).** The sidebar is a shaded block; the line between
   it and the panels is drawn only while the pointer is on the separator column, or while it is
   dragged.
4. **The floating bar stays (user).** It still shows only while something is going on, restyled.
5. **The grid keeps its boxes (user)**, with new colours.
6. **Two shades, mixed on the client (lead).** `[theme] panel` and `element` take a colour or
   `"auto"` (their default). `auto` is resolved by the client, the only side that knows the outer
   terminal's colours: the outer background mixed toward the outer foreground by 6 % (`panel`)
   and 12 % (`element`), per RGB channel, rounded. `border` also takes `"auto"`, its new default:
   the same mix at 25 %. A new `deck_core::theme::Shade` (`Auto` or `Color(Color)`) carries them
   on the wire; the daemon never resolves `auto`. `PROTOCOL_VERSION` goes up by one (33 today;
   the next free number at merge).
7. **When the filled look applies (lead).** The shades are _mixed_ only when the outer terminal
   answered OSC 11 (with or without OSC 10: a missing foreground counts as white on a dark
   background and black on a light one, by the background's luma) and has truecolor (`COLORTERM`
   is `truecolor` or `24bit`); otherwise `auto` resolves to `default` for `panel` and to
   `bright-black` for `element` and `border` (today's `hover` and `border` defaults). The surfaces
   are _filled_ when `panel` resolves to anything but `default`: a mixed shade, or a colour the
   user set (`panel = "default"` is not one). Otherwise every surface draws bordered, as today,
   in the new anatomy. The backdrop needs the mixed shades (its target is the outer background):
   with a `panel` the user set and no OSC 11 answer, the surfaces are filled and there is no
   backdrop. Without truecolor, a set `panel` is drawn through the usual 256-colour downsampling.
   A late OSC 11 answer switches to the mixed shades once, with a redraw, as late answers switch
   the icons today.
8. **Four keys give way to the shades (lead).** `sidebar_bg`, `status_bg` and `overlay_bg` are
   replaced by `panel`, and `hover` by `element`. A config that still has one loads, gives one
   warning each (`theme.overlay_bg was replaced by theme.panel`, with the key's own name and its
   replacement), and the value is ignored, as DECK-20 did for the icon keys. A role reference to
   one of the four names (`selection_bg = "hover"`) is read as a reference to its replacement,
   with the same warning (and the error of 01 requirement 2 when that replacement is `auto`).
   `sidebar_fg` and `status_fg` stay.
9. **The selection is filled with the accent colour (lead).** `selection_bg` defaults to
   `accent` (today `default`), `selection_fg` stays `default`. The sidebar's band, the selected
   menu, picker and restore rows, and the text selection in a terminal all use it. The reversed
   fallback stays for a theme that sets both to `default`.
10. **The backdrop (lead).** While the prompt or confirm dialog, the help, the session picker or
    the restore dialog is open, every cell outside it has its foreground and background mixed
    toward the outer background by 60 %, after everything under the dialog is drawn and before
    the dialog. `default` colours are resolved first (the outer foreground and background), and
    indexed colours through the answered palette and the xterm cube. Image placeholder cells are
    left alone (their foreground is the image id), and so are their images. Links under the
    backdrop lose their mark and their OSC 8 while it is shown (the colours changed, so
    `LinkTable::settle` drops them); the dialog owns the mouse then anyway. In the bordered look,
    and without the mixed shades (decision 7), there is no backdrop. A flash shown while the help,
    the picker or the restore dialog is open still draws the floating bar on top, undimmed, as
    today (the prompt and confirm dialogs hide it, as today).
11. **One anatomy for every surface (lead).** A new module `deck-tui/src/surface.rs` draws the
    chrome every dialog and menu uses (the fill, the title and `esc`, the padding, an input field,
    a list row, the hint row, the bordered fallback), so no surface draws its own frame. Hints are
    written `<key> <label>` pairs, two spaces apart, with words for keys (`enter`, `esc`, `tab`,
    `ctrl+o`, `↑↓`): `⏎` and `^o` go.
12. **The mode badge is accent (lead).** The floating bar's `PREFIX`, `SCROLL`, `RESIZE`,
    `SIDEBAR` and `MOVE` badges are drawn in `selection_fg` on `accent`, bold, instead of reversed
    `warning`. Flashes keep their colours.
13. **The fallback keeps the sidebar's line (lead).** In the bordered look the sidebar has no
    shade, so its separator line is drawn always, as today; the hover-only line is the filled
    look's.
14. **The end-to-end harness stays on the bordered look by default (lead).** The harness answers
    OSC 10 and 11 (`#cccccc` on `#000000`) and sets `COLORTERM=truecolor` for every test, so every
    existing end-to-end test would switch to the filled look. Its default stops answering OSC 11
    (OSC 10 and the palette answers stay), so existing tests keep the bordered look and change
    only where this spec changes that look (the accent band and badge, the hints); the tests of
    the filled look opt in with a new harness switch that answers OSC 11. A test that needs the
    background answer for another reason opts in the same way.
15. **Two small additions to what is shown (lead).** The restore dialog's inactive columns show
    their selected row in `element` (today nothing), and its hovered row is `element` (today
    reversed `muted`). Both are drawing only; no key or click changes.

## Sub-specs

| Sub-spec                   | Type      | Crate               | Summary                                                                          | Depends | Status |
| -------------------------- | --------- | ------------------- | -------------------------------------------------------------------------------- | ------- | ------ |
| [01](01-shades-sidebar.md) | shippable | deck-core, deck-tui | `panel`, `element`, `border` shades; the removed keys; the sidebar, bar and grid | —       | draft  |
| [02](02-dialogs.md)        | shippable | deck-tui            | `surface.rs`, the backdrop; the prompt, confirm, help and session picker         | 01      | draft  |
| [03](03-menus-restore.md)  | shippable | deck-tui            | The New menu, the right-click menus and the restore dialog in the new anatomy    | 02      | draft  |

## Affected docs

- `docs/features/config.md`: the `[theme]` roles: `panel`, `element`, `border = "auto"`, the
  new `selection_bg` default, the removed keys and their warning, when the filled look applies
  (01).
- `crates/deck-core/src/config/default.toml`: the new keys and defaults, the removed keys gone
  (01).
- `docs/features/sidebar.md`: the shaded sidebar, the separator line on hover, the hover and band
  colours (01); the New menu and row menus' look (03).
- `docs/features/keys.md`: the floating bar's look, the badge line ("The badge is the `warning`
  role reversed" goes), `Esc` → `esc` in the bar hints (01); the hint format (02).
- `docs/features/links.md`: the overlays rule gains the backdrop, which drops the links under it
  (02).
- `docs/features/layout.md`: the grid border colours (01); the terminal menu's look (03).
- `docs/features/sessions.md`: the prompt, confirm and session picker look, the backdrop (02).
- `docs/features/agents.md`: the restore dialog's look (03).
- `docs/architecture.md`: Client → Look (the shades, the filled and bordered looks, the
  backdrop, `surface.rs`); Protocol (`Shade` in `Theme`, the version); Links (the backdrop drops
  links under it) (01, 02).
- `docs/backlog.md`: DECK-58's row and note.

Reviewed by spec-reviewer on 6 Dec 2026.
