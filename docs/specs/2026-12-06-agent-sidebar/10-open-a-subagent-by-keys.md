---
type: shippable
status: done
---

# 10 — A click on a subagent opens it (Claude Code and Antigravity)

## Scope

The same ask as sub-spec 09, for the two agents that have no plugin inside their TUI. The user
on 7 Dec 2026, about "neither lets another program move its screen to a subagent": "Is that
really true? Do a more thorough research!!!" Both agents have their own subagent list that a
user opens by typing, and deck owns their terminal: it can type into it and read its screen.

- Claude Code: `/tasks` lists the session's background work, subagents included (running first,
  done ones for 30 s, older ones under an **Earlier in this session** row from v2.1.319);
  `↑`/`↓` move, `Enter` opens a subagent's transcript
  (<https://code.claude.com/docs/en/sub-agents.md>, "Finished subagents in the panel and task
  list"; <https://code.claude.com/docs/en/commands.md>, `/tasks`).
- Antigravity: `/agents` opens the Agent Manager; subagents are grouped under headers such as
  `▸ Subagents (1 running, 2 done)`; `Enter` on a header expands it, `Enter` on a row opens the
  Subagent Detail View (<https://antigravity.google/docs/cli/commands/agents>).

So a click makes deck type the command, find the subagent's row on screen by its title, move to
it and press `Enter`. It depends on how each agent draws its list; the drivers below check every
step and stop with a toast at the first surprise.

The user can try: in Claude Code or Antigravity inside deck, with an empty prompt, a click on a
subagent's rows opens that subagent's transcript or detail view in the agent.

Crates: `deck-core` (a pure reader of an SGR screen capture into cells, the pure drivers: cells
in, next keys or verdict out; the fixtures under `crates/deck-core/tests/fixtures/`),
`deck-daemon` (running a driver against the terminal, the notice, the activity filter),
`deck-tui` (`agent_column::opens_subagents` extended to Claude Code and Antigravity, so their
rows light up and send the click; the notice is the existing `ServerMsg::Notice`).

## Requirements

1. **The driver.** `Action::OpenSubagent` (09) for a hooked Claude Code or Antigravity terminal
   whose info lists `id` starts a driver as a spawned task; the action answers at once, so the
   client's later actions never wait for it. At most one driver runs per terminal: a click while
   one runs is ignored. A subagent with no title in deck's info yet stops at once with the notice
   `couldn't open the subagent in <agent>`, and no key is sent.
2. **The screen.** The driver reads the terminal's screen with `Emu::capture(…, ansi = true)`
   (`deck-daemon/src/emu/capture.rs`), the same form as `deck capture --ansi`, and a new pure
   reader in `deck-core` turns it into rows of cells (text, dim, inverse, palette foreground). It
   parses every SGR form the recordings hold, truecolor (`38;2;r;g;b`, `48;2;…`) and 256-colour
   (`38;5;n`) included, so their numbers are never read as other attributes.
   Live screens and fixtures go through the same reader.
3. **The empty-prompt guard.** The driver first looks at what the agent shows.
   - **Already shown:** when the subagent's own view is on screen (Claude Code's transcript view
     whose rule ends with its description; Antigravity's detail view whose `ID:` is its bound
     conversation), the driver is done at once and sends no key.
   - **Another view open:** Claude Code's `/tasks` list (its footer row ends `Esc to close`),
     Antigravity's Agent Manager (its `Keyboard: ↑/↓ Navigate … esc Go Back` row) or another
     subagent's detail view (its `esc back` row): the driver stops with the notice `close the
     list in <agent>, then click again` and sends no key.

   Otherwise it finds the agent's input line. Claude Code: the
   row starting `❯` and a blank between the prompt's two rules is empty when what follows is only
   the inverse cursor cell or dim text (the `Message @<agent>…` placeholder of a subagent's
   transcript view). Antigravity: the row starting `>` in palette colour 94 between the prompt's two rules (the
   `─` rows above its status bar) is empty when only
   text in colour 90 (its placeholder) follows. Anything else after the mark is a draft. When
   there is a draft, or the line is not found, the driver stops and the session's clients get the
   notice (`ServerMsg::Notice`, `Warning`) `type nothing in <agent>'s prompt, then click again`.
   (Antigravity's Agent Manager also marks its selected row with `>` in colour 94, which is why
   the prompt is found between the rules and an open manager is checked first.)
   deck never clears, sends `Esc` or `Ctrl+C` to, or otherwise edits what the user typed. When
   Claude Code's panel already holds the selection (the prompt row is a bare `❯ ` and a panel row
   starts `❯ `), the driver starts from the panel.

4. **The steps.** Each step is a pure function in `deck-core` of the screen's cells, returning the
   keys to send next or a verdict. A step reads the screen again after each key it sends. After
   typing a command, the completion menu's first row must be that command (`❯ /tasks`,
   `> /agents`) before `Enter` is sent.
   - **Claude Code, a running subagent** (running in deck's info): no command. The driver first
     finds, without sending a key, the panel under the prompt: a `⏺ main` or `◯ main` row, then
     one row per running subagent starting `◯ ` or `⏺ ` that holds the subagent's description
     (for example `◯ general-purpose  waiting on 1 shell · Probe gamma task · since 15:29`).
     Only then `↓` focuses the panel (the selected row starts with `❯ `, first `main`; `↓` at a
     prompt with no panel would recall history, so it is never sent without one). In a
     subagent's transcript view the first `↓` focuses a footer item instead (the footer reads
     `enter to view tasks`, no panel row selected) and the next reaches `main`; `↓` until the
     selected row holds the description; `Enter`. Done when the transcript view's rule ends with
     the description. No panel row with the description: as a finished one.
   - **Claude Code, a finished subagent:** in the main view only (a transcript view's rule ends
     with a description; there the driver stops with the notice `go back to the main conversation
     in Claude Code, then click again`, since `/tasks` was not recorded from that view). It types
     `/tasks`, `Enter`. The list's `Completed` group has rows `✔ <description>   done · <model>`,
     the selected one starting `❯ `; `↓`/`↑` to the row with the description; `Enter`; done as
     above. Claude Code lists a finished subagent only 30 s; when the row is not there the driver
     stops with the notice `Claude Code no longer lists this subagent` and closes the list
     (requirement 5). The **Earlier in this session** row is never opened.
   - **Antigravity:** types `/agents`, `Enter`. Groups are `▾ <prompt> …  (<n> running, <m> done)`
     headers with rows `|_ * Agent(<agent>: <Role>) · <model>  <status>`, running and done
     alike. The selection starts on `> ● default` under `Available Agents`, and the selected row
     starts with `>`; `↑`/`↓` to the subagent's row; `Enter`. Done when the detail view's `ID:` row
     is the subagent's conversation (bound in sub-spec 05); another id, or no bound conversation
     yet, is a stop with the notice `couldn't open the subagent in Antigravity`. A group header
     drawn collapsed (`▸`, not recorded) is a screen the steps do not recognise.
   - **Matching.** The subagent is found by the text the agent shows for it (Claude Code: its
     description, deck's title; Antigravity: its `Role`, deck's title), compared after the agent's
     own cut (a trailing `…`). When more than one row matches, the rows are told apart by their
     order against deck's own order of those subagents; when that still cannot decide, the driver
     stops with the notice `couldn't tell which subagent to open in <agent>`.
5. **Bounds.** A step is woken by the terminal's output; the daemon's injectable clock bounds a
   step to 2 s and the driver to 10 s, and the driver sends at most 40 keys. On a timeout, a row
   not found, or anything the step functions do not recognise, the driver stops and the
   session's clients get the notice `couldn't open the subagent in <agent>`. It then closes only
   what it opened, and only after reading the screen again and recognising it: Claude Code's
   `/tasks` list (`Esc`; its footer says `Esc to close`), Claude Code's focused panel (`↑` past `main` and any focused
   footer item until the footer shows `↓ to manage` again; never `Esc`: in a subagent's
   transcript view the footer says `esc to stop`), Antigravity's `/agents` or
   detail view (`Esc` per level). A screen it does not recognise gets no key. A list or panel can
   still vanish between the read and the key (the last running subagent ending); an `Esc` then
   reaches the prompt and can interrupt the turn. The feature doc says so. The keys are encoded by
   `deck_core::keys` with the terminal's current modes, as the user's are. Any key, paste, mouse
   press, release or wheel from any client for that terminal, and the control path's `send` and
   `send_keys` (`server/terminal_io.rs`, used by `deck send` and other programs), stops the driver
   at once, with no key; a mouse motion report does not.
6. **While the agent works.** The recordings show both lists and Claude Code's panel opening while
   the agent works, so the driver runs in any status. A typed `/tasks` is a local command in
   Claude Code (echoed as `❯ /tasks ⎿ Viewing agent`, not sent to the model). In case an agent
   reports the typed command as a prompt, the daemon ignores an activity line (03, 05) that is
   exactly the command the driver typed in that terminal while it runs and for 5 s after it
   ends (the injectable clock; a hook's report can land late), so the terminal's activity
   and title never become `/tasks` or `/agents`.
7. **Recorded screens.** The step functions are written and tested against the screens
   recorded on 7 Dec 2026 (Notes), kept as fixtures under `crates/deck-core/tests/fixtures/` with
   their SGR attributes, after replacing the account e-mail, its name in Antigravity's greeting,
   and every path with made-up ones. Screens the recordings lack (a collapsed group, several rows
   with one description) are hand-made from recorded ones and named as such. The versions
   recorded (Claude Code 2.1.335, Antigravity 1.5.23) are named in the feature doc.
8. **Privacy.** The driver reads only the rows of the screen it needs and keeps nothing; no
   screen text is logged, saved or sent anywhere but the notice.

## Acceptance criteria

- [x] Reader tests: the fixtures' SGR (dim, inverse, palette colours) into cells; a row with
      Claude Code's truecolor codes (cc-13).
- [x] Pure step tests over the fixtures: the guard (empty, the dim transcript-view placeholder,
      draft, not found, panel already focused; an open `/tasks` list (cc-05), Agent Manager
      (ag-06, ag-07) and detail view (ag-08) stopping with no key; the subagent's own view
      already shown done with no key); the completion-menu check; a running Claude Code
      subagent opened through the panel and its close (`↑` to `main`, `Esc`); no `↓` without a
      panel; a finished one through `/tasks`; the "no longer lists" stop and the list's close; the
      transcript-view stop for a finished one; Antigravity's `/agents`, the `ID:` match, an `ID:`
      mismatch and an unbound conversation; a title cut by the agent; two rows with one
      description told apart by order, and the "couldn't tell" stop; a collapsed group and any
      unknown screen stopping with no key; no title in deck's info.
- [x] Daemon tests with a fake agent that replays the fixture screens and logs the keys it gets:
      the keys for a click; the action answering before the driver ends; nothing sent with a
      draft; the stop and the close on a timeout; a client key and a `send-keys` stopping the
      driver; a second click while one runs ignored; a mouse motion report not stopping it; the
      activity line equal to the typed command ignored during the driver and for 5 s after.
- [x] Client test: Claude Code and Antigravity subagent rows light up and send the action without
      focusing the terminal.
- [x] End-to-end: the fake agent shows its transcript screen after a click on the row; with a
      draft, the notice and no key sent.
- [x] `docs/features/agent-sidebar.md` (the click per agent, that deck types visibly into the
      agent, the guard, the residual `Esc` risk, the versions recorded, that only background
      subagents were recorded, that a new agent version can break it), `docs/features/privacy.md`
      (the screen reads), `docs/architecture.md` (the drivers, the reader) updated.
- [x] `cargo clippy` with warnings denied and `just test-crate` for each crate touched pass;
      `just check` passes before the commit (lead).

## Notes

- Recorded on 7 Dec 2026 with the user's go-ahead: Claude Code 2.1.335 on Haiku and Antigravity
  1.5.23 on Gemini 4 Carbon Low, in a scratch folder, through a throwaway deck daemon and
  `deck capture --ansi`, with no hooks. The raw screens stay outside the repository until a worker
  scrubs them into fixtures. Not recorded: whether the agents' hooks report a typed `/tasks` or
  `/agents` as a prompt (requirement 6 guards against it), and the **Earlier in this session** row
  with entries in it (it held none).
- `Esc` in Claude Code's prompt interrupts a running turn, which is why requirement 5 sends it
  only to close a list or panel it recognises.
- The set was recorded again on 7 Dec 2026 after a reboot wiped the first, kept outside the
  repository and scrubbed by the lead (same widths, SGR unchanged) before a worker sees it. It
  adds the transcript view's footer focus and its `esc to stop` footer.
- Only background subagents were recorded; a foreground Claude Code subagent may not appear in
  the panel or in `/tasks`, which ends in the "couldn't open" or "no longer lists" notice.
- Docs: <https://code.claude.com/docs/en/sub-agents.md> ("Observe and steer running forks", the
  panel keys `↑`/`↓`, `Enter`, `Esc`; "Finished subagents in the panel and task list") and
  <https://antigravity.google/docs/cli/commands/agents>.
