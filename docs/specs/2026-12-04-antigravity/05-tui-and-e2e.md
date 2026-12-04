---
type: shippable
status: draft
---

# 05 — Third column, New menu and end-to-end proof

## Scope

What the user sees: `Antigravity` as the third restore column, `Antigravity` in the New menu, `✦` as
the agent's icon in the program slot and headings, plus the end-to-end scenarios that prove a fake
`agy` panel behaves like the other agents. Owning crates: `deck-tui`, with the end-to-end tests in
`deck`.

Files to start from: `crates/deck-tui/src/restore.rs`, `crates/deck-tui/src/menu.rs`,
`crates/deck-tui/src/graphics_tests.rs`, `crates/deck-tui/src/restore_tests.rs`,
`crates/deck-tui/src/menu_tests.rs`, `crates/deck-tui/src/agent_tests.rs`,
`crates/deck/tests/`.

## Requirements

1. `restore::COLUMNS` becomes `[AgentKind; 3]` with `N = 3` and `Antigravity` last; `label` (the arm
   added in sub-spec 01) is `"Antigravity"`. Opening sends three requests at once; answers are
   routed by kind and dropped when the dialog is closed, as today. Each column keeps its own count,
   selection and scroll offset, and the filter applies to all three. Wide layouts use `←→` to change
   column, narrow ones use `Tab`; both cycle the third column. `docs/features/agents.md` gains the
   third column in its restore-dialog section.
2. The column heading, the New menu item and the sidebar program slot draw `✦` through the existing
   `IconKind::Antigravity` path. The status slot keeps the status icon, and a grid border title reads
   `⠹  antigravity · <name>` (the status icon followed by the agent kind's name), never `✦` in the
   status slot. The image tier draws `✦` as text; `graphics_tests` is updated so only the drop
   caret and the Antigravity icon have no mask, with a test that the image tier still draws a
   one-cell glyph for it.
3. `menu::ITEMS` and `menu::ICONS` grow to four entries, with `Antigravity` / `IconKind::Antigravity`
   last; `HEIGHT` grows by one row; the digit shortcut is `4`; `item_action(3)` sends
   `PanelLaunch::Agent(AgentKind::Antigravity)`. The menu keeps its bounds in a tiny window.
4. `docs/features/sidebar.md` shows the icon and the third column; `docs/features/config.md` lists
   the new icon; `docs/features/compatibility.md` adds `agy` to the manual checklist (start, a
   multi-line prompt with Shift+Enter, scroll, a permission dialog). No CLI or config behaviour
   changes here.
5. End-to-end scenarios in `crates/deck/tests/` use a fake `agy` on `PATH` and a scratch `HOME`:
   - a panel running the fake agent is detected, a hook payload moves it from `working` to
     `waiting` (an `ask_question` tool) to `idle` (`Stop` with `fullyIdle: true`), and the activity
     line changes with the events;
   - the New menu starts the fake agent, its sidebar row shows `✦`, and a missing `agy` flashes the
     exact text from sub-spec 04;
   - with a scratch cache and transcripts, the restore dialog shows the `Antigravity` column and a
     two-line row, `Tab` cycles to it in a narrow window, and resuming runs the configured command
     with the conversation id (the fake agent records its argv).
     Screenshots or captures from the harness go into the worker's report, as in earlier specs.
6. One check is by hand, with a real `agy` session the user starts after `deck hooks install
   antigravity` in `just run`: working while it edits, `!` when it asks a question, `●` when it
   finishes, and the one-line activity under the sidebar row. The worker reports what was verified,
   or why it could not be (no account, no time window), as DECK-06's hooks spec did. This matters
   because the hook payload and schema are not published and every fixture above is shaped from
   reading; a wrong field name would pass every test and still do nothing in a real session.

## Screen

New menu, above the bottom bar, four items and a hint row (20 columns inside the borders):

```text
  ╭─ New in deck ──────╮
  │ ❯  Terminal      1 │
  │ ✻  Claude        2 │
  │ ◇  OpenCode      3 │
  │ ✦  Antigravity   4 │
  │ ⏎ choose  esc close│
  ╰────────────────────╯
```

The icon is a two-cell slot, the label follows it and the digit sits at the right edge, as in
`menu::draw` today.

Restore dialog, 100 columns, three columns of two-line rows:

```text
  ✻  Claude Code (12)      ◇  OpenCode (3)          ✦  Antigravity (1)
  Fix login bug             Update the docs         Import antigravity
  ~/Projects/deck · 2h ago  ~/Projects/deck · 1d ago  ~/Projects/deck · 4h ago
  ...                       ...
  ⏎ resume  ←→ column  ↑↓ row  type to filter  esc close
```

Under 60 columns (the same state, one column at a time):

```text
  ‹ ✦  Antigravity (1) ›
  Import antigravity
  ~/Projects/deck · 4h ago
  ⏎ resume  tab column  esc close
```

Sidebar row while the agent works (program slot, name, unseen slot, status slot):

```text
  ✦  Import antigravity     ⠹  │
```

## Acceptance criteria

- [ ] The restore dialog has three columns with correct counts, selection, filter, scrolling and
      `←→`/`Tab` behaviour in wide, narrow and tiny windows, including a resize while it is open and
      a late answer after it closed.
- [ ] The New menu has four items, the digit `4` and the `✦` icon; it stays inside a small window.
- [ ] The image-tier test draws a one-cell `✦` for Antigravity; no blank image placeholder appears.
- [ ] The three end-to-end scenarios above pass and their captures are listed in the report; the
      title of a grid border with an Antigravity agent reads `⠹  antigravity · <name>`.
- [ ] The real-session check of requirement 6 is recorded in the worker's report as verified or as
      not run, with the reason.
- [ ] `cargo fmt -p <deck-tui|deck>`, `cargo clippy -p <deck-tui|deck> --all-targets -- -D warnings`
      and `just test-crate <deck-tui|deck>` pass.

## Tests

Unit tests in `restore_tests.rs`, `menu_tests.rs`, `agent_tests.rs` and `graphics_tests.rs`; the
end-to-end scenarios in `crates/deck/tests/agents.rs` or a new `antigravity.rs`. Fixtures are
scratch homes and a fake `agy` script; no live account or transcript of the user's is read.

## Notes

Sub-spec 01 added the compile-only arms in `restore.rs` and `graphics.rs`; this sub-spec replaces
them with the real column count, menu items and tests. The two sub-specs touch the same files but
land in order, so no worker conflict.
