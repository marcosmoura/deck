---
branch: feat/agent-sidebar
backlog: DECK-59
---

# An agent sidebar for every agent terminal

## Goal

OpenCode draws a sidebar beside its session with what the session is doing: its title, how full
the context is, the MCP servers, the provider's usage limits and the subagents. Claude Code and
Antigravity have nothing like it, and deck knows little more about an agent than its status, its
session id, its first prompt and one activity line (`AgentState`, `deck-core/src/agents.rs`).

Asked on 6 Dec 2026: "Currently, OpenCode implements a super nice sidebar, with loads of great
information, but when I switch to any other agents (Claude, agy...), that sidebar is not there, so
I don't get the same experience. I'd like to implement this baked into Deck, on a sidebar per
terminal with a running agent. The sidebar should have exactly this layout" (the screenshot is
[reference-opencode-sidebar.png](reference-opencode-sidebar.png)). "We should take advantage of
the fact that Deck can render svg images and, instead of rendering the unicode icons, render an
actual nice icon from hugeicons library." While the spec was researched the user added: "in the
sidebar ref image, we have double information about context. only the second one should be
included." Reviewing the drafts the same day, the user removed the Profile block and kept the
Provider block with the usage limits, and set the rules for every source: "This project is NOT
dependent on the user's config"; "You should read the session context. Not Magic Context
data!!!"; for Antigravity, "we shouldn't rely on Antigravity setup on this machine! This is a
reusable and published project"; and status lines are never replaced: "We need to figure that out
without touching statusline! There are several tools out there that have this figured out!"

After this spec, every terminal that runs Claude Code, OpenCode or Antigravity with deck's hooks
has deck's own **agent column** on its right, in the screenshot's layout, top to bottom:

1. the session title, bold;
2. **Context** (foldable): the session's context as the agent reports it: its tokens, and, when
   the agent gives the window too, the used share and a bar (the screenshot's first, plain
   Context block is left out);
3. **MCP** (foldable, folded by default): `n active`, and one row per server when unfolded;
4. **Provider** (foldable): the provider, the model and effort, the usage limits (`● 7d 9%`) and
   when they reset;
5. **Subagents** (foldable): per subagent its status, number,
   title and clock, a timeline rule, and its agent, model, effort and tokens;
6. the directory and git branch at the bottom (`~/Projects/deck:main`).

Every value comes from the agent itself (its hooks, its own usage command, OpenCode's own session
data, Claude Code's own session files) or from deck. deck never writes or replaces a status-line
setting, never reads another plugin's data, a credential, or anything that depends on how one
machine is set up. A row or section the agent cannot supply is left out. The column is drawn in
DECK-58's look with the theme's roles, and its icons are Hugeicons images where the outer
terminal shows images, glyphs elsewhere.

### Where each field comes from

Researched on 6 Dec 2026 with Claude Code 2.1.335, OpenCode 2.4.4 and Antigravity (`agy`) 1.5.23.

| Field                   | Claude Code                                                                                                   | OpenCode                                                           | Antigravity                                                                      |
| ----------------------- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | -------------------------------------------------------------------------------- |
| Title                   | hook `SessionStart` `session_title`; else deck's first prompt                                                 | plugin: `data.session.get(id).title`                               | deck's first prompt (hook `lastUserInput`)                                       |
| Context                 | tokens of the transcript's last assistant entry (no window: tokens only)                                      | plugin: last assistant message's tokens, the model's context limit | tokens of the transcript's last model reply (`transcriptPath`; tokens only)      |
| MCP servers             | — (no live source)                                                                                            | plugin: `data.location.mcp.server`                                 | `mcp_config.json`, global and the workspace's (documented)                       |
| Provider, model, effort | `Anthropic`; hook `SessionStart` `model`, the transcript's last `message.model`; hooks' `effort.level`        | plugin: the session's provider and model, its variant              | `Google`; hooks' `modelName`                                                     |
| Usage limits            | `claude -p /usage` (the agent's own command)                                                                  | — (OpenCode reports none)                                          | `agy usage --json` (the agent's own command)                                     |
| Subagents               | hooks `SubagentStart`, `SubagentStop`; `subagents/agent-<id>.meta.json`, the subagent transcript's last usage | plugin: `data.session.family`, each child's messages and outcome   | `invoke_subagent` (`Role`, `TypeName`); the subagents' own hooks and transcripts |
| Directory, branch       | deck: the terminal's cwd and the repository's `HEAD`                                                          | the same                                                           | the same                                                                         |

Sources:

- Claude Code hooks: <https://code.claude.com/docs/en/hooks> (`SubagentStart` with `agent_id`,
  `agent_type`; `SubagentStop` with `agent_transcript_path` "stored in a nested `subagents/`
  folder"; `SessionStart` `model`, `session_title`; no hook lists MCP servers or usage limits).
  Transcripts (`~/.claude/projects/<project>/<session>.jsonl`, assistant entries with
  `message.model` and `message.usage`; `<session>/subagents/agent-<id>.meta.json` with
  `agentType`, `description`, `model`, `effort`) are Claude Code's own files; they are not
  documented and may change, and the user chose to read them (decision 4). `claude -p "/usage"`
  (`--no-session-persistence`, `--strict-mcp-config`, `--settings` from `claude --help`) prints
  the plan's limits with no model call, as CodexBar's CLI source runs it
  (<https://github.com/steipete/CodexBar/blob/main/docs/claude.md>, "CLI PTY" and its non-PTY
  `/usage` fallback); its text format is not documented.
- OpenCode: the TUI plugin context of `@opencode/plugin` 2.4.2, `dist/tui/context.d.ts`
  (`Data.session.{get, root, family, status, message.list}`, `Data.location.{mcp.server, model,
  provider, vcs}`; nothing about usage limits); the `session.sidebar` setting (`"auto"` or
  `"hide"`) of <https://opencode.ai/v2/cli.json>. In the screenshot, the second Context block and
  the Profile, usage and Subagents blocks are drawn by third-party OpenCode plugins; deck reads
  none of them.
- Antigravity hooks: <https://antigravity.google/docs/hooks> (common fields `conversationId`,
  `workspacePaths`, `transcriptPath` with the file's documented location, `modelName`,
  `lastUserInput`, `cwd`; `PostInvocation` after each model call; `Stop` with `fullyIdle`;
  `PreToolUse` and `PostToolUse` with `toolCall.{id, name, args}`; the `invoke_subagent` tool with `Subagents[].{Prompt, Role, TypeName}`, seen live as flat
  `Prompt`, `Role`, `TypeName`, one call per subagent; a `rootConversationId` field the doc does not
  list, seen live on every event, which subagents' own hooks carry with the parent's id). MCP
  configuration: <https://antigravity.google/docs/mcp> (`~/.gemini/config/mcp_config.json` and
  the workspace's `.agents/mcp_config.json`). `agy usage` ("Show account quota usage", `--json`,
  in `agy --help`) prints the quota groups and buckets (`id`, `window`, `remaining_fraction`,
  `reset_time`, `disabled`) with no model call; Google added non-interactive usage reports in
  1.1.11 (<https://antigravity.google/changelog>), and CodexBar reads the same report
  (<https://github.com/steipete/CodexBar/blob/main/docs/antigravity.md>). The transcript's model
  replies (`PLANNER_RESPONSE` lines with `model`, `input_tokens`, `cache_read_tokens`,
  `output_tokens`) were read on 6 Dec 2026; that line format is not documented. Antigravity's
  status-line fields are not used.
- deck today: [agents](../../features/agents.md), [architecture](../../architecture.md#agents);
  the hooks `deck hooks install` writes; `TerminalView.cwd`; the daemon's agent listing, which
  already runs an agent's CLI (`opencode api session.list`) safely; no model, tokens, subagent
  list or branch anywhere (`PROTOCOL_VERSION` 34 once DECK-58 is merged).

## Builds on

- [DECK-58, the uniform TUI](../2026-12-06-uniform-tui/00-overview.md): the column uses its
  shades (`panel`, `element`), its filled and bordered looks (`App::filled()`,
  `deck-tui/src/surface.rs`), its hint format, its toasts and its command palette. It also
  changes the grid this spec carves: a terminal of a panel with several has a title row and a
  gap column in place of a border, and `layout::inner(rect, n, area)` returns the inner rect.
  DECK-58's part 13 (added at the user's request during its build) makes each terminal a block
  on the `panel` shade with one cell of padding around it (a gap row between terminals one above
  the other; a single terminal padded on its left and right only), and the gap row, not the
  title row, is the row boundary; `inner` keeps its signature and returns the block without its
  title row. In the filled look the column sits inside the block, on its shade.
  This spec was checked against it on 6 Dec 2026, when DECK-58 was approved, and again after
  its part 13. DECK-58 must be
  merged first.
- [DECK-06 agent status](../2026-11-22-agent-status/00-overview.md),
  [DECK-13](../../backlog.md#deck-13) and [DECK-50 agent activity](../2026-11-26-agent-activity/00-overview.md):
  `deck agent-event`, `deck hooks`, the OpenCode TUI plugin, `Request::AgentEvent`, `AgentState`.
- [DECK-55 Antigravity](../2026-12-04-antigravity/00-overview.md): `agy` detection and hooks.
- [DECK-11 agent restore](../2026-11-22-agent-restore/00-overview.md): the daemon running an
  agent's CLI (`server/listing.rs`: `tokio::process`, `~` as working directory, time and output
  limits), which the usage commands follow.
- [DECK-03 grid layout](../2026-11-22-grid-layout/00-overview.md): `layout::panel_rects`, which
  the daemon and the client both call.
- [DECK-12 agent logos](../2026-11-23-agent-logos/00-overview.md) and
  [DECK-20 builtin icons](../2026-11-23-builtin-icons/00-overview.md): icon masks, `icon_slot`,
  tiers.
- [DECK-04 persistence](../2026-11-22-persistence/00-overview.md): the 5 s cwd poll.

## Non-goals

- Writing, replacing or chaining any agent's status-line setting (decision 3).
- Changing OpenCode's own sidebar or settings: the user turns it off (decision 8).
- Reading another plugin's data (its storage, server or files), a profile name, or anything about
  a provider that the agent itself does not report (decision 4).
- Reading any credential (Keychain, `~/.claude.json`, `auth.json`, cookies) or calling a
  provider's API: usage limits come only from the agents' own usage commands.
- Antigravity's status-line payload (decision 3).
- Usage limits for OpenCode beyond what sub-spec 08 maps (an OpenCode session on a provider whose
  agent deck can ask, or OpenCode Go through OpenCode's own server).
- A context window for Claude Code and Antigravity: no hook or file of theirs gives it, so their
  Context shows tokens only.
- A command palette or actions in the column other than folding a section, the subagent list's
  `more…` and `show less`, and opening a subagent (sub-specs 08 to 10, asked by the user on
  7 Dec 2026).
- A Claude Code MCP list: Claude Code has no live source for one.
- A column for an agent without deck's hooks (decision 10).
- Keeping the column's data across a daemon restart: it refills on the agent's next report.
- Cost, lines changed, the prompt cache or a PR badge: not in the screenshot.
- Windows.

## Decisions

Decisions 1 to 10 come from the user on 6 Dec 2026; the rest are the lead's (`(lead)`), open to
change.

1. **One Context block, from the session (user).** The plain `Context` block at the top of the
   screenshot is dropped. The Context section shows the session's context as the agent reports
   it, the same way for every agent: its tokens, and the used share and a one-colour bar when the
   agent gives the window. The screenshot's plugin rows (Hygiene, Historian, Memories, Status)
   and its coloured categories are not shown.
2. **Hide what an agent cannot supply (user).** A row the agent cannot supply is left out, and so
   is a section with nothing in it (Subagents while no subagent ran). While deck waits for an
   agent's first report of a part it will fill, that part shows a muted `…`.
3. **Status lines are never touched (user).** deck never writes, replaces or chains a status-line
   setting of any agent. Every value comes from hooks, the agents' own commands and files, and
   OpenCode's plugin API.
4. **Nothing depends on one machine's setup (user).** deck reads only what the agents themselves
   offer and its own data. No third-party plugin's data, no custom provider, no profile names, no
   credentials. The agents' own session files and command output are read even where their
   format is not documented: Claude Code's transcripts and subagent files (the user chose to keep
   reading them), the Antigravity transcript its hooks point to (the user refused a Context
   section-less Antigravity: "unnaceptable!"), and the output of `claude -p /usage` and `agy
   usage --json`. Each reader treats every field as optional and fails quietly.
5. **A Provider block with the usage limits (user).** Header `Provider: <name>`, then the model
   and effort, one usage line per limit window and when it resets. The limits come from the
   agents' own usage commands (decision 12); OpenCode reports none of its own, so its block shows
   the limits of the account its provider uses when deck can ask for them (sub-spec 08, asked by
   the user on 7 Dec 2026), else no usage rows. There is no Profile header.
6. **Right of each agent terminal (user).** Each terminal with an agent gets its own column on its
   right, inside its own rect of the grid; the terminal gets narrower (the agent sees the new size). It hides
   by itself while the terminal would keep fewer than 80 columns, and comes back when there is
   room.
7. **Config, a key, fixed width (user).** `[agent_sidebar] enabled = true` and `width = 40`; the
   new action `toggle_agent_sidebar` hides or shows the focused terminal's column; a click on a
   section header folds it. Not draggable. The hidden choice and the folds last until the terminal
   closes.
8. **OpenCode's own sidebar stays the user's to turn off (user).** deck never edits OpenCode's
   settings; the docs say to set `session.sidebar` to `"hide"` in OpenCode's `cli.json`, and
   `deck hooks status` warns while it is not `"hide"`.
9. **Theme roles (user).** Every colour in the column is a theme role (`accent`, `ok`, `warning`,
   `error`, `muted` and DECK-58's shades), not the screenshot's colours, so the column follows
   each user's theme.
10. **Only for agents with deck's hooks (user).** The column is shown for a terminal whose agent
    state has had a hook event (`TerminalView.hooked`, kept through the fallback to the process
    state, sub-spec 01). An agent found only by its process name gets no
    column: it would have nothing to show but the directory.
11. **One new wire type, sent apart from the session view (lead).** A new pure module
    `deck_core::agent_info` holds `AgentInfo` (title, version, context, MCP, provider, meters,
    subagents) with its bounds and update rules. Updates arrive as the new
    `Request::AgentInfo { terminal, kind, session_id, update }`; clients get the new
    `ServerMsg::AgentInfo { terminal_id, info, branch }`, throttled per terminal, never inside
    `SessionView` (it changes often and is too big to resend with every view). Not persisted, not
    logged. `PROTOCOL_VERSION` goes up by one, once, in sub-spec 01 (the next free number at
    merge).
12. **Usage limits from the agents' own usage commands (lead).** The way existing tools such as
    CodexBar read limits without credentials: the daemon runs the agent's own CLI, which uses the
    agent's own login inside its own process. Claude Code: `claude -p /usage
    --no-session-persistence --strict-mcp-config --settings '{"disableAllHooks":true}'`, its text
    parsed. Antigravity: `agy usage --json`, with `AGY_CLI_DISABLE_AUTO_UPDATE=true`. Neither
    calls a model. The program is the first word of `[agents.<kind>] command`. They run as the
    agent listing's commands do (`~` as working directory, the environment of the session whose
    terminal triggered the run, a time and output limit, never under the state lock). They run
    after every answer of a hooked terminal of that kind and when a terminal becomes hooked, as
    background tasks that nothing waits on, one in flight per kind with at most one more queued
    (the user asked for every answer: "5 min its a lot of time"). Limits are per account, so one
    answer serves every terminal of that kind. `[agent_sidebar] usage = false` turns them off.
13. **Everything else arrives through `deck agent-event` (lead).** No new command and no new hook
    or plugin setting: the hooks and the OpenCode plugin already run `deck agent-event`, which now also
    reduces their payloads to the fields the column shows and sends them as `Request::AgentInfo`
    (privacy: never a path, a prompt text beyond the first-prompt rule, a message or a tool's
    input). The OpenCode plugin's snapshot is one more synthetic event of its own, as
    `deck.text` is today.
14. **The branch is read by the daemon (lead).** For every terminal with an agent, the daemon
    finds the repository above the terminal's cwd (`.git` directory or `gitdir:` file) and reads
    `HEAD` (the branch, or `@` and 7 hex digits when detached), when an agent state appears, on a
    cwd change and on the 5 s cwd tick, off the async workers; no `git` process.
15. **Subagent errors only where an agent reports them (lead).** OpenCode reports a failed
    subagent and Antigravity a failed `invoke_subagent` call; Claude Code reports only running and
    done, so its subagents are never marked failed (decision 2). (The section's tally was removed
    by sub-spec 11.)
16. **The column is carved by one pure function (lead).** `deck_core::layout::agent_split(rect, n,
    area, gaps, width)` splits a terminal's rect (its title row, gaps and padding decided by the
    terminal count, the panel area and the config's `gaps` and `padding`, with no padding since
    the terminal runs an agent, as the PTY size is, never by the client's look) into the
    terminal's inner rect and the column, or leaves it
    whole when fewer than 80 terminal columns or 8 rows would remain. The daemon (PTY size) and
    the client (drawing) both call it with the same inputs, as they call `layout` today. The
    column is shown for a hooked terminal (decision 10) whose column is not
    hidden, while `[agent_sidebar] enabled`.
17. **No selection in the column (lead; changed by sub-spec 11, 7 Dec 2026: the subagent the agent
    shows gets the selected-row style).** The column has no selectable rows, so DECK-58's
    selection colour does not appear in it; the header under the pointer gets DECK-58's hover (`element`; the `hover`
    role in the bordered look), the bars
    use `accent`, the running subagent's loader is the sidebar's own (`accent`, sub-spec 08), and DECK-58's command palette lists
    `toggle_agent_sidebar`.

## Sub-specs

| Sub-spec                              | Type       | Crate                                  | Summary                                                                                             | Depends | Status |
| ------------------------------------- | ---------- | -------------------------------------- | --------------------------------------------------------------------------------------------------- | ------- | ------ |
| [01](01-info-model.md)                | foundation | deck-core, deck-daemon                 | `AgentInfo`, the protocol and config, the daemon's store and throttle, the branch, the toggle       | —       | done   |
| [02](02-column.md)                    | shippable  | deck-core, deck-daemon, deck-tui       | The column: carving, PTY size, frame, title, folding, directory and branch, icons, the key          | 01      | done   |
| [03](03-claude-status.md)             | shippable  | deck, deck-core, deck-daemon, deck-tui | Claude Code's hooks and transcript, the daemon's usage command; the Context and Provider sections   | 02      | done   |
| [04](04-claude-subagents.md)          | shippable  | deck, deck-core, deck-tui              | Claude Code's subagent hooks and metadata; the Subagents section                                    | 03      | done   |
| [05](05-antigravity.md)               | shippable  | deck, deck-core, deck-daemon, deck-tui | Antigravity's hooks, MCP configuration and `agy usage`; the MCP section                             | 04      | done   |
| [06](06-opencode.md)                  | shippable  | deck, deck-core                        | OpenCode's session snapshot from deck's plugin; `deck hooks status` warns about OpenCode's sidebar  | 05      | done   |
| [07](07-reference-look.md)            | shippable  | deck-tui, deck                         | The column drawn like the user's reference: glyphs, spacing, Subagents rows, scrolling              | 06      | done   |
| [08](08-subagent-list-and-quota.md)   | shippable  | deck-tui, deck-daemon, deck, deck-core | Newest-first list of 7 with more/less, a loader, rows reordered, OpenCode's quota on `claude-agent` | 07      | done   |
| [09](09-open-a-subagent.md)           | shippable  | deck-core, deck-daemon, deck-tui, deck | A click on an OpenCode subagent opens its session                                                   | 08      | done   |
| [10](10-open-a-subagent-by-keys.md)   | shippable  | deck-core, deck-daemon, deck           | A click on a Claude Code or Antigravity subagent opens it by typing into the agent                  | 09      | done   |
| [11](11-resize-and-shown-subagent.md) | shippable  | deck-core, deck-daemon, deck-tui, deck | A resizable column, no tally, the shown subagent highlighted and a row back to the main agent       | 10      | done   |
| [12](12-fast-claude-usage.md)         | shippable  | deck-core, deck-daemon                 | Claude Code's usage limits read from `/usage` in a hidden interactive run, in seconds               | 03      | done   |

### Build order

The user chose on 6 Dec 2026 to start before DECK-58 is merged. What needs nothing of DECK-58 is
built first: sub-spec 01, then the data stage of sub-specs 03, 04, 05 and 06 in that order (the
hooks' reports, the transcript and MCP readers, the usage commands, the plugin's snapshot, `deck
hooks status`). Each stage is reviewed and committed on its own. Once DECK-58 is merged into
`main` and `main` into this branch (`PROTOCOL_VERSION` renumbered then), sub-spec 02 is built,
then the drawing stage of 03, 04, 05 and 06. Each of those sub-specs says which requirements and
criteria belong to which stage.

## Affected docs

- `docs/features/agent-sidebar.md` (new): the column, its sections, where each field comes from
  per agent, the toggle and config, what shows when a value is missing (02 creates it; 03 to 06
  fill their sections and sources).
- `docs/features/agents.md`: the hooks section gains what `deck agent-event` now reports (03, 05),
  Claude Code's subagent hooks (04), the OpenCode plugin's snapshot (06) and the
  `session.sidebar` warning (06); the usage commands the daemon runs (03, 05).
- `docs/features/config.md`: `[agent_sidebar]` (01) and `toggle_agent_sidebar` (02).
- `docs/features/keys.md`: `prefix i` (02).
- `docs/features/layout.md`: the column inside a terminal's rect and the 80-column rule (02).
- `docs/features/privacy.md`: what the hooks and the plugin send to deck, that it is never saved
  or logged, the usage commands the daemon runs and what it keeps of their output (03, 05, 06).
- `docs/architecture.md`: Protocol (`Request::AgentInfo`, `ServerMsg::AgentInfo`,
  `Action::ToggleAgentSidebar`, `TerminalView.info_hidden` and `hooked`, `Config.agent_sidebar`,
  the version)
  and Agents (`agent_info`, the branch read) (01); Layout (`agent_split`) (02); Client (the
  column) (02); Agents (the usage commands) (03, 05).
- 08 to 10 (7 Dec 2026): `agent-sidebar.md` (the subagent list, the loader, OpenCode's quota,
  opening a subagent), `agents.md` (the usage sources by provider), `privacy.md` (the `open/`
  file, the screen reads of sub-spec 10), `architecture.md` (Protocol: `Provider.id`,
  `Action::OpenSubagent`; Agents: usage sources; the run dir's `open/`).
- `docs/index.md`: a row for `features/agent-sidebar.md` (02).
- `crates/deck-core/src/config/default.toml`: `[agent_sidebar]`, `toggle_agent_sidebar` (01, 02).
- `crates/deck-tui/assets/icons/README.md`: the new Hugeicons (02, 04).
- `docs/backlog.md`: DECK-59's row and note.

Reviewed by spec-reviewer on 6 Dec 2026.
