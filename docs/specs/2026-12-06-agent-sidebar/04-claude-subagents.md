---
type: shippable
status: draft
---

# 04 — Claude Code's subagents; the Subagents section

## Scope

The user can try: in Claude Code inside deck (hooks installed again), ask for work that starts
subagents; the column's Subagents section shows `● 2 run · ✓ 1 done`, then per subagent its mark,
number, title and running clock, a timeline rule, and its agent, model, effort and tokens.

Crates: `deck-core` (the event mapping, `hook_events()`), `deck` (`agent_event.rs` reading the
subagent's metadata, `hooks.rs`), `deck-tui` (`agent_column.rs`: the Subagents section).

Start from `deck-core::agents::hook_events` and `describe_hook`, `deck agent-event`'s Claude Code
path, and sub-spec 02's clock timer rule.

## Requirements

### Events (deck-core, deck)

1. `deck hooks install claude` adds `SubagentStart` and `SubagentStop` to Claude Code's events
   (same entry shape: no matcher, `"async": true`); `status` reports a set without them `stale`.
   Neither changes the agent's status or activity line.
2. `SubagentStart` (`agent_id`, `agent_type`): `deck agent-event` sends, besides its usual
   request, a `Request::AgentInfo` with `Change::Subagent { id: agent_id, agent: agent_type,
   status: Running, started_ms: now }` (with the metadata of requirement 4 when it is already
   there). An event with an empty `agent_type` (Claude Code's own internal agents, per the hooks
   reference) is ignored.
3. `SubagentStop` (`agent_id`, `agent_type`, `agent_transcript_path`): one update with, in this
   order, a `Subagent` change with status `Done` carrying what the files below give (an upsert of a known id fills
   fields and never changes its status or start, sub-spec 01 requirement 2), then `SubagentEnded
   { id, status: Done, ended_ms: now }`. For an id never started both are ignored by `apply`.
4. The metadata, read by `deck agent-event` (it runs as the user, in the hook), never by the
   daemon: next to `agent_transcript_path` (on `SubagentStop`), or at
   `<transcript_path without .jsonl>/subagents/agent-<agent_id>.meta.json` (on `SubagentStart`),
   the `.meta.json` file (at most 16 KiB): `description` → `title`, `model` → `model`, `effort` →
   `effort`, `agentType` → `agent` when the event had none. From the subagent's transcript (the
   last 64 KiB only), the last `assistant` entry's `message.model` (a full model id, preferred
   over the meta alias) and `message.usage` (`input_tokens + cache_creation_input_tokens +
   cache_read_input_tokens + output_tokens` → `tokens`). Both formats are undocumented (overview
   sources): a missing file, a field of another type or a parse error gives nothing for that
   field, never an error. Paths are used only to read; no path is sent. The time budget of
   `deck agent-event` (500 ms) covers the reads.
5. A model id is shown in a short form, by a pure helper: `claude-opus-5-5` → `Opus 5.5` (drop
   `claude-`, a trailing 8-digit date, words capitalised, number parts joined with `.`); an alias
   (`opus`) is capitalised.
6. Status of a subagent still `Running` when the main session's `SessionEnd` or a new session id
   arrives: the info is cleared anyway (sub-spec 01). A `Stop` of the main session (no
   `agent_id`) with `background_tasks` empty sends `EndRunning { status: Stopped, ended_ms: now }`
   (a lost `SubagentStop`).

### The Subagents section (deck-tui)

7. The section is left out while the list is empty or `None` (a session that started no subagent
   shows none). Header `▼ Subagents`. Row 1, the tally: `● <n> run` in `warning` (the dot icon), `✓ <n> done`
   in `ok`, `× <n> errors` in `error` (only for an agent that reports failures, overview decision
   15; `Stopped` ones count in neither and show `■ <n> stopped` muted when there are any), joined
   by `·` in `muted`.
8. Per subagent, in start order (depth indents by two columns, sub-spec 06 fills depth), three
   rows:
   - its mark (the spinner in `accent` while `Running`, `Tick` in `ok`, `Cross` in `error`, `Stop`
     in `muted`), `<n>: ` (its 1-based place in the list) and the title (else the agent, else
     `subagent`), cut with `…`; right-aligned, the clock: the time from `started_ms` to
     `ended_ms` or now, `m:ss`, `h:mm:ss` from an hour, muted;
   - the timeline rule, indented two columns: the subagents' spans on one shared axis from the
     first start to the latest end or now (a running one reaches now), the column's text width
     minus the indent; this subagent's span drawn as `─` in its mark's colour (at least one cell),
     the rest blank;
   - indented two columns, muted: `<agent> <model> · <effort> <tokens>`, each part only when
     known, the tokens in the short form of sub-spec 03; when the row is too long the model is
     cut from the left with `…` (`spec-reviewer …us 5.5 · medium 89K`), then the agent.
9. At most the 12 newest subagents are shown, older ones folded into one muted row `+<n> earlier`.
   A running clock ticks once a second while the column is visible (sub-spec 02's rule).

## Screen

Two running, one done, filled look, default width: the 36 text cells between the two padding
columns on each side (`░░`); an icon is its two-cell slot (`✓ `):

```text
░░▼ Subagents                         ░░
░░● 2 run · ✓ 1 done                  ░░  ← warning, ok; separators muted
░░✓ 1: Review TUI redesign spec  12:16░░  ← tick ok, clock muted
░░  ────────────                      ░░  ← ok
░░  spec-reviewer Opus 5.5 · high 89K ░░  ← muted
░░⠹ 2: Build sub-spec 01          3:05░░  ← spinner accent
░░        ────────────────────────────░░  ← accent, reaches now
░░  worker Sonnet 5.5 · medium 41K    ░░
░░⠹ 3: Explore the layout code    0:42░░
░░                        ────────────░░
░░  Explore Haiku 5.5                 ░░
```

## Acceptance criteria

- [ ] Unit tests: the two events map to the right changes; an empty `agent_type` is ignored; the
      meta and transcript readers with real-shaped fixtures (written by the test, no real user
      file), a missing file, a truncated last line, a field of the wrong type; the short model
      form; `Stop` with no background tasks stops the running ones.
- [ ] Hooks tests: install adds the two events; `status` reports an install without them `stale`.
- [ ] End-to-end: a fake `claude` sends `SubagentStart` twice and `SubagentStop` once with fixture
      files; the capture shows the tally, the three rows per subagent and the rules; a capture a
      second later shows a running clock advanced.
- [ ] Drawing unit tests: the timeline at the axis ends, a zero-length span, the left cut of the
      model, `+<n> earlier`, depth indent.
- [ ] `docs/features/agents.md` (the two events) and `docs/features/agent-sidebar.md`
      (Subagents, Claude Code's sources, that the metadata format is undocumented) are updated.
- [ ] `cargo clippy -p deck -p deck-core -p deck-tui --all-targets -- -D warnings` and `just
      test-crate` for each pass.

## Tests

- `deck-core`: event mapping, model short form.
- `deck`: the metadata readers.
- `deck-tui`: the section drawn into a buffer, the clock timer rule.
- End-to-end: the scenario above.

## Notes

- `SubagentStop` also fires for Claude Code's internal agents with the session's own
  `agent_type` (often empty); the hooks reference says so, hence requirement 2's filter, which
  `SubagentStop` shares (an id never started is ignored).
- The hook does not carry the subagent's description; the `.meta.json` file does. If a future
  Claude Code moves it, the title falls back to the agent type.
