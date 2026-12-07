---
type: shippable
status: done
---

# 12 — Default keys that say what they do

## Scope

After this part, the default key of an action is the letter of what it does, as far as the
letters allow: `prefix s` a new session (the new-panel dialog), `prefix t` a new terminal,
`prefix r` rename. The keys inside the sidebar use the same letters. A user's `[keys]` still
override every one, and every action stays in the command palette.

Owning crates: `deck-core` (`DEFAULT_BINDINGS`), `deck-tui` (the sidebar's fixed keys, hints),
`deck` (end-to-end tests).

Start from `deck-core/src/config.rs` (`DEFAULT_BINDINGS`), `deck-tui/src/input.rs` (`Bindings`),
the sidebar-focus keys in `deck-tui/src/sidebar.rs`, `bar.rs` (the sidebar hints),
`docs/features/keys.md`, and the end-to-end tests' key helpers (`crates/deck/tests/support/`).

## Requirements

1. New defaults in `DEFAULT_BINDINGS`. Every action not listed keeps its key.

   | Action             | What it does                                    | Was     | Is      |
   | ------------------ | ----------------------------------------------- | ------- | ------- |
   | `new_menu`         | New session: the new-panel dialog (part 08)     | `N`     | `s`     |
   | `sessions`         | The session picker                              | `s`     | `S`     |
   | `rename_panel`     | Rename the panel                                | `,`     | `r`     |
   | `rename_space`     | Rename the space                                | `.`     | `R`     |
   | `restore`          | Resume an agent session (the restore dialog)    | `R`     | `u`     |
   | `new_space`        | Open a folder as a new space (part 10's picker) | `P`     | `o`     |
   | `scroll`           | View the history: scroll mode                   | `[`     | `v`     |
   | `collapse_sidebar` | Collapse or expand the sidebar                  | unbound | `B`     |
   | `rename_session`   | Rename the session                              | `$`     | unbound |
   | `close_space`      | Close the space                                 | `Q`     | unbound |

2. The keys that stay, for the record: `t` new terminal, `c` create a panel with a shell, `x`
   and `X` close the terminal and the panel, `n` and `p` next and previous panel, `1` to `9`,
   `h` `j` `k` `l` and the arrows, `H` `J` `K` `L`, `=`, `d` detach, `a` attention, `b` the
   sidebar (bar), `Tab` into the sidebar, `?` the commands.
3. The sidebar's fixed keys (sidebar focus, expanded and collapsed) follow the same letters:
   `s` the new-panel dialog for the selected space (was `n`), `o` a new space (was `P`), `u` the
   restore dialog (was `R`); `c`, `r`, `x`, `Enter`, the arrows, `h` `j` `k` `l`, `Esc` and
   `Tab` stay. `n`, `P` and `R` do nothing there. The floating bar's sidebar hints show the new
   letters.
4. The action's `help` text matches its key's word where it helps the palette's reader:
   `new_menu` is `New session: terminal or agent` (the user's word for it; deck's own sessions
   stay `Switch, create or kill sessions`), `restore` is `Resume an agent session`,
   `new_space` is `Open a folder as a new space`, `scroll` is `View the history`.
5. A user's config is read as before: a key set for an action replaces the same key on another
   action's default, with the existing warning; `rename_session = "$"` and `close_space = "Q"`
   bring the old keys back.
6. Every text that names a changed key follows: the docs, the README, the `skills/` texts, the
   empty panel area's hints (`<key> to create one`, which read the binding and need no change),
   and the tests.

## Screen

The palette's first group after this part:

```text
      Suggested
      New session: terminal or agent                  ⌥Space s
      Switch, create or kill sessions                 ⌥Space S
      Resume an agent session                         ⌥Space u
```

The floating bar in sidebar focus:

```text
  SIDEBAR  ↑↓ move  ⏎ open  ←→ fold  s session  c panel  o space  r rename  x close  esc back
```

## Acceptance criteria

- [x] With no `[keys]` in the config, each key of requirement 1's last column runs its action,
      and `N`, `,`, `.`, `P`, `[`, `$` and `Q` after the prefix show the `no binding for <key>`
      toast.
- [x] In sidebar focus `s`, `o` and `u` open the new-panel dialog, the directory picker and the
      restore dialog.
- [x] The command palette, the floating bar's hints and the empty panel area show the new keys.
- [x] A config that sets an old key for its action still works, with the usual warning when it
      takes another action's default.
- [x] `docs/features/keys.md` (with a short list of the keys that changed),
      `docs/features/sidebar.md`, `docs/features/sessions.md`, `docs/features/agents.md`,
      `docs/features/layout.md`, the README and the `skills/` texts name the new keys.
- [x] `just check` passes.

## Tests

- `deck-core`: the default table (each changed action's key, the two unbound ones, no key bound
  twice); an override that brings an old key back, and its warning.
- `deck-tui`: the sidebar's fixed keys, expanded and collapsed; the bar's sidebar hints; the
  palette's key column.
- End-to-end: the scenarios that press a changed key use the new one; one scenario presses
  `prefix s`, `prefix r`, `prefix v` and `prefix u` and checks what opens; one sets
  `scroll = "["` in a config and enters scroll mode with it.

## Notes

- This part changes muscle memory for `s`, `R`, `[`, `,`, `.`, `P` and `N`. `keys.md` lists the
  changes, and `[keys]` restores any of them.
- The session picker's own keys (`ctrl+o`, `ctrl+r`, `ctrl+x`) are unchanged, as agreed for
  part 07.
- Inside scroll mode `v` starts a selection, so `prefix v` `v` selects.

## Decisions taken while building

- The floating bar's sidebar hints are `s session  c panel  o space` in place of `c new  n menu`,
  as in the Screen section; collapsed, `←→ fold` stays left out.
- `keys.md` has a `Keys that changed` section under the bindings table: each changed action, its
  old and new key and the `[keys]` line that brings the old one back, and the sidebar-focus
  letters.
- `collapse_sidebar`'s `B` does not clash with `toggle_sidebar`'s `b`: a character binding matches
  its own case, as `x` and `X` already do.
- `docs/features/layout.md` names none of the changed keys and is unchanged; `README.md`,
  `docs/architecture.md` and the doc comments of `menu.rs` and `restore.rs` follow. `skills/`
  names no key.
- Tests that need the unbound `close_space` or `rename_session` set them in the config
  (`close_space = "Q"`, `rename_session = "$"`), which also checks requirement 5 end to end.
