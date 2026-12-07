# Keys

Keys go to the focused terminal, except the prefix and what follows it.

## The prefix

The default prefix is `Option+Space` (`M-Space`; shown as `⌥Space` on macOS). Press it, then a binding's key:

- While the prefix is armed, the [floating bar](#the-floating-bar) shows `PREFIX` with `esc cancel  ? commands` (`?` is the first key bound to `help`, which opens the [command palette](#command-palette)).
- A bound key runs its action and disarms.
- `Esc` disarms without doing anything.
- An unbound key disarms and shows `no binding for <key>` in a [toast](#messages) for 2 seconds; nothing reaches the terminal.
- Pressing the prefix twice sends the key as it arrived to the terminal (`ESC` and a space for `Option+Space`).

On macOS:

- Option must act as Alt in your terminal (iTerm2: Profiles > Keys > Left Option key: Esc+; Terminal.app: Use Option as Meta key). When it does not, the terminal sends a non-breaking space for `Option+Space`, and deck accepts that as the prefix too (only for `M-Space`). Pressed twice, it sends the non-breaking space.
- Launchers such as Raycast and Alfred may claim `Option+Space` before the terminal sees it: change the launcher's shortcut or set `prefix` here.
- `Ctrl+Space` is not the default because macOS reserves it for switching input sources.

**The kitty keyboard protocol.** A program that asks for it (Claude Code, Neovim and other editors push flags such as `CSI > 1 u`) gets it inside deck, whatever your terminal: `Shift+Enter`, `Ctrl+Enter`, `Ctrl+Tab`, `Ctrl+Backspace`, `Ctrl+I` versus `Tab`, key releases when it asks for them, and every key with every modifier, as in Ghostty or kitty. Keys that your terminal cannot tell apart still arrive as one key, so `Shift+Enter` and similar keys need an outer terminal with the protocol (Ghostty, kitty, WezTerm, iTerm2, foot, Alacritty); in any other terminal they reach the program as plain `Enter`. deck asks your terminal at start-up whether it has the protocol, turns it on while the focused terminal's program uses it, and turns it off when focus moves to another terminal, when a dialog or menu opens, and when deck exits. Limits: a program that asks for every key as an escape code (flag 8) gets no presses or releases of modifier keys on their own, the base-layout key and the lock modifiers (Caps Lock, Num Lock) are not sent, and a shifted symbol loses its base key (`Shift+1` is `CSI 33u`). Key bindings ignore Hyper and Meta but not Super. The prefix key works the same either way, and pressed twice it sends the key to the program in the program's encoding.

## The floating bar

No row of the window is reserved. A one-row floating bar shows over the last row of the panel area, centered, only while one of these modes is on, with the first that applies picking the name:

| State                                                   | Name          | Then                                                                             |
| ------------------------------------------------------- | ------------- | -------------------------------------------------------------------------------- |
| Dragging the sidebar separator                          | `SIDEBAR <w>` | nothing                                                                          |
| Dragging a space or panel row                           | `MOVE`        | `esc cancel`                                                                     |
| The prefix is armed                                     | `PREFIX`      | `esc cancel  ? commands` (`?` is the first key of `help`; left out when unbound) |
| A resize repeat, or a drag of a gap column or a gap row | `RESIZE`      | the repeat: `H J K L resize  = reset`; a drag: nothing                           |
| Scroll mode                                             | `SCROLL`      | `offset/history` when scrolled back, then `q exit  v select  / search  y copy`   |
| Scroll mode with a selection                            | `SELECT`      | the selection's size (`3 lines`), then `y copy  o other end  Esc clear`          |
| The search prompt is open (`/` or `?`)                  | none          | the query and its cursor, in place of everything else                            |
| Sidebar focus                                           | `SIDEBAR`     | the sidebar hints                                                                |

The bar shows modes only: a message never shows in it and never opens it (see [Messages](#messages)). It is two blank columns, the mode's name, two columns, the hints two columns apart, and two blank columns; hints that do not fit are cut with `…`. Each hint is its key in bold in the text colour and its label `muted`. Scroll mode's position and the selection's size are `muted` and come first, two columns after the name (`SCROLL  120/3400  q exit`). The search prompt is `/` or `?` in `muted`, then the query in the text colour and its cursor, in a bar at least 30 columns wide.

In the [filled look](config.md#the-two-looks) the bar has the `element` shade and the mode's name is bold in `accent`, with no fill. In the bordered look the same cells are on `status_bg`: the name is in the `warning` role, reversed through the column on each of its sides, and the keys are in `status_fg`.

The bar is not drawn in a window too small for deck, or while a dialog, the command palette, the session picker, the new-panel dialog, a right-click menu or the restore dialog is open. It covers the terminal's cells while it shows; the cursor is hidden under it, and a press on it reaches no program.

## Messages

Every message deck shows (`no binding for z`, `Copied 3 lines`, a refusal from the daemon, a daemon notice such as a config error) is a toast at the top right of the window, never in the floating bar. A toast is a block whose top is on the window's second row and whose right edge is two columns from the window's: a `┃` in its level's colour in its first and last columns, a blank row, the text in the text colour two columns in from each bar, and a blank row. It is as wide as its text needs, at most 60 columns and at most the window's width less 6; longer text wraps at spaces (a word wider than a row is broken, and wide characters count their two columns) to at most 4 rows, the last one ending in `…` when text is cut. In the filled look it has the `element` shade; in the bordered look the same cells are on `overlay_bg`.

| Level     | Bars      | What                                               | Shows for |
| --------- | --------- | -------------------------------------------------- | --------- |
| `info`    | `accent`  | A message of deck's own; an `info` notice          | 2 s       |
| `warning` | `warning` | A `warning` notice                                 | 4 s       |
| `error`   | `error`   | A refusal from the daemon, or an error of deck's   | 4 s       |
| `error`   | `error`   | An `error` notice (a config error, a lost program) | 6 s       |

- Up to three toasts show, one under the other in the order they came, with no row between them. More wait their turn. A notice's time starts when it is first drawn, so one that waits never goes unseen: in a window with too few rows for all three, the lower ones are not drawn and wait too, until those above them are gone; the first one always is drawn, with fewer rows of text if it must.
- A message of deck's own never waits, and its time starts at once. It takes the place of deck's message that is there; with none there it goes under the toasts that show, or, when three show, into the third place, and the notice that was there waits again for its whole time.
- Each notice from the daemon has a toast of its own. One that repeats a notice that is there (the same level and text) adds no toast: that one's time starts again. deck keeps at most 20 messages; past that the oldest waiting notice is dropped (`daemon.log` has them all).
- A click on a toast (any button) dismisses it and reaches nothing under it: no program, no dialog, no menu. Pointer motion and the wheel over a toast reach nothing under it either: no program hears them, no terminal scrolls, and the sidebar shows no hover and no tooltip under a toast. A selection or a drag that started elsewhere goes on across a toast. Toasts take no keys.
- Toasts are drawn over everything, a dialog and its darkened backdrop included, and are never darkened. The cursor is hidden under one. A window too small for deck draws none.
- While a [one-line input](sidebar.md#prompts) is open, deck's own message (the refusal of what the input sent) shows in that dialog, under its field; when the dialog has no row for it or is not drawn, it is a toast.

## Bindings

Pressed after the prefix.

| Action                 | Default     | What it does                                                                                                                                                   |
| ---------------------- | ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `detach`               | `d`         | Detach from the session ([sessions](sessions.md))                                                                                                              |
| `sessions`             | `S`         | Open the session picker ([sessions](sessions.md#switching-sessions))                                                                                           |
| `rename_session`       | unbound     | Rename the session you are in                                                                                                                                  |
| `restore`              | `u`         | Open the [restore dialog](agents.md#the-restore-dialog): resume an agent session in a new panel                                                                |
| `scroll`               | `v`         | View the history: enter [scroll mode](#scroll-mode) for the focused terminal                                                                                   |
| `new_terminal`         | `t`         | New terminal in the active panel ([layout](layout.md))                                                                                                         |
| `close_terminal`       | `x`         | Close the focused terminal, after a confirmation                                                                                                               |
| `focus_left`           | `Left` `h`  | Focus the terminal on the left                                                                                                                                 |
| `focus_right`          | `Right` `l` | Focus the terminal on the right                                                                                                                                |
| `focus_up`             | `Up` `k`    | Focus the terminal above                                                                                                                                       |
| `focus_down`           | `Down` `j`  | Focus the terminal below                                                                                                                                       |
| `resize_left`          | `H`         | Resize the focused terminal to the left ([layout](layout.md#resizing))                                                                                         |
| `resize_right`         | `L`         | Resize the focused terminal to the right                                                                                                                       |
| `resize_up`            | `K`         | Resize the focused terminal upward                                                                                                                             |
| `resize_down`          | `J`         | Resize the focused terminal downward                                                                                                                           |
| `reset_layout`         | `=`         | Reset the panel's terminal sizes                                                                                                                               |
| `new_panel`            | `c`         | New panel in the active space ([sidebar](sidebar.md))                                                                                                          |
| `next_panel`           | `n`         | Focus the next panel                                                                                                                                           |
| `prev_panel`           | `p`         | Focus the previous panel                                                                                                                                       |
| `panel_1`..`panel_9`   | `1`..`9`    | Focus the N-th panel of the active space                                                                                                                       |
| `rename_panel`         | `r`         | Rename the active panel                                                                                                                                        |
| `close_panel`          | `X`         | Close the active panel, after a confirmation                                                                                                                   |
| `new_space`            | `o`         | Open a folder as a new space: the [directory picker](#directory-picker)                                                                                        |
| `new_menu`             | `s`         | New session: the new-panel dialog for the active space, shell or agent; `no space` without one ([sidebar](sidebar.md#the-new-button-and-the-new-panel-dialog)) |
| `rename_space`         | `R`         | Rename the active space                                                                                                                                        |
| `close_space`          | unbound     | Close the active space, after a confirmation                                                                                                                   |
| `toggle_sidebar`       | `b`         | Show or hide the sidebar                                                                                                                                       |
| `collapse_sidebar`     | `B`         | Collapse or expand the sidebar ([collapsed sidebar](sidebar.md#collapsed-sidebar))                                                                             |
| `focus_sidebar`        | `Tab`       | Move the keyboard into the sidebar                                                                                                                             |
| `next_attention`       | `a`         | Jump to the next agent that needs you ([agents](agents.md#attention))                                                                                          |
| `toggle_agent_sidebar` | `i`         | Show or hide the agent column of the focused terminal ([agent sidebar](agent-sidebar.md)); `no agent in this terminal` without an agent with deck's hooks      |
| `help`                 | `?`         | Show the commands: the [command palette](#command-palette)                                                                                                     |

A key you set replaces the same key on any other action's default keys, with a warning (`key "c" of toggle_sidebar replaces new_panel's`). When you set two actions to one key, that is an error naming both actions and the key (`deck config check` shows it, and a running deck keeps the previous config). `detach = []` unbinds an action; the command palette lists it with no key, and it still runs from there.

### Keys that changed

The default keys are the letters of what they do: `s` a new session (the new-panel dialog), `t` a new terminal, `r` rename. These defaults changed; `[keys]` brings any old one back (the old key of an action that now has another one's key replaces it there, with the usual warning):

| Action             | Was     | Is      | The old key back        |
| ------------------ | ------- | ------- | ----------------------- |
| `new_menu`         | `N`     | `s`     | `new_menu = "N"`        |
| `sessions`         | `s`     | `S`     | `sessions = "s"`        |
| `rename_panel`     | `,`     | `r`     | `rename_panel = ","`    |
| `rename_space`     | `.`     | `R`     | `rename_space = "."`    |
| `restore`          | `R`     | `u`     | `restore = "R"`         |
| `new_space`        | `P`     | `o`     | `new_space = "P"`       |
| `scroll`           | `[`     | `v`     | `scroll = "["`          |
| `collapse_sidebar` | unbound | `B`     | `collapse_sidebar = []` |
| `rename_session`   | `$`     | unbound | `rename_session = "$"`  |
| `close_space`      | `Q`     | unbound | `close_space = "Q"`     |

In [sidebar focus](sidebar.md#sidebar-focus) the same letters changed: `s` the new-panel dialog (was `n`), `o` a new space (was `P`), `u` the restore dialog (was `R`). Those keys are fixed. Inside scroll mode `v` starts a selection, so `prefix v` `v` selects.

## Command palette

`Option+Space ?` (the `help` action) opens the command palette, a list dialog like the [session picker](sessions.md#switching-sessions): a search field, `Search commands`, and every action you can bind, each with its keys at the right in muted text, as `[keys]` sets them (the prefix, then the key; several keys joined with `/`).

```text

      Search commands                                      esc

      Suggested
  ┃   New session: terminal or agent                  ⌥Space s
      Switch, create or kill sessions                 ⌥Space S
      Resume an agent session                         ⌥Space u

      Session
      Detach from the session                         ⌥Space d
      …

```

- **Groups**, in order: `Suggested` (the new-panel dialog, the session picker and the restore dialog, which are also in their own groups), then `Session`, `Panels`, `Spaces`, `Terminal` and `Sidebar`, each with its actions in the order of the table above, one row per action. `panel_1` to `panel_9` are one row, `Focus panel N` with `1-9`, in muted text like a fixed key: it runs nothing. Last comes `Scroll mode`, the [keys of scroll mode](#scroll-mode), muted; they are fixed and run nothing, and they are left out while `scroll` has no key.
- **Filter**: typing filters the list; every word must be in an action's text or its key without the prefix, ignoring case (`ren` finds the three renames, `tab` finds `Move focus into the sidebar`). While a filter is set `Suggested` is hidden and a group with nothing left is left out; with nothing at all the list says `No commands`.
- **Running**: `Enter`, or a click on a row, closes the palette and runs the selected action exactly as its key after the prefix would: a dialog it opens opens, a toast it shows shows (`no space` for the new-panel dialog without a space). An action with no key runs too.
- **Keys**: `Up` / `Down`, `Ctrl+p` / `Ctrl+n` move over the rows that run an action, around the ends; `PageUp` / `PageDown`, `Home` / `End` move by a page or to an end. The muted rows are skipped; on the last row the list scrolls to its end, so scroll mode's keys show, and `Home` scrolls back to the top. Every other key edits the filter, `?`, `j`, `k`, `q` and the prefix key included. `Esc` clears the filter, then closes. These keys are fixed.
- **Mouse**: the pointer on a row selects it; a click on a heading selects its group's first row; the wheel scrolls the list; a click on `esc` and a press outside close the palette, and the press does nothing else.
- **Size**: 60 columns wide (the window less 2 when that is narrower), centred, its top a quarter of the way down the window, as long as its list and ending at least two rows above the window's last one; a longer list scrolls with the selection. A dialog whose list without its filter would be taller than the room a quarter of the way down leaves (as much under it as above) is vertically centred at that height instead; a filter then shrinks it from the bottom without moving its top. The screen behind is darkened; a terminal that cannot show the shades gets the same cells inside a border, with the selected row reversed ([the two looks](config.md#the-two-looks)). In a window too small for it nothing of it is drawn and its keys still work.

## Directory picker

`Option+Space o` (or `o` in sidebar focus, or the `+ New space` chip) opens the [directory picker](sidebar.md#the-directory-picker) of a new space. Its keys are fixed, and the prefix key does nothing there:

| Keys                          | What they do                                                    |
| ----------------------------- | --------------------------------------------------------------- |
| `Up` / `k`, `Down` / `j`      | Move the highlight, stopping at the ends                        |
| `Right` / `l`                 | Go into the highlighted folder (its first folder highlighted)   |
| `Left` / `h`, `Backspace`     | Go up: the parent becomes current, with this folder highlighted |
| `g` `g` / `Home`, `G` / `End` | First and last folder                                           |
| `PageUp`, `PageDown`          | Move by a page                                                  |
| `Enter`                       | Create the space in the highlighted folder                      |
| `.`                           | Show or hide folders whose names start with `.`                 |
| `/`                           | Filter the current column                                       |
| `Tab`                         | Type a path                                                     |
| `Ctrl+r`                      | List the recent directories                                     |
| `Esc`, `q`                    | Close; `Esc` clears a filter first                              |

While the filter is typed, letters, `Backspace`, `Home`, `End`, `Ctrl+u` and `Ctrl+w` edit it, `Up`, `Down`, `PageUp` and `PageDown` move, `Right` and `Left` go in and up (clearing it), `Enter` keeps it and `Esc` clears it.

While a path is typed, the keys edit it as in any input (`Left`, `Right`, `Home`, `End`, `Backspace`, `Delete`, `Ctrl+u`, `Ctrl+w`), `Tab` completes it, `Enter` creates the space there and `Esc` returns to browsing.

In the recent list, the moving keys and `Enter` work as above, `Right` / `l` goes into the highlighted directory, and `Ctrl+r`, `Left` / `h` and `Esc` return to browsing.

A held `Enter`'s repeats create nothing. Other keys with `Ctrl` or `Alt` do nothing.

## Restore dialog

`Option+Space u` (or `u` in sidebar focus, or the `Resume` button) opens the [restore dialog](agents.md#the-restore-dialog). Its keys are fixed, and the prefix key is ordinary text there:

| Keys                                  | What they do                                                                              |
| ------------------------------------- | ----------------------------------------------------------------------------------------- |
| `Tab` / `Shift+Tab`                   | Move to the first session of the next or the previous agent that has one, around the ends |
| `Up` / `Down`, `Ctrl+p` / `Ctrl+n`    | Move between the sessions of every agent, around the ends                                 |
| `PageUp` / `PageDown`, `Home` / `End` | Move by a page, to the first or the last session                                          |
| Printable keys, `Backspace`, `Delete` | Edit the filter, which applies to every agent                                             |
| `Left` / `Right`, `Ctrl+u`, `Ctrl+w`  | Move in the filter; `Ctrl+u` clears it, `Ctrl+w` deletes the word before the cursor       |
| `Enter`                               | Resume the selected session in a new panel                                                |
| `Esc`                                 | Clear the filter; with an empty filter, close the dialog                                  |

`Left` and `Right` no longer move between agents. The [session picker](sessions.md#switching-sessions) has the same keys for its list and its search field.

## Scroll mode

`Option+Space v` (view the history) scrolls back through the focused terminal's history. The floating bar shows `SCROLL` with the hints `q exit  v select  / search  y copy`, and `offset/history` follows the name, muted: how many lines the terminal is scrolled back out of how many it holds.

A **copy cursor** (a cell in the theme's `accent` colour) starts on the terminal's own cursor and moves with the vi keys below. When it moves past the top or bottom of the screen, the view scrolls by the rows it crossed.

| Keys                                       | What they do                                                                      |
| ------------------------------------------ | --------------------------------------------------------------------------------- |
| `h` `j` `k` `l`, the arrows                | Move the cursor; `k` and `j` scroll one line at the top and bottom edge           |
| `w` `b` `e`                                | Next word, previous word, end of the word (a word is what a double-click selects) |
| `0` `^` `$`                                | Start of the line, first non-blank, last non-blank                                |
| `H` `M` `L`                                | Top, middle and bottom of the screen                                              |
| `g` / `Home`, `G` / `End`                  | The top of the history, the bottom                                                |
| `PageUp` / `Ctrl+b`, `PageDown` / `Ctrl+f` | One page up or down, the cursor staying on its screen row                         |
| `Ctrl+u`, `Ctrl+d`                         | Half a page up or down, the cursor staying on its screen row                      |
| `q`                                        | Leave scroll mode, back at the bottom                                             |
| `Esc`                                      | Clear the selection; else clear the search highlights; else leave scroll mode     |

### Copy

| Keys         | What they do                                                                                                               |
| ------------ | -------------------------------------------------------------------------------------------------------------------------- |
| `v`, `V`     | Start a selection of characters or of whole lines at the cursor; the same key again clears it, the other switches the kind |
| `o`          | Move the cursor to the other end of the selection                                                                          |
| `y`, `Enter` | Copy the selection to your clipboard (OSC 52) and clear it; `y` without a selection copies the cursor's line               |

A selection can span any number of screens: it is kept by row, not by screen position, and a [toast](#messages) says `Copied 31 lines`. Each row's trailing blanks are dropped and rows are joined with newlines, except where a row continues on the next one because the program's line wrapped. The text is cut at 8 MiB (`Copied the first 8 MiB`).

### Search

| Keys    | What they do                                                                                        |
| ------- | --------------------------------------------------------------------------------------------------- |
| `/`     | Search down, toward newer rows: opens the query prompt in the floating bar (`/error█`)              |
| `?`     | Search up, toward older rows (`?error█`)                                                            |
| `Enter` | Search from the copy cursor; an empty query repeats the last one, in the direction of the key typed |
| `Esc`   | Close the prompt without searching; scroll mode stays                                               |
| `n`     | The next match in the direction of the last search                                                  |
| `N`     | The next match in the other direction                                                               |

The prompt edits like deck's other prompts (`Backspace`, `Delete`, `Left`, `Right`, `Home`, `End`, `Ctrl+u` for the whole text, `Ctrl+w` for the word before the cursor; a paste goes into it) and takes every key, the prefix included. The query is plain text, searched in the terminal's whole history and screen, a row at a time: a match does not span two rows, soft-wrapped ones included. The search is smart case: a query in lower case ignores case, one with a capital letter matches exactly. The first match after the copy cursor (before it, for `?` and `N` after `?`) is found; the copy cursor moves to its start and the view scrolls to it, unless it is on screen already. Past the last match the search wraps around, and a [toast](#messages) says `Search wrapped`; when there is no match it says `Not found: <query>`. `v` after a search selects from the match's start, and a selection started before a search extends to the match, so `v`, `e`, `y` after a search copies the matched word.

While a search is active, every occurrence on screen is drawn with the `search_match_fg` and `search_match_bg` roles (default black on yellow) and the match the last search found with `search_current_fg` and `search_current_bg` (default black on bright yellow, bold); a selection's colours win over both ([config](config.md#search-colours)). The highlights stay until scroll mode ends, or `Esc` clears them when no selection is on.

- No key reaches the terminal in scroll mode, and pastes are dropped, except into the search prompt. Other keys do nothing. Reaching the bottom does not leave the mode.
- `w`, `b` and `e` stop at the edge of the screen: from the last word on screen they move the cursor to the next row's first cell and scroll, and the next press continues from there.
- `k`, `j` and the arrows used to scroll at once; they now move the cursor and scroll at the edge. `Ctrl+u`, `Ctrl+d`, `Ctrl+b`, `Ctrl+f`, `PageUp` and `PageDown` still scroll at once.
- The prefix works in scroll mode: its bindings run, and `detach` leaves scroll mode first. Pressing the prefix twice sends it to the terminal and leaves scroll mode.
- Scroll mode ends when the focused terminal changes, and when another client types into the terminal or scrolls it back to the bottom.
- New output keeps the view where it is and the history count in the indicator grows.
- Typing into a scrolled-back terminal returns it to the bottom first. All clients of a session share a terminal's scroll position; when another client scrolls, your cursor keeps its row and is shown on the nearest edge row of the view while that row is off screen. The cursor and any selection are dropped when the terminal's rows are renumbered (a resize that reflows the text, the alternate screen, a reset).

## Mouse and focus

The wheel works over any terminal, focused or not, and never enters scroll mode:

- A program that asked for mouse reporting (vim, htop, lazygit, the agents' TUIs) gets the wheel.
- Otherwise, on the alternate screen (`less`, `man`), the wheel sends three `Up` or `Down` presses per notch (the program's own `?1007` setting; with it off the wheel does nothing there).
- Otherwise the wheel scrolls the history, 3 lines per notch, and shows the indicator. Without history it does nothing.

A click in an unfocused terminal focuses it and is not sent to the program ([layout](layout.md#focus)); the wheel scrolls the terminal under the pointer. Clicks, releases, drags and motion inside the focused terminal go to programs that asked for them, with coordinates relative to the terminal's screen (under its title row, if it has one, from the first column of its block, after the padding; SGR encoding when the program asked for it, X10 otherwise). A click on a [title row](layout.md#title-rows), a gap column, a gap row or the padding is never a program's, and the wheel over the padding scrolls nothing. Events on the sidebar, its separator or the floating bar are never sent: a press on the bar reaches no program and starts no selection or drag, while a selection or drag already in progress goes on across it. A click on a [toast](#messages) dismisses it, and neither it nor motion or the wheel over a toast is ever sent. When the outer terminal gains or loses focus, a program that asked for focus reporting gets `ESC[I` or `ESC[O` (a focus report does not move a scrolled-back terminal).

**Ctrl+click** on a [link](links.md) (left or right button) opens it with the system's opener (`open` on macOS, `xdg-open` on Linux); the click goes to nothing else. Deck has the mouse, so the outer terminal reports the click instead of opening the link itself. A ctrl+click anywhere else goes to the program as before.

## Selecting and copying

Drag with the left button in the focused terminal to select text; releasing copies it to your clipboard (through OSC 52, as a program's copy does), and a [toast](#messages) says how much was copied (`Copied 12 characters`). A double-click selects a word and copies it, a triple-click the whole line; dragging after either extends the selection by words or by lines. The selection stays inside its terminal, even when the pointer moves into another one or out of the panel, and can be scrolled: it follows its rows when the view moves, and in scroll mode a drag past the top or bottom of the screen (or onto its first or last row, where the terminal touches the window's edge) scrolls the view one line every 50 ms and extends the selection. Each row's trailing blanks are dropped and rows are joined with newlines.

- When the program asked for mouse reporting (nvim, OpenCode, Claude Code), the mouse is the program's; hold `Option` (Alt) while pressing to select in deck instead. Your terminal's own selection (usually `Shift`-drag) still works as before.
- In scroll mode a press always selects, and `y`, `o` and `Esc` work on a mouse selection as on a keyboard one. After a mouse selection in scroll mode, cursor motions move its end. A selection with rows off screen is copied through the daemon, with the same text as from the screen.
- The selection is drawn in the theme's selection colours and clears at the next press, or when the program redraws a selected row, the terminal is resized or its rows are renumbered.

## Configuration

In `config.toml` (`~/.config/deck/config.toml`, or `$DECK_HOME/config.toml`), every key optional:

```toml
prefix = "M-Space"
sidebar = true
sidebar_width = 28
sidebar_collapsed = false

[keys]
detach = "d" # one key
# detach = ["d", "q"] # or a list
```

- A key is written `a`, `C-a` (Ctrl), `M-x` (Alt), or a name (`Space`, `Enter`, `Tab`, `Esc`, `Backspace`, `Insert`, `Delete`, `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp`, `PageDown`, `F1`..`F12`) with optional `C-`, `M-` and `S-` before it.
- A character binding ignores `Shift`: `detach = "X"` matches the shifted `x`. `S-` is only for named keys (`S-Tab`).
- `C-` with an uppercase letter is refused; write the lowercase letter.
- An unknown action in `[keys]` is a warning; a bad key is an error naming the setting.
