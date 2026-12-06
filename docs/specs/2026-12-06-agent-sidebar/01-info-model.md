---
type: foundation
status: draft
---

# 01 — The agent info model, protocol and store

## Scope

Lays down what every later sub-spec fills or draws: the `AgentInfo` type and its update rules, the
wire messages, the `[agent_sidebar]` config, the per-terminal hidden flag and its action, the
daemon's store and throttle, and the git branch. Nothing is drawn yet and no agent sends anything
yet: sub-spec 02 draws the column, 03 to 07 add the sources.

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
   - `context: Option<Context>`: `used: u64`, `window: u64` (0 when unknown),
     `threshold_pct: Option<f32>` (Magic Context's execute threshold),
     `categories: Vec<(Category, u64)>` (Magic Context only; `Category` is `System`, `History`,
     `Memory`, `Conversation`, `ToolCalls`, `ToolDefinitions`, `Other`), `source_version:
     Option<String>` (the version shown on the header: Magic Context's, else the agent's);
   - `magic: Option<Magic>`: `hygiene_pct: f32`, `hygiene_used: u64`, `hygiene_total: u64`,
     `historian: Historian` (`Idle`, `Running`), `memories: (u32, u32)`, `compartments: u32`,
     `queued: u32`, `notes: u32` (sub-spec 06 maps Magic Context's snapshot onto them);
   - `mcp: Option<Vec<McpServer>>`: `name` (64 characters), `status` (`Connected`, `Enabled`,
     `Pending`, `NeedsAuth`, `Failed`, `Disabled`); at most 32 servers;
   - `provider: Option<Provider>`: `id: Option<String>` (an OpenCode provider id, 64
     characters), `name: Option<String>` (`Anthropic`, `Google`, an OpenCode provider's name),
     `model: Option<String>`, `effort: Option<String>`;
   - `profile: Option<Profile { name, color: Option<Rgb> }>` (sub-spec 07);
   - `meters: Option<Meters { list: Vec<Meter { label, percent: f32, resets_at_ms: Option<u64> }>,
     as_of_ms: Option<u64> }>` (at most 6 meters; `as_of_ms` set when they are borrowed from
     another terminal, sub-spec 06);
   - `subagents: Option<Vec<Subagent>>`: `id` (128 characters), `depth: u8` (0 for one the root
     started; at most 4), `title`, `agent`, `model`, `effort` (each `Option<String>`, 120
     characters), `tokens: Option<u64>`, `status` (`Running`, `Done`, `Failed`, `Stopped`),
     `started_ms: u64`, `ended_ms: Option<u64>`; at most 64, in start order.
     `None` means "this agent does not supply it" and hides the section (overview decision 2);
     `Some` of an empty list is a real "none" (`MCP (0 active)`).
2. `Update`, the payload of `Request::AgentInfo`: a list of `Change`s, applied in order. Each
   part has its own change and no change touches another part: `Title`, `Version`, `Context`,
   `Magic`, `Mcp`, `Provider` (the id, name, model and effort only), `Profile` and `Meters` each
   carry an `Option` of their part: `Some` sets it, `None` says the agent has none (the part is
   hidden). `Subagents(Vec<Subagent>)` reports the whole list (see below). For subagents also:
   - `Subagent(Subagent)` upserts one by id. An unknown id is added only when its status is
     `Running`; a known id never changes its `status`, `started_ms` or `ended_ms` through an
     upsert, only the fields that are `Some` in the change (title, agent, model, effort, tokens,
     depth).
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
     ended subagents first past 64, and caps an update at 128 changes. The agents' reducers (sub-specs
     03 to 07) are pure functions of the payload and a `now_ms` argument.
3. Pending rows, per part: the client shows a muted `…` under each section the agent will fill
   and has not reported yet (overview decision 2). A pure table `agent_info::fills(kind)` names
   them (Claude Code: context, provider; OpenCode: context, MCP, provider; Antigravity: context,
   MCP, provider; Subagents is never pending, since an empty list is hidden anyway), only when the
   state's `source` is `hooks` (a process-only agent sends nothing, so nothing is pending).
   `AgentInfo::pending` starts as that table when the info is created or cleared, and `apply`
   removes a part from it when a change for that part arrives, `Some` or `None`. So a part stays
   pending through reports that do not speak of it (a subagent event, a profile, a status line
   before the first response) and is hidden only once the agent said it has none.

### The branch (deck-core, new `git_head.rs`)

4. Pure parsers: `gitdir_of(dot_git_file: &str) -> Option<&str>` (a `gitdir: <path>` file) and
   `head(head_file: &str) -> Option<Head>` (`Branch(String)` from `ref: refs/heads/<name>`, else
   `Detached(String)` from a 40 or 64 hex digit id, shown as `@` and its first 7 digits). A ref
   outside `refs/heads/` shows its name after `refs/`. Names are cut to 64 characters and lose
   control characters.

### Protocol and model (deck-core)

5. New `Request::AgentInfo { terminal: TerminalId, kind: AgentKind, update: Update }`, answered
   `Ok` or an error like `AgentEvent`. New `ServerMsg::AgentInfo { terminal_id: TerminalId, info:
   Option<AgentInfo>, branch: Option<String> }`. New `Action::ToggleAgentSidebar { terminal:
   TerminalId }`. `TerminalView` gains `info_hidden: bool`. `Config` gains `agent_sidebar:
   AgentSidebar { enabled: bool, width: u16 }`. Each new variant is appended after the existing
   ones, so older variants keep their indices. `PROTOCOL_VERSION` goes up by one (overview
   decision 9).
6. `[agent_sidebar]` in `config.toml`: `enabled` (default `true`), `width` (default `40`, clamped
   to 24..=80 with a warning naming the key when outside). Documented in `default.toml` with a
   comment; the reference test passes.

### The daemon (deck-daemon)

7. Each terminal's runtime keeps an `AgentInfo` and its branch; the model keeps `info_hidden`.
   - When the terminal's agent state is cleared (the agent left, `SessionEnd`; the fallback to the
     process state is not a clear), the info and the branch are both cleared.
   - When a new session id replaces the stored one, only the info is cleared, except the
     profile, which only an agent clear removes (sub-spec 07).
   - The info and the branch are never saved in `state.json` or the live-upgrade handoff, never
     written to `daemon.log` (log lines carry the terminal id and the count of changes only) and
     never put in a notification. After a restart or `deck upgrade` they refill on the agent's next
     report, and the branch on the first read (requirement 10).
   - `info_hidden` is not saved in `state.json` and starts `false`; it travels in the live-upgrade
     handoff with the rest of the model, so an upgrade keeps a hidden column hidden.
8. `Request::AgentInfo` for a terminal with no agent state, or an agent state of another kind, is
   refused with `no <kind> agent in terminal <id>` and changes nothing. A `Request::AgentInfo`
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

- [ ] `AgentInfo::apply` enforces every bound; each change touches only its part (a `Provider`
      change keeps the profile and meters); the subagent rules of requirement 2 hold (an upsert
      never revives an ended one, an end of an unknown id is ignored, `EndRunning`, and the whole
      list's end by absence and restart); an update over 128 changes is cut; `fills` returns the
      table of requirement 3; a part stays pending through an update without its change and
      leaves `pending` with a `Some` or a `None` change (a first report without context keeps
      Context pending).
- [ ] `git_head` parses branches, detached heads (SHA-1 and SHA-256), other refs, `gitdir:` files
      and refuses junk.
- [ ] The new protocol variants round-trip; `PROTOCOL_VERSION` is one more than on `main`.
- [ ] `[agent_sidebar]` loads with its defaults, clamps `width` with a warning, and is in
      `default.toml`.
- [ ] A daemon test: an `AgentInfo` request for a terminal with a hook agent state reaches an
      attached client as `ServerMsg::AgentInfo`; a burst of 20 updates in 100 ms arrives as at most
      2 messages with the last state; the agent leaving clears it (`info: None`); a request for a
      terminal without an agent is refused.
- [ ] A daemon test: a terminal whose cwd is inside a temp git repository gets its branch, and a
      checkout of another branch (rewriting `HEAD`) is seen within one tick
      (`DECK_TEST_CWD_POLL_MS`).
- [ ] `ToggleAgentSidebar` flips `info_hidden` in the next `SessionView`.
- [ ] Nothing of `AgentInfo` appears in `state.json` or `daemon.log` (daemon test greps both for a
      title it sent).
- [ ] `cargo clippy -p deck-core -p deck-daemon --all-targets -- -D warnings`, `just test-crate
      deck-core`, `just test-crate deck-daemon` pass.

## Tests

- `deck-core`: unit tests of `agent_info` (bounds, cleaning, upsert, end, overflow, the whole-list rules, `fills`),
  `git_head`, config parsing and the protocol round trips.
- `deck-daemon` (`crates/deck-daemon/tests/`): the store, throttle, clear, refusal, branch and
  toggle tests above, through the protocol.
- No end-to-end test: nothing is drawn yet.

## Notes

- `AgentInfo` is sent apart from `SessionView` on purpose: the status line runs after every
  assistant message and the subagent list can be long, while a `SessionView` carries every
  terminal of the session.
- The throttle's 250 ms is a lead's choice: the status line itself is debounced at 300 ms by both
  agents.
