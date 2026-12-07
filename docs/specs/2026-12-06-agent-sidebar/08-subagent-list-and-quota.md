---
type: shippable
status: done
---

# 08 — The subagent list, the loader and OpenCode's quota

## Scope

The user's third look at the column, on 7 Dec 2026:

> - Display only the last 7 subagents, unless there are more than 7 running so in this case show
>   all of them. Display a clickable "7 more..." that expands to display all of them, and a
>   button at bottom for "show less"
> - Display an actual loader for the running subagent, instead of the static yellow thing.
> - Change the order of the subagents: Title, Agent Name, Timeline
> - Invert the order of agents, from latest to oldest
> - The Provider doesn't display the quota

and, about OpenCode's quota: "For Google Antigravity, we connect via ACP, so we should be able to
fetch that too. Also, OpenCode should be able to report OpenCode Go plan quotas".

This sub-spec changes sub-spec 07's Subagents rows (requirements 7 and 8) and gives OpenCode
sessions usage limits. Everything else of 07 stays.

Crates: `deck-core` (`agent_info.rs`: `Provider.id`, the usage source; the OpenCode reducer; the
OpenCode Go parser), `deck-daemon` (`server/usage.rs`, `server/info.rs`), `deck-tui`
(`agent_column.rs`, `agent_column/sections.rs`, `app.rs`), `deck` (the OpenCode plugin).

## Requirements

### The list

1. **Newest first.** Subagents are drawn in the reverse of the order the agent sends them (07
   requirement 7): the last in the agent's order on top. A subagent keeps its number, its place
   in the agent's order, whatever its row.
2. **Three rows each, in this order:** the title row (mark, `<n>: <title>`, clock), the details
   row (`<agent> · <model> · <effort>`, tokens right-aligned), then the lane, each as 07
   requirement 7 describes it, except that the lanes' shared axis spans the subagents shown, so
   it changes when the full list opens.
3. **The short list.** By default the section shows the short list: the 7 newest subagents, or,
   when more than 7 are running, every running one (and no done one). When some are not shown,
   one more row `<k> more…` in `accent`, from the third cell (`k` the count not shown). A click
   on it shows the full list, whose last row is then `show less` in `accent`, from the third
   cell; a click on it goes back to the short list. The choice is kept per terminal until the
   terminal closes; a new agent session (its subagents cleared) goes back to the short list.
   Section folding (02, 07 requirement 2) and scrolling (07 requirement 8) are unchanged.
4. **Hits.** The column's hit test returns a `Hit`: a section header, `More`, `Less`, or a
   subagent's id (used by sub-specs 09 and 10). The hover is kept per `(terminal, Hit)` and is
   drawn on the header, `more…` and `show less` rows (02 requirement 6) at the same position the
   draw used, scrolled or not. A click on `more…` or `show less` in an unfocused terminal's
   column does not focus it, as a header click does not.
5. **A loader.** A running subagent's mark is the exact loader the sidebar already draws for a
   working agent, `Icon::Spinner` through the sidebar's own drawing path, in every tier as the
   sidebar draws it (its image where the sidebar uses the image, its glyph frames elsewhere), at
   the sidebar's rate, followed by one blank (the user, 7 Dec 2026: "use the same loader icon we
   already had. dont import a new icon for that"). This is the one exception to 07 requirement 1.
   No new icon or glyph is added. The tally's run group keeps `●`. The
   spinner turns while such a row is drawn (column shown, section open, row not scrolled away),
   whatever the agent's own status: the draw sets a flag, as it does for the clock, and
   `arm_spinner`'s condition becomes "the view spins, or a running subagent row was drawn". A
   Claude Code subagent whose `SubagentStop` never came keeps turning until the session's next
   fully idle `Stop` (04 requirement 6).

### Quota for OpenCode

6. **The provider's id.** `agent_info::Provider` gains `id: Option<String>` (OpenCode's
   provider id, cut to 64 characters), merged like the other fields (a `Some` replaces, `None`
   keeps). It travels in `Request::AgentInfo` and `ServerMsg::AgentInfo` (the branch's
   unreleased `PROTOCOL_VERSION` 35; `Provider` is positional, so the field goes last) and is
   never drawn. The plugin's snapshot sends `provider.id` and the OpenCode reducer passes it on;
   Claude Code and Antigravity send none.
7. **Usage sources.** A pure `agent_info::usage_source(kind, provider_id) -> Option<UsageSource>`
   says whose limits a terminal shows: Claude Code → `Claude`; Antigravity → `Antigravity`;
   OpenCode with provider `claude-agent` (OpenCode's built-in Claude Agent provider, which signs
   in with Claude Code's login) → `Claude`; OpenCode with provider `opencode-go` → `OpenCodeGo`; anything else → none. The usage runner of 03 and 05 is
   keyed by `UsageSource`, not by agent kind: its triggers, its one run in flight plus one
   queued, its last answer, `apply_meters`, `usage_for_new_info` and `usage_config_changed` all
   take the source, and a terminal gets the meters of its own source.
8. **OpenCode Go.** The `OpenCodeGo` source runs the first word of `[agents.opencode] command`
   with `api experimental.usage.limits` (OpenCode's own server, which holds the user's login;
   deck reads no credential), as the agent listing runs `opencode api session.list`, with the
   usage runner's time and output limits (30 s, 64 KiB) and `OPENCODE_DISABLE_AUTOUPDATE=true`. A pure `agent_info::parse_opencode_usage(json)` reads
   `data.go.rolling`, `data.go.weekly` and `data.go.monthly` (`percent`, `resetsAt`) as the
   meters `5h`, `7d` and `30d`; `data` null or no `go` gives an empty answer (no meters, not a
   failure), anything unreadable a failed run.
9. **When the source changes.** After a whole update is applied (never change by change: the
   OpenCode reducer sends `Provider(None)` before `Provider(Some)`), the daemon compares the
   terminal's source before and after. To a source: the last answer of that source at once
   (`usage_for_new_info`), and a run. From a source to another or to none: `Meters(None)`, then
   as "to a source". An OpenCode terminal's triggers are then those of 03 requirement 6: its
   idle transition and becoming hooked, plus its source changing.
10. **One account.** As in 03 requirement 8, a source's limits are those of the account its
    command sees. OpenCode's Claude Agent provider can use another Claude login (its own
    `CLAUDE_CONFIG_DIR`, or several accounts in rotation), so the limits shown may be another
    account's; the feature doc says so.

## Screen

The short list, nine subagents, two running (the filled look, default width):

```text
▼ Subagents
● 2 run · ✓ 7 done · ✕ 0 errors
⠹ 9: Review DECK-59 sub-spec 07  0:42
  reviewer · Opus 5.5 · high    123K
  ·································━
⠹ 8: DECK-59 sub-spec 07 fixes   3:05
  worker · Opus 5.5 · medium     98K
  ··························━━━━━━━━
✓ 7: Review DECK-59 sub-spec …   5:18
  reviewer · Fable 5.2 · high   171K
  ··················━━━━━·········
  … four more subagents …
  2 more…
```

The full list, its last rows:

```text
✓ 1: Deck agent data invento…   1:29
  explorer · Opus 5.5 · high     76K
  ━·································
  show less
```

## Acceptance criteria

- [x] Drawing unit tests: newest first with the numbers kept; the three rows in the new order;
      the short list with `<k> more…`; more than 7 running shows every running one; the full
      list ends with `show less`; the spinner's frames.
- [x] Through `App`: a click on `<k> more…` and on `show less` switches the list, kept per
      terminal and reset by a new session; `Hit` and the hover stay right with the extra rows,
      folded sections and scrolled content; neither click focuses an unfocused terminal.
- [x] The spinner timer runs only while a running subagent's row is drawn (tested with the
      existing `Instant` arguments, no wall clock).
- [x] `usage_source` and `parse_opencode_usage` unit tests (null data, no `go`, the three
      windows, unreadable JSON); `Provider.id` merge and round-trip.
- [x] Daemon tests with fake `claude` and `opencode` on `PATH`: an OpenCode terminal on
      `claude-agent` triggers a claude run and gets its meters; on
      `opencode-go` an `opencode api experimental.usage.limits` run; on another provider none;
      several snapshots on one provider keep the meters; a provider change clears them and
      starts a run of the new source.
- [x] End-to-end: the OpenCode capture shows the newest-first short list with `<k> more…`, and
      the Provider with meters for `claude-agent` (a fake `claude` on the daemon's `PATH`,
      `DECK_TEST_NO_USAGE` removed).
- [x] `docs/features/agent-sidebar.md` (the list, the loader, OpenCode's quota and the
      one-account caveat), `docs/features/agents.md` (the usage sources), `docs/features/privacy.md`
      (the OpenCode command), `docs/architecture.md` (`Provider.id`, the usage sources) updated.
- [x] `cargo clippy` with warnings denied and `just test-crate` for each crate touched pass;
      `just check` passes before the commit (lead).

## Notes

- Requirement 7 reverses an earlier choice (6 Dec 2026), which dropped borrowed Claude meters
  for OpenCode because `claude-agent` was taken to be a provider of the user's own. It is
  OpenCode's own: `@opencode/schema` 2.4.4 `dist/provider.js` defines
  `claudeAgent: "claude-agent"`, and <https://opencode.ai/docs/claude-agent> describes it as a
  built-in provider that uses Claude Code's login.
- Open (asked to the user on 7 Dec 2026): an OpenCode session on Antigravity. The user's OpenCode
  lists a provider `agy` (package `aisdk:opencode-agy`), which is not one of OpenCode's own
  provider ids, and the npm package `opencode-agy` describes a tool, not a provider. Until it is
  known which published provider it is, deck shows no Antigravity limits for OpenCode (overview
  decision 4).
- `opencode api experimental.usage.limits` was run on 7 Dec 2026 (OpenCode 2.4.5) and answered
  `{ location, data: null }`; the limits are per OpenCode Console workspace, so the run's
  directory (`~`) does not change them. `monthly` resets with the paid period, so its `30d`
  label is approximate.
- OpenCode Go's limits: <https://opencode.ai/docs/go> ("Usage limits": `rolling`, `weekly`,
  `monthly` with `percent` and `resetsAt`); OpenCode's server reports them through
  `experimental.usage.limits` (`@opencode/schema` 2.4.4 `usage-limits.d.ts`, `Info.go`). On the
  user's machine on 7 Dec 2026 the call answered `data: null`; why (sign-in through `/connect`
  versus a key) was not established, so a null answer shows no meters.
