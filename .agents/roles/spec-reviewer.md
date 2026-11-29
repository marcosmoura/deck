Deck adds these rules to your role.

Read `docs/architecture.md` if it is not already in your context, and the earlier specs the overview's `Builds on` names. Add to your checklist:

- **Tests**: unit tests per crate, and end-to-end scenarios in `crates/deck/tests/` for shippable sub-specs.
- **True to the code**: protocol messages match `docs/architecture.md` and the earlier specs, or are marked new. A dependency or tool is in `docs/architecture.md#dependencies` or approved by this spec.
- **Split**: each sub-spec fits one worker session (well under 500k tokens) and names its owning crate(s). A sub-spec that changes the screen has a `Screen` section with text mockups.
- **Edge cases**: terminal sizes (tiny, huge, resize races), process exits and crashes, a daemon restart, several clients on one session, Unicode width, macOS versus Linux differences.
