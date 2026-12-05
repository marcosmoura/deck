---
type: shippable
status: done
---

# 02 — Plain URLs and paths become links

## Scope

A URL or a path of an existing file printed as plain text opens whole from inside deck with the
outer terminal's link gesture, wherever it is clicked, including when it wraps onto the next row
of a narrow panel. Try it with `just run`, in a narrow panel:

```sh
echo https://example.com/a/very/long/path/that/wraps/onto/the/next/row/of/the/panel?q=1
echo "see README.md and src/main.rs:42, or $HOME/.zshrc"
```

Owning crates: `deck-core` (detection, pure), `deck-tui` (file checks, filling the link table of
[01](01-program-links.md)).

Files to start from: a new `crates/deck-core/src/links.rs`; `crates/deck-tui/src/draw.rs`
(`draw_terminal`), `crates/deck-tui/src/mirror.rs` (`TermMirror`), the link table and backend from
01; `TerminalView.cwd` in `crates/deck-core/src/protocol.rs` and the mirror's session view.

## Requirements

1. **Logical lines.** Rows are joined into a logical line while a row's `wrapped` is set. Each
   character keeps its row and column, so a link found in the joined text maps back to cells on
   every row it covers. Wide characters and their spacers keep their columns as in `draw_terminal`.
   The first visible row starts a logical line even when it continues a row above the screen (the
   mirror holds only the visible rows), so a URL cut there has no scheme and is not linked.
2. **Detection (`deck-core`, new `links` module, pure).** Given a logical line's text, it returns
   spans (start and end character offsets) with a kind: a URL with its URI, or a path candidate
   with the path and its `:line[:col]` suffix length. Rules: URLs as in the overview's decision 7,
   path candidates as in decision 8. No I/O. Spans never overlap; a URL found first is not
   searched again for paths.
3. **Program links win.** Characters whose run has a `link` (01) are skipped by detection: no
   detected span covers them.
4. **Paths need a file (`deck-tui`).** A path candidate becomes a link only when the path, with
   `~/` expanded against the client's `HOME` and a relative path resolved against the terminal's
   `TerminalView.cwd`, names an existing file or directory (a `metadata` call; a symbolic link is
   followed). Without a known directory, only absolute and `~/` paths are checked. The URI is
   `file://` plus the absolute path, lexically normalised (no `.` or `..` parts), each byte outside
   the unreserved set and `/` percent-encoded.
5. **Checks off the draw.** The `metadata` calls run on one client thread, never in the draw: a
   path on a hung network mount must not freeze the client. The draw only reads the cache; a
   candidate with no answer yet is unlinked and queued. Answers (exists or not) are cached by
   absolute path and rechecked after 5 seconds; until the new answer arrives the path keeps its
   last one, so a link never blinks off. At most 4096 entries; the entry least recently used is
   dropped first. The queue holds
   at most 256 paths; candidates past that are dropped and queued again by a later draw. When a
   batch of answers arrives, the client's event loop is woken (through a channel it already
   selects on, or a new one) and redraws. No directory walking, no globbing.
6. **Detection runs on change.** A terminal's spans are recomputed only when its mirrored rows or
   its directory changed since the last draw, when answers arrived, or when a cached answer it
   used expired; otherwise the previous spans are reused.
7. **Into the link table.** Every cell of a detected link is put into 01's link table with the
   link's URI and id (01's id rule: terminal, URI, first cell), and carries the link code bits, as
   a program link does. Detected links are cut at the terminal's area like its text.
8. **Docs.** `docs/features/links.md` gains a section on detected links: the schemes, the path
   forms, that a path is linked only when it exists here (so `ssh` output links only local
   namesakes), that the line number is not passed, the bounds, and that in a shell without OSC 7
   a relative path printed right after a `cd` may be checked against the previous directory until
   deck next asks the system (every few seconds). `docs/architecture.md` says
   detection is in `deck-core::links` and the checks in the client. `docs/features/privacy.md`
   says the client checks whether printed paths exist on this machine and keeps the answers in
   memory, never on disk, rechecking each after 5 seconds.

## Screen

Unchanged, as in 01.

## Acceptance criteria

- [x] A URL longer than the panel's width is written as one link (same URI and id) on every row it
      covers.
- [x] `README.md`, `src/main.rs:42`, `./x`, `../x`, `/abs/x` and `~/x` are linked when they exist
      and not when they do not; the `:42` is inside the link and not in the URI.
- [x] Trailing punctuation stays out of a URL, and `https://en.wikipedia.org/wiki/Rust_(language)`
      keeps its closing parenthesis.
- [x] Text inside a program's OSC 8 link gets no detected link.
- [x] `3.14`, `and/or` (no such path), `1.2.3` and a word with no extension are not linked.
- [x] File checks never run in the draw: a checker that never answers leaves the paths unlinked
      and the client drawing; more than 256 waiting paths are not all queued.
- [x] `cargo clippy -p <crate> --all-targets -- -D warnings` and `just test-crate <crate>` pass for
      `deck-core`, `deck-tui` and `deck`; `just check` passes.
- [x] The docs in requirement 8 are updated.

## Tests

- `deck-core` (`links.rs`): every URL scheme; trailing punctuation; balanced and unbalanced `)` and
  `]`; a URL ending at a quote, backtick or angle bracket; non-ASCII ending a URL; path forms of
  decision 8 with and without `:line` and `:line:col`; words that are not path candidates (`3.14`,
  `v1.2`, `1.2.3`, `word`); a 1025-byte path ignored; spans never overlapping.
- `deck-tui`: joining wrapped rows and mapping spans back to cells across rows, with a wide
  character before the link; a path checked against a temporary directory as `cwd` (exists,
  missing, a directory, `~/` with a temporary `HOME`); the URI percent-encoding a space and a
  non-ASCII name; the cache answers within 5 seconds without a new check (a counting checker); the
  256-path queue bound; a checker that blocks forever never delays a draw; answers trigger a
  redraw; spans reused when nothing changed; a program link not overridden; a URL cut at the top
  row is not linked.
- End to end: in a panel narrower than a printed URL, the client's raw output carries the same
  OSC 8 id and URI on both rows; a file created in the directory the terminal was launched in
  (no `cd` first) and printed by name is linked to its `file://` path, and a missing name is not.

## Notes

- From the review on 5 Dec 2026: the URL scan is bounded (no quadratic cost on crafted output), a
  wrapped row's trailing blanks are kept when rows are joined, widths are measured per grapheme,
  answers are kept while rechecked, and (lead) a trailing `:` is dropped so compiler and `grep -n`
  output link (decision 8).
