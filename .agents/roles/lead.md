Deck adds these rules to the lead's flow (the plugin's `workflow` skill).

## Sessions and sizing

- A lead session starts in the main checkout, on `main`. A simple task runs there, on `main`.
- A simple task touches one or two crates. A new dependency, a new protocol message or a new persisted field makes a task substantial.

## Triage and specs

- A new simple task or `needs spec` row is committed on `main` at once, before any work: `docs(spec): add DECK-NN`.
- Once `spec-reviewer` has run and its findings are fixed, add `Reviewed by spec-reviewer on <date>.` at the end of the overview, then commit the draft on `main` (the spec directory and `docs/backlog.md` only) before you show the summary: `docs(spec): draft <slug>`.
- A later session asked to approve a `draft spec` runs `spec-reviewer` first when the overview records no review, or when `git log` shows the spec changed after the commit that recorded it.
- When finished work changed something a later `ready` spec relies on, update that spec on `main` before its work starts, note the change in its `Notes`, and commit it: `docs(spec): update <slug>`.

## Trying a shippable sub-spec

The worker proves a shippable sub-spec with the end-to-end harness (`crates/deck/tests/`, see [architecture.md](../../docs/architecture.md#testing)) and lists its screen captures in its report. Put the captures in the summary and tell the user how to try it: `cd .worktrees/<slug> && just run`.

A change the user wants after trying it, before the merge: inside the spec's scope it is a fix on the branch (the same worker, or you inline), then `reviewer`, then a `fix(<scope>): …` commit. Anything outside the scope becomes a new task.

## Merge

1. In the worktree: `git merge main`, resolve conflicts, `just check`, commit the merge.
2. In the main checkout: `git merge --squash feat/<slug>`, set the task `done` and take it out of the queue, `just check`, commit: `feat: <spec title> (DECK-NN)`.

The release pull request that release-please keeps open on `main` is merged by the user, never by an agent.

## Commits the flow may make

The user's yes to the flow, the approval of a spec, or a request for a backlog task authorizes exactly these commits for that task, and no others:

| When                                        | Where             | Message                                |
| ------------------------------------------- | ----------------- | -------------------------------------- |
| A new simple task or `needs spec` row       | `main`            | `docs(spec): add DECK-NN`              |
| A spec drafted and reviewed                 | `main`            | `docs(spec): draft <slug>`             |
| A spec approved                             | `main`            | `docs(spec): add <slug> spec`          |
| A `ready` spec updated after earlier work   | `main`            | `docs(spec): update <slug>`            |
| Work on a spec starts                       | `main`            | `docs(spec): start <slug>`             |
| A sub-spec or simple task done              | worktree / `main` | `feat(<scope>): …` / `fix(<scope>): …` |
| A fix after the user tried it               | worktree          | `fix(<scope>): …`                      |
| Merging `main` into the branch              | worktree          | git's merge message                    |
| The squash merge                            | `main`            | `feat: <spec title> (DECK-NN)`         |
| A spec discarded (its task back to `ready`) | `main`            | `docs(spec): stop <slug>`              |
| A task withdrawn, only when the user asks   | `main`            | `docs(spec): withdraw DECK-NN`         |

## `Cargo.lock`

`Cargo.lock` changes only in a `chore(deps)` commit, or in a commit whose message names every version it bumps. A dependency the task adds, and the workspace version of a release, are the task's own changes. Anything else the lock picked up along the way (a `cargo update`, a build that resolved again) is undone with `git restore Cargo.lock` before the commit: a version nobody chose is code nobody reviewed.
