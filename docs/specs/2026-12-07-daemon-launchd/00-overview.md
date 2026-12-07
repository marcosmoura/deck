---
branch: feat/daemon-launchd
backlog: DECK-61
---

# The daemon survives quitting the terminal app on macOS

## Goal

The first `deck` command that finds no daemon starts one: `ensure_daemon`
(`crates/deck/src/control.rs`) runs `deck daemon` through `platform::detach_spawn`
(`crates/deck/src/platform.rs`), a child of the client in a new session (`setsid`), with its
standard streams on `/dev/null` until it holds its lock and points stderr at its log. That keeps
the daemon alive when the terminal hangs up, but on macOS the daemon still counts as one of the
processes the terminal app is responsible for. When that app is quit from the Dock, macOS ends
them with it, and the daemon gets `SIGTERM`.

The user found it on 7 Dec 2026, trying Deck.app (DECK-60): closing Deck's window "quits deck
daemon. It shouldn't and this is a SUPER BIG flaw!!!!" The system log of that day shows it is not
Deck.app's doing:

- 18:31:07.869, before Deck.app existed: the Dock quits a plain Ghostty (`libquit: force quit`,
  then `launchservices:quitsupport killPID` on the app's other processes); the daemon logs
  `shutting down: SIGTERM` at 18:31:07.950.
- 18:32:53.954: the Dock quits another Ghostty; the daemon stops at 18:32:54.080.
- 20:01:16.186: the Dock quits Deck.app; the daemon stops at 20:01:16.216, before Deck's own
  Ghostty instance has quit (20:01:16.279).

Deck.app always quits its Ghostty, so there the daemon always died; in a plain Ghostty it dies
whenever Ghostty is quit from the Dock.

After this spec, on macOS the client starts the daemon as a job of the user's `launchd` session,
not as its own child. The daemon is then responsible for itself, and quitting any terminal app,
from the Dock or otherwise, leaves it and every session running. Linux is unchanged.

## Builds on

- [core-daemon-terminal](../2026-11-22-core-daemon-terminal/00-overview.md): the daemon started
  on demand, its lock, log and paths.
- [persistence](../2026-11-22-persistence/00-overview.md): the daemon's own environment is what
  restored sessions get.
- DECK-60 (`docs/features/macos-app.md`): Deck.app, where the bug always shows.

## Non-goals

- Linux. A systemd user session can end processes at logout too (`KillUserProcesses`); that is
  another task if it ever bites.
- Starting the daemon at login, or keeping it alive after it stops (`KeepAlive`): the daemon
  still starts on demand and `deck kill-server` still stops it for good.
- A LaunchAgent installed in `~/Library/LaunchAgents`: nothing is installed; the job exists only
  in the user's `launchd` session.
- Surviving logout or a restart: that is persistence's job, as today.
- Moving an already running daemon: one started by an older deck stays where it is until it is
  restarted once (`deck kill-server`, then `deck`); a live upgrade keeps it in place.
- Taking `XPC_SERVICE_NAME`, which `launchd` sets for the job, out of the daemon's environment
  and so out of restored sessions: shells in a Ghostty tab already carry Ghostty's own.

## Decisions

Decisions 1 and 8 come from the user on 7 Dec 2026 (start the daemon through `launchd`, as
proposed; accept the move of privacy permissions, with the spec). The others are the lead's (lead) and stay open to change;
decisions 2 to 7 were tightened after the spec review of 7 Dec 2026.

1. **launchd starts the daemon on macOS.** The client submits a one-shot job to the user's GUI
   `launchd` domain (`/bin/launchctl bootstrap gui/<uid> <plist>`) that runs `<deck> daemon`,
   instead of spawning it. A job is its own responsible process, so the Dock's quit of a terminal
   app no longer reaches it.
2. **The job is a temporary property list, deleted at once.** (lead) The client writes the job's
   plist, mode `0600`, in the runtime directory (`0700`), runs `launchctl bootstrap`, and deletes
   the file whether that worked or not. Its keys:
   - `Label` (decision 3) and `ProgramArguments` (`<deck>`, `daemon`);
   - `EnvironmentVariables`: the client's whole environment except `XPC_SERVICE_NAME` and
     `XPC_FLAGS`, which belong to the app the client runs in. The daemon must have the rest: its
     paths come from `TMPDIR`, `DECK_HOME` and the XDG variables, and restored sessions get it;
   - `WorkingDirectory`: `/`. The daemon reads nothing relative to its own directory (a client
     sends its directory when it connects), and a job whose directory is under `~/Documents`,
     `~/Desktop` or `~/Downloads` can be refused by macOS before it runs (changed after the
     review of sub-spec 01; it was the client's directory);
   - `Umask` and `SoftResourceLimits`/`HardResourceLimits` with `NumberOfFiles`: the client's own
     values, so the daemon and every shell it starts keep the limits and the umask a terminal tab
     has (a `launchd` job would otherwise get `launchd`'s, such as 256 open files);
   - `RunAtLoad` true, `KeepAlive` false, `ProcessType` `Interactive` (the daemon serves the
     user's typing and must not be throttled like a background job), `AbandonProcessGroup` true;
   - `StandardInPath`, `StandardOutPath` and `StandardErrorPath` `/dev/null`, as today.
3. **One label per attempt; only dead clients' jobs are cleared.** (lead) The label is
   `io.github.marcosmoura.deck.daemon.<h>.<n>.<a>`: `<h>` the 32-bit FNV-1a hash of the socket
   path's bytes in 8 lowercase hex digits (one daemon per socket, so `just run`'s daemon and the
   user's never share one; no new dependency), `<n>` the client's process id, `<a>` the attempt
   number within one `ensure_daemon`. A one-shot job stays loaded after its process ends. Before
   it submits a job, the client removes (`launchctl remove`) the jobs of the same `<h>` that show
   no PID in `launchctl list` and whose `<n>` is not a living process, or is the client itself. A
   job another living client just submitted is never touched, and a running daemon never is.
4. **The rest of `ensure_daemon` stays, per attempt.** (lead) Waiting out a handoff, the start
   timeout, the retries and the message for a state file written by a newer deck keep working.
   Each attempt remembers how it started: a `launchd` attempt is gone when `launchctl list
   <label>` has shown a PID and no longer does, or shows none 1 second after the bootstrap; a
   `detach_spawn` attempt is gone when its flag says so, as today. A `launchd` attempt that is
   gone without ever having shown a PID (`launchd` took the job but could not run it) makes the
   next attempt use `detach_spawn` (added after the review of sub-spec 01). So does a client
   whose `DECK_HOME`, `XDG_RUNTIME_DIR`, `XDG_STATE_HOME`, `XDG_CONFIG_HOME`, `TMPDIR` or `HOME`
   holds a relative path, which would mean another place from the job's directory `/`.
5. **Fallback to today's start.** (lead) When `/bin/launchctl` cannot run or `bootstrap` fails
   (no GUI session, such as a login over `ssh` only), that attempt starts the daemon with
   `detach_spawn`. Outside a GUI session no app can be quit from under it.
6. **The daemon says how it was started, and `kill-server` clears its job.** (lead) Once it holds
   its lock and its log, the daemon writes `started by launchd as <label>` when its parent is
   process 1 (`launchd`; a `detach_spawn` child's parent is the waiting client) and
   `XPC_SERVICE_NAME` names a deck job, `started by launchd` when only the parent says so, and
   `started by deck` otherwise. `deck kill-server`, once the lock is released, removes the jobs of
   its socket that show no PID, so the job and the environment it holds do not stay in `launchd`.
7. **Test seams keep tests off `launchd`.** (lead) The end-to-end harness sets
   `DECK_TEST_NO_LAUNCHD=1`, and with it the client uses `detach_spawn`, so tests never add jobs
   to the developer's `launchd` session and keep `DECK_TEST_PARENT_PID`'s clean-up. A hidden
   `DECK_TEST_LAUNCHCTL` names another program to run instead of `/bin/launchctl`, so a test can
   give a fake one. Both are test seams, not settings, like `DECK_TEST_NO_USAGE`.
8. **Privacy permissions move from the terminal app to deck.** A process
   that macOS no longer counts as the terminal app's also stops using that app's privacy
   permissions. Today a program in a deck terminal reads `~/Documents`, reaches the local
   network or drives another app with Ghostty's permissions, because Ghostty is responsible for
   the daemon. After this spec `deck` is: macOS asks again, once, naming `deck`, for what each
   program reaches (Documents, Desktop, Downloads, the local network, Automation), or the user
   grants `deck` Full Disk Access in System Settings. A `deck` built on this Mac (signed ad hoc)
   can be asked again after each `just install`, since macOS tells builds apart by their
   signature. Any way of keeping the daemon alive when the app quits has this effect: it is what
   "not the app's process" means to macOS. Accepted by the user and documented. Keeping the
   daemon the app's and ignoring the Dock's `SIGTERM` was rejected: it would ignore logout too and
   break the save, and the Dock may follow up with `SIGKILL`.

## Sub-specs

| Sub-spec                  | Type      | Crate | Summary                                                  | Depends | Status |
| ------------------------- | --------- | ----- | -------------------------------------------------------- | ------- | ------ |
| [01](01-launchd-start.md) | shippable | deck  | Start the daemon as a `launchd` job on macOS, with tests | —       | done   |

## Affected docs

- `docs/architecture.md`: the process model's "One daemon per user" line (how the daemon is
  started on macOS and on Linux, and its standard streams, which today wrongly say "stdio to the
  log file"), `platform.rs`'s list in "Platform modules" (the new `libc` calls), and a dated row
  in the decision log.
- `docs/features/sessions.md`: "The first `deck` command starts the daemon" gains that on macOS
  it runs as a job of the user's `launchd` session and survives quitting the terminal app; a
  daemon started by an older deck needs one restart; the list of log lines gains `started by …`.
- `docs/features/privacy.md`: the daemon's environment is written for an instant to a `0600`
  file in the runtime directory (and stays there only if the client dies in between), and
  `launchd` holds it in the job while the daemon runs (`launchctl print` shows it to the same
  user, as `ps -E` shows a process's), until `deck kill-server` or the next start removes the
  finished job; privacy permissions are asked for `deck`, not the terminal app (decision 8).
- `docs/features/macos-app.md`: the sessions keep running when Deck.app quits, whatever the way;
  the permissions of decision 8.
- `docs/backlog.md`: DECK-61 to `draft spec`, then on with the workflow.

Reviewed by spec-reviewer on 7 Dec 2026.
