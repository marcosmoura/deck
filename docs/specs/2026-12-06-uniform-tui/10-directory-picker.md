---
type: shippable
status: done
---

# 10 — The directory picker: browsing and creating

## Scope

After this part, a new space (`prefix P`, `P` in sidebar focus, the `New space` chip) opens a
directory picker laid out as yazi in place of the `Directory` and `Space name` prompts: the
parent folder, the current folder with the highlight, and the folders inside the highlighted
one, side by side. Enter creates the space in the highlighted folder, named after it. Part 11
adds the filter, typing a path and the recent directories.

Owning crates: `deck-core` (icons), `deck-tui` (the picker), `deck` (end-to-end tests).

Start from `modal.rs` (`open_new_project`, `PromptKind::ProjectDir` and `ProjectName`,
`resolve_dir`, `submit`, `Retry`), `Action::NewProject { name, root }` and
`default_project_name` (`deck-core/src/action.rs`), the daemon's `check_dir`,
`App::start_file_checks` and `detect.rs` (the model for filesystem reads off the input thread),
`deck-core/src/icons.rs`, `graphics::mask`, `crates/deck-tui/assets/icons/README.md`, parts 04
and 07's kits, [reference/mock.py](reference/mock.py) (`scr_navigator`), and yazi's captures in
[reference/](reference/README.md) (`yazi-*.ansi`).

## Requirements

### The dialog

1. `open_new_project` opens the picker. `PromptKind::ProjectDir`, `ProjectName` and their retry
   path are removed. With no session it does what it does today.
2. A dialog `min(100, window width − 4)` columns wide with 14 list rows (fewer in a window under
   27 rows, at least 3), its top a third of the free height down. Rows: blank, the header (`New
   space`, `esc`), blank, the path row, blank, the list rows, blank, the action band.
3. **The path row** has the `element` background across the inner width: two columns in, the
   current folder's path with a trailing `/` in `muted` (`~` for the home directory, cut from
   the left with `…`), then the highlighted folder's name, bold; at the right, two columns in,
   `<position>/<count>` of the current column in `muted`.
4. **Three columns** share the inner width as 3 : 4 : 3 with two blank columns between them:
   the **parent** column lists the parent folder's folders, with the current folder marked; the
   **current** column lists the current folder's folders, with the highlight; the **inside**
   column lists the highlighted folder's folders. Under 70 window columns the parent column is
   left out (the others share 4 : 3); under 50 only the current column shows.
5. **A row** is the folder icon (two cells), a space, and the name, cut with `…`. The folder
   icon is `FolderOpen` on the highlighted row and on the parent column's marked row, else
   `Folder`, in `muted` (the text colour on those two rows). A folder that is a git repository
   (it holds an entry named `.git`) has the `GitMark` icon in `muted` in the two cells that end
   one column before the column's right edge.
6. The highlighted row is `surface::selected_row` across the current column, starting two
   columns left of its icon; the parent column's marked row has the `element` background over
   the same span, with no bar.
7. **Listing.** Folders only, symlinks to folders included, sorted by name ignoring case;
   names starting with `.` are left out until `.` toggles them. A column whose folder is being
   read shows `loading…` in `muted`; one that cannot be read shows `cannot read` in `warning`;
   one with no folder shows `no folders` in `muted`. Each column scrolls on its own to keep its
   marked row in view.
8. Reading is done off the input thread, in the way of `App::start_file_checks`: a request per
   folder, answers applied when they arrive, an answer for a folder no longer shown dropped.
   Keys never wait for a read. Each read runs on its own short-lived thread, at most four at a
   time, so a folder on a mount that hangs holds back only itself. The inside column's read
   starts once the highlight has rested 100 ms on a row. A listing holds at most 2,000 folders,
   cut after sorting (the folder a column must mark is kept even past the cut); beyond that its
   last row is `…` in `muted`.
9. **Where it opens.** The current folder is the parent of the directory deck was started in,
   with that directory highlighted, so Enter at once does what Enter, Enter did before. When
   deck was started in `/`, the current folder is `/` with its first folder highlighted and no
   parent column content.

### Keys and mouse

10. Browsing:

    | Keys                          | What they do                                                    |
    | ----------------------------- | --------------------------------------------------------------- |
    | `Up` / `k`, `Down` / `j`      | Move the highlight                                              |
    | `Right` / `l`                 | Go into the highlighted folder (its first folder highlighted)   |
    | `Left` / `h`, `Backspace`     | Go up: the parent becomes current, with this folder highlighted |
    | `g` `g` / `Home`, `G` / `End` | First and last folder                                           |
    | `PageUp`, `PageDown`          | Move by a page                                                  |
    | `Enter`                       | Create the space in the highlighted folder                      |
    | `.`                           | Show or hide folders whose names start with `.`                 |
    | `Esc`, `q`                    | Close                                                           |

11. The band while browsing: `create space enter` at the left; `open →`, `up ←`, `hidden .` at
    the right. Part 11 adds `filter /`, `type a path tab` and `recent ctrl+r` between them.
12. **Mouse.** A click on a row of the current column highlights it, and a click on the
    highlighted row goes into it; a click on a row of the parent column goes up and highlights
    that row; a click on a row of the inside column goes into the highlighted folder and
    highlights that row. The wheel scrolls the column under the pointer. The band's actions and
    `esc` are clickable; a click outside closes.

### Creating the space

13. Creating sends `Action::NewProject { name, root }` with the folder's absolute path and the
    name `default_project_name` gives it; when a space of the attached session already has that
    name, ` 2`, ` 3`, … is appended until it is free. The picker closes at once. A refusal from
    the daemon is an error toast.
14. The new space and its first panel become active, as today.

### Icons (deck-core, deck-tui)

15. Three new icons, added as the icons README says, each with a Unicode glyph, a Nerd Font
    glyph (checked against `glyphnames.json` 3.5.1) and a mask:

    | Icon         | Hugeicons 4.4.0 | Unicode | Nerd Font           | Mask                                                                    |
    | ------------ | --------------- | ------- | ------------------- | ----------------------------------------------------------------------- |
    | `Folder`     | `Folder01`      | `▪`     | `nf-fa-folder`      | from [reference/icons/folder.svg](reference/icons/folder.svg)           |
    | `FolderOpen` | `FolderOpen`    | `▫`     | `nf-fa-folder_open` | from [reference/icons/folder_open.svg](reference/icons/folder_open.svg) |
    | `GitMark`    | `GitBranch`     | `±`     | `nf-dev-git_branch` | `git.svg`'s drawing at 70% of the mask, centred                         |

    The SVGs move to `crates/deck-tui/assets/icons/` and the README records them.

### Bordered look

16. The dialog follows `dialog.rs`. The path row is underlined, the highlighted row is the
    reversed band, the parent's marked row is bold, and the columns keep their blank gaps.

## Screen

Opened by deck started in `~/Projects/deck`. `▫` is the open folder, `▪` a closed one, `⎇` the
git mark (`±` in the Unicode tier):

```text

      New space                                                                                esc

        ~/Projects/deck                                                                      4/9

      ▪  Applications              ▪  analytics-site                ⎇    ▪  crates
      ▪  Desktop                   ▪  backend                       ⎇    ▪  docs
      ▪  Documents                 ▪  client                        ⎇    ▪  packaging
      ▪  Downloads               ┃ ▫  deck                          ⎇    ▪  skills
      ▪  Library                   ▪  dotfiles                      ⎇    ▪  target
      ▪  Movies                    ▪  landing-page
      ▪  Music                     ▪  shop-backend                  ⎇
      ▪  Pictures                  ▪  server                        ⎇
      ▫  Projects                  ▪  studio                        ⎇
      ▪  Public





      create space enter                                                open →   up ←   hidden .

```

The exact cells: `scr_navigator` in [reference/mock.py](reference/mock.py); the navigator screen
of `reference/compare.html`, beside yazi.

## Acceptance criteria

- [x] `prefix P`, `P` in sidebar focus and the `New space` chip open the picker on the directory
      deck was started in, highlighted in its parent; no `Directory` or `Space name` prompt
      remains.
- [x] Three columns show the parent's, the current folder's and the highlighted folder's
      folders, folders only, with closed and open folder icons and a smaller git mark at the
      right of a repository's row, in all three icon tiers.
- [x] `Right` and `Left` go in and up, `Enter` creates the space in the highlighted folder with
      the folder's name, and a second space from a folder of the same name gets ` 2`.
- [x] `.` shows and hides the folders whose names start with `.`.
- [x] A slow or unreadable folder never blocks a key: its column shows `loading…` or
      `cannot read`.
- [x] The mouse works as requirement 12 says.
- [x] The bordered look draws the same rows with a border and the reversed band.
- [x] `docs/features/sidebar.md` (a new space), `docs/features/keys.md`,
      `docs/features/config.md` (the icons), `docs/architecture.md` (Client: the picker and its
      reads) and the icons README describe the above.
- [x] `just check` passes.

## Tests

- `deck-core`: the new icons' glyphs (one cell wide).
- `deck-tui`, with a temporary directory tree: the three columns' rows and icons; the path row
  and counter; movement, in, up, top, bottom, pages; the start in `/` and in the home
  directory; hidden folders; symlinks; a listing over the cap, with its marked folder past it; a read that never answers
  beside one that does; the inside column's read waiting for the highlight to rest; a folder with no folders, an unreadable one, a pending read; wide-character and
  very long names; the column widths at 100, 69 and 49 window columns and a window 15 rows
  tall; the name with a number; every mouse action; the masks of
  the new icons.
- End-to-end: create a space by `prefix P` and `Enter`; go up, into another folder and create
  there; a second space with the same folder name.

## Notes

- On macOS the first read under Desktop, Documents or Downloads (the git check included) can
  make the system ask whether the terminal app may use that folder, as it does for any file
  manager in a terminal. A refused folder shows `cannot read`, and a refused git check counts as
  no repository.
- Until part 11, a space in `/` itself cannot be picked from the dialog; `deck new-space` still
  takes any directory.
- The daemon still validates the directory (`check_dir`); the client only lists.

## Decisions taken while building

- **Size.** The spec's `min(100, window width − 4)` wide and top a third of the free height
  down, as the lead confirmed the user approved; `mock.py`'s `scr_navigator` has
  `min(width − 16, 100)` and `max(2, …)`, which only differ under 116 columns or in a short
  window. The list rows are `clamp(rows − 13, 3, 14)`; the picker is not drawn under 24 columns
  or 12 rows (its nine rows around three list rows), where its keys still work.
- **The name's room.** A name is cut at the column's width less seven, with or without a git
  mark, as `mock.py` cuts it (`name[: ew - 7]`), so names line up in a column.
- **Hidden folders.** A column's marked folder always shows, even when its name starts with `.`
  and `.` is off: deck started in `~/.config/x` opens with `.config` highlighted, and the parent
  column still marks the folder you are in. Hiding the `.`-folders while one is highlighted
  moves the highlight to the next folder that stays (else the one before).
- **The cap** applies to what shows: with `.` off the first 2,000 folders that do not start
  with `.`, with it on the first 2,000 of all; the reader keeps both sets and the marked one,
  and checks `.git` only for those. The `…` line is not a row: the highlight and the mouse skip
  it.
- **Movement** stops at the ends (yazi does; the list kit wraps). `g` then anything but `g`
  does nothing. A held `Enter`'s repeats create nothing, as in the other dialogs.
- **Reads.** A folder is read in two answers on one thread: first its real folders from the
  entries alone (no link followed, no git mark; the marked folder in even when it is a link),
  then the last answer with the links to folders and the git marks, which replaces the first
  (the highlight and the scroll stay, except that a highlight the picker gave, the first
  folder after going in, goes to the new first folder). A folder that holds only links has
  no first answer, so it never says `no folders` meanwhile. A read whose thread ends without
  its last answer (a panic) sends `cannot read` as its last one. A link or a child folder on a mount that hangs holds
  back only the second: the column is listed and its keys work. A folder whose `read_dir`
  hangs, or whose second step does, still keeps one of the four places until it answers, and
  is not asked again meanwhile, so its column stays on `loading…` (or its first answer). A
  read that cannot start (no thread) is not asked again until the picker closes, and arms no
  timer. Answers that came stay for the picker's life (going up shows the folder you left at
  once); a first answer whose last one came after its folder left the screen is forgotten, so
  it is read again. The 100 ms rest starts when the event that moved the highlight is over
  (`App::settle_dirs`, like a confirmation's `Enter` delay), also when the picker opens, and
  when an answer moves the highlight (deck started in `/`, going into a folder not read yet, a
  highlighted folder that was removed). While the inside column waits it shows `loading…`. An
  answer scrolls only the columns that show its folder, so a column scrolled with the wheel
  stays.
- **Names.** A folder name of 63 or 64 characters whose space name is taken is cut so ` 2`
  (or ` 10`) fits in the daemon's 64 characters, with no blank left before the number.
- **Counter.** `<position>/<count>` shows only while the current column has folders.
- **Mouse.** Motion redraws (the band's action under the pointer lights up) and selects no row.
  A click on a row of the inside column whose listing has not come does nothing.
- **Icons.** The Nerd Font glyphs are U+F07B `nf-fa-folder`, U+F07C `nf-fa-folder_open` and
  U+E725 `nf-dev-git_branch`, checked against `glyphnames.json` 3.5.1 by the lead. The masks were made with the README's `mask.py` and
  `rsvg-convert`, which reproduces the committed `git.mask` byte for byte.
- **End-to-end tests** start deck in a folder of their own temp home (`Builder::start_in`), so
  the picker lists only the test's tree, never `/tmp` or the user's folders.
