---
type: shippable
status: done
---

# 05 — Third column, New menu and end-to-end proof

## Scope

What the user sees: `Antigravity` as the third restore column, `Antigravity` in the New menu, its
official mark as the agent's icon (the logo as an image where images are on, `✦` elsewhere), plus
the end-to-end scenarios that prove a fake `agy` panel behaves like the other agents. Owning crates: `deck-tui`, with the end-to-end tests in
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
2. The column heading, the New menu item and the sidebar program slot draw `IconKind::Antigravity`.
   The status slot keeps the status icon, and a grid border title reads `⠹  antigravity · <name>`
   (the status icon followed by the agent kind's name), never the agent icon in the status slot.
   Add the official mark: `crates/deck-tui/assets/icons/antigravity.svg` (the user-provided
   `https://antigravity.google/assets/image/brand/antigravity-icon__full-color.svg`, `viewBox`
   cropped to `22 28 136 125`) and its 64×64 `antigravity.mask`, generated with `rsvg-convert` and
   the README's mask script; `graphics::mask` returns it and `has_image` is true again. The icon is
   always Antigravity's brand blue `#3186ff` in every tier (`convert::antigravity_color`, used by
   `sidebar::icon_style` like Claude's orange). The assets README gains the source URL, crop,
   generation command and Google trademark note. The image tier draws the logo, not `✦`; the
   Unicode and Nerd tiers keep the glyph.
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

Under 77 columns (the same state, one column at a time):

```text
  ‹ ✦  Antigravity (1) ›
  Import antigravity
  ~/Projects/deck · 4h ago
  ⏎ resume  tab column  esc close
```

Sidebar row while the agent works (program slot, name, unseen slot, status slot); in Ghostty and
kitty the first two cells are the logo image, elsewhere the `✦` glyph:

```text
  ✦  Import antigravity     ⠹  │
```

## Acceptance criteria

- [x] The restore dialog has three columns with correct counts, selection, filter, scrolling and
      `←→`/`Tab` behaviour in wide, narrow and tiny windows, including a resize while it is open and
      a late answer after it closed.
- [x] The New menu has four items, the digit `4` and the `✦` icon; it stays inside a small window.
- [x] The image-tier test draws the two-cell Antigravity logo image (not a blank placeholder or
      `✦`), and the three tiers draw the brand blue in both the normal and reversed row.
- [x] The three end-to-end scenarios above pass and their captures are listed in the report; the
      title of a grid border with an Antigravity agent reads `⠹  antigravity · <name>`.
- [x] The real-session check of requirement 6 is recorded in the worker's report as verified or as
      not run, with the reason.
- [x] `cargo fmt -p <deck-tui|deck>`, `cargo clippy -p <deck-tui|deck> --all-targets -- -D warnings`
      and `just test-crate <deck-tui|deck>` pass.

## Tests

Unit tests in `restore_tests.rs`, `menu_tests.rs`, `agent_tests.rs` and `graphics_tests.rs`; the
end-to-end scenarios in `crates/deck/tests/agents.rs` or a new `antigravity.rs`. Fixtures are
scratch homes and a fake `agy` script; no live account or transcript of the user's is read.

## Notes

Sub-spec 01 added the compile-only arms in `restore.rs` and `graphics.rs`; this sub-spec replaces
them with the real column count, menu items and tests. The two sub-specs touch the same files but
land in order, so no worker conflict.
