---
type: shippable
status: draft
---

# 03 — Claude Code's status line; the Context and Profile sections

## Scope

The user can try: run `deck hooks install claude`, start `claude` in deck and send a prompt; the
column shows the session title, the Context section (`12.3%`, `123K / 1.0M`, a bar) and the
Profile section (`Provider: Anthropic`, the model and effort, `● 5h 12%  ● 7d 9%` and `resets in
3h 2m` on a subscription). A status line the user had before looks the same as before. `deck
hooks uninstall claude` puts it back.

Crates: `deck` (new `agent_status.rs` for the `agent-status` command, `hooks.rs`), `deck-core`
(the pure reduction of a Claude Code status-line payload to an `Update`, in `agent_info.rs` or a
new `agent_info/claude.rs`), `deck-tui` (`agent_column.rs`: the Context and Profile sections).

Start from `crates/deck/src/hooks.rs` (Claude Code's settings edit, safe writes, `status`),
`deck agent-event`'s stdin reading and 500 ms watchdog, and sub-spec 02's `agent_column.rs`.

## Requirements

### `deck agent-status` (deck, deck-core)

1. New hidden command `deck agent-status --agent <claude|opencode|antigravity> [--then
   <command>]` (overview decision 10). It reads stdin to the end (at most 1 MiB), and then, in
   parallel: (a) parses it as a JSON object, reduces it with the agent's pure reducer and sends
   `Request::AgentInfo` for `DECK_TERMINAL_ID` (nothing outside deck, without a daemon or with no
   change; never starts a daemon); the send has 500 ms in total (a thread that is abandoned when
   late, or timeouts on the socket), and that budget never ends the process: unlike `deck
   agent-event`'s watchdog (`std::process::exit` after 500 ms), nothing here may cut the chained
   command, its output or its exit status; (b) with
   `--then`, runs `/bin/sh -c <command>` with the same bytes on its stdin and deck's environment,
   passes its stdout and stderr through as they come, and exits with its exit status (a signal:
   128 + the number). Without `--then` it prints nothing and exits 0. An unknown `--agent` or a
   payload that is not a JSON object sends nothing but still runs `--then`.
2. The Claude Code reducer (`deck-core`, pure) keeps only: `session_name` → `Title`; `version` →
   `Version`; `context_window.total_input_tokens` and `context_window_size` → `Context` (`used`,
   `window`; `source_version` the version; absent or `null` before the first response: no
   change); `model.display_name` (else `model.id`) and `effort.level` → `Provider` with `name:
   "Anthropic"`; `rate_limits.five_hour` and `seven_day` → `Meters` labelled `5h` and `7d`
   (`used_percentage`, `resets_at` seconds → ms), and `rate_limits.spend_limit` → a meter labelled
   `spend`; an absent `rate_limits` → `Meters(None)` (no usage rows); a `context_window` that is absent or
   `null` sends no `Context` change, so Context stays pending (sub-spec 01 requirement 3). Nothing else of the payload (no
   `transcript_path`, `cwd`, `workspace`, `cost`, `pr`) is read into the update. Field names from
   <https://code.claude.com/docs/en/statusline> as of 6 Dec 2026.

### Installing the status line (deck)

3. `deck hooks install claude` also sets `statusLine` in the same `settings.json`, with the same
   safe write: `{ "type": "command", "command": "<deck> agent-status --agent claude" }`, where
   `<deck>` follows the hooks' path rule. When a `statusLine` with a `command` that is not deck's
   exists, deck's command gets `--then '<that command>'` (single-quoted for `sh`, `'` written as
   `'\''`) and the other keys of the object (`padding`, `refreshInterval`, `hideVimModeIndicator`)
   are kept. When deck's command is already there, it is updated in place and its `--then` kept.
4. `deck hooks uninstall claude` restores the `--then` command as the `command` (keeping the other
   keys), or removes `statusLine` when deck's command had no `--then` and the object has no other
   key deck did not write. A `statusLine` that is not deck's is never touched.
5. `deck hooks status` reports Claude Code `stale` when the hooks are there but `statusLine` is not
   deck's command (the user replaced it, say), with the reason on the line, and `install` fixes it
   by chaining the new command.
6. `--print` shows the `statusLine` change like the hooks.

### The Context section (deck-tui)

7. Header `▼ Context`, with `context.source_version` right-aligned and muted (`v2.1.335`).
8. Row 1: the used share of the window in bold (`12.3%`, one decimal; `—` when `window` is 0),
   then `/ <threshold>%` muted when `threshold_pct` is known (sub-spec 06); right-aligned, muted,
   `<used> / <window>` in short form (`950`, `82K`, `1.0M`: under 1000 as is, under 999 500 in
   `K` rounded, else `M` with one decimal).
9. Row 2: the bar, the full text width, one row: `used / window` of its cells filled (at least one
   cell when `used > 0`). Without `categories` the filled part is `accent` and the rest `element`
   (filled look) or `bright-black` (bordered look); sub-spec 06 adds the coloured categories. In
   the `Unicode` tier the bar is `█` for filled and `░` for the rest in those colours; in the
   other tiers, cells with a background colour (spaces) in the filled look.

### The Profile section (deck-tui)

10. Header: `▼ Profile: <name>` with the name in the profile's colour (else `accent`) when
    `AgentInfo.profile` is set (sub-spec 07), else `▼ Provider: <provider.name>`.
11. Rows: `Model Provider: <name>` only under a profile header; `<model> · <effort>` (either alone
    when the other is missing); then the meters on one row, `● <label> <percent>%` each, two
    spaces apart, wrapping to more rows when needed, the dot (`Dot` icon) and the text in `ok`
    under 70 %, `warning` from 70 %, `error` from 90 %; then one muted row `resets in <time>` of
    the meter with the highest percent that has a reset time (`6d 8h`, `3h 2m`, `12m`, `<1m`;
    from the client's clock). A meter whose reset time has passed is left out. With
    `as_of_ms` set (sub-spec 06), the reset row ends with ` · seen <age> ago`.

## Screen

Claude Code on a Max subscription, filled look, default width:

```text
░░Fix the login bug                   ░░
░░                                    ░░
░░▼ Context                   v2.1.335░░  ← version muted
░░12.3%                    123K / 1.0M░░  ← share bold, tokens muted
░░████▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░  ← accent, then element
░░                                    ░░
░░▼ Provider: Anthropic               ░░
░░Opus 5.5 · high                     ░░
░░● 5h 12%  ● 7d 9%                   ░░  ← dots and text in ok
░░resets in 3h 2m                     ░░  ← muted
```

On an API key (no `rate_limits`): the Provider section has no meter and no reset row. Before the
first response: Context shows its header and a muted `…`.

## Acceptance criteria

- [ ] Reducer unit tests with the docs' full example payload, a payload before the first response
      (`current_usage` and `used_percentage` `null`), one without `rate_limits`, one with
      `spend_limit`; no field outside requirement 2 reaches the update.
- [ ] `deck agent-status` tests: `--then` output and exit status pass through (a command that
      prints two lines and exits 3); a chained `sleep 1; echo x; exit 4` still prints `x` and
      exits 4; a slow daemon does not delay the output; without
      `DECK_TERMINAL_ID` it only runs `--then`; quoting round-trips a command with `'`, `"`, `$`
      and spaces.
- [ ] Hooks tests (temp `CLAUDE_CONFIG_DIR`): install with no `statusLine`, with the user's own
      (chained, keys kept), twice (idempotent); uninstall restores each case exactly; `status`
      reports `stale` when `statusLine` is not deck's.
- [ ] End-to-end: a fake `claude` that runs the installed status-line command with the docs'
      example payload; the capture shows the Context and Provider sections of the Screen; with a
      chained `printf 'mine'` command the fake agent receives `mine` on stdout.
- [ ] Drawing unit tests: the short token form, the bar at 0, 1 and 100 %, meter colours at 69,
      70 and 90 %, the reset of the highest-percent meter, a passed reset left out, the profile
      header form.
- [ ] `docs/features/agents.md` (the hooks section: the status line, `deck agent-status`),
      `docs/features/agent-sidebar.md` (Context, Profile, Claude Code's sources) and
      `docs/features/privacy.md` (what the status line sends to deck) are updated.
- [ ] `cargo clippy -p deck -p deck-core -p deck-tui --all-targets -- -D warnings` and `just
      test-crate` for each pass.

## Tests

- `deck-core`: the reducer.
- `deck`: `agent-status` (spawned as a process, with a fake daemon socket or none), `hooks`
  install, uninstall and status for the status line.
- `deck-tui`: the two sections drawn into a buffer.
- End-to-end: the fake-agent scenario above.

## Notes

- Claude Code runs the status line after each assistant message, after `/compact`, on a mode
  change and when a rate-limit window resets, debounced at 300 ms, and cancels a run still going
  when a new one starts; `deck agent-status` keeps its own work under the 500 ms watchdog so a
  cancelled run leaves nothing behind.
- With deck's command and no previous one, Claude Code shows an empty status line and drops some
  footer hints (`? for shortcuts`); the hooks doc says so (overview decision 11).
- `used_percentage` is not used: the docs say that from Claude Code 2.1.336 (one release after
  the 2.1.335 installed when this was written) it is measured against the auto-compact window,
  not the context window; the share is computed from the tokens, which is the same in both.
- Claude Code reads one `statusLine` per settings file, and a project's `.claude/settings.json`
  or `.claude/settings.local.json` wins over the user's: in such a project deck's command does not
  run and the column keeps only what hooks give. The hooks section of `docs/features/agents.md`
  says so; `deck hooks status` checks only the user's file.
