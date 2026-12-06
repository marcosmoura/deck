# Reference screens

Read when you build or review a part of this spec: these are the real screens the design
follows, and the screens the user approved.

Every `.ansi` file is the output of `deck capture --ansi` on a 176×40 terminal, so it holds each
cell's exact colours. The terminal was Ghostty with the Catppuccin palette (background
`#1e1e2e`, text `#cdd6f4`).

| Files                | What                                                                                                      |
| -------------------- | --------------------------------------------------------------------------------------------------------- |
| `opencode-*.ansi`    | OpenCode 2.4.4: home, command list, models, sessions, settings, status, rename                            |
| `yazi-*.ansi`        | yazi 26.9.1 with its stock config, in a made-up folder tree: the three columns, its path input, its menus |
| `deck-before-*.ansi` | deck before this spec: every dialog, the menus, the bar, the grid. Not committed (see below)              |
| `mock.py`            | The proposed screens, drawn cell by cell: the source of truth for positions                               |
| `compare.py`         | Builds `compare.html` from `mock.py` and the captures                                                     |
| `compare.html`       | The page the user approved the screens on. Not committed: build it with `compare.py`                      |
| `icons/`             | The SVGs of the icons part 10 adds, made as the icons README says                                         |

The captures of deck before this spec and of OpenCode's sessions list show the folders, session
titles and hardware of the machine they were taken on, so they are left out of the repository
(`.gitignore`), and so is `compare.html`, which embeds them. `compare.py` builds the page from
whatever captures are present; a `deck-before-*` capture is one `deck capture --ansi` of the
build before this spec's branch.

## Using them

- `python3 -I mock.py` in a truecolor terminal shows the proposed screens (`n`, `p`, `q`). Icons
  are their Unicode glyphs there.
- `python3 -I compare.py` rebuilds `compare.html`. In a browser it shows each proposed screen
  beside deck today and the real screen it follows, with every icon drawn from its SVG as deck
  draws it in Ghostty and kitty (`←` `→` change the screen, the digits its view, `s` shows them
  side by side).
- In `mock.py`, `PANEL`, `ELEMENT`, `SELECT` and `MUTED` are the shades and the grey of the
  overview's decisions 2 and 4; each `scr_*` function is one screen, and the functions it calls
  (`sidebar`, `term_title`, `dialog`, `band`, `toast`, `floating`) hold the cell positions the
  parts refer to. The mock's sidebar is 28 columns including its separator column.

## What was measured

In OpenCode's Catppuccin captures: background `#1e1e2e`, dialog `#242534`, input `#2e2e3c`,
selected row `#343948`, muted text `#9399b2`, the selected row's bar `#89b4fa`, and behind a
dialog every colour multiplied by about 0.41 (black at alpha 150). OpenCode's dialog code
(`packages/tui/src/ui/dialog.tsx`, `toast.tsx` in anomalyco/opencode, read on 6 Dec 2026) gives
the same backdrop, the header (title, a muted `esc`), right-aligned buttons with the active one
filled, the action band, and the toast (top 1, right 2, at most 60 wide, a bar on each side, two
columns and one row of padding).
