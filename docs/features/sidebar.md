# Sidebar, panels and spaces

A session holds spaces, a space holds panels, and a panel shows one or more terminals in a grid. The sidebar on the left shows the attached session's spaces with their panels nested under them, and a panel with two or more terminals has one nested row per terminal.

## The sidebar

```text
                            │
 «  main      +  New space  │
                            │
 terminal-multiplexer    ▾  │
 ✎  editor                  │
 ✻  claude               ⠹  │
    editing sidebar.rs      │
 ✻  Fix login bug        !  │
    needs permission: Bash  │
 ❯  api + tests             │
  ├ ❯  zsh               ⠹  │
  ├ ✻  Write tests       ●  │
  │    All 12 tests pass…   │
  └ ◇  opencode          ○  │
       quiet                │
  ✦  Import antigravity   ⠹  │
    editing sidebar.rs       │
                            │
 budget                  ▾  │
   no panels                │
                            │
 dotfiles              2 ▸  │
                            │
  +  New         ↻  Resume  │
                            │
```

- The first and the last row of the sidebar are padding: blank rows in the sidebar's background, with no hover, no click, no drag target and no menu. The header is on the second row, with a blank row under it, and the list starts on the fourth. One blank row separates two spaces by default ([`sidebar_space_gap`](#configuration)).
- The header starts with a `«` chip that [collapses the sidebar](#collapsed-sidebar): the icon (two cells; as an image Hugeicons' `PanelLeftOpen`, an open side panel, and in the collapsed strip `PanelLeftClose`) with one cell of clickable padding on each side, columns 1 to 4. The session's name (accent, bold) starts at column 5, with a `+ New space` chip at the right, with one cell of clickable padding on each side, ending at the sidebar's last column against the separator, so the chips have the same one-column margin on both sides. The chip is an icon (`+`, two cells, like every icon: an image where images are on) and the label; it shows only the icon when the sidebar is under 26 columns wide. The name is cut with `…` to leave room for the chip, and a rename of the session shows at once. Each space is a row with its name and, at the right, `▾` (expanded) or `▸` (collapsed) in a two-cell slot before the one-cell margin and, when collapsed, its panel count before it. Each panel of an expanded space is a row with its name; a panel with two or more terminals is followed by one [terminal row](#terminal-rows) per terminal. A space with no panels shows a muted `no panels`. Names that do not fit end in `…`. A panel or terminal with an agent has a second line under its row, the [activity line](#the-activity-line).
- The screen above is the bordered look. In the filled look the sidebar is a shaded surface, the `│` column is blank and the active row starts with a `┃` bar: see [the sidebar in the two looks](#the-sidebar-in-the-two-looks). No text or icon is in another cell.
- The active panel's row is the selected row, marked across the sidebar's full width: a lighter row with an accent bar in the filled look, a band in the selection colours in the bordered look (called the band below, in both looks). Its name is bold. In sidebar focus only the selected row has the band, and the active panel's row is drawn in the accent colour, bold, with no band. The row or chip under the pointer gets the hover background (a row across the full width, a chip over its own cells); the `no panels` row, blank rows and the header's session name do not hover, and a row with the band keeps it under the pointer. The status slot at the right of a row shows the agent status of the panel's most urgent terminal (see [agents](agents.md)). A panel whose agent needed you while you were not looking is bold with a `•` after its name, and a collapsed space shows `!<n>` (always the Unicode `!`) for its waiting panels ([attention](agents.md#attention)).
- With more rows than fit, the list scrolls to keep the active panel (or, in sidebar focus, the selection) in view. The wheel scrolls it too, three rows a notch.
- A row whose text is cut with `…` (a space, panel or terminal name, or an activity line) shows it in full when the pointer rests on it for 750 ms: every line of the row (the name and its activity line together) is drawn again, a panel name deck cut to 32 cells when it made it in the full form it was made from (a name you gave stays as given), from the column it starts at, in the row's text colours (on the `element` shade in the filled look, on the row's own background in the bordered look), across the sidebar's edge and over the panels. The box is at most 60 columns wide (cut at the window's right edge), and each text wraps at word boundaries inside it, one under the other, with one right edge a cell past the longest line, never short of the sidebar's edge. It shows at most 5 lines, the name's included; when text is left over, the last line ends with `…`. A box that would run past the bottom of the window is moved up into it. It covers whatever is under it, images included. Moving to another row, leaving the rows, a key, a click or the wheel takes it down; a row that fits shows none. Not in the collapsed sidebar.
- The row before the last one is a bottom bar with a `+ New` chip at the left (the `+` icon alone when the sidebar is under 26 columns wide); the row above it is blank and the row under it is the bottom padding row, so the list ends three rows above the sidebar's last row. A sidebar under 10 rows tall draws neither the bar nor the padding rows: its header is on the first row and its list runs from the third row to the last. The right-hand end, against the separator, has the `Resume` button (the `↻` icon and `Resume`, or the icon alone under 26 columns), which opens the [restore dialog](agents.md#the-restore-dialog) with its three columns (`Claude Code`, `OpenCode` and `Antigravity`). All chips, the header's included, are muted and get the hover background under the pointer; a click is a press and a release on the same chip. With no space, `+ New` shows `no space` and `Resume` shows `no space to restore into`, each in a [toast](keys.md#messages).
- The sidebar takes `sidebar_width` columns (default 28) and a separator; the panels get the rest. When the window is narrower than 41 columns the sidebar hides, and it comes back when the window grows, unless you hid it with `toggle_sidebar` (the [collapsed sidebar](#collapsed-sidebar) fits from 30 columns). A shrinking window narrows a wide sidebar so the panel area keeps its 20 columns (a sidebar at 60 in an 81-column window becomes 59 in an 80-column one); a growing window does not widen it again.
- The active space, active panel and which spaces are collapsed are shared by every client attached to the session. The selection, sidebar focus, prompts and overlays are each client's own.

### The sidebar in the two looks

deck draws its interface in one of [two looks](config.md#the-two-looks): filled in a truecolor terminal that told deck its background and text colours, bordered in every other terminal and with `[theme] look = "bordered"`. The sidebar has the same cells in both: every text and icon is in the same place, and a click lands on the same thing. A terminal that answers late switches the sidebar to the filled look once, with a redraw and no resize.

```text
                                 the padding row
 «  main      +  New space       the name in accent, bold; the chips muted

 deck                    ▾       a space: bold; its caret muted
 ✎  nvim
 ✻  Fix login bug        !
    needs permission: Bash       warning: the agent waits
┃❯  api + tests                  the selected row: a lighter row, the bar, the name bold
  ├ ✻  Redesign the TUI  ⠹       accent, bold: the focused terminal
  │    editing sidebar.rs        muted
  └ ❯  zsh               ⠹

  +  New         ↻  Resume       muted
```

| What                                                                                                                                             | Filled                                                                                                                                                                                                         | Bordered                                                                                                                                                                                       |
| ------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The surface                                                                                                                                      | The sidebar's columns and its separator column have the `panel` shade                                                                                                                                          | `sidebar_bg` under the sidebar's columns (the terminal's background by default)                                                                                                                |
| The separator column                                                                                                                             | Blank. A heavy `┃` a third of the way from the background to the text colour while the pointer is on it, `┃` in `accent` while it is dragged, on the background its row has there                              | `│` in `border`, always; `┃` in `accent` while it is dragged                                                                                                                                   |
| The selected row                                                                                                                                 | The `selected` shade to the surface's edge (the sidebar's columns and its separator column) and `┃` in `accent` in column 0, on both lines of a row with an activity line. Its name is bold in the text colour | A band in `selection_fg` on `selection_bg`, reversed while both are `default`, with no bar, across the sidebar's columns: it stops before the separator's `│`. The active panel's name is bold |
| What is on the selected row                                                                                                                      | The icon, the status mark, the counts, the notes and the activity line keep their own colours                                                                                                                  | They take `selection_fg` when it is set, and the sidebar's text colour on the reversed band; the activity line is in the band's colours                                                        |
| The row or chip under the pointer                                                                                                                | The `element` shade: for a row to the surface's edge like the selected row, for a chip on its own cells. Its texts keep their colours                                                                          | The `hover` background, for a row across the sidebar's columns, before the separator's `│`; muted text on it turns `sidebar_fg`                                                                |
| Space names                                                                                                                                      | Bold                                                                                                                                                                                                           | Bold for the active space only                                                                                                                                                                 |
| Secondary text: the chips, carets, counts, tree glyphs, `no panels`, activity lines, exited notes, the quiet mark, a command's spinner, the rule | The grey deck works out from the text colour and the background (`#9399b2` for `#cdd6f4` on `#1e1e2e`), unless `[theme] muted` is set                                                                          | `muted` (bright black by default)                                                                                                                                                              |
| The hover tooltip                                                                                                                                | On the `element` shade                                                                                                                                                                                         | On the row's own background                                                                                                                                                                    |

In both looks names are in the text colour, the session name is `accent` and bold, the focused terminal's row is `accent` and bold, the activity line of an agent that waits is `warning`, the status marks have their own colours ([agents](agents.md#states)), and Claude Code's and Antigravity's icons their brand colours. A dragged row is all `muted`, with no band and not bold, and its drop target keeps its `➤`; when the target is the selected row, its shade and its bar start after the caret. In sidebar focus, in the filled look, the selected row's name is bold in the text colour whichever row it is, the focused terminal's included. The pointer on the separator of the [collapsed sidebar](#collapsed-sidebar) shows no line, since that separator cannot be dragged.

The shades are opaque: in a terminal with a translucent background the sidebar is solid in the filled look, and the terminals next to it stay translucent. The shades and which `[theme]` roles apply in which look are in [config](config.md#sidebar-colours).

### Running commands

A terminal that runs a command shows the spinner in its status slot, in the muted colour so a working agent still stands out: a build, `topgrade`, a test run, a script. The daemon looks every second at the terminal's foreground process, and the terminal counts as running a command once, for a second, that process has been neither the terminal's own process (its shell) nor a coding agent. Left out, because you work in them rather than wait for them: full-screen programs (on the alternate screen, such as `nvim`, `htop` or `lazygit`), remote shells (`ssh`, `mosh`, `et`) and a REPL started without a script (`python`, but not `python build.py`). A panel's slot shows its most urgent agent, but a running command comes before an idle or quiet one. When a command ends while nobody is looking at its panel, the panel is [unseen](agents.md#attention), with no alert. A loop written in the shell itself runs no other process and does not count.

## Bindings

After the prefix (see [keys](keys.md)): `c` new panel, `n` / `p` next and previous panel, `1`..`9` the N-th panel of the active space, `r` rename the panel, `X` close it, `o` open a folder as a new space, `s` the [new-panel dialog](#the-new-button-and-the-new-panel-dialog), `u` the [restore dialog](agents.md#the-restore-dialog), `R` rename the space, `b` show or hide the sidebar, `B` collapse or expand it, `Tab` move focus into the sidebar, `?` the [command palette](keys.md#command-palette). Closing a space has no key by default (its row menu, `x` in sidebar focus and the command palette close it). The full table, with the config names, is in [keys](keys.md#bindings).

- A new panel runs one shell in the space's directory and starts with the lowest unused number (`1`, `2`, ...) as its name, which is only a fallback for the moment before its first name: every panel, the first of a session included, is named after its shell at once.
- A panel keeps its name in step with what runs in it until you rename it: a coding agent shows its title without the spinner in front and without the `OC | ` OpenCode puts before its session's name (`Fix login bug`), else the first line of its first prompt; any other program shows the title it sets (a shell's directory, an editor's file; a bare agent title such as `✳ Claude Code` loses its glyphs), else its own name (`nvim`, `zsh`). The name follows the panel's first terminal that has an agent, else its focused terminal, and is cut to 32 cells. When an agent exits, the name follows what is left. Renaming a panel (`prefix r`, `deck rename-panel`) locks the name; `deck rename-panel --auto` unlocks it.
- Every panel row starts with an icon: for a panel with one terminal, what runs in it; for a panel with several, its layout in the text colour (`◫` two columns for two terminals, `◰` a main column and two stacked for three, `⊞` a grid for four or more; Hugeicons' `Layout2Column`, `Layout04` and `Grid2x2` as images), while its terminal rows show what runs in each: two blank columns, the icon (two cells, from column 2, under the collapse chip's icon), a space, then the name (`  ✻  Fix login bug`), so names start at the same column (5) on every row. A space's name starts at column 2 too, and a space's muted `no panels` at column 4. The status slot (two cells) is at the right end of the row, before the one-cell margin, and only for a panel with an agent or a [running command](#running-commands) (`Fix login bug        ⠹ `): a panel with neither has no slot and its name gets the width. After the name come the unseen slot and the status slot, one space apart, and the name is cut with `…` before whatever is on its right. An icon is a glyph in the first cell of its slot and a blank second, or, in the image form, an image in both. The agent's own icon for Claude Code (`✻`), OpenCode (`◇`) and Antigravity (`✦`); `❯` for a shell and any unknown program; `✎` for an editor, `±` git, `◔` a monitor, `⇄` ssh, `▲` a build tool, `¶` a pager and `λ` a REPL (the Unicode glyphs; Nerd Font glyphs instead where the terminal has them). A renamed panel keeps its name and the icon follows its program. A panel with no terminals has no icon. The icons cannot be changed and come in three forms, picked by what the outer terminal says it can show; see [config](config.md#icons). As images every icon (program icons, the space carets, the status marks, the spinner included, and the unseen marker) is a small image two cells wide in the colour its glyph would have (the band's on the active panel, outside sidebar focus); Claude Code's icon, glyph or image, is always Claude's orange and Antigravity's always its blue, the band included. The unseen marker after the name is a two-cell slot too.
- A kept terminal that exited and is alone in its panel adds ` · exited <code>` (muted) after the panel's name in its row; the name is cut first to make room.
- A panel row has no terminal count: a panel with several terminals shows them as rows.
- A new space is picked in the [directory picker](#the-directory-picker): `Enter` makes it in the highlighted folder, named after it. Its first panel starts there.
- Closing a panel or a space asks `Close panel "<name>" and its terminal?` first, in a [dialog](#prompts) titled `Close panel` or `Close space`, with the buttons `Cancel` and `Close`. `y` confirms and `n` or `Esc` cancels; `Enter` presses the active button, which is `Close` when the dialog opens.
- Closing the last panel of a space leaves the space empty. The panel area then shows `No panels in <space> — <key> to create one` (or `No spaces — <key> to add one`), and typing goes nowhere.

### The activity line

Every row of a panel with one terminal, or of a terminal in a panel with several, whose terminal has an agent is followed by a second line that says what the agent does (see [agents](agents.md)). A panel row that is followed by terminal rows has none: the lines are under the terminal rows. A panel or terminal without an agent stays one line, and the [collapsed sidebar](#collapsed-sidebar) and a collapsed space have no lines.

- The text is the agent's activity (`running cargo test`, `needs permission: Bash`, the first line of its last message), else its status in words: `working`, `needs you`, `ready`, `printing`, `quiet` (an agent found only by its process has no activity). Control characters are removed, and the text is cut with `…` by display width (wide characters and emoji take two cells) before the one-cell right margin. It starts under the name: column 5 under a panel row, column 8 under a terminal row. A sidebar too narrow to show a cell of it shows nothing on the line. The line has no icon and no status slot; the cells around the text are blank, except the tree glyph of a terminal's line, which continues as `│` while another terminal row follows and is blank after the last one.
- The line is `muted`, or `warning` while the agent waits for you. On the band (the active panel outside sidebar focus, or the selected row in sidebar focus) the line is part of the band and not bold: in the filled look it has the row's shade and the bar and keeps its own colour; in the bordered look it is in the band's colours. It is drawn from the same session view as the rest of the row, so it changes when the daemon sends a new view (the daemon limits how often); it has no timer.
- The line is not a row of its own for the keyboard: `Up`/`Down` skip it. For the mouse it is part of its row: hovering it hovers both rows, a click, a right click or the start of a drag on it acts on its row, a drop target counts it as part of its row, and a dragged row is dimmed with its line.
- With more rows than fit, scrolling keeps a row and its line in view together when there is room.

### Terminal rows

A panel with two or more terminals is followed, while its space is expanded, by one row per terminal in grid order; a panel with one terminal has none, and the rows come and go as terminals are added and closed. A terminal row starts with a muted tree glyph in column 3, under the panel's icon (`├`, or `└` for the last terminal), a space, the terminal's icon in the column of the panel names (from its own agent or program, two cells), a space and its label from column 8. The label is the terminal's title without its spinner and status glyphs (and OpenCode's `OC | `), else its program; a kept terminal that exited adds ` · exited <code>` (muted), and the label is cut before the note. The status slot at the right shows that terminal's own agent status, or the muted spinner while it runs a command. A terminal row has no number, count or unseen marker. Collapsing the space hides the rows.

The focused terminal of the active panel is drawn in the accent colour, bold; the band stays on the active panel's row, and in sidebar focus it goes to the selected row, which may be a terminal row. The terminal rows of a dragged panel are dimmed with it.

## Collapsed sidebar

The `«` chip at the left of the header (or the `collapse_sidebar` binding, `B` after the prefix) collapses the sidebar to a strip of 9 columns and the separator, which lists every terminal of the session as one entry: its status and a number. The panel area gets the columns the sidebar gives up, and the terminals are resized. The state is the client's own, like a hidden sidebar: other clients, and the state file, do not see it. `sidebar_collapsed = true` starts each client collapsed.

```text
         │   the padding row
    »    │   the expand chip (muted; the hover background under the pointer)
         │
   ⠹  1  │   claude: its agent's status mark, in the status colour
   ❯  2  │   zsh: no agent, so its program icon
   !  3  │   the focused terminal of the active panel: the band
 ────────│   a muted rule between two spaces
   ✎  4  │   dotfiles' only terminal (the space is folded, its terminal still shows)
         │
    +    │   the New chip
         │   the padding row
```

- One entry per terminal, in the sidebar's order: spaces in order, panels in order, terminals in grid order. Folded spaces count: collapsing shows every terminal. A panel with one terminal has one entry. A space with no terminals adds nothing, and no rule.
- Every line is centred in the strip's ten columns (its nine and the separator column, which the filled look shades with it). An entry is the mark (two cells: an image where images are on), a blank and the number, centred as wide as the longest number of the list so every mark is in one column: from column 3 for up to 9 entries, from column 2 for 10 or more (`1` to `999`). The mark is the terminal's agent status (spinner, `!`, `●`, `○`) in its status colour, else the muted spinner while it runs a command, else the terminal's program icon. The number is the entry's place in the list, counting entries only, not rules. A kept terminal that exited has its mark and number muted; the entries of a panel with unseen attention are bold. The numbers exist only here: a grid's [title rows](layout.md#title-rows) keep each terminal's place in its own panel.
- The focused terminal of the active panel has the band. In sidebar focus the band is on the selected entry, and the focused terminal is drawn in the accent colour, bold. Entries get the hover background under the pointer. The strip follows [the two looks](#the-sidebar-in-the-two-looks) like the full sidebar: in the filled look it and its separator column have the `panel` shade, the band is the `selected` shade, through the separator column, with `┃` in `accent` in column 0 and the entry's number bold, a hovered entry's `element` shade reaches the same edge, the rule and the chips are the worked-out grey, and the separator column is blank (it shows no line under the pointer, since it cannot be dragged); in the bordered look the band is the selection colours and the separator is `│`.
- With more entries than fit, the list scrolls to keep the focused terminal (or, in sidebar focus, the selection) in view, and the wheel scrolls it three rows a notch.
- The strip has the rows of the full sidebar: a padding row above the header and one under the bottom bar, the header on the second row, the entries from the fourth, and the `+` chip on the row before the last. Under 10 rows it has neither the bar nor the padding rows.
- The header has only the `»` chip (its icon in columns 4 and 5, the middle of the ten, with a column of clickable padding on each side), which expands the sidebar again at its previous width (clamped to the window). The bottom bar has only the `+` chip, in the same columns, which opens the [new-panel dialog](#the-new-button-and-the-new-panel-dialog) for the selected space, as the `New` chip does; there is no `Resume` chip (`Option+Space u` still opens the restore dialog).
- A click on an entry makes its panel and space active and focuses that terminal; a right click opens the terminal menu. A press on an entry never starts a drag, and a press on the separator does nothing while collapsed.
- The strip fits a window of at least 30 columns (9 + 1 + 20), so in a window of 30 to 40 columns the full sidebar does not fit: there the `»` chip and `collapse_sidebar` leave it collapsed and show `window too narrow to expand` in a [toast](keys.md#messages), and so does a config reload that sets `sidebar_collapsed = false` there. Under 30 columns the sidebar hides, and it comes back when the window grows. `collapse_sidebar` also shows a sidebar hidden with `toggle_sidebar`.
- In sidebar focus the selection moves over entries only (`Up`/`Down`), and `Enter`, `x`, `r`, `c`, `s`, `o` and `u` do what they do on a terminal row; `Left`/`h` and `Right`/`l` do nothing. Focus starts on the focused terminal of the active panel. Collapsing or expanding keeps the selection on the same terminal, or on its panel's or space's row once expanded.

## Sidebar focus

`Option+Space Tab` moves the keyboard into the sidebar, starting on the active panel; the [floating bar](keys.md#the-floating-bar) shows `SIDEBAR` and the hints. Keys no longer reach the terminal; the prefix still works (`Option+Space d` detaches).

| Keys                        | What they do                                                                                                     |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `Up` / `k`, `Down` / `j`    | Move the selection (reversed)                                                                                    |
| `Enter`                     | Focus the selected panel or terminal and return to it; on a space, fold or unfold it                             |
| `Left` / `h`, `Right` / `l` | Fold or unfold the selected row's space                                                                          |
| `s`                         | The [new-panel dialog](#the-new-button-and-the-new-panel-dialog) for the selected space (`no space` without one) |
| `c`, `o`                    | New panel with a shell in the selected space; a new space (the [directory picker](#the-directory-picker))        |
| `u`                         | The [restore dialog](agents.md#the-restore-dialog)                                                               |
| `r`, `x`                    | Rename the selected row, close it (with the confirmation)                                                        |
| `Esc`, `Tab`                | Return to the terminal                                                                                           |

On a terminal row, `Enter` makes its panel active and focuses that terminal, `r` renames its panel, `x` closes that terminal (`Close terminal <number>?`, at once for a kept terminal that exited), and `Left`/`Right`, `c` and `s` act on its space. `Up`/`Down` pass through terminal rows. When the selected terminal row disappears, the selection falls back to its panel's row, then its space's.

These keys are fixed in v1 and use the letters of the default bindings; `n`, `P` and `R`, their letters before, do nothing here. Entering the sidebar ends scroll mode.

## Mouse

A click on a panel row focuses that panel; on a terminal row it makes its panel (and space) active and focuses that terminal; on a space row it folds or unfolds it. A click is a press and a release on the same row: the press alone does nothing, and a release elsewhere (or after the pointer left the row for another one, which is a [drag](#reordering-spaces-and-panels)) does nothing. The wheel scrolls the list. Clicking the `+ New space` chip in the header does what `prefix o` does: the [directory picker](#the-directory-picker); it does nothing while an overlay is open, and while a dialog is open a press on it, outside the dialog, closes that dialog and does nothing else. Motion over the sidebar is never sent to a program, and the screen is redrawn only when the hovered row or chip changes; a click, an open dialog, overlay or menu, and the pointer leaving the sidebar end the hover, and a wheel scroll recomputes it. No sidebar key or click is needed first: the mouse works without sidebar focus.

### The New button and the new-panel dialog

Every way of asking for a new panel opens the same centred dialog, `New panel in <space>`: the `+ New` chip of the bottom bar (the `+` chip of the [collapsed sidebar](#collapsed-sidebar)) and `s` in sidebar focus for the **selected space** (in sidebar focus the selected row's space, or the selected panel's space; otherwise the active space), `prefix s` for the active space, and the `New panel` item of a space's [row menu](#row-menus) for that space. With no space each of them shows the toast `no space` instead. Space rows have no button of their own.

```text

      New panel in deck                                       esc

  ┃   ❯  Terminal                                               1
      ✻  Claude                                                 2
      ◇  OpenCode                                               3
      ✦  Antigravity                                            4

```

It is a list dialog like the [session picker](sessions.md#switching-sessions), `medium` sized: 60 columns (the window less 2 when that is narrower), centred, its top a quarter of the way down the window (higher when the window is too short for its 8 rows), with the title in bold in place of a search field, `esc` muted at the right, and no action band. The title's space name is cut with `…` when it does not fit. Its four rows each have their icon (two cells, then a space; an agent's in its own colour, an image where images are on and a glyph elsewhere), their name in the text colour and their digit right-aligned in muted text: `Terminal` (`❯`) 1, `Claude` (`✻`) 2, `OpenCode` (`◇`) 3 and `Antigravity` (`✦`) 4. The first row is selected when it opens; the selected row is the lighter one with the accent bar. The screen behind is darkened; a terminal that cannot show the shades gets the same cells inside a border, with the selected row reversed ([the two looks](config.md#the-two-looks)). Under 8 rows or 20 columns nothing of it is drawn and its keys still work.

| Keys / mouse                                  | What they do                                |
| --------------------------------------------- | ------------------------------------------- |
| `Up` / `k`, `Down` / `j`, `Ctrl+p` / `Ctrl+n` | Move the selection, around the ends         |
| `Enter`, `1` to `4`                           | Choose the selected row, or that row        |
| `Esc`, `q`                                    | Close the dialog                            |
| Hover, click on a row                         | Select the row, choose it                   |
| Click on `esc`, press outside                 | Close the dialog; the press goes no further |

The prefix key is ordinary while the dialog is open, the wheel and the pointer never reach what is under it, toasts show over it, and these keys are fixed. Choosing `Terminal` adds a new panel with a shell in the space's directory (like `prefix c` for that space; `prefix t` adds a terminal to the active panel instead); the others add a panel running the agent's [`command`](agents.md#starting-an-agent-in-a-new-panel). The new panel becomes active and focused, the sidebar expands its space if it was folded, and the keyboard leaves sidebar focus once the daemon has accepted the launch (a refusal leaves it where it was). A refusal, such as a program that is not in `PATH`, shows in an error [toast](keys.md#messages) for 4 seconds. When the space is closed meanwhile (by another client), the dialog closes with `space "<name>" was closed`.

### Row menus

A right click on a space or panel row opens a small menu at the pointer: a block with no title and no border, one blank row above and below its items, three columns of padding at each side and at least 20 columns wide, each item's name in the text colour and its digit right-aligned in muted text. It has the `element` background and no backdrop; the selected item has the `selected` background across the block and the accent bar in its first cell. A terminal that cannot show the shades gets the same cells on `overlay_bg` with a `border` line on the outer ring (the blank rows and the first and last columns) and the selected item reversed inside the side borders; a click hits the same item in both looks. The first item is selected; the row keeps its hover background while the menu is open, and the floating bar is not drawn (toasts still show). Its top-left corner is the pressed cell; near the right or bottom edge the block moves left or up to stay in the window. The sidebar never forwards the mouse, so these rows always open their menu.

```text
 ✻  Fix login bug        !
    needs perm
┃❯  api + test┃  Rename       1
  ├ ✻  Redesig   Close        2
  │    editing
```

| Row   | Items                                                                                                                                   |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------- |
| Panel | `Rename` (1), `Close` (2): the rename prompt and the close question of the sidebar keys `r` and `x`                                     |
| Space | `Rename` (1), `New panel` (2): the [new-panel dialog](#the-new-button-and-the-new-panel-dialog), `Close` (3): the close question of `x` |

Keys: `Up`/`k`, `Down`/`j`, `Ctrl+p`/`Ctrl+n` move (stopping at the ends), `Enter` or a digit chooses, `Esc`/`q` close, hover moves the selection and a click on an item (anywhere across its row) chooses it. A press anywhere else closes the menu and goes no further (a right press elsewhere does not open another menu). The prefix key is ordinary while it is open, the wheel does nothing, and the keys are fixed. A dialog opened from an item replaces the menu. When the panel or space is closed meanwhile, the menu closes with `panel "<name>" was closed` or `space "<name>" was closed`. The header and its chips, the bottom bar, blank rows, `no panels` and the separator open no menu. A right click on a terminal row opens the [terminal menu](layout.md#the-terminal-menu) for that terminal, whichever panel it is in: its items act on that terminal and its panel, and `New terminal` makes the panel active and adds the terminal to it. The menu keeps the hover background of the sidebar row it was opened from; a menu opened on a terminal in the grid lights no sidebar row.

### Reordering spaces and panels

Press a space row or a panel row and move the pointer to another row of the list to drag it. A space moves with its panels, among the session's spaces; a panel moves inside its own space and never into another. While you drag, the list stays still: the dragged row stays in its place, dimmed (all its text `muted`, no band, not bold), and the row of the item whose place it will take, the target, gets a `➤` (the Nerd Font caret in the Nerd and Image tiers; `accent`, bold) and a space in its first two columns, with its whole content shifted two columns to the right (names are cut with `…` as usual and counts stay inside the sidebar); the row otherwise keeps its look, the band included (the caret and its space are drawn outside the band, which starts after them) (a space's target is its own row, not its panels). Over its own place nothing is highlighted, there is no hover, and the floating bar shows `MOVE` with `esc cancel`. The target is the place of the row under the pointer, read on the daemon's rows so the list does not jump under the pointer: for a space, the space whose row or block the pointer is on; for a panel, the panel row it is on, or the first or last panel of its space when the pointer is above or below them. Blank rows and `no panels` count as the space above. On the header, the bottom bar, the padding rows or in the panel area the last target is kept; on the rows above the list (the padding row, the header row and the blank row under it) or on the last row of the list, the list scrolls one row per motion event (up on the rows above the list, down on its last row).

The release drops: the list shows the new order at once and the daemon moves the item, every attached client sees the new order, `prefix 1`..`9`, `prefix n`/`p` and `Up`/`Down` in sidebar focus follow it, and it is saved. Releasing on the item's own place sends nothing; releasing over the panel area, `Esc`, closing the dragged item from another client, a window that loses focus or becomes too small, an overlay or a config reload that hides the sidebar cancel it with nothing sent. Any other key cancels the drag and then acts as usual. A terminal row cannot be dragged: moving the pointer from it to another row drops the press, and nothing happens on the release. A dragged panel carries its terminal rows (dimmed with it), and over a terminal row the target is its panel (a space drag's target is the terminal row's space). The press, the motion and the release are never sent to a program. The active space and panel, folded spaces and the selection stay as they are.

### Resizing the sidebar

Drag the separator column (the column between the sidebar and the panels: a `│` in the bordered look; in the filled look a blank column of the sidebar's shade that shows a muted `│` while the pointer is on it) to make the sidebar wider or narrower; the terminals follow, because the panel area is the rest of the window. While you drag, the separator is drawn `┃` in the accent colour and the floating bar shows `SIDEBAR <width>`. The width stays between 20 and 60 columns and leaves the panel area at least 20 columns (in a 60-column window the sidebar stops at 39). The press and the drag are never sent to a program, and the terminals' ratios are kept. A press on the separator while the sidebar is hidden does nothing, and neither does one under an overlay; under a prompt or a confirmation it only closes that dialog.

The dragged width belongs to this client: it is kept across `toggle_sidebar` and session switches, is not saved to `config.toml`, and is lost when the client exits. Editing `sidebar_width` in `config.toml` replaces it; any other config edit leaves it.

## Prompts

Rename and new-space questions, and the questions before closing something, are dialogs over everything else: a block 60 columns wide (the window's width minus 2 when it is narrower), centred, with its top a quarter of the way down the window (moved up when the window is too short for that). Its second row has the title in bold at the left and a muted `esc` at the right; the text starts four columns in from each side.

```text

    Rename panel                                     esc

      api + tests▏

                                                   Save

```

- **The look.** In the [filled look](config.md#the-two-looks) the dialog is a block of the `panel` shade with no border, and everything else on the screen is darkened while it is open: every colour outside the dialog is multiplied by 105/255 and rounded to the nearest value (black at 59% over it, as in OpenCode: a `#1e1e2e` background shows as `#0c0c13`), the sidebar's icons included; images a program placed in a terminal stay as they are. In the bordered look the same rows are drawn on `overlay_bg` with a `border` line on the dialog's outer ring, and nothing is darkened.
- **A one-line input** (`Rename panel`, `Rename space`, `Rename session`, `New session`) has a field and one button, `Save`. The field is a row of the `element` shade (underlined on the default background in the bordered look) with the cursor as a reversed cell; a long value scrolls inside it and never widens the dialog. Its keys: `Left`, `Right`, `Home`, `End`, `Backspace`, `Delete`, `Ctrl+u` to clear, `Ctrl+w` to delete the word before the cursor, `Enter` to save, `Esc` to cancel. Pasted text is inserted with its newlines dropped. The prefix key is ordinary there and inserts nothing.
- **A confirmation** (`Close terminal`, `Close panel`, `Close space`) has the question in muted text, wrapped when it is long, and the buttons `Cancel` and `Close` at the right. The active button is filled with the `accent` colour, its label in whichever of the terminal's background and text colours contrasts more with it (reversed in the bordered look); the other is muted. The fill is written as an RGB colour, never as a palette number: an `accent` that is a palette colour (the default, blue) is the blue your terminal told deck, or the standard `#0000ee` when it told none, so the label always reads on it. `Close` is active when the dialog opens. `Left`, `Right`, `Tab` and `Shift+Tab` move the active button and `Enter` presses it; `y` confirms and `n` or `Esc` cancels whichever is active; other keys do nothing. `Enter` does nothing for the first 300 ms after a confirmation opens, and a held key's repeats never press a button (in a one-line input too), so the `Enter` that chose `Close` in a menu cannot also confirm it; `y` and a click work at once.
- **The mouse.** A click on a button presses it, the pointer on a button makes it the active one, and a click on `esc` closes the dialog like `Esc`. A press anywhere outside the dialog closes it like `Esc` and does nothing else: it selects nothing, focuses nothing and reaches no program. The wheel does nothing.
- The terminal's cursor is hidden while a dialog is open. A dialog is drawn whenever the window has 20 columns and 7 rows: a question or a message that wraps to more rows than the window has for it is cut to those rows, the last one ending in `…`. A smaller window draws nothing of the dialog and darkens nothing; its keys still work.

When the daemon refuses a name (empty, too long, a duplicate), the reason shows in the `error` colour for 4 seconds on the row under the field, wrapped to the dialog's width (the dialog grows by the rows it needs), and the prompt reopens with what you typed. Any other message of deck's own that comes while a one-line input is open shows on that row too, in the `warning` colour. A notice from the daemon, and any message while a confirmation is open, is a [toast](keys.md#messages) at the top right, over the dialog's backdrop and not darkened. When the one-line input has no row for the message (a window of 7 rows) or is not drawn at all, the message is a toast too, over the dialog. When the panel or space a prompt or confirmation is about is closed meanwhile, by another client or because its process exited, the dialog closes with `panel "<name>" was closed` (or `space ...`).

## The directory picker

`prefix o`, `o` in sidebar focus and the `+ New space` chip open the directory picker, laid out as [yazi](https://yazi-rs.github.io) is: the parent folder, the current folder with the highlight, and the folders inside the highlighted one, side by side. It opens with the directory deck was started in highlighted in its parent, so `Enter` at once makes the space there.

```text

      New space                                                                                esc

        ~/Projects/deck                                                                      4/9

      ▪  Applications              ▪  analytics-site                ±    ▪  crates
      ▪  Desktop                   ▪  backend                       ±    ▪  docs
      ▪  Documents               ┃ ▫  deck                          ±    ▪  packaging
      ▫  Projects                  ▪  landing-page                       ▪  target


      create space enter     open →   up ←   filter /   type a path tab   recent ctrl+r   hidden .

```

- **Rows.** A row is the folder icon (two cells), a space and the name, cut with `…`. The highlighted folder and, in the parent column, the folder you are in have the open folder icon; the others the closed one, muted. A folder that is a git repository (it holds an entry named `.git`) has a small git mark, muted, at the right end of its row. The highlighted row is the selected row with the accent bar; the parent's row of the current folder has the `element` shade, with no bar. The icons are fixed, in [three forms](config.md#icons): `▪` and `▫` closed and open, `±` the git mark, as Unicode glyphs.
- **The path row**, on the `element` shade, shows the current folder's path in muted text (`~` for your home directory, cut from the left with `…` when long), then the highlighted folder's name in bold, and at the right `<position>/<count>` of the current column.
- **Listing.** Folders only, symbolic links to folders included, sorted by name ignoring case. Names starting with `.` are left out until `.` shows them; the folder you are in and the highlighted one show even then (deck started in a hidden folder opens with it highlighted). A column shows `loading…` (muted) while its folder is read, `cannot read` (warning) when it cannot be, and `no folders` (muted) when it has none. A column lists at most 2,000 folders and ends in a muted `…` when there are more. Each column scrolls on its own to keep its marked row in view.
- **Reads.** Folders are read off the keyboard's path, each on a short-lived thread of its own, at most four at a time, so a folder on a mount that hangs holds back only its own column and no key ever waits. The inside column's folder is read once the highlight has rested on a row for 100 ms. On macOS the first read under Desktop, Documents or Downloads (the git mark's check included) can make the system ask whether your terminal app may use that folder, as it does for any file manager in a terminal; a refused folder shows `cannot read`, and a refused git check shows no mark.
- **Keys** (fixed): `Up` / `k`, `Down` / `j` move the highlight, stopping at the ends; `Right` / `l` goes into the highlighted folder, with its first folder highlighted; `Left` / `h` / `Backspace` goes up, with the folder you left highlighted; `g g` / `Home` and `G` / `End` the first and last folder; `PageUp` / `PageDown` move by a page; `Enter` makes the space; `.` shows or hides the folders whose names start with `.`; `Esc` / `q` close (`Esc` clears a filter first). Pasted text goes to the filter or the typed path while one is typed, and does nothing otherwise.
- **Filter.** `/` puts `filter: <text>` with a cursor at the right of the path row, before the counter; the current column shows only the folders whose names contain the text, ignoring case, and the highlight goes to the first (`no match`, muted, when none does). While it is typed, letters go to it and only the arrows move (`Right` and `Left` go in and up). `Enter` keeps the filter and returns to browsing; `Esc` clears it; going into or out of a folder clears it.
- **Typing a path.** `Tab` turns the path row into an input holding the current folder's path with a trailing `/`. The current column shows the folders of the typed path's last complete folder whose names start with its last segment (ignoring case; `.`-folders when the segment starts with `.`), and the parent column that folder's parent; nothing is highlighted. `Tab` completes the last segment: to a folder's whole name and a `/` when one folder matches, else to the longest start the matching ones share. `Enter` makes the space in the typed directory, `/` itself included: `~` is your home directory and a relative path is against the folder the picker showed. Whether it is a directory is known from the listings already read, else read off the keyboard's path first; a path that is not one (a file, a missing or unreadable folder) shows `not a directory` in the error colour at the right of the path row for 4 seconds or until the text changes, and the text stays. `Esc` returns to browsing where it was. The band while typing: `create space enter`, then `complete tab`, `browse esc`.
- **Recent directories.** `Ctrl+r` asks the daemon for the roots of the last spaces made (by any client, `deck new-space` or a new session; at most 20, most recent first, no repeats, kept across a restart and an upgrade) and lists them in the current column as full paths (`~` for your home directory, cut from the left with `…`), with `loading…` until the answer and `no recent directories` with none; a directory that is gone is left out. The path row says `Recent`, with the counter. The parent column is empty and the inside column shows the highlighted one's folders; a git mark shows once a directory's folders are read. `Enter` makes the space there, `Right` goes into it and browses there, and `Ctrl+r`, `Left` or `Esc` return to browsing where it was.
- **Mouse.** A click on a row of the current column highlights it, and a click on the highlighted row goes into it; a click on a row of the parent column goes up and highlights that folder; a click on a row of the inside column goes into the highlighted folder and highlights that row. The wheel scrolls the column under the pointer. The band's actions and `esc` are clickable; a press outside closes the picker and does nothing else.
- **The space** gets the folder's name (`~` for your home directory); when a space of the session already has it, ` 2`, ` 3`, … is added until it is free. Rename it afterwards with `prefix R`. The picker closes at once; the new space and its first panel become active. A refusal from the daemon (the folder is gone, say) is an error [toast](keys.md#messages). `/` itself is reached by typing it.
- **Size.** The picker is 100 columns wide (the window less 4 when that is narrower), centred, with 14 list rows (fewer in a window under 27 rows, at least 3), its top a third of the free height down. Under 70 window columns the parent column is left out, and under 50 only the current column shows. The screen behind is darkened; a terminal that cannot show the shades gets the same rows inside a border, the path row (the filter and the typed path with it) underlined, the highlighted row reversed and the parent's row of the current folder bold ([the two looks](config.md#the-two-looks)). In a window too small for it (under 24 columns or 12 rows) nothing of it is drawn and its keys still work.

## Help

`Option+Space ?` opens the [command palette](keys.md#command-palette): every action you can bind, grouped (Suggested, then Session, Panels, Spaces, Terminal, Sidebar), each with its keys as `[keys]` sets them, and scroll mode's keys last. Typing filters it, `Enter` or a click runs the selected action as its key would, and `Esc` clears the filter, then closes it.

## Configuration

```toml
sidebar = true # false hides it until toggled
sidebar_width = 28 # 20 to 60
sidebar_collapsed = false # true starts each client with the sidebar collapsed
sidebar_space_gap = 1 # 0 to 3 blank rows between spaces
```

A width outside 20 to 60 is an error naming `sidebar_width`. `sidebar_space_gap` puts that many blank rows between two spaces (after the previous space's last panel or its `no panels`), none before the first or after the last; the default is one row, and `0` puts the spaces right under one another. A blank row draws only the sidebar background: it has no hover, no click and no context menu, `Up`/`Down` skip it, and it counts as a row for scrolling. A value outside 0 to 3 is an error naming `sidebar_space_gap`. Editing it reloads every attached client.
