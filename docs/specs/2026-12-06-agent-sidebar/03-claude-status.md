---
type: shippable
status: done
---

# 03 — Claude Code: title, context, provider and usage limits

## Scope

The user can try: with deck's hooks installed (`deck hooks install claude`, the hooks of today),
start `claude` in deck and send a prompt; the column shows the session title, the Context section
(`123K tokens`) and the Provider section (`Provider: Anthropic`, the model and effort, and on a
Claude subscription `● 5h 12%  ● 7d 13%` with `resets Dec 12 at 9:59am`). Claude Code's settings,
status line included, are untouched.

Crates: `deck` (`agent_event.rs`: the payload and transcript reduction for Claude Code),
`deck-core` (the pure reducers, the `/usage` text parser, the short model name), `deck-daemon`
(new `server/usage.rs`: the usage command), `deck-tui` (`agent_column.rs`: the Context and
Provider sections).

Start from `deck agent-event`'s Claude Code path (`crates/deck/src/agent_event.rs`, its stdin
reading and 500 ms budget), the agent listing's process rules (`server/listing.rs`), and sub-spec
02's `agent_column.rs`.

## Build order

Built in two stages (overview, Build order). The sub-spec is `in-progress` between them and
`done` after the second.

- **Data, before DECK-58 is merged:** requirements 1 to 8; the acceptance criteria on the hook reducer, the transcript reader, the short model name, `parse_claude_usage` and the daemon's usage runner; `docs/features/agents.md` and `docs/features/privacy.md`. Crates `deck-core`, `deck` and `deck-daemon`.
- **Drawing, after sub-spec 02:** requirements 9 to 12; the drawing unit tests, the end-to-end capture and `docs/features/agent-sidebar.md`. Crate `deck-tui`.

## Requirements

### From the hooks (deck, deck-core)

1. For a Claude Code hook event, `deck agent-event` sends, after its `Request::AgentEvent` and
   inside the same 500 ms budget, one `Request::AgentInfo` with what the payload gives, when it
   gives anything: `session_title` (non-empty; on `SessionStart` and `UserPromptSubmit`, so a `/rename`
   shows at the next prompt) → `Title`; `SessionStart`'s
   `model` and any event's `effort.level` → `Provider { name: "Anthropic", model, effort }`.
   Every field is optional; a missing one is left out of the change. Field names from
   <https://code.claude.com/docs/en/hooks> as of 6 Dec 2026. The reduction is a pure function
   in `deck-core` of the payload, the transcript entry of requirement 2 and `now_ms`.
2. On `SessionStart`, `PostToolUse` and `Stop` of the main session (no `agent_id`), `deck
   agent-event` reads the last 64 KiB of `transcript_path` and takes the last complete line that
   is an `assistant` entry outside a sidechain with a `message.usage`: `input_tokens +
   cache_creation_input_tokens + cache_read_input_tokens + output_tokens` → `Context { used,
   window: 0 }`, and `message.model` → the Provider's model (it wins over `SessionStart`'s, which
   can be an alias). The format is Claude Code's own, not documented (overview decision 4): a
   missing file, a truncated last line, a field of another type or a parse error gives nothing
   for that field, never an error. The path is used only to read; it is never sent.
3. A model id is shown in a short form by a pure helper: `claude-opus-5-5` → `Opus 5.5` (drop
   `claude-`, a trailing 8-digit date and a `[1m]`-style suffix, words capitalised, number parts
   joined with `.`); an alias (`opus`) is capitalised; anything else is kept as it is. Sub-spec
   04 reuses it.
4. `Provider` changes merge: a change sets the fields it has and keeps the others (sub-spec 01
   requirement 2 is read that way for `Provider`), so the effort of one event and the model of
   another both stay.

### The usage command (deck-daemon, deck-core)

5. New `server/usage.rs` runs the agents' usage commands (overview decision 12). For Claude Code:
   the first word of `[agents.claude] command` (default `claude`) with `-p /usage
   --no-session-persistence --strict-mcp-config --settings {"disableAllHooks":true}` as separate
   arguments, no shell, stdin closed, `DISABLE_AUTOUPDATER=1` added to the environment (so a run
   never starts an update; <https://code.claude.com/docs/en/env-vars>), as `server/listing.rs`
   runs `opencode`. The environment is that of the session of the terminal whose event started
   the run, and the working directory that session's `~` (its `HOME`, when absolute; no run
   otherwise). At most 30 s (then killed) and 64 KiB of output; stderr is dropped.
6. When it runs (the user, 6 Dec 2026: "run everytime we have an answer from the agent ... do the
   update async, in the bg, without blocking anything"): while `[agent_sidebar] enabled` and
   `usage` are on, after every answer of a hooked Claude Code terminal (a `Stop` of its main
   session) and when a terminal becomes hooked (sub-spec 01 requirement 7). No timer. The run is
   a background task of the daemon: the event that triggered it is handled and answered at once,
   nothing waits on the run, and it never runs under the state lock. At most one run per agent
   kind is in flight; an answer that arrives meanwhile queues one more run, started when the
   current one ends (any number of answers meanwhile queue only one). Stopping deck kills a run
   in flight.
7. The output is parsed by a pure `agent_info::parse_claude_usage(text) -> Option<Vec<Meter>>`
   in `deck-core`: ANSI sequences and control characters removed; each line `Current session:
   <n>% used` → a meter labelled `5h`, `Current week (all models): <n>% used` → `7d`, `Current
   week (<name>): <n>% used` → `7d <name>` (name cut to 12 characters); a ` · resets <text>`
   tail → `reset_text`, without a final ` (<timezone>)`. No such line (an API-key login, an error,
   another language) → `None`. The format was read from Claude Code 2.1.335 (Notes) and is not
   documented: a line it does not know is skipped.
8. An answer is applied as a `Meters` change to every hooked Claude Code terminal, in every
   session, and the last answer to each terminal whose info is created or cleared later (a new
   terminal, a new session id). All Claude Code terminals are taken to be one Claude account: with
   sessions on different accounts (another `CLAUDE_CONFIG_DIR` or `HOME`), the latest answer wins,
   and the feature doc says so. A failed run (timeout,
   exit status other than 0, nothing parsed) keeps the last answer when it is under 30 minutes
   old, and applies `Meters(None)` when it is older (the age is checked at each failed run; there
   is no timer). `daemon.log` gets one line per run with its outcome only (`usage claude: ok`,
   `failed: timeout`, ...), never the output.

### The Context section (deck-tui)

9. Header `▼ Context`, with `AgentInfo.version` right-aligned and muted when there is one, a `v`
   added when it starts with a digit (Claude Code sends none).
10. With a `window` (sub-spec 06): row 1 is the used share in bold (`12.3%`, one decimal) and,
    right-aligned and muted, `<used> / <window>`; row 2 is the bar, the full text width,
    `used / window` of its cells filled (at least one when `used > 0`), the filled part `accent`,
    the rest `element` (filled look) or `muted` (bordered look); in the `Unicode` tier `█`
    and `░` in those colours, else cells with a background colour. Without a window (`0`): one
    row, `<used> tokens`, the number in bold. Token counts use the short form: under 1000 as is,
    under 999 500 in `K` rounded, else `M` with one decimal (`950`, `82K`, `1.0M`).

### The Provider section (deck-tui)

11. Header: `▼ Provider: <provider.name>`.
12. Rows: `<model> · <effort>` (either alone when the other is missing); then the meters,
    `● <label> <percent>%` each (rounded), two spaces apart, wrapping to more rows when needed,
    the dot (`Dot` icon) and the text in `ok` under 70 %, `warning` from 70 %, `error` from 90 %;
    then one muted row for the reset of the meter with the highest percent that has one:
    `resets in <time>` from `resets_at_ms` (`6d 8h`, `3h 2m`, `12m`, `<1m`, from the client's
    clock; a reset in the past leaves that meter's reset out), else `resets <reset_text>`.

## Screen

Claude Code on a subscription, filled look, default width (36 text cells between the padding
columns; an icon is its two-cell slot):

```text
░░Fix the login bug                   ░░
░░                                    ░░
░░▼ Context                           ░░
░░123K tokens                         ░░  ← number bold
░░                                    ░░
░░▼ Provider: Anthropic               ░░
░░Opus 5.5 · high                     ░░
░░● 5h 12%  ● 7d 13%  ● 7d Fable 0%   ░░  ← dots and text in ok
░░resets Dec 12 at 9:59am             ░░  ← muted
```

On an API key: the Provider section has no meter and no reset row. Before the first assistant
reply: Context shows its header and a muted `…`.

## Acceptance criteria

- [x] Reducer unit tests: `SessionStart` with and without `session_title` and `model`; an event
      with `effort.level`; no field outside requirement 1 reaches the update.
- [x] Transcript reader unit tests with fixtures written by the test (never a real user file):
      the last assistant entry wins, sidechain entries skipped, a truncated last line, a field of
      the wrong type, a missing file; the path never appears in the request.
- [x] Short model name tests: `claude-opus-5-5`, `claude-sonnet-5-5-20261101`, an alias, an
      unknown name.
- [x] `parse_claude_usage` tests: the Notes' output, one with a `Current session` row, ANSI
      colours, an API-key output (`None`), an unknown line skipped, a long model name cut.
- [x] Daemon tests with a fake `claude` on `PATH` (a script that prints a fixture and logs its
      arguments, environment and working directory): it runs with the arguments and environment
      of requirement 5 in `~`; once when a terminal becomes hooked and once per `Stop`; three
      `Stop`s during a slow run (a script that sleeps) give one queued run, not three; the
      `AgentEvent` of a `Stop` is answered before the run ends; not while `usage = false` or with
      no hooked Claude Code terminal; a script that sleeps past the limit is killed and the last
      answer kept; two terminals in two sessions both get the meters, and a terminal whose
      session id changes keeps them; `daemon.log` holds no output.
- [x] End-to-end: a fake `claude` with hooks sends `SessionStart` and `Stop` with a fixture
      transcript, and the fake usage script answers; the capture shows the Screen's sections.
- [x] Drawing unit tests: the short token form, both Context forms, the bar at 0, 1 and 100 %,
      meter colours at 69, 70 and 90 %, the reset of the highest-percent meter, both reset forms,
      a passed reset left out.
- [x] `docs/features/agents.md` (what `deck agent-event` reports for Claude Code; the usage
      command), `docs/features/agent-sidebar.md` (Context, Provider, Claude Code's sources and
      their undocumented parts) and `docs/features/privacy.md` (what reaches deck; the usage
      command and that only its percentages and reset words are kept) are updated.
- [x] `cargo clippy -p deck -p deck-core -p deck-daemon -p deck-tui --all-targets -- -D warnings`
      and `just test-crate` for each pass.

## Tests

- `deck-core`: the hook reducer, the short model name, `parse_claude_usage`.
- `deck`: the transcript reader.
- `deck-daemon`: the usage runner with a fake `claude`.
- `deck-tui`: the two sections drawn into a buffer.
- End-to-end: the fake-agent scenario above.

## Notes

- `claude -p "/usage"` printed, with Claude Code 2.1.335 on a subscription (6 Dec 2026):

  ```text
  You are currently using your subscription to power your Claude Code usage

  Current week (all models): 13% used · resets Dec 12 at 9:59am (Europe/Madrid)
  Current week (Fable): 0% used · resets Dec 12 at 9:59am (Europe/Madrid)

  What's contributing to your usage?
  ...
  ```

  A `Current session` row shows while a five-hour window is open. The command makes no model call.
  CodexBar runs the same command as its fallback CLI source
  (<https://github.com/steipete/CodexBar/blob/main/docs/claude.md>).

- `--no-session-persistence` keeps the run out of Claude Code's transcripts, so it never shows in
  deck's restore dialog; `--settings {"disableAllHooks":true}` keeps deck's own hooks (and any
  other) from firing for it; `--strict-mcp-config` starts no MCP server.
- Claude Code reports no context window to hooks or in its transcript, so its Context shows tokens
  only (overview non-goals).
- The data stage was built on 6 Dec 2026. The protocol carries no hook event name, so the daemon
  runs the usage command when a hook event takes the agent from another state to `idle` (a `Stop`
  with background tasks counts when they end) and when a terminal becomes hooked. A config reload
  that turns `usage` or `enabled` off clears the limits shown. A live upgrade kills a run in
  flight. The hidden `DECK_TEST_NO_USAGE=1` keeps the command off in the end-to-end harness: the
  drawing stage's end-to-end test removes it and puts a fake `claude` on `PATH`.
- Claude Code writes its transcript asynchronously, so the token count after a turn can be one
  model call behind until the next event.
