# Persistence

Sessions survive the daemon stopping: after `deck kill-server`, a crash, a logout or a reboot, the next `deck` brings back every session with its spaces, panels, terminal grid, names, ratios and focus.

## What comes back

- Sessions, spaces, panels and terminals with their ids, names, order, grid ratios, the focused terminal of each panel, the active space and panel of each session, collapsed spaces, and which session was attached last (the session picker's order).
- The [directory picker](sidebar.md#the-directory-picker)'s recent directories: the roots of the last 20 spaces made (by any client, `deck new-space` or a new session), most recent first, without repeats. A `deck upgrade` keeps them too. A file from a deck that did not keep them loads with none. A directory that is gone stays in the list and is left out of what the picker shows, so it comes back if the directory does; a root that is not valid UTF-8 is not saved, so it is gone after a restart (an upgrade keeps it).
- Every terminal starts again with a fresh process: a shell, or the explicit program and arguments it was started with. Shells start in the directory they were last in (see [Where a shell is](#where-a-shell-is)). If that directory is gone, in the space's directory; if that is gone too, in your home directory.
- A terminal that cannot start (its program no longer exists) is dropped and the next client shows a notice naming its space and panel (the log names them by id only); its panel goes if it was the only terminal. A restored terminal that fails at once is removed the same way, and its session stays.

A directory that is not valid UTF-8 cannot be saved exactly: that terminal starts in its space directory instead.

## Where a shell is

deck follows each terminal's working directory, so a restored shell comes back where you left it, and a new terminal opens where the focused terminal of its panel is (a new panel still opens in the space's directory; if the focused terminal's directory is gone, a new terminal falls back to the focused terminal's starting directory, then the space's directory).

- A shell that reports its directory with OSC 7 (`ESC ] 7 ; file://<host>/<path> BEL`) is followed at once. The host may be empty, `localhost` or the machine's host name; the path is percent-decoded, and one with a control character is ignored. The report is believed until the shell changes directory without sending a new one: a report that some output carried, and no shell sent, is dropped at the shell's next `cd`.
- Every 5 s deck asks the operating system for the directory of the terminal's own process (the shell, or the program started explicitly). That is the directory of a terminal that reports none. A job running in the foreground is ignored: its directory is not where the shell is. A `cd` is therefore saved up to 5 s plus the 500 ms save window later.
- Many shells do not send OSC 7 unless configured to. In zsh or bash, `printf '\033]7;file://localhost%s\007' "$PWD"` from the prompt command (`precmd` or `PROMPT_COMMAND`) makes the change instant.

## Upgrade versus restart

`deck upgrade` ([Sessions](sessions.md#upgrading)) is not a restart: the daemon keeps its process, so every program keeps running with its screen and scrollback, and attached clients come back by themselves. A restart (`deck kill-server`, a crash, a logout, a reboot) is what this page describes: the layout comes back and every terminal starts a fresh process, without scrollback. If an upgrade fails outright, the layout is still saved first, so at worst it falls back to a restart.

## What does not

- Scrollback and what was on the screen. A restored terminal starts at 80×24 until a client attaches.
- Whatever ran inside a shell (an editor, a dev server): only the shell itself, or an explicit program, is started again. A coding agent is the exception: it is reopened on its conversation, see [agents](agents.md#resume).
- Environment variables of the `deck` that created a session. Restored terminals get the environment of the `deck` that started the new daemon, plus any variables their launch added; `DECK_*` variables are regenerated. The state file never holds a session's environment. It does hold, in plain text and until the terminal closes, the `--env` values and the arguments a terminal was started with through the [control API](control-api.md#commands), so do not pass secrets that way. Every restored session gets the environment of the one `deck` that started the new daemon: a token that was rotated since stays in that daemon, and in the terminals it starts, until the daemon stops ([privacy](privacy.md)).

## The file

`state.json` is in the state directory (`~/.local/state/deck/`, or `$XDG_STATE_HOME/deck/`), with mode `0600` in a `0700` directory. The daemon's log (`daemon.log`) and its lock (`state.lock`) are `0600` too, and the daemon sets these modes each time it starts and each time it takes over in a live upgrade, also on a directory, a log or a lock that an older deck made readable by others. The daemon rewrites it 500 ms after a change, atomically, and once more when it stops; a daemon killed with `SIGKILL` loses at most the last 500 ms of changes.

- An unreadable file is moved to `state.json.bad-<unix seconds>`, deck starts with no sessions and shows `previous state could not be read; see <log>`. The log says what kind of error it was and where (`syntax error at line 3, column 7`), never what the file holds. The file moved aside stays until `deck kill-server --forget` or until you delete it.
- A file written by a newer deck (a higher `version`) is left alone and `deck` prints `state.json was written by a newer deck (version <n>); upgrade deck or run "deck kill-server --forget"` and exits 1.

## Commands

- `deck kill-server` saves and stops; `deck` restores.
- `deck kill-server --forget` stops the daemon and deletes the saved state (`state.json`, a leftover `state.json.tmp` and every `state.json.bad-*`), so the next `deck` starts with a new `main`. With no daemon running it deletes the state and prints `state cleared`. The log and the backups of agent configs stay; [privacy](privacy.md#deleting-what-deck-stores) says how to remove everything.
- `deck ls` with no daemon running and saved sessions prints `no daemon running; <n> saved sessions will be restored by "deck"` (and starts nothing).

## Limitations

- After `kill -9` of the daemon, child processes that ignore `SIGHUP` (`nohup`, their own `setsid`) keep running, and the restored daemon starts explicit programs again next to them.
- A shell without OSC 7 is only looked at every 5 s: a `cd` followed within seconds by `kill -9` of the daemon is lost.
- Terminals made with `new-terminal --keep` are saved with `keep`. One that had exited is not restored; one that was running is started again and stays after it exits (see [Control API](control-api.md#kept-terminals)).
