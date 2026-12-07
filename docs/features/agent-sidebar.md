# Agent sidebar

Read when you need how the agent column beside an agent's terminal works.

A terminal that runs Claude Code, OpenCode or Antigravity (`agy`) with deck's [hooks](agents.md#hooks) gets an **agent column** on its right: the session's title, what the agent reports about its session, and the directory and branch at the bottom.

```text
│ terminal (80 columns or more)     │  Fix the login bug                     │
│                                   │                                        │
│                                   │  ▼ Context                             │
│                                   │  …                                     │
│                                   │                                        │
│                                   │  ▼ Provider                            │
│                                   │  …                                     │
│                                   │                                        │
│                                   │  ~/Projects/deck:main                  │
```

## When a terminal has one

- The agent has had a hook event or a report deck accepted: the column appears with the agent's first report (`SessionStart` for Claude Code and Antigravity, `session.created`, the first status event or the plugin's first snapshot for OpenCode). An agent deck found only by its process name gets none. A hooked agent whose state fell back to the process state (a `working` with no news for 60 s, see [agents](agents.md#hook-events)) keeps its column; the column goes with the agent's state, 3 s after the agent left the foreground.
- `[agent_sidebar] enabled` is on (the default, see [config](config.md)).
- The column is not hidden: `prefix i` (`toggle_agent_sidebar`, [keys](keys.md)) hides the focused terminal's column and shows it again; when the focused terminal has no agent with deck's hooks (none, or one found only by its process) it says `no agent in this terminal`. The choice lasts until the terminal closes or the daemon restarts. The [command palette](keys.md#command-palette) lists it in the Panels group.
- There is room: the terminal keeps at least 80 columns and 8 rows beside it. Narrower or lower, the column hides by itself, and it comes back when the window has room again.

The column is `[agent_sidebar] width` columns wide (40 by default, 24 to 80), or the width you dragged it to. It takes them from the terminal's right side, inside the terminal's own block in a grid, under its [title row](layout.md#title-rows): the agent gets a narrower screen (its PTY is resized, and the agents redraw), and gets the whole width back when the column goes. A terminal running an agent has no padding, so the column reaches the block's right edge. Each terminal of a grid that runs a hooked agent has its own column.

### Resizing

The column's left padding (its first two columns) is its resize handle: with the pointer over it, or while it is dragged, its first column shows a `│` in `accent` from below the title to the bottom. Drag it left or right and the column's left edge follows the pointer, between 24 columns and the smaller of 80 and what leaves the terminal its 80 columns. Every agent column takes the dragged width, in every session, and deck remembers it for good: it is saved with the sessions and kept across daemon restarts and upgrades. Editing `[agent_sidebar] width` in the config forgets it (the config's width is used again); any other edit, and `prefix i`, keeps it. A press there focuses nothing and reaches no program.

A column whose remembered width no longer fits (a narrower window, or a smaller terminal of a grid) hides, like one at the config's width would, and comes back at that width when there is room again, even where the default width would fit.

## What it shows

Top to bottom, with one row of padding above and two columns of padding left and right (36 columns of text at the default width):

1. **The title**, bold, in at most two rows, cut with `…`: the title the agent reports, else the first line of the session's first prompt, else nothing.
   While the agent shows one of its subagents, a row under it reads `← Back to main` in `accent` ([back to the main agent](#back-to-the-main-agent)).
2. **The sections**, in the order Context, MCP, Provider, Subagents, one blank row between two. Each starts with a header: the caret (`▼` open, `▶` folded), a blank, and the name in bold in the normal text colour (`▼ Context`); Provider adds the provider's name after it, muted. No count or version is shown on a header. A section the agent will fill but has not reported yet shows a muted `…` under its header; before an agent's first report, those are the sections the agent fills (Context and Provider for Claude Code; Context, MCP and Provider for OpenCode and Antigravity). A section the agent cannot fill, or that has nothing in it, is left out. Each is described below: [Context](#context), [MCP](#mcp), [Provider](#provider) and [Subagents](#subagents).
3. **The directory and branch**, on the column's last row: the terminal's directory in `muted` (`~` for your home directory, cut from the left with `…` when it is long), then `:<branch>` when the directory is in a git repository (`@` and 7 hex digits for a detached head). A row too narrow for both loses the directory first. A terminal with no known directory has no last row.

Every mark is a one-cell text glyph followed by one blank cell, so the text after a mark starts two cells after it: the carets `▼` `▶`, an MCP server's `•`, the back row's `←`, and a subagent's `✓` (done), `✕` (failed) and `■` (stopped). With a Nerd Font the same marks are Nerd Font glyphs, one cell each. A running subagent's mark is the one exception: the loader the sidebar draws for a working agent, drawn exactly as the sidebar draws it (an image in Ghostty and kitty, its glyph frames elsewhere), in `accent`, turning at the sidebar's rate.

Text is cut by display cells, so a wide character is never split, and a value at a row's right keeps its place while the text left of it is cut. Control characters are never drawn.

### Scrolling

When the sections are taller than the column, they scroll: the wheel over the column moves them by 3 rows, never past their first or last row, and a one-cell scrollbar in `border` on the column's last cell column shows which part is in view. The title, the back row and the blank row under them, and the directory row, stay where they are. A click on a header folds the section shown there, scrolled or not. Each terminal keeps its own scroll until it closes; when the content changes, the first row in view stays the same row of the content where it can. When the content shrinks (a fold, a shorter report) the scroll is clamped to its new end, so the column does not jump back when the content grows again.

This is the column with an OpenCode session that ran 19 subagents (the filled look, the default width):

```text
  DECK-59 agent sidebar spec workflow

  ▼ Context
  46.3%                    463K / 1.0M
  ████████████████░░░░░░░░░░░░░░░░░░░░

  ▼ MCP
  • context7                 Connected
  • deepwiki                 Connected
  • grep                     Connected

  ▼ Provider Anthropic
  Opus 5.5 · high

  ▼ Subagents
  ✓ 1: Deck agent data invento…   1:29
    ━·································
    explorer · Opus 5.5 · high     76K
  ✓ 2: Review agent-sidebar sp…   0:42
    ······━···························
    spec-reviewer…pus 5.5 · high  199K
```

### Context

How full the session's context is, as the agent reports it. The agent's version is not shown.

- **With a context window** (OpenCode gives the model's): the used share in bold with one decimal (`12.3%`) and, at the right in `muted`, `<used> / <window>`; under it a bar as wide as the text, the used share of its cells filled (at least one once anything is used) in `accent`, the rest in `element` (filled look) or `muted` (bordered look). With Unicode glyphs the bar is `█` and `░` in those colours; with Nerd Font glyphs or images, cells of those colours.
- **Without one** (Claude Code and Antigravity report none): one row, `<used> tokens`, the number in bold.

Token counts are short: under 1000 as they are, then thousands (`82K`), then millions with one decimal (`1.0M`). Before the agent's first answer the section is its header and a muted `…`.

For Claude Code, the count is the tokens of the last answer in the session's transcript (the input, the cache written and read, and the output, added up). Claude Code writes its transcript a moment after it answers, so the count shown after a turn can be one model call behind until its next event ([agents](agents.md#hooks)).

For Antigravity, the count is the input tokens and the cache read of the last model reply in the conversation's transcript, which its hooks name; the reply's other fields (its text, its thinking, its tool calls) are never read.

### MCP

The agent's MCP servers, folded at first (`▶ MCP`), and left out while the agent reports none. Unfolded, one row per server: `•` in its status colour, its name in bold, and at the right, muted, its status in words (a long name is cut with `…` before it):

| Status     | Dot       | Words        |
| ---------- | --------- | ------------ |
| connected  | `ok`      | `Connected`  |
| enabled    | `ok`      | `Enabled`    |
| starting   | `warning` | `Starting`   |
| needs auth | `warning` | `Needs auth` |
| failed     | `error`   | `Failed`     |
| disabled   | `muted`   | `Disabled`   |

```text
  ▼ MCP
  • context7                   Enabled
  • deepwiki                   Enabled
  • old                       Disabled
```

- **Antigravity** reports no live state of its servers, so deck reads its documented configuration files on each `SessionStart` and `Stop`: the global `~/.gemini/config/mcp_config.json` and the workspace's `.agents/mcp_config.json`, a workspace server replacing a global one of the same name. Only the servers' names and their `disabled` flag are read: a server is `enabled` or `disabled`, whether it actually started is not known.
- **OpenCode**'s plugin reports its servers live, with their status.
- **Claude Code** has no live source for its servers, so its column has no MCP section.

### Provider

The header is `▼ Provider` and, muted after it, the provider's name (`Anthropic` for Claude Code, `Google` for Antigravity, OpenCode's provider). Under it:

- `<model> · <effort>`, either alone when the other is not known (`Opus 5.5 · high`). Claude Code's model comes from its transcript and its `SessionStart` hook, in a short form (`claude-opus-5-5` is `Opus 5.5`), and the effort from its hooks.
- The account's usage limits, one `<window> <percent>%` each, two spaces apart, on as many rows as they need, in `ok` under 70 %, `warning` from 70 % and `error` from 90 %. Claude Code's windows are `5h` (while a five-hour window is open), `7d` and `7d <model>`.
- One muted row with the reset of the limit used most that has one: `resets in 6d 8h` (`3h 2m`, `12m`, `<1m`) from its time, by the client's clock, or `resets Dec 12 at 9:59am`, Claude Code's own words. A reset time that has passed is not shown.

The limits come from the agent's own usage command, which the daemon runs after each answer ([agents](agents.md#usage-limits)); an API-key login of Claude Code, or `[agent_sidebar] usage = false`, has none, and the section is then the provider and the model. The limits belong to the account, so every Claude Code terminal shows the same ones: with sessions on two Claude accounts (another `CLAUDE_CONFIG_DIR` or `HOME`), the latest answer is shown in all of them.

OpenCode reports no limits of its own; deck shows them for two of OpenCode's providers, by the provider's id that deck's plugin sends:

- **Claude Agent** (`claude-agent`, OpenCode's built-in provider that signs in with Claude Code's login): Claude Code's limits, from the same hidden `/usage` run of Claude Code ([agents](agents.md#usage-limits)) and shared with the Claude Code terminals. OpenCode's Claude Agent can use another Claude login than the one `claude` sees (its own `CLAUDE_CONFIG_DIR`, or several accounts in rotation), so the limits shown may be another account's.
- **OpenCode Go** (`opencode-go`): the Go plan's limits from `opencode api experimental.usage.limits`, a call to OpenCode's own server, which holds the login (deck reads no credential): `5h`, `7d` and `30d` (its monthly window, which resets with the paid period, so `30d` is approximate), each with its reset time. An answer with no Go plan (`data` null) shows no meters.

Any other provider has no limits. When a session changes provider, its limits go at once, and the new provider's last answer (if any) and a run follow.

Antigravity's model is the one its hooks name (`modelName`), as Antigravity writes it (`gemini-3.6-flash-medium`); it reports no effort. Its limits come from `agy usage --json`: one meter per window of each model group (`7d Gemini`, `5h Claude`), at most 6, the highest first, each with its reset time, so its reset row counts down (`resets in 15h 49m`). A disabled window is left out.

What Claude Code tells deck comes from its hooks, its transcript and the `/usage` screen of its TUI, which deck runs hidden and reads (a few seconds after an answer). The transcript's lines and the `/usage` screen are not documented and may change: a value deck cannot read is left out, never an error.

### Subagents

The subagents the session started, left out while it started none:

```text
  ▼ Subagents
  ⠹ 9: Review DECK-59 sub-spec 07  0:42
    reviewer · Opus 5.5 · high    123K
    ·································━
  ⠹ 8: DECK-59 sub-spec 07 fixes   3:05
    worker · Opus 5.5 · medium     98K
    ··························━━━━━━━━
  ✓ 7: Review DECK-59 sub-spec …   5:18
    reviewer · Fable 5.2 · high   171K
    ··················━━━━━·········
    … four more subagents …
    2 more…
```

- **No tally**: the subagents start on the row after the header.
- **Newest first.** The agent sends its subagents in an order deck keeps (OpenCode's plugin: spawn order with each one's children right after it; Claude Code and Antigravity: start order; never sorted again, so a resumed subagent keeps its place and its number). The column draws them the other way round: the last the agent sent on top. Each keeps its number, its place in the agent's order.
- **The short list.** By default the 7 newest are shown, or, when more than 7 run, every running one (and no done one). When some are not shown, a last row `<k> more…` in `accent` shows them all on a click; the full list then ends with `show less` in `accent`, which goes back to the short list. Both rows light up under the pointer, and a click on them in an unfocused terminal's column does not focus it. The choice is kept per terminal until it closes; a new agent session goes back to the short list. The subagent the agent shows is always in the short list (as an eighth row when it is not among the newest).
- **The shown subagent**: the subagent whose own view the agent shows has its three rows drawn as the selected row of the sidebar: the `selected` shade with its `┃` bar in `accent` on the column's first cell in the filled look, the selection band after the border's line in the bordered look, the rows' own colours kept. OpenCode's plugin says which session the TUI shows. For Claude Code and Antigravity deck reads the terminal's screen (at most every 500 ms, after the agent's output, while the column is shown and lists subagents): Claude Code's transcript view whose rule ends with a subagent's description (not when two subagents share it), Antigravity's detail view whose `ID:` is a subagent's bound conversation. While deck types into the agent to open a subagent, its list or panel is on screen, so the highlight and the back row can drop for a moment.
- **A click opens a subagent**: a subagent's three rows light up together under the pointer, and a click on any of them makes the agent show that subagent. The click does not focus an unfocused terminal.
  - **OpenCode** shows the subagent's session; OpenCode's own navigation goes back. deck's daemon passes the subagent's id to deck's OpenCode plugin through a file of the run directory (`open/<terminal id>`, see [privacy](privacy.md)), and the plugin opens it only when it is a subagent of the session it shows. A plugin installed before this ignores the file (`deck hooks status` says it is stale). A second click in the instant the plugin reads the first can be lost; click again.
  - **Claude Code and Antigravity** have no plugin inside their screen, so deck types into the agent, visibly, the keys a user would, and reads its screen after each one. Claude Code: a running subagent is opened from the panel under the prompt (`↓` until its row, `Enter`), a finished one through `/tasks` (typed, `Enter`, `↑`/`↓` to its row, `Enter`), and the subagent's transcript view shows. Antigravity: `/agents`, `↑`/`↓` to the subagent's row, `Enter`, and its detail view shows, checked against the conversation deck bound to the subagent.
  - deck only starts from an empty prompt and never touches what you typed: with a draft in the prompt the notice says `type nothing in <agent>'s prompt, then click again` and nothing is typed. With a list or another subagent's view open it says `close the list in <agent>, then click again`; with the subagent already shown, nothing happens. A finished Claude Code subagent opens from the main conversation only (the notice says so from a transcript view), and Claude Code lists finished subagents for 30 s only (`Claude Code no longer lists this subagent`). Several subagents with one title are told apart by their order; when that cannot decide, the notice says so.
  - Anything deck does not recognise, a step that takes over 2 s, or 10 s in all, stops it with `couldn't open the subagent in <agent>`; it then closes only the list or panel it opened and recognises again on screen (`Esc` for Claude Code's `/tasks` and for Antigravity's lists, `↑` back out of Claude Code's panel, never `Esc` there, which stops a subagent in its transcript view). A list or panel can still vanish between deck's look and its key (the last running subagent ending); an `Esc` then reaches the prompt and can interrupt the agent's turn. What stops deck at once, with no key more: a key or a paste of yours in that terminal; a click, a release or the wheel there when its program asked for the mouse; the wheel scrolling deck's own view of it when the program did not; `deck send` and `deck send-keys` to it; and the daemon stopping or upgrading. Moving the mouse does not, and neither does a click or a text selection on a terminal whose program did not ask for the mouse (deck's client keeps those to itself).
  - The typed `/tasks` or `/agents` never becomes the terminal's activity line or title, while deck types and for 5 s after.
  - This was written against Claude Code 2.1.335 and Antigravity 1.5.23, recorded with background subagents only (a foreground Claude Code subagent may not be listed, which ends in a notice). A new version of either agent that draws its lists differently can break it: deck then stops with a notice and types nothing more.
- **Three rows per subagent**, none indented:
  - its mark (the sidebar's loader in `accent` while it runs, `✓` in `ok` done, `✕` in `error` failed, `■` muted stopped), a blank, its number and its title (else its agent, else `subagent`), cut with `…`; right-aligned at the row's end, muted, how long its latest run took or has been taking (`m:ss`, `h:mm:ss` from an hour), which ticks once a second while it runs. The loader turns while its row is drawn (the column shown, the section open, the row not scrolled away), whatever the agent itself is doing;
  - from the third cell, muted: its agent, model and effort joined by `·` (`spec-reviewer · Opus 5.5 · high`), the ones that are known, and its tokens right-aligned at the row's end. A row too long has its model, with the `·` before it, cut from its left with `…` (`spec-reviewer…pus 5.5 · high`), then is cut at its end; a subagent with none of them has no such row;
  - its lane, from the third cell to the row's end: `·` in `border`, with its span as `━` in its mark's colour (at least one cell), on a time axis shared by the subagents shown, from the first start to the latest end, or to now while one runs.
- A subagent that was resumed (Claude Code and Antigravity restart its row; OpenCode's plugin sends its latest run's start) has the clock and the span of its latest run.

Where each agent's subagents come from ([agents](agents.md#hooks)):

- **Claude Code**: the `SubagentStart` and `SubagentStop` hooks (re-run `deck hooks install claude` if deck's hooks predate them), and the subagent's own `.meta.json` and transcript beside the session's (its description as the title, its model, effort and depth, and its tokens). Those files are Claude Code's own and their format is not documented: if a version moves them, a subagent shows its agent type and no title. Claude Code reports only running and done; a subagent still running when the session's `Stop` says nothing is in flight shows as stopped. A subagent Claude Code resumes starts its row's clock again.
- **Antigravity**: each `invoke_subagent` call adds a running subagent (its role as the title, its type as the agent); a call that returns an error fails it; its own hooks, which run in the parent's terminal, then bind it in launch order and fill its model and tokens, and its own end marks it done, failed or stopped. A call the user or another hook denies sends nothing deck can tell from a success, so its row stays running until the next subagent takes it or the parent's next fully idle `Stop` ends it as done.
- **OpenCode**: the plugin's snapshot of the session's family, in spawn order with each child session right after its parent: each one's title, agent, model and variant, tokens, the start of its latest run (`time.busy`, else its creation) and its outcome (running, done, failed, stopped).

### Back to the main agent

While the agent shows a subagent, the row under the title reads `← Back to main`. It lights up under the pointer like a header, and a click on it (in an unfocused terminal's column too, which it does not focus) makes the agent show its main conversation again:

- **OpenCode**: deck's plugin shows the root session of the one it shows.
- **Claude Code**: deck types the keys a user would, reading the screen after each: `↓` from the prompt into the panel under it (a second `↓` when a footer item takes the focus first), `↑` until `main` is selected, and `Enter` on `main` only, never on a footer item, never `Esc` (which would stop the subagent there). The panel keeps the focus afterwards; your next key, or `Esc`, goes back to the prompt.
- **Antigravity**: `Esc` in the subagent's detail view, then `Esc` in the Agent Manager, each only once deck recognised that view on screen.

The same rules as opening a subagent apply: nothing is typed over a draft in the prompt, a step over 2 s or 10 s in all stops it with a notice, and your own input stops it at once.

## OpenCode

OpenCode tells deck everything through deck's own OpenCode plugin (`deck hooks install opencode`, [agents](agents.md#hooks)), which runs inside each OpenCode TUI and reads OpenCode's own session data: about every 2 s, when something changed, it sends a snapshot of the session it shows, and again about once a minute while nothing changes. From the snapshot come:

- the title (the session's title);
- Context: the tokens of the session's last answer against the model's context limit, so OpenCode's Context has the share and the bar;
- MCP: OpenCode's servers with their live status (connected, starting, needs auth, failed, disabled);
- Provider: the provider, the model and its variant as the effort, and the provider's id, which says whose usage limits the section shows ([Provider](#provider): Claude Agent's and OpenCode Go's; none for the others, since OpenCode reports no limits to its plugins);
- Subagents: the session's child sessions, each nested one after its parent, each with its agent, model, variant, tokens and outcome (running, done, failed, stopped);
- the session the TUI shows, when it is one of the subagents ([the shown subagent](#subagents)).

The plugin's status events hook the terminal as soon as the session starts; a snapshot deck accepts does too, so an OpenCode found only by its process gets its column with the plugin's first snapshot. Nothing of another OpenCode plugin is read: the column shows what OpenCode itself knows about the session.

OpenCode draws a sidebar of its own beside the session. With deck's column it says the same twice, so turn OpenCode's off in its `cli.json`, the first of `$OPENCODE_CONFIG_DIR/cli.json`, `$XDG_CONFIG_HOME/opencode/cli.json` and `~/.config/opencode/cli.json` (the first two only when their variable is set):

```json
{ "session": { "sidebar": "hide" } }
```

deck never edits that file. While deck's OpenCode plugin is installed, `deck hooks status` adds a line saying where to set it whenever `session.sidebar` is anything but `"hide"`: another value, no value, or no file at all (OpenCode's default is `"auto"`) ([agents](agents.md#opencodes-own-sidebar)). A `cli.json` deck cannot parse gives no line, since deck cannot tell what OpenCode makes of it.

The snapshot's fields were taken from the published types of OpenCode's plugin API (`@opencode/plugin` 2.4.4) and are tested with a fake OpenCode that sends the plugin's snapshot; the column has not yet been checked against a live OpenCode session.

## Folding and the mouse

A left click on a section's header folds it or opens it again, in an unfocused terminal's column too, which it does not focus. MCP starts folded and the others open; the folds are kept per terminal by the client, and forgotten when the terminal closes. The header under the pointer is lit (`element` in the filled look, the `hover` role in the bordered look), until a dialog or menu opens or the outer terminal loses focus. Nothing in the column reaches the agent: the wheel scrolls the column ([scrolling](#scrolling)), and a click elsewhere in it and motion do nothing, except that a click elsewhere than on a header in an unfocused terminal's column focuses that terminal. A press the agent got on its screen (one that asked for the mouse) and released over the column still sends the agent its release, on the screen's nearest cell. Text selection, scroll mode and copy mode stay in the terminal's screen.

## Look

- **Filled look** ([config](config.md#the-two-looks)): the whole column is on the `panel` shade, like the terminal's block.
- **Bordered look**: the column keeps the default background and has a `│` in `border` on its first column; its padding counts from the column after it.

Colours are theme roles only (`muted`, `border`, `accent`, `ok`, `warning`, `error` and the shades). The column's marks are text glyphs in every terminal, never images, but for a running subagent's loader, which is the sidebar's own and drawn as the sidebar draws it (an image in Ghostty and kitty).

The column redraws only when something in it changes: an agent's report, the branch, the session view, a fold, a scroll, the header under the pointer or the resize mark, once a second while a running subagent's clock shows in a visible column, and when a `resets in …` countdown's text changes, once a minute and when the reset passes. Every column of a frame is laid out at one time, and a click on a header finds the rows as that frame laid them out, so a row the clock alone moved is where the screen shows it.

## Several clients

The daemon sizes the PTYs for the client that was active last, as it does for the grid, and every client draws that layout, the column included: a client of another size shows the same columns and terminals, cut or with blank cells past them, as it does for the grid. A daemon restart forgets which columns were hidden, and every column comes back with its agent's next report.
