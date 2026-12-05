---
branch: feat/links
backlog: DECK-56
---

# Clickable links

## Goal

Deck draws a terminal's text into the outer terminal (Ghostty, iTerm2, WezTerm, kitty), and only
the outer terminal makes links clickable: it guesses URLs from the characters deck drew. Two kinds
of link fail today:

- **Links a program attaches to text** with OSC 8 (Claude Code's and OpenCode's file and web
  links, `ls --hyperlink`, `gh`, `delta`, many CLIs). The daemon's emulator parses them and deck
  drops them (the terminal-compat spec deferred them; the security review of 24 Nov 2026 records
  "OSC 8 is parsed and never forwarded"), so that text opens nothing.
- **Plain URLs and paths that wrap.** Deck draws each row by itself, so the outer terminal sees
  two half URLs and opens a cut one, or none. A panel's border next to the text makes it worse.

Reported on 5 Dec 2026: "Some URLs can't be clickable using ctrl+click", then "Links for local
file, urls and others". Asked whether deck should also link plain file paths printed as text
(`src/main.rs:42`): "yes!".

After this spec, deck passes every link a program sends on to the outer terminal as OSC 8, and
marks plain URLs and paths of existing files itself, each as one link across wrapped rows. A
ctrl+click (or the outer terminal's own link gesture) opens the whole link, as it would outside
deck.

## Builds on

- [DECK-01 core daemon and terminal](../2026-11-22-core-daemon-terminal/00-overview.md): frames,
  runs and the mirror.
- [DECK-22 terminal compat](../2026-11-23-terminal-compat/00-overview.md): `DeckBackend`, which
  carries per-cell data in spare `Modifier` bits (the underline kind), and the end-to-end check of
  the client's raw output.
- [DECK-19 kitty images](../2026-11-23-kitty-images/00-overview.md): placeholder cells, which carry
  no link.
- The terminal's directory (`TerminalView.cwd`: OSC 7, else the process's directory, else the
  launch directory), already in the session view.

## Non-goals

- Deck opening links itself, or its own link gesture, hover effect or tooltip: the outer terminal
  keeps doing that, with its own settings. Deck only marks where links are (decision 13).
- A link item in the terminal's context menu, or a "copy link" action.
- Links in `deck capture` output, `Request::Text`, search, or the sidebar.
- A line or column in a file link: `src/main.rs:42` opens `src/main.rs`; `file://` URLs have no
  standard way to carry a line.
- A setting to turn links off.
- Paths printed by a program on another machine (`ssh`): deck checks paths on this machine, so
  only a path that also exists here is linked, and it opens the local file.

## Decisions

Decisions 1, 2 and 13 come from the user on 5 Dec 2026; the rest are the lead's (`(lead)`), open
to change.

1. **Program links reach the outer terminal (user).** Every OSC 8 link a program sends is written
   to the outer terminal on the same cells, so the outer terminal opens it.
2. **Plain file paths are linked too (user).** Not only URLs: a path printed as text is linked to
   its file.
3. **The daemon reads links, the client detects them (lead).** The daemon sends the program's
   links in the frame, since only the emulator has them. Plain URLs and paths are found by the
   client in the rows it mirrors: it has the `wrapped` flags that join rows, and the terminal's
   directory, and the file checks run where the user is. The detection is a pure function in
   `deck-core`; the file checks are in `deck-tui`.
4. **A link per run (lead).** `Run` gains `link: Option<String>`; a run splits where the link
   changes, as it does where the style changes. `PROTOCOL_VERSION` goes up by one (32 today; the
   next free number at merge).
5. **Safe URIs only (lead).** The daemon keeps a program's link only when its URI is 1 to 2048
   bytes, all printable ASCII (`0x21` to `0x7e`); otherwise the text is kept and the link dropped.
   A URI never carries a control character to the outer terminal. Any scheme is passed: the
   outer terminal decides what it opens, as it would outside deck.
6. **The program's link wins (lead).** Where a program attached a link, detection adds none.
7. **What counts as a URL (lead).** `http://`, `https://`, `ftp://`, `file://` and `mailto:`,
   then ASCII URL characters up to whitespace, a control character, a non-ASCII character or one
   of `<>"` `` ` `` `{}|\^`; trailing `.,:;!?'` are dropped, and a trailing `)` or `]` unless the
   URL holds its opening pair.
8. **What counts as a path (lead).** A word (cut at whitespace and at `"'` `` ` `` `()[]{}<>`,
   with trailing `.,:;!?` dropped and a `:line` or `:line:col` suffix set aside, also when `:` and
   more text follow it, as in compiler and `grep -n` output: `foo.c:12:5: error` links `foo.c:12:5`) that starts with
   `/`, `~/`, `./` or `../`, or contains `/`, or ends in `.<ext>` (1 to 10 letters or digits, not
   all digits, after a name that is not all digits), at most 1024 bytes. It is linked only when it
   exists as a file or directory, resolved against the terminal's directory (`~` against the
   client's `HOME`). The link covers the suffix too; the URI is `file://` and the absolute path,
   percent-encoded, with no host and no suffix.
9. **File checks are bounded and off the draw (lead; the off-draw part from the spec review).**
   The checks run on a client thread, so a hung network mount never freezes the screen; a path
   is unlinked until its first answer arrives, then the client redraws. Results are cached by
   absolute path and rechecked after 5 seconds; a path keeps its last answer while it is rechecked
   (from the review of 02), at most 4096 entries; at most 256 paths wait to be checked. Detection
   reruns only for a terminal whose rows or directory changed, or whose answers arrived.
10. **One link id per link (lead).** The client writes `ESC ] 8 ; id=<id> ; <uri> ESC \` and
    `ESC ] 8 ; ; ESC \`. The id is derived from the terminal, the URI and the position of the
    link's first cell, so every cell of a link, on every row it wraps to and in every draw while it
    stays put, carries the same id, and the outer terminal treats it as one link.
11. **Redraws follow the link (lead).** As the underline kind does, a ratatui cell carries a
    6-bit link code in modifier bits 10 to 15 (0 for no link, else derived from the link id), so
    `Buffer::diff` redraws a cell whose link changed. The backend reads the URI and id from a
    per-draw table filled by the draw code. Two links with the same code on the same cell in
    consecutive draws, with the same text, keep the older link until the cell redraws (1 in 63);
    accepted.
12. **Overlays drop links (lead, from the spec review).** A link is kept on a cell only when, at the
    end of the draw, the cell still holds the terminal's text; a menu, dialog or bar drawn over it
    removes the link.
13. **Links are always marked (user, 5 Dec 2026).** Asked how a user can tell a link is there:
    "how can the user see if that's a fucking link???". Offered an underline on hover, links always
    marked, or both, the user chose links always marked: deck draws every link with a dotted
    underline in the theme's muted colour, like iTerm2. Sub-spec 03.

## Sub-specs

| Sub-spec                   | Type      | Crate                            | Summary                                                         | Depends | Status |
| -------------------------- | --------- | -------------------------------- | --------------------------------------------------------------- | ------- | ------ |
| [01](01-program-links.md)  | shippable | deck-core, deck-daemon, deck-tui | OSC 8 links from programs reach the outer terminal              | —       | done   |
| [02](02-detected-links.md) | shippable | deck-core, deck-tui              | Plain URLs and existing paths become links, across wrapped rows | 01      | done   |
| [03](03-link-marks.md)     | shippable | deck-tui                         | Every link drawn with a dotted underline                        | 01, 02  | done   |

## Affected docs

- `docs/features/links.md` (new): what is linked, how a link is opened, the limits (file checks,
  line numbers, `ssh`, outer terminals without OSC 8). 01 writes it, 02 adds detection.
- `docs/features/README.md`: a row for the links page (01).
- `docs/features/compatibility.md`: OSC 8 is covered (01).
- `docs/architecture.md`: the protocol bump and `Run.link` (01); the link bits of `DeckBackend`
  next to the underline-style paragraph (01); where detection lives (02).
- `docs/features/privacy.md`: the client checks whether printed paths exist, on this machine only,
  and keeps the answers in memory, rechecked after 5 seconds (02).
- `docs/features/keys.md` ("Mouse and focus"): the outer terminal's link gesture works while deck
  has the mouse (01).
- `docs/features/links.md`, `docs/architecture.md`: how links are marked on screen (03).
- `docs/backlog.md`: the DECK-56 row and note.

Reviewed by spec-reviewer on 5 Dec 2026.
