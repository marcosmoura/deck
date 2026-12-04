---
type: foundation
status: draft
---

# 02 — Hook events, activity and conversation listing

## Scope

The pure logic behind Antigravity's hook events and its restore column, all in `deck-core`: which
events are installed, what each one says about the agent, the one-line activity, and how a saved
conversation becomes an `AgentSession`. Nothing is installed or shown yet. Owning crate:
`deck-core`.

Files to start from: `crates/deck-core/src/agents.rs`, `crates/deck-core/src/agents/describe.rs`,
`crates/deck-core/src/agent_sessions.rs`.

## Requirements

1. `hook_events(AgentKind::Antigravity)` returns `SessionStart`, `PreInvocation`, `PostInvocation`,
   `PreToolUse`, `PostToolUse` and `Stop`, in that order. The existing Claude list and OpenCode's
   empty list do not change.
2. A new `map_antigravity_event(event: &str, payload: &Value) -> Option<HookUpdate>` in `agents.rs`
   reads only these camelCase fields: `conversationId`, `lastUserInput`, `toolCall` (`name`,
   `args`) and `fullyIdle`. It maps them as in Decision 5 of the overview:
   `SessionStart` → `idle`, `PreInvocation`/`PostInvocation`/`PreToolUse`/`PostToolUse` → `working`
   except `PreToolUse` of `ask_question` → `waiting`, `Stop` with `fullyIdle: false` → `working`,
   `Stop` with `fullyIdle: true` → `idle`. A missing or non-boolean `fullyIdle` counts as false, so
   an unusual payload never reports the agent as finished early. Unknown events and a missing or
   non-object payload give `None`. Every mapped update carries `conversationId` as its session id. `lastUserInput` is sent
   as the prompt only on `SessionStart` and `PreInvocation` (the first line, at most 200 characters,
   clipped by the CLI in sub-spec 03), so an ordinary tool event does not carry the user's text.
3. A new `describe_antigravity_hook(event: &str, payload: &Value) -> Activity` in
   `agents/describe.rs` builds the line, at most 400 characters and one line, from this whitelist:

   | Event / tool                           | Line                                                                       |
   | -------------------------------------- | -------------------------------------------------------------------------- |
   | `SessionStart`                         | cleared                                                                    |
   | `PreInvocation`                        | `thinking`                                                                 |
   | `PostInvocation`, `PostToolUse`        | kept                                                                       |
   | `PreToolUse` `run_command`             | `running <first line of args.CommandLine>`                                 |
   | `PreToolUse` `read_file`               | `reading <basename of args.Path>`                                          |
   | `PreToolUse` `write_file`, `edit_file` | `editing <basename of args.Path>`                                          |
   | `PreToolUse` `search_web`              | `searching the web`                                                        |
   | `PreToolUse` `ask_question`            | `asking: <first line of args.questions[0].question>` [`asking a question`] |
   | `PreToolUse` `invoke_subagent`         | `dispatching <args.Subagents[0].Role or TypeName>` [`dispatching agent`]   |
   | `PreToolUse` `call_mcp_tool`           | `using <args.ServerName> <args.ToolName>` [`using MCP tool`]               |
   | `PreToolUse` other                     | `using <toolCall.name>` [`using a tool`]                                   |
   | `Stop` with `fullyIdle: false`         | `waiting for background tasks`                                             |
   | `Stop` with `fullyIdle: true`          | `done`                                                                     |

   Missing fields give the bracketed plainer wording. Reuse `first_line`, `file_name` and the
   existing `Activity` variants; a file name is the last path component only. Never read `content`
   of a transcript, a tool result, the rest of a command or a file, a transcript path, or more than
   the first line of a question or prompt.

4. `agent_sessions::parse_antigravity(id: &str, head: &[u8], mtime: u64, cwd: PathBuf) ->
   Option<AgentSession>` parses the head of a `transcript.jsonl`: JSON lines with a `type` and a
   string `content`. The title is the first non-blank line of the first `USER_INPUT` record, run
   through the existing one-line title rule (control characters to spaces, whitespace collapsed,
   80 cells with `…`). `id` must be a UUID-shaped, `valid_session_id` string; `cwd` must be
   absolute; `updated` is `mtime`. With no usable user prompt it returns `None`, as `parse_claude`
   and the OpenCode parser do; an empty row is never shown. A malformed line is skipped, not fatal.
   The function is pure and takes no environment.
5. The existing `describe_hook` and `map_hook_event` keep their Claude behaviour and gain an
   explicit `Antigravity` arm returning `Activity::Keep` and `None` respectively; their wildcard
   arms would otherwise read an Antigravity `PreToolUse` as Claude's. A test asserts that.

## Acceptance criteria

- [ ] The installed event list is exactly the six Antigravity events; the table in requirement 3
      has a unit test covering every row and the bracketed fallbacks.
- [ ] Every status row of requirement 2 has a unit test, including `Stop` with both `fullyIdle`
      values, a missing or non-boolean `fullyIdle`, and `ask_question` waiting.
- [ ] A payload with a 10,000-character command, question or prompt produces one line within the
      400-character activity cap and a prompt that the CLI can clip to 200.
- [ ] `parse_antigravity` is tested with a real shaped fixture: a `USER_INPUT` line, a tool line
      with nested JSON, a cut-off line, an empty file (returns `None`), a bad id and a relative cwd.
- [ ] `cargo fmt -p deck-core`, `cargo clippy -p deck-core --all-targets -- -D warnings` and
      `just test-crate deck-core` pass.

## Tests

Unit tests in `crates/deck-core/src/agents.rs`, `crates/deck-core/src/agents/describe.rs` and
`crates/deck-core/src/agent_sessions.rs`. Fixtures are inline JSON in the test modules; no live
`agy` session and no read of the user's real transcripts.

## Notes

The transcript fields were checked on 4 Dec 2026 on `agy` 1.5.23: records carry `type`, `content`,
`created_at`, `step_index`, `source` and `status`; a user record's `type` is `USER_INPUT` and its
`content` is a string. The cache file maps an absolute workspace path to the latest conversation
id, and those ids and the `brain/<id>` directory names are UUID-shaped. Neither shape is a
published schema, so a parse that finds nothing skips that conversation; the UUID check also keeps
an arbitrary directory name out of the restore column even though `valid_session_id` alone would
allow it.
