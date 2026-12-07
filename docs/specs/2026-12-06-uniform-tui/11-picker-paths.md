---
type: shippable
status: done
---

# 11 — The directory picker: filter, typed paths and recent directories

## Scope

After this part, the directory picker of part 10 can filter the current column (`/`), take a
typed path with completion (`Tab`), and list the directories of the spaces made before
(`Ctrl+r`), which the daemon remembers across restarts and upgrades.

Owning crates: `deck-core` (protocol, state), `deck-daemon` (the recent directories), `deck-tui`
(the picker), `deck` (end-to-end tests).

Start from part 10's picker, `modal::resolve_dir` and the line `Editor`,
`Request::ListAgentSessions` and `Response::AgentSessions` (the model for a request the client
sends and the daemon answers later), `deck-core/src/wire.rs` (`wire::path`), `StateFile`
(`deck-core/src/state.rs`, whose header says a new field with a default needs no version bump),
`HandoffFile` (`deck-daemon/src/handoff/file.rs`), the daemon's handling of `Action::NewProject`
and `Request::NewProject`, and yazi's captures in [reference/](reference/README.md)
(`yazi-filter.ansi`, `yazi-cd-input.ansi`).

## Requirements

### Filter and typed paths (deck-tui)

1. The band while browsing becomes: `create space enter` at the left; `open →`, `up ←`,
   `filter /`, `type a path tab`, `recent ctrl+r`, `hidden .` at the right.
2. **Filter.** `/` puts `filter: <text>` with a cursor at the right of the path row, before the
   counter; the current column shows only the folders whose names contain the text, ignoring
   case, and the highlight moves to the first. `Enter` keeps the filter and returns to
   browsing; `Esc` clears it; going into or out of a folder clears it. While the filter is being
   typed, letters go to it and the movement keys are the arrows only.
3. **Typing a path.** `Tab` turns the path row into an input holding the current folder's path
   with a trailing `/`, using the line `Editor`. `Tab` completes the last segment to the longest
   common prefix of the folders that match it. While typing, the current column shows the
   folders of the typed path's last complete folder that match the last segment, read as part
   10 reads folders. `Enter` creates the space in the typed directory (`~` and relative paths
   resolved by `resolve_dir`), as part 10 creates one; a path that is not a directory shows
   `not a directory` in `error` at the right of the path row for 4 seconds and stays in the
   input. `Esc` returns to browsing where it was. The band while typing: `create space enter`
   at the left; `complete tab`, `browse esc` at the right.

### Recent directories (deck-core, deck-daemon, deck-tui)

4. The daemon keeps `recent_roots`: the roots of the last 20 spaces created (by any client or by
   the CLI), most recent first, without repeats. It is a new field of `StateFile` that an older
   file may lack (`#[serde(default)]`; `STATE_VERSION` stays 1), written by the save that
   follows a change.
5. `HandoffFile` carries `recent_roots` too, so a `deck upgrade` keeps the list. The field has
   a default (`#[serde(default)]`) and `HANDOFF_VERSION` stays 1: the file is written by the old
   daemon and read by the new one, so a file without the field must still load.
6. New `Request::RecentRoots`, answered by new `Response::RecentRoots { roots: Vec<PathBuf> }`
   with the roots that are still directories (a helper for a list of paths beside `wire::path`).
   Both are part of protocol version 34 (part 01).
7. **Recent.** `Ctrl+r` asks the daemon and shows the answer in the current column, as full
   paths with `~`, most recent first; the parent column is empty and the inside column shows the
   highlighted one's folders. `Enter` creates the space there, `Right` goes into it and returns
   to browsing, `Ctrl+r`, `Left` or `Esc` return to browsing where it was. Until the answer
   comes: `loading…`; with none: `no recent directories`; both in `muted`.
8. Bordered look: as part 10; the filter and the input are underlined.

## Screen

Filtering the current column:

```text
        ~/Projects/deck                                                         filter: de▏  1/1

      ▪  Applications            ┃ ▫  deck                          ⎇    ▪  crates
```

Typing a path:

```text
        ~/Projects/de▏

      ▪  Applications              ▪  deck                          ⎇
      …
      create space enter                                                 complete tab   browse esc
```

Recent directories:

```text
        Recent                                                                               1/3

                                 ┃ ▫  ~/Projects/deck               ⎇    ▪  crates
                                   ▪  ~/Projects/client             ⎇    ▪  docs
                                   ▪  ~/notes                            ▪  packaging
```

The band while browsing:

```text
      create space enter     open →   up ←   filter /   type a path tab   recent ctrl+r   hidden .
```

## Acceptance criteria

- [x] `/` filters the current column and `Esc` clears the filter before it closes the dialog.
- [x] `Tab` types a path, `Tab` again completes it, and `Enter` creates the space there, `/`
      itself included; a path that is not a directory is refused in the dialog.
- [x] `Ctrl+r` lists the recent directories, most recent first, and `Enter` creates a space in
      the highlighted one.
- [x] The recent directories survive a daemon restart and a `deck upgrade`, hold at most 20,
      have no repeats, and leave out a directory that is gone.
- [x] `docs/features/sidebar.md` (a new space), `docs/features/keys.md`,
      `docs/features/persistence.md` and `docs/architecture.md` (Protocol, Persistence) describe
      the above.
- [x] `just check` passes.

## Tests

- `deck-core`: `StateFile` with and without `recent_roots`; the wire form of the new request
  and response, a non-UTF-8 path included.
- `deck-daemon`: `recent_roots` after creating spaces (order, no repeats, the cap of 20), after
  a restart, with a directory removed, created through the CLI, and across a handoff; a
  handoff file without the field loads with an empty list (the upgrade test fakes the older
  daemon with the same binary, so only this test sees a file without it).
- `deck-tui`, with a temporary directory tree: the filter (typing, no match, `Enter`, `Esc`,
  leaving the folder); typing and completing a path (one match, several, none, `~`, a relative
  path, a file, a missing directory); the recent list in each state (loading, none, some, one
  gone); the bands; wide-character names in a filter and a path.
- End-to-end: type a path with `Tab` completion and create a space; filter and create; recent
  directories after `deck kill-server` and a restart; `crates/deck/tests/upgrade.rs`: the list
  after an upgrade.

## Notes

- The earlier answer "Home and start shortcuts" was replaced by the user's later "Good as it is"
  on the band without them; `Tab`, `~`, `Enter` reaches the home directory.
- yazi's own keys for filter (`f`) and find (`/`) differ; the picker has one, on `/`.
- The daemon still validates the directory (`check_dir`); the client's check only saves a round
  trip.

## Decisions taken while building

- **Which spaces count.** The recent roots are those of `add_panel` with a new project
  (`Action::NewProject` from the picker, `Request::NewProject` from `deck new-space`) and of a new
  session's first space (`add_session`: a `deck` that creates its session, `deck new`, the session
  picker). Restoring sessions after a restart adds nothing.
- **Gone directories** stay in the kept list and are only left out of the answer (`is_dir` on the
  blocking pool, in a task of the connection's set, answered out of order like
  `ListAgentSessions`): a folder on a mount that comes back comes back in the list.
- **State file.** `recent_roots` is saved as text like the other paths of `state.json`; a root
  that is not UTF-8 is not saved (as text it would name another directory and take a slot). The
  handoff file and the protocol carry the bytes (`wire::paths`). Reading either drops repeats,
  relative paths and roots past 20 (`clean_recent_roots`).
- **Filter.** No match shows `no match` in `muted` (the spec names no text), the highlight is
  then none and `Enter` creates nothing. `Home` and `End` edit the filter; `Up`, `Down`, `PageUp`,
  `PageDown` move; `Right` and `Left` go in and up. The filter takes at most half the path row.
- **Typed path.** A relative path is against the folder the picker shows (yazi's way), not the
  directory deck was started in. The input starts as `display_dir` of the current folder, so with
  `~`. Matching is by the start of the name, ignoring case; `.`-folders match when the segment
  starts with `.` or `.` is on. Completion with several matches takes the longest start they share
  in the first one's characters. No row is highlighted while typing and a click on the list does
  nothing; the band's actions work.
- **`not a directory`** is decided from the listings: the path's own listing came (a directory),
  or its parent's last listing came, complete, without it (not one). Otherwise the path itself is
  read (off the input thread, as part 10 reads) and a listing that cannot be read counts as
  `not a directory`, so an unreadable folder is refused here though `deck new-space` takes it.
  The refusal stays 4 s, or until the text changes (a key, a completion, a paste).
- **Recent rows** are full paths cut from the left with `…`, so the folder's name stays. Every
  recent directory is read when the list comes, for its git mark (a `.git` folder in its listing;
  a `.git` file, as in a worktree, gives no mark). `q` still closes the picker from the list.
- **Band.** The seven actions need 90 text columns with the kit's three-column gaps; a
  100-column window gives 88. `Frame::actions` lays a right group that does not fit out again with
  two columns between its actions (their hover cells then touch) before it leaves one out, so all
  seven show down to a 96-column window. Other bands change only where they would have lost an
  action. While the filter is typed, a click on the band first browses with the filter kept, as
  `Enter` does, then runs the action's key.
