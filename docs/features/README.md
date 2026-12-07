# Features

Read when you need how a shipped feature behaves.

One page per feature, written by the work that ships it and kept current by every change to it. A spec records why and how a feature was planned; the page here describes how it works now.

- [Sessions](sessions.md): attach, detach, the default session, `deck new`, `deck ls`, `deck kill-session`, `deck rename-session`, `deck kill-server`, the session picker, the exit messages.
- [Persistence](persistence.md): what survives a daemon restart, `deck kill-server --forget`, the state file.
- [Privacy](privacy.md): what deck keeps in memory and on disk, for how long, what it reads and passes on, what it never does, how to delete it.
- [Sidebar](sidebar.md): the sidebar, panels and spaces, prompts, confirmations and the command palette.
- [Layout](layout.md): several terminals in a panel, the grid, adding, closing and focusing terminals.
- [Keys](keys.md): the prefix, the bindings and how to change them.
- [Config](config.md): where `config.toml` lives, `deck config default`, `check` and `path`.
- [Control API](control-api.md): `deck ls --json`, `new-space`, `new-panel`, `new-terminal`, `focus`, `close`, `rename-panel`, `--keep`, the `DECK_*` targets, the agent skill and `deck skills`.
- [Agents](agents.md): the agent states and glyphs, detection by process, `[agents.<kind>] process`, hook events.
- [Agent sidebar](agent-sidebar.md): the agent column beside each terminal whose agent has deck's hooks, `prefix i`, `[agent_sidebar]`, the 80-column rule, folding a section.
- [Images](images.md): pictures from programs (`kitten icat`, yazi, chafa) in Ghostty and kitty, what shows elsewhere, the limits.
- [Links](links.md): links programs print (OSC 8) and plain URLs and paths of existing files deck detects, opened with the outer terminal's own gesture, the dotted mark under every link, the URI check, links across wrapped rows, the file checks and their bounds.
- [Compatibility](compatibility.md): what the differential suite covers and how deck differs from the reference emulator.
- [Completion](completion.md): shell completion for bash, zsh and fish, `COMPLETE=<shell> deck`.
- [macOS app](macos-app.md): Deck.app, `just app`, deck in a Ghostty window of its own without a titlebar, what it overrides and its limits.
- [Stats](stats.md): `deck stats`, `deck stats --json` and the stats line in `daemon.log`.
