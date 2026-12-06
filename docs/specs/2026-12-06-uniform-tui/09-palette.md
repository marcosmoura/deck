---
type: shippable
status: draft
---

# 09 — The command palette in place of help

## Scope

After this part, `prefix ?` opens a command palette in place of the static help: a search field,
every action in its group with its key at the right, and Enter runs the highlighted action. An
action with no key can be run from it.

Owning crates: `deck-core` (the actions' table), `deck-tui`, `deck` (end-to-end tests).

Start from `deck-core/src/config.rs` (`DEFAULT_BINDINGS`, `ActionDef { name, keys, group,
help }`), `deck-tui/src/input.rs` (`Action`, `Bindings`, `help_rows`), `App::run_action`
(`app.rs`), `Modal::Help` and `help_scroll` (`modal.rs`), `draw::draw_help` and `help_lines`,
`bar.rs` (the `? help` hint), part 07's `list.rs`, and [reference/mock.py](reference/mock.py)
(`scr_palette`).

## Requirements

1. The `help` action (default `?`, its config name unchanged) opens the palette. `Modal::Help`,
   `help_scroll`, `draw_help` and `help_lines` are removed. The floating bar's prefix hint reads
   `? commands`.
2. A `medium` dialog on the list kit. The header is the search field `Search commands`.
3. **Rows.** One per bindable action, from `DEFAULT_BINDINGS` in its order: the action's `help`
   text at the left; at the right, in `muted`, its keys as the help shows them today (the prefix
   as `⌥Space` on macOS and `M-Space` elsewhere, then the key; an action's several keys joined
   with `/`; `panel_1` to `panel_9` are one row, `Focus panel N`, with `1-9`). An unbound
   action has no key text. A row runs one action, so the rows the help merges today (the four
   focus actions, the four resize actions) are one row per action.
4. **Groups**, in order: `Suggested` (`new_menu`, `sessions`, `restore`), then today's help
   groups (`Session`, `Panels`, `Spaces`, `Terminal`, `Sidebar`). An action in `Suggested` is
   also in its own group.
5. **Fixed keys.** After the action groups, a group `Scroll mode` lists scroll mode's fixed keys
   as today's help does, as rows in `muted` that the selection skips and Enter does not run.
6. **Filter.** Typing filters: every word of the query must be in the row's text or its key
   text, ignoring case. While a filter is set, `Suggested` is hidden and groups with no row are
   left out; with no row at all the list shows `No commands`.
7. **Running.** `Enter` or a click on a row closes the palette, then runs the action through
   `App::run_action`, exactly as its key after the prefix would. `Focus panel N` is not
   runnable from the palette and is drawn like a fixed key.
8. `Esc` clears a filter, then closes; `?` types into the filter. The prefix key is ordinary
   while the palette is open.
9. `deck-core` gains nothing new on the wire: the palette reads the same table as the help. If
   an action's `help` text does not read as a command name (it starts with `This` or names a
   key), reword it in `DEFAULT_BINDINGS`; `This help` becomes `Show the commands`, and `new_menu`'s becomes
   `New panel: terminal or agent`.

## Screen

```text

      Search commands                                      esc

      Suggested
      New panel: terminal or agent                    ⌥Space N
  ┃   Switch, create or kill sessions                 ⌥Space s
      Restore an agent session                        ⌥Space R

      Session
      Detach from the session                         ⌥Space d
      Switch, create or kill sessions                 ⌥Space s
      Rename the session                              ⌥Space $
      Restore an agent session                        ⌥Space R

      Panels
      New panel                                       ⌥Space c
      …

```

With the filter `ren`:

```text

      ren▏                                                 esc

      Session
  ┃   Rename the session                              ⌥Space $

      Panels
      Rename the panel                                ⌥Space ,

      Spaces
      Rename the space                                ⌥Space .

```

The exact cells: `scr_palette` in [reference/mock.py](reference/mock.py); the palette screen of
`reference/compare.html`, beside OpenCode's command list and deck's help today.

## Acceptance criteria

- [ ] `prefix ?` opens the palette: a search field, `Suggested` first, then every action in its
      group with its key right-aligned in `muted`, then scroll mode's keys in `muted`.
- [ ] `[keys]` overrides show; an unbound action is listed with no key and still runs.
- [ ] Typing filters by words over the text and the key; `Suggested` hides while filtering.
- [ ] `Enter` and a click run the selected action as its key would (`prefix ?`, `ren`, `Enter`
      opens the rename dialog of the first match); the selection skips the fixed-key rows.
- [ ] No help overlay remains; the prefix hint reads `? commands`.
- [ ] `docs/features/sidebar.md` (Help) and `docs/features/keys.md` describe the palette.
- [ ] `just check` passes.

## Tests

- `deck-core`: every action of `DEFAULT_BINDINGS` has a group and a non-empty `help`.
- `deck-tui`: the rows and groups with the default keys, with an override, with an unbound
  action; the `Suggested` group; the fixed-key rows and the selection skipping them; the filter
  (one word, two words, a key, no match); running each kind of action (one that opens a dialog,
  one that acts at once, one that needs a space when there is none); a window shorter than the
  list.
- End-to-end: `prefix ?`, a filter and `Enter` open the rename dialog; an action unbound in the
  config runs from the palette.

## Notes

- Part 12 changes several default keys and help texts; the palette shows whatever the table
  holds.
- `App::run_action` is private today; the palette calls it from inside `deck-tui`, so it only
  needs to be reachable from the palette's module.
