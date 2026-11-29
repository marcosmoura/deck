# Specs

Read when you write, build or check the status of a spec.

The spec format, layout and status rules are in the agent-workflow plugin's `write-spec` skill. Deck's overview and sub-spec skeletons, with its own sections (`Builds on`, `Screen`), are in [TEMPLATE.md](TEMPLATE.md); its spec frontmatter names the backlog task under `backlog:` ([../backlog.md](../backlog.md)).

- A shippable sub-spec is tried with `just run` in the spec's worktree.
- A spec that builds on an earlier spec names it under `Builds on` and only references its decisions; it does not repeat them.
- In this repo, a spec or feature "lands" when it is merged into `main`.
