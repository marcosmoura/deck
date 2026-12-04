---
type: foundation
status: draft
---

# 01 — Agent kind, config and wire

## Scope

Lays down the third agent in `deck-core` so the CLI and the daemon can use it: the `AgentKind`
variant, the `[agents.antigravity]` defaults, the icon and the protocol version. Nothing on screen
changes yet. Owning crate: `deck-core`.

Files to start from: `crates/deck-core/src/agents.rs`, `crates/deck-core/src/config.rs`,
`crates/deck-core/src/icons.rs`, `crates/deck-core/src/protocol.rs`.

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
   agents; an `[agents.codex]` section is still ignored without a warning.
3. `match_argv` recognises both process names in a plain argv and through the existing interpreter
   and extension rules. Detection of a script named `agy.js` keeps the interpreter's program name
   as today; no special case.
4. `IconKind::Antigravity` is added. `icons::unicode` and `icons::nerd` both return `✦` (U+2726,
   one display cell), and `icon_for(Some(AgentKind::Antigravity), _)` returns it. No image asset is
   added; the client's existing fallback draws the Nerd glyph in the image tier.
5. `PROTOCOL_VERSION` becomes 32. `docs/architecture.md` gains the entry at the head of the list:
   32 since `AgentKind::Antigravity` (the number is the next free one at merge). No message type,
   field or persisted state changes.

## Acceptance criteria

- [ ] `AgentKind::ALL` has exactly the three agents; `parse("antigravity")` and
      `AgentKind::Antigravity.name()` round-trip.
- [ ] A config built from defaults gives the four Antigravity values above, and a partial user
      section overrides only its own fields.
- [ ] `match_argv` finds `antigravity` for `["agy"]`, `["/opt/homebrew/bin/agy", "-c"]` and
      `["antigravity"]`, and does not find it for an unrelated program.
- [ ] `icon_for` and both glyph functions cover the new kind; the one-cell width test still passes.
- [ ] A protocol round-trip test includes an `AgentKind::Antigravity` value.
- [ ] `cargo fmt -p deck-core`, `cargo clippy -p deck-core --all-targets -- -D warnings` and
      `just test-crate deck-core` pass.

## Tests

Unit tests in `crates/deck-core/src/agents.rs` (detection, names, `AgentKind::ALL`), `config.rs`
(defaults and a partial section), `icons.rs` (icon, width) and `protocol.rs` (round-trip). No
end-to-end scenario: this sub-spec is not shippable.

## Notes

The existing `map_hook_event` stays Claude-only; sub-spec 02 adds a separate Antigravity function
rather than widening its signature.
