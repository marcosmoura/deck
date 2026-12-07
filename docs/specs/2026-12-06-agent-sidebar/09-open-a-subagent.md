---
type: shippable
status: done
---

# 09 — A click on a subagent opens it (OpenCode)

## Scope

Asked by the user on 7 Dec 2026: "is it possible to implement a 'click' action in the subagents
rows to navigate to that subagent run?" OpenCode's own sidebar does this. deck's OpenCode plugin
runs inside the TUI and can call OpenCode's router, so for OpenCode the click goes through the
plugin. Claude Code and Antigravity are sub-spec 10.

The user can try: in an OpenCode terminal inside deck, a click on any row of a subagent (title,
details or lane) makes that OpenCode show the subagent's session; OpenCode's own navigation goes
back.

Crates: `deck-core` (the action), `deck-daemon` (`server/info.rs`: the request to the plugin),
`deck-tui` (the click), `deck` (the plugin).

## Requirements

1. New `Action::OpenSubagent { terminal: TerminalId, id: String }`, appended (the branch's
   `PROTOCOL_VERSION` 35 is unreleased). It is sent by the client only, on a left click on a
   subagent's rows (sub-spec 08's `Hit::Subagent`); it is not bindable to a key and not listed
   in the command palette. The pointer over a subagent's rows gives them the header hover. A
   click there in an unfocused terminal's column does not focus it.
2. The daemon handles it beside `ToggleAgentSidebar` in `server/info.rs`; it changes no model.
   For an OpenCode terminal it checks the agent state is hooked and that `id` is a subagent id in
   the terminal's info (so no client makes the plugin open an arbitrary id), then writes `id`
   (at most 128 bytes, no newline) to `<run dir>/open/<terminal id>`, the run dir being the
   directory of the daemon's socket (already `0700` and the user's). It writes
   `.<terminal id>.tmp` in the same directory (`0600`) and renames it, so the plugin never sees a
   partial file and the temp name never matches a terminal id. `open/` is created `0700` when
   missing and emptied when the daemon starts; `open/<terminal id>` is removed when the terminal
   closes. A refused action changes nothing and is logged with the terminal id only. For a
   Claude Code or Antigravity terminal it goes to sub-spec 10.
3. The plugin watches `<directory of $DECK_SOCKET>/open/` with `fs.watch`:
   - every event (whatever its file name, `null` included) means "check my own file", the one
     named after its `DECK_TERMINAL_ID`;
   - a file already there when a watch starts is removed without navigating, so an old click
     never replays;
   - on an error, or when the directory is missing or replaced, the watch is closed and started
     again from the plugin's existing 2 s timer;
   - the watcher is kept on a global symbol, as the timer is, so a reload without cleanup never
     leaves two; the plugin's cleanup closes it.
     On a check it reads the file (at most 128 bytes), removes it, and when the id is a subagent
     session of the root it shows (`session.family`) calls `ctx.ui.router.navigate({ type:
     "session", sessionID: id })`. Anything else (no file, another id, a read error) is ignored.
     The plugin only reads and removes there, never creates. A second click that lands between
     the plugin's read and its removal is lost; the user clicks again.
4. An older plugin ignores the directory; `deck hooks status` already reports it `stale`
   (sub-spec 06).

## Acceptance criteria

- [x] Protocol round-trip of the action; daemon tests: the action for a listed subagent of a
      hooked OpenCode terminal writes the file with the id; another id, an unhooked terminal or
      a terminal of another session writes nothing; `open/` is emptied at start and a
      terminal's file removed when it closes.
- [x] Client unit test: a click on each of an OpenCode subagent's three rows sends the action
      with its id and does not focus an unfocused terminal.
- [x] Plugin text test (watch, read, remove, family check, global watcher, a file present at
      start removed unread); the node-gated test drives it with a fake `ctx` and a real
      directory.
- [x] End-to-end: a fake `opencode` that logs what it reads from its file shows the id after a
      click on the row.
- [x] `docs/features/agent-sidebar.md` (the click), `docs/features/privacy.md` (the `open/`
      file: what it holds, its mode, who removes it), `docs/architecture.md` (Protocol:
      `Action::OpenSubagent`; the run dir's `open/`) updated.
- [x] `cargo clippy` with warnings denied and `just test-crate` for each crate touched pass;
      `just check` passes before the commit (lead).

## Notes

- `ctx.ui.router.navigate(destination)` and `session.family(sessionID)` are in `@opencode/plugin`
  2.4.4's TUI context types (`dist/tui/context.d.ts`). Not checked against a live OpenCode.
