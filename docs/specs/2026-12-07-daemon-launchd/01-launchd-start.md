---
type: shippable
status: done
---

# 01 — Start the daemon as a launchd job on macOS

## Scope

On macOS, the first `deck` command that finds no daemon submits it to the user's `launchd`
session instead of spawning it, so quitting the terminal app, from the Dock or with Cmd-Q, no
longer stops the daemon. The user tries it by stopping the running daemon once
(`deck kill-server`), running `deck` in Ghostty (or Deck.app), detaching, quitting the app from
the Dock and opening it again: the sessions are still there and `daemon.log` has no
`shutting down: SIGTERM`.

Crate: `deck` only. Files to start from: `crates/deck/src/control.rs` (`ensure_daemon`,
`kill-server`), `crates/deck/src/platform.rs` (`detach_spawn`, and the new `libc` calls),
`crates/deck/src/daemon_cmd.rs` (the start-up log line), `crates/deck/tests/support/mod.rs` (the
harness's environment). The launchd code goes in a new module, `crates/deck/src/launchd.rs`, with
no `unsafe` (`launchctl` is run as a command).

## Requirements

1. On macOS, unless `DECK_TEST_NO_LAUNCHD` is set to a non-empty value, each attempt of
   `ensure_daemon` starts the daemon through `launchd` (overview decisions 1 to 4):
   1. Computes `<h>`: the 32-bit FNV-1a hash of the socket path's bytes, as 8 lowercase hex
      digits, implemented in the module (no new dependency); the label is
      `io.github.marcosmoura.deck.daemon.<h>.<pid>.<attempt>`.
   2. Clears finished jobs (decision 3): from `launchctl list` (its first line is the
      `PID Status Label` header; then one job per line, PID `-` when not running), every label
      with this `<h>` that has no PID and whose `<pid>` is not a living process
      (`platform::process_exists`) or is this client's, is removed with `launchctl remove
      <label>`. Errors are ignored.
   3. Writes the plist to `<runtime dir>/launchd-<pid>-<attempt>.plist`, mode `0600`, with
      `O_EXCL`; a file already there (left by a dead client whose pid came back) is deleted
      first. The keys are decision 2's. The client's umask and its open-file limits (soft and
      hard) are read through new functions in `platform.rs` (`umask` set and restored at once,
      `getrlimit(RLIMIT_NOFILE)`), each `unsafe` block with its `// SAFETY:` comment; an
      infinite hard limit is left out of `HardResourceLimits`. The XML escapes `&`, `<`, `>`,
      `"` and `'` in every string; environment entries whose name or value is not valid UTF-8,
      or holds a character XML 1.0 cannot carry (control characters other than tab, newline and
      carriage return), are left out, and so are `XPC_SERVICE_NAME` and `XPC_FLAGS`.
   4. Runs `launchctl bootstrap gui/<euid> <plist>`, then deletes the plist whatever the result.
   5. On success, the attempt is tracked as decision 4 says, and `ensure_daemon` waits for the
      daemon as today.
   6. On failure (`launchctl` cannot run, or exits non-zero), the attempt starts the daemon with
      `detach_spawn` (decision 5), tracked by its flag.
2. `launchctl` is `/bin/launchctl`, or the program `DECK_TEST_LAUNCHCTL` names when it is set
   (decision 7). All its runs go through one function.
3. Elsewhere (Linux, or with `DECK_TEST_NO_LAUNCHD`), `ensure_daemon` is unchanged.
4. `deck daemon`, once it holds its lock and its log, writes one line (decision 6):
   `started by launchd as <label>`, `started by launchd` or `started by deck`. Whether the parent
   is process 1 is read with `std::os::unix::process::parent_id()`.
5. `deck kill-server`, on macOS, once the lock is released, removes the jobs of its socket's
   `<h>` that show no PID (decision 6). Errors are ignored; with `DECK_TEST_NO_LAUNCHD` it does
   nothing.
6. A live upgrade (`deck upgrade`) keeps working: the new image runs in the same process, so it
   stays in the job; nothing in the upgrade path changes.
7. The end-to-end harness (`crates/deck/tests/support/mod.rs`) sets `DECK_TEST_NO_LAUNCHD=1` for
   every `deck` it runs, except the test of requirement 1.6's fallback below.

## Acceptance criteria

- [ ] On the user's Mac, after `just install` and `deck kill-server`: `deck` started in a plain
      Ghostty, then Ghostty quit from the Dock, leaves the daemon running (`deck ls` in a new
      Ghostty lists the sessions; `daemon.log` has `started by launchd as …` and no
      `shutting down: SIGTERM`).
- [ ] The same with Deck.app (`just app`): closing its window, and quitting it from the Dock,
      leave the daemon and its sessions running.
- [ ] After `deck kill-server`, `deck` started from a shell whose directory is `~/Documents`
      starts the daemon (through `launchd`, or through the fallback when macOS refuses the job).
- [ ] In a deck shell, `ulimit -n`, `ulimit -Hn` and `umask` print what they print in a Ghostty
      tab.
- [ ] In a deck shell, `ls ~/Documents ~/Desktop ~/Downloads` works, after at most one macOS
      prompt naming `deck` per folder (or with `deck` given Full Disk Access), and a host on the
      local network answers (decision 8). The user says whether macOS showed a "Background Items
      Added" notice when the daemon started.
- [ ] `deck kill-server` stops the daemon and removes its job: afterwards
      `launchctl list | grep io.github.marcosmoura.deck.daemon` prints nothing for it; the next
      `deck` starts a new daemon.
- [ ] `deck upgrade` hands over as before.
- [x] No plist is left in the runtime directory after a start, successful or not.
- [x] `just check` passes; no test creates a real `launchd` job.
- [x] Docs updated (overview's Affected docs).

## Tests

- Unit tests in `crates/deck/src/launchd.rs`, on every platform (the pure parts are not
  `cfg`-gated): `<h>` for a socket path (stable, 8 hex digits, different paths give different
  values) and the label; the plist text for a given program, label, environment, directory,
  umask and limits (decision 2's keys, escaping of `&<>"'`, left-out entries, no
  `HardResourceLimits` for an infinite limit); the parsing of `launchctl list` (header skipped;
  the labels to clear for a given `<h>`, own pid and set of living pids, with running jobs, living
  clients' jobs and other labels kept out); the parsing of `launchctl list <label>` into "PID or
  none".
- The bootstrap path, with the program of requirement 2 pointed at a script in a temp directory
  that records its arguments and answers as told: success (the arguments, the plist removed
  afterwards) and failure (the fallback runs).
- `crates/deck/tests/` (macOS only): one end-to-end test that starts `deck` with
  `DECK_TEST_NO_LAUNCHD` unset and `DECK_TEST_LAUNCHCTL` pointing at a fake that always exits 1,
  and checks the session attaches (the fallback started the daemon) and no plist is left. No test
  runs the real `launchctl`.
- The real proof is the user's check on their Mac (the first four acceptance criteria): the agent
  cannot quit apps from the Dock.

## Notes

- Committed on 7 Dec 2026 with the criteria the agent can check ticked; the unticked ones are
  the user's checks on their Mac. The user had the branch merged on 8 Dec 2026 to try it with
  the rest of `main`; the checks are made there.

- Evidence for the cause is in the overview's Goal (system log of 7 Dec 2026). If the user's
  check, with a daemon started after `deck kill-server`, shows the daemon still stopped when the
  app is quit, or the permission prompts of decision 8 do not settle after one answer, stop and
  report before going further: the design must change.
- `launchctl bootstrap` into `gui/<uid>` needs a GUI login; over `ssh` alone it fails, which is
  the fallback's case, and `launchctl list` there does not show the GUI domain's jobs.
