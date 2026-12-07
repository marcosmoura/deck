# Docs

Read first; then open only the pages your task needs.

| Page                                   | Read when                                                                             |
| -------------------------------------- | ------------------------------------------------------------------------------------- |
| [workflow.md](workflow.md)             | You need where deck's agent-workflow settings and lead rules live                     |
| [backlog.md](backlog.md)               | You decide what to build next, pick up a task, or add or finish one (data only)       |
| [architecture.md](architecture.md)     | You write a spec or touch code: crates, model, protocol, paths, deps                  |
| [specs/README.md](specs/README.md)     | You write or build a spec: deck's additions to the plugin's spec format               |
| [specs/TEMPLATE.md](specs/TEMPLATE.md) | You write a spec                                                                      |
| [features/](features/README.md)        | You need how a shipped feature behaves (one page per feature, added as features land) |
| [reviews/](reviews/README.md)          | You need what a security, privacy or performance review found and what became of it   |

## Where a request goes

- Daemon, PTYs, sessions surviving, persistence: architecture.md#process-model, then the core and persistence specs.
- Sidebar, panels, keys, anything on screen: architecture.md#client, then the sessions and grid specs.
- Agents (status, hooks, naming, the control API): architecture.md#agents, then the control API and agent status specs.
- The agent column beside an agent's terminal: [features/agent-sidebar.md](features/agent-sidebar.md), architecture.md#layout and #client, then the agent-sidebar spec.
