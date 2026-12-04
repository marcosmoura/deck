---
branch: feat/antigravity
backlog: DECK-55
---

# Antigravity CLI as an agent

## Goal

Deck knows two coding agents today, Claude Code and OpenCode: it detects them by process, shows
their state and activity in the sidebar, starts and resumes their conversations, lists them in the
restore dialog and installs their hooks and skill. Asked on 4 Dec 2026: "Implement support for
Google Antigravity, in the same way of OpenCode and Claude". When asked which surface, the user
chose the `agy` CLI only, because the desktop app and IDE do not run as panels.

After this spec, a panel that runs `agy` behaves like a Claude Code or OpenCode panel: it has the
`antigravity` agent kind, process and hook states, an activity line, its own icon, a New-menu item,
a resume template, a restore column, and `deck hooks install antigravity` and
`deck skills install antigravity`.

## Builds on

- [DECK-06 agent status and resume](../2026-11-22-agent-status/00-overview.md): process detection,
  hook events, attention, `PanelLaunch::Agent` and resume templates.
- [DECK-11 restore agent sessions](../2026-11-22-agent-restore/00-overview.md): the session listing
  request and the restore dialog.
- DECK-31 agent skill (a simple task, no spec): `deck skills install`, described in
  `docs/features/control-api.md`.
- [DECK-12 agent logos](../2026-11-23-agent-logos/00-overview.md): the icon tiers and image masks
  the Antigravity mark has to fit.
- [DECK-50 agent activity](../2026-11-26-agent-activity/00-overview.md): the one-line activity the
  daemon keeps and the client shows under a sidebar row.

## Non-goals

- The Antigravity desktop app and IDE, ACP, and their conversation imports; only the `agy` CLI.
- Workspace hooks in `.agents/hooks.json` and plugin hooks: deck edits only the global hooks file.
- Making a stale hook harmless: remove deck's hooks before removing or moving the binary, because
  a `PreToolUse` handler that cannot run blocks Antigravity's tools.
- A `waiting` state for Antigravity's own permission prompt: Antigravity has no permission hook
  event, so only its `ask_question` tool can be recognised as needing the user.
- Bringing Codex back, changing how Claude Code or OpenCode behave, or a new CLI command beyond
  the existing `hooks`, `skills` and `agent-event` commands accepting `antigravity`.

## Decisions

1. **The `agy` CLI only (the user, 4 Dec 2026).** Full parity with the other two agents for that
   CLI: detection, hooks, status, activity, icon, start, resume, restore, skill, config and docs.
   The desktop app and IDE may share the hooks file but are not detected or listed.
2. **Where the hooks live (lead).** `deck hooks install antigravity` edits only
   `~/.gemini/config/hooks.json`, the global file the CLI, app and IDE all read (`HOME` from the
   environment deck runs with; no relocation variable exists in `agy` 1.5.23, checked 4 Dec 2026).
   Deck's hooks sit in one named group, `deck`, alongside the user's groups; workspace files are
   never touched. An existing group of that name is updated in place, other groups are left alone.
3. **Six events (lead).** `SessionStart`, `PreInvocation`, `PostInvocation`, `PreToolUse`,
   `PostToolUse` and `Stop` are the whole event list Antigravity offers (official hooks docs and
   `agy --help`, checked 4 Dec 2026). Tool events use `matcher: "*"`; the other four take handlers
   directly. Handlers are command hooks with an absolute `deck` path and a 10-second timeout; there
   is no `async` field in Antigravity hooks.
4. **Fail closed (lead).** A `PreToolUse` hook that prints no decision blocks the tool. So
   `deck agent-event --agent antigravity` prints `{"decision":"allow"}` for `PreToolUse` on every
   exit path, including a bad argument, an unreadable payload, no `DECK_TERMINAL_ID` and no daemon;
   other events print nothing, as today. `allow` delegates the tool call to Antigravity's own
   permission rules. The decision is written before the fallible work begins.
5. **Status (lead).** `SessionStart` → `idle`; `PreInvocation`, `PostInvocation`, `PreToolUse`
   and `PostToolUse` → `working`, except a `PreToolUse` of `ask_question` → `waiting`; `Stop` with
   `fullyIdle: false` → `working`, with `fullyIdle: true` → `idle`. `conversationId` is the session
   id; `lastUserInput` supplies the first prompt (first line, at most 200 characters, as for Claude
   Code). Antigravity has no `Notification`, `PermissionRequest`, `UserPromptSubmit` or
   `SessionEnd` event.
6. **Activity (lead).** A pure function in `deck-core` reads only named fields of `toolCall.args`
   and the event: the first line of `CommandLine`, the basename of `Path`, the first question, a
   subagent role, an MCP server and tool name. No file content, command output, transcript path,
   full prompt or tool input is sent. Lines follow the vocabulary of DECK-50 and are cut to 400
   characters; the daemon cleans them again as it does for every hook.
7. **Sessions (lead).** The listing reads
   `~/.gemini/antigravity-cli/cache/last_conversations.json` (an absolute workspace path → the
   latest conversation id) and the head of each conversation's
   `brain/<id>/.system_generated/logs/transcript.jsonl`. No child process is started: unlike
   OpenCode's listing, a transcript read cannot load a repository's plugins or MCP servers. The
   cache holds one conversation per workspace, so that is what the restore column shows. Resume
   uses `agy --conversation {session_id}` and `agy -c`.
8. **Icon (the user, 4 Dec 2026).** Like the other two agents, Antigravity gets a real mark, not a
   text-only stand-in. `IconKind::Antigravity` uses `✦` (U+2726) in the Unicode and Nerd Font
   tiers, and Google's official full-colour icon (`antigravity-icon__full-color.svg` from
   `antigravity.google`, provided by the user) as a 64×64 alpha mask in the image tier, cropped to
   the mark's bounds. It is always Antigravity's brand blue `#3186ff`, like Claude's orange, in
   every tier. `Icon::ALL` and `IconKind::ALL` grow by one; the asset's source, crop, generation
   command and Google trademark note go in `crates/deck-tui/assets/icons/README.md`. No new tool or
   dependency: `rsvg-convert` and the existing mask script make the mask outside the build.
9. **Wire (lead).** `AgentKind` gains a variant, so `PROTOCOL_VERSION` goes from 31 to 32 and the
   list in `docs/architecture.md` gains the new entry. No new message type or persisted field.

## Sub-specs

| Sub-spec                       | Type       | Crate     | Summary                                                             | Depends | Status |
| ------------------------------ | ---------- | --------- | ------------------------------------------------------------------- | ------- | ------ |
| [01](01-agent-model.md)        | foundation | core      | Agent kind, config defaults, icon, protocol bump                    | —       | done   |
| [02](02-hook-events.md)        | foundation | core      | Event mapping, activity lines and the conversation listing parser   | 01      | done   |
| [03](03-cli.md)                | shippable  | deck      | Hooks, skills, `agent-event` and shell completion for `antigravity` | 02      | done   |
| [04](04-status-and-restore.md) | shippable  | daemon    | Detection, hook status, conversation listing and resume             | 02, 03  | done   |
| [05](05-tui-and-e2e.md)        | shippable  | tui, deck | Third restore column, New menu item, icon drawing, end-to-end tests | 04      | done   |

## Affected docs

- `docs/features/agents.md`: the new agent in detection, hooks, activity, start, listing, resume
  and the restore dialog, with the limits above and the date the formats were checked.
- `docs/features/config.md`: `[agents.antigravity]` and its icon.
- `docs/features/completion.md`, `docs/features/control-api.md`: the third agent in the commands
  and `deck agent-event`; the fail-closed decision.
- `docs/features/privacy.md`, `docs/features/sidebar.md`, `docs/features/compatibility.md`:
  the transcript read, the icon and the manual checklist.
- `docs/architecture.md`: `AgentKind`, the protocol version, the listing source.
- `README.md`: `antigravity` in the agents the hooks and skills commands accept.
- `docs/backlog.md`: DECK-55's status, and the spec link once it is approved.

## Notes

Reviewed by spec-reviewer on 4 Dec 2026 (GLM 5.4, two passes). The first pass found three major
issues, all fixed: sub-spec 01 leaves every crate compiling, a conversation without a usable prompt
is skipped like the other two parsers, and the split gives the TUI its own sub-spec. The second
pass added a by-hand check against a real `agy` session and eight small corrections. After the
review, the user rejected the text-only icon, so sub-spec 05 adds Google's official mark as an
image asset and Antigravity's brand blue.
