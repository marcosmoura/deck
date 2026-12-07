---
type: shippable
status: done
---

# 12 — Claude Code's usage limits without the 35 s wait

## Scope

The user, 7 Dec 2026: "btw, the quota is still not being visible in the sidebar!", and on a
longer timeout: "Unnaceptable for 30s of wait!!! Figure that out!".

`claude -p /usage` (sub-spec 03) now takes about 35 s: before it prints anything it computes the
"What's contributing to your usage?" breakdown over every local session (912 in a day on the
user's Mac, ~32 s of CPU), and the daemon's 30 s limit kills it, so nearly every run fails
(`usage claude: failed: timeout` in the user's daemon log) and no meters show. There is no
documented way to skip the breakdown in print mode. In the interactive TUI, `/usage` draws the
limits at once (0.3 s) and scans the sessions afterwards (`✶ Scanning local sessions…`), so the
whole run takes about 4 s. CodexBar reads Claude Code's limits the same way, through a PTY.

This sub-spec replaces the Claude Code usage command of sub-spec 03 with an interactive run in a
hidden PTY. Antigravity (`agy usage --json`, 3.5 s) and OpenCode Go are unchanged. Everything else
of 03 and 08 (triggers, one in flight plus one queued per source, the 30 min rule, `[agent_sidebar]
usage`, the `claude-agent` mapping, `DECK_TEST_NO_USAGE`) stays.

The user can try: with a Claude Code or a `claude-agent` OpenCode terminal in deck, the Provider
block shows `● 7d …%` a few seconds after an answer.

Crates: `deck-core` (the pure steps and the screen parse), `deck-daemon` (`server/usage.rs`: the
hidden PTY run).

## Requirements

1. **The run.** For the `Claude` source the daemon starts `<[agents.claude] command's first word>
   --strict-mcp-config --settings {"disableAllHooks":true}` in a hidden PTY of 140 × 50 with an
   emulator of its own (never a deck terminal: no model entry, no view, no client sees it), with
   the triggering session's environment (03 requirement 8) plus `DISABLE_AUTOUPDATER=1` and
   `TERM=xterm-256color`, in its own process group, in a directory deck owns:
   `<deck state dir>/claude-usage/` (created `0700`), never a project and never the home folder,
   so the run's prompt history lands under that folder, not the user's.
2. **The steps.** Pure functions in a new `deck_core::agent_info::claude_usage` over sub-spec
   10's screen reader (`deck_core::screen`) return the keys to send or a verdict; the daemon reads
   the emulator after the PTY's output:
   - **Trust dialog** (`Yes, I trust this folder`, u-01): only when the dialog names deck's own
     folder, `↓` then `Enter` (Claude Code then remembers that folder as trusted, which the
     privacy doc says); any other folder is a stop.
   - **Ready** (the `❯ ` prompt between its two rules, u-02): type `/usage`; when the completion
     menu's first row is `❯ /usage` (u-03), `Enter`.
   - **Limits** (u-04): the `Usage` tab's blocks, each a title row (`Current session`, `Current
     week (all models)`, `Current week (<model>)`), a row ending `<n>% used`, and a `Resets …` row.
     Done when at least one block is read and the screen holds `What's contributing` or `Usage
     credits` or `Session` below them (the limits are drawn whole). The blocks are turned into the
     same meters as `parse_claude_usage` gives (`5h`, `7d`, `7d <model>`, the reset of each), by
     sharing its label and reset rules.
   - Anything else waits; nothing recognised in time is a failed run.
3. **Bounds and end.** At most 15 s from start to the limits (the daemon's injectable clock),
   then the run ends: `SIGTERM` to its process group, `SIGKILL` after 2 s, the PTY closed. A
   failed run follows 03's failed-run rule. The output read is capped at 256 KiB. Shutdown,
   freeze and `deck upgrade` end a run in flight as they do today (03).
4. **Privacy.** Only the meters are kept; no screen text is logged or saved (log lines stay
   `usage claude: ok` / `failed: <reason>`).

## Acceptance criteria

- [x] Pure tests over the recorded screens (`crates/deck-core/tests/fixtures/claude-usage/`,
      u-01 to u-04, Claude Code 2.1.335): the trust dialog for deck's folder and for another
      one, the prompt, the completion menu, the limits read into meters equal to what
      `parse_claude_usage` gives for the same values, a screen with only half the blocks drawn
      waiting, an unknown screen.
- [x] Daemon tests with a fake `claude` on `PATH` that replays the fixtures as it gets keys: an
      answer gives the meters; a fake that never draws the limits fails at 15 s on the manual
      clock and is killed; a fake that ignores `SIGTERM` is killed; the directory is created
      `0700`; the triggers, queue and 30 min rule unchanged (existing tests pass).
- [x] `docs/features/agents.md` (Usage limits: how Claude Code's are read), `docs/features/
      privacy.md` (the hidden run, its folder, the trust Claude Code remembers, `/usage` in Claude
      Code's prompt history for that folder), `docs/architecture.md` (Agents: the usage run)
      updated.
- [x] `cargo clippy` with warnings denied and `just test-crate` for each crate touched pass;
      `just check` passes before the commit (lead).

## Notes

- Measured on 7 Dec 2026 (Claude Code 2.1.335): `claude -p /usage` 35 s to first byte, 51 s on a
  second run; interactive start about 3 s, the limits 0.3 s after `/usage`. Recorded through a
  throwaway deck daemon with `deck capture --ansi`; the user's home path replaced.
- If a later Claude Code adds a fast print-mode source for the limits, this run can go back to
  print mode.
