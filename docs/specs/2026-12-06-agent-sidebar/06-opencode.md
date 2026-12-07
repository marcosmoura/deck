---
type: shippable
status: done
---

# 06 — OpenCode, and the OpenCode sidebar warning

## Scope

The user can try: run `deck hooks install opencode` and start `opencode` in deck (with OpenCode's
own sidebar set to `"hide"`); the column shows the session title, the Context section (the
session's tokens against the model's context limit, with a bar), `MCP (3 active)`, the Provider
section (provider, model and variant; no usage rows, since OpenCode reports no limits) and the
session's subagents with their nesting. `deck hooks status` warns while OpenCode's own sidebar is
on.

Crates: `deck` (`opencode_plugin.js.tmpl`, `agent_event.rs`, `hooks.rs`), `deck-core` (the
OpenCode snapshot reducer, a small JSONC reader).

Start from `crates/deck/src/opencode_plugin.js.tmpl` and its text test,
`deck-core::agents::opencode`, `deck hooks status`, and sub-specs 03 to 05.

## Build order

Built in two stages (overview, Build order). The sub-spec is `in-progress` between them and
`done` after the second.

- **Data, before DECK-58 is merged:** requirements 1 to 4, which draw nothing; every acceptance criterion but the end-to-end capture and the live check; `docs/features/agents.md` and `docs/features/privacy.md`.
- **Drawing, after sub-spec 02:** the end-to-end capture, the check against a live OpenCode and `docs/features/agent-sidebar.md`, once the drawing stages of sub-specs 03 to 05 are in.

## Requirements

### The plugin's snapshot (deck, the OpenCode TUI plugin)

1. The plugin keeps a snapshot of the root session it shows (its own-session rule of DECK-13) and
   sends it as one more event of the plugin's own shape, as it sends `deck.text` today (overview
   decision 13): `{ "type": "deck.snapshot", "data": <snapshot> }`, through `deck agent-event
   --agent opencode` on the same promise queue as its events, when the snapshot changed, at most once every 2 s
   (with a last one after a burst), and on the route's session changing. Everything comes from
   OpenCode's own session data, `ctx.data` (`@opencode/plugin` 2.4's TUI context; field names
   checked by the worker in the plugin types of the OpenCode version it builds against):
   - `v`: `1`, the snapshot's format version;
   - `title`: `session.get(root).title`;
   - `provider`: the provider's name, the model's name and the variant of the root session's last
     assistant message (`location.provider`, `location.model`);
   - `context`: the session's context, from the last assistant message's tokens (input, output,
     reasoning, cache read and write) and the model's context limit;
   - `mcp`: `location.mcp.server`'s names and statuses;
   - `subagents`: `session.family(root)` without the root, in spawn order, each with its id,
     depth (its parent chain to the root, at most 4), title, agent, short model name, variant,
     its last assistant message's tokens, its status and its created and idle times. The status
     comes from the session events deck already knows (DECK-13): `Running` from
     `session.execution.started` until the execution ends; `Failed` when it ended with
     `session.execution.failed`, `Stopped` with `interrupted`, else `Done`. The plugin follows
     these events for the family's child sessions too, only to build the snapshot; they are not
     forwarded as `AgentEvent`s, so the agent status rules of DECK-13 do not change.

   The snapshot also carries OpenCode's version (`ctx.app.version`), sent as the `Version` part.
   Never a prompt, a message text, a tool input or a
   path. `deck hooks status` reports a plugin that predates the snapshot `stale`, as it does for
   a missing event.

2. The OpenCode reducer (`deck-core`, pure, with `now_ms`) maps the snapshot to an `Update`: the
   same bounds as every reducer; `Provider` with the name as OpenCode gives it; the subagents as
   one `Subagents(list)` change (sub-spec 01 requirement 2) with their own times; `Failed` counts
   as an error (overview decision 15). A snapshot whose `v` is not `1` is dropped. OpenCode gets
   no meters: its plugin API reports no usage limits (checked in `@opencode/plugin` 2.4.2's
   `dist/tui/context.d.ts`) and the daemon runs no usage command for it, so its Provider section
   has no usage rows. `deck agent-event` sends the snapshot's update as `Request::AgentInfo` and
   no `Request::AgentEvent` for it (a snapshot changes no status).

### OpenCode's own sidebar (deck)

3. `deck hooks status` reads OpenCode's `cli.json` (`$OPENCODE_CONFIG_DIR/cli.json`, else
   `$XDG_CONFIG_HOME/opencode/cli.json`, default `~/.config/opencode/cli.json`; at most 256 KiB)
   and, when deck's OpenCode plugin is installed and `session.sidebar` is not `"hide"` (`"auto"`
   is OpenCode's default, per <https://opencode.ai/v2/cli.json>), adds one line after OpenCode's
   existing line: `opencode: OpenCode's own sidebar is on; set "session": { "sidebar": "hide" } in
   <path>`. deck never writes that file (overview decision 8). A missing or unreadable file gives
   the same line (the default is `"auto"`); a file that cannot be parsed gives no line, since deck
   cannot tell what OpenCode makes of it. The feature doc says both.
4. The file is JSONC: a small pure reader in `deck-core` removes `//` and `/* */` comments outside
   strings and trailing commas before an object's or array's end, then parses with `serde_json`;
   no crate is added (AGENTS.md).

## Screen

OpenCode, filled look, default width (36 text cells between the padding columns; an icon is its
two-cell slot):

```text
░░Redesign TUI to match OpenCode      ░░
░░                                    ░░
░░▼ Context                           ░░
░░15.9%                    159K / 1.0M░░
░░██████▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒▒░░  ← accent, then element
░░                                    ░░
░░▶ MCP (3 active)                    ░░
░░                                    ░░
░░▼ Provider: Anthropic               ░░
░░Sonnet 5.5 · medium                 ░░
░░                                    ░░
░░▼ Subagents                         ░░
░░● 0 run · ✓ 1 done · × 0 errors     ░░
░░✓ 1: Review TUI redesign spec  12:16░░
░░  ──────────────────────────────────░░
░░  spec-reviewer …us 5.5 · medium 89K░░  ← the model cut from the left
```

(`spec-reviewer Opus 5.5 · medium 89K` is 37 cells with its indent, one too many, so the model
loses `Op` for `…`.)

`deck hooks status` with OpenCode's sidebar on: its lines are unchanged, and one line is added
after OpenCode's:

```text
opencode: OpenCode's own sidebar is on; set "session": { "sidebar": "hide" } in ~/.config/opencode/cli.json
```

## Acceptance criteria

- [x] The plugin text test is extended: the rendered plugin sends `deck.snapshot` events with the
      2 s throttle, and `status` reports an older plugin without them `stale`.
- [x] Reducer unit tests: a full snapshot, one without subagents, `v` other than 1 dropped,
      bounds, depth cut at 4, failed and interrupted subagents, no `Meters` change, a fixed
      `now_ms`; `deck agent-event` sends no `AgentEvent` for a snapshot.
- [x] JSONC reader unit tests: line and block comments, `//` inside a string kept, trailing commas,
      nested `session.sidebar`.
- [x] `deck hooks status` tests with `cli.json` absent, `"auto"`, `"hide"`, with comments, and
      unparsable.
- [x] End-to-end: a fake `opencode` that runs `deck agent-event --agent opencode` with a
      `deck.snapshot` fixture; the capture shows the Screen's sections.
- [x] Checked against a live OpenCode 2.4 by the worker or the lead: the column's title, context
      and subagents match the session; or the reason it could not be checked is in the feature
      doc.
- [x] `docs/features/agents.md` (the plugin's snapshot, the `cli.json` warning),
      `docs/features/agent-sidebar.md` (OpenCode's sources; no usage limits for OpenCode; turning
      OpenCode's own sidebar off) and `docs/features/privacy.md` (the snapshot's contents) are
      updated.
- [x] `cargo clippy -p deck -p deck-core --all-targets -- -D warnings` and `just test-crate` for
      each pass.

## Tests

- `deck-core`: the snapshot reducer, the JSONC reader.
- `deck`: the plugin text, `hooks status` (an older plugin, the `cli.json` cases).
- End-to-end: the scenario above.

## Notes

- The plugin runs in each OpenCode TUI's own process (DECK-13), so each terminal reports its own
  session even when several TUIs share one OpenCode server.
- Nothing here reads another OpenCode plugin's data: the column shows what OpenCode itself knows
  about the session, so it works the same with any set of plugins.
- Built against the published types of `@opencode/plugin` and `@opencode/client` 2.4.4. An MCP
  server's status is an object (`status.status`); a subagent's status falls back to
  `session.status(id)` and the session's `outcome` when the plugin saw no event for it.
- The plugin builds the snapshot on a 2 s timer and sends it only when it changed: the types
  offer no signal for a route change or a finished data load. It sends again about once a minute
  while nothing changes and at the start of each root turn, so a lost snapshot or a restarted
  daemon is repaired; a tick whose reads fail sends nothing.
- A session shown earlier that still runs in the background changes the terminal's session id
  with its status events (DECK-13's rule), which clears the column until the shown session's next
  snapshot is accepted.
- OpenCode's client has an experimental usage-limits call (`client.experimental.usage.limits`,
  `@opencode/schema` 2.4.4), outside the plugin's `ctx.data`. It reports OpenCode's own plan only
  (the OpenCode Go rolling, weekly and monthly windows, and an OpenCode Console workspace's
  monthly budgets), not the limits of the provider a session runs on. It is not used here: the
  Provider section has no usage rows for OpenCode until the user decides (overview decision 5).
- Not checked against a live OpenCode: the lead's isolated run (throwaway deck daemons, a free
  model, a separate OpenCode config folder) was declined on 7 Dec 2026, so the feature doc says
  the column is tested with a fake OpenCode only. The user is asked to try it with `just run`.
