---
type: shippable
status: done
---

# 04 — Status, listing and resume for `agy`

## Scope

What the user can try: an `agy` panel shows the agent's state, the restore backend lists saved
conversations, and a daemon restart reopens them. The screen for the restore dialog and the New menu
lands in sub-spec 05. Owning crate: `deck-daemon`.

Files to start from: `crates/deck-daemon/src/agents.rs`, `crates/deck-daemon/src/server/listing.rs`,
`crates/deck-daemon/src/server/launch.rs`, `crates/deck-daemon/src/server/restore.rs`.

## Requirements

1. Process detection keeps using `AgentKind::ALL` and `match_argv`, so `agy` and `antigravity` get a
   process-sourced `active`/`quiet` state and a `program` value like the other agents. Hook events
   from `deck agent-event --agent antigravity` set the states of sub-spec 02; all existing rules
   hold (hooks win over process, a waiting state is cleared by typing, a 60-second fallback to the
   process state, and the 3-second clear after the process leaves). Attention and notifications use
   the same `AgentAlert` as today, with `kind: antigravity`.
2. `Request::ListAgentSessions { kind: Antigravity, limit }` is answered from the session's
   environment, never the daemon's. Read at most 1 MiB of
   `$HOME/.gemini/antigravity-cli/cache/last_conversations.json` (an object of absolute workspace
   path → conversation id); for each id, read the head (at most 256 KiB) of
   `$HOME/.gemini/antigravity-cli/brain/<id>/.system_generated/logs/transcript.jsonl` and parse it
   with `parse_antigravity` (sub-spec 02), using the file's mtime and the cache's workspace path.
   Skip invalid ids, bad JSON lines, a malformed cache and unreadable files; stop at `limit`
   sessions or 500 files, newest mtime first. No child process is started and no repository file
   outside `~/.gemini` is read or executed. A missing home, missing cache or missing config
   directory is an empty list without an error; an error that cannot be ignored is the `error` text
   of `Response::AgentSessions`, never `Response::Error`. Answers stay out of order and out of
   `state.json` and `daemon.log` (no titles, directories or prompts in the log).
3. `NewPanelWith { launch: PanelLaunch::Agent(AgentKind::Antigravity) }` resolves
   `[agents.antigravity] command` in the session's `PATH` and starts `agy` as an explicit-program
   terminal. A missing program flashes `"agy" not found in PATH (set [agents.antigravity] command)`
   and creates nothing. `PanelLaunch::Resume` uses `agy --conversation {session_id}`; as today an
   invalid id is refused with `InvalidSessionId`, and `agy -c` from `resume_latest` is used only on
   the restart path when no valid id was saved. The directory and program-lookup rules of DECK-06/11
   apply unchanged.
4. After `deck kill-server`, a saved `agy` terminal is relaunched by `resume_plan` with the resume
   command in its original directory. No new persisted field: the saved agent kind and session id
   are enough, and `resume_agents = false` still restores a plain terminal.
5. `docs/features/agents.md` describes the new agent in detection, hook status, activity, start,
   listing and resume, with the limits of the overview and the warning to uninstall deck's hooks
   before removing deck. `docs/features/privacy.md` says what the listing reads.
   `docs/architecture.md` names the Antigravity listing source.

## Acceptance criteria

- [x] A fake `agy` in `PATH` is detected as `antigravity`; a hook payload sets `working`, an
      `ask_question` `PreToolUse` sets `waiting`, a `Stop` with `fullyIdle: true` sets `idle`, and
      the activity line matches the event. Daemon unit tests cover each transition.
- [x] With a scratch home holding a cache file and two transcripts, `list` returns one session per
      cached workspace with its title and age; an invalid id, a cut-off transcript, a malformed
      cache, a missing cache, 500 files and the limit clamp are covered by unit tests. No test
      starts a child process.
- [x] `PanelLaunch::Agent(Antigravity)` resolves the config command in the session's `PATH`; a
      missing program gives the exact flash above and creates nothing; a resume with an invalid id
      is refused.
- [x] A daemon restart with `resume_agents` relaunches the saved `agy` terminal with the resume
      command in its original directory; this is covered by a test or by a recorded reason it could
      not run.
- [x] `cargo fmt -p deck-daemon`, `cargo clippy -p deck-daemon --all-targets -- -D warnings` and
      `just test-crate deck-daemon` pass.

## Tests

Unit tests in `crates/deck-daemon/src/agents.rs` and `server/listing.rs`, plus integration tests
in `crates/deck-daemon/tests/{agents,agent_sessions,launch,resume}.rs`, using scratch homes and
fixture transcripts. End-to-end scenarios with a fake
`agy` live in sub-spec 05. No live `agy` session or account is needed.

## Notes

The cache is the only source of a conversation's workspace: `transcript.jsonl` has no workspace
field (checked on `agy` 1.5.23 on 4 Dec 2026), and the cache holds only the newest conversation per
workspace, so older conversations cannot be listed without running the CLI. That is a deliberate
limit of this spec; a future task can add an `agy conversations list` integration.
