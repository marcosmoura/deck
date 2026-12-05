---
type: shippable
status: draft
---

# 01 — Program links reach the outer terminal

## Scope

A link a program attaches to text with OSC 8 opens from inside deck with the outer terminal's
link gesture (ctrl+click or cmd+click), on every cell of the link, including when it wraps onto
the next row. Try it with `just run`, then in a panel:

```sh
printf '\e]8;;https://example.com\e\\a link\e]8;;\e\\ and \e]8;;file:///etc/hosts\e\\a file\e]8;;\e\\\n'
ls --hyperlink=always /   # GNU ls; on macOS, gls from coreutils
```

Owning crates: `deck-core` (`Run.link`, protocol version), `deck-daemon` (reading the links from
the emulator), `deck-tui` (writing them to the outer terminal). This sub-spec also lays down the
client's link table and backend writing that [02](02-detected-links.md) fills with detected links.

Files to start from: `crates/deck-core/src/protocol.rs` (`Run`, `PROTOCOL_VERSION`),
`crates/deck-daemon/src/emu.rs` (`read_rows`, `glyph`, `line`), `crates/deck-tui/src/draw.rs`
(`draw_terminal`, `put_ascii`), `crates/deck-tui/src/backend.rs` (`DeckBackend::draw`,
`queue_modifier_diff`, the `KIND_BITS` pattern), `crates/deck-tui/src/lib.rs` (where the backend is
built).

## Requirements

1. **Protocol.** `protocol::Run` gains `link: Option<String>` (new), the URI of the program's link
   on the run's cells, `None` without one. `PROTOCOL_VERSION` goes up by one. Every `Run`
   literal in the workspace sets the field.
2. **Daemon reads links.** In `emu.rs`, for each cell whose raw cell has a hyperlink
   (`Cell::has_hyperlink`; a row's `Row::has_hyperlink` may skip rows without any), the URI is read
   with `Terminal::grid_ref(Point::Viewport(..))` and `GridRef::hyperlink_uri` (retrying with a
   larger buffer on `OutOfSpace`, up to the cap below). Rows without links cost no extra call; a
   row with links costs one `grid_ref` and one `hyperlink_uri` call per linked cell (the raw cell
   exposes no link id to compare with its neighbour), which is accepted: a full screen of
   `ls --hyperlink` is a few thousand calls per frame.
3. **Daemon checks links.** A URI is kept only when it is 1 to 2048 bytes and every byte is in
   `0x21..=0x7e`; otherwise the cell has no link. A read error leaves the cell without a link and
   never fails the frame.
4. **Runs split on links.** `line` starts a new run where the link changes, as where the style
   changes. Trailing blanks are still dropped, linked or not; a wide character's spacer adds no
   text, as today.
5. **Link table.** The client's draw records, for each outer-screen cell that carries a link, the
   link's URI and id, in a table the backend reads after the draw (shared between the draw code
   and `DeckBackend`, for example through `Rc<RefCell<…>>`, since `Terminal` owns the backend;
   the table is rebuilt every draw). `draw_terminal` collects candidates from `Run.link`, for the
   cells the run covers inside the terminal's area, with the symbol and colours it wrote there.
   Once everything else is drawn (images, selection, the floating bar, menus, dialogs, the help),
   one pass at the end of `draw` keeps a candidate only where the buffer cell still holds that
   symbol and those colours, sets its link bits (requirement 7) and puts it in the table; the
   others are dropped. So an overlay drawn over a linked cell, with or without `Clear`, never
   carries the link. Selection and search highlighting change colours on purpose: the pass
   compares the cell with the selection's own style applied, or the highlight is applied after
   the pass, so a selected linked cell keeps its link (requirement 9).
6. **Link ids.** A link's id is derived from the terminal id, the URI and the position of its first
   cell (its row in the frame and its column); the cells of one link, contiguous in reading order
   and continuing across a row whose `wrapped` is set, share it. It is at most 32 characters from
   `[0-9a-z-]`. In every draw while the link stays where it is, the same cells get the same id.
   The first visible row starts a link even when it continues a row above the screen.
7. **Redraw on link change.** A cell carries a 6-bit code in `Modifier` bits 10 to 15: 0 for no
   link, else a value from 1 to 63 derived from the link id. The bits are named once in
   `backend.rs` (as `KIND_BITS` is), `queue_modifier_diff` ignores them, and no other code writes
   them.
8. **Backend writes links.** `DeckBackend::draw` writes `ESC ] 8 ; id=<id> ; <uri> ESC \` before
   the first written cell of a link, again when the next written cell has another link, and
   `ESC ] 8 ; ; ESC \` before a written cell without a link after one with, and at the end of the
   draw when a link is open. A cell is matched to its link by its position in the table; a cell
   whose link code is 0, or which is not in the table, has no link. Cells without links produce
   exactly the bytes they produce today.
9. **Selection, cursor, images unchanged.** Selection highlighting, scroll mode and search keep a
   cell's link. Image placeholder cells never carry one.
10. **Docs.** `docs/features/links.md` (new) describes program links: which programs send them,
    that the outer terminal opens them with its own gesture and settings, the URI check, that an
    outer terminal without OSC 8 support shows the text only. A row in `docs/features/README.md`.
    `docs/features/compatibility.md` lists OSC 8 under Covered (through the client's raw output,
    not the differential suite, whose reference has no links). `docs/architecture.md`: the
    protocol bump with `Run.link` in the control-requests list, and the link bits and table next to
    the underline-styles paragraph. `docs/features/keys.md` ("Mouse and focus"): the outer
    terminal's link gesture works while deck has the mouse, as long as the outer terminal handles
    that gesture itself rather than reporting the click to deck (this depends on the outer
    terminal and its settings; the user's ctrl+click already opens unwrapped URLs inside deck). The links page says what happens to links on screen across a live
    upgrade and a daemon restart, checked in the code (the emulator's state is handed over or
    replayed), not guessed.

## Screen

Unchanged: deck draws no underline or colour for a link. The outer terminal shows its own hover
underline and opens the link on its gesture.

## Acceptance criteria

- [ ] A frame carries `Run.link` for text printed inside OSC 8, and `None` after `ESC ] 8 ; ; ESC \`.
- [ ] A URI over 2048 bytes, or with a byte outside `0x21..=0x7e`, gives no link and keeps the text.
- [ ] The client's raw output contains `ESC ] 8 ; id=` with the program's URI before the linked
      text and `ESC ] 8 ; ; ESC \` after it.
- [ ] A link that wraps onto the next row is written on both rows with the same id.
- [ ] A change of a cell's link alone (same text, other URI) is written to the outer terminal.
- [ ] Text without links is written byte for byte as before (the existing backend tests pass
      unchanged).
- [ ] `PROTOCOL_VERSION` is one higher, and an older client is refused as for any bump.
- [ ] `cargo clippy -p <crate> --all-targets -- -D warnings` and `just test-crate <crate>` pass for
      `deck-core`, `deck-daemon`, `deck-tui` and `deck`; `just check` passes.
- [ ] The docs in requirement 10 are updated.

## Tests

- `deck-daemon` (`emu.rs`): a linked word between plain words gives three runs with the link on the
  middle one; two adjacent links with different URIs give two runs; a URI over the cap and one with
  a control or space byte give no link; a link across a soft wrap is on both rows; a row without
  links reads no URI.
- `deck-tui` (`backend.rs`): written bytes for a linked cell, two adjacent links, a link followed by
  plain text, a link that ends the draw, and a cell whose modifier carries a link code but which is
  missing from the table (no OSC 8). The link bits never reach `queue_modifier_diff`'s output.
- `deck-tui` (`draw.rs`): a run with a link fills the table for its cells only, cut at the area's
  width; ids match across a wrapped pair of rows and are stable over two draws; a placeholder cell
  has no link; a dialog or menu drawn over a linked cell leaves it out of the table and without
  link bits; a selected linked cell keeps its link.
- End to end (`crates/deck/tests/`): print the `printf` of the Scope in a panel and check the
  client's raw output (`raw_output`) for the OSC 8 open with the URI before `a link` and the close
  after it; print a link longer than the panel's width and check both rows carry the same id.

## Notes
