---
type: shippable
status: draft
---

# 07 — Profile names and the OpenCode sidebar warning

## Scope

The user can try: in a terminal running an agent, `deck agent-info --profile anthropic --color
'#d97757'` turns the column's provider header into `▼ Profile: anthropic` in that colour, with
`Model Provider: <provider>` under it; `deck agent-info --clear-profile` turns it back. `deck
hooks status` warns while OpenCode's own sidebar is on.

Crates: `deck` (new `agent-info` command in the CLI, `hooks.rs`), `deck-core` (a hand-written
JSONC reader for `cli.json`'s one key).

Start from the control API commands in `crates/deck/src/` that act on `DECK_TERMINAL_ID` (or a
given terminal), `deck hooks status`, and sub-spec 03's Profile header.

## Requirements

### Profiles (deck)

1. New command `deck agent-info --profile <name> [--color <#rrggbb>]` and `deck agent-info
   --clear-profile`, for `DECK_TERMINAL_ID`, or for a terminal named the way the control API's
   other commands name one (the worker uses that existing convention, documented in
   `docs/features/control-api.md`). It sends `Request::AgentInfo` with `Change::Profile` (sub-spec
   01). A name is cut to 32 characters and cleaned like a title; a colour that is not `#rrggbb` is
   an error naming it. It needs an agent state in the terminal, like any `Request::AgentInfo`,
   and prints the daemon's error otherwise (exit status 1). Listed in `deck --help` and the
   control API doc (overview decision 14), with a profile plugin as the example caller.
2. The profile is part of the info but survives a new session id (OpenCode switches sessions
   in the same TUI): only an agent clear (the agent left, `SessionEnd`) removes it (sub-spec 01
   requirement 7). It is never saved. The column draws it as sub-spec 03 requirements 10 and 11 say.

### OpenCode's own sidebar (deck)

3. `deck hooks status` reads OpenCode's `cli.json` (`$OPENCODE_CONFIG_DIR/cli.json`, else
   `$XDG_CONFIG_HOME/opencode/cli.json`, default `~/.config/opencode/cli.json`; at most 256 KiB)
   and, when deck's OpenCode plugin is installed and `session.sidebar` is not `"hide"` (`"auto"`
   is OpenCode's default, per <https://opencode.ai/v2/cli.json>), adds the line
   `opencode: OpenCode's own sidebar is on; set "session": { "sidebar": "hide" } in <path>`. deck
   never writes that file (overview decision 8). A missing or unreadable file gives the same line
   (the default is `"auto"`); a file that cannot be parsed gives no line, since deck cannot tell
   what OpenCode makes of it. The feature doc says both.
4. The file is JSONC: a small pure reader in `deck-core` removes `//` and `/* */` comments outside
   strings and trailing commas before an object's or array's end, then parses with `serde_json`;
   no crate is added (AGENTS.md).

## Screen

The Profile header once set (filled look, default width):

```text
░░▼ Profile: anthropic                ░░  ← name in #d97757
░░Model Provider: Claude Agent        ░░
░░Sonnet 5.5 · medium                 ░░
░░● 7d 9%                             ░░
░░resets in 6d 8h · seen 4m ago       ░░
```

`deck hooks status` with OpenCode's sidebar on: its lines are unchanged, and one line is added
after OpenCode's:

```text
opencode: OpenCode's own sidebar is on; set "session": { "sidebar": "hide" } in ~/.config/opencode/cli.json
```

## Acceptance criteria

- [ ] `deck agent-info` tests: a profile set (with and without a colour) and cleared, a bad colour
      refused, a terminal without an agent refused with exit status 1.
- [ ] JSONC reader unit tests: line and block comments, `//` inside a string kept, trailing commas,
      nested `session.sidebar`.
- [ ] `deck hooks status` tests with `cli.json` absent, `"auto"`, `"hide"`, with comments, and
      unparsable.
- [ ] End-to-end: a fake agent runs `deck agent-info --profile anthropic --color '#d97757'` after
      a status-line report; the capture shows the Screen's Profile header and its second row.
- [ ] `docs/features/control-api.md` (`deck agent-info`), `docs/features/agents.md` (the warning)
      and `docs/features/agent-sidebar.md` (profiles; turning OpenCode's own sidebar off) are
      updated.
- [ ] `cargo clippy -p deck -p deck-core --all-targets -- -D warnings` and `just test-crate` for
      each pass.

## Tests

- `deck-core`: the JSONC reader.
- `deck`: `agent-info`, `hooks status`.
- End-to-end: the scenario above.

## Notes

- The user's OpenCode profile plugin keeps its active profile in private storage, which deck
  cannot read; calling `deck agent-info` from that plugin is the user's change, outside this
  repository.
