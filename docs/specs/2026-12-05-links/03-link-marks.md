---
type: shippable
status: done
---

# 03 — Every link is marked

## Scope

You can see a link without hovering or clicking. Inside deck, every link (one a program attached
with OSC 8, or a URL or path deck detected) is drawn with a dotted underline in the theme's muted
colour, on every row it covers. Try it with `just run`, in a panel:

```sh
printf '\e]8;;https://example.com\e\\a link\e]8;;\e\\ and plain text\n'
echo "see README.md and https://example.com"
```

`a link`, `README.md` and the URL are underlined with dots; `and plain text` and `see` are not.

Owning crate: `deck-tui`. Files to start from: `crates/deck-tui/src/links.rs` (`settle`),
`crates/deck-tui/src/backend.rs` (`modifier_of`, the underline kinds), `crates/deck-tui/src/draw.rs`
(where `settle` runs, `downsample`).

## Requirements

1. **The mark.** A cell that keeps its link at the end of the draw (`settle`) and has no underline
   of its own gets a dotted underline (`Underline::Dotted` through `modifier_of`) with the theme's
   `muted` colour as its underline colour. A cell whose program set an underline keeps that
   underline and its colour unchanged.
2. **Same rules as the link.** Only cells that carry a link are marked: overlays, image
   placeholders and cells outside the terminal's area never are. Selected or highlighted cells
   are marked like the others. A link that wraps is marked on every row it covers.
3. **Colours.** The underline colour goes through the same `downsample` as every other colour, so
   a terminal without truecolor gets the nearest one.
4. **Redraws.** When a link appears or goes (a path's file is created, the program rewrites the
   text), the mark appears or goes with it in the same draw.
5. **Outer terminals.** One that does not draw dotted underlines shows a plain underline (DECK-22's
   behaviour for `4:n`); one without coloured underlines uses the text colour. Nothing else
   changes in the output for cells without links.
6. **Docs.** `docs/features/links.md` says links are drawn with a dotted underline in the muted
   colour (`[theme] muted`), and that the program's own underline wins. `docs/architecture.md`'s
   Links paragraph says the mark is added in `settle`.

## Screen

A 40-column panel, `·` standing for the dotted underline in the muted colour:

```text
╭─ 1 · zsh ──────────────────────────────╮
│ $ printf '…a link…'                    │
│ a link and plain text                  │
│ ······                                 │
│ $ echo "see README.md and https://exam │
│ ple.com"                               │
│ see README.md and https://example.com  │
│     ·········     ·····················│
╰────────────────────────────────────────╯
```

The dots are drawn under the text, not on a row of their own: the mockup puts them on the next
line only to show which cells carry the mark. The typed command lines are marked too where they hold
a URL or an existing path; their marks are left out of the mockup.

## Acceptance criteria

- [x] A cell with a program link, and one with a detected link, is written with `4:4` and the
      muted underline colour.
- [x] A linked cell with the program's own underline keeps its kind and colour.
- [x] A cell without a link is written exactly as before.
- [x] An overlay over a linked cell shows no mark.
- [x] `cargo clippy -p deck-tui --all-targets -- -D warnings` and `just test-crate deck-tui` pass,
      and the end-to-end test for links in `deck`; `just check` passes.
- [x] The docs in requirement 6 are updated.

## Tests

- `deck-tui`: `settle` marks a linked plain cell dotted in the muted colour; it leaves a linked
  curly-underlined cell as it was; an unlinked cell gets no mark; an overlay over a linked cell
  has no mark; with a 256-colour outer terminal the underline colour is downsampled.
- End to end: printing the `printf` of the Scope, the client's raw output has `4:4` and the muted
  underline colour on the linked text and not on `and plain text`.

## Notes

- Added on 5 Dec 2026 after the user tried 01: links looked exactly like plain text (decision 13).
