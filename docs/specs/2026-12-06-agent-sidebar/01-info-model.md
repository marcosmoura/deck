---
type: foundation
status: done
---

# 01 — The agent info model, protocol and store

## Scope

Lays down what every later sub-spec fills or draws: the `AgentInfo` type and its update rules, the
wire messages, the `[agent_sidebar]` config, the per-terminal hidden flag and its action, the
daemon's store and throttle, and the git branch. Nothing is drawn yet and no agent sends anything
yet: sub-spec 02 draws the column, 03 to 06 add the sources.

Crates: `deck-core` (new `agent_info.rs`, new `git_head.rs`, `protocol.rs`, `model.rs`,
`config.rs`, `config/default.toml`) and `deck-daemon` (the agent state's runtime, `AgentRt` in
`src/agents.rs`, the request dispatch, the 5 s cwd tick, the view throttle).

Start from `deck_core::agents::AgentState` and `apply_event`, `Request::AgentEvent` in
`protocol.rs`, `TerminalView` in `model.rs`, the cwd tick (`platform::process_cwd`) and
`push_view_throttled` in the daemon.

## Requirements

### The type (deck-core, new `agent_info.rs`)

1. `AgentInfo`, all fields optional or empty by default, postcard-encodable:
   - `title: Option<String>` (at most 200 characters, first line, control characters removed);
   - `version: Option<String>` (the agent's version, 32 characters);
   - `context: Option<Context>`: `used: u64`, `window: u64` (0 when the agent does not give it,
     Claude Code), the session's context as the agent itself reports it;
   - `mcp: Option<Vec<McpServer>>`: `name` (64 characters), `status` (`Connected`, `Enabled`,
     `Pending`, `NeedsAuth`, `Failed`, `Disabled`); at most 32 servers;
   - `provider: Option<Provider>`: `name: Option<String>` (`Anthropic`, `Google`, an OpenCode
     provider's name, 64 characters), `model: Option<String>`, `effort: Option<String>`;
   - `meters: Option<Vec<Meter { label, percent: f32, resets_at_ms: Option<u64>, reset_text:
     Option<String> }>>`: the usage limits of the agent's account, at most 6; `label` at most 24
     characters, `reset_text` (a reset as the agent words it, when it gives no instant) at most 40. Only the daemon sets them, from the agents' usage commands (overview decision 12;
     sub-specs 03 and 05).
   - `subagents: Option<Vec<Subagent>>`: `id` (128 characters), `depth: u8` (0 for one the root
     started; at most 4), `title`, `agent`, `model`, `effort` (each `Option<String>`, 120
     characters), `tokens: Option<u64>`, `status` (`Running`, `Done`, `Failed`, `Stopped`),
     `started_ms: u64`, `ended_ms: Option<u64>`; at most 64, in start order.

   `None` means "this agent does not supply it" and hides the section (overview decision 2);
   `Some` of an empty list is a real "none" (`MCP (0 active)`).

2. `Update`, the payload of `Request::AgentInfo`: a list of `Change`s, applied in order. Each
   part has its own change and no change touches another part: `Title`, `Version`, `Context`,
   `Mcp`, `Provider` (the name, model and effort only) and `Meters` each carry an `Option` of
   their part: `Some` sets it, `None` says the agent has none (the part is hidden). A
   `Some(provider)` sets only the fields it has and keeps the others, since the model and the
   effort can arrive in different events. A `Meters`
   change in a `Request::AgentInfo` is ignored: meters come only from the daemon's usage
   commands, which apply it themselves. `Subagents(Vec<Subagent>)` reports the whole list (see below). For subagents also:
   - `Subagent(Subagent)` upserts one by id. An unknown id is added only when its status is
     `Running`; a known id never changes its `status`, `started_ms` or `ended_ms` through an
     upsert, only the fields that are `Some` in the change (title, agent, model, effort, tokens,
     depth). One exception: a `Running` upsert of an id that has ended starts it again (`Running`,
     `started_ms` `now_ms`, no end), since Claude Code sends `SubagentStart` again when it resumes
     a subagent (sub-spec 04).
   - `SubagentEnded { id, status, ended_ms }` ends a `Running` one; an unknown or already ended id
     is ignored.
   - `EndRunning { status, ended_ms }` ends every `Running` one (Claude Code's lost stops,
     sub-spec 04).
   - `Subagents(list)` is a report of the whole current list (Antigravity, OpenCode): known ids
     get the list's fields, status and end; a `Running` id missing from the list is ended `Done`
     at `now_ms`; an id that is ended but is `Running` in the list starts again with `started_ms`
     `now_ms`; new ids are added with their own times, or `now_ms` when they have none.

   `AgentInfo::apply(&mut self, update, now_ms)` applies it and returns whether anything changed;
   it enforces every bound of requirement 1 again (a client is not trusted), drops the oldest
   ended subagents first past 64, and caps an update at 128 changes. The agents' reducers
   (sub-specs 03 to 06) are pure functions of the payload and a `now_ms` argument.

3. Pending rows, per part: the client shows a muted `…` under each section the agent will fill
   and has not reported yet (overview decision 2). A pure table `agent_info::fills(kind)` names
   them (Claude Code: context, provider; OpenCode: context, MCP, provider; Antigravity: context,
   MCP, provider; Subagents is never pending, since an empty list is hidden anyway, and neither are
   the meters, which belong to the Provider section), only for a hooked terminal (requirement 7;
   a process-only agent has no column, overview decision 10). `AgentInfo::pending` starts as
   that table when the info is created or cleared, and `apply` removes a part from it when a
   change for that part arrives, `Some` or `None`. So a part stays pending through reports that
   do not speak of it (a subagent event, a hook before the first assistant reply) and is hidden
   only once the agent said it has none.

### The branch (deck-core, new `git_head.rs`)

4. Pure parsers: `gitdir_of(dot_git_file: &str) -> Option<&str>` (a `gitdir: <path>` file) and
   `head(head_file: &str) -> Option<Head>` (`Branch(String)` from `ref: refs/heads/<name>`, else
   `Detached(String)` from a 40 or 64 hex digit id, shown as `@` and its first 7 digits). A ref
   outside `refs/heads/` shows its name after `refs/`. Names are cut to 64 characters and lose
   control characters.

### Protocol and model (deck-core)

5. New `Request::AgentInfo { terminal: TerminalId, kind: AgentKind, session_id: Option<String>,
   update: Update }` (`session_id`: the agent session the update is about, when the sender knows
   it), answered
   `Ok` or an error like `AgentEvent`. New `ServerMsg::AgentInfo { terminal_id: TerminalId, info:
   Option<AgentInfo>, branch: Option<String> }`. New `Action::ToggleAgentSidebar { terminal:
   TerminalId }`. `TerminalView` gains `info_hidden: bool` and `hooked: bool` (requirement 7).
   `Config` gains `agent_sidebar:
   AgentSidebar { enabled: bool, width: u16, usage: bool }`. Each new variant is appended after
   the existing ones, so older variants keep their indices. `PROTOCOL_VERSION` goes up by one
   (overview decision 11).
6. `[agent_sidebar]` in `config.toml`: `enabled` (default `true`), `width` (default `40`, clamped
   to 24..=80 with a warning naming the key when outside), `usage` (default `true`: whether the
   daemon runs the agents' usage commands, overview decision 12; sub-specs 03 and 05 use it).
   Documented in `default.toml` with a comment; the reference test passes.

### The daemon (deck-daemon)

7. Each terminal's runtime keeps an `AgentInfo`, its branch and a `hooked` flag; the model keeps
   `info_hidden`.
   - `hooked` is set by the first hook report (any `Request::AgentEvent`, or a
     `Request::AgentInfo` that is accepted) of the terminal's current agent state and kept through the fallback to the process state (the 60 s
     rule, or 30 minutes while OpenCode waits on subagents), so a long silent turn never hides the
     column; it is cleared with the agent state. It is sent as `TerminalView.hooked`.
   - When the terminal's agent state is cleared (the agent left, `SessionEnd`; the fallback to the
     process state is not a clear), the info, the branch and `hooked` are cleared.
   - When a new session id replaces the stored one, the info is cleared except its `meters`, which
     belong to the agent's account, not to the session (sub-spec 03).
   - The info and the branch are never saved in `state.json` or the live-upgrade handoff, never
     written to `daemon.log` (log lines carry the terminal id and the count of changes only) and
     never put in a notification. After a restart or `deck upgrade` they refill on the agent's next
     report, and the branch on the first read (requirement 10).
   - `info_hidden` and `hooked` are not saved in `state.json` and start `false`; both travel in
     the live-upgrade handoff, so an upgrade keeps a hidden column hidden and a shown one shown
     (no PTY widens until the next hook event).
8. `Request::AgentInfo` for a terminal with no agent state, or an agent state of another kind, is
   refused with `no <kind> agent in terminal <id>` and changes nothing. A request whose
   `session_id` is set and differs from the terminal's stored session id is answered `Ok` and
   dropped (another conversation's report, such as a subagent's own hooks). A `Request::AgentInfo`
   during shutdown is ignored like an `AgentEvent`.
9. A change is sent to every client attached to the terminal's session as `ServerMsg::AgentInfo`,
   at most once every 250 ms per terminal, with a last one after a burst (the title throttle's
   rule with its own interval). An attach and a session switch send the current info of every
   terminal of the session after the first `SessionView`. A clear sends `info: None`.
10. The branch: for every terminal with an agent state, when an agent state appears, when its cwd
    changes and on the 5 s cwd tick, a `spawn_blocking` job walks up from the cwd (at most 64 levels) to the first `.git`,
    follows a `gitdir:` file, reads `HEAD` (at most 4 KiB) and parses it with requirement 4. A
    changed branch is sent like an info change. No repository: `branch: None`. Errors are not
    logged.
11. `Action::ToggleAgentSidebar { terminal }` flips `info_hidden` for a terminal of the acting
    client's session (else `no such terminal`) and pushes a `SessionView`; the layout pass that
    follows resizes the PTY (sub-spec 02 makes the PTY size depend on it).

## Acceptance criteria

- [x] `AgentInfo::apply` enforces every bound; each change touches only its part (a `Provider`
      change keeps the meters); the subagent rules of requirement 2 hold (an upsert
      that is not `Running` never revives an ended one, a `Running` one restarts it, an end of an unknown id is ignored, `EndRunning`, and the whole
      list's end by absence and restart); an update over 128 changes is cut; `fills` returns the
      table of requirement 3; a part stays pending through an update without its change and
      leaves `pending` with a `Some` or a `None` change (a first report without context keeps
      Context pending).
- [x] `git_head` parses branches, detached heads (SHA-1 and SHA-256), other refs, `gitdir:` files
      and refuses junk.
- [x] The new protocol variants round-trip; `PROTOCOL_VERSION` is one more than on `main`.
- [x] `[agent_sidebar]` loads with its defaults, clamps `width` with a warning, and is in
      `default.toml`.
- [x] A daemon test: an `AgentInfo` request for a terminal with a hook agent state reaches an
      attached client as `ServerMsg::AgentInfo`; a burst of 20 updates in 100 ms arrives as at most
      2 messages with the last state; the agent leaving clears it (`info: None`); a request for a
      terminal without an agent is refused.
- [x] A daemon test: a terminal whose cwd is inside a temp git repository gets its branch, and a
      checkout of another branch (rewriting `HEAD`) is seen within one tick
      (`DECK_TEST_CWD_POLL_MS`).
- [x] `ToggleAgentSidebar` flips `info_hidden` in the next `SessionView`.
- [x] `hooked`: a unit test of the agent state machine in `crates/deck-daemon/src/agents.rs`
      (which takes `now`, like the existing fallback tests): set by the first hook event, kept
      through the 60 s and 30-minute fallbacks, cleared when the agent leaves; a daemon test that
      a new session id clears the info but keeps its meters, and that `hooked` and `info_hidden`
      survive the handoff.
- [x] Nothing of `AgentInfo` appears in `state.json` or `daemon.log` (daemon test greps both for a
      title it sent).
- [x] `cargo clippy -p deck-core -p deck-daemon --all-targets -- -D warnings`, `just test-crate
      deck-core`, `just test-crate deck-daemon` pass.

## Tests

- `deck-core`: unit tests of `agent_info` (bounds, cleaning, upsert, end, overflow, the whole-list rules, `fills`),
  `git_head`, config parsing and the protocol round trips.
- `deck-daemon` (`crates/deck-daemon/tests/`): the store, throttle, clear, refusal, branch and
  toggle tests above, through the protocol.
- No end-to-end test: nothing is drawn yet.

## Notes

- `AgentInfo` is sent apart from `SessionView` on purpose: hooks report after every tool call and
  the subagent list can be long, while a `SessionView` carries every terminal of the session.
- The throttle's 250 ms is a lead's choice: tool calls can come several a second.
- Built on 6 Dec 2026 before DECK-58 was merged, so `PROTOCOL_VERSION` is 34 on this branch; it
  is renumbered when `main` brings DECK-58's 34.
- Added in review: a whole-list report reads at most 256 entries and then drops the oldest ended
  subagents (the oldest running ones when only running are left); a terminal's branch read is
  skipped while its previous one has not returned; a client's queue keeps one pending
  `ServerMsg::AgentInfo` per terminal.
