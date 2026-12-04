---
type: shippable
status: draft
---

# 03 — Hooks, skills and agent-event

## Scope

What the user can try: `deck hooks install antigravity`, `deck skills install antigravity`, their
`uninstall` and `status` forms, and a working `deck agent-event --agent antigravity` that does not
block Antigravity's tools. Owning crate: `deck` (the binary and CLI commands).

Files to start from: `crates/deck/src/hooks.rs`, `crates/deck/src/skills.rs`,
`crates/deck/src/agent_event.rs`, `crates/deck/src/completion.rs`, `crates/deck/src/main.rs`.

## Requirements

1. `HookAgent` and `SkillAgent` gain `Antigravity`; `ALL` has three entries and the CLI value name
   is `antigravity`. Completion for `deck hooks install|uninstall` and `deck skills
   install|uninstall` offers it; `--help` and the hidden `agent-event --agent` accept it.
2. `HookAgent::file` returns `$HOME/.gemini/config/hooks.json` (from `HOME`; an error naming `HOME`
   when it is unset). Antigravity has no config-directory override in `agy` 1.5.23; no other path
   is read or written, and a workspace `.agents/hooks.json` is never touched.
3. The hooks file has Antigravity's own schema, not Claude's: the top level is a map of named
   groups, and deck's events sit **directly in the `deck` group**, with no `hooks` key. For
   `PreToolUse` and `PostToolUse` the event's value is
   `[{ "matcher": "*", "hooks": [handler] }]`; for the other four it is `[handler]`. A handler
   is `{ "type": "command", "command": "<absolute deck path> agent-event --agent antigravity
   --event <Event>", "timeout": 10 }` with no `async` field. The absolute path follows the same
   rules as the other agents (the first `deck` on `PATH` when it is the running binary, else the
   binary's path, with a `stale` report when it moves). This is the whole file deck writes to an
   empty home; it is the fixture for the install tests:

   ```json
   {
     "deck": {
       "SessionStart": [
         {
           "type": "command",
           "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event SessionStart",
           "timeout": 10
         }
       ],
       "PreInvocation": [
         {
           "type": "command",
           "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PreInvocation",
           "timeout": 10
         }
       ],
       "PostInvocation": [
         {
           "type": "command",
           "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PostInvocation",
           "timeout": 10
         }
       ],
       "PreToolUse": [
         {
           "matcher": "*",
           "hooks": [
             {
               "type": "command",
               "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PreToolUse",
               "timeout": 10
             }
           ]
         }
       ],
       "PostToolUse": [
         {
           "matcher": "*",
           "hooks": [
             {
               "type": "command",
               "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PostToolUse",
               "timeout": 10
             }
           ]
         }
       ],
       "Stop": [
         {
           "type": "command",
           "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event Stop",
           "timeout": 10
         }
       ]
     }
   }
   ```

4. `install` merges the six events into an existing `deck` group in place, preserving the user's
   other groups, keys and `enabled` flags; it is idempotent and replaces a deck handler whose
   command changed. A file that is absent becomes a JSON object with the `deck` group; a file that
   is not valid JSON, or a symlink to a missing file, is left alone and reported. Writes go through
   the existing backup, temp-file and rename path (0700 backup directory, 0600 files, newest three
   backups). `--print` still prints the whole file, including the user's other keys.
5. `uninstall` removes only deck's handlers from the `deck` group and drops that group when it is
   empty; it never deletes the `hooks` key (Antigravity's file has none) or another group. `status`
   prints `installed`, `not installed` or `stale` for `antigravity` like the other agents, comparing
   the commands of deck's handlers in that group.
6. `SkillAgent::skills_dir` returns `$HOME/.gemini/config/skills` (the global directory the CLI
   shares with the Antigravity App; the official skills page, checked 4 Dec 2026, also lists
   `~/.gemini/antigravity-cli/skills` and `~/.gemini/skills` as CLI-only roots — deck deliberately
   uses the shared one). `install`, `uninstall`, `--print` and `status` behave exactly as for the
   other agents and write the same `SKILL.md` into `skills/deck/SKILL.md`, replacing only a
   deck-owned file or symlink.
7. `deck agent-event --agent antigravity [--event <name>]`:
   - Reads the event name from `--event` or `hookEventName`, reads the 1 MiB payload to its end and
     keeps the 500 ms watchdog, as today. It builds the `Request::AgentEvent` from
     `map_antigravity_event` and `describe_antigravity_hook` (sub-spec 02), clips `lastUserInput`
     to the first line and 200 characters, and sends it for `DECK_TERMINAL_ID`.
   - For `PreToolUse` it writes exactly `{"decision":"allow"}` to stdout and exits 0 on every
     path: with a real payload, with malformed stdin, with no `DECK_TERMINAL_ID`, with no daemon and
     with an unknown event name. An unknown `--agent` value prints nothing, as today. Deck's
     generated hooks always pass `--event`, so the
     decision is written before stdin is read and no slow payload can block a tool. When the name
     comes from `hookEventName`, the decision follows the payload read and still precedes the socket
     work; a hand-written hook that omits `--event` and whose stdin never closes can hit the 500 ms
     watchdog before printing it, which deck never writes. For every other event and every other
     agent it writes nothing, as today. The decision is the JSON text followed by a newline; it is
     not sent to the daemon and never becomes part of an agent state.
8. The docs say why the decision is printed and that it leaves permission decisions to
   Antigravity, and list `antigravity` wherever the CLI commands list agents, including `README.md`
   (the Agents section and the hooks/skills command lists). They also say to run `deck hooks
   uninstall antigravity` before removing deck: a stale handler in the shared file blocks
   `PreToolUse` while the binary is missing.

## Acceptance criteria

- [ ] `deck hooks install antigravity` on a fake home writes the six events into a `deck` group with
      the exact shapes above, keeps a user's `my-alerts` group untouched, and a second install
      changes nothing.
- [ ] `deck hooks uninstall antigravity` removes only deck's group and leaves the user's groups and
      their events intact; `status` reports `installed`, `not installed` and `stale` correctly.
- [ ] A symlinked `hooks.json` is written in place after a backup; the newest-three backup rule
      holds; invalid JSON is reported and untouched.
- [ ] `deck skills install antigravity` writes `~/.gemini/config/skills/deck/SKILL.md`; `--print`
      prints the file and writes nothing; `uninstall` removes only that.
- [ ] `deck agent-event --agent antigravity --event PreToolUse` with a real payload, with malformed
      stdin, with no `DECK_TERMINAL_ID` and with no daemon prints exactly one line,
      `{"decision":"allow"}`, and exits 0; `--event Stop` and an unknown `--agent` print nothing.
      This is checked by an end-to-end test in `crates/deck/tests/` that runs the binary.
- [ ] Shell completion offers `antigravity` for both commands; the completion tests pass.
- [ ] `cargo fmt -p deck`, `cargo clippy -p deck --all-targets -- -D warnings` and
      `just test-crate deck` pass.

## Tests

Unit tests in `crates/deck/src/hooks.rs` (file shape, group merge, idempotence, uninstall, status,
backups), `skills.rs` (directory and install cycle) and `completion.rs`; an end-to-end test in
`crates/deck/tests/` for the fail-closed decision. The end-to-end test uses a scratch home and does
not start a daemon for the no-daemon case.

## Notes

The fail-closed rule was checked against the official hooks docs and a third-party guide on
4 Dec 2026: a `PreToolUse` hook that prints `{}` or nothing blocks the tool; `{"decision":"allow"}`
delegates to Antigravity's own rules. Other Antigravity events have no answer contract, so an empty
stdout is correct for them.
