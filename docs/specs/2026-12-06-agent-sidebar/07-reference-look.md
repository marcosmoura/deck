---
type: shippable
status: done
---

# 07 — The column drawn like the reference

## Scope

The user tried the column on 7 Dec 2026 and compared it with OpenCode's sidebar ("the design is
not even close … We need far better alignment and spacing, the subagents are not correctly laid
out, I don't understand what the v2.4.4 means"). They gave two pairs of screenshots: the
reference (OpenCode's sidebar with its MCP block, a Context block and a Subagents block) and
deck's column. This sub-spec changes what sub-specs 02 to 06 draw so the column matches the
reference; it changes no data, no protocol and no layout of the column inside the terminal.

The user can try: `just run`, an agent with deck's hooks, the column looks like the Screen below.

Crates: `deck-tui` (`agent_column.rs`, `agent_column/sections.rs`), `deck` (the OpenCode plugin's
subagent start time), and the docs.

## Requirements

### Glyphs and spacing

1. The column's marks are text glyphs, as in the reference, not Hugeicons images: carets `▼`
   (open) and `▶` (folded); the MCP dot `•`; the tally's `●` `✓` `✕` `■`; a subagent's mark `◐`
   running, `✓` done, `✕` failed, `■` stopped. They take one cell and are always followed by one
   blank cell, so text after a mark starts two cells after the mark's cell. The Nerd Font and
   ASCII tiers keep their own glyph for each, one cell wide, with the same blank after it. The
   folder and branch row at the bottom keeps its icons.
2. A section header is the caret, a blank, and the name in bold in the normal text colour (not
   muted), as `▼ MCP`. No count and no version on a header line except what requirement 5 puts
   on the Provider header.

### Context

3. `▼ Context`, then the share in bold left (`46.3%`) and `<used> / <window>` right-aligned and
   muted (`463K / 1.0M`), then the bar on the next row; without a window one row
   `<used> tokens`, the number in bold. The version is never shown (the user did not know what
   `v2.4.4` meant; it was OpenCode's version): `AgentInfo.version` is no longer drawn.

### MCP

4. `▼ MCP` (folded at first, as before), then one row per server: `•` in the status colour, a
   blank, the name in bold, and the status right-aligned and muted, capitalised: `Connected`,
   `Enabled`, `Starting`, `Needs auth`, `Failed`, `Disabled`. A name too long is cut with `…`
   before the status.

### Provider

5. `▼ Provider` and, when known, ` Anthropic` (the provider's name) after it in muted, then the
   rows of sub-spec 03 requirement 12, with the meters' dots as `●` glyphs per requirement 1.

### Subagents (as the reference, line for line)

6. `▼ Subagents`, then the tally `● <n> run · ✓ <n> done · ✕ <n> errors`, each group in its tone
   (`warning`, `ok`, `error`), the `·` separators muted; Claude Code (which reports no
   failures) leaves out the errors group; `· ■ <n>` (no word) in muted when some stopped. The
   tally is one row (sub-spec 04's wrap is replaced). When all its groups do not fit (four
   groups take 37 cells and more at the default width), an errors group whose count is 0 is left
   out first; if it still does not fit, the stopped group goes on a second row. No count is ever
   lost.
7. Every subagent, in the order the agent sends them (OpenCode's plugin sends spawn order with
   each one's children after it, as the reference does; Claude Code and Antigravity arrive in
   start order; the daemon keeps that order and never sorts it again, and a resumed subagent
   keeps its place), three rows, no indent for depth:
   - the mark (requirement 1), a blank, `<n>: <title>` in the normal text colour cut with `…`,
     and the clock right-aligned and muted in the last 6 cells after a blank, 7 for `h:mm:ss`
     (`1:29`, `14:02`, `1:02:03`);
   - the lane, from the third cell to the row's end: `·` in `border` for the time before the
     subagent's span and after it, `━` in the mark's colour for the span (at least one cell),
     all lanes on one shared axis from the first start to the latest end, or to now while one
     runs;
   - from the third cell, muted: `<agent> · <model> · <effort>` (the parts that are known,
     joined by `·`), cut with `…` at its end, and the tokens right-aligned after at least one
     blank (`76K`), when known.
8. No `+n earlier` row: every subagent is drawn (up to the 64 the info holds). When the column's
   content is taller than the column, the content between the title and the bottom row scrolls:
   the wheel over the column scrolls it by 3 rows, never past its ends; a one-cell scrollbar in
   `border` on the column's last cell column shows the visible part, as the reference does. The
   title and the folder row stay. Scrolling is kept per terminal until the terminal closes; a
   change of the content keeps the first visible row where it is when it can.
9. A subagent's clock is its latest run, not the time since it was first created: Claude Code
   and Antigravity already restart a resumed subagent's row (sub-spec 04 Notes); OpenCode's
   plugin sends `time.busy ?? time.created` as the start, as the reference does. The clock reads
   `end - start` (now while running).

### Colours

10. Theme roles only. The lane's dots use `border`; everything muted uses `muted`; marks and
    groups use `warning`, `ok`, `error`, `muted` as above.

## Screen

The filled look, default width (36 text cells between the padding), from the user's reference:

```text
DECK-59 agent sidebar spec workflow

▼ Context
46.3%                    463K / 1.0M
████████████████░░░░░░░░░░░░░░░░░░░░

▼ MCP
• context7                 Connected
• deepwiki                 Connected
• grep                     Connected

▼ Provider Anthropic
Opus 5.5 · high

▼ Subagents
● 0 run · ✓ 19 done · ✕ 0 errors
✓ 1: Deck agent data invento…   1:29
  ━·································
  explorer · Opus 5.5 · high     76K
✓ 2: Review agent-sidebar sp…   0:42
  ······━···························
  spec-reviewer…pus 5.5 · high  199K
```

## Acceptance criteria

- [x] Drawing unit tests for each requirement, compared cell by cell with the Screen at the
      default width, in the filled and bordered looks: glyphs and their blank, headers, Context
      without a version, MCP rows, the tally (with and without errors and stopped), the three
      subagent rows with the lane, the clock box and the tokens right-aligned.
- [x] Scrolling: the wheel scrolls the column's content by 3 rows within its ends, the scrollbar
      shows the visible part, the title and folder row stay, clicks on headers still fold the
      right section while scrolled.
- [x] The OpenCode plugin sends the latest run's start; a resumed subagent's clock starts again.
- [x] The end-to-end captures of sub-specs 02 to 06 are updated and match the Screen's shapes.
- [x] `docs/features/agent-sidebar.md` describes the new look and scrolling.
- [x] `cargo clippy -p deck-tui -p deck --all-targets -- -D warnings`, `just test-crate` for each
      pass; `just check` passes before the commit (lead).

## Notes

- The reference's MCP and Subagents blocks are OpenCode's sidebar with a plugin of the user's
  (read for the layout only; deck depends on none of it). Its Context block's second share
  (`/ 65%`) and its Hygiene, Historian, Memories and Status rows belong to another plugin and
  are not drawn (overview decision 4).
- The reference's `Connected` capitalisation and `•` come from OpenCode's own MCP block.
