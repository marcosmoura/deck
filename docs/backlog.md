# Backlog

Read when you decide what to build next, pick up a task, or add, start or finish one.

The rules (statuses, dependencies, picking the next task, keeping it current) are in the agent-workflow plugin's `roadmap` skill; this file holds only the data.

## Queue

Every open task, in the order the user set on 22 Nov 2026 (DECK-59 placed after DECK-58 on 6 Dec 2026; DECK-60 placed first on 7 Dec 2026, built at once; DECK-61 placed first on 7 Dec 2026). The list order is the priority; adding or removing an item needs no renumbering.

1. DECK-61 The daemon survives quitting the terminal app on macOS
2. DECK-59 Agent sidebar for every agent terminal
3. DECK-41 Flaky test of the output pause during an upgrade
4. DECK-49 Hardening for daily use

### Not ordered yet

Open tasks the user has not placed in the queue:

- DECK-32 Harden release credentials
- DECK-33 Signed releases checked by install.sh
- DECK-34 Third-party licence notices
- DECK-35 Setting for program clipboard writes
- DECK-36 Setting for kitty file mediums
- DECK-38 Daemon not dumpable on Linux
- DECK-55 Google Antigravity CLI as an agent

## Tasks

| ID      | Title                                                  | Status      | Depends on                                                    | Spec                                                                         |
| ------- | ------------------------------------------------------ | ----------- | ------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| DECK-01 | Core daemon and terminal                               | done        | —                                                             | [core-daemon-terminal](specs/2026-11-22-core-daemon-terminal/00-overview.md) |
| DECK-02 | Sessions, projects, panels and sidebar                 | done        | DECK-01                                                       | [sessions-sidebar](specs/2026-11-22-sessions-sidebar/00-overview.md)         |
| DECK-03 | Grid layout                                            | done        | DECK-02, DECK-08                                              | [grid-layout](specs/2026-11-22-grid-layout/00-overview.md)                   |
| DECK-04 | Persistence across daemon restarts                     | done        | DECK-03, DECK-08                                              | [persistence](specs/2026-11-22-persistence/00-overview.md)                   |
| DECK-05 | Control API                                            | done        | DECK-03, DECK-04                                              | [control-api](specs/2026-11-22-control-api/00-overview.md)                   |
| DECK-06 | Agent status, hooks and resume                         | done        | DECK-05, DECK-04                                              | [agent-status](specs/2026-11-22-agent-status/00-overview.md)                 |
| DECK-08 | Config and theming                                     | done        | DECK-02                                                       | [config-theming](specs/2026-11-22-config-theming/00-overview.md)             |
| DECK-09 | Sidebar titles with icons                              | done        | DECK-06                                                       | [sidebar-titles](specs/2026-11-22-sidebar-titles/00-overview.md)             |
| DECK-10 | Sidebar mouse and buttons                              | done        | DECK-06                                                       | [sidebar-mouse](specs/2026-11-22-sidebar-mouse/00-overview.md)               |
| DECK-11 | Restore agent sessions                                 | done        | DECK-06, DECK-10                                              | [agent-restore](specs/2026-11-22-agent-restore/00-overview.md)               |
| DECK-12 | Agent logos as images                                  | done        | DECK-09                                                       | [agent-logos](specs/2026-11-23-agent-logos/00-overview.md)                   |
| DECK-13 | OpenCode v2 hooks                                      | done        | DECK-06                                                       | —                                                                            |
| DECK-14 | Release workflow and local install                     | done        | —                                                             | —                                                                            |
| DECK-15 | Mouse text selection, copy on select                   | done        | —                                                             | —                                                                            |
| DECK-16 | Call projects spaces                                   | done        | —                                                             | —                                                                            |
| DECK-17 | Floating bar, sidebar highlight, menus                 | done        | —                                                             | [floating-bar-menus](specs/2026-11-23-floating-bar-menus/00-overview.md)     |
| DECK-18 | Sidebar reorder and space gaps                         | done        | —                                                             | [sidebar-reorder](specs/2026-11-23-sidebar-reorder/00-overview.md)           |
| DECK-19 | Images in panels                                       | done        | —                                                             | [kitty-images](specs/2026-11-23-kitty-images/00-overview.md)                 |
| DECK-20 | Built-in icons                                         | done        | —                                                             | [builtin-icons](specs/2026-11-23-builtin-icons/00-overview.md)               |
| DECK-21 | Live upgrade                                           | done        | DECK-19                                                       | [live-upgrade](specs/2026-11-23-live-upgrade/00-overview.md)                 |
| DECK-22 | Terminal compatibility                                 | done        | DECK-19                                                       | [terminal-compat](specs/2026-11-23-terminal-compat/00-overview.md)           |
| DECK-23 | Daemon stats and stress tests                          | done        | —                                                             | [daemon-stats](specs/2026-11-23-daemon-stats/00-overview.md)                 |
| DECK-24 | Scrollback search and copy mode                        | done        | DECK-19                                                       | [copy-search](specs/2026-11-23-copy-search/00-overview.md)                   |
| DECK-25 | Release automation and Homebrew                        | done        | —                                                             | [release-homebrew](specs/2026-11-23-release-homebrew/00-overview.md)         |
| DECK-26 | Security, privacy and performance reviews              | done        | DECK-19, DECK-20, DECK-21, DECK-22, DECK-23, DECK-24, DECK-25 | [reviews](specs/2026-11-23-reviews/00-overview.md)                           |
| DECK-27 | Terminals in the sidebar                               | done        | —                                                             | [sidebar-terminals](specs/2026-11-24-sidebar-terminals/00-overview.md)       |
| DECK-29 | Recreate the Homebrew tap                              | done        | DECK-25                                                       | —                                                                            |
| DECK-30 | Blinking cursor shapes                                 | done        | DECK-22                                                       | —                                                                            |
| DECK-31 | Install the agent skill with deck skills               | done        | —                                                             | —                                                                            |
| DECK-32 | Harden release credentials                             | todo        | —                                                             | —                                                                            |
| DECK-33 | Signed releases checked by install.sh                  | needs spec  | —                                                             | —                                                                            |
| DECK-34 | Third-party licence notices                            | todo        | —                                                             | —                                                                            |
| DECK-35 | Setting for program clipboard writes                   | todo        | DECK-26                                                       | —                                                                            |
| DECK-36 | Setting for kitty file mediums                         | todo        | DECK-26                                                       | —                                                                            |
| DECK-38 | Daemon not dumpable on Linux                           | todo        | —                                                             | —                                                                            |
| DECK-39 | Client exits when its terminal closes                  | done        | —                                                             | [client-hangup](specs/2026-11-24-client-hangup/00-overview.md)               |
| DECK-41 | Flaky test of the output pause during an upgrade       | todo        | —                                                             | —                                                                            |
| DECK-48 | Collapsed sidebar                                      | done        | —                                                             | [collapsed-sidebar](specs/2026-11-25-collapsed-sidebar/00-overview.md)       |
| DECK-49 | Hardening for daily use                                | ready       | DECK-26, DECK-41                                              | [hardening](specs/2026-11-26-hardening/00-overview.md)                       |
| DECK-50 | Agent activity in the sidebar                          | done        | —                                                             | [agent-activity](specs/2026-11-26-agent-activity/00-overview.md)             |
| DECK-51 | Notifications that open their panel                    | done        | —                                                             | —                                                                            |
| DECK-52 | Notification clicks that reach the terminal            | done        | —                                                             | —                                                                            |
| DECK-53 | Drop Codex, fix the restore listings                   | done        | —                                                             | —                                                                            |
| DECK-54 | Agents working while background work runs              | done        | —                                                             | —                                                                            |
| DECK-55 | Google Antigravity CLI as an agent                     | done        | —                                                             | [antigravity](specs/2026-12-04-antigravity/00-overview.md)                   |
| DECK-56 | Clickable links                                        | done        | —                                                             | [links](specs/2026-12-05-links/00-overview.md)                               |
| DECK-57 | Links open on ctrl+click inside deck                   | done        | DECK-56                                                       | —                                                                            |
| DECK-58 | Uniform TUI in OpenCode's style                        | done        | —                                                             | [uniform-tui](specs/2026-12-06-uniform-tui/00-overview.md)                   |
| DECK-59 | Agent sidebar for every agent terminal                 | in-progress | DECK-58                                                       | [agent-sidebar](specs/2026-12-06-agent-sidebar/00-overview.md)               |
| DECK-60 | Deck.app for macOS                                     | done        | —                                                             | —                                                                            |
| DECK-61 | The daemon survives quitting the terminal app on macOS | draft spec  | —                                                             | [daemon-launchd](specs/2026-12-07-daemon-launchd/00-overview.md)             |

### Withdrawn

| ID      | Title                                               | Withdrawn   | Reason                                                                                                        |
| ------- | --------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------- |
| DECK-07 | Auto-named panels                                   | 22 Nov 2026 | Taken over by DECK-09 sub-spec 01, which names panels after every program, not only agents ([note](#deck-07)) |
| DECK-28 | Stress suite follow-ups                             | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 10 and 11                         |
| DECK-37 | Fuzz target for the emulator feed                   | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 09                                |
| DECK-40 | List OpenCode sessions without loading repositories | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 03                                |
| DECK-42 | Terminal history sized by width                     | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 07                                |
| DECK-43 | State lock never held across emulator calls         | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 05                                |
| DECK-44 | Client image memory released                        | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 06                                |
| DECK-45 | Images kept across a panel switch                   | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 06                                |
| DECK-46 | Terminal output read while the emulator works       | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 04                                |
| DECK-47 | Queued frames merged for a slow client              | 26 Nov 2026 | Taken over by [DECK-49](specs/2026-11-26-hardening/00-overview.md) sub-spec 08                                |

## Notes

### DECK-57

**Links open on ctrl+click inside deck**, reported by the user on 6 Dec 2026 after DECK-56 merged: "ctrl + click is NOT working! The links are getting correctly highlighted, but they are not clickable!"

- What: deck turns on mouse reporting, so the outer terminal sends a ctrl+click to deck instead of opening the link. The client opens the link under the pointer itself: a left (or right) press with ctrl on a cell of the last draw's link table runs `open` (macOS) or `xdg-open` (Linux) with the URI as its only argument, without a shell, and the click goes no further (not to the program, not to selection or the menu).
- Why: links are marked but nothing opens them.
- Acceptance: a ctrl+click on a linked cell gives the open action with that URI and nothing else; on an unlinked cell it behaves as before; `deck-tui` tests cover both; `docs/features/links.md` and `docs/features/keys.md` describe it; `just check` passes.

### DECK-56

**Clickable links**, asked by the user on 5 Dec 2026: "Some URLs can't be clickable using ctrl+click", then "Links for local file, urls and others"; plain file paths printed as text are wanted too ("yes!").

- What: pass the links programs attach to text (OSC 8) through to the outer terminal, and mark plain URLs and paths of existing files as links that hold across wrapped rows.
- Why: deck drops OSC 8 links, and the outer terminal cannot join a URL that deck drew on two rows, so file links from agents, `ls --hyperlink` and wrapped URLs do not open.
- Acceptance: the spec's acceptance criteria; every crate's checks and `just check` pass, and `docs/features/links.md` describes it.

### DECK-55

**Google Antigravity CLI as an agent.** Asked by the user on 4 Dec 2026: support Google Antigravity in the same way as OpenCode and Claude; the user chose the `agy` CLI only, since the desktop app and IDE do not run as panels.

- What: add `antigravity` as a third agent kind — detection of the `agy` process, hook-sourced status and activity, the sidebar icon, starting and resuming a conversation, the restore column, skills, config, completion and docs. Antigravity's hooks live in `~/.gemini/config/hooks.json`, use camelCase payloads and fail closed on `PreToolUse` unless the hook prints a decision.
- Why: `agy` is installed on the user's Mac and runs in a terminal like the two agents deck already supports; without hooks its panel shows only process-based `active`/`quiet`, and it cannot be resumed or restored.
- Acceptance: `deck hooks install antigravity` writes deck's hooks without breaking Antigravity's tool gating; a real `agy` session shows working/waiting/idle and an activity line; a panel can start and resume a conversation and the restore dialog lists existing ones; every crate's checks pass and the feature docs describe it.

### DECK-54

**Agents working while background work runs.** Asked for on 28 Nov 2026: an agent that started subagents in the background shows `idle` (done, green mark) as soon as its own turn ends, while the subagents still work.

- What: an agent with background work in flight stays `working`, its line `waiting for <n> subagent(s)` (OpenCode) or `waiting for <n> background task(s)` (Claude Code, as today). OpenCode: the tracker (`deck-core::agents::opencode`) stops dropping the status events of subagent sessions and counts the busy ones; a root turn that ends while one is busy keeps `working`, and the state turns `idle` once the root and every subagent are idle. Claude Code: `Stop` with a non-empty `background_tasks` (subagents and background commands alike: a background dev server keeps the spinner, as the user chose) maps to `working`. The `done` alert fires only on the real end, also after the 60 s fallback to the process state. While OpenCode waits on busy subagents that fallback waits 30 minutes; Claude Code's background subagents keep it fresh with their tool events, and a quiet background command falls back to `quiet`, never `idle`.
- Why: the green mark says the agent is done while it is not.
- Acceptance: unit tests for both agents (a root turn ending with subagents busy stays `working` with its line, the last subagent ending turns it `idle`, a `Stop` with background tasks is `working`); no alert while background work runs; `docs/features/agents.md` updated.

### DECK-53

**Drop Codex, fix the restore listings.** Asked for on 28 Nov 2026: remove Codex support, and the restore dialog never showed an OpenCode session while its Claude Code column was full of odd titles.

- What: Codex goes from every crate and doc (agent kind, detection, hooks, skills, restore column, config, icon, completion, tests); an `[agents.codex]` section in an old config is ignored silently. OpenCode's listing runs `opencode api session.list --param parentID=null` in the home directory instead of `opencode session list`, which lists only the sessions of its working directory's project and so found none. Claude Code's listing keeps only transcripts whose `entrypoint` is `cli` (or that record none), reading further down the files until it has enough: most transcripts on the user's Mac are made by OpenCode and SDK tools using Claude as their model, and their first prompt made the odd titles.
- Why: Codex is not used; the two restore columns were empty or wrong.
- Acceptance: no Codex left in the product or its docs (old specs and reviews excepted); an old config with `[agents.codex]` loads; the restore dialog shows OpenCode sessions of every project, and Claude Code sessions the user started, with their titles; docs updated.

### DECK-52

**Notification clicks that reach the terminal.** Asked for on 26 Nov 2026: a click on a deck notification must bring the user to deck and focus the terminal the notification is about, every time, however long after it appeared. DECK-51's notification focused the panel, not the terminal, and only brought the terminal app forward, so with a second Ghostty window or tab the click landed elsewhere; macOS also refused `terminal-notifier` for an hour on the user's Mac, and nothing was shown or recorded.

- What: the alert names its terminal, and a click focuses that terminal (`deck focus --raise`, one notification per terminal). `--raise` is new: the daemon asks the session's clients to bring their own window forward, which in Ghostty on macOS is exact (the window, tab and split, through Ghostty's AppleScript `focus`). A notifier that fails hands the alert to the terminal's notification. Without deck's own notification, the first return to the terminal after an alert jumps to its terminal, with no time limit. `daemon.log` records each alert, how it was shown, and what a click or a return did, with ids only.
- Why: the click was unreliable and failed without a trace.
- Acceptance: on the user's Mac, a click on a notification of an agent in another space lands on that terminal with deck's Ghostty window in front, also minutes later and with another Ghostty tab selected; a refused notifier still notifies through Ghostty, and coming back jumps; each case leaves its lines in `daemon.log`; docs updated.

### DECK-51

**Notifications that open their panel.** Asked for on 26 Nov 2026: clicking deck's desktop notification did not bring the user to the panel it was about. The terminal's OSC 9 notification tells deck nothing about a click, and DECK-50's jump on focus return did not work for the user in practice.

- What: a new `notify` value, `"system"`, made the default: the client shows the alert itself, with `terminal-notifier` on macOS (`-execute` runs `deck focus --session <name> <terminal>`, `-activate` brings the outer terminal's app forward by its bundle id, `-group` per panel) or `notify-send --action` on Linux (a click runs the same `deck focus`), and falls back to the terminal's notification when neither is installed. Today's OSC 9 becomes `notify = "terminal"`; `"osc9"` stays accepted as its old name; `"bell"` and `"none"` are unchanged. The notification's text is today's.
- Why: a click on the notification is the only reliable sign of which panel the user wants.
- Acceptance: with `terminal-notifier` installed, an alert while the outer terminal is unfocused runs it with the text, the focus command and the app's bundle id, and a click lands on the panel; without it the OSC 9 bytes are written as today; `"terminal"`, `"osc9"`, `"bell"` and `"none"` behave as before; config docs updated.

### DECK-47

**Queued frames merged for a slow client.** Proposed on 25 Nov 2026 by the DECK-26 performance review (F-18, low), accepted by the user.

- What: the daemon queues every frame for a client one after another (`crates/deck-daemon/src/server/queue.rs`), so a client that falls behind receives each intermediate frame of a terminal instead of only its latest state. Merge queued frames of the same terminal, keeping the queue's drop and resync rules correct.
- Why: a slow client should catch up with the screen as it is now, not replay what it missed. Not measured: no scenario showed a client falling behind.
- Acceptance: a test with a client that stops reading shows queued frames of one terminal merged and the screen correct after it reads again; the queue's byte cap and resync still hold.

### DECK-46

**Terminal output read while the emulator works.** Proposed on 25 Nov 2026 by the DECK-26 performance review (F-8, medium, fixed in part), accepted by the user.

- What: each PTY reader hands its bytes to the emulator and waits for the result before reading on (`crates/deck-daemon/src/terminal.rs`, `server.rs`); DECK-26 batches reads that are already waiting, up to 16 KiB. Let the reader keep reading while the emulator feeds the previous batch, without letting one slow terminal delay others.
- Why: output through deck runs at about 0.43 of a bare PTY (82 against 190 MiB/s on macOS); most of the gap left is this wait plus the emulator's own work.
- Acceptance: the `throughput` stress scenario shows a higher ratio to the bare PTY than DECK-26's figures; the `stall` scenario's `deck ls` times do not rise.

### DECK-45

**Images kept across a panel switch.** Proposed on 25 Nov 2026 by the DECK-26 performance review (G-9, low), accepted by the user.

- What: the attach client deletes the outer terminal's copies of images a draw did not use (`crates/deck-tui/src/placed.rs`), so leaving a panel and coming back rebuilds, rescales and re-sends every image on it (measured: 3.1 MB re-sent for one image). Keep recently used outer images for a while, within the client's image budget.
- Why: switching panels should not re-send images the outer terminal already holds.
- Acceptance: the `images` stress scenario shows no bytes re-sent on a switch away and back within the budget; images beyond the budget are still released.

### DECK-44

**Client image memory released.** Proposed on 25 Nov 2026 by the DECK-26 performance review (G-10, info), accepted by the user.

- What: the attach client keeps every received image's pixels for live terminals with no cap of its own (`crates/deck-tui/src/placed.rs`, `Program.pixels`); with 8 images of 16 MiB its footprint reached 148.7 MiB and did not fall after those terminals closed, although the code drops their pixels (`app.rs`, `placed.rs`): the cause is open. Find why the memory stays and cap what the client keeps (the daemon may need to resend on demand).
- Why: the client's memory should follow what is on screen, not every image seen.
- Acceptance: the cause of the retained footprint is named; the `client_memory` scenario shows the footprint falling after the image terminals close and staying under a stated cap with many images.

### DECK-43

**State lock never held across emulator calls.** Proposed on 25 Nov 2026 by the DECK-26 performance review (structural, low priority), accepted by the user.

- What: the daemon holds its state lock while waiting on a terminal's emulator thread in several places (`crates/deck-daemon/src/server.rs`: `input`, `scroll`, `apply_sizes`, `resync`, `send_owed`, attach, and the handoff's `collect`; `pump` is fixed in DECK-26). Each wait is bounded by one feed, about 5 ms on macOS measured, possibly longer on Linux with larger PTY reads.
- Why: one terminal with slow output should never delay keys, frames or `deck ls` in other terminals.
- Acceptance: with one terminal's emulator blocked (a test seam), `deck ls` and a key into another terminal stay at their at-rest latency; measured on Linux too.

### DECK-42

**Terminal history sized by width.** Proposed on 25 Nov 2026 by the DECK-26 performance review (F-11, low), accepted by the user.

- What: each terminal's history is a byte budget sized for 250 columns (`crates/deck-daemon/src/emu.rs`, about 26.6 MiB for 10,000 lines), so every long-lived terminal ends near 26.6 MiB whatever its width, and at 80 columns about two thirds of it is history that `history` hides and never shows. Size the budget from the real width without breaking "at least 10,000 lines up to 250 columns" after a terminal is widened.
- Why: 30 terminals hold about 800 MiB of history today, most of it unreachable.
- Acceptance: the `memory` stress scenario shows a terminal at 80 columns holding about a third of today's memory after its budget fills; widening a terminal keeps at least 10,000 lines.

### DECK-41

**Flaky test of the output pause during an upgrade.** Found on 25 Nov 2026: CI on `main` is red. On macOS (`check (macos-15)`, run 45438787232 at `89edb06`) `deck-daemon`'s `terminal::tests::a_pause_inside_a_csi_holds_it` failed with `assertion left == right failed: held bytes` at `crates/deck-daemon/src/terminal.rs:1275`; it passes locally. The user put it first in the queue so CI goes green. (The same run's Linux failure, `kill_server_during_the_handoff_is_answered_by_the_new_daemon_which_then_stops`, is a real bug and is fixed in DECK-26.)

- What: find why the test of DECK-21's reader pause (bytes of an unfinished escape sequence are held back while the reader is paused) gives a different held-bytes count on a CI runner, and make the test, or the pause, deterministic. A read-only reviewer diagnoses first, from the code and the CI log.
- Why: a red CI on `main` hides real failures; if the pause itself can split a sequence wrongly under load, a live upgrade could hand a half sequence to the new image.
- Acceptance: the cause is named; the test passes 200 runs in a row under parallel load locally and in CI on both platforms; if the pause logic was at fault, a test that failed before the fix.

### DECK-40

**List OpenCode sessions without loading repositories.** Proposed on 24 Nov 2026 by the DECK-26 privacy audit (Q-4, high, security), placed first in the queue by the user.

- What: deck's restore dialog ran `opencode session list` in every space root. In OpenCode 2.4.1 that boots the directory in OpenCode's background service, which imports the repository's plugins and starts its MCP servers (OpenCode 2.4.1, commit `6f05140`: `session list` calls `location.get` with its working directory, whose location middleware builds the instance with discovery on, `packages/server/src/location.ts:75-85`, `packages/core/src/instance.ts:63-120`; plugins are imported, `packages/core/src/plugin/supervisor.ts:146-173`, and MCP servers started, `packages/core/src/mcp/index.ts:905-926`; read from source, not confirmed by a run). DECK-26 sub-spec 03 closes the hole by listing only from `~`, which hides the OpenCode sessions of repositories. This task brings them back safely: one `opencode api GET "/api/session?parentID=null&order=desc&limit=N"` from `~` (an endpoint that boots no location), with the sessions kept whose directory is under a space root. In `crates/deck-daemon/src/server/listing.rs`, with a parser for the `{data, cursor}` answer.
- Why: the restore dialog should show OpenCode sessions of the user's repositories without making OpenCode run code from them.
- Acceptance: confirmed by a run first (field names, that the unfiltered list returns every project's sessions, behaviour of OpenCode versions without `api`, with a fallback to the `~`-only list); a test with a fake `opencode` proves no call runs with a space root as working directory and that sessions are filtered by directory; `docs/features/agents.md` and `docs/features/privacy.md` updated.

### DECK-38

**Daemon not dumpable on Linux.** Proposed on 24 Nov 2026 by the DECK-26 privacy review (P-6, low), accepted by the user.

- What: `prctl(PR_SET_DUMPABLE, 0)` in the daemon's Linux platform module, at start and after a live upgrade (it resets on `execve`, so shells and programs in deck keep their own cores). Not `RLIMIT_CORE`, which every program in deck would inherit.
- Why: nothing sets either today; a daemon abort (allocation failure, a libghostty-vt fault) on a distribution that collects cores with systemd-coredump keeps an image holding every session's environment and scrollback for days. It also blocks same-user debuggers on the daemon, which is the trade-off.
- Acceptance: on Linux, after start and after a live upgrade `PR_GET_DUMPABLE` is 0; `deck stats` still reports descriptors and memory; a child shell is dumpable; documented in `docs/features/privacy.md`.

### DECK-37

**Fuzz target for the emulator feed.** Proposed on 24 Nov 2026 by the DECK-26 security review (info), accepted by the user: all terminal output passes through `Emu::feed` and the young `ghostty-vt` bindings, whose Zig code is built without runtime safety checks, and nothing fuzzes them.

- What: a fuzz target that feeds arbitrary bytes, kitty graphics and OSC sequences to `Emu::feed` with the daemon's configuration, plus a `just` recipe to run it for a bounded time. Adds a fuzzing tool (for example `cargo-fuzz`), which this task approves; recorded in `docs/architecture.md#dependencies`.
- Why: the security review found the high-severity PNG allocation (B-1) by reading code; a fuzzer finds the next one.
- Acceptance: the target builds and runs for a bounded time locally; crashes it finds are fixed or filed; the recipe and tool are documented.

### DECK-36

**Setting for kitty file mediums.** Proposed on 24 Nov 2026 by the DECK-26 security review (B-6, low), accepted by the user.

- What: a config key that turns the kitty graphics file and temporary-file mediums (`t=f`, `t=t`) off, or restricts them to temporary files. Touches `deck-core` (config) and `deck-daemon` (`emu/files.rs`).
- Why: output alone, including an ssh session, can make the daemon open any regular file the user can read and learn from the reply whether it exists, its size and whether it is a PNG; `t=t` deletes matching files in temp directories. Kitty behaves the same, so the default stays compatible.
- Acceptance: with the setting off, `t=f` and `t=t` answer an error and open nothing (test); the setting is documented in `docs/features/`.

### DECK-35

**Setting for program clipboard writes.** Proposed on 24 Nov 2026 by the DECK-26 security review (B-5, low), accepted by the user.

- What: a config key to allow, deny, or confine to the focused terminal the clipboard writes programs make (OSC 52, OSC 1337 `Copy=`, OSC 5522). Touches `deck-core` (config) and `deck-daemon`.
- Why: any terminal of a session, visible or not, can set the clipboard (clipboard poisoning from `cat` or ssh), with no way to turn it off.
- Acceptance: each mode is tested end to end; the setting is documented in `docs/features/`.

### DECK-34

**Third-party licence notices.** Proposed on 24 Nov 2026 by the DECK-26 security review (C-6, low), accepted by the user.

- What: generate a notices file for the crates and the vendored libghostty-vt code linked into `deck` and ship it in the release tarballs and the Homebrew install. Adds a generator tool (for example `cargo-about`), which this task approves; recorded in `docs/architecture.md#dependencies`.
- Why: the binary statically links about 140 crates (MIT, Apache-2.0, Zlib, MPL-2.0) and Ghostty's library, and the tarballs carry none of their licence texts.
- Acceptance: every release tarball holds the notices file; CI fails when it is out of date.

### DECK-33

**Signed releases checked by `install.sh`.** Proposed on 24 Nov 2026 by the DECK-26 security review (C-3, low to medium), accepted by the user.

- What: build provenance or a signature for every release asset (for example `actions/attest-build-provenance` or minisign), verified by `install.sh` and documented.
- Why: `install.sh` checks a checksum taken from the same release as the tarball, so it catches corruption but not a replaced asset; anyone with Contents write on the repository can ship code to `curl | sh` users.
- Acceptance: a release asset that was not built by the release workflow fails `install.sh`; the verification is documented. Needs a spec (new action, permissions, key handling).

### DECK-32

**Harden release credentials.** Proposed on 24 Nov 2026 by the DECK-26 security review (C-2, medium), accepted by the user. Part of it is repository settings only the user can change.

- What: enable the "Protect main" ruleset (now disabled) and add a `v*` tag ruleset that blocks update and deletion; replace the owner's personal access token with a GitHub App or machine identity that cannot bypass them; make `release.yml` fail unless the tagged commit is on `main`; use immutable releases with a draft-then-publish flow; consider an environment restricted to `main` and `v*` for both secrets. The job split that keeps the token away from downloaded tools is done in DECK-26.
- Why: the release token can push to `main` (from which `install.sh` is served), create or move a `v*` tag that the release workflow then builds and publishes to the tap, and replace the assets of an existing release.
- Acceptance: a tag on a commit not on `main` does not publish; a published asset cannot be replaced; the settings are recorded in `docs/architecture.md`.

### DECK-31

**Install the agent skill with `deck skills`.** Asked on 24 Nov 2026: like `deck hooks`, a command that installs, removes and checks the skills deck ships (today only `skills/deck`), so a Homebrew install, which has no clone to link from, can install the skill.

- What: `deck skills install <claude|codex|opencode>... [--print]`, `deck skills uninstall <agent>...` and `deck skills status`, in `crates/deck/src/skills.rs`. `install` writes the `SKILL.md` built into the binary (the one `deck guide` uses, front matter included) to `$CLAUDE_CONFIG_DIR/skills/deck` (default `~/.claude/skills/deck`) for Claude Code, `~/.agents/skills/deck` for Codex, and `$OPENCODE_CONFIG_DIR/skills/deck` (default `$XDG_CONFIG_HOME/opencode`, then `~/.config/opencode`) for OpenCode. It replaces a symlink (the old README's `ln -s`) or a directory that holds only a `SKILL.md` whose front matter names `deck`; anything else named `deck` there is refused with an error, no `--force`. `uninstall` removes only what `install` would replace. `status` prints one line per agent: `installed`, `not installed`, `stale` (the file differs from the binary's copy; `install` refreshes it) or `linked` (a symlink); for OpenCode without its own copy it says when it reads the Claude Code or Codex one (`~/.claude/skills`, `~/.agents/skills`).
- Why: the README's `ln -s <repo>/skills/deck` needs a clone, and a copy goes stale after an upgrade without anyone noticing.
- Acceptance: tests with a fake home cover install, a repeated install, `--print`, uninstall, status in each state, replacing an old symlink and refusing a foreign directory; every `deck` command in the README and the skill still parses; the README "Agents" section, the Homebrew caveats (`packaging/homebrew/deck.rb.in`) and `docs/features/control-api.md#agent-skill` show `deck skills install` instead of `ln -s`.

### DECK-30

**Blinking cursor shapes.** Found on 24 Nov 2026 by [DECK-22](specs/2026-11-23-terminal-compat/00-overview.md)'s compat suite: a program's blinking cursor shape (`DECSCUSR` 1, 3, 5) shows steady inside deck.

- What: the daemon's emulator (`emu.rs`) already gets `blinking` from Ghostty and drops it. Carry it in a `blink` field on the protocol's `Cursor` (a protocol bump), and have `deck-tui`'s `draw.rs::cursor_style` choose the `Blinking*` variants.
- Why: editors and shells that ask for a blinking cursor get a steady one.
- Acceptance: the compat cases `cursor_style_1`, `cursor_style_3` and `cursor_style_5` pass, and their known-difference entries are removed; a unit test of the client's cursor-style mapping; `docs/features/compatibility.md` no longer lists the difference.

### DECK-29

**Recreate the Homebrew tap.** Asked on 24 Nov 2026: `marcosmoura/homebrew-tap` dates from 2022 and holds only an unused `tsv-utils` formula; recreate it and overhaul the repository. Corrected the same day: the tap is shared by all of the owner's projects, not bound to deck.

- What: in `marcosmoura/homebrew-tap`, replace `main` with a fresh history (the same repository, so its URL, settings and secrets stay; `tsv-utils` and the old history are dropped). The tree: `README.md` (a personal tap, `brew install marcosmoura/tap/<name>` and the Homebrew 7 trust note, how a project publishes), `LICENSE` (MIT), a shared composite action `.github/actions/publish` (writes a rendered `Formula/<name>.rb` or `Casks/<name>.rb` through the contents API, creating or updating it; any error but a 404 fails), `.github/workflows/tests.yml` (on push and pull request: `brew style` and `brew audit --strict` on the tap, install and test every formula on macOS and Linux, install every cask on macOS, passing when there are none), `.github/dependabot.yml` (GitHub Actions, weekly), third-party actions pinned by SHA. No branch protection. deck's `homebrew` job renders its formula and calls the action at `@main`; any other project does the same. The force-push to `main` waits for the user's go-ahead.
- Why: the tap is where every project of the owner installs from; publishing and checking live once, in the tap.
- Acceptance: the tap's `main` has the new history and nothing of the old tree; its workflow passes `actionlint` locally and is green on GitHub; nothing in the tap assumes deck; deck's release job uses the shared action; `docs/architecture.md` (Releases, Homebrew tap) describes the shared tap.

### DECK-28

**Stress suite follow-ups.** Asked on 24 Nov 2026: the after-merge steps of [DECK-23](specs/2026-11-23-daemon-stats/00-overview.md), deferred to the end of the queue.

- What: run `DECK_SOAK_SECS=86400 just stress soak` once on the user's machine, in the background, and record its summary (rss and fds slopes, idle CPU, and whether CPU under load kept climbing, as one 600 s run hinted) in `docs/features/stats.md`; read the rss slope by hand, since the 50 MiB/h bound does not tighten with length. Once the repository has a GitHub remote, dispatch `.github/workflows/stress.yml` once, adjust any bound the hosted runners exceed (the 0.1 s flood echo bound first) and record the runners' numbers next to the macOS ones. That run is also the first check of the Linux `self_stats` code, never compiled so far. Optional: make `attach_loop` record its JSON before asserting, like the other scenarios.
- Why: DECK-23's bounds come from one macOS machine and a 600 s soak; the spec asks for a 24-hour soak and runner numbers.
- Acceptance: `docs/features/stats.md` has the 24-hour soak's summary with date and machine; once a remote exists, a green nightly run on `macos-15` and `ubuntu-24.04` with its numbers in the table, or the reason it could not run.

### DECK-16

**Call projects spaces.** Asked on 23 Nov 2026: the sidebar header reads `Spaces` with a `+ New space` chip, and everything the user sees or types says space, not project.

- What: every user-facing word: sidebar header and chip, prompts (`Space name:`, `Rename space:`), confirmations, flashes, empty states, the help overlay's `Spaces` group, CLI help and messages, `deck ls` output. Hard renames, no aliases: config keys `new_space`, `rename_space`, `close_space`; `deck new-project` becomes `deck new-space`; `--project` becomes `--space`; the `projects` key of `deck ls --json` becomes `spaces`. Rust identifiers, protocol types and persisted state keep the name project.
- Why: one name for one thing; "space" is the product's word.
- Acceptance: no user-facing string, config key, CLI command, flag or JSON key says project; tests updated to the new text; `docs/features/` and `docs/architecture.md` say space wherever they describe what the user sees or types.

### DECK-15

**Mouse text selection, copy on select.** Asked on 23 Nov 2026: select text in a terminal with the mouse, and copy it when the selection is made.

- What: in `deck-tui` only, from the client's mirror of the screen (no protocol change). A left drag in the focused terminal selects from the press cell to the pointer, clamped to that terminal's screen even when the pointer leaves it; a double-click selects a word, a triple-click the line, and a drag after them extends by words or lines. Releasing copies the selected text to the outer terminal with OSC 52 (`c`), each row trimmed of trailing blanks, rows joined with newlines, a wide character once. A click without a drag selects nothing. When the program has mouse reporting on, the mouse stays the program's unless Option/Alt is held at the press; in scroll mode the press always selects. The selection is drawn in the theme's selection colours and is cleared by the next press, and by a frame of its terminal that changes a selected row, the size or the scroll offset. Only the rows on screen can be selected (no auto-scroll into the history).
- Why: the only way to copy from a terminal today is a program's own OSC 52 or the outer terminal's bypass selection, which crosses grid borders and the sidebar.
- Acceptance: unit tests for the cell-to-text extraction (wide characters, gaps between runs, trailing blanks), word and line bounds, drag clamping, the Option/Alt override against mouse reporting, double and triple click, the OSC 52 output on release and the clearing rules; `docs/features/` and `docs/architecture.md` (client section and a Decisions row replacing "No copy mode in v1") describe it.

### DECK-14

**Release workflow and local install.** Asked on 23 Nov 2026: a release workflow, in CI and locally, that installs `deck` in the user's paths.

- What: `just install` builds and installs `deck` with `cargo install --path crates/deck --locked --root "${PREFIX:-$HOME/.local}"` (so `~/.local/bin/deck` by default) and warns when that `bin` directory is not on `PATH`. GitHub Actions (repository `marcosmoura/deck`): `.github/workflows/ci.yml` runs `just check` on macOS and Linux for pushes to `main` and pull requests, with the tools from `.mise.toml`; `.github/workflows/release.yml`, on a pushed `v*` tag that matches the workspace version, builds `deck` in release mode on native runners for `aarch64-apple-darwin`, `x86_64-apple-darwin`, `x86_64-unknown-linux-gnu` and `aarch64-unknown-linux-gnu`, packs each as `deck-<version>-<target>.tar.gz` (the binary and `README.md`) with a `.sha256` file, and publishes them in a GitHub release for the tag with `gh`. `install.sh` at the root (POSIX `sh`) picks the target from `uname`, downloads the latest release (or `DECK_VERSION`), checks the SHA-256 and installs the binary into `${DECK_INSTALL_DIR:-$HOME/.local/bin}`, warning when that is not on `PATH`.
- Why: today the only install path is a manual `cargo install` into `~/.cargo/bin`, and there is no CI and no binary release.
- Acceptance: `just install` installs a working `deck` into a temp `PREFIX`; both workflows pass `actionlint` and `install.sh` passes `shellcheck` (run locally, not added to the repo); `install.sh` installs from a locally built tarball served through its download-URL override, and refuses a bad checksum; the workflows are not run, since the repository has no remote yet (said in the summary); README (install), AGENTS.md (commands), `docs/architecture.md` (tools and a Decisions row) describe it.

### DECK-13

**OpenCode v2 hooks.** Asked on 23 Nov 2026: with OpenCode v2.3.2, the plugin `deck hooks install opencode` writes fails to load ("Plugin must export a default definition with an id and an effect or setup function").

- What: `deck hooks install opencode` writes an OpenCode v2 TUI plugin, `plugins/deck/tui.js` (default export `{ id, setup }`, auto-discovered by `packages/tui/src/plugin/discovery.ts` in `anomalyco/opencode`). It runs in each terminal's own TUI process, so `DECK_TERMINAL_ID` is that terminal's even when several TUIs share one OpenCode server (v2's default; a server plugin runs in that shared server and cannot tell terminals apart). It listens with `ctx.data.listen`, keeps only its own sessions' events (the sessions it has shown, their roots and their subagents; not its tabs, which TUIs of a directory share) and runs `deck agent-event --agent opencode --event <type>` with the event as JSON on stdin, in order and without waiting. The daemon's `OpenCodeTracker` (`deck-core::agents`) reads v2 events (`data`) and still v1's (`properties`). An old deck-written `plugins/deck.js` is reported `stale`, replaced by `install` and removed by `uninstall`; files deck did not write are never touched.
- Why: OpenCode panels get no `working`/`waiting`/`idle` status and no first-prompt name under v2, and OpenCode shows a plugin error on every start.
- Acceptance: unit tests of the tracker with v2-shaped events (status, permission, first prompt, subagent sessions) next to the v1 ones; the plugin text test updated; two TUIs sharing one OpenCode v2 server each forward only their own session's events under their own `DECK_TERMINAL_ID` (checked by running OpenCode, or the reason it could not be); `docs/features/agents.md` (the OpenCode hooks paragraph) describes v2, with the date and the sources checked.

### DECK-07

**Auto-named panels.** Asked on 22 Nov 2026: when an agent takes over a terminal, the panel's name in the sidebar follows what the agent is doing.

- What: a panel whose `name_source` is not `manual` takes its name from its first terminal (in grid order) that has an agent. Source, in order: the agent's terminal title (OSC 0/2), with leading spinner or status glyphs (any non-alphanumeric prefix) stripped, once it differs (case-insensitively) from the bare program name and the product names (`claude`, `Claude Code`, `codex`, `Codex`, `opencode`, `OpenCode`); otherwise the first prompt of the agent's session from its `UserPromptSubmit` hook event (DECK-06), first line only. Names are cut to 32 display cells (by Unicode width) with `…`. The naming logic is pure and lives in `deck-core`. The `name_source` becomes `auto`. A manual rename (`prefix ,` or `deck rename-panel`) sets `manual` and is never overwritten; `deck rename-panel --auto` (a new flag this task adds to DECK-05's command) returns the panel to `auto`. When the agent exits, the auto name stays until another agent renames it.
- Why: panels full of agents all read "claude" otherwise.
- Acceptance: unit tests in `deck-core` for the title cleanup (including product-name titles), the source order, the 32-cell cut with wide characters and the manual lock; an end-to-end test where a fake agent script sets its title with OSC 2 and its panel's sidebar row shows the new name, and where a manual rename then survives another title change; `docs/features/agents.md` (created by DECK-06) describes it.

### DECK-58

**Uniform TUI in OpenCode's style**, asked by the user on 6 Dec 2026: "I'd like to redesign the TUI, to have a more uniform design. The inspiration should be OpenCode TUI."

- What: a uniform look for every surface deck draws, matching OpenCode's TUI. The first spec (6 Dec 2026) was written from summaries of OpenCode's code instead of its real screens; its branch was discarded by the user ("nothing related to the OpenCode UI… colors don't match, the highlighted button don't have correct contrast") and the spec removed at their request. The second spec (6 Dec 2026) was designed with the user screen by screen against real captures of OpenCode and yazi, which are kept in the spec.
- Why: every surface was built by a different spec and looks it.
- Acceptance: set by the spec.

### DECK-59

**Agent sidebar for every agent terminal**, asked by the user on 6 Dec 2026, right after approving DECK-58: "Currently, OpenCode implements a super nice sidebar, with loads of great information, but when I switch to any other agents (Claude, agy...), that sidebar is not there, so I don't get the same experience. I'd like to implement this baked into Deck, on a sidebar per terminal with a running agent. The sidebar should have exactly this layout" (the screenshot is [reference-opencode-sidebar.png](specs/2026-12-06-agent-sidebar/reference-opencode-sidebar.png)). "We should take advantage of the fact that Deck can render svg images and, instead of rendering the unicode icons, render an actual nice icon from hugeicons library."

- What: deck draws its own info sidebar beside each terminal that runs a coding agent (Claude Code, OpenCode, Antigravity), with the screenshot's layout, top to bottom: the session title; Context (tokens, % used); MCP (collapsible, `n active`); a second Context block (version, used % against a threshold, used / window tokens, a bar coloured by category, then Hygiene, Historian, Memories, Status: these come from OpenCode's Magic Context plugin); Profile (provider, model provider, a usage limit such as `7d 9%`, `resets in 6d 8h`); Subagents (run, done and error counts, then one entry per subagent with its time, a progress rule, and its agent, model, effort and tokens); and the directory and git branch at the bottom. Icons (the section carets, status dots, ticks and crosses) are Hugeicons images where the outer terminal shows images, glyphs elsewhere.
- Why: only OpenCode shows this; with deck the same view would exist for every agent.
- Open for the spec: where each field comes from for each agent (hooks, transcripts, status line data, OpenCode's API), which fields exist for which agent and what shows when one does not, which plugin-specific blocks are in scope, how the sidebar is placed and toggled beside a terminal (and in a grid of several), and whether it replaces OpenCode's own sidebar. Builds on DECK-58's look.
- Acceptance: set by the spec.
- Scope chosen by the user on 6 Dec 2026, while the spec was written: one Context block, read from the session as the agent reports it (no Magic Context data); rows an agent cannot supply are hidden; status lines are never touched: data comes from hooks, the agents' own usage commands (`claude -p /usage`, `agy usage --json`), Claude Code's and Antigravity's own session files and OpenCode's plugin API, with a Context section for every agent; usage commands run after every answer, in the background; nothing depends on one machine's setup (no third-party plugin's data, custom provider or profile); colours are theme roles; the column only for agents with deck's hooks; a Provider block with the usage limits, no Profile block; a column on the right of each agent terminal, hidden under 80 columns; `[agent_sidebar]` config, a key, fixed width; OpenCode's own sidebar turned off by the user.

### DECK-60

**Deck.app for macOS**, asked by the user on 7 Dec 2026: "I wanna create a Deck.app, that simply should launch the deck command underneath. It should inherit all configs from Ghostty terminal, and launch in a titlebar-less window and without any traffic light buttons." A plain `open -na Ghostty.app --args … -e deck` launcher was ruled out because it leaves a second "Ghostty" in the Dock and Cmd-Tab. The user tried a prototype of the design below on 7 Dec 2026 and it worked; the menu bar showing Ghostty's menus while deck's window is in front is accepted.

- What: a small native app (Swift, AppKit) under `packaging/macos/`, built and installed into `~/Applications` by a new `just app` recipe with `swiftc` from Xcode's command-line tools (macOS only, recorded in `docs/architecture.md#dependencies`). Deck.app stays in the Dock and Cmd-Tab as "Deck", with its own icon, and starts its own Ghostty instance (`NSWorkspace`, new instance). That instance reads the user's normal Ghostty config, with these overrides: `macos-titlebar-style=hidden`, `macos-hidden=always` (no Ghostty icon in the Dock or Cmd-Tab), `window-save-state=never`, `confirm-close-surface=false`, `window-padding-x=0`, `window-padding-y=0`, and `-e <deck>` (`deck` found in the usual install places or through the login shell). A Dock click, Cmd-Tab or opening Deck.app again brings that window forward; closing the window (or detaching deck) quits Deck.app; quitting Deck.app closes the window. Without Ghostty or `deck`, Deck.app shows an alert that says what to install and quits. A simple deck icon is drawn and shown to the user before it is committed. A deck client running inside Deck.app knows it from an environment variable that Deck.app gives its Ghostty instance, and brings Deck.app forward instead of Ghostty (the notifier's `-activate` and `ServerMsg::Raise`), so a notification click never lands in the user's other Ghostty instance.
- Why: deck as an app of its own, launched and pinned like one, looking like the user's Ghostty without Ghostty's window chrome.
- Acceptance: `just app` builds and installs Deck.app; on the user's Mac it opens deck in a window with no titlebar and no traffic lights, in their Ghostty config; the Dock and Cmd-Tab show only Deck; a Dock click, Cmd-Tab and a second launch bring it forward; closing the window quits Deck; a notification click lands in Deck's window while a normal Ghostty is also running; a missing Ghostty or `deck` shows the alert; `just check` passes; a features page and `docs/architecture.md` describe it.

### DECK-61

**The daemon survives quitting the terminal app on macOS**, asked by the user on 7 Dec 2026 after trying Deck.app (DECK-60): closing Deck's window "quits deck daemon. It shouldn't and this is a SUPER BIG flaw!!!!"

- What: on macOS the daemon is started so that it belongs to no app, through `launchd`, instead of as a `setsid` child of the client. The system log of 7 Dec 2026 shows the daemon getting `SIGTERM` in the same instant the Dock quit the app it was started from: a plain Ghostty at 18:31 (before Deck.app existed) and Deck.app at 20:01 (30 ms after the Dock's quit, before its Ghostty even quit). The Dock's quit support kills the processes macOS attributes to the quitting app (`launchservices:quitsupport killPID`), and `setsid` does not take the daemon out of that group. Deck.app always quits its Ghostty, so there the daemon always died.
- Why: deck's promise is that sessions outlive the terminal; today quitting the terminal app from the Dock ends them.
- Acceptance: set by the spec.
