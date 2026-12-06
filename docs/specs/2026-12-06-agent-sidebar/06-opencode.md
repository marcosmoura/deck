---
type: shippable
status: draft
---

# 06 — OpenCode, Magic Context and borrowed limits

## Scope

The user can try: run `deck hooks install opencode` and start `opencode` in deck (with OpenCode's
own sidebar set to `"hide"`); the column shows the session title, the Context section with Magic
Context's version, `15.9% / 65%`, the bar coloured by category and the Hygiene, Historian,
Memories and Status rows, `MCP (3 active)`, the Provider section (on the `claude-agent` provider,
the limits Claude Code last reported, `· seen 4m ago`), and the subagents of the session with
their nesting. The profile header comes in sub-spec 07.

Crates: `deck` (`opencode_plugin.js.tmpl`, `agent_status.rs`, `hooks.rs` for `status`),
`deck-core` (the OpenCode snapshot reducer), `deck-daemon` (the borrowed meters), `deck-tui`
(`agent_column.rs`: Magic Context's rows and the coloured bar).

Start from `crates/deck/src/opencode_plugin.js.tmpl` and its text test, `deck-core::agents::opencode`,
and sub-specs 03 to 05.

## Requirements

### The plugin's snapshot (deck, the OpenCode TUI plugin)

1. The plugin keeps a snapshot of the root session it shows (its own-session rule of DECK-13) and
   sends it by running `<deck> agent-status --agent opencode` with the snapshot as JSON on stdin,
   on the same promise queue as its events, when the snapshot changed, at most once every 2 s
   (with a last one after a burst), and on the route's session changing. The snapshot, built from
   `ctx.data` (`@opencode/plugin` 2.4's TUI context; field names checked by the worker in the
   installed OpenCode's plugin types):
   - `v`: `1`, the snapshot's format version;
   - `title`: `session.get(root).title`;
   - `provider`: the provider id and name, the model's name and the variant of the root session's
     last assistant message (`location.provider`, `location.model`);
   - `context`: the last assistant message's tokens (input, output, reasoning, cache read and
     write) and the model's context limit;
   - `mcp`: `location.mcp.server`'s names and statuses;
   - `subagents`: `session.family(root)` without the root, in spawn order, each with its id,
     depth (its parent chain to the root, at most 4), title, agent, short model name, variant,
     its last assistant message's tokens, its status (the rule of the user's subagents plugin:
     running while busy after its last idle, `failed` and `interrupted` outcomes as `Failed` and
     `Stopped`, else done) and its created and idle times;
   - `magic`: requirement 3's answer, when there is one.
     Never a prompt, a message text, a tool input or a path. `deck hooks status` reports a plugin
     that predates the snapshot `stale`, as it does for a missing event.
2. The OpenCode reducer (`deck-core`, pure, with `now_ms`) maps the snapshot to an `Update`: the
   same bounds as every reducer; `Provider` with the provider id and the name as OpenCode names
   it; the subagents as one `Subagents(list)` change (sub-spec 01 requirement 2) with their own
   times; `Failed` counts as an error (overview decision 15). A snapshot whose `v` is not `1` is
   dropped.

### Magic Context (deck, the plugin)

3. When `@cortexkit/opencode-magic-context` is loaded, the plugin asks its server for the root
   session's `sidebar-snapshot`, after each turn's end and at most once every 5 s: it finds the
   port file the way that plugin's `rpcPortDirsForLookup` and `getMagicContextStorageDir` do in
   0.49.116 (`src/shared/rpc-utils.ts`, `src/shared/data-path.ts`), and posts to
   `http://127.0.0.1:<port>/rpc/sidebar-snapshot` with the file's bearer token and the body that
   plugin's `callSessionRpc` sends, with a 1 s timeout. The token stays in the plugin's memory and
   never reaches deck. Any failure (no file, no answer, a status other than 200, a body without
   the numbers deck reads) gives no `magic` and leaves the Context section on OpenCode's own
   numbers (overview decision 4). This is not a public API (overview sources): the docs say so,
   and the version deck was written against.
4. Mapping (worker confirms each field against 0.49.116's `SidebarSnapshot` and its own sidebar
   code in `src/tui/slots/`, and records the mapping in `docs/features/agent-sidebar.md`):
   `inputTokens` and `contextLimit` replace the context's `used` and `window`; the execute
   threshold → `threshold_pct`; the plugin's version → `source_version`; the token categories:
   `systemPromptTokens` → `System`, `compartmentTokens + factTokens` → `History`, `memoryTokens +
   docsTokens + profileTokens` → `Memory`, `conversationTokens` → `Conversation`, `toolCallTokens`
   → `ToolCalls`, `toolDefinitionTokens` → `ToolDefinitions`; the tail hygiene's `severity`, `u`
   and `t` → Hygiene; `historianRunning` → Historian; the memory, compartment, queue and note
   counts → Memories and Status, so the four rows read as Magic Context's own sidebar does for the
   same snapshot.

### The Context section with Magic Context (deck-tui)

5. Row 1 gains `/ <threshold>%` (sub-spec 03 requirement 8). The bar draws each category's share
   of the window in its colour, in the order of requirement 4, each at least one cell when not
   zero (the cells come from the largest), the rest `element`: `System` `magenta`, `History`
   `green`, `Memory` `blue`, `Conversation` `yellow`, `ToolCalls` `red`, `ToolDefinitions`
   `bright-magenta`, `Other` `muted` (palette names, so the user's theme applies). Below it, four
   rows, label muted on the left and value right-aligned: `Hygiene` `<pct>% · <u>/<t>` (bold),
   `Historian` `idle` or `running` (`accent`), `Memories` `<a>/<b>`, `Status` `C:<n> Q:<n>
   N:<n>`.

### Borrowed Claude limits (deck-daemon)

6. The daemon keeps, in memory only, the last meters any Claude Code terminal reported and when.
   An OpenCode terminal whose provider id is `claude-agent` (OpenCode's Claude Agent provider,
   which runs on the Claude subscription) gets those meters as a `Meters` part with `as_of_ms`
   set to when they were reported, and gets them again whenever a Claude Code terminal reports
   new ones; a later OpenCode snapshot never replaces them (sub-spec 01: each change touches only
   its part). When a snapshot's provider id is not (or is no longer) `claude-agent`, the daemon
   applies `Meters(None)`: other OpenCode providers show no usage rows (overview decision 5). After a daemon restart
   there are none until a Claude Code status line runs. All Claude Code terminals are taken to be
   one Claude account: with two accounts, the last report wins, and the docs say so.

## Screen

OpenCode with Magic Context, filled look, default width (36 text cells between the padding
columns; an icon is its two-cell slot). The header reads `Profile: anthropic` once sub-spec 07's
command set it; here it does not:

```text
░░Redesign TUI to match OpenCode      ░░
░░                                    ░░
░░▼ Context                  v0.49.116░░  ← version muted
░░15.9% / 65%              159K / 1.0M░░
░░▓█████████████████████████▒▒▒▒▒▒▒▒▒▒░░  ← category colours, then element
░░Hygiene                6.5% · 5K/77K░░  ← value bold
░░Historian                       idle░░
░░Memories                       18/18░░
░░Status                   C:0 Q:0 N:0░░
░░                                    ░░
░░▶ MCP (3 active)                    ░░
░░                                    ░░
░░▼ Provider: Claude Agent            ░░
░░Sonnet 5.5 · medium                 ░░
░░● 7d 9%                             ░░
░░resets in 6d 8h · seen 4m ago       ░░
░░                                    ░░
░░▼ Subagents                         ░░
░░● 0 run · ✓ 1 done · × 0 errors     ░░
░░✓ 1: Review TUI redesign spec  12:16░░
░░  ──────────────────────────────────░░
░░  spec-reviewer …us 5.5 · medium 89K░░  ← the model cut from the left
```

(`spec-reviewer Opus 5.5 · medium 89K` is 37 cells with its indent, one too many, so the model
loses `Op` for `…`.)

## Acceptance criteria

- [ ] The plugin text test is extended: the rendered plugin runs `agent-status --agent opencode`,
      has the 2 s throttle and the Magic Context call with its 1 s timeout, and `status` reports
      an older plugin without them `stale`.
- [ ] Reducer unit tests: a full snapshot, one without `magic`, `v` other than 1 dropped, bounds,
      depth cut at 4, failed subagents counted, a fixed `now_ms`.
- [ ] Daemon test: an OpenCode terminal on `claude-agent` gets the meters a Claude Code terminal
      reported, with `as_of_ms`; a newer Claude report updates it; a later OpenCode snapshot keeps
      them; a snapshot that switches to another provider removes them; another provider gets
      none.
- [ ] End-to-end: a fake `opencode` that runs `deck agent-status --agent opencode` with a fixture
      snapshot (with `magic`); the capture shows the Screen's sections. A second fixture without
      `magic` shows the plain Context section.
- [ ] Checked against a live OpenCode 2.4 with Magic Context on this machine by the worker or the
      lead: the column's numbers match OpenCode's own sidebar for the same session; or the reason
      it could not be checked is in the feature doc.
- [ ] `docs/features/agents.md` (the plugin's snapshot, Magic Context),
      `docs/features/agent-sidebar.md` (OpenCode's and Magic Context's sources, the mapping,
      borrowed limits and the one-account rule) and `docs/features/privacy.md` (the snapshot's
      contents; the Magic Context call and its token stay inside OpenCode's process) are updated.
- [ ] `cargo clippy -p deck -p deck-core -p deck-daemon -p deck-tui --all-targets -- -D warnings`
      and `just test-crate` for each pass.

## Tests

- `deck-core`: the snapshot reducer.
- `deck-daemon`: borrowed meters.
- `deck`: the plugin text, `hooks status` for an older plugin.
- `deck-tui`: the Magic Context rows and the category bar.
- End-to-end: the scenario above.

## Notes

- The plugin runs in each OpenCode TUI's own process (DECK-13), so each terminal reports its own
  session even when several TUIs share one OpenCode server.
- Magic Context's server is per directory; the plugin asks the one for the session's directory,
  as Magic Context's own TUI does after its 0.49 change for sessions outside the start directory.
- The Magic Context bearer token is a per-process key that Magic Context writes for its own TUI,
  which runs in the same OpenCode process as deck's plugin; it is read there and never sent
  anywhere but to that local server.
