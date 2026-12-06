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
included." Reviewing the draft the same day, the user removed the Profile block and kept the
Provider block with the usage limits, and set the rule for every source: "This project is NOT
dependent on the user's config", and for the Context block, "You should read the session context.
Not Magic Context data!!!"

After this spec, every terminal that runs Claude Code, OpenCode or Antigravity has deck's own
**agent column** on its right, in the screenshot's layout, top to bottom:

1. the session title, bold;
2. **Context** (foldable): the session's used share of the context window, its tokens against the
   window, and a bar (the screenshot's first, plain Context block is left out);
3. **MCP** (foldable, folded by default): `n active`, and one row per server when unfolded;
4. **Provider** (foldable): the provider, the model and effort, the usage limits (`● 7d 9%`) and
   `resets in 6d 8h`;
5. **Subagents** (foldable): the `run · done · errors` tally, then per subagent its status, number,
   title and clock, a timeline rule, and its agent, model, effort and tokens;
6. the directory and git branch at the bottom (`~/Projects/deck:main`).

Every value comes from the agent itself (its hooks, its status-line data, OpenCode's own session
data, its own files) or from deck; none from another plugin, a custom provider or a credential. A
row or section the agent cannot supply is left out. The column is drawn in DECK-58's look and its
icons are Hugeicons images where the outer terminal shows images, glyphs elsewhere.

### Where each field comes from

Researched on 6 Dec 2026 with Claude Code 2.1.335, OpenCode 2.4.4 and Antigravity (`agy`) 1.5.23.
"Status line" is the agent's custom status-line command, which gets the session's state as JSON
on stdin.

| Field                   | Claude Code                                                                                          | OpenCode                                                           | Antigravity                                                            |
| ----------------------- | ---------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ---------------------------------------------------------------------- |
| Title                   | status line `session_name`; else deck's first prompt                                                 | plugin: `data.session.get(id).title`                               | status line `conversation_title`; else deck's first prompt             |
| Context used, window    | status line `context_window.total_input_tokens`, `context_window_size`                               | plugin: last assistant message's tokens, the model's context limit | status line `context_window.total_input_tokens`, `context_window_size` |
| MCP servers             | — (no live source)                                                                                   | plugin: `data.location.mcp.server`                                 | `~/.gemini/config/mcp_config.json` (configured, enabled)               |
| Provider, model, effort | `Anthropic`; status line `model.display_name`, `effort.level`                                        | plugin: the session's provider and model, its variant              | `Google`; status line `model.display_name`, `model.effort`             |
| Usage limits            | status line `rate_limits.five_hour`, `seven_day` (subscribers only)                                  | — (the plugin API reports none)                                    | status line `quota` buckets                                            |
| Subagents               | hooks `SubagentStart`, `SubagentStop`; `subagents/agent-<id>.meta.json`, its transcript's last usage | plugin: `data.session.family`, each child's messages and outcome   | status line `subagents` (name, role, status)                           |
| Directory, branch       | deck: the terminal's cwd and the repository's `HEAD`                                                 | the same                                                           | the same                                                               |

Sources:

- Claude Code status line: <https://code.claude.com/docs/en/statusline> (fields, when it runs,
  `rate_limits` only for Pro, Max and Ultra subscribers after the first response, one `statusLine`
  per settings file). Hooks: <https://code.claude.com/docs/en/hooks> (`SubagentStart` with
  `agent_id`, `agent_type`; `SubagentStop` with `agent_transcript_path` "stored in a nested
  `subagents/` folder"; `SessionStart` `model`, `session_title`; no hook lists MCP servers).
  Transcripts (`~/.claude/projects/<project>/<session>.jsonl`, assistant entries with
  `message.model` and `message.usage`; `<session>/subagents/agent-<id>.meta.json` with
  `agentType`, `description`, `model`, `effort`, `finished`) are Claude Code's own files; they
  are not documented and may change.
- OpenCode: the TUI plugin context of `@opencode/plugin` 2.4.2, `dist/tui/context.d.ts`
  (`Data.session.{get, root, family, status, message.list}`, `Data.location.{mcp.server, model,
  provider, vcs}`; nothing about usage limits); the `session.sidebar` setting (`"auto"` or
  `"hide"`) of <https://opencode.ai/v2/cli.json>. In the screenshot, the second Context block and
  the Profile, usage and Subagents blocks are drawn by third-party OpenCode plugins; deck reads
  none of them.
- Antigravity status line: <https://antigravity.google/docs/cli/statusline> (`conversation_title`,
  `model.{display_name, effort}`, `context_window`, `version`; `stack_with_default`), and the
  fields seen in real payloads but not documented (`quota` buckets with `remaining_fraction` and
  `reset_in_seconds`, `subagents` with `name`, `role`, `status`):
  <https://agy-powerline.com/docs/payload>. `agy mcp list` and `~/.gemini/config/mcp_config.json`
  list the MCP servers.
- deck today: [agents](../../features/agents.md), [architecture](../../architecture.md#agents);
  the hooks `deck hooks install` writes; `TerminalView.cwd`; no model, tokens, subagent list or
  branch anywhere (`PROTOCOL_VERSION` 33).

## Builds on

- DECK-58, the TUI redesign: the column uses its surface shades, its filled and bordered looks
  and its hint format. Its first spec was stopped and removed on 6 Dec 2026 and is being written
  again; the names this spec uses for it (`panel`, `element`, `App::filled()`, `surface.rs`, the
  end-to-end harness switch) come from that first draft. Before this spec starts they are checked
  against DECK-58's new spec, and this spec is updated (`docs(spec): update agent-sidebar`).
  DECK-58 must be merged first.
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

- Changing OpenCode's own sidebar or settings: the user turns it off (decision 8).
- Reading another plugin's data (its storage, server or files), a profile name, or anything about
  a provider that the agent itself does not report (decision 4).
- Reading any credential (Keychain, `~/.claude.json`, `auth.json`), or asking a provider for
  usage. Limits come only from what an agent reports to deck.
- Usage limits for OpenCode: OpenCode reports none.
- Clicking a subagent to open its session, a command palette, or any action in the column other
  than folding a section.
- A Claude Code MCP list: Claude Code has no live source for one.
- Keeping the column's data across a daemon restart: it refills on the agent's next report.
- Cost, lines changed, the prompt cache or a PR badge: not in the screenshot.
- Windows.

## Decisions

Decisions 1 to 8 come from the user on 6 Dec 2026; the rest are the lead's (`(lead)`), open to
change.

1. **One Context block, from the session (user).** The plain `Context` block at the top of the
   screenshot is dropped. The Context section shows the session's context as the agent reports
   it: the used share, the tokens against the window and a one-colour bar, the same for every
   agent. The screenshot's plugin rows (Hygiene, Historian, Memories, Status) and its coloured
   categories are not shown.
2. **Hide what an agent cannot supply (user).** A row the agent cannot supply is left out, and so
   is a section with nothing in it (Subagents while no subagent ran). While deck waits for an
   agent's first report of a part it will fill, that part shows a muted `…`.
3. **Status lines, chained (user).** `deck hooks install` registers deck's status-line command for
   Claude Code and Antigravity. It gives deck the data, then runs the status-line command that was
   there before, with the same input, and prints its output, so that status line looks the same;
   `uninstall` puts it back. Claude Code also gets `SubagentStart` and `SubagentStop` hooks;
   OpenCode's data comes from deck's OpenCode plugin.
4. **Nothing depends on one machine's setup (user).** deck reads only the agents' own sources
   (hooks, status-line data, OpenCode's session data, the agents' own files) and its own. No
   third-party plugin's data, no custom provider, no profile names, no credentials. A status-line
   command that was there before is kept by decision 3, whatever it is; deck assumes nothing else
   about it.
5. **A Provider block with the usage limits (user).** Header `Provider: <name>`, then the model
   and effort, one usage line per limit window and `resets in …`. Claude Code's limits come from
   its status line, Antigravity's from its quota; OpenCode reports none, so its block has no usage
   rows. There is no Profile header.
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
   `deck_core::agent_info` holds `AgentInfo` (title, version, context, MCP, provider, meters,
   subagents) with its bounds and update rules. Updates arrive as the new
   `Request::AgentInfo { terminal, kind, update }`; clients get the new
   `ServerMsg::AgentInfo { terminal_id, info, branch }`, throttled per terminal, never inside
   `SessionView` (it changes too often and is too big to resend with every view). Not persisted,
   not logged. `PROTOCOL_VERSION` goes up by one, once, in sub-spec 01 (the next free number at
   merge).
10. **One entry for every agent's data (lead).** A new hidden command `deck agent-status --agent
    <claude|opencode|antigravity> [--then <command>]` reads a JSON object on stdin (an agent's
    status-line payload, or the OpenCode plugin's snapshot), cuts it down to the fields the column
    shows (privacy: never a path, a prompt or a message), sends it as `Request::AgentInfo` for
    `DECK_TERMINAL_ID`, and, with `--then`, runs that command with `/bin/sh -c`, the same stdin
    and environment, and prints its output and exits with its status. The send has a 500 ms
    budget that never ends the process, so it can neither delay nor cut the chained command's
    output or exit status.
11. **The previous status line lives in deck's command (lead).** The previous command is kept as
    the single-quoted argument of `--then`, so `uninstall` restores it exactly and nothing is
    stored elsewhere. With no previous command, Claude Code's line prints nothing, and
    Antigravity's entry gets `stack_with_default: true` so its built-in line stays.
12. **The branch is read by the daemon (lead).** For every terminal with an agent, the daemon
    finds the repository above the terminal's cwd (`.git` directory or `gitdir:` file) and reads
    `HEAD` (the branch, or `@` and 7 hex digits when detached), when an agent state appears, on a
    cwd change and on the 5 s cwd tick, off the async workers; no `git` process.
13. **Subagent errors only where an agent reports them (lead).** OpenCode reports a failed
    subagent; Claude Code and Antigravity report only running and done, so their tally leaves out
    `× n errors` (decision 2).
14. **The column is carved by one pure function (lead).** `deck_core::layout::agent_split(rect, n,
    width)` splits a terminal's rect (its border decided by the terminal count, as the PTY size is
    today, never by the client's look) into the terminal's inner rect and the column, or leaves it
    whole when fewer than 80 terminal columns or 8 rows would remain. The daemon (PTY size) and
    the client (drawing) both call it with the same inputs, as they call `layout` today. The
    column is shown for a terminal with an agent state (process or hooks) whose column is not
    hidden, while `[agent_sidebar] enabled`.
15. **No selection in the column (lead).** The column has no selectable rows, so DECK-58's
    selection colour does not appear in it; the header under the pointer gets `element`, the bars
    and the running spinner use `accent`, and the help lists `toggle_agent_sidebar` in DECK-58's
    hint format.

## Sub-specs

| Sub-spec                     | Type       | Crate                            | Summary                                                                                            | Depends | Status |
| ---------------------------- | ---------- | -------------------------------- | -------------------------------------------------------------------------------------------------- | ------- | ------ |
| [01](01-info-model.md)       | foundation | deck-core, deck-daemon           | `AgentInfo`, the protocol and config, the daemon's store and throttle, the branch, the toggle      | —       | draft  |
| [02](02-column.md)           | shippable  | deck-core, deck-daemon, deck-tui | The column: carving, PTY size, frame, title, folding, directory and branch, icons, the key         | 01      | draft  |
| [03](03-claude-status.md)    | shippable  | deck, deck-core, deck-tui        | `deck agent-status`, Claude Code's chained status line; the Context and Provider sections          | 02      | draft  |
| [04](04-claude-subagents.md) | shippable  | deck, deck-core, deck-tui        | Claude Code's subagent hooks and metadata; the Subagents section                                   | 03      | draft  |
| [05](05-antigravity.md)      | shippable  | deck, deck-core, deck-tui        | Antigravity's chained status line, quota, subagents and MCP; the MCP section                       | 04      | draft  |
| [06](06-opencode.md)         | shippable  | deck, deck-core                  | OpenCode's session snapshot from deck's plugin; `deck hooks status` warns about OpenCode's sidebar | 05      | draft  |

## Affected docs

- `docs/features/agent-sidebar.md` (new): the column, its sections, where each field comes from
  per agent, the toggle and config, what shows when a value is missing (02 creates it; 03 to 06
  fill their sections and sources).
- `docs/features/agents.md`: the hooks section gains the status-line chaining (03, 05), Claude
  Code's subagent hooks (04), the OpenCode plugin's snapshot (06), `deck agent-status` (03), the
  `session.sidebar` warning (06).
- `docs/features/config.md`: `[agent_sidebar]` (01) and `toggle_agent_sidebar` (02).
- `docs/features/keys.md`: `prefix i` (02).
- `docs/features/layout.md`: the column inside a terminal's rect and the 80-column rule (02).
- `docs/features/privacy.md`: what the status line and the plugin send to deck, and that it is
  never saved or logged (03, 06).
- `docs/architecture.md`: Protocol (`Request::AgentInfo`, `ServerMsg::AgentInfo`,
  `Action::ToggleAgentSidebar`, `TerminalView.info_hidden`, `Config.agent_sidebar`, the version)
  and Agents (`agent_info`, the branch read) (01); Layout (`agent_split`) (02); Client (the
  column) (02).
- `docs/index.md`: a row for `features/agent-sidebar.md` (02).
- `crates/deck-core/src/config/default.toml`: `[agent_sidebar]`, `toggle_agent_sidebar` (01, 02).
- `crates/deck-tui/assets/icons/README.md`: the new Hugeicons (02, 04).
- `docs/backlog.md`: DECK-59's row and note.

Reviewed by spec-reviewer on 6 Dec 2026.
