# Agent workflow

Read when a request changes the product or the repository, when you pick up a backlog task, or when you change the agent setup.

Deck uses the [agent-workflow plugin](https://github.com/marcosmoura/agent-workflow) (Claude Code and OpenCode). The plugin holds the flow, the spec format, the backlog rules and the agents. Deck's settings are in [`.agents/workflow.json`](../.agents/workflow.json), and its additions to each role in [`.agents/roles/`](../.agents/roles/), starting with the lead's ([`lead.md`](../.agents/roles/lead.md)).

## Commits the flow may make

In [`.agents/roles/lead.md`](../.agents/roles/lead.md#commits-the-flow-may-make), with the `Cargo.lock` rule.

## Checks

`checks` in [`.agents/workflow.json`](../.agents/workflow.json); the commands are in [AGENTS.md](../AGENTS.md#commands).
