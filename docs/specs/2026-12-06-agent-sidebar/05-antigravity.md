---
type: shippable
status: draft
---

# 05 — Antigravity; the MCP section

## Scope

The user can try: with deck's hooks installed (`deck hooks install antigravity`, the hooks of
today), start `agy` in deck; the column shows the first prompt as the title, the Context section
(`691K tokens`, from the conversation's own transcript), `▶ MCP (3 active)` (unfolded: one row
per server), `Provider: Google` with the model and the quota meters from `agy
usage`, and the Subagents section while subagents run. Antigravity's settings are untouched.

Crates: `deck` (`agent_event.rs`: the Antigravity payload reduction, the transcript tail and the
MCP files), `deck-core` (the pure reducers, the transcript entry, `mcp_config.json` and `agy
usage` parsers), `deck-daemon`
(`server/usage.rs`: the Antigravity usage command), `deck-tui` (`agent_column.rs`: the MCP
section).

Start from `deck agent-event`'s Antigravity path, DECK-55's hooks, and sub-spec 03's
`server/usage.rs`.

## Requirements

Antigravity's own data only (overview decision 4): the hook fields of
<https://antigravity.google/docs/hooks>, the conversation's transcript those hooks point to
(`transcriptPath`, whose location the hooks doc documents and whose lines are not documented),
the MCP files of <https://antigravity.google/docs/mcp>, and the `agy usage` command. Nothing
comes from Antigravity's status line or settings.

### From the hooks (deck, deck-core)

1. For an Antigravity hook event, `deck agent-event` sends, after its `Request::AgentEvent` and
   inside the same 500 ms budget (and after the `PreToolUse` decision line it already prints
   first), one `Request::AgentInfo` with what the payload gives: `modelName` → `Provider { name:
   "Google", model }`, the model as Antigravity names it. The title stays deck's first prompt
   (from `lastUserInput`, as today): no hook gives a conversation title.
2. Subagents, from the documented `invoke_subagent` tool: a `PreToolUse` whose `toolCall.name`
   is `invoke_subagent` adds one `Running` subagent per entry of `toolCall.args.Subagents` (at
   most 16), with id `<toolCall.id>/<index>`, `title` = `Role`, `agent` = `TypeName`; a
   `PostToolUse` of that call with a non-empty `error` ends them `Failed`; a `Stop` with
   `fullyIdle: true` ends every running one `Done` (`EndRunning`). `Prompt` is never read. The
   docs do not say whether `PostToolUse` of `invoke_subagent` fires when the subagents start or
   when they finish, so only `fullyIdle` ends them `Done`; the worker records what a live `agy`
   does in the feature doc. Subagents get no model, effort or tokens (overview decision 2).
3. Context: on `PostInvocation` (after each model call) and `Stop`, after its `AgentEvent` send
   and inside the same 500 ms budget (Antigravity waits for its hooks, so the scan must stay well
   under it), `deck agent-event` reads `transcriptPath` backwards from its end, in 64 KiB steps up to 1 MiB
   (a line can be long: tool output is in it), and takes the last complete line whose `type` is
   `PLANNER_RESPONSE` or `CHECKPOINT` with a numeric `input_tokens`: → `Context { used, window: 0
   }`, and its `model` → the Provider's model when the event gave none. Whether `used` is
   `input_tokens` alone or plus `cache_read_tokens` is checked by the worker against a live `agy`
   (its built-in status line shows the context it counts) and recorded in the feature doc; the
   reader is a pure function of the line either way. Like Claude Code's, this format is the
   agent's own and not documented: a missing file, a truncated line, a field of another type or
   nothing found in 1 MiB gives no change, never an error. The path is used only to read; it is
   never sent, and nothing else of a line (its `content`, `thinking`, `tool_calls`) is read.
   The request carries the event's `conversationId` as its session id, so the daemon drops it
   when it is another conversation's (a subagent's, should subagents fire hooks in the same
   terminal; sub-spec 01 requirement 8); the worker records in the feature doc whether a live
   `agy`'s subagents fire hooks at all.
   Antigravity gives no context window, so the section shows tokens only, as for Claude Code
   (sub-spec 03 requirement 10).
4. MCP: on `SessionStart` and on `Stop`, `deck agent-event` reads the global
   `~/.gemini/config/mcp_config.json` and the workspace's `.agents/mcp_config.json` (each at most
   64 KiB): the workspace is the first of the payload's `workspacePaths` that contains `cwd`, else
   `cwd` itself when it is an absolute directory. Each server of an
   `mcpServers` object is `Enabled`, or `Disabled` when it has `"disabled": true`; a workspace
   server replaces a global one of the same name. Only names and that flag are read: URLs,
   commands, headers and environment never leave the files. No file → `Mcp(Some([]))`; a file that
   is not valid JSON → it is skipped, and when both are invalid `Mcp(None)` hides the section.
   The worker checks the file's keys against the MCP doc and records them in the feature doc.

### The usage command (deck-daemon, deck-core)

5. `server/usage.rs` runs, for Antigravity, the first word of `[agents.antigravity] command`
   (default `agy`) with `usage --json`, with `AGY_CLI_DISABLE_AUTO_UPDATE=true` added to the
   environment, by sub-spec 03 requirements 5, 6 and 8 (the same limits, background schedule,
   sharing and logging, for hooked Antigravity terminals: a run after every answer, which for
   Antigravity is a `Stop` hook, and when a terminal becomes hooked; output up to 256 KiB).
6. A pure `agent_info::parse_agy_usage(json) -> Option<Vec<Meter>>` reads
   `command.data.groups[]`, each with `name` and `buckets[]` (`window`, `remaining_fraction`,
   `reset_time`, `disabled`). A bucket that is disabled or has no `remaining_fraction` between 0
   and 1 is skipped. A meter per bucket: `percent = (1 - remaining_fraction) × 100`;
   `resets_at_ms` from `reset_time` (RFC 3339); `label` = the window (`5h`, `weekly` → `7d`,
   another cut to 8 characters) and the group's first word (`7d Gemini`, `5h Claude`). At most 6
   meters, the highest percents first. A top-level `status` other than `SUCCESS` or no group →
   `None`. The shape is the one `agy usage --json` printed with `agy` 1.5.23 (Notes); a field it
   does not know is ignored.

### The MCP section (deck-tui)

7. Header `▶ MCP` with `(<n> active)` muted after the name, where `n` counts `Connected` and
   `Enabled` servers. Folded by default (sub-spec 02). Unfolded: one row per server, the `Dot`
   icon in `ok` (`Connected`, `Enabled`), `warning` (`Pending`, `NeedsAuth`), `error` (`Failed`)
   or `muted` (`Disabled`), the name, and the status in words right-aligned and muted
   (`connected`, `enabled`, `starting`, `needs auth`, `failed`, `disabled`).

## Screen

`agy` with three servers, MCP unfolded, filled look, default width:

```text
░░Refactor the parser                 ░░
░░                                    ░░
░░▼ Context                           ░░
░░691K tokens                         ░░  ← number bold
░░                                    ░░
░░▼ MCP (3 active)                    ░░
░░● context7                   enabled░░
░░● deepwiki                   enabled░░
░░● grep                       enabled░░
░░                                    ░░
░░▼ Provider: Google                  ░░
░░gemini-3.6-flash-medium             ░░
░░● 7d Claude 100%  ● 5h Gemini 2%    ░░  ← error, ok
░░● 7d Gemini 0%                      ░░
░░resets in 15h 49m                   ░░  ← the highest meter's reset
░░                                    ░░
░░▼ Subagents                         ░░
░░● 1 run · ✓ 1 done                  ░░
```

## Acceptance criteria

- [ ] Transcript reader unit tests with fixtures written by the test (never a real user file): the
      last `PLANNER_RESPONSE` or `CHECKPOINT` wins, a 300 KiB line before it, a truncated last
      line, nothing in the last 1 MiB, a field of another type; no `content`, `thinking` or
      `tool_calls` text and no path in the request; a 1 MiB scan that finds nothing ends well
      under 100 ms on a debug build; an update from another conversation id is dropped.

- [ ] Reducer unit tests with the docs' example payloads: `modelName` → Provider; an
      `invoke_subagent` `PreToolUse` with two subagents, its `PostToolUse` with and without
      `error`, a `Stop` with `fullyIdle` true and false; `Prompt` never in the update.
- [ ] MCP reader tests: enabled and disabled servers, a workspace server replacing a global one,
      no files, one invalid file, both invalid; nothing but names and the flag in the change.
- [ ] `parse_agy_usage` tests: the Notes' output, a disabled bucket, a bucket without a fraction,
      `status` not `SUCCESS`, more than 6 buckets.
- [ ] Daemon test with a fake `agy` on `PATH`: it runs `usage --json` with
      `AGY_CLI_DISABLE_AUTO_UPDATE=true`, once per `Stop` and in the background (sub-spec 03's
      schedule); Antigravity terminals get the meters, Claude Code terminals do not.
- [ ] End-to-end: a fake `agy` sends hook events with fixture payloads and MCP files in a temp
      `HOME`, and the fake usage command answers; the capture shows the Screen's sections.
- [ ] Drawing unit tests: the MCP header count, folded and unfolded, each status colour.
- [ ] `docs/features/agents.md` (what `deck agent-event` reports for Antigravity; the usage
      command), `docs/features/agent-sidebar.md` (MCP, Antigravity's sources, what is not shown
      and why) and `docs/features/privacy.md` (the transcript fields read, that the path is never
      sent and `content`, `thinking` and `tool_calls` are never read; the MCP files' names and
      flag only; the usage command) are updated.
- [ ] `cargo clippy -p deck -p deck-core -p deck-daemon -p deck-tui --all-targets -- -D warnings`
      and `just test-crate` for each pass.

## Tests

- `deck-core`: the hook reducer, the transcript entry, the MCP parser, `parse_agy_usage`.
- `deck`: the transcript tail and the MCP file reading.
- `deck-daemon`: the usage runner with a fake `agy`.
- `deck-tui`: the MCP section.
- End-to-end: the scenario above.

## Notes

- `agy usage --json` (`agy` 1.5.23, 6 Dec 2026) printed, shortened:

  ```json
  {
    "status": "SUCCESS",
    "command": {
      "name": "usage",
      "data": {
        "groups": [
          {
            "name": "Gemini Models",
            "buckets": [
              {
                "id": "gemini-weekly",
                "window": "weekly",
                "remaining_fraction": 1,
                "reset_time": "2026-12-13T07:18:33Z"
              },
              {
                "id": "gemini-5h",
                "window": "5h",
                "remaining_fraction": 1,
                "reset_time": "2026-12-06T12:18:33Z"
              }
            ]
          },
          {
            "name": "Claude and GPT models",
            "buckets": [
              {
                "id": "3p-weekly",
                "window": "weekly",
                "remaining_fraction": 0,
                "reset_time": "2026-12-06T23:07:49Z"
              },
              { "id": "3p-5h", "window": "5h", "disabled": true, "remaining_fraction": 1 }
            ]
          }
        ]
      }
    }
  }
  ```

  It made no model call (`num_turns` 0, no tokens). `usage` is listed in `agy --help`
  ("Show account quota usage"); Google added non-interactive usage reports in 1.1.11
  (<https://antigravity.google/changelog>); CodexBar reads the same report
  (<https://github.com/steipete/CodexBar/blob/main/docs/antigravity.md>), and sets
  `AGY_CLI_DISABLE_AUTO_UPDATE=true` so a probe never starts an update.

- The transcript's model replies (`agy` 1.5.23, 6 Dec 2026) are lines like `{"type":
  "PLANNER_RESPONSE", "model": "claude-sonnet-5-5-medium", "input_tokens": 691487,
  "cache_read_tokens": 9166, "output_tokens": 415, ...}`; `CHECKPOINT` lines carry the same
  counts. The file can be several MiB, hence the backwards read.
- `agy` runs a `PreToolUse` hook before every tool; the subagent reduction adds no wait to it:
  the decision line is still printed first.
