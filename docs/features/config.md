# Config

Read when you need where deck's settings live and how to check them.

deck reads one file, `~/.config/deck/config.toml` (`$XDG_CONFIG_HOME/deck/config.toml` when that variable is set; `$DECK_HOME/config.toml` for an isolated setup such as the tests). Every key is optional and a missing file means all defaults. The daemon is the only reader of the file; attached clients get the config from it. Changes apply while deck runs (see [Live reload](#live-reload)).

## Commands

None of them starts a daemon.

| Command                    | What it does                                                                                             |
| -------------------------- | -------------------------------------------------------------------------------------------------------- |
| `deck config default`      | Prints the commented default config, with every key: the key reference. Save it as your config to start. |
| `deck config check [file]` | Validates the file (the one in use without an argument). Prints `ok: <path>` or one line per finding.    |
| `deck config path`         | Prints the path in use, with ` (not found)` after it when the file does not exist.                       |

```sh
deck config default > ~/.config/deck/config.toml
```

`check` prints `<path>:<line>:<col>: error: <message>` or `… warning: …` per finding and exits 1 when there is at least one error; warnings alone exit 0. It reports TOML syntax errors, bad values (naming the key), unknown keys (warnings), theme errors and key conflicts. Keys before a syntax error are still checked. A missing file prints `no config file at <path>; using defaults` and exits 0.

`path` and a `check` without a file resolve the path from the current environment (`DECK_HOME`, `XDG_CONFIG_HOME`, the default). A running daemon reads the file of the environment it started with, which differs when those variables differ.

## Live reload

Save the file and, within about a second, the colours, border style, key bindings, prefix, sidebar, sidebar width, collapsed sidebar, sidebar space gap (`sidebar_space_gap`, 0 to 3 blank rows between two spaces, 1 by default; see [sidebar](sidebar.md#configuration)), [gaps and padding](#gaps-and-padding) (the terminals are resized to their new blocks) change in every attached client, with `config reloaded` in a [toast](keys.md#messages). Editors that save through a temporary file and a rename work, and deleting the file returns everything to the defaults.

- Only what changed in the file changes on screen: a sidebar you hid with the `toggle_sidebar` key stays hidden unless `sidebar` itself changed, and one you collapsed stays collapsed unless `sidebar_collapsed` itself changed. An armed prefix or an open prompt is kept.
- `shell`, `shell_args` and `scrollback_lines` apply to terminals started afterwards; running terminals are not touched.
- A mistake changes nothing: an error toast shows `config.toml:<line>:<col>: <message> (kept the previous config)` for 6 seconds. If the file is still being written the daemon looks again before reporting. Warnings (an unknown key, a key that replaces another action's default) do not block the reload and show as one warning.
- A file that is invalid when the daemon starts means the defaults, with the same error shown to the first client that attaches. Messages with no client attached wait for the next one: the last 20 are kept, and a message identical to an earlier one replaces it, so many reloads show `config reloaded` once.
- Messages show as [toasts](keys.md#messages) at the top right of the window, never in the floating bar. One from the daemon has a bar in its level's colour on each side and stays for its level's time: info `accent` 2 s, warning `warning` 4 s, error `error` 6 s. deck's own messages are info for 2 s, or error for 4 s (a refusal). Up to three show at once, stacked in the order they came; more wait their turn, and a notice's time starts when it is first drawn. A notice that repeats one that is there restarts that one's time instead of adding a toast. A long one wraps at 60 columns to at most 4 rows and is cut with `…` after that; `deck config check` prints the whole text. A click on a toast dismisses it.

## Gaps and padding

Two top-level switches shape the [grid](layout.md#the-grid), both on by default:

| Key       | Default | What it does                                                                                                                                                                                                                            |
| --------- | ------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `gaps`    | `true`  | Two blank columns between the sidebar and the terminals and between terminals side by side, one blank row between terminals one above the other. `false`: the terminals touch, and are resized with the keys only (a drag needs a gap). |
| `padding` | `true`  | Two columns on the left and the right of each terminal's screen and a row above and below it, inside its shaded block, except while a coding agent runs in it. `false`: the screen fills its block.                                     |

```toml
gaps = true
padding = false
```

## Key conflicts

`[keys]` covers the prefix bindings only. A key you set for an action replaces the same key on another action's default keys, with a warning. A key you set for two actions is an error naming both actions and the key. `detach = []` unbinds an action. See [keys](keys.md). `restore = "R"` (the [restore dialog](agents.md#the-restore-dialog)) is one of them.

`notify` (`"system"`, the default, `"terminal"`, `"bell"` or `"none"`; `"osc9"` is the old name of `"terminal"`) is how the client tells you that an agent needs you or finished while you were not looking: `"system"` with deck's own desktop notification, which focuses the agent's terminal and brings deck's window forward when clicked (it needs `terminal-notifier` on macOS or `notify-send` on Linux, and is `"terminal"` without them or when the notifier fails), `"terminal"` with the outer terminal's notification (OSC 9); see [agents](agents.md#attention).

## The two looks

deck draws its interface in one of two looks. The layout is the same in both, cell for cell; only what fills it differs.

- **Filled**: shaded surfaces mixed from your terminal's own background and text colours, with no borders. deck uses it when `[theme] look` is `"auto"` (the default), the terminal has truecolor (`COLORTERM` is `truecolor` or `24bit`) and it told deck its background and text colours. A terminal that answers late switches to it once, with a redraw and no resize.
- **Bordered**: the same layout drawn with lines, in the terminal's 16 colours. deck uses it in every other terminal, and always with `look = "bordered"`.

| Key        | Default  | What it is                                                                                                                                                   |
| ---------- | -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `look`     | `"auto"` | `"auto"` or `"bordered"`                                                                                                                                     |
| `panel`    | unset    | The filled look's first shade: the sidebar, dialogs, unfocused title rows, the terminals' [blocks](layout.md#the-grid)                                       |
| `element`  | unset    | Its second shade: inputs, action bands, the floating bar, messages, menus, the row under the mouse, the focused terminal's [title row](layout.md#title-rows) |
| `selected` | unset    | Its third shade: the selected row                                                                                                                            |

An unset shade is mixed: the terminal's background moved 4% (`panel`), 8.5% (`element`) or 13.5% (`selected`) of the way to its text colour. On a terminal with a `#1e1e2e` background and `#cdd6f4` text they are `#252536`, `#2d2e3f` and `#363749`. A shade takes a colour (`"default"`, a name, a number from 0 to 255 or `"#rrggbb"`), never a role's name, and no role can name a shade. `deck config check` reports a bad `look` or shade with its key (`theme.look`, `theme.panel`).

In the filled look every terminal's screen is drawn on the `panel` shade: a cell with the default background shows the shade, and a cell the program gave its own background keeps it. The padding inside a block is on the shade too; the gaps beside the sidebar and between the terminals keep the terminal's background ([layout](layout.md#the-grid)). Programs are told the colours they are drawn on: one that asks for the background colour (OSC 11) gets the `panel` shade, and one that asks for the text colour (OSC 10) the terminal's text colour, so a program that follows the terminal's colours (such as OpenCode) shades its own surfaces from the shade. In the bordered look they get the terminal's own background and text colour; when deck does not know them, a fixed fallback. A late answer of the terminal, or a config reload that changes the look, `panel` or the shades, tells the daemon the new colours; a program that asked before keeps its answer until it asks again. When several clients show a session, programs get the colours of the one that sent input or a viewport last.

Which roles apply in which look:

| Roles                                                                                                                                                            | Filled                                                                                 | Bordered                        |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- | ------------------------------- |
| `accent`, `ok`, `warning`, `error`, `search_match_fg`, `search_match_bg`, `search_current_fg`, `search_current_bg`                                               | yes                                                                                    | yes                             |
| `muted`                                                                                                                                                          | when you set it to something other than `bright-black`; else a grey worked out by deck | yes (`bright-black` when unset) |
| `border`, `border_focused`, `border_style`, `title`, `sidebar_fg`, `sidebar_bg`, `status_fg`, `status_bg`, `overlay_bg`, `hover`, `selection_fg`, `selection_bg` | no                                                                                     | yes                             |
| `panel`, `element`, `selected`                                                                                                                                   | yes                                                                                    | no                              |

Unset, `muted` is a grey that reads on the shades, since the terminal's bright black is too dark there. A `muted` left at its default (`"bright-black"` or `8`) counts as unset and gets the grey in the filled look too: the default config deck printed before the two looks has that line, and a config copied from it must not lose the grey. Any other value applies in both looks: another name or number, a role's name, or a colour written as `"#rrggbb"`, which is also how to force bright black in the filled look (`muted = "#7f7f7f"`, or your terminal's own bright black). The grey is the terminal's text colour two thirds of the way from its background, per channel, so it keeps the terminal's hue (a neutral grey looks warm on a tinted background): `#9399b2` for `#cdd6f4` on `#1e1e2e`, `#555555` for black on white. Text on a surface filled with `accent` (the active button) is the terminal's background or its text colour, whichever has the higher WCAG contrast ratio with the accent. That fill is always written as an RGB colour: an `accent` that is a palette colour is the value your terminal told deck for it, or xterm's standard value when it told none (`#0000ee` for the default blue), so the fill is the colour the text was chosen for. Where `accent` is a text colour (the bar of a selected row, the session name) it stays your terminal's own colour.

## Sidebar colours

The sidebar follows [the two looks](#the-two-looks), with the same cells in both ([the sidebar in the two looks](sidebar.md#the-sidebar-in-the-two-looks)).

- **Filled look**: the sidebar and its separator column have the `panel` shade, the row or chip under the pointer the `element` shade, and the active panel's row (in sidebar focus, the selected row) the `selected` shade with a `┃` in `accent` in its first cell. A row's shade reaches the surface's edge, through the separator column. Names are in the terminal's text colour, and secondary text (chips, carets, counts, tree glyphs, `no panels`, activity lines) is `muted`: the grey deck works out, unless you set it. `hover`, `selection_fg`, `selection_bg`, `sidebar_bg` and `sidebar_fg` do not apply; set `panel`, `element` or `selected` to change a shade.
- **Bordered look**: `sidebar_bg` and `sidebar_fg` colour the sidebar, and its separator is a `│` in `border`. `[theme] hover` (default `bright-black`, a role name such as `accent` is allowed) is the background of the sidebar row or chip under the pointer; muted text on it is drawn in `sidebar_fg`. The active panel's row and the selected row are a band in the `selection_fg` and `selection_bg` roles, reversed while both are `default`.

In both looks `accent` colours the session name, the focused terminal and the dragged separator, and `warning` the activity line of an agent that waits.

## Search colours

The search in [scroll mode](keys.md#search) draws the matches on screen with `search_match_fg` and `search_match_bg` (default black on yellow) and the current match with `search_current_fg` and `search_current_bg` (default black on bright yellow, bold). A selection's colours win over a match's.

## Icons

deck ships its own icons and no key changes them. Every icon (the program icons, the space carets, the agent status marks and the unseen marker) comes in forms the client picks from what the outer terminal can show: the form depends on what the terminal says about itself at start-up, not on a list of names. **Images**: the terminal answers the kitty graphics query and draws Unicode placeholders (Ghostty, kitty 0.28 or later), with truecolor and outside tmux, Zellij and a deck panel; every icon is then a small image made from its SVG source ([Hugeicons](https://hugeicons.com) free icons, OpenCode's logo or Google's Antigravity mark), and the loading spinner is a circle of eight fading spokes that turns once a second, one spoke at a time. **Nerd Font glyphs**: the terminal bundles the symbols (Ghostty, kitty 0.36 or later, WezTerm), or its profile font is a Nerd Font (iTerm2, Terminal.app), or a Nerd Font is installed where font fallback finds it (`fc-list`, or the font folders on macOS; iTerm2 and Terminal.app do not fall back, so their own profile font has to be a Nerd Font; with a non-ASCII font set in iTerm2, that one decides). **Unicode** glyphs every font has, otherwise. The font checks run just after start-up, so a late answer can switch the icons from Unicode to Nerd Font glyphs once, with a redraw. Claude Code's icon is always Claude's orange (`#d97757`) and Antigravity's its blue (`#3186ff`); the other icons take the colour of their row, and the status marks and carets their theme roles. Antigravity's image is Google's official mark, as are the other agents' logos; its glyph form is `✦`. Which program icon a panel shows follows its agent, else its foreground program: `editor` for `vi`, `vim`, `nvim`, `hx`, `helix`, `nano`, `emacs`, `micro` and `kak`; `git` for `git`, `lazygit`, `tig` and `gitui`; `monitor` for `top`, `htop`, `btop` and `glances`; `remote` for `ssh`, `mosh` and `et`; `build` for `cargo`, `make`, `just`, `npm`, `pnpm`, `yarn` and `go`; `pager` for `less`, `more`, `man` and `bat`; `repl` for `python`, `python3`, `node`, `irb`, `ghci` and `iex`; `terminal` for shells and everything else. Every icon takes two cells, a glyph in the first and a blank second, so a layout is the same in every form. The [directory picker](sidebar.md#the-directory-picker) has three of its own: a closed folder (`▪`, Nerd Font `nf-fa-folder`), an open folder (`▫`, `nf-fa-folder_open`) and the git mark of a repository (`±`, `nf-dev-git_branch`; as an image, git's drawing at 70% of the icon's size, so it reads smaller than the folders).

The keys that used to change the icons are gone: `[theme] icons`, `[theme] icon_images`, `[theme.glyphs]`, `[theme.icon_glyphs]` and `[theme.icon_colors]`. A config that still has one loads, each gives one warning, `theme.icons was removed: deck ships its own icons` (with the key's own name), and nothing else changes.

`[agents.<kind>] process` lists the program names deck takes for an agent (`claude`, `opencode`, `agy` and `antigravity`); `[agents.<kind>] command` is what a new panel for that agent runs (default `claude`, `opencode`, `agy`; see [starting an agent](agents.md#starting-an-agent-in-a-new-panel)); `[agents.<kind>] resume` and `resume_latest` are the commands that reopen its conversation after a restart, and `resume_agents` (default `true`) turns that off; see [agents](agents.md#resume).

`[agent_sidebar]` holds the settings of the [agent column](agent-sidebar.md), the column beside each terminal that runs an agent with deck's hooks: `enabled` (default `true`) shows it, `width` (default `40`) is its width in columns (a width dragged in the client wins until `width` is edited again, which forgets it; the column hides by itself while its terminal would keep fewer than 80 columns; `prefix i`, `toggle_agent_sidebar`, hides one terminal's column), and `usage` (default `true`) lets the daemon run the agents' own usage commands to read the account's limits. A `width` outside 24 to 80 is not an error: the nearest of the two is used and a warning names `agent_sidebar.width`.

## The reference

`crates/deck-core/src/config/default.toml` is the reference and is embedded in the binary. A test keeps it equal to the defaults and requires every key and action to appear in it, so each new key is documented there.
