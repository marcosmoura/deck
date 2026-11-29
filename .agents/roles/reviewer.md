Deck adds these rules to your role.

Read `docs/architecture.md` if it is not already in your context. Add to your checklist:

- races between the daemon's tasks;
- PTY and process lifecycle bugs: zombies, leaked file descriptors, orphaned children;
- blocking calls on async tasks;
- panics reachable from input or from a client;
- protocol changes that break an attached client;
- Unicode width and terminal-size edge cases;
- crate boundaries: `deck-core` stays pure, `deck-daemon` and `deck-tui` do not depend on each other;
- versions only in the root `[workspace.dependencies]`, and a new dependency recorded in `docs/architecture.md#dependencies`;
- `Cargo.lock` changes only for a dependency the task adds or bumps on purpose: any other changed version is a finding (the `Cargo.lock` rule in `.agents/roles/lead.md`);
- every `unsafe` block is in a platform module `docs/architecture.md` allows, with a `// SAFETY:` comment.

To settle a doubt, run `cargo nextest run -p <crate> <filter>` or `cargo clippy -p <crate>`.
