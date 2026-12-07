# Layout

A panel shows one or more terminals in an automatic grid. You add, close and focus terminals with the [keys](keys.md#bindings); deck decides where each one goes and how big its shell is.

## The grid

Terminals keep the order they were created in, and a new one is appended last.

- Every terminal is a **block**: its screen, the **padding** around it and, with two or more, its title row. In the [filled look](config.md#the-two-looks) a block's cells, padding included, are on the `panel` shade (the sidebar's surface).
- **Gaps**, blank cells on the terminal's own background (in the [filled look](config.md#the-two-looks) written as that colour, so they are opaque on a terminal with a translucent background), are only beside the sidebar and between terminals: the grid is laid out in the panel area without its first 2 columns (the gap beside the sidebar), a terminal with a neighbour on its right ends with 2 blank **gap columns**, and one with a neighbour below it with 1 blank **gap row**. There is none at the top, the right or the bottom: the blocks reach the window's edges. `gaps = false` ([config](config.md#gaps-and-padding)) removes them all, so the terminals touch each other and the sidebar; a boundary is then moved with the [keys](#resizing) only.
- The padding is 2 columns on either side of the screen and 1 row above and below it, inside the block. `padding = false` removes it, so the screen fills its block under the title row. A terminal running a coding [agent](agents.md) (Claude Code, OpenCode, Antigravity) has no padding while the agent runs, since the agent draws its own margins: its screen fills its block, which stays where it was, and the padding comes back when the agent leaves. The terminal is resized each time.
- One terminal has no title row: its block is the panel area right of the gap, every row of the window. Two or more get a **title row** at the top of their block. Nothing has a box.
- A terminal's screen, and so its PTY, is its block without the title row and the padding. With the defaults, in a panel area of 100×30, one terminal's screen is 94×28 from column 4 and row 1; two side by side are 43×27 from column 4 and 45×27 from column 53, both from row 2.
- A block too small for its padding on an axis keeps one cell of screen on that axis, in the middle.
- A terminal whose agent has deck's hooks has its [agent column](agent-sidebar.md) inside its block: the rightmost `[agent_sidebar] width` columns (40 by default) of its screen, under its title row and reaching the block's right edge, so the screen and the PTY are that much narrower. The column is left out, and the screen keeps its whole width, while fewer than 80 columns or 8 rows would remain for the screen. The daemon and the client carve it the same way, so the PTY's size and the drawing agree; changing the window's size, hiding the column or the agent leaving resizes the terminal.
- An even count is a grid with as few more columns than rows as possible (2: side by side, 4: 2×2, 6: 3×2).
- An odd count above 1 gives terminal 1 the left half at full height, and the others share the right half as a grid (3: two stacked, 5: 2×2).

```text
2                3                4                5
┌──────┬──────┐  ┌──────┬──────┐  ┌──────┬──────┐  ┌──────┬───┬───┐
│      │      │  │      │  2   │  │  1   │  2   │  │      │ 2 │ 3 │
│  1   │  2   │  │  1   ├──────┤  ├──────┼──────┤  │  1   ├───┼───┤
│      │      │  │      │  3   │  │  3   │  4   │  │      │ 4 │ 5 │
└──────┴──────┘  └──────┴──────┘  └──────┴──────┘  └──────┴───┴───┘
```

Only the focused terminal shows a cursor, and keys go to it.

### Title rows

A title row is the top row of the terminal's block, as wide as the block (the gap columns are not part of it):

```text
┃ 1 ✻  claude · Redesign the TUI         ⠹      2 ❯  zsh                                ⠹
```

| Columns                     | What                                                                                                                                                                                                                         |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0                           | `┃` in `accent` on the focused terminal, else blank                                                                                                                                                                          |
| from 2                      | the terminal's number, its place in the panel, in `muted`                                                                                                                                                                    |
| one blank after the number  | the program's icon, two cells ([icons](config.md#icons)); an agent's is in its own colour                                                                                                                                    |
| one blank after the icon    | the name: the program's title, else the program name; `<kind> · <name>` for an [agent](agents.md#states); then ` · exited <code>` in `muted` for a kept terminal whose process ended. A name that does not fit ends with `…` |
| the two before the last two | the status mark of an agent, or the muted spinner of a [running command](sidebar.md#running-commands); none for a shell at its prompt. The name stops one column before it                                                   |
| the last two                | blank                                                                                                                                                                                                                        |

With a number of two digits the icon and the name start one column later. A row too narrow for a name cell before the mark shows no mark.

- **Filled look** ([config](config.md#the-two-looks)): the focused terminal's row has the `element` shade and its name is bold in the text colour; the others have the `panel` shade and muted text and icons, so an unfocused title row is one with its block. The screen's cells with the default background are drawn on the `panel` shade, and so are the cells past the end of a line and the rows under a short screen; a cell the program gave a background keeps it, and a reversed default cell shows the text colour behind shade text. The padding is blank on the `panel` shade; the gaps are blank, on the terminal's own background.
- **Bordered look**: the same blocks and cells, with no fills. The row is a rule in `border` (`border_focused` for the focused terminal, `muted` for an exited kept terminal), with the texts over it and a blank on either side of them, and no bar; the name is bold in `accent` for the focused terminal, in `title` for the others and `muted` for an exited one. The first of two gap columns is a line in `border` from the top of the grid to its bottom (through the gap rows), and the second is blank; the gap rows, the gap beside the sidebar and the padding are blank, so a title rule is the only line between two terminals one above the other. The lines have the shape of `border_style`.

```text

 ─ 1 ❯  zsh ────────────────────│─ 2 ❯  zsh ─────────────────────────
                                │
                                │
                                │─ 3 ✎  nvim · layout.rs ────────────
                                │

```

## Adding and closing

- `new_terminal` (`t` after the prefix) starts a shell in the space's root at the end of the panel and focuses it. It is refused with `not enough room for another terminal` when the default sizes for one more terminal would leave any terminal under its [minimum size](#minimum-sizes) in the current window.
- `close_terminal` (`x`) asks `Close terminal <number>?` in a [dialog](sidebar.md#prompts) titled `Close terminal` with the buttons `Cancel` and `Close`, then closes the focused terminal. A terminal whose shell exits goes the same way.
- The others reflow to the new count. When the focused terminal goes, focus moves to the terminal that took its place, else the previous one.
- When the last terminal goes, the panel closes.

The panel's sizes are kept as proportions. Adding or closing a terminal keeps custom proportions where it can (the default sizes always follow the rule above; a 60/40 split of two terminals is still 60% for the big one with a third). When a window is too small for the stored sizes, deck draws and sizes a squeezed copy, and the stored sizes come back when the window grows.

## Focus

- `focus_left`, `focus_right`, `focus_up`, `focus_down` (`Left`/`h`, `Right`/`l`, `Up`/`k`, `Down`/`j` after the prefix) move focus to the terminal beside the focused one in that direction: the nearest one whose rows (or columns) overlap. A tie goes to the topmost (left or right) or the leftmost (up or down). There is no wrap-around and no memory of the previous focus: from terminal 1 of an odd layout, `Right` always goes to terminal 2.
- Clicking in an unfocused terminal focuses it. That click is not sent to the program; later clicks are. A click on a terminal's title row focuses it too, and is never sent to a program.
- The wheel scrolls the terminal under the pointer, focused or not, and does not change focus.
- A press, a right click or the wheel on a gap or on the padding does nothing and reaches no program.

### The terminal menu

A right click on the screen of a terminal of the active panel opens a context menu at the pointer with `New terminal` (1: what `prefix t` does, with the same refusal, on the terminal's panel, which becomes active), `Rename panel` (2: the panel's rename prompt) and `Close terminal` (3: asks `Close terminal <number>?` for that terminal; a kept terminal whose process ended closes at once). It looks and works like the sidebar's [row menus](sidebar.md#row-menus). Title rows, the gaps, the padding, the floating bar and toasts open no menu (a right press on the title row of an unfocused terminal still focuses it). A right click on a terminal's [sidebar row](sidebar.md#terminal-rows) opens the same menu for that terminal.

On an unfocused terminal the right press focuses it as a left press does (and is not sent to the program); the menu opens too when deck has the right button there. Deck has it when the program has no mouse reporting, when Option/Alt is held, and always in scroll mode. Otherwise, on the focused terminal the press, motion and release go to the program as before, and on an unfocused one the press only focuses it. The menu acts on the terminal that was clicked even if focus moves before an item is chosen; when that terminal is gone, the menu closes with no message. The release of the press that opened a menu is not sent to a program.

## Resizing

- `resize_left`, `resize_right`, `resize_up`, `resize_down` (`H`, `L`, `K`, `J` after the prefix, so `Shift+h` resizes where `h` focuses) move one boundary of the focused terminal by 5% of the space it divides (at least one cell). The boundary is the terminal's own edge on the side of the key when it has one, so the terminal grows; otherwise it is the opposite edge, and the terminal shrinks. In the 3-terminal layout, `L` on terminal 1 moves the main boundary right and grows it, `L` on terminal 2 moves the same boundary right and shrinks terminal 2, and `J` on terminal 3 moves the row boundary down and shrinks it.
- A boundary stops at the [minimum sizes](#minimum-sizes). Nothing is sent when a key has no room; with a single terminal the keys do nothing.
- **Repeat**: for one second after a resize key, the four resize keys and `=` act without the prefix, and each one extends the second. The floating bar shows `RESIZE` (styled like `PREFIX`) and the hints `H J K L resize  = reset`; a drag with the mouse shows the name alone. Any other key, a paste or a focus event ends the repeat and is handled normally, so a key held at the limit never reaches the terminal.
- `reset_layout` (`=`) restores the default sizes for the panel's terminal count.
- **Dragging**: a boundary between two columns is dragged by its gap columns, and one between two rows by the gap row of the terminals above it; where a gap column crosses a gap row, the column is dragged. Press the left button there, move, and release: the gap, its first column or its row, follows the pointer and lands on its cell; the same limits apply. With `gaps = false` there is nothing to drag. A title row resizes nothing: a press on it focuses its terminal, and moving the pointer before the release does nothing more. While dragged, the first gap column is `┃` in `accent`, and the gap row `━` in `accent` along the dragged boundary (the dragged line wins a cell where it crosses another); in the bordered look the title rules below a dragged gap row are in `accent`. The press, the motion and the release are never sent to a program, even one that asked for the mouse. A panel with one terminal has nothing to drag, and the gap beside the sidebar and the padding drag nothing. A window resized during a drag keeps it: the next motion puts the boundary on the pointer in the new layout.

### Minimum sizes

A terminal's screen is never made smaller than 10 columns by 3 rows by adding a terminal, by a resize key or by a drag. Counting the title row, the padding and the gaps, a column of the grid is at least 16 columns wide (10, the padding's 4 and the 2 gap columns) and a row at least 7 rows high (the title row, the padding's 2 rows, 3 rows of screen and the gap row); `padding = false` and `gaps = false` take their share off. The right-most column and the bottom-most row have no gap and are held to the same minimums, so their terminals can be wider or taller than the minimum by the gap. A panel with one terminal needs 16 columns and 5 rows: the gap beside the sidebar, 10 by 3 and the padding.

The sizes are stored per panel. A resize key or a drag asks the daemon to store the new proportions; if the panel changed meanwhile (a terminal was added or exited) the request is refused and the next view puts things right, with no message.

## Sizes and several clients

The daemon sizes each shell from its place in the grid, for the window of the client that was active last: its block without the title row. Two terminals side by side in a panel area `w` columns by `h` rows get `floor((w − 2) / 2) − 1` and `w − 2 − floor((w − 2) / 2)` columns and `h − 3` rows (100×30: 48×27 and 49×27); a single terminal gets `w − 2` columns and every row (100×30: 98×30). A program that asks for the background colour (OSC 11) is told the colour it is drawn on: the `panel` shade in the filled look, the terminal's background in the bordered look ([config](config.md#the-two-looks)). Every client draws that layout, cropped to its own window when it is smaller, so all of them see the same focus and grid.
