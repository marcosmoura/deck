---
branch: feat/uniform-tui
backlog: DECK-58
---

# A uniform TUI in OpenCode's style

## Goal

Every surface deck draws was built by a different spec and looks it: each dialog has a rounded
border with its title in the border, in a different style each time; a selection is a solid band;
hints are written differently in every place; the prefix badge is reversed yellow; the terminals
of a grid sit in boxes. Styles are built in place at about 110 call sites across nine files
(`sidebar.rs`, `draw.rs`, `bar.rs`, `restore.rs`, `picker.rs`, `menu.rs`, `context.rs`,
`agent.rs`, `app.rs`); there is no shared style module.

Asked on 6 Dec 2026: "I'd like to redesign the TUI, to have a more uniform design. The inspiration
should be OpenCode TUI. Do not rely only in texts. Source for real images from the OpenCode TUI,
so you can have real references. I'd like to redesgin everything, including dialogs, position of
buttons, how the sidebar items look and so on. Everything should be thought from the ground up,
with you asking me questions about everything, until we reach an agreement".

A first spec for this task was written from summaries of OpenCode's code, built, and thrown away
by the user the same day ("nothing related to the OpenCode UI… colors don't match, the
highlighted button don't have correct contrast"). This one was designed with the user screen by
screen against real captures, which are in [reference/](reference/README.md):

- OpenCode 2.4.4, yazi 26.9.1 (stock config) and deck before this spec, captured with
  `deck capture --ansi`, so every colour is exact;
- `mock.py`, which draws every proposed screen cell by cell, and `compare.html`, the page the
  user approved the screens on (proposed screen, deck today, and the real screen it follows, side
  by side, with deck's real icons).

After this spec:

- deck paints **shaded surfaces** mixed from the outer terminal's own background and text
  colours, as OpenCode does: the sidebar and dialogs one step lighter than the background, inputs
  and bands a second step, the selected row a third. Nothing has a border.
- **Dialogs** are OpenCode's: a filled block, the title top left, a muted `esc` top right, the
  screen behind darkened, actions in a band at the bottom or as right-aligned buttons.
- **A selected row** is a lighter row with a thin accent bar at its left edge, everywhere.
- **The sidebar** keeps its layout and every icon; it gets the shade, the accent bar, a blank row
  above and below, and a blank row between spaces.
- **A grid's terminals** have a shaded title row each and a blank column between them, no boxes.
- **Messages** are toasts at the top right; the **floating bar** shows modes only.
- **Help** is a command palette; the **restore dialog** and the **session picker** are OpenCode's
  search lists; **a new space** is picked in a directory picker laid out as yazi; **a new panel**
  is asked in a centred dialog (what to run), from the keyboard or the `New` button.
- **The default keys say what they do**: `prefix s` a new session, `prefix t` a new terminal,
  `prefix r` rename.
- A terminal that cannot show the shades (no truecolor, or it does not report its colours) gets
  the same layout drawn with lines, in its 16 colours.

## Builds on

- [DECK-08 config and theming](../2026-11-22-config-theming/00-overview.md): the `[theme]` roles
  and their parsing (`deck-core/src/theme.rs`).
- [DECK-02 sessions and sidebar](../2026-11-22-sessions-sidebar/00-overview.md),
  [sidebar mouse](../2026-11-22-sidebar-mouse/00-overview.md),
  [sidebar terminals](../2026-11-24-sidebar-terminals/00-overview.md),
  [collapsed sidebar](../2026-11-25-collapsed-sidebar/00-overview.md),
  [agent activity](../2026-11-26-agent-activity/00-overview.md): the sidebar's rows, which keep
  their layout.
- [DECK-03 grid layout](../2026-11-22-grid-layout/00-overview.md): `layout::layout`, which the
  daemon and the client both call, and `layout::inner`, which the daemon calls and the client
  repeats in `deck-tui/src/grid.rs`.
- [Floating bar and menus](../2026-11-23-floating-bar-menus/00-overview.md),
  [agent restore](../2026-11-22-agent-restore/00-overview.md): the bar, the New menu, the row
  menus and the restore dialog, whose behaviour stays except where a part says otherwise.
- [Built-in icons](../2026-11-23-builtin-icons/00-overview.md): the icon tiers and how an icon
  is added (`deck-core/src/icons.rs`, `deck-tui/src/graphics.rs`,
  `crates/deck-tui/assets/icons/README.md`).
- [Kitty images](../2026-11-23-kitty-images/00-overview.md): the start-up probe, which already
  asks the outer terminal for its colours (`deck-tui/src/colors.rs`: OSC 10, OSC 11 and OSC 4
  for entries 0 to 15).

## Non-goals

- Named themes (Catppuccin, OpenCode's default). deck follows the terminal; `[theme]` overrides
  single colours.
- Changing what the sidebar's rows show or where (decision 9), or what a dialog does beyond what
  a part says.
- Shades in a terminal without truecolor: 256 colours are not close enough to the steps, so such
  a terminal gets the bordered look (decision 3).
- Dimming images a program placed in a terminal (kitty graphics): they stay bright under a
  dialog's backdrop.
- The agent column of [DECK-59](../2026-12-06-agent-sidebar/00-overview.md). That spec is
  updated to this one's names and layout after this spec is approved (Affected docs).
- Files in the directory picker, and creating a directory from it.

## Decisions

Decisions 1 to 22, 34 and 35 come from the user on 6 Dec 2026, in rounds of questions answered
against the captures and then on the comparison page; the quoted words are theirs. Decisions 23
to 33 are the lead's, made while writing the spec, and stay open to change.

1. **Colours follow the terminal.** deck reads the outer terminal's background, text colour and
   palette (the probe already does) and mixes its surface shades from them. No built-in themes.
2. **The shades are small neutral steps toward the text colour.** OpenCode's own formula for
   following a terminal (a luminance ratio) was shown first and found "too strong / too blue".
   The steps are a linear mix from the background toward the text colour, per channel: **panel**
   4% (sidebar, dialogs, unfocused title rows), **element** 8.5% (inputs, action bands, the
   floating bar, toasts, anchored menus, the focused title row, hover), **selected** 13.5% (the
   selected row). On the user's terminal (`#1e1e2e` and `#cdd6f4`) they are `#252536`, `#2d2e3f`
   and `#363749`, which the user confirmed ("Right now"); they match the steps measured in
   OpenCode's Catppuccin captures.
3. **A terminal that cannot show shades gets lines.** Asked as "16-colour fallback". The layout
   is the same in both looks, cell for cell; only what fills it differs (the table below).
4. **Muted text is OpenCode's computed grey**, not the terminal's bright black, which is too dark
   on the shades. Changed on 7 Dec 2026: the user found that neutral grey "brownish" on the
   tinted shades and picked `#9399b2` from their terminal; muted text is now the text colour
   two thirds of the way from the background, which keeps the terminal's hue.
5. **Dialogs are exactly OpenCode's**: a filled block with no border, the title (or the search
   field) top left, a muted `esc` top right, one blank row above and below, four columns of side
   padding, and the screen behind darkened (black at alpha 150 of 255, OpenCode's value).
6. **The selected row** is a lighter row with a thin accent bar on its left edge, text unchanged,
   in every list, menu and the sidebar. Not a fill in the accent colour, which is where the first
   attempt went wrong.
7. **Actions sit in OpenCode's action band**: a lighter band at the bottom of a dialog, the main
   action at the left and the others at the right, each written `rename ctrl+r` (the action in
   the text colour, the key muted). One-line inputs have one filled button instead.
8. **Confirmations have OpenCode's buttons**, right-aligned `Cancel` and the action (`Close`,
   `Kill`), the active one filled with the accent colour. Left, Right and Tab switch, Enter
   chooses, and `y` and `n` still work.
9. **The sidebar keeps its layout and its Hugeicons icons.** The first mock moved things and drew
   font glyphs: "I completely hated the sidebar layout. We should keep using the icons from
   Hugeicons!". It changes only in: the panel shade; its edge line, shown only under the pointer
   or while dragged; the active row (decision 6, across both lines of a row with an activity
   line); "a padding at the top/bottom" (one blank row each); and "a space between groups
   (configurable)", which is the existing `sidebar_space_gap`, whose default becomes 1.
10. **The floating bar stays floating** and shows only while a mode is on: a shaded block, the
    mode's name in accent text with no fill, each hint as its key in the text colour and its
    label muted.
11. **Messages are toasts**, OpenCode's: a shaded block at the top right with a bar in the
    level's colour on each side, gone after a few seconds. The floating bar no longer shows
    messages.
12. **A grid has no boxes.** Each terminal of a panel with several has a shaded title row
    (number, icon, name, status at the right) and one blank column separates neighbours. The
    focused terminal's title row is lighter, has the accent bar at its left edge and its name in
    bold. A panel with one terminal has no title row, as today.
13. **Right-click menus have the dialog's look, anchored at the pointer, with no backdrop.**
14. **A new panel is always asked in a centred dialog.** Asked as "a keyboard shortcut for a
    'new session', which pops a dialog asking which harness to use", then: "make the 'new' to be
    always a dialog, not a popup and dialog". `prefix N` (the `new_menu` action, which exists; `prefix s` after part 12),
    `n` in sidebar focus, the sidebar's `New` chip and a space's `New panel` menu item all open
    the same centred dialog, `New panel in <space>`, with the choices of today's New menu. The
    anchored New menu is gone.
15. **Help is a command palette**: a search field, the actions in groups with their keys at the
    right, and Enter runs the highlighted one. The new-panel action is in its `Suggested` group.
16. **The restore dialog is one list grouped by agent**, with a search field that filters across
    all agents, in place of three columns.
17. **The session picker is OpenCode's sessions list** with an action band; its keys stay.
18. **A new space is picked in "a full directory picker, similar to how yazi does"**: three
    columns (the parent folder, the current folder with the highlight, and what is inside the
    highlighted folder), the path on top, an action band. A first two-pane mock was rejected
    ("terrible").
19. **In the picker**, Enter creates the space in the highlighted folder; Right goes into it and
    Left goes up. It lists folders only. The columns are separated by blank gaps, not lines.
    Its keys are those of the band (`create space enter`, `open →`, `up ←`, `filter /`, `type a
    path tab`, `recent ctrl+r`, `hidden .`) and yazi's movement keys; no home shortcut.
20. **Picker icons**: a closed folder, an open folder for the one whose contents show in the next
    column, and for a git repository a git mark at the right end of its row ("open/closed with a
    git indicator on the right. not git-folder. also, make the git icon a bit smaller").
21. **The new space's name is the folder's name**; there is no name step. Rename it afterwards.
22. **Rename and other one-line inputs** are a field and one filled `Save` button; a refused
    name shows its reason in red under the field. The collapsed sidebar keeps its strip.
23. **Truecolor is required for shades (lead).** The filled look needs `COLORTERM` to say
    truecolor and the terminal to have answered its background and text colours (at start-up, or
    late: the look then switches once, with a redraw and no resize). Otherwise the look is
    bordered. `[theme] look = "bordered"` forces lines; the default is `"auto"`.
24. **Old roles keep working where they still mean something (lead).** `accent`, `ok`,
    `warning`, `error` and the search colours apply in both looks. `muted` applies in both when
    set; unset, it is decision 4's grey in the filled look and bright black in the bordered look.
    `border`, `border_focused`, `border_style`, `title`, `sidebar_bg`, `sidebar_fg`,
    `status_bg`, `status_fg`, `overlay_bg`, `hover`, `selection_bg` and `selection_fg` apply in
    the bordered look only. New keys `panel`, `element` and `selected` replace a mixed shade.
25. **Text on the accent fill is whichever of the terminal's background and text colours
    contrasts more with the accent (lead)**, by WCAG contrast ratio, so a filled button is
    readable on any theme. This is the contrast complaint about the first attempt.
26. **The grid's new shape is in `deck-core::layout` (lead)**, because the daemon sizes PTYs from
    it: a terminal of a panel with several loses its top row to the title and, unless it ends at
    the panel area's right edge, its last column to the gap. Both looks use it. The protocol
    version goes up once for the whole spec, to 34 in part 01 (the theme's wire form changes
    there); a client and a daemon must agree on the inner rect too.
27. **Toasts keep today's timings and are text only (lead)**: 2 s, or 4 s for an error flash;
    daemon notices 2, 4 and 6 s by level. Up to three show at once, stacked.
28. **The palette also lists the fixed keys (lead)**: scroll mode's keys, which are not actions,
    stay findable as muted rows that Enter does not run.
29. **Recent directories are kept by the daemon (lead)**: the last 20 directories a space was
    created in, saved with its state, carried through a live upgrade, and sent on request. The client keeps no state on disk
    today and does not start to.
30. **A typed path creates the space on Enter (lead)**: `tab` turns the path into an input with
    completion; Enter there creates the space in the typed directory (the only way to pick `/`
    itself), Esc goes back to browsing.
31. **A name already taken gets a number (lead)**: a second space made from a folder named `deck`
    is `deck 2`, since there is no name step in which to fix a refused name.
32. **The directory picker reads folders in the client, off the input thread (lead)**, as link
    detection reads the filesystem today (`App::start_file_checks`). The client and the daemon
    always share a machine (Unix sockets only).
33. **Right-click menus and the floating bar use the element shade (lead)**, so they stand out
    over the sidebar, which has the panel shade.
34. **Default keys are semantic.** "for the keybindings, make them as semantic as possible, like
    leader+s = new session, leader+t = new terminal, leader+r = rename". The user then chose:
    `s` the new-panel dialog and `S` the session picker; `r` rename the panel and `R` rename the
    space; `u` resume an agent session; `o` open a folder as a new space; `v` scroll mode;
    closing a space and renaming a session lose their default keys (the palette, the right-click
    menu and the session picker still do them); `B` collapses the sidebar. Old keys are replaced,
    not kept as second keys.
35. **The sidebar's own keys use the same letters** (`s`, `o`, `u`).
36. **Terminals are shaded blocks with padding around them.** Asked while part 09 was built:
    "Between each panel, even when only one, we should have a 1 char padding", terminals on
    the `panel` shade and the padding on the terminal's background. One cell of padding on
    every side of a grid's terminals; a single terminal has it only on its left and right.
    Title rows stay as each block's top row; programs asking for the background get the shade;
    the bordered look takes the same geometry with no fills. On 7 Dec 2026 the user changed
    the spacing (part 13 requirements 16 to 20): gaps only between terminals (two columns, one
    row) and two columns beside the sidebar, behind `gaps = true`; padding inside each block
    (two columns, one row), behind `padding = true`; the sidebar chips one column from either
    edge. (lead) A title row no longer
    resizes; the gap row does. Built as part 13, after part 09.

### The two looks

Every part states both. The geometry is identical: the bordered look uses the new rects, rows
and columns with today's colours, and draws its lines inside the same rect (on a dialog's or a
menu's outer ring, which the filled look leaves blank). A selected row or a hover stops inside
those lines. A hit test of one look holds for the other.

| Where                      | Filled (truecolor and known colours)                     | Bordered (otherwise)                                                      |
| -------------------------- | -------------------------------------------------------- | ------------------------------------------------------------------------- |
| Sidebar                    | `panel` background, edge line only on hover or drag      | `sidebar_bg`, the `│` edge line always                                    |
| Selected row               | `selected` background, `┃` in `accent` in its first cell | `selection_fg` on `selection_bg` (reversed when both are default), no bar |
| Hover                      | `element` background                                     | `hover` background                                                        |
| Dialog                     | `panel` block, backdrop darkened                         | `overlay_bg` block with a `border` line on its outer ring, no darkening   |
| Action band                | three `element` rows                                     | a `border` rule, the actions, the dialog's bottom border                  |
| Input field                | `element` row                                            | the default background, underlined                                        |
| Active button              | `accent` fill, text by decision 25                       | reversed                                                                  |
| Grid title row             | `panel`, or `element` with the bar when focused          | a `─` rule in `border` (`border_focused` when focused) under the text     |
| Grid gap column            | blank                                                    | `│` in `border`                                                           |
| Floating bar, toast, menus | `element` background                                     | `status_bg` for the bar; `overlay_bg` and a `border` line for the others  |
| Muted text                 | decision 4's grey unless `muted` is set                  | `muted` (bright black by default)                                         |

## Sub-specs

| Sub-spec                     | Type       | Crate                                  | Summary                                                              | Depends    | Status |
| ---------------------------- | ---------- | -------------------------------------- | -------------------------------------------------------------------- | ---------- | ------ |
| [01](01-looks.md)            | foundation | deck-core, deck-tui                    | The looks, the shades and the shared styles; protocol version 34     | —          | done   |
| [02](02-sidebar-padding.md)  | shippable  | deck-core, deck-tui, deck              | The sidebar's padding rows and the gap between spaces                | —          | done   |
| [03](03-sidebar-look.md)     | shippable  | deck-tui, deck                         | The sidebar in the new look                                          | 01, 02     | done   |
| [04](04-dialogs.md)          | shippable  | deck-tui, deck                         | The dialog kit and the backdrop; confirmations and one-line inputs   | 01         | done   |
| [05](05-grid.md)             | shippable  | deck-core, deck-daemon, deck-tui, deck | Title rows and gaps in place of boxes                                | 01         | done   |
| [06](06-bar-toasts.md)       | shippable  | deck-tui, deck                         | The floating bar's look; messages as toasts                          | 01, 04     | done   |
| [07](07-lists.md)            | shippable  | deck-tui, deck                         | The list kit; the session picker and the restore dialog              | 04         | done   |
| [08](08-menus.md)            | shippable  | deck-tui, deck                         | The new-panel dialog in place of the New menu; the right-click menus | 04, 06, 07 | done   |
| [09](09-palette.md)          | shippable  | deck-core, deck-tui, deck              | The command palette in place of help                                 | 06, 07     | done   |
| [10](10-directory-picker.md) | shippable  | deck-core, deck-tui, deck              | The directory picker: browsing and creating a space                  | 06, 07     | done   |
| [11](11-picker-paths.md)     | shippable  | deck-core, deck-daemon, deck-tui, deck | The picker's filter, typed paths and recent directories              | 10         | done   |
| [12](12-keys.md)             | shippable  | deck-core, deck-tui, deck              | Default keys that say what they do                                   | 08, 09, 11 | done   |
| [13](13-grid-blocks.md)      | shippable  | deck-core, deck-daemon, deck-tui, deck | Terminals as shaded blocks with padding around them                  | 05         | done   |

Parts 01 to 03 were one part, and parts 10 and 11 another, until the spec review found each too
large for one session.

## Stop points

The first attempt passed every test and review and looked nothing like OpenCode, so the user
looks at the real thing early, in their own terminal (`cd .worktrees/uniform-tui && just run`):

- after sub-spec 03 (the colours and the sidebar);
- after sub-spec 04 (the first dialogs: the backdrop, the buttons, their contrast).

## Affected docs

- `docs/features/sidebar.md`: the padding and gap (02); the sidebar's look (03); prompts and
  confirmations (04); the new-panel dialog and row menus (08); help (09); the new-space flow
  (10, 11); the sidebar's keys (12).
- `docs/features/config.md`: the looks, `[theme] look`, `panel`, `element`, `selected`, which
  roles apply in which look (01); `sidebar_space_gap`'s default (02); sidebar colours (03);
  where messages show (06); the new icons (10).
- `docs/features/keys.md`: the floating bar (06), the restore dialog's keys (07), `new_menu` (08), the palette
  (09), the directory picker's keys (10, 11), the new default keys (12). The README and the
  `skills/` texts where they name a key (12).
- `docs/features/layout.md`: title rows, gaps, resizing by the gap column and the title row (05);
  blocks, padding and resizing by the gap row (13).
- `docs/features/sessions.md`: kill, rename and new session (04), the session picker (07).
  `docs/features/agents.md`: grid titles (05), the restore dialog (07).
- `docs/features/persistence.md`: the recent directories (11).
- `docs/architecture.md`: Client (the surface module and the looks (01), the dialog kit, the
  backdrop and icons under it (04), the list kit (07), the picker's reads (10)), Layout
  (`inner` and the track minimums, 05), Protocol (version 34 (01), the recent-directories
  request (11)), Persistence (the new field, 11).
- `crates/deck-tui/assets/icons/README.md`: the new icons (10).
- `docs/backlog.md`: DECK-58's row and queue entry.
- `docs/specs/2026-12-06-agent-sidebar/` (DECK-59, `ready`): once this spec is approved, its
  names for this spec's look are checked against it and updated on `main`
  (`docs(spec): update agent-sidebar`): `layout::inner` takes the panel area and returns a rect
  (decision 26), the protocol version is this spec's 34 plus its own bump, and the bordered
  look draws the title row and gap described here. Part 13 adds padding around the blocks: the agent
  column is carved from part 13's inner rect and, in the filled look, sits on the block's shade;
  DECK-59's spec is updated on `main` for it when part 13 is committed.

Reviewed by spec-reviewer on 6 Dec 2026; part 13 reviewed by spec-reviewer on 6 Dec 2026.
