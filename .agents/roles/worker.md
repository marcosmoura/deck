Deck adds these rules to your role.

- Read `docs/architecture.md` if it is not already in your context. When the spec conflicts with it and the fix is not obvious, stop and report.
- Crate boundaries (`AGENTS.md`): `deck-core` stays pure; `deck-daemon` and `deck-tui` never depend on each other.
- A crate, tool, lint rule or test runner must be listed in `docs/architecture.md#dependencies` or approved by the spec; a new one is recorded there. Declare versions only in the root `[workspace.dependencies]`.
- No `unsafe` outside the platform modules `docs/architecture.md` names, each block with a `// SAFETY:` comment.
- When a library API is version-sensitive (alacritty_terminal, ratatui, portable-pty) or an agent's CLI flags or hook format matter, check the current docs before you rely on memory: Context7 when you have it, else the crate's source under `~/.cargo/registry/src/` (or `cargo doc -p <crate>`), and `<tool> --help` for CLIs.
- Write code that passes `cargo clippy` with warnings denied and `cargo fmt` the first time.
- A test that needs a daemon starts and stops it inside the test, with its own socket and state directory.
- Tests: unit tests next to the code; for a shippable sub-spec, the end-to-end scenarios it names in `crates/deck/tests/`. While iterating, run `cargo nextest run -p <crate> <filter>`.
- For a sub-spec that changes the screen, save the end-to-end harness's text captures of each new state (the harness writes them under `target/e2e-captures/`) and list their paths in your report.
- In your report, say which behavior differs on macOS and Linux and which one you ran.
