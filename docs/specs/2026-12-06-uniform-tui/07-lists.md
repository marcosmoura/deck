---
type: shippable
status: done
---

# 07 — The list kit; the session picker and the restore dialog

## Scope

After this part, the session picker (`prefix s`) and the restore dialog (`prefix R`, the
`Resume` chip) are OpenCode's search lists: a search field in the header, rows with the selected
one marked by the lighter row and the accent bar, muted group headings, and an action band. The
restore dialog is one list grouped by agent in place of three columns.

It lays down the list kit that parts 08 to 11 use.

Owning crates: `deck-tui`, `deck` (end-to-end tests).

Start from `deck-tui/src/picker.rs` (`Picker`, `picker_key`, `draw`), `deck-tui/src/restore.rs`
(`Restore`, `Geometry`, `restore_key`, `restore_mouse`, `restore_hit`, `draw`, `heading_style`),
`docs/features/sessions.md` and `docs/features/agents.md` (the restore dialog), part 04's
`dialog.rs`, and [reference/mock.py](reference/mock.py) (`scr_sessions`, `scr_restore`).

## Requirements

### The list kit (new `deck-tui/src/list.rs`, on `dialog.rs`)

1. **Search field.** The header's left side: a placeholder in `muted` (`Search sessions`) while
   the query is empty, else the query in the text colour; the cursor is a reversed cell. It uses
   the line `Editor` of `modal.rs`.
2. **Rows.** One row each: the label at the left from the dialog's text column, an optional
   detail right-aligned in `muted`, the label cut with `…` two columns before the detail. An
   optional icon (two cells and a space) or mark comes before the label.
3. **Groups.** A heading row in `muted`, bold, with one blank row before every heading but the
   first. A heading is never selected.
4. **Selection.** The selected row is `surface::selected_row` across the dialog's width (inside
   the side borders in the bordered look).
   `Up`/`Down` and `Ctrl+p`/`Ctrl+n` move it over rows only, wrapping at the ends; `PageUp`,
   `PageDown`, `Home` and `End` move by a page and to the ends. Hovering a row selects it; the
   wheel scrolls three rows a notch.
5. **Height.** The list takes the rows it has, up to the window's height minus the dialog's top
   and 2; beyond that it scrolls, keeping the selected row in view and a group's heading with
   its first row.
6. **Empty.** A list with no row shows one `muted` line (`No sessions`).
7. The bordered look follows `dialog.rs`: the selected row is the reversed band.

### The session picker

8. A `large` dialog. The header is the search field `Search sessions`. One row per session: its
   name, and at the right `<n> spaces · <m> terminals` (singular for 1). The session the client
   is attached to has `●` in `accent` two columns before its name.
9. The band: `switch enter` at the left; `new ctrl+o`, `rename ctrl+r`, `kill ctrl+x` at the
   right. The keys and what they do are unchanged (`docs/features/sessions.md`): typing filters,
   `Ctrl+o` creates, `Ctrl+r` renames and `Ctrl+x` kills through part 04's dialogs, which open
   over the picker.
10. A click on a row switches to it. The picker had no mouse before.

### The restore dialog

11. A `large` dialog. The header is the search field `Search agent sessions`. The three
    `ListAgentSessions` requests, the 50-session limit, late answers, the filter rule (every
    word in the title or the directory) and what resuming does are unchanged.
12. One list with three groups in the order `Claude Code`, `OpenCode`, `Antigravity`. A heading
    is the agent's icon (in its brand colour; `muted` for OpenCode), its name and the number of
    its rows after the filter. Under it: its sessions; or `loading…` in `muted` until its answer
    comes; or its error in `warning`; or `no sessions` in `muted`.
13. A session is one row: the title, indented under the heading's name, and at the right
    `<directory> · <age>` in `muted` (the directory cut from the left, `~` for the home
    directory; the age as today without `ago`: `now`, `2m`, `7h`, `1d`).
14. The selection starts on the first session of the first group that has one. `Tab` and
    `Shift+Tab` move it to the first session of the next and the previous group that has one.
    `Left` and `Right` no longer move between agents. `Esc` clears a filter, then closes.
15. The band: `resume enter` at the left; `next agent tab` at the right.
16. Mouse: hover selects a row, a click on a row resumes it, a click on a heading selects that
    group's first session, the wheel scrolls the list, a click outside closes.

## Screen

The session picker:

```text

      Search sessions                                                              esc

  ┃ ● main                                                      3 spaces · 8 terminals
      work                                                       1 space · 2 terminals
      scratch                                                     1 space · 1 terminal


      switch enter                            new ctrl+o   rename ctrl+r   kill ctrl+x

```

The restore dialog:

```text

      Search agent sessions                                                        esc

      ✻  Claude Code 2
         Fix login bug                                          ~/Projects/client · 2h
         Write release notes                                      ~/Projects/deck · 1d

      ◇  OpenCode 3
  ┃      Redesign the settings page layout                       ~/Projects/deck · now
         Add retries to the uploads importer                      ~/Projects/deck · 2m
         Fix the flaky socket reconnects                          ~/Projects/deck · 7h

      ✦  Antigravity 0
         no sessions


      resume enter                                                      next agent tab

```

The row with `┃` has the `selected` background across the dialog; the last three rows are the
band, on `element`. The exact cells: `scr_sessions` and `scr_restore` in
[reference/mock.py](reference/mock.py); the sessions and restore screens of
`reference/compare.html`, beside OpenCode's sessions list.

## Acceptance criteria

- [x] The session picker and the restore dialog are filled dialogs with a search field, `esc`,
      the selected row with the bar, and their action band; the screen behind is darkened.
- [x] The session picker's keys do what they did; a click on a session switches to it.
- [x] The restore dialog is one list in three groups with icons and counts; a filter narrows all
      groups; `Tab` moves between groups; each group shows `loading…`, its error or
      `no sessions` on its own.
- [x] A list longer than the window scrolls with the selection and never leaves a heading
      without a row under it at the top.
- [x] The bordered look draws both with a border and the reversed band.
- [x] `docs/features/sessions.md`, `docs/features/agents.md` (the restore dialog),
      `docs/features/keys.md` (the restore dialog's keys) and `docs/architecture.md` (Client:
      the list kit) describe the above.
- [x] `just check` passes.

## Tests

- `deck-tui`, `list`: rows, details and cuts (wide characters included); groups and their blank
  rows; movement, wrapping, pages and ends over headings; scrolling with a heading at the top;
  the empty line; hover and the wheel.
- `deck-tui`, the picker's tests: rows, the current session's mark, singular and plural, the
  filter, each key, a click.
- `deck-tui` (`restore_tests`): the groups in each state (loading, error, none, some), the
  counts under a filter, the first selection, `Tab` and `Shift+Tab` over an empty group, a late
  answer, the mouse, a window 60 columns wide and one 10 rows tall.
- End-to-end: switch session from the picker by key and by click; rename and kill from it;
  resume a fake agent session from the restore dialog after a filter.

## Notes

- The restore dialog's one-column mode for narrow windows (`‹ … ›`) goes away with the columns.
- `restore.rs`'s `Geometry` and column hit test are replaced by the list kit's.
- Both dialogs are `large` (88 columns), as OpenCode's sessions list; mock.py's 72 and
  `min(100, w − 8)` were wrong.
