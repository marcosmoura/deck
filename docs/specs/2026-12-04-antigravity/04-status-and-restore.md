---
type: shippable
status: draft
---

# 04 — Status, listing and restore for `agy`

## Scope

What the user can try after sub-specs 01–03: an `agy` panel shows the agent's state and activity,
the New menu starts one, the restore dialog lists saved conversations, and a daemon restart reopens
them. Owning crates: `deck-daemon` (detection, listing, resume), `deck-tui` (restore dialog, icon),
`deck` (end-to-end tests).

Files to start from: `crates/deck-daemon/src/agents.rs`, `crates/deck-daemon/src/server/listing.rs`,
`crates/deck-daemon/src/server/restore.rs`, `crates/deck-tui/src/restore.rs`,
`crates/deck-tui/src/sidebar.rs`, `crates/deck/tests/`.

## Requirements

1. Process detection keeps using `AgentKind::ALL` and `match_argv`, so `agy` and `antigravity` get a
   process-sourced `active`/`quiet` state and a `program` value like the other agents. Hook events
   from `deck agent-event --agent antigravity` set the states of sub-spec 02; all existing rules
   hold (hooks win over process, a waiting state is cleared by typing, a 60-second fallback to the
   process state, and the 3-second clear after the process leaves). Attention and notifications use
   the same `AgentAlert` as today, with `kind: antigravity`.
2. `Request::ListAgentSessions { kind: Antigravity, limit }` is answered from the session's
   environment, never the daemon's. Read `$HOME/.gemini/antigravity-cli/cache/last_conversations.json`
   (an object of absolute workspace path → conversation id); for each id, read the head (at most
   256 KiB) of
   `$HOME/.gemini/antigravity-cli/brain/<id>/.system_generated/logs/transcript.jsonl` and parse it
   with `parse_antigravity` (sub-spec 02), using the file's mtime and the cache's workspace path.
   Skip invalid ids, bad JSON lines and unreadable files; stop at `limit` sessions or 500 files,
   newest mtime first. No child process is started and no repository file outside `~/.gemini` is
   read or executed. A missing home, missing cache or missing config directory is an empty list
   without an error; an error that cannot be ignored is the `error` text of
   `Response::AgentSessions`, never `Response::Error`. Answers stay out of order and out of
   `state.json` and `daemon.log` (no titles, directories or prompts in the log).
3. `NewPanelWith { launch: PanelLaunch::Agent(AgentKind::Antigravity) }` resolves
   `[agents.antigravity] command` in the session's `PATH` and starts `agy` as an explicit-program
   terminal. A missing program flashes `"agy" not found in PATH (set [agents.antigravity] command)`
   and creates nothing. `PanelLaunch::Resume` uses `agy --conversation {session_id}` (or `agy -c`
   when the id is invalid), with the session id checks and the directory rules of DECK-06/11.
   Resume after a daemon restart works through the existing saved-agent path; no new persisted
   field.
4. The restore dialog shows a third column, `Antigravity`, beside `Claude Code` and `OpenCode`,
   with its own count, selection and scroll offset. Opening sends three requests at once; a late
   answer is routed by kind and dropped when the dialog is closed, as today. The column heading
   starts with `✦`, the agent's icon. Under 60 window columns the dialog cycles the three headings
   one at a time with `Tab`. Resuming a row uses `project_for` with the cached workspace path and
   the same `launch_result` bookkeeping.
5. The sidebar draws `✦` for an Antigravity agent in the program and status slots, in the New menu,
   the restore headings and the grid border title. The icon takes the row's colour; no brand colour
   and no image asset. A panel running `agy` with no agent state yet is named `agy` by the existing
   program-title rule.
6. The feature docs describe the new agent, its hook events and status table, the activity lines,
   the listing source and limit, and the limits in the overview's Non-goals. The compatibility doc's
   manual checklist gains `agy` (start, a multi-line prompt with Shift+Enter, scroll, a permission
   dialog); privacy says what the listing reads.

## Screen

Restore dialog, 100 columns, three columns of two-line rows (the third with one session):

```text
  ✻  Claude Code (12)      ◇  OpenCode (3)          ✦  Antigravity (1)
  Fix login bug             Update the docs         Import antigravity
  ~/Projects/deck · 2h ago  ~/Projects/deck · 1d ago  ~/Projects/deck · 4h ago
  ...                       ...
  ⏎ resume  ←→ column  ↑↓ row  type to filter  esc close
```

Under 60 columns (drawn from the same state):

```text
  ‹ ✦  Antigravity (1) ›
  Import antigravity
  ~/Projects/deck · 4h ago
  ⏎ resume  tab column  esc close
```

Sidebar row, with the agent working (icon slot, name, unseen slot, status slot):

```text
  ✦  Import antigravity     ⠹  │
```

## Acceptance criteria

- [ ] A fake `agy` in `PATH` is detected as `antigravity`; a hook payload sets `working`, an
      `ask_question` `PreToolUse` sets `waiting`, a `Stop` with `fullyIdle: true` sets `idle`, and
      the activity line matches the event. Verify with screen captures from `crates/deck/tests/`.
- [ ] An end-to-end scenario opens the New menu, starts the fake agent and shows its sidebar row
      and icon; a missing program flashes the exact text above.
- [ ] With a scratch home holding a cache file and two transcripts, the restore dialog shows one
      `Antigravity` row per cached workspace with its title and age, `Tab` cycles the columns in a
      narrow window, and resuming runs the configured command with the conversation id.
- [ ] The three-column dialog, the icon in every slot named above and the 60-column fallback have
      unit tests in `deck-tui`, including a tiny window and a resize while the dialog is open.
- [ ] Listing tests cover a missing cache, an invalid id, a cut-off transcript, 500 files, the
      limit clamp and that no child process is started.
- [ ] A daemon restart with `resume_agents` relaunches the saved `agy` terminal with the resume
      command in its original directory; this is covered by a test or by a recorded reason it could
      not run.
- [ ] `cargo clippy -p <deck-daemon|deck-tui|deck> --all-targets -- -D warnings` and
      `just test-crate <deck-daemon|deck-tui|deck>` pass; `just check` passes at the end of the
      sub-spec.

## Tests

Unit tests in `crates/deck-daemon/src/agents.rs` and `server/listing.rs`, and in
`crates/deck-tui/src/restore_tests.rs`, `agent_tests.rs` and `icons_tests.rs`. End-to-end scenarios
in `crates/deck/tests/` use a fake `agy` script and a scratch `HOME`; captures of the sidebar, the
New menu and the restore dialog go into the worker's report. No live `agy` session or account is
needed.

## Notes

The cache is the only source of a conversation's workspace: `transcript.jsonl` has no workspace
field (checked on `agy` 1.5.23 on 4 Dec 2026), and the cache holds only the newest conversation per
workspace, so older conversations cannot be listed without running the CLI. That is a deliberate
limit of this spec; a future task can add an `agy conversations list` integration.
