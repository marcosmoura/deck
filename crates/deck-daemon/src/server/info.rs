//! What the agents report about their sessions (`Request::AgentInfo`) and the branch of the
//! repository each agent's terminal is in. Both live beside the terminal's agent state
//! (`AgentRt`) and reach the session's clients as `ServerMsg::AgentInfo`, apart from the view
//! and at most once per [`INFO_INTERVAL`] per terminal. Neither is saved, handed over or
//! logged.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use deck_core::action::ActionError;
use deck_core::agent_info::{Change, Meter, Update, UsageSource};
use deck_core::agents::AgentKind;
use deck_core::git_head;
use deck_core::layout;
use deck_core::model::{Session, SessionId, Terminal, TerminalId};
use deck_core::protocol::{Response, ServerMsg};

use super::{Shared, State};
use crate::clock::{Fire, Poke};
use crate::lock;
use crate::queue::Queue;
use crate::terminal::TermHandle;

/// A terminal's `ServerMsg::AgentInfo` is sent at most this often, with a last one after a
/// burst: hooks report after every tool call, several a second.
pub(crate) const INFO_INTERVAL: Duration = Duration::from_millis(250);
/// How many directories the branch read walks up from a terminal's directory.
const WALK_MAX: usize = 64;
/// How much of a `HEAD` or `.git` file is read.
const HEAD_MAX: u64 = 4096;

pub(super) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

pub(super) fn terminal_ref(session: &Session, id: TerminalId) -> Option<&Terminal> {
    session
        .projects
        .iter()
        .flat_map(|p| &p.panels)
        .flat_map(|p| &p.terminals)
        .find(|t| t.id == id)
}

/// The directory of a terminal that has an agent state: its live one, else the one it
/// started in.
fn agent_dir(st: &State, h: &TermHandle) -> Option<PathBuf> {
    let terminal = terminal_ref(&st.session(h.session)?.model, h.id)?;
    terminal.agent.as_ref()?;
    terminal
        .cwd
        .clone()
        .or_else(|| Some(terminal.launch.cwd.clone()))
        .filter(|dir| !dir.as_os_str().is_empty())
}

/// The branch of the repository `cwd` is in: the first `.git` at or above it (a directory,
/// or a file that points to one), then its `HEAD`. `None` outside a repository and for
/// anything that cannot be read.
fn branch_of(cwd: &Path) -> Option<String> {
    for dir in cwd.ancestors().take(WALK_MAX) {
        let dot_git = dir.join(".git");
        let Ok(meta) = std::fs::metadata(&dot_git) else {
            continue;
        };
        let git_dir = if meta.is_dir() {
            dot_git
        } else if meta.is_file() {
            // A path that is not absolute is relative to the directory of the file.
            dir.join(git_head::gitdir_of(&read_start(&dot_git)?)?)
        } else {
            return None;
        };
        let head = git_dir.join("HEAD");
        if !std::fs::metadata(&head).is_ok_and(|m| m.is_file()) {
            return None;
        }
        return git_head::head(&read_start(&head)?).map(|h| h.label());
    }
    None
}

/// The first [`HEAD_MAX`] bytes of a regular file, as text.
fn read_start(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(HEAD_MAX)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn info_msg(h: &TermHandle) -> ServerMsg {
    let rt = lock(&h.agent_rt);
    ServerMsg::AgentInfo {
        terminal_id: h.id,
        info: rt.info.clone().map(Box::new),
        branch: rt.branch.clone(),
    }
}

/// Queues a terminal's info and branch for its session's clients.
fn send_info(st: &State, h: &TermHandle) {
    // A terminal that left its session has nobody to tell.
    if !st
        .session(h.session)
        .is_some_and(|s| s.terminals.contains_key(&h.id))
    {
        return;
    }
    let msg = info_msg(h);
    for (_, client) in st.clients_of(h.session) {
        client.queue.push_info(msg.clone());
    }
}

/// Queues the info and branch of every terminal of a session that has one, for a client
/// that just got the session's view.
pub(super) fn push_infos(st: &State, sid: SessionId, queue: &Queue) {
    let Some(sess) = st.session(sid) else {
        return;
    };
    let mut handles: Vec<&Arc<TermHandle>> = sess.terminals.values().collect();
    handles.sort_by_key(|h| h.id);
    for h in handles {
        let known = {
            let rt = lock(&h.agent_rt);
            rt.info.is_some() || rt.branch.is_some()
        };
        if known {
            queue.push_info(info_msg(h));
        }
    }
}

/// The longest subagent id written for a plugin to open.
const OPEN_ID_MAX: usize = 128;
/// What `open/<terminal>` holds to send deck's OpenCode plugin back to the main session: no
/// session id starts with `@`.
const OPEN_MAIN: &str = "@main";

/// Creates `open/` (`0700`) when it is missing, and makes it `0700` when it is not.
fn make_open_dir(dir: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

/// Writes `id` to `<dir>/<terminal>` through a temp file of its own and a rename, so a reader
/// never sees a partial file: the directory `0700` (created when missing), the file `0600`.
/// The temp name (`.<terminal>.<pid>-<n>.tmp`) is new for each write, so two clicks at once
/// never share one.
fn write_open(dir: &Path, terminal: TerminalId, id: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    make_open_dir(dir)?;
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{}.{}-{n}.tmp", terminal.0, std::process::id()));
    let written = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .and_then(|mut file| file.write_all(id.as_bytes()))
        .and_then(|()| std::fs::rename(&tmp, dir.join(terminal.0.to_string())));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

impl Shared {
    /// `<run dir>/open/`: where the daemon asks an agent's plugin to show a subagent. The run
    /// dir is the socket's directory.
    pub(crate) fn open_dir(&self) -> Option<PathBuf> {
        Some(self.paths.socket.parent()?.join("open"))
    }

    /// At the daemon's start (a fresh one or a handoff): creates `open/` (`0700`), so a plugin
    /// finds it when it sets up, and removes every file in it.
    pub(crate) fn empty_open_dir(&self) {
        let Some(dir) = self.open_dir() else {
            return;
        };
        if let Err(e) = make_open_dir(&dir) {
            tracing::warn!("cannot create {}: {e}", dir.display());
            return;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }

    /// Removes a terminal's `open/` file, when it closes. Called under the state lock, so the
    /// unlink runs on a blocking thread of its own.
    pub(super) fn forget_open(&self, terminal: TerminalId) {
        if let Some(dir) = self.open_dir() {
            let file = dir.join(terminal.0.to_string());
            self.handle.spawn_blocking(move || {
                let _ = std::fs::remove_file(file);
            });
        }
    }

    /// `Action::OpenSubagent`: for a hooked OpenCode terminal of the client's session whose
    /// info lists `id` as a subagent, writes `id` to `open/<terminal>` for deck's plugin, on a
    /// blocking thread and outside the state lock. A terminal that closed meanwhile has its
    /// file removed again. Anything else is refused, changes nothing and is logged with the
    /// terminal id only.
    pub(super) async fn open_subagent(
        self: &Arc<Self>,
        sid: SessionId,
        terminal: TerminalId,
        id: String,
    ) {
        let refuse =
            |why: &str| tracing::info!(terminal = %terminal, "open subagent refused: {why}");
        let handle = {
            let st = self.st();
            let Some(sess) = st.session(sid) else {
                return refuse("no session");
            };
            let Some(handle) = sess.terminals.get(&terminal).cloned() else {
                return refuse("no such terminal in the session");
            };
            let kind = terminal_ref(&sess.model, terminal)
                .and_then(|t| t.agent.as_ref())
                .map(|a| a.kind);
            match kind {
                Some(kind) => (handle, kind),
                None => return refuse("no agent"),
            }
        };
        let (handle, kind) = handle;
        let listed = {
            let rt = lock(&handle.agent_rt);
            rt.hooked
                && rt
                    .info
                    .as_ref()
                    .and_then(|i| i.subagents.as_ref())
                    .is_some_and(|list| list.iter().any(|s| s.id == id))
        };
        if !listed || id.len() > OPEN_ID_MAX || id.contains(['\n', '\r']) || id.is_empty() {
            return refuse("not a listed subagent of a hooked agent");
        }
        // Claude Code and Antigravity have no plugin in their TUI: deck types into them
        // (DECK-59 sub-spec 10).
        if let Some(agent) = deck_core::open_subagent::Agent::of(kind) {
            return self.open_by_keys(handle, agent, &id);
        }
        self.write_open_request(terminal, id).await;
    }

    /// `Action::ShowMainAgent`: for a hooked terminal of the client's session whose agent
    /// shows a subagent (`AgentInfo.shown`), back to the main conversation: `@main` in
    /// `open/<terminal>` for deck's OpenCode plugin, keys for Claude Code and Antigravity
    /// (`open_keys`). Anything else is refused, changes nothing and is logged with the
    /// terminal id only.
    pub(super) async fn show_main(self: &Arc<Self>, sid: SessionId, terminal: TerminalId) {
        let refuse =
            |why: &str| tracing::info!(terminal = %terminal, "back to main refused: {why}");
        let (handle, kind) = {
            let st = self.st();
            let Some(sess) = st.session(sid) else {
                return refuse("no session");
            };
            let Some(handle) = sess.terminals.get(&terminal).cloned() else {
                return refuse("no such terminal in the session");
            };
            let Some(kind) = terminal_ref(&sess.model, terminal)
                .and_then(|t| t.agent.as_ref())
                .map(|a| a.kind)
            else {
                return refuse("no agent");
            };
            (handle, kind)
        };
        let shown = {
            let rt = lock(&handle.agent_rt);
            rt.hooked && rt.info.as_ref().is_some_and(|i| i.shown.is_some())
        };
        if !shown {
            return refuse("no subagent shown by a hooked agent");
        }
        match deck_core::open_subagent::Agent::of(kind) {
            Some(agent) => self.back_by_keys(handle, agent),
            None => {
                self.write_open_request(terminal, OPEN_MAIN.to_string())
                    .await
            }
        }
    }

    /// `Action::SetAgentSidebarWidth`: the one width every agent column is drawn at, dragged
    /// on `terminal`'s column, clamped to that terminal's bounds (`layout::agent_width_bounds`
    /// in the active panel of the client's session). Stored, saved, every session's agent
    /// PTYs sized again, the views sent. A terminal with no room for a column changes nothing.
    pub(super) fn set_agent_width(
        self: &Arc<Self>,
        sid: SessionId,
        terminal: TerminalId,
        width: u16,
    ) -> Result<(), ActionError> {
        let gaps = self.gaps();
        let mut st = self.st();
        let sess = st.session(sid).ok_or(ActionError::NotAttached)?;
        if terminal_ref(&sess.model, terminal).is_none() {
            return Err(ActionError::NoSuchTerminal(terminal));
        }
        let Some(panel) = sess.active_panel_model() else {
            return Ok(());
        };
        let Some(i) = panel.terminals.iter().position(|t| t.id == terminal) else {
            return Ok(());
        };
        let (cols, rows) = sess.viewport.unwrap_or(super::DEFAULT_VIEWPORT);
        let area = layout::Rect::new(0, 0, cols, rows);
        let n = panel.terminals.len();
        let rects = layout::panel_rects(area, n, &panel.ratios, gaps);
        let Some((low, high)) = rects
            .get(i)
            .and_then(|r| layout::agent_width_bounds(*r, n, area, gaps))
        else {
            return Ok(());
        };
        let width = width.clamp(low, high);
        if st.agent_sidebar_width == Some(width) {
            return Ok(());
        }
        st.agent_sidebar_width = Some(width);
        self.mark_dirty(&mut st);
        let sessions: Vec<SessionId> = st.sessions.iter().map(|s| s.model.id).collect();
        for sid in sessions {
            let changed = self.apply_sizes(&st, sid);
            st.push_view(sid);
            let shots = st.full_shots(sid, Some(&changed));
            st.push_live(sid, &shots);
        }
        Ok(())
    }

    /// Writes `text` to `open/<terminal>` for deck's OpenCode plugin, on a blocking thread
    /// and outside the state lock; a terminal that closed meanwhile has the file removed.
    async fn write_open_request(&self, terminal: TerminalId, id: String) {
        let Some(dir) = self.open_dir() else {
            return tracing::info!(terminal = %terminal, "open request refused: no run directory");
        };
        let file = dir.join(terminal.0.to_string());
        let written = tokio::task::spawn_blocking(move || write_open(&dir, terminal, &id)).await;
        match written {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                tracing::warn!(terminal = %terminal, "cannot write the open request: {e}");
                return;
            }
            Err(_) => return,
        }
        // A terminal that closed while the file was written: its `forget_open` may have run
        // before the rename, so the file is removed here.
        let alive = self
            .st()
            .sessions
            .iter()
            .any(|s| s.terminals.contains_key(&terminal));
        if !alive {
            let _ = tokio::task::spawn_blocking(move || std::fs::remove_file(file)).await;
        }
    }

    /// An agent's report about its session, for a terminal whose agent state is of `kind`.
    pub fn agent_info(
        self: &Arc<Self>,
        terminal: TerminalId,
        kind: AgentKind,
        session_id: Option<&str>,
        update: Update,
    ) -> Response {
        let mut st = self.st();
        if st.shutting_down || st.upgrading {
            return Response::Ok;
        }
        let Some(handle) = st
            .sessions
            .iter()
            .find_map(|s| s.terminals.get(&terminal).cloned())
        else {
            return Response::Error(format!("no terminal {terminal}"));
        };
        // A report that arrives after the terminal exited changes nothing (hooks race exits).
        if handle.has_exited() {
            return Response::Ok;
        }
        let agent = st
            .session(handle.session)
            .and_then(|s| terminal_ref(&s.model, terminal))
            .and_then(|t| t.agent.as_ref())
            .filter(|a| a.kind == kind);
        let Some(agent) = agent else {
            return Response::Error(format!("no {} agent in terminal {terminal}", kind.name()));
        };
        // Another conversation's report, such as a subagent's own hooks.
        if let (Some(about), Some(stored)) = (session_id, agent.session_id.as_deref())
            && about != stored
        {
            return Response::Ok;
        }
        // The usage limits come only from the daemon's own usage commands.
        let mut update = update.without_meters();
        // A title equal to the command a driver typed to open a subagent is not one.
        {
            let rt = lock(&handle.agent_rt);
            let now = self.clock.now();
            update.changes.retain(
                |c| !matches!(c, Change::Title(Some(title)) if rt.typed_command(title, now)),
            );
        }
        tracing::debug!(
            terminal = %terminal,
            changes = update.changes.len(),
            "agent info"
        );
        let sid = handle.session;
        let now_ms = unix_ms();
        // Only here, past the checks: a refused or dropped report never makes a terminal
        // hooked.
        // The usage source is compared before and after the whole update, never change by
        // change: OpenCode's reducer clears the provider before it sets it again.
        let (changed, hooked, had_info, source) = {
            let mut rt = lock(&handle.agent_rt);
            let before = (
                rt.hooked,
                rt.info.is_some(),
                rt.info.as_ref().and_then(|i| i.usage_source(kind)),
            );
            let changed = rt.apply_info(kind, &update, now_ms);
            let after = rt.info.as_ref().and_then(|i| i.usage_source(kind));
            (changed, before.0, before.1, (before.2, after))
        };
        // As for a terminal a hook event made hooked (`Shared::agent_event`).
        let _ = self.usage_after_info(&st, &handle, !hooked || !had_info, source, now_ms);
        let limits = std::mem::take(&mut lock(&handle.agent_rt).info_dirty);
        if changed || limits {
            self.push_info(&mut st, &handle);
        }
        if !hooked {
            // The first report of a state no hook event came for: the view says `hooked`, and
            // the agent column takes its columns.
            self.agents_changed(&mut st, sid);
        }
        Response::Ok
    }

    /// What an update of a terminal's info does to its usage limits. `fresh`: the terminal
    /// just became hooked or got its info; `(from, to)`: its usage source before and after the
    /// whole update. A terminal that leaves a source loses that source's limits; one that
    /// comes to a source (or is fresh on one) gets the source's last answer at once, and a
    /// run. Its clients learn of it through `info_dirty`. True when it asked for a run.
    pub(super) fn usage_after_info(
        self: &Arc<Self>,
        st: &State,
        handle: &Arc<TermHandle>,
        fresh: bool,
        (from, to): (Option<UsageSource>, Option<UsageSource>),
        now_ms: u64,
    ) -> bool {
        let moved = from != to;
        if moved && from.is_some() {
            let update = Update {
                changes: vec![Change::Meters(None)],
            };
            let mut rt = lock(&handle.agent_rt);
            if let Some(info) = &mut rt.info
                && info.apply(&update, now_ms)
            {
                rt.info_dirty = true;
            }
        }
        let Some(to) = to else {
            return false;
        };
        let Some(sess) = st.session(handle.session) else {
            return false;
        };
        if fresh || moved {
            self.usage_for_new_info(to, handle, now_ms);
            let why = if moved { "source" } else { "hooked" };
            self.request_usage(to, &sess.env, why);
            return true;
        }
        // A terminal on a source with no limits and none known for that source (an answer
        // never came, or the daemon was upgraded or restarted since): its report asks for a
        // run, at most once a minute per source while no answer is known.
        let missing = lock(&handle.agent_rt)
            .info
            .as_ref()
            .is_some_and(|i| i.meters.is_none());
        if missing && self.usage_missing_due(to) {
            self.request_usage(to, &sess.env, "no meters");
            return true;
        }
        false
    }

    /// Sets the usage limits of every terminal that has an info whose usage source
    /// (`AgentInfo::usage_source`) is `source`: the limits belong to the account the source's
    /// command sees, so one answer serves them all.
    pub(crate) fn apply_meters(self: &Arc<Self>, source: UsageSource, meters: Option<Vec<Meter>>) {
        let update = Update {
            changes: vec![Change::Meters(meters)],
        };
        let mut st = self.st();
        let targets: Vec<(Arc<TermHandle>, AgentKind)> = st
            .sessions
            .iter()
            .flat_map(|s| {
                s.terminals.values().filter_map(|h| {
                    let kind = terminal_ref(&s.model, h.id)
                        .and_then(|t| t.agent.as_ref())
                        .map(|a| a.kind)?;
                    Some((Arc::clone(h), kind))
                })
            })
            .collect();
        let now_ms = unix_ms();
        for (h, kind) in targets {
            let changed = lock(&h.agent_rt)
                .info
                .as_mut()
                .filter(|info| info.usage_source(kind) == Some(source))
                .is_some_and(|info| info.apply(&update, now_ms));
            if changed {
                self.push_info(&mut st, &h);
            }
        }
    }

    /// Tells the session's clients about a terminal's info and branch when the agent state
    /// machine changed them.
    pub(super) fn flush_info(self: &Arc<Self>, st: &mut State, h: &Arc<TermHandle>) {
        if std::mem::take(&mut lock(&h.agent_rt).info_dirty) {
            self.push_info(st, h);
        }
    }

    /// Sends a terminal's info and branch to its session's clients: at most one message per
    /// [`INFO_INTERVAL`], and a last one after a burst.
    pub(super) fn push_info(self: &Arc<Self>, st: &mut State, h: &Arc<TermHandle>) {
        let poke = lock(&h.info_throttle).poke(self.clock.now());
        match poke {
            Poke::Now => send_info(st, h),
            Poke::Wait(wait) => {
                let (shared, h) = (Arc::clone(self), Arc::clone(h));
                self.handle.spawn(async move {
                    let mut wait = wait;
                    loop {
                        tokio::time::sleep(wait).await;
                        let st = shared.st();
                        let fire = lock(&h.info_throttle).fire(shared.clock.now());
                        match fire {
                            Fire::Due => {
                                send_info(&st, &h);
                                return;
                            }
                            // The injected clock decides when the interval has passed.
                            Fire::Wait(d) => wait = d.max(Duration::from_millis(5)),
                            Fire::Idle => return,
                        }
                    }
                });
            }
            Poke::Covered => {}
        }
    }

    /// Every terminal, for a branch read of the ones that have an agent state.
    pub(super) fn all_terminals(st: &State) -> Vec<Arc<TermHandle>> {
        st.sessions
            .iter()
            .flat_map(|s| s.terminals.values().cloned())
            .collect()
    }

    /// Reads the branch of each of `handles` that has an agent state, off the async workers,
    /// and tells the clients about the ones that changed. Errors are not logged: a directory
    /// that cannot be read is in no repository. Each terminal has its own blocking job and at
    /// most one at a time ([`BranchRead`]): a terminal whose read still runs is skipped, and
    /// the 5 s tick reads it again once that one returned.
    pub(super) fn read_branches(self: &Arc<Self>, st: &State, handles: Vec<Arc<TermHandle>>) {
        for h in handles {
            let Some(dir) = agent_dir(st, &h) else {
                continue;
            };
            let Some(reading) = Reading::begin(&h) else {
                continue;
            };
            let shared = Arc::clone(self);
            self.handle.spawn(async move {
                let job = {
                    let dir = dir.clone();
                    tokio::task::spawn_blocking(move || {
                        // Dropped when the read returns, whatever it found, and when the
                        // job never runs.
                        let _reading = reading;
                        branch_of(&dir)
                    })
                };
                let Ok(branch) = job.await else {
                    return;
                };
                let mut st = shared.st();
                if st.shutting_down {
                    return;
                }
                // The agent left or the terminal moved while the files were read: the read
                // that follows that change tells.
                if agent_dir(&st, &h).as_ref() != Some(&dir) {
                    return;
                }
                let changed = {
                    let mut rt = lock(&h.agent_rt);
                    let changed = rt.branch != branch;
                    rt.branch = branch;
                    changed
                };
                if changed {
                    shared.push_info(&mut st, &h);
                }
            });
        }
    }
}

/// Whether a branch read of a terminal runs. A read of a directory that hangs (a dead network
/// mount) never returns: without this, every tick would park one more thread of the blocking
/// pool on it. With it, such a terminal holds one thread and is skipped until it comes back.
#[derive(Debug, Default)]
pub(crate) struct BranchRead(AtomicBool);

impl BranchRead {
    /// Claims the terminal's read; false while one runs.
    fn begin(&self) -> bool {
        !self.0.swap(true, Ordering::AcqRel)
    }

    /// The read returned.
    fn end(&self) {
        self.0.store(false, Ordering::Release);
    }
}

/// A terminal's branch read that runs; dropping it lets the next one start.
#[derive(Debug)]
struct Reading(Arc<TermHandle>);

impl Reading {
    /// `None` while another read of the terminal runs.
    fn begin(h: &Arc<TermHandle>) -> Option<Self> {
        h.branch_read.begin().then(|| Self(Arc::clone(h)))
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.0.branch_read.end();
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::fs;

    use deck_core::action::Action;
    use deck_core::agent_info::AgentInfo;
    use deck_core::agents::{Activity, AgentStatus};
    use deck_core::config::Config;

    use super::*;
    use crate::agents::Event;
    use crate::handoff::Inherited;

    fn repo(head: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/HEAD"), head).unwrap();
        dir
    }

    #[test]
    fn the_branch_is_read_from_the_repository_above_a_directory() {
        let dir = repo("ref: refs/heads/main\n");
        assert_eq!(branch_of(dir.path()).as_deref(), Some("main"));
        let deep = dir.path().join("a/b/c");
        fs::create_dir_all(&deep).unwrap();
        assert_eq!(branch_of(&deep).as_deref(), Some("main"));
        // A directory that is gone still has the repository above it.
        assert_eq!(branch_of(&deep.join("gone")).as_deref(), Some("main"));
        fs::write(dir.path().join(".git/HEAD"), "f".repeat(40)).unwrap();
        assert_eq!(branch_of(&deep).as_deref(), Some("@fffffff"));
        // Junk, a missing `HEAD` and no repository at all are no branch.
        fs::write(dir.path().join(".git/HEAD"), "nonsense\n").unwrap();
        assert_eq!(branch_of(&deep), None);
        fs::remove_file(dir.path().join(".git/HEAD")).unwrap();
        assert_eq!(branch_of(&deep), None);
        let plain = tempfile::tempdir().unwrap();
        assert_eq!(branch_of(plain.path()), None);
    }

    #[test]
    fn a_gitdir_file_is_followed() {
        let main = repo("ref: refs/heads/main\n");
        let linked = main.path().join(".git/worktrees/w");
        fs::create_dir_all(&linked).unwrap();
        fs::write(linked.join("HEAD"), "ref: refs/heads/feat/w\n").unwrap();
        // A worktree: an absolute path.
        let worktree = tempfile::tempdir().unwrap();
        fs::write(
            worktree.path().join(".git"),
            format!("gitdir: {}\n", linked.display()),
        )
        .unwrap();
        assert_eq!(branch_of(worktree.path()).as_deref(), Some("feat/w"));
        // A submodule: a path relative to the file's directory. The nearest `.git` wins.
        let sub = main.path().join("sub");
        fs::create_dir_all(sub.join("src")).unwrap();
        fs::write(sub.join(".git"), "gitdir: ../.git/worktrees/w\n").unwrap();
        assert_eq!(branch_of(&sub.join("src")).as_deref(), Some("feat/w"));
        // A file that points nowhere, or says nothing, is no repository.
        fs::write(sub.join(".git"), "gitdir: ../missing\n").unwrap();
        assert_eq!(branch_of(&sub), None);
        fs::write(sub.join(".git"), "hello\n").unwrap();
        assert_eq!(branch_of(&sub), None);
    }

    #[test]
    fn only_the_start_of_head_is_read() {
        let dir = repo(&format!("{}ref: refs/heads/main\n", " ".repeat(5000)));
        assert_eq!(branch_of(dir.path()), None);
        let padded = format!("ref: refs/heads/main\n{}", "x".repeat(100_000));
        fs::write(dir.path().join(".git/HEAD"), padded).unwrap();
        assert_eq!(branch_of(dir.path()).as_deref(), Some("main"));
    }

    /// A daemon's state with one session whose terminal runs `/bin/sh`.
    struct Running {
        shared: Arc<Shared>,
        sid: SessionId,
        terminal: TerminalId,
        _dir: tempfile::TempDir,
    }

    /// A daemon's state on `dir`, with the usage commands off: no unit test runs the
    /// developer's own `claude`. The tests of the usage commands turn them on again, with a
    /// fake one.
    pub(in crate::server) fn shared_in(dir: &Path) -> Arc<Shared> {
        shared_on_clock(dir, Arc::new(crate::SystemClock::new()))
    }

    /// [`shared_in`] on the given clock.
    pub(in crate::server) fn shared_on_clock(
        dir: &Path,
        clock: Arc<dyn crate::clock::Clock>,
    ) -> Arc<Shared> {
        let paths = crate::DaemonPaths {
            runtime_dir: dir.to_path_buf(),
            socket: dir.join("deck.sock"),
            lock: dir.join("deck.lock"),
            state_dir: dir.to_path_buf(),
            state_lock: dir.join("state.lock"),
            log_file: dir.join("deck.log"),
        };
        let config = Config {
            shell: Some("/bin/sh".into()),
            shell_args: Vec::new(),
            ..Config::default()
        };
        let (shared, _) = Shared::new(
            paths,
            config,
            Vec::new(),
            clock,
            0,
            crate::server::Probes {
                cwd: crate::CwdQuery::default(),
                foreground: crate::ForegroundQuery::default(),
                listing: Arc::default(),
            },
            Arc::default(),
        );
        shared.set_usage(false, crate::server::USAGE_TIMEOUT);
        shared
    }

    async fn running() -> Running {
        let dir = tempfile::tempdir().unwrap();
        let shared = shared_in(dir.path());
        let env = vec![("PATH".into(), "/usr/bin:/bin".into())];
        let (sid, _) = shared
            .new_session(None, dir.path().to_path_buf(), env)
            .await
            .unwrap();
        let terminal = *shared
            .st()
            .session(sid)
            .unwrap()
            .terminals
            .keys()
            .next()
            .unwrap();
        Running {
            shared,
            sid,
            terminal,
            _dir: dir,
        }
    }

    impl Running {
        fn event(&self, session_id: &str) {
            let event = Event {
                kind: AgentKind::Claude,
                status: Some(AgentStatus::Working),
                session_id: Some(session_id.into()),
                prompt: None,
                activity: Activity::Keep,
                at_ms: 0,
            };
            let answer = self.shared.agent_event(self.terminal, event, None);
            assert_eq!(answer, Response::Ok);
        }

        fn report(&self, session_id: Option<&str>, changes: Vec<Change>) -> Response {
            let update = Update { changes };
            self.shared
                .agent_info(self.terminal, AgentKind::Claude, session_id, update)
        }

        fn info(&self) -> Option<AgentInfo> {
            let st = self.shared.st();
            let handle = st.session(self.sid)?.terminals.get(&self.terminal)?;
            lock(&handle.agent_rt).info.clone()
        }

        async fn stop(self) {
            self.shared.request_shutdown();
            self.shared.finish_shutdown().await;
        }
    }

    fn meter() -> Meter {
        Meter {
            label: "7d".into(),
            percent: 9.0,
            resets_at_ms: Some(1_764_000_000_000),
            reset_text: None,
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_new_session_id_clears_the_info_but_keeps_its_meters() {
        let t = running().await;
        t.event("a");
        // An agent's report never sets the usage limits.
        let answer = t.report(
            Some("a"),
            vec![
                Change::Title(Some("Fix the login".into())),
                Change::Meters(Some(vec![meter()])),
            ],
        );
        assert_eq!(answer, Response::Ok);
        let info = t.info().unwrap();
        assert_eq!(info.title.as_deref(), Some("Fix the login"));
        assert_eq!(info.meters, None);
        // The daemon's own way in does, for the terminals of that usage source only.
        t.shared
            .apply_meters(UsageSource::OpenCodeGo, Some(vec![meter()]));
        assert_eq!(t.info().unwrap().meters, None);
        t.shared
            .apply_meters(UsageSource::Claude, Some(vec![meter()]));
        assert_eq!(t.info().unwrap().meters, Some(vec![meter()]));
        // A report about another conversation is dropped; one without an id is taken.
        assert_eq!(
            t.report(Some("other"), vec![Change::Title(Some("not mine".into()))]),
            Response::Ok
        );
        assert_eq!(t.info().unwrap().title.as_deref(), Some("Fix the login"));
        t.report(None, vec![Change::Version(Some("2.1".into()))]);
        assert_eq!(t.info().unwrap().version.as_deref(), Some("2.1"));
        // A new session id: everything goes but the meters.
        t.event("b");
        assert_eq!(
            t.info(),
            Some(AgentInfo {
                meters: Some(vec![meter()]),
                ..AgentInfo::new(AgentKind::Claude)
            })
        );
        // The old session's late report is dropped, the new one's is taken.
        t.report(Some("a"), vec![Change::Title(Some("stale".into()))]);
        assert_eq!(t.info().unwrap().title, None);
        t.report(Some("b"), vec![Change::Title(Some("next".into()))]);
        assert_eq!(t.info().unwrap().title.as_deref(), Some("next"));
        // The agent leaves: the info goes, the meters with it.
        t.shared.agent_event(
            t.terminal,
            Event {
                kind: AgentKind::Claude,
                status: Some(AgentStatus::None),
                session_id: None,
                prompt: None,
                activity: Activity::Clear,
                at_ms: 0,
            },
            None,
        );
        assert_eq!(t.info(), None);
        t.stop().await;
    }

    #[test]
    fn one_branch_read_runs_at_a_time() {
        let gate = BranchRead::default();
        assert!(gate.begin());
        // A second one is refused for as long as the first runs, however often it is asked.
        assert!(!gate.begin());
        assert!(!gate.begin());
        gate.end();
        assert!(gate.begin());
        gate.end();
        // An end without a read leaves the gate open.
        gate.end();
        assert!(gate.begin());
    }

    impl Running {
        fn handle(&self) -> Arc<TermHandle> {
            let st = self.shared.st();
            let sess = st.session(self.sid).unwrap();
            Arc::clone(sess.terminals.get(&self.terminal).unwrap())
        }

        fn branch(&self) -> Option<String> {
            lock(&self.handle().agent_rt).branch.clone()
        }

        fn read_branch(&self) {
            // Before the state is locked: `handle` locks it too.
            let handle = self.handle();
            let st = self.shared.st();
            self.shared.read_branches(&st, vec![handle]);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_branch_read_is_skipped_while_one_runs_for_the_terminal() {
        let t = running().await;
        // The terminal started in a repository; no agent yet, so nothing reads its branch.
        fs::create_dir(t._dir.path().join(".git")).unwrap();
        fs::write(t._dir.path().join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let handle = t.handle();
        t.read_branch();
        assert!(handle.branch_read.begin(), "no read without an agent state");
        handle.branch_read.end();

        // A read that never returns, as on a hung mount: the reads asked for meanwhile (the
        // agent appearing, then each tick) are skipped.
        let hung = Reading::begin(&handle).unwrap();
        assert!(Reading::begin(&handle).is_none());
        t.event("a");
        for _ in 0..3 {
            t.read_branch();
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(t.branch(), None, "a read ran beside the hung one");
        // It returns, whatever it found: the next tick reads again.
        drop(hung);
        t.read_branch();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while t.branch().as_deref() != Some("main") {
            assert!(
                std::time::Instant::now() < deadline,
                "the branch was not read"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        // And that read gave the terminal's turn back.
        while !handle.branch_read.begin() {
            assert!(std::time::Instant::now() < deadline, "the read never ended");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        handle.branch_read.end();
        t.stop().await;
    }

    fn view_flags(shared: &Shared, sid: SessionId) -> Vec<(bool, bool)> {
        let st = shared.st();
        let view = st.view_of(st.session(sid).unwrap());
        view.projects
            .iter()
            .flat_map(|p| &p.panels)
            .flat_map(|p| &p.terminals)
            .map(|t| (t.hooked, t.info_hidden))
            .collect()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_dragged_width_is_clamped_kept_handed_over_and_forgotten_on_a_width_edit() {
        let t = running().await;
        t.event("a");
        let handle = t.handle();
        {
            let mut st = t.shared.st();
            st.session_mut(t.sid).unwrap().viewport = Some((200, 40));
        }
        let gaps = t.shared.gaps();
        let area = layout::Rect::new(0, 0, 200, 40);
        let rect = layout::panel_rects(area, 1, &layout::Ratios::default_for(1), gaps)[0];
        let (low, high) = layout::agent_width_bounds(rect, 1, area, gaps).unwrap();
        let inner = layout::inner(rect, 1, area, gaps.for_terminal(true)).width;
        let width = |shared: &Shared| shared.st().agent_sidebar_width;
        let cols = || handle.with_emu(|e| e.size().0).unwrap();
        // Stored as asked, within the bounds; the agent's screen narrows with it.
        t.shared.set_agent_width(t.sid, t.terminal, 52).unwrap();
        assert_eq!(width(&t.shared), Some(52));
        assert_eq!(cols(), inner - 52);
        {
            let st = t.shared.st();
            let view = st.view_of(st.session(t.sid).unwrap());
            assert_eq!(view.agent_sidebar_width, Some(52));
        }
        // Clamped to the dragged terminal's bounds.
        t.shared.set_agent_width(t.sid, t.terminal, 500).unwrap();
        assert_eq!(width(&t.shared), Some(high));
        assert_eq!(cols(), inner - high);
        t.shared.set_agent_width(t.sid, t.terminal, 3).unwrap();
        assert_eq!(width(&t.shared), Some(low));
        // `prefix i` keeps it.
        let toggle = Action::ToggleAgentSidebar {
            terminal: t.terminal,
        };
        t.shared.edit(t.sid, toggle.clone()).unwrap();
        t.shared.edit(t.sid, toggle).unwrap();
        assert_eq!(width(&t.shared), Some(low));
        // An unknown terminal is refused.
        assert!(
            t.shared
                .set_agent_width(t.sid, TerminalId(9999), 40)
                .is_err()
        );
        // It is in the handoff, and the new image has it.
        let Ok(frozen) = t.shared.freeze(Path::new("/nonexistent/deck")).await else {
            panic!("the terminals did not pause");
        };
        let inherited = Inherited {
            listener: -1,
            lock: -1,
            state_lock: -1,
        };
        let mut file = t.shared.collect(&frozen, Vec::new(), &inherited).unwrap();
        t.shared.thaw(frozen.handles());
        assert_eq!(file.agent_sidebar_width, Some(low));
        for rec in &mut file.terminals {
            (rec.pid, rec.fd, rec.exited) = (None, None, Some(0));
        }
        let dir = tempfile::tempdir().unwrap();
        let next = shared_in(dir.path());
        next.adopt(file);
        assert_eq!(width(&next), Some(low));
        // And in the saved state.
        assert_eq!(
            super::super::restore::snapshot(&t.shared.st()).agent_sidebar_width,
            Some(low)
        );
        // Another config edit keeps it; an edit of `[agent_sidebar] width` forgets it.
        let mut config = Config::clone(&t.shared.config());
        config.padding = !config.padding;
        t.shared.reload(config.clone(), Vec::new());
        assert_eq!(width(&t.shared), Some(low));
        config.agent_sidebar.width = 30;
        t.shared.reload(config, Vec::new());
        assert_eq!(width(&t.shared), None);
        assert_eq!(cols(), inner - 30);
        t.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_freeze_stops_a_driver_and_none_starts_while_frozen() {
        let t = running().await;
        t.event("a");
        let sub = deck_core::agent_info::Subagent {
            id: "sub1".into(),
            depth: 0,
            title: Some("Probe alpha task".into()),
            agent: None,
            model: None,
            effort: None,
            tokens: None,
            status: deck_core::agent_info::SubagentStatus::Done,
            started_ms: 1,
            ended_ms: Some(2),
            conversation: None,
        };
        assert_eq!(
            t.report(Some("a"), vec![Change::Subagents(vec![sub])]),
            Response::Ok
        );
        // A driver runs (its stop stands in for the task).
        let handle = t.handle();
        let stop = Arc::new(super::super::OpenerStop::default());
        lock(&handle.agent_rt).opener = Some(Arc::clone(&stop));
        let Ok(frozen) = t.shared.freeze(Path::new("/nonexistent/deck")).await else {
            panic!("the terminals did not pause");
        };
        assert!(stop.stopped(), "the freeze left the driver typing");
        // While frozen, a click starts nothing.
        lock(&handle.agent_rt).opener = None;
        t.shared.open_by_keys(
            Arc::clone(&handle),
            deck_core::open_subagent::Agent::Claude,
            "sub1",
        );
        assert!(lock(&handle.agent_rt).opener.is_none(), "a driver started");
        t.shared.thaw(frozen.handles());
        t.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn hooked_and_the_hidden_column_survive_the_handoff() {
        let t = running().await;
        assert_eq!(view_flags(&t.shared, t.sid), [(false, false)]);
        t.event("a");
        t.report(None, vec![Change::Title(Some("a secret title".into()))]);
        t.shared
            .edit(
                t.sid,
                Action::ToggleAgentSidebar {
                    terminal: t.terminal,
                },
            )
            .unwrap();
        assert_eq!(view_flags(&t.shared, t.sid), [(true, true)]);

        // The old image's half: the file carries both flags, and nothing of the info.
        let Ok(frozen) = t.shared.freeze(Path::new("/nonexistent/deck")).await else {
            panic!("the terminals did not pause");
        };
        let inherited = Inherited {
            listener: -1,
            lock: -1,
            state_lock: -1,
        };
        let mut file = t.shared.collect(&frozen, Vec::new(), &inherited).unwrap();
        t.shared.thaw(frozen.handles());
        let text = serde_json::to_string(&file).unwrap();
        assert!(!text.contains("a secret title"), "the info was handed over");
        assert!(text.contains("\"hooked\":true") && text.contains("\"info_hidden\":true"));

        // The new image's half, with the terminal handed over as one that ended and is kept
        // (a running one needs the real `exec`): both flags are back, the info is not.
        for rec in &mut file.terminals {
            (rec.pid, rec.fd, rec.exited) = (None, None, Some(0));
        }
        let dir = tempfile::tempdir().unwrap();
        let next = shared_in(dir.path());
        let adopted = next.adopt(file);
        assert_eq!(adopted.dropped, 0);
        assert_eq!(view_flags(&next, t.sid), [(true, true)]);
        {
            let st = next.st();
            let handle = st
                .session(t.sid)
                .unwrap()
                .terminals
                .get(&t.terminal)
                .unwrap();
            assert_eq!(lock(&handle.agent_rt).info, None);
        }
        t.stop().await;
    }
}
