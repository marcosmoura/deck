---
type: shippable
status: draft
---

# 05 — Antigravity; the MCP section

## Scope

The user can try: run `deck hooks install antigravity`, start `agy` in deck; the column shows the
conversation title, Context, `▶ MCP (3 active)` (unfolded: one row per server), `Provider:
Google` with the model, effort and quota meters, and the Subagents section with running and done
subagents. The user's own `agy` status line keeps showing as before.

Crates: `deck-core` (the Antigravity reducer, the MCP config reader's pure part), `deck`
(`hooks.rs` for `settings.json`, `agent_status.rs`), `deck-tui` (`agent_column.rs`: the MCP
section).

Start from sub-spec 03's `deck agent-status` and status-line install, DECK-55's Antigravity paths
in `hooks.rs`.

## Requirements

### The status line (deck)

1. `deck hooks install antigravity` sets `statusLine` in `~/.gemini/antigravity-cli/settings.json`
   (`$HOME`-relative, like DECK-55's paths) the way sub-spec 03 does for Claude Code: deck's
   command `<deck> agent-status --agent antigravity`, `--then '<previous command>'` when the user
   had one, the object's other keys kept (`padding`, `enabled`, `stack_with_default`). With no
   previous command it also sets `"stack_with_default": true`, so `agy`'s built-in line still
   shows (overview decision 11), and `uninstall` removes that key with the rest. An object with
   `"enabled": false` is kept disabled and `status` says so. `uninstall` and `status` follow
   sub-spec 03 requirements 4 and 5. Antigravity normalises `settings.json` when it starts
   (<https://antigravity.google/docs/cli/settings/>): deck writes only keys it documents, so they
   survive.

### The reducer (deck-core)

2. Keeps only: `conversation_title` → `Title`; `version` → `Version`;
   `context_window.total_input_tokens` and `context_window_size` (0 means unknown) → `Context`;
   `model.display_name` (else `model.id`) and `model.effort` → `Provider` with `name: "Google"`;
   `quota` → `Meters` (`Meters(None)` when absent); `subagents` → subagents. Fields from
   <https://antigravity.google/docs/cli/statusline> and, for `quota` and `subagents` (seen in real
   payloads, not documented), <https://agy-powerline.com/docs/payload>; any of them may be absent.
3. `quota`: an object of buckets keyed by name, each with `remaining_fraction` (0..1) and
   `reset_in_seconds`. A meter per bucket: `percent = (1 - remaining_fraction) × 100`,
   `resets_at_ms = now_ms + reset_in_seconds × 1000` (the reducer's `now_ms` argument, sub-spec
   01 requirement 2), the label from a fixed table for the names seen
   (`gemini-5h` → `5h`, `gemini-weekly` → `wk`, others: the key cut to 8 characters); a bucket
   that is not an object with those numbers is skipped. At most 6 meters, the highest percents
   first.
4. `subagents`: a list of objects with `name`, `role`, `status` (`running` or `completed`), sent
   as one `Subagents(list)` change (sub-spec 01 requirement 2), so deck ends a name that is no
   longer listed and restarts a name that runs again. Each becomes a subagent with `id` = `name`
   (Antigravity gives no other id), `title` = `role`, `agent` = `name`, `Running` or `Done`, with
   no times of its own (`apply` uses when it first saw it run and when it saw it end). A payload
   without `subagents` sends `Subagents(vec![])`: no subagent is running. No model, effort or
   tokens (overview decision 2).
5. MCP: `deck agent-status --agent antigravity` also reads `~/.gemini/config/mcp_config.json` (at
   most 64 KiB) on every run and sends the list with the rest; the file is small and the status
   line runs at most every 300 ms, and `AgentInfo::apply` reports an unchanged list as no change,
   so nothing reaches the clients then. Each server of its
   `mcpServers` object is `Enabled`, or `Disabled` when it has `"disabled": true`. Only names and
   that flag are read; URLs, commands, headers and environment never leave the file. A missing
   file gives `Some(vec![])`; an invalid one gives nothing. Only this global file is read: a
   workspace's own MCP configuration, if `agy` has one, is not counted, and the feature doc says
   so.

### The MCP section (deck-tui)

6. Header `▶ MCP` with `(<n> active)` muted after the name, where `n` counts `Connected` and
   `Enabled` servers. Folded by default (sub-spec 02). Unfolded: one row per server, the `Dot`
   icon in `ok` (`Connected`, `Enabled`), `warning` (`Pending`, `NeedsAuth`), `error` (`Failed`)
   or `muted` (`Disabled`), the name, and the status in words right-aligned and muted
   (`connected`, `enabled`, `starting`, `needs auth`, `failed`, `disabled`).

## Screen

`agy` with three servers, MCP unfolded, filled look:

```text
░░Refactor the parser                 ░░
░░                                    ░░
░░▼ Context                     1.5.23░░
░░10.4%                    109K / 1.0M░░
░░████▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░
░░                                    ░░
░░▼ MCP (3 active)                    ░░
░░● context7                   enabled░░
░░● deepwiki                   enabled░░
░░● grep                       enabled░░
░░                                    ░░
░░▼ Provider: Google                  ░░
░░Gemini 4 Hydrogen · high            ░░
░░● 5h 2%  ● wk 0%                    ░░
░░resets in 4h 44m                    ░░
░░                                    ░░
░░▼ Subagents                         ░░
░░● 1 run · ✓ 1 done                  ░░
```

## Acceptance criteria

- [ ] Reducer unit tests with a documented payload, a payload with `quota` and `subagents`, a
      payload with neither, malformed buckets, a fixed `now_ms`; the payloads map to
      `Subagents(list)` (the end-by-absence itself is tested in sub-spec 01).
- [ ] MCP reader tests: enabled and disabled servers, a missing file, an invalid file, and that
      nothing but names and the flag is in the change.
- [ ] Hooks tests (temp `HOME`): install with no `statusLine` (adds `stack_with_default`), with
      the user's own command (chained, keys kept), `enabled: false` kept; uninstall restores each
      case; `status` reports a replaced status line `stale`.
- [ ] End-to-end: a fake `agy` runs the installed status-line command with a fixture payload; the
      capture shows the Screen's sections; a second payload without one subagent shows it done.
- [ ] Drawing unit tests: the MCP header count, folded and unfolded, each status colour.
- [ ] `docs/features/agents.md` (Antigravity's status line) and `docs/features/agent-sidebar.md`
      (MCP, Antigravity's sources and their undocumented parts) are updated.
- [ ] `cargo clippy -p deck -p deck-core -p deck-tui --all-targets -- -D warnings` and `just
      test-crate` for each pass.

## Tests

- `deck-core`: the reducer, the MCP list parser.
- `deck`: hooks install, uninstall and status for `settings.json`.
- `deck-tui`: the MCP section.
- End-to-end: the scenario above.

## Notes

- `agy` runs the status line at most every 300 ms, stops a run after 5 s and disables the command
  after 30 failures in a row; `deck agent-status` always exits with the chained command's status
  (0 without one), so deck never counts as a failure on its own.
- The user's current `agy` status line (`~/.gemini/antigravity-cli/statusline.sh`) is the case of
  requirement 1's chaining.
