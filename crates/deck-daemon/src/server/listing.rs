//! `Request::ListAgentSessions`: each agent's recent sessions, read with the session's
//! environment. Every request runs in its own task, so a slow agent never delays the
//! connection's other messages; the answer is queued when the task is done.
//!
//! Titles and directories are for the client that asked: nothing here logs them.

use std::cmp::Reverse;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use deck_core::agent_sessions::{
    AgentSession, claude_made_by_other_tool, is_claude_session_file, parse_claude,
    parse_opencode_list, recent,
};
use deck_core::agents::{AgentKind, check_template, render_template};
use deck_core::protocol::{Response, ServerMsg};
use serde_json::Value;
use tokio::io::AsyncReadExt;
use tokio::process::{Child, Command};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use super::{ClientId, Shared};
use crate::ListingStats;
use crate::env::{self, Env};
use crate::queue::Queue;

/// The most read from the head of a Claude transcript.
const CLAUDE_HEAD_MAX: u64 = 256 * 1024;
/// The prefix of a Claude transcript read first, to skip other tools' transcripts cheaply.
const CLAUDE_PREFIX: u64 = 16 * 1024;
/// The most Claude transcripts opened by one listing: most transcripts can be made by other
/// tools (and are skipped), so the walk reads on until it has enough, but not without end.
const CLAUDE_FILES_MAX: usize = 500;
/// The most read from an OpenCode listing's output.
const OUTPUT_MAX: u64 = 4 * 1024 * 1024;
/// OpenCode listings that run at the same time.
pub(super) const OPENCODE_PARALLEL: usize = 2;
/// How long all the OpenCode listings of a request may take.
const OPENCODE_TIMEOUT: Duration = Duration::from_secs(8);

const OPENCODE_FAILED: &str = "could not run opencode api session.list";
const OPENCODE_TIMED_OUT: &str = "timed out";
const READ_FAILED: &str = "could not read the sessions";

impl Shared {
    /// Starts the listing of `kind` for the session of client `cid` in `tasks`; its answer is
    /// pushed to `queue` when it is done. A client without a session gets `no session` at once.
    pub fn spawn_listing(
        self: &Arc<Self>,
        cid: ClientId,
        kind: AgentKind,
        limit: u16,
        queue: &Arc<Queue>,
        tasks: &mut JoinSet<()>,
    ) {
        while tasks.try_join_next().is_some() {}
        // All a listing needs of its session is its environment.
        let input = {
            let st = self.st();
            st.clients
                .get(&cid)
                .and_then(|c| c.session)
                .and_then(|sid| st.session(sid))
                .map(|sess| sess.env.clone())
        };
        let Some(env) = input else {
            queue.push_msg(ServerMsg::Response(Response::Error("no session".into())));
            return;
        };
        let (shared, queue) = (Arc::clone(self), Arc::clone(queue));
        tasks.spawn(async move {
            let started = Instant::now();
            let (sessions, error) = shared
                .list(kind, usize::from(limit.clamp(1, 100)), env)
                .await;
            // Counts and timings only: titles and directories are never logged.
            tracing::info!(
                kind = kind.name(),
                count = sessions.len(),
                failed = error.is_some(),
                ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                "listed agent sessions"
            );
            queue.push_msg(ServerMsg::Response(Response::AgentSessions {
                kind,
                sessions,
                error,
            }));
        });
    }

    async fn list(
        &self,
        kind: AgentKind,
        limit: usize,
        env: Env,
    ) -> (Vec<AgentSession>, Option<String>) {
        let stats = Arc::clone(&self.listing);
        match kind {
            AgentKind::Claude => {
                let root = agent_root(&env, "CLAUDE_CONFIG_DIR", ".claude", "projects");
                blocking(move || root.map(|r| claude(&r, limit, &stats)).unwrap_or_default()).await
            }
            AgentKind::OpenCode => {
                let command = self.config().agents.get(kind).command.clone();
                let program = check_template(&command, false)
                    .ok()
                    .and_then(|()| render_template(&command, None).into_iter().next());
                opencode(program, env, limit, &stats, &self.opencode_slots).await
            }
        }
    }
}

/// Runs a directory walk on the blocking pool.
async fn blocking(
    walk: impl FnOnce() -> Vec<AgentSession> + Send + 'static,
) -> (Vec<AgentSession>, Option<String>) {
    match tokio::task::spawn_blocking(walk).await {
        Ok(sessions) => (sessions, None),
        Err(_) => (Vec::new(), Some(READ_FAILED.to_string())),
    }
}

/// `<$var or $HOME/<home_sub>>/<leaf>`; `None` without either.
fn agent_root(env: &Env, var: &str, home_sub: &str, leaf: &str) -> Option<PathBuf> {
    let set = |key: &str| env::lookup(env, key).filter(|v| !v.is_empty());
    let base = match set(var) {
        Some(dir) => PathBuf::from(dir),
        None => Path::new(set("HOME")?).join(home_sub),
    };
    Some(base.join(leaf))
}

fn epoch_secs(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The entries of `dir` whose names `keep` accepts, as (name, path), names descending.
fn names_desc(dir: &Path, want_dir: bool, keep: impl Fn(&str) -> bool) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            e.file_type()
                .is_ok_and(|t| if want_dir { t.is_dir() } else { t.is_file() })
        })
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            keep(&name).then(|| (name, e.path()))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found
}

/// Opens a session file, counted.
fn open(path: &Path, stats: &ListingStats) -> Option<fs::File> {
    let file = fs::File::open(path).ok()?;
    stats.files_opened.fetch_add(1, Ordering::Relaxed);
    Some(file)
}

/// Claude Code: `projects/*/<uuid>.jsonl`, newest modification first, each read up to
/// 256 KiB, until `limit` sessions are found or [`CLAUDE_FILES_MAX`] files were opened.
/// Transcripts other tools made (`parse_claude` drops them) do not count.
fn claude(root: &Path, limit: usize, stats: &ListingStats) -> Vec<AgentSession> {
    claude_walk(root, limit, CLAUDE_FILES_MAX, stats)
}

fn claude_walk(
    root: &Path,
    limit: usize,
    max_files: usize,
    stats: &ListingStats,
) -> Vec<AgentSession> {
    let mut found: Vec<(SystemTime, String, PathBuf)> = Vec::new();
    for (_, dir) in names_desc(root, true, |_| true) {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !is_claude_session_file(&name) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if let (true, Ok(modified)) = (meta.is_file(), meta.modified()) {
                found.push((modified, name, entry.path()));
            }
        }
    }
    found.sort_by(|a, b| (Reverse(a.0), &a.1).cmp(&(Reverse(b.0), &b.1)));
    let mut sessions = Vec::new();
    for (modified, name, path) in found.into_iter().take(max_files) {
        if sessions.len() >= limit {
            break;
        }
        let Some(file) = open(&path, stats) else {
            continue;
        };
        let mut file = file.take(CLAUDE_HEAD_MAX);
        // A short prefix first: another tool's transcript usually names itself there.
        let mut head = Vec::new();
        let Ok(n) = (&mut file).take(CLAUDE_PREFIX).read_to_end(&mut head) else {
            continue;
        };
        stats.bytes_read.fetch_add(n, Ordering::Relaxed);
        if claude_made_by_other_tool(&head) {
            continue;
        }
        let Ok(n) = file.read_to_end(&mut head) else {
            continue;
        };
        stats.bytes_read.fetch_add(n, Ordering::Relaxed);
        let Some(stem) = name.strip_suffix(".jsonl") else {
            continue;
        };
        sessions.extend(parse_claude(stem, &head, epoch_secs(modified)));
    }
    recent(sessions, limit)
}

/// OpenCode: one `opencode api session.list`, run in the home directory and never in a space
/// root, inside 8 s. OpenCode loads the configuration of its working directory and of every
/// directory above it, runs the plugins it finds there and starts their MCP servers, so a
/// listing in a repository would run that repository's code (security review, Q-4). The API
/// call lists the root sessions of every project, wherever it runs (`opencode session list`
/// would list only those of its working directory's project). A session without an absolute
/// `HOME` lists nothing: a relative one would name a directory under the daemon's own.
async fn opencode(
    program: Option<String>,
    env: Env,
    limit: usize,
    stats: &Arc<ListingStats>,
    permits: &Arc<Semaphore>,
) -> (Vec<AgentSession>, Option<String>) {
    let Some(program) = program else {
        return (Vec::new(), Some(OPENCODE_FAILED.to_string()));
    };
    let Some(home) = env::lookup(&env, "HOME")
        .map(PathBuf::from)
        .filter(|h| h.is_absolute())
    else {
        return (Vec::new(), None);
    };
    // The child is killed and reaped with this future: at the deadline, or with the connection.
    let deadline = tokio::time::Instant::now() + OPENCODE_TIMEOUT;
    let run = run_opencode(
        program,
        env,
        home,
        limit,
        deadline,
        Arc::clone(permits),
        Arc::clone(stats),
    );
    match run.await {
        Run::Done(Some(output)) => (recent(parse_opencode_list(&output), limit), None),
        Run::Done(None) => (Vec::new(), Some(OPENCODE_FAILED.to_string())),
        Run::TimedOut => (Vec::new(), Some(OPENCODE_TIMED_OUT.to_string())),
    }
}

/// Counts a running child, and the most that ran together.
struct Running<'a>(&'a ListingStats);

impl<'a> Running<'a> {
    fn start(stats: &'a ListingStats) -> Self {
        let now = stats.running.fetch_add(1, Ordering::AcqRel) + 1;
        stats.max_children.fetch_max(now, Ordering::AcqRel);
        Self(stats)
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The listing command: `program api session.list --param parentID=null --param limit=<limit>`
/// in `dir`, with the session's environment.
/// `PWD` and `OLDPWD` of that environment name the directory the session was created in and
/// the one before it, usually a space root, and a program can take `PWD` for its working
/// directory: the child gets `dir` as its `PWD` and no `OLDPWD`.
fn opencode_command(program: &str, env: &Env, dir: &Path, limit: usize) -> Command {
    let mut command = Command::new(program);
    command
        .args(["api", "session.list", "--param", "parentID=null", "--param"])
        .arg(format!("limit={limit}"))
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .env("PWD", dir)
        .env_remove("OLDPWD")
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

/// How one listing ended.
enum Run {
    /// The output of the command when it exited well and printed a JSON object with a `data`
    /// array.
    Done(Option<Vec<u8>>),
    /// The deadline came first; a child that was started is killed and reaped by [`Reaped`].
    TimedOut,
}

/// A listing's child. Dropped before it was waited for (the deadline came, or the request's
/// task was aborted with its connection), it is killed and reaped in a task of its own: a
/// dropped `Child` is killed but may stay a zombie until another child exits.
struct Reaped(Option<Child>);

impl Drop for Reaped {
    fn drop(&mut self) {
        let Some(mut child) = self.0.take() else {
            return;
        };
        let _ = child.start_kill();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                let _ = child.wait().await;
            });
        }
    }
}

/// One listing, stopped at `deadline`.
async fn run_opencode(
    program: String,
    env: Env,
    dir: PathBuf,
    limit: usize,
    deadline: tokio::time::Instant,
    permits: Arc<Semaphore>,
    stats: Arc<ListingStats>,
) -> Run {
    let Ok(permit) = tokio::time::timeout_at(deadline, permits.acquire_owned()).await else {
        return Run::TimedOut;
    };
    let Ok(_permit) = permit else {
        return Run::Done(None);
    };
    // A slot handed over right at the deadline starts nothing.
    if tokio::time::Instant::now() >= deadline {
        return Run::TimedOut;
    }
    let spawned = opencode_command(&program, &env, &dir, limit).spawn();
    let Ok(child) = spawned else {
        return Run::Done(None);
    };
    let mut reaped = Reaped(Some(child));
    let _running = Running::start(&stats);
    let Some(child) = reaped.0.as_mut() else {
        return Run::Done(None);
    };
    let Some(stdout) = child.stdout.take() else {
        return Run::Done(None);
    };
    let work = async {
        let mut output = Vec::new();
        let mut stdout = stdout.take(OUTPUT_MAX);
        let read = stdout.read_to_end(&mut output).await;
        drop(stdout);
        let complete = read.is_ok() && (output.len() as u64) < OUTPUT_MAX;
        if !complete {
            let _ = child.start_kill();
        }
        let status = child.wait().await.ok();
        (output, complete, status)
    };
    let Ok((output, complete, status)) = tokio::time::timeout_at(deadline, work).await else {
        return Run::TimedOut;
    };
    // Waited for: nothing is left to reap.
    reaped.0 = None;
    let success = status.is_some_and(|s| s.success());
    let is_list = serde_json::from_slice::<Value>(&output)
        .is_ok_and(|v| v.get("data").is_some_and(Value::is_array));
    Run::Done((complete && success && is_list).then_some(output))
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn the_opencode_command_lists_root_sessions_through_the_api() {
        let command = opencode_command("opencode", &Vec::new(), Path::new("/home/u"), 50);
        let args: Vec<_> = command.as_std().get_args().collect();
        assert_eq!(
            args,
            [
                "api",
                "session.list",
                "--param",
                "parentID=null",
                "--param",
                "limit=50"
            ]
        );
    }

    fn transcript(dir: &Path, n: u32, entrypoint: &str, age: u64) {
        let path = dir.join(format!("0a1b2c3d-1111-4222-8333-{n:012}.jsonl"));
        let line = format!(
            r#"{{"type":"user","cwd":"/w","entrypoint":"{entrypoint}","message":{{"content":"prompt {n}"}}}}"#
        );
        fs::write(&path, line).unwrap();
        let time = SystemTime::now() - Duration::from_secs(age);
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    /// Transcripts other tools made are skipped and the walk reads on, newest first, until it
    /// has `limit` sessions, opening no more than its cap.
    #[test]
    fn the_claude_walk_reads_past_other_tools_transcripts_up_to_its_cap() {
        let root = tempfile::tempdir().unwrap();
        let project = root.path().join("-w");
        fs::create_dir(&project).unwrap();
        // Newest first: 1 to 6 by `opencode`/`sdk-ts`, then 7 to 10 by the user.
        for n in 1..=10 {
            let entrypoint = match n {
                1..=3 => "opencode",
                4..=6 => "sdk-ts",
                _ => "cli",
            };
            transcript(&project, n, entrypoint, u64::from(n) * 60);
        }
        let titles = |limit, max| {
            let stats = ListingStats::default();
            let found = claude_walk(root.path(), limit, max, &stats);
            let titles: Vec<_> = found.into_iter().map(|s| s.title).collect();
            (titles, stats.files_opened.load(Ordering::Relaxed))
        };
        assert_eq!(
            titles(2, 500),
            (vec!["prompt 7".to_string(), "prompt 8".to_string()], 8)
        );
        assert_eq!(titles(10, 500).0.len(), 4);
        assert_eq!(titles(10, 500).1, 10);
        // The cap stops the walk, found or not.
        assert_eq!(titles(2, 7), (vec!["prompt 7".to_string()], 7));
        assert_eq!(titles(2, 5), (Vec::new(), 5));
    }

    /// Security review, Q-4: a shell resets `PWD` to its real directory when it starts, so a
    /// fake `opencode` script cannot show what it was given. The command itself is read.
    #[test]
    fn the_opencode_child_gets_its_directory_as_pwd_and_no_oldpwd() {
        let env: Env = vec![
            ("PATH".into(), "/bin".into()),
            ("HOME".into(), "/home/u".into()),
            ("PWD".into(), "/work/repo".into()),
            ("OLDPWD".into(), "/work/other".into()),
        ];
        let command = opencode_command("opencode", &env, Path::new("/home/u"), 50);
        let command = command.as_std();
        assert_eq!(command.get_current_dir(), Some(Path::new("/home/u")));
        let mut vars: Vec<_> = command.get_envs().collect();
        vars.sort();
        let set = |v: &'static str| Some(OsStr::new(v));
        assert_eq!(
            vars,
            [
                (OsStr::new("HOME"), set("/home/u")),
                (OsStr::new("PATH"), set("/bin")),
                (OsStr::new("PWD"), set("/home/u")),
            ],
            "the session's variables, `PWD` of the child's own directory, no `OLDPWD`"
        );
    }
}
