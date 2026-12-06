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
included."

After this spec, every terminal that runs Claude Code, OpenCode or Antigravity has deck's own
**agent column** on its right, in the screenshot's layout, top to bottom:

1. the session title, bold;
2. **Context** (foldable): the context's used share and tokens, with a bar; with OpenCode's Magic
   Context plugin, its version, its threshold, a bar coloured by category and the rows Hygiene,
   Historian, Memories and Status (the screenshot's first, plain Context block is left out);
3. **MCP** (foldable, folded by default): `n active`, and one row per server when unfolded;
4. **Profile** (foldable): the profile or the provider, the model and effort, the usage limits
   (`● 7d 9%`) and `resets in 6d 8h`;
5. **Subagents** (foldable): the `run · done · errors` tally, then per subagent its status, number,
   title and clock, a timeline rule, and its agent, model, effort and tokens;
6. the directory and git branch at the bottom (`~/Projects/deck:main`).

A row or section the agent cannot supply is left out. The column is drawn in DECK-58's look and
its icons are Hugeicons images where the outer terminal shows images, glyphs elsewhere.

### Where each field comes from

Researched on 6 Dec 2026 with Claude Code 2.1.335, OpenCode 2.4.4 and Antigravity (`agy`) 1.5.23
installed. "Status line" is the agent's custom status-line command, which gets the session's state
as JSON on stdin.

| Field                                     | Claude Code                                                                                          | OpenCode                                                                                | Antigravity                                                            |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Title                                     | status line `session_name`; else deck's first prompt                                                 | plugin: `data.session.get(id).title`                                                    | status line `conversation_title`; else deck's first prompt             |
| Context used, window                      | status line `context_window.total_input_tokens`, `context_window_size`                               | plugin: last assistant message's tokens, the model's context limit                      | status line `context_window.total_input_tokens`, `context_window_size` |
| Magic Context rows, threshold, categories | —                                                                                                    | Magic Context's local RPC, `sidebar-snapshot`                                           | —                                                                      |
| MCP servers                               | — (no live source)                                                                                   | plugin: `data.location.mcp.server`                                                      | `~/.gemini/config/mcp_config.json` (configured, enabled)               |
| Provider, model, effort                   | `Anthropic`; status line `model.display_name`, `effort.level`                                        | plugin: the session's provider and model, its variant                                   | `Google`; status line `model.display_name`, `model.effort`             |
| Usage limits                              | status line `rate_limits.five_hour`, `seven_day` (subscribers only)                                  | provider `claude-agent`: Claude Code's last report, with its age; other providers: none | status line `quota` buckets                                            |
| Profile name                              | `deck agent-info --profile` (new)                                                                    | the same                                                                                | the same                                                               |
| Subagents                                 | hooks `SubagentStart`, `SubagentStop`; `subagents/agent-<id>.meta.json`, its transcript's last usage | plugin: `data.session.family`, each child's messages and outcome                        | status line `subagents` (name, role, status)                           |
| Directory, branch                         | deck: the terminal's cwd and the repository's `HEAD`                                                 | the same                                                                                | the same                                                               |

Sources:

- Claude Code status line: <https://code.claude.com/docs/en/statusline> (fields, when it runs,
  `rate_limits` only for Pro, Max and Ultra subscribers after the first response, one `statusLine`
  per settings file). Hooks: <https://code.claude.com/docs/en/hooks> (`SubagentStart` with
  `agent_id`, `agent_type`; `SubagentStop` with `agent_transcript_path` "stored in a nested
  `subagents/` folder"; `SessionStart` `model`, `session_title`; no hook lists MCP servers).
  Transcripts (`~/.claude/projects/<project>/<session>.jsonl`, assistant entries with
  `message.model` and `message.usage`; `<session>/subagents/agent-<id>.meta.json` with
  `agentType`, `description`, `model`, `effort`, `finished`) were read on this machine; they are
  not documented and may change.
- OpenCode: the TUI plugin context of `@opencode/plugin` 2.4.2, `dist/tui/context.d.ts`
  (`Data.session.{get, root, family, status, message.list}`, `Data.location.{mcp.server, model,
  provider, vcs}`); the `session.sidebar` setting (`"auto"` or `"hide"`) of
  <https://opencode.ai/v2/cli.json>. The screenshot's Profile and Subagents blocks are the user's
  own plugins (`~/Projects/dotfiles/tools/opencode/model-profiles`, `.../subagents`); the profile
  plugin gets the Claude limits from `https://api.anthropic.com/api/oauth/usage` with Claude Code's
  login token read from the Keychain, which deck must never do.
- Magic Context (`@cortexkit/opencode-magic-context` 0.49.116, the installed package's
  `src/tui/data/context-db.ts`, `src/shared/rpc-client.ts`, `src/shared/rpc-utils.ts`,
  `src/shared/rpc-types.ts`): its TUI is "a pure RPC client": a port file
  `~/.local/share/cortexkit/magic-context/rpc/<16 hex of a sha256 of the directory>/port-<port>-<id>.json`
  holds a port and a bearer token, and `POST http://127.0.0.1:<port>/rpc/sidebar-snapshot` returns
  a `SidebarSnapshot`. It runs in OpenCode, Pi and OMP only. This is not a public API.
- Antigravity status line: <https://antigravity.google/docs/cli/statusline> (`conversation_title`,
  `model.{display_name, effort}`, `context_window`, `version`; `stack_with_default`), and the
  fields seen in real payloads but not documented (`quota` buckets with `remaining_fraction` and
  `reset_in_seconds`, `subagents` with `name`, `role`, `status`):
  <https://agy-powerline.com/docs/payload>. The user has a status line of their own for `agy`
  today. `agy mcp list` and `~/.gemini/config/mcp_config.json` list the MCP servers.
- deck today: [agents](../../features/agents.md), [architecture](../../architecture.md#agents);
  the hooks `deck hooks install` writes; `TerminalView.cwd`; no model, tokens, subagent list or
  branch anywhere (`PROTOCOL_VERSION` 33).

## Builds on

- [DECK-58 tui-redesign](../2026-12-06-tui-redesign/00-overview.md): the `panel` and `element`
  shades, the filled and bordered looks (`App::filled()`), `surface.rs`, the hint format. DECK-58
  must be merged before this spec starts.
- [DECK-06 agent status](../2026-11-22-agent-status/00-overview.md),
  [DECK-13](../../backlog.md#deck-13) and [DECK-50 agent activity](../2026-11-26-agent-activity/00-overview.md):
  `deck agent-event`, `deck hooks`, the OpenCode TUI plugin, `Request::AgentEvent`, `AgentState`.
- [DECK-55 Antigravity](../2026-12-04-antigravity/00-overview.md): `agy` detection and hooks.
- [DECK-03 grid layout](../2026-11-22-grid-layout/00-overview.md): `layout::panel_rects`, which
  the daemon and the client both call.
- [DECK-12 agent logos](../2026-11-23-agent-logos/00-overview.md) and
  [DECK-20 builtin icons](../2026-11-23-builtin-icons/00-overview.md): icon masks, `icon_slot`,
  tiers.
- [DECK-04 persistence](../2026-11-22-persistence/00-overview.md): the 5 s cwd poll.

## Non-goals

- Changing OpenCode's own sidebar or settings: the user turns it off (decision 7).
- Reading any credential (Keychain, `~/.claude.json`, `auth.json`), or asking a provider for
  usage. Limits come only from what an agent reports to deck.
- Clicking a subagent to open its session, a command palette, or any action in the column other
  than folding a section.
- Magic Context for Claude Code or Antigravity (it does not run there), or a Claude Code MCP list.
- Keeping the column's data across a daemon restart: it refills on the agent's next report.
- Cost, lines changed, the prompt cache or a PR badge: not in the screenshot.
- Windows.

## Decisions

Decisions 1 to 8 come from the user on 6 Dec 2026; the rest are the lead's (`(lead)`), open to
change.

1. **Only Magic Context's Context block (user).** The plain `Context` block at the top of the
   screenshot is dropped; the second one stays, and for agents without Magic Context it shows
   only what every agent has (used share, tokens, a one-colour bar).
2. **Hide what an agent cannot supply (user).** A row the agent cannot supply is left out, and so
   is a section with nothing in it (Subagents while no subagent ran). While deck waits for an agent's first report, a row it will
   fill shows a muted `…`.
3. **Status lines, chained (user).** `deck hooks install` registers deck's status-line command for
   Claude Code and Antigravity. It gives deck the data, then runs the user's previous status-line
   command with the same input and prints its output, so the user's status line looks the same;
   `uninstall` puts the previous command back. Claude Code also gets `SubagentStart` and
   `SubagentStop` hooks; OpenCode's data comes from deck's OpenCode plugin.
4. **Magic Context in, OpenCode only (user).** deck's OpenCode plugin asks Magic Context's local
   RPC for the same snapshot its sidebar shows. When no server is found or the answer is not the
   shape deck knows, the block shows the context line every agent has.
5. **A provider block for every agent (user).** Header: the profile name and colour when one is
   known, else the provider. Then the model and effort, one usage line per limit window and
   `resets in …`. Claude Code's limits come from its status line, Antigravity's from its quota;
   OpenCode on the `claude-agent` provider reuses the limits Claude Code last reported, with
   their age; other OpenCode providers show no usage line.
6. **Right of each agent terminal (user).** Each terminal with an agent gets its own column on its
   right, inside its grid box; the terminal gets narrower (the agent sees the new size). It hides
   by itself while the terminal would keep fewer than 80 columns, and comes back when there is
   room.
7. **Config, a key, fixed width (user).** `[agent_sidebar] enabled = true` and `width = 40`; the
   new action `toggle_agent_sidebar` hides or shows the focused terminal's column; a click on a
   section header folds it. Not draggable. The hidden choice and the folds last until the terminal
   closes.
8. **OpenCode's own sidebar stays the user's to turn off (user).** deck never edits OpenCode's
   settings; the docs say to set `session.sidebar` to `"hide"` in OpenCode's `cli.json`, and
   `deck hooks status` warns while it is not `"hide"`.
9. **One new wire type, sent apart from the session view (lead).** A new pure module
   `deck_core::agent_info` holds `AgentInfo` (title, version, context, Magic Context, MCP,
   provider, subagents) with its bounds and update rules. Updates arrive as the new
   `Request::AgentInfo { terminal, kind, update }`; clients get the new
   `ServerMsg::AgentInfo { terminal_id, info }`, throttled per terminal, never inside
   `SessionView` (it changes too often and is too big to resend with every view). Not persisted,
   not logged. `PROTOCOL_VERSION` goes up by one, once, in sub-spec 01 (DECK-58 also raises it,
   so this is the next free number at merge).
10. **One entry for every agent's data (lead).** A new hidden command `deck agent-status --agent
    <claude|opencode|antigravity> [--then <command>]` reads a JSON object on stdin (an agent's
    status-line payload, or the OpenCode plugin's snapshot), cuts it down to the fields the column
    shows (privacy: never a path, a prompt or a message), sends it as `Request::AgentInfo` for
    `DECK_TERMINAL_ID`, and, with `--then`, runs that command with `/bin/sh -c`, the same stdin
    and environment, and prints its output and exits with its status. The send has a 500 ms
    budget that never ends the process, so it can neither delay nor cut the chained command's
    output or exit status.
11. **The previous status line lives in deck's command (lead).** The user's command is kept as the
    single-quoted argument of `--then`, so `uninstall` restores it exactly and nothing is stored
    elsewhere. With no previous command, Claude Code's line prints nothing (Claude Code then drops
    some footer hints, such as `? for shortcuts`, which the docs say), and Antigravity's entry gets
    `stack_with_default: true` so its built-in line stays.
12. **The branch is read by the daemon (lead).** For every terminal with an agent, the daemon
    finds the repository above the terminal's cwd (`.git` directory or `gitdir:` file) and reads
    `HEAD` (the branch, or `@` and 7 hex digits when detached), when an agent state appears, on a cwd
    change and on the 5 s cwd tick, off the async workers; no `git` process.
13. **The column is carved by one pure function (lead).** `deck_core::layout::agent_split(rect, n,
    width)` splits a terminal's rect (its border decided by the terminal count, as the PTY size is
    today, never by the client's look) into the terminal's inner rect and the column, or leaves it
    whole when fewer than 80 terminal columns or 8 rows would remain. The daemon (PTY
    size) and the client (drawing) both call it with the same inputs, as they call `layout` today.
    The column is shown for a terminal with an agent state (process or hooks) whose column is not
    hidden, while `[agent_sidebar] enabled`.
14. **A profile name comes from a command (lead).** No agent reports a "profile": the user's
    OpenCode profile plugin keeps it in its private storage. The new command `deck agent-info
    --profile <name> [--color <#rrggbb>]` (sub-spec 07) sets it for `DECK_TERMINAL_ID`, so any plugin
    or script can (the user's own plugin can call it; that change is outside this repository).
    Without one, the header reads `Provider: <provider>`.
15. **Subagent errors only where an agent reports them (lead).** OpenCode reports a failed
    subagent; Claude Code and Antigravity report only running and done, so their tally leaves out
    `× n errors` (decision 2).
16. **No selection in the column (lead).** The column has no selectable rows, so DECK-58's accent
    selection does not appear in it; the header under the pointer gets `element`, the bars and the
    running spinner use `accent`, and the help lists `toggle_agent_sidebar` in DECK-58's hint
    format.

## Sub-specs

| Sub-spec                     | Type       | Crate                                  | Summary                                                                                             | Depends | Status |
| ---------------------------- | ---------- | -------------------------------------- | --------------------------------------------------------------------------------------------------- | ------- | ------ |
| [01](01-info-model.md)       | foundation | deck-core, deck-daemon                 | `AgentInfo`, the protocol and config, the daemon's store and throttle, the branch, the toggle       | —       | draft  |
| [02](02-column.md)           | shippable  | deck-core, deck-daemon, deck-tui       | The column: carving, PTY size, frame, title, folding, directory and branch, icons, the key          | 01      | draft  |
| [03](03-claude-status.md)    | shippable  | deck, deck-core, deck-tui              | `deck agent-status`, Claude Code's chained status line; the Context and Profile sections            | 02      | draft  |
| [04](04-claude-subagents.md) | shippable  | deck, deck-core, deck-tui              | Claude Code's subagent hooks and metadata; the Subagents section                                    | 03      | draft  |
| [05](05-antigravity.md)      | shippable  | deck, deck-core, deck-tui              | Antigravity's chained status line, quota, subagents and MCP; the MCP section                        | 04      | draft  |
| [06](06-opencode.md)         | shippable  | deck, deck-core, deck-daemon, deck-tui | OpenCode's plugin snapshot, Magic Context and its rows, the borrowed Claude limits                  | 05      | draft  |
| [07](07-profiles-warning.md) | shippable  | deck, deck-core                        | `deck agent-info --profile`, the Profile header; `deck hooks status` warns about OpenCode's sidebar | 06      | draft  |

## Affected docs

- `docs/features/agent-sidebar.md` (new): the column, its sections, where each field comes from
  per agent, the toggle and config, what shows when a value is missing (02 creates it; 03 to 07
  fill their sections and sources).
- `docs/features/agents.md`: the hooks section gains the status-line chaining (03, 05), Claude
  Code's subagent hooks (04), the OpenCode plugin's snapshot and Magic Context (06),
  `deck agent-status` (03), the `session.sidebar` warning (07).
- `docs/features/config.md`: `[agent_sidebar]` (01) and `toggle_agent_sidebar` (02).
- `docs/features/keys.md`: `prefix i` (02).
- `docs/features/layout.md`: the column inside a terminal's rect and the 80-column rule (02).
- `docs/features/privacy.md`: what the status line and the plugin send to deck, that it is never
  saved or logged, and the Magic Context RPC call (03, 06).
- `docs/features/control-api.md`: `deck agent-info` (07).
- `docs/architecture.md`: Protocol (`Request::AgentInfo`, `ServerMsg::AgentInfo`,
  `Action::ToggleAgentSidebar`, `TerminalView.info_hidden`, `Config.agent_sidebar`, the version)
  and Agents (`agent_info`, the branch read) (01); Layout (`agent_split`) (02); Client (the
  column) (02).
- `docs/index.md`: a row for `features/agent-sidebar.md` (02).
- `crates/deck-core/src/config/default.toml`: `[agent_sidebar]`, `toggle_agent_sidebar` (01, 02).
- `crates/deck-tui/assets/icons/README.md`: the new Hugeicons (02, 04).
- `docs/backlog.md`: DECK-59's row and note.

Reviewed by spec-reviewer on 6 Dec 2026.
