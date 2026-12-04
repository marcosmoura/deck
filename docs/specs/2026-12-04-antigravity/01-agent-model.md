---
type: foundation
status: done
---

# 01 — Agent kind, config and wire

## Scope

Lays down the third agent in `deck-core` and the smallest arms elsewhere so the workspace still
builds: the `AgentKind` variant, the `[agents.antigravity]` defaults, the icon and the protocol
version. Nothing the user can try lands yet. Owning crates: `deck-core`, with one compile-fixing arm
each in `deck-daemon`, `deck-tui` and `deck`.

Files to start from: `crates/deck-core/src/agents.rs`, `crates/deck-core/src/config.rs`,
`crates/deck-core/src/config/default.toml`, `crates/deck-core/src/icons.rs`,
`crates/deck-core/src/protocol.rs`, `crates/deck-daemon/src/server/listing.rs`,
`crates/deck-tui/src/graphics.rs`, `crates/deck-tui/src/restore.rs`.

## Requirements

1. `AgentKind` gains `Antigravity`, appended after `OpenCode` so the postcard index of the existing
   variants does not change. `ALL` has three entries; `name()` returns `antigravity` and `parse`
   accepts that name. `AgentKind::Antigravity` is serialised and round-trips through the protocol
   tests like the other two.
2. `AgentsConfig` gains an `antigravity: AgentConfig` field. Its defaults are `process =
   ["agy", "antigravity"]`, `command = "agy"`, `resume = "agy --conversation {session_id}"`,
   `resume_latest = "agy -c"` (the CLI flags checked with `agy --help` and the resume docs on
   4 Dec 2026). Both names in `process` cover a launch by the short name and by the binary's own
   name. A user's `[agents.antigravity]` section overrides each field separately, as for the other
   agents; an `[agents.codex]` section is still ignored without a warning. The same four values go
   into `crates/deck-core/src/config/default.toml` as an `[agents.antigravity]` section, so
   `default_toml_matches_defaults` keeps passing. The exhaustive matches in `AgentsConfig::get`
   and `get_mut` gain the new field.
3. `match_argv` recognises both process names in a plain argv. A script whose first argument is an
   interpreter is normally named by the script's stem (`program_name` returns
   `without_extension(basename(argv[1]))`), so `node agy.js` is found through that stem; no special
   case.
4. `IconKind::Antigravity` is added to `IconKind::ALL`, and `Icon` gains the matching kind in
   `Icon::ALL`. `icons::unicode` and `icons::nerd` both return `✦` (U+2726, one display cell), and
   `icon_for(Some(AgentKind::Antigravity), _)` returns it. This sub-spec owns the text tiers only;
   until sub-spec 05 adds the official image mask, `deck-tui::graphics::mask(Icon::Kind(
   IconKind::Antigravity))` returns `None` and `has_image` returns false for it.
5. Two more exhaustive matches in `deck-core` get an arm: `hook_events(AgentKind::Antigravity)`
   returns `&[]` for now (sub-spec 02 replaces it with the six events), and `naming::PRODUCT_NAMES`
   gains `agy` and `antigravity` with a test, so a bare `agy` terminal title does not become the
   panel name and the first prompt is used instead.
6. Exhaustive matches outside `deck-core` get their smallest arm so every crate compiles once the
   variant exists, even before sub-specs 03–05 land:
   - `crates/deck-daemon/src/server/listing.rs::list`: `AgentKind::Antigravity` returns an empty
     list without an error for now.
   - `crates/deck-tui/src/restore.rs::label`: `"Antigravity"`; `agent_icon_kind`:
     `IconKind::Antigravity`.
   - The `mask` and `has_image` arms of requirement 4 cover `crates/deck-tui/src/graphics.rs`.
     Sub-specs 04 and 05 replace these placeholders with the real behaviour.
7. `PROTOCOL_VERSION` becomes 32. `docs/architecture.md` gains the entry at the head of the list:
   32 since `AgentKind::Antigravity` (the number is the next free one at merge). No message type,
   field or persisted state changes.

## Acceptance criteria

- [x] `AgentKind::ALL` has exactly the three agents; `parse("antigravity")` and
      `AgentKind::Antigravity.name()` round-trip.
- [x] A config built from defaults gives the four Antigravity values above, and a partial user
      section overrides only its own fields; the default TOML matches the defaults. `get` and
      `get_mut` return the Antigravity section.
- [x] `hook_events(Antigravity)` is `&[]` and `naming` treats `agy` and `antigravity` as product
      names in its panel-name test.
- [x] `match_argv` finds `antigravity` for `["agy"]`, `["/opt/homebrew/bin/agy", "-c"]` and
      `["antigravity"]`, and does not find it for an unrelated program.
- [x] `icon_for` and both glyph functions cover the new kind; the one-cell width test passes;
      until sub-spec 05 adds the official mask, `graphics::mask` returns `None` and `has_image` is false for the new icon.
- [x] A protocol round-trip test includes an `AgentKind::Antigravity` value.
- [x] `cargo fmt -p <deck-core|deck-daemon|deck-tui|deck>`,
      `cargo clippy -p <deck-core|deck-daemon|deck-tui|deck> --all-targets -- -D warnings` and
      `just test-crate <deck-core|deck-daemon|deck-tui|deck>` pass with the new arm in place.

## Tests

Unit tests in `crates/deck-core/src/agents.rs` (detection, names, `AgentKind::ALL`), `config.rs`
(defaults, default TOML, a partial section), `icons.rs` (icon, width) and `protocol.rs`
(round-trip), plus the existing `graphics` and TUI tests that assert which icons have masks. No
end-to-end scenario: this sub-spec is not shippable.

## Notes

Sub-specs 02 and 03 add the real Antigravity event mapping and CLI; between them, the placeholder
arms above keep every crate compiling. `map_hook_event` and `describe_hook` have wildcard arms that
would treat an Antigravity event as Claude's; sub-spec 02 gives both an explicit arm rather than
changing their signatures here.
