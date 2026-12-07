//! `deck agent-event`: what an agent's hook runs to tell deck what the agent is doing.
//!
//! It never prints, always exits 0 and gives up after [`BUDGET`] in total (reading stdin
//! included), so a hook can never slow an agent down or break it. The one exception is
//! Antigravity's `PreToolUse`, which needs an answer or it blocks the tool: deck prints
//! `{"decision":"allow"}` and leaves the permission decision to Antigravity.
//!
//! After the status it sends what the event tells the agent column, as one
//! `Request::AgentInfo` inside the same budget: for Claude Code from the payload, the end of
//! its transcript and a subagent's own files ([`claude_info`]); for Antigravity from the
//! payload, the end of its transcript and its `mcp_config.json` files ([`antigravity_info`]).
//! Every file is read after the status was sent, and after Antigravity's `PreToolUse` answer.
//! For OpenCode the plugin's snapshot event is that request and nothing else: no status is
//! sent for it and no file is read ([`opencode_info`]).

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::Parser;
use deck_core::agent_info::{
    AntigravityTurn, ClaudeSubagent, McpFile, antigravity_reads_mcp, antigravity_reads_transcript,
    antigravity_root_conversation, antigravity_subagent_conversation, antigravity_turn,
    claude_last_turn, claude_reads_transcript, claude_subagent_id, claude_subagent_meta,
    claude_subagent_turn, is_opencode_snapshot, opencode_snapshot_session, reduce_antigravity_hook,
    reduce_antigravity_subagent, reduce_claude_hook, reduce_opencode_snapshot,
};
use deck_core::agents::{
    Activity, AgentKind, background_tasks, clip_prompt, describe_hook, map_antigravity_event,
    map_hook_event, reduce_opencode_event,
};
use deck_core::model::TerminalId;
use deck_core::protocol::Request;
use serde_json::Value;

use crate::control::{Conn, Outcome, checked_paths, control_socket};

/// The whole run, stdin and the daemon's answers included.
pub const BUDGET: Duration = Duration::from_millis(500);
/// The most of the payload that is read.
const MAX_PAYLOAD: u64 = 1024 * 1024;
/// The most of the end of a Claude Code transcript that is read.
const TRANSCRIPT_TAIL: u64 = 64 * 1024;
/// The longest `.meta.json` of a Claude Code subagent that is read; a longer one is not read.
const META_MAX: u64 = 16 * 1024;
/// How much of an Antigravity transcript one step of the backwards read takes.
const SCAN_STEP: u64 = 64 * 1024;
/// The most of the end of an Antigravity transcript that is read.
const SCAN_MAX: u64 = 1024 * 1024;
/// The longest `mcp_config.json` of Antigravity that is read; a longer one is not read.
const MCP_CONFIG_MAX: u64 = 64 * 1024;
/// How often the wait for stdin looks at the clock.
const TICK: Duration = Duration::from_millis(10);

#[derive(Debug, Clone, Parser)]
#[command(name = "agent-event")]
pub struct AgentEventArgs {
    /// The agent that sends the event: `claude`, `opencode` or `antigravity`. Any other name
    /// (a hook left by an agent deck no longer supports) is ignored, quietly.
    #[arg(long)]
    pub agent: String,
    /// The event's name (default: `hook_event_name` of the payload).
    #[arg(long)]
    pub event: Option<String>,
}

/// Reads stdin to its end from `reader`, keeping at most [`MAX_PAYLOAD`] bytes and
/// discarding the rest, without waiting past [`BUDGET`] on `elapsed`'s clock; `None` when the
/// budget ran out first. Reading it all means the agent never gets a broken pipe.
fn read_payload<R: Read + Send + 'static>(
    mut reader: R,
    elapsed: &dyn Fn() -> Duration,
) -> Option<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut sent = 0u64;
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let Some(chunk) = buf.get(..n) else { break };
                    let room = usize::try_from(MAX_PAYLOAD.saturating_sub(sent)).unwrap_or(0);
                    let keep = chunk.get(..room.min(n)).unwrap_or_default();
                    sent += keep.len() as u64;
                    if !keep.is_empty() && tx.send(keep.to_vec()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    let mut payload = Vec::new();
    loop {
        let remaining = BUDGET.checked_sub(elapsed()).filter(|r| !r.is_zero())?;
        match rx.recv_timeout(remaining.min(TICK)) {
            Ok(chunk) => payload.extend_from_slice(&chunk),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Some(payload),
        }
    }
}

/// A payload as JSON; `Null` when it is not JSON.
fn parse(payload: &[u8]) -> Value {
    serde_json::from_str(&String::from_utf8_lossy(payload)).unwrap_or(Value::Null)
}

/// The request for an event, or `None` when deck ignores it. `doc` is the payload and `at_ms`
/// when the command began.
fn request(
    terminal: TerminalId,
    kind: AgentKind,
    event: Option<&str>,
    doc: &Value,
    at_ms: u64,
) -> Option<Request> {
    let field = |name: &str| doc.get(name).and_then(Value::as_str);
    if kind == AgentKind::OpenCode {
        // The plugin forwards raw events and the daemon interprets them, but only after the
        // tool and text ones are cut down to a line's worth of fields. Its snapshot is no
        // event of a session: it changes no status and goes to the agent column alone.
        if !doc.is_object() || is_opencode_snapshot(doc) {
            return None;
        }
        return Some(Request::AgentEvent {
            terminal,
            kind,
            status: None,
            session_id: None,
            prompt: None,
            raw: Some(reduce_opencode_event(doc).to_string()),
            activity: Activity::Keep,
            at_ms,
        });
    }
    let event = event.or_else(|| {
        if kind == AgentKind::Antigravity {
            field("hookEventName")
        } else {
            field("hook_event_name")
        }
    })?;
    let update = if kind == AgentKind::Antigravity {
        // A subagent's own event runs in the parent's terminal: the agent's status, its
        // activity line and its session id stay the parent's. It tells the column alone.
        if antigravity_subagent_conversation(doc).is_some() {
            return None;
        }
        map_antigravity_event(event, doc)?
    } else {
        map_hook_event(
            kind,
            event,
            field("notification_type"),
            background_tasks(doc),
            field("session_id"),
            field("prompt"),
            // Only this line of the payload is sent, never the tool's input.
            describe_hook(kind, event, doc),
        )?
    };
    Some(Request::AgentEvent {
        terminal,
        kind,
        status: Some(update.status),
        session_id: update.session_id,
        // The daemon keeps the first line, clipped: nothing more of the prompt is sent.
        prompt: update.prompt.as_deref().and_then(clip_prompt),
        raw: None,
        activity: update.activity,
        at_ms,
    })
}

/// The end of a regular file, at most [`TRANSCRIPT_TAIL`] bytes of it, and whether that is the
/// whole file. `None` for anything that cannot be read.
fn read_tail(path: &Path) -> Option<(Vec<u8>, bool)> {
    // Only a regular file is opened: a FIFO would wait for its writer.
    let len = std::fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    let start = len.saturating_sub(TRANSCRIPT_TAIL);
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut tail = Vec::new();
    file.take(TRANSCRIPT_TAIL).read_to_end(&mut tail).ok()?;
    Some((tail, start == 0))
}

/// A whole regular file of at most `max` bytes. `None` for anything else.
fn read_small(path: &Path, max: u64) -> Option<Vec<u8>> {
    // Only a regular file is opened: a FIFO would wait for its writer.
    let len = std::fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    if len > max {
        return None;
    }
    let mut bytes = Vec::new();
    // The limit again: the file can have grown since.
    let file = File::open(path).ok()?;
    file.take(max).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// A path of a payload as an absolute one, or `None`. Claude Code's hooks reference writes its
/// paths from the home directory (`~/.claude/projects/...`): a leading `~/` is `home`, when
/// that is an absolute path. Any other relative path is refused.
fn absolute(path: &str, home: Option<&Path>) -> Option<PathBuf> {
    let path = match path.strip_prefix("~/") {
        Some(rest) => home
            .filter(|home| home.is_absolute())?
            .join(rest.trim_start_matches('/')),
        None => PathBuf::from(path),
    };
    path.is_absolute().then_some(path)
}

/// The transcript a payload names in `field`: an [`absolute`] path that ends in `.jsonl`.
fn transcript_field(doc: &Value, field: &str, home: Option<&Path>) -> Option<PathBuf> {
    absolute(doc.get(field).and_then(Value::as_str)?, home)
        .filter(|path| path.extension().is_some_and(|e| e == "jsonl"))
}

/// Whether a subagent's id can stand in a file name: letters, digits, `-` and `_` only.
fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What the own files of Claude Code's subagent `id` give. Its `.meta.json` is the file next
/// to `agent_transcript_path` (`SubagentStop`); without that field (`SubagentStart`) it is
/// `<transcript_path without .jsonl>/subagents/agent-<id>.meta.json`, or `<id>.meta.json`
/// for an id that already begins with `agent-`. Of the subagent's transcript, the last 64 KiB
/// give the last assistant entry. Both formats are Claude Code's own and are not documented:
/// a file that is missing, too long or not what is expected gives nothing. The paths are used
/// only to read; `home` is what a leading `~/` of one stands for.
fn subagent_files(doc: &Value, id: &str, home: Option<&Path>) -> ClaudeSubagent {
    let own = transcript_field(doc, "agent_transcript_path", home);
    let meta = match &own {
        Some(path) => Some(path.with_extension("meta.json")),
        None => transcript_field(doc, "transcript_path", home)
            .filter(|_| plain_id(id))
            .map(|path| {
                let prefix = if id.starts_with("agent-") {
                    ""
                } else {
                    "agent-"
                };
                path.with_extension("")
                    .join("subagents")
                    .join(format!("{prefix}{id}.meta.json"))
            }),
    };
    let mut files = meta
        .and_then(|path| read_small(&path, META_MAX))
        .map(|bytes| claude_subagent_meta(&bytes))
        .unwrap_or_default();
    files.turn = own
        .as_deref()
        .and_then(read_tail)
        .and_then(|(tail, whole)| claude_subagent_turn(&tail, whole));
    files
}

/// What a Claude Code hook event tells the agent column, or `None` when it tells nothing: the
/// fields `reduce_claude_hook` takes from the payload and, on `SessionStart`, `PostToolUse` and
/// `Stop` of the main session, the tokens and the model of the transcript's last assistant
/// entry; on `SubagentStart` and `SubagentStop`, what the subagent's own files give
/// ([`subagent_files`]). The paths of the payload are used only to read those files ([`absolute`]
/// ones, a leading `~/` being `home`): none is ever sent, and neither is anything else of a
/// transcript.
fn claude_info(
    terminal: TerminalId,
    event: Option<&str>,
    doc: &Value,
    home: Option<&Path>,
    at_ms: u64,
) -> Option<Request> {
    let field = |name: &str| doc.get(name).and_then(Value::as_str);
    let event = event.or_else(|| field("hook_event_name"))?;
    let turn = field("transcript_path")
        .filter(|_| claude_reads_transcript(event, doc))
        .and_then(|path| absolute(path, home))
        .and_then(|path| read_tail(&path))
        .and_then(|(tail, whole)| claude_last_turn(&tail, whole));
    // An event that names no subagent deck reports (an empty `agent_type` too) reads nothing.
    let subagent = claude_subagent_id(event, doc).map(|id| subagent_files(doc, id, home));
    let update = reduce_claude_hook(event, doc, turn.as_ref(), subagent.as_ref(), at_ms)?;
    Some(Request::AgentInfo {
        terminal,
        kind: AgentKind::Claude,
        session_id: field("session_id").map(str::to_string),
        update,
    })
}

/// The last model reply of an Antigravity transcript of `len` bytes: the last complete line
/// `antigravity_turn` takes. The file is read backwards from its end in steps of
/// [`SCAN_STEP`] (a line can be long: a tool's output is in it), through `read(start, size)`,
/// until a reply is found, the start of the file is reached or [`SCAN_MAX`] bytes were read.
/// What follows the last newline is a line still being written, and a line that begins
/// before the part that was read is not a line: neither is taken.
fn scan_back(
    len: u64,
    read: &mut dyn FnMut(u64, usize) -> Option<Vec<u8>>,
) -> Option<AntigravityTurn> {
    let floor = len.saturating_sub(SCAN_MAX);
    let mut end = len;
    // What is read of the line whose start is not read yet, and whether a newline ends it.
    let mut partial: Vec<u8> = Vec::new();
    let mut terminated = false;
    while end > floor {
        let start = end.saturating_sub(SCAN_STEP).max(floor);
        let mut part = read(start, usize::try_from(end - start).ok()?)?;
        part.extend_from_slice(&partial);
        let mut lines = part.rsplit(|b| *b == b'\n').peekable();
        partial = Vec::new();
        while let Some(line) = lines.next() {
            if lines.peek().is_none() {
                // The first one of this part: it began before it.
                partial = line.to_vec();
                break;
            }
            if terminated && let Some(turn) = antigravity_turn(line) {
                return Some(turn);
            }
            terminated = true;
        }
        end = start;
    }
    // The first line of the file, when all of it was read. Otherwise what is left is the end
    // of a line that began before the part read: it is not parsed.
    if floor == 0 && terminated {
        antigravity_turn(&partial)
    } else {
        None
    }
}

/// `size` bytes of a file from `start`; `None` when it has fewer (it got shorter meanwhile).
fn read_at(file: &mut File, start: u64, size: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut part = Vec::with_capacity(size);
    file.take(u64::try_from(size).ok()?)
        .read_to_end(&mut part)
        .ok()?;
    (part.len() == size).then_some(part)
}

/// The last model reply of the Antigravity transcript at `path` ([`scan_back`]). `None` for
/// anything that cannot be read.
fn antigravity_last_turn(path: &Path) -> Option<AntigravityTurn> {
    // Only a regular file is opened: a FIFO would wait for its writer.
    let len = std::fs::metadata(path).ok().filter(|m| m.is_file())?.len();
    let mut file = File::open(path).ok()?;
    scan_back(len, &mut |start, size| read_at(&mut file, start, size))
}

/// An `mcp_config.json` of Antigravity as it is on disk: its content when it is a regular
/// file of at most [`MCP_CONFIG_MAX`] bytes.
fn mcp_file(path: &Path) -> McpFile {
    match std::fs::metadata(path) {
        Ok(_) => read_small(path, MCP_CONFIG_MAX).map_or(McpFile::Unreadable, McpFile::Content),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            McpFile::Missing
        }
        Err(_) => McpFile::Unreadable,
    }
}

/// The workspace of an Antigravity event: the first of the payload's `workspacePaths` that
/// contains its `cwd`, else `cwd` itself when it is a directory. Only [`absolute`] paths
/// count; `cwd` is empty when the conversation has no workspace.
fn antigravity_workspace(doc: &Value, home: Option<&Path>) -> Option<PathBuf> {
    let cwd = absolute(doc.get("cwd").and_then(Value::as_str)?, home)?;
    let listed = doc.get("workspacePaths").and_then(Value::as_array);
    listed
        .into_iter()
        .flatten()
        .filter_map(|path| absolute(path.as_str()?, home))
        .find(|workspace| cwd.starts_with(workspace))
        .or_else(|| cwd.is_dir().then_some(cwd))
}

/// What an Antigravity hook event tells the agent column, or `None` when it tells nothing:
/// the fields `reduce_antigravity_hook` takes from the payload (`modelName`, an
/// `invoke_subagent` call, `fullyIdle`); on `PostInvocation` and `Stop` the tokens and the
/// model of the last model reply of the transcript `transcriptPath` names
/// ([`antigravity_last_turn`]); and on `SessionStart` and `Stop` the MCP servers of the
/// global `~/.gemini/config/mcp_config.json` (under `home`) and of the workspace's
/// `.agents/mcp_config.json` ([`antigravity_workspace`]). The paths are used only to read
/// those files: none is ever sent, and neither is anything else of a transcript or of an MCP
/// file than its servers' names and their `disabled` flag. The request carries the
/// `conversationId` as its session id. The status sent before it carries the same id and
/// makes that conversation the terminal's, so the daemon's session-id check drops only a
/// report that arrives without its status.
///
/// An event of a subagent, which runs its hooks in the parent's terminal with a
/// `conversationId` of its own and the parent's `rootConversationId`
/// (`antigravity_subagent_conversation`), sends no status ([`request`]) and reports only that
/// subagent (`reduce_antigravity_subagent`): its start, and on `PostInvocation` and `Stop`
/// the tokens and model of the last model reply of its own transcript. The request carries
/// the parent's conversation, so the daemon takes it while the parent is the terminal's.
fn antigravity_info(
    terminal: TerminalId,
    event: Option<&str>,
    doc: &Value,
    home: Option<&Path>,
    at_ms: u64,
) -> Option<Request> {
    if !doc.is_object() {
        return None;
    }
    let field = |name: &str| doc.get(name).and_then(Value::as_str);
    let event = event.or_else(|| field("hookEventName"))?;
    let turn = field("transcriptPath")
        .filter(|_| antigravity_reads_transcript(event))
        .and_then(|path| absolute(path, home))
        .and_then(|path| antigravity_last_turn(&path));
    if let Some(root) = antigravity_root_conversation(doc) {
        let update = reduce_antigravity_subagent(event, doc, turn.as_ref(), at_ms)?;
        return Some(Request::AgentInfo {
            terminal,
            kind: AgentKind::Antigravity,
            session_id: Some(root.to_string()),
            update,
        });
    }
    let mcp = antigravity_reads_mcp(event).then(|| {
        let global = home
            .filter(|home| home.is_absolute())
            .map_or(McpFile::Missing, |home| {
                mcp_file(&home.join(".gemini/config/mcp_config.json"))
            });
        let workspace = antigravity_workspace(doc, home).map_or(McpFile::Missing, |dir| {
            mcp_file(&dir.join(".agents/mcp_config.json"))
        });
        (global, workspace)
    });
    let files = mcp.as_ref().map(|(global, workspace)| (global, workspace));
    let update = reduce_antigravity_hook(event, doc, turn.as_ref(), files, at_ms)?;
    Some(Request::AgentInfo {
        terminal,
        kind: AgentKind::Antigravity,
        session_id: field("conversationId").map(str::to_string),
        update,
    })
}

/// What an event of deck's OpenCode plugin tells the agent column: only its snapshot
/// (`{ "type": "deck.snapshot", "data": <snapshot> }`) tells anything, reduced by
/// `reduce_opencode_snapshot` to the fields the column shows. The request carries the
/// snapshot's root session as its session id, so the daemon drops a snapshot of a session
/// that is not the terminal's (the status events of a session make it the terminal's).
fn opencode_info(terminal: TerminalId, doc: &Value, at_ms: u64) -> Option<Request> {
    if !is_opencode_snapshot(doc) {
        return None;
    }
    let snapshot = doc.get("data")?;
    // Without its session the daemon could not tell whose snapshot it is: nothing is sent.
    let session = opencode_snapshot_session(snapshot)?;
    let update = reduce_opencode_snapshot(snapshot, at_ms)?;
    Some(Request::AgentInfo {
        terminal,
        kind: AgentKind::OpenCode,
        session_id: Some(session.to_string()),
        update,
    })
}

/// Unix milliseconds now; 0 when the clock is before 1970.
fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

fn send(args: &AgentEventArgs) -> Option<()> {
    let start = Instant::now();
    let at_ms = unix_ms();
    // Stdin is read to its end first, in deck or not, so the agent never gets EPIPE.
    let payload = read_payload(std::io::stdin(), &|| start.elapsed())?;
    let kind = AgentKind::parse(&args.agent)?;
    // The name from `--event` was answered before stdin; a hand-written hook that names
    // `PreToolUse` only in its payload is answered as soon as the payload is read, before
    // the socket work.
    if kind == AgentKind::Antigravity
        && args.event.is_none()
        && payload_event(kind, &payload).as_deref() == Some("PreToolUse")
    {
        allow();
    }
    let terminal = std::env::var("DECK_TERMINAL_ID")
        .ok()
        .and_then(|v| v.parse().ok())
        .map(TerminalId)?;
    let doc = parse(&payload);
    let event = args.event.as_deref();
    // What a `~/` at the start of a path of the payload stands for, and where Antigravity's
    // global MCP file is.
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let info = || match kind {
        AgentKind::Claude => claude_info(terminal, event, &doc, home.as_deref(), at_ms),
        AgentKind::Antigravity => antigravity_info(terminal, event, &doc, home.as_deref(), at_ms),
        AgentKind::OpenCode => opencode_info(terminal, &doc, at_ms),
    };
    // Built first: an event deck ignores costs no connection, unless it tells the agent
    // column something.
    let request = request(terminal, kind, event, &doc, at_ms);
    let alone = match request {
        Some(_) => None,
        None => Some(info()?),
    };
    let remaining = BUDGET.checked_sub(start.elapsed())?;
    let paths = checked_paths().ok()?;
    let mut conn = Conn::open(&control_socket(&paths), remaining.max(TICK)).ok()?;
    if let Some(request) = request
        && !matches!(conn.control(request), Outcome::Response(_))
    {
        return None;
    }
    // The status went first: it does not wait for a file to be read.
    let info = alone.or_else(info)?;
    BUDGET.checked_sub(start.elapsed())?;
    let _ = conn.control(info);
    Some(())
}

/// The event name a payload carries, with the agent's field spelling.
fn payload_event(kind: AgentKind, payload: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(payload);
    let doc: Value = serde_json::from_str(&text).ok()?;
    let field = if kind == AgentKind::Antigravity {
        "hookEventName"
    } else {
        "hook_event_name"
    };
    doc.get(field).and_then(Value::as_str).map(str::to_string)
}

/// Antigravity's `PreToolUse` answer: without one it blocks the tool. `allow` delegates the
/// call to Antigravity's own permission rules; it is not an event and is never sent.
fn allow() {
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(b"{\"decision\":\"allow\"}\n");
    let _ = out.flush();
}

/// Prints Antigravity's `PreToolUse` answer when the raw command line names it, even when
/// the rest cannot be parsed: a hand-written hook with a typo still gets a decision instead of
/// blocking the tool. Help and version requests print nothing.
pub fn allow_on_parse_error<I>(argv: I)
where
    I: IntoIterator,
    I::Item: AsRef<std::ffi::OsStr>,
{
    let words: Vec<String> = argv
        .into_iter()
        .map(|arg| arg.as_ref().to_string_lossy().into_owned())
        .collect();
    if wants_allow(&words) {
        allow();
    }
}

/// Whether a raw `agent-event` command line asks for Antigravity's `PreToolUse` answer.
fn wants_allow(words: &[String]) -> bool {
    if words
        .iter()
        .any(|word| matches!(word.as_str(), "-h" | "--help" | "-V" | "--version"))
    {
        return false;
    }
    let mut agent = None;
    let mut event = None;
    let mut i = 0;
    while let Some(word) = words.get(i).map(String::as_str) {
        if let Some(value) = word.strip_prefix("--agent=") {
            agent = Some(value);
        } else if let Some(value) = word.strip_prefix("--event=") {
            event = Some(value);
        } else if word == "--agent" {
            agent = words.get(i + 1).map(String::as_str);
            i += 1;
        } else if word == "--event" {
            event = words.get(i + 1).map(String::as_str);
            i += 1;
        }
        i += 1;
    }
    agent == Some("antigravity") && event == Some("PreToolUse")
}

/// Runs the command. A watchdog ends the process with status 0 once [`BUDGET`] is spent,
/// whatever blocks (a connect, a read, the sum of several timeouts).
pub fn run(args: &AgentEventArgs) -> ExitCode {
    // Deck's generated Antigravity hooks pass `--event`, so the answer comes before stdin is
    // read and no slow payload can block a tool. An unknown `--agent` prints nothing.
    if AgentKind::parse(&args.agent) == Some(AgentKind::Antigravity)
        && args.event.as_deref() == Some("PreToolUse")
    {
        allow();
    }
    std::thread::spawn(|| {
        std::thread::sleep(BUDGET);
        std::process::exit(0);
    });
    let _ = send(args);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::io::Cursor;

    use deck_core::agent_info::{
        Change, Context, ConversationStep, McpStatus, Provider, Subagent, SubagentStatus, Update,
    };
    use deck_core::agents::AgentStatus;

    use super::*;

    /// The request for a payload as it arrives.
    fn request(
        terminal: TerminalId,
        kind: AgentKind,
        event: Option<&str>,
        payload: &[u8],
        at_ms: u64,
    ) -> Option<Request> {
        super::request(terminal, kind, event, &parse(payload), at_ms)
    }

    /// An assistant entry of a Claude Code transcript, in the shape Claude Code 2.1 writes.
    fn assistant(model: &str, tokens: [u64; 4], sidechain: bool) -> String {
        serde_json::json!({
            "parentUuid": "p1", "isSidechain": sidechain, "type": "assistant",
            "sessionId": "abc", "cwd": "/work/TRANSCRIPT-SECRET", "version": "2.1.335",
            "message": {
                "id": "msg_1", "type": "message", "role": "assistant", "model": model,
                "content": [{"type": "text", "text": "TRANSCRIPT-SECRET"}],
                "usage": {
                    "input_tokens": tokens[0],
                    "cache_creation_input_tokens": tokens[1],
                    "cache_read_input_tokens": tokens[2],
                    "output_tokens": tokens[3],
                    "service_tier": "standard",
                },
            },
        })
        .to_string()
    }

    fn user(text: &str) -> String {
        serde_json::json!({"type": "user", "message": {"role": "user", "content": text}})
            .to_string()
    }

    /// A transcript the test wrote, with `text` as it is.
    fn transcript(text: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("PATH-SECRET.jsonl");
        std::fs::write(&path, text).unwrap();
        (dir, path)
    }

    /// The info of an event with no home directory: a `~/` path is refused.
    fn claude_info(
        terminal: TerminalId,
        event: Option<&str>,
        doc: &Value,
        at_ms: u64,
    ) -> Option<Request> {
        super::claude_info(terminal, event, doc, None, at_ms)
    }

    /// What `event` with this transcript sends for the agent column.
    fn info(event: &str, path: &Path, extra: Value) -> Option<Request> {
        let mut doc = serde_json::json!({
            "hook_event_name": event,
            "session_id": "abc",
            "transcript_path": path,
            "cwd": "/work/PAYLOAD-SECRET",
        });
        if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        let sent = claude_info(TerminalId(2), None, &doc, 7);
        // Neither the path nor anything else of the transcript or the payload is sent.
        assert!(!format!("{sent:?}").contains("SECRET"), "{sent:?}");
        sent
    }

    fn changes(sent: Option<Request>) -> Vec<Change> {
        match sent {
            Some(Request::AgentInfo { update, .. }) => update.changes,
            Some(other) => panic!("not an info: {other:?}"),
            None => Vec::new(),
        }
    }

    fn context(used: u64) -> Change {
        Change::Context(Some(Context { used, window: 0 }))
    }

    fn provider(model: Option<&str>, effort: Option<&str>) -> Change {
        Change::Provider(Some(Provider {
            name: Some("Anthropic".into()),
            model: model.map(Into::into),
            effort: effort.map(Into::into),
            id: None,
        }))
    }

    /// What a `Stop` of the main session with nothing in flight adds, at the time `info` uses.
    fn stopped() -> Change {
        Change::EndRunning {
            status: SubagentStatus::Stopped,
            ended_ms: 7,
        }
    }

    /// A session's files as Claude Code lays them out: its transcript, and the directory of
    /// its subagents' files beside it (`<session>/subagents/`).
    fn session() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let (dir, transcript) = transcript("");
        let subagents = transcript.with_extension("").join("subagents");
        std::fs::create_dir_all(&subagents).unwrap();
        (dir, transcript, subagents)
    }

    /// A subagent's `.meta.json` as Claude Code 2.1 writes it.
    const META: &str = r#"{"agentType":"spec-reviewer","description":"Review TUI redesign spec","model":"opus","effort":"high","toolUseId":"toolu_META-SECRET"}"#;

    /// The subagent `id` of type `worker` as an event at the time `info` uses reports it.
    fn sub(id: &str, status: SubagentStatus) -> Subagent {
        Subagent {
            id: id.into(),
            depth: 0,
            title: None,
            agent: Some("worker".into()),
            model: None,
            effort: None,
            tokens: None,
            status,
            started_ms: 7,
            ended_ms: None,
            conversation: None,
        }
    }

    fn worker(id: &str) -> Value {
        serde_json::json!({"agent_id": id, "agent_type": "worker"})
    }

    #[test]
    fn a_subagent_start_reads_the_meta_file_of_the_session() {
        let (_dir, transcript, subagents) = session();
        std::fs::write(subagents.join("agent-a1.meta.json"), META).unwrap();
        let titled = Subagent {
            title: Some("Review TUI redesign spec".into()),
            model: Some("Opus".into()),
            effort: Some("high".into()),
            ..sub("a1", SubagentStatus::Running)
        };
        assert_eq!(
            info("SubagentStart", &transcript, worker("a1")),
            Some(Request::AgentInfo {
                terminal: TerminalId(2),
                kind: AgentKind::Claude,
                session_id: Some("abc".into()),
                update: Update {
                    changes: vec![Change::Subagent(titled)],
                },
            })
        );
        // The file is often not there yet: the subagent is reported without it.
        assert_eq!(
            changes(info("SubagentStart", &transcript, worker("a2"))),
            [Change::Subagent(sub("a2", SubagentStatus::Running))]
        );
        // An event with no agent type takes the meta's.
        let untyped = serde_json::json!({"agent_id": "a1"});
        assert!(matches!(
            changes(info("SubagentStart", &transcript, untyped)).as_slice(),
            [Change::Subagent(Subagent { agent: Some(agent), .. })] if agent == "spec-reviewer"
        ));
        // One of Claude Code's own internal agents (an empty agent type) sends nothing.
        let internal = serde_json::json!({"agent_id": "a1", "agent_type": ""});
        assert_eq!(info("SubagentStart", &transcript, internal.clone()), None);
        assert_eq!(info("SubagentStop", &transcript, internal), None);
        // An id that is no file name reads no file: this one would name `other.meta.json`.
        std::fs::create_dir(subagents.join("agent-x")).unwrap();
        std::fs::write(subagents.with_file_name("other.meta.json"), META).unwrap();
        let id = "x/../../other";
        assert!(
            subagents
                .join(format!("agent-{id}.meta.json"))
                .canonicalize()
                .is_ok()
        );
        assert_eq!(
            changes(info("SubagentStart", &transcript, worker(id))),
            [Change::Subagent(sub(id, SubagentStatus::Running))]
        );
        // Neither event is a status or an activity line: no `AgentEvent` is sent for it.
        for event in ["SubagentStart", "SubagentStop"] {
            let payload = serde_json::json!({
                "hook_event_name": event, "session_id": "abc",
                "agent_id": "a1", "agent_type": "worker", "background_tasks": [],
            })
            .to_string();
            let sent = request(
                TerminalId(2),
                AgentKind::Claude,
                None,
                payload.as_bytes(),
                7,
            );
            assert_eq!(sent, None, "{event}");
        }
    }

    #[test]
    fn an_id_that_begins_with_agent_is_not_prefixed_again() {
        let (_dir, transcript, subagents) = session();
        // The hooks reference shows both forms of `agent_id`: `def456` and `agent-abc123`.
        std::fs::write(subagents.join("agent-abc123.meta.json"), META).unwrap();
        let titled = |id: &str| {
            Change::Subagent(Subagent {
                title: Some("Review TUI redesign spec".into()),
                model: Some("Opus".into()),
                effort: Some("high".into()),
                ..sub(id, SubagentStatus::Running)
            })
        };
        for id in ["abc123", "agent-abc123"] {
            assert_eq!(
                changes(info("SubagentStart", &transcript, worker(id))),
                [titled(id)],
                "{id}"
            );
        }
        // The prefix is the whole word `agent-`: any other id gets it.
        std::fs::write(subagents.join("agent-agentx.meta.json"), META).unwrap();
        assert_eq!(
            changes(info("SubagentStart", &transcript, worker("agentx"))),
            [titled("agentx")]
        );
        // A file with the prefix twice is nobody's.
        std::fs::remove_file(subagents.join("agent-abc123.meta.json")).unwrap();
        std::fs::write(subagents.join("agent-agent-abc123.meta.json"), META).unwrap();
        assert_eq!(
            changes(info("SubagentStart", &transcript, worker("agent-abc123"))),
            [Change::Subagent(sub(
                "agent-abc123",
                SubagentStatus::Running
            ))]
        );
    }

    #[test]
    fn a_path_from_the_home_directory_is_read_under_the_home_given() {
        let home = Path::new("/home/u");
        for (path, expected) in [
            ("/a/b.jsonl", Some("/a/b.jsonl")),
            ("~/.claude/p/b.jsonl", Some("/home/u/.claude/p/b.jsonl")),
            ("~//b.jsonl", Some("/home/u/b.jsonl")),
            // Only `~/` is the home directory; anything else relative is refused.
            ("~", None),
            ("~u/b.jsonl", None),
            ("b.jsonl", None),
            ("./b.jsonl", None),
            ("", None),
        ] {
            let got = absolute(path, Some(home));
            assert_eq!(got.as_deref(), expected.map(Path::new), "{path}");
        }
        // Without a home directory, or with one that is not absolute, `~/` is refused too.
        for home in [None, Some(Path::new("home/u")), Some(Path::new(""))] {
            assert_eq!(absolute("~/b.jsonl", home), None, "{home:?}");
            let kept = absolute("/a/b.jsonl", home);
            assert_eq!(kept.as_deref(), Some(Path::new("/a/b.jsonl")));
        }
    }

    #[test]
    fn the_readers_follow_a_path_written_from_the_home_directory() {
        // The home directory is the test's own: the session's files are right under it.
        let (dir, transcript, subagents) = session();
        let home = dir.path();
        let main = assistant("claude-opus-5-5", [1, 2, 3, 4], false);
        std::fs::write(&transcript, format!("{main}\n")).unwrap();
        let own = assistant("claude-sonnet-5-5", [5, 5, 5, 5], true);
        std::fs::write(subagents.join("agent-a1.jsonl"), format!("{own}\n")).unwrap();
        std::fs::write(subagents.join("agent-a1.meta.json"), META).unwrap();
        let send = |event: &str, extra: Value, home: Option<&Path>| {
            let mut doc = serde_json::json!({
                "hook_event_name": event,
                "session_id": "abc",
                "transcript_path": "~/PATH-SECRET.jsonl",
            });
            if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
                doc.extend(extra);
            }
            let sent = super::claude_info(TerminalId(2), None, &doc, home, 7);
            assert!(!format!("{sent:?}").contains("SECRET"), "{sent:?}");
            changes(sent)
        };
        // The main session's transcript.
        assert_eq!(
            send("PostToolUse", Value::Null, Some(home)),
            [context(10), provider(Some("Opus 5.5"), None)]
        );
        // A subagent's meta, found from the session's transcript.
        let titled = Subagent {
            title: Some("Review TUI redesign spec".into()),
            effort: Some("high".into()),
            ..sub("a1", SubagentStatus::Running)
        };
        assert_eq!(
            send("SubagentStart", worker("a1"), Some(home)),
            [Change::Subagent(Subagent {
                model: Some("Opus".into()),
                ..titled.clone()
            })]
        );
        // A subagent's own transcript and the meta beside it.
        let mut stop = worker("a1");
        stop["agent_transcript_path"] = "~/PATH-SECRET/subagents/agent-a1.jsonl".into();
        assert_eq!(
            send("SubagentStop", stop.clone(), Some(home)),
            [
                Change::Subagent(Subagent {
                    model: Some("Sonnet 5.5".into()),
                    tokens: Some(20),
                    status: SubagentStatus::Done,
                    ..titled
                }),
                ended(),
            ]
        );
        // With no home directory, or one that is not absolute, nothing is read.
        for home in [None, Some(Path::new("relative/home"))] {
            assert!(send("PostToolUse", Value::Null, home).is_empty());
            assert_eq!(
                send("SubagentStart", worker("a1"), home),
                [Change::Subagent(sub("a1", SubagentStatus::Running))]
            );
            assert_eq!(
                send("SubagentStop", stop.clone(), home),
                [Change::Subagent(sub("a1", SubagentStatus::Done)), ended()]
            );
        }
    }

    /// What a `SubagentStop` of `a1` with this transcript of its own sends.
    fn stop(own: &Path, session: &Path) -> Vec<Change> {
        let mut extra = worker("a1");
        extra["agent_transcript_path"] = serde_json::json!(own);
        extra["last_assistant_message"] = "MESSAGE-SECRET".into();
        changes(info("SubagentStop", session, extra))
    }

    fn ended() -> Change {
        Change::SubagentEnded {
            id: "a1".into(),
            status: SubagentStatus::Done,
            ended_ms: 7,
        }
    }

    #[test]
    fn a_subagent_stop_reads_the_meta_and_the_transcript_of_the_subagent() {
        let (_dir, transcript, subagents) = session();
        let own = subagents.join("agent-a1.jsonl");
        // Every entry of a subagent's own transcript is marked as a sidechain.
        let text = [
            user("the task"),
            assistant("claude-opus-5-5", [1, 2, 3, 4], true),
            assistant("claude-sonnet-5-5-20261101", [9, 80, 700, 6000], true),
            user("a tool result"),
        ]
        .map(|line| line + "\n")
        .concat();
        std::fs::write(&own, text).unwrap();
        std::fs::write(subagents.join("agent-a1.meta.json"), META).unwrap();
        // The transcript's model id wins over the meta's alias; the end comes last.
        assert_eq!(
            stop(&own, &transcript),
            [
                Change::Subagent(Subagent {
                    title: Some("Review TUI redesign spec".into()),
                    model: Some("Sonnet 5.5".into()),
                    effort: Some("high".into()),
                    tokens: Some(6789),
                    ..sub("a1", SubagentStatus::Done)
                }),
                ended(),
            ]
        );
        // Without `agent_transcript_path` the meta is found from the session's transcript.
        assert_eq!(
            changes(info("SubagentStop", &transcript, worker("a1"))),
            [
                Change::Subagent(Subagent {
                    title: Some("Review TUI redesign spec".into()),
                    model: Some("Opus".into()),
                    effort: Some("high".into()),
                    ..sub("a1", SubagentStatus::Done)
                }),
                ended(),
            ]
        );
    }

    #[test]
    fn a_subagents_file_that_cannot_be_read_gives_nothing_and_no_error() {
        let (dir, transcript, subagents) = session();
        let own = subagents.join("agent-a1.jsonl");
        let meta = subagents.join("agent-a1.meta.json");
        let bare = [Change::Subagent(sub("a1", SubagentStatus::Done)), ended()];
        // No file at all: the subagent still ends.
        assert_eq!(stop(&own, &transcript), bare);
        // The transcript's last line is still being written: the entry before it counts.
        let first = assistant("claude-opus-5-5", [1, 2, 3, 4], true);
        let second = assistant("claude-sonnet-5-5", [5, 5, 5, 5], true);
        let cut = second.get(..second.len() - 20).unwrap();
        std::fs::write(&own, format!("{first}\n{cut}")).unwrap();
        assert_eq!(
            stop(&own, &transcript),
            [
                Change::Subagent(Subagent {
                    model: Some("Opus 5.5".into()),
                    tokens: Some(10),
                    ..sub("a1", SubagentStatus::Done)
                }),
                ended(),
            ]
        );
        // A count of another type: no tokens, the model stays.
        let odd = second.replace("\"input_tokens\":5", "\"input_tokens\":\"5\"");
        assert_ne!(odd, second);
        std::fs::write(&own, format!("{first}\n{odd}\n")).unwrap();
        assert_eq!(
            stop(&own, &transcript),
            [
                Change::Subagent(Subagent {
                    model: Some("Sonnet 5.5".into()),
                    ..sub("a1", SubagentStatus::Done)
                }),
                ended(),
            ]
        );
        std::fs::remove_file(&own).unwrap();
        // A meta field of another type gives nothing for that field only.
        let odd = META
            .replace("\"Review TUI redesign spec\"", "{\"text\":\"x\"}")
            .replace("\"high\"", "3");
        assert_ne!(odd, META);
        std::fs::write(&meta, odd).unwrap();
        assert_eq!(
            stop(&own, &transcript),
            [
                Change::Subagent(Subagent {
                    model: Some("Opus".into()),
                    ..sub("a1", SubagentStatus::Done)
                }),
                ended(),
            ]
        );
        // A meta that is cut short, not JSON, empty, longer than 16 KiB or a directory.
        let long = META.replace("spec-reviewer", &"r".repeat(16 * 1024));
        assert!(serde_json::from_str::<Value>(&long).is_ok() && long.len() as u64 > META_MAX);
        for text in [&META[..META.len() - 9], "not json", "", long.as_str()] {
            std::fs::write(&meta, text).unwrap();
            assert_eq!(stop(&own, &transcript), bare, "{text}");
            assert_eq!(
                changes(info("SubagentStart", &transcript, worker("a1"))),
                [Change::Subagent(sub("a1", SubagentStatus::Running))]
            );
        }
        assert_eq!(read_small(&meta, META_MAX), None);
        std::fs::remove_file(&meta).unwrap();
        std::fs::create_dir(&meta).unwrap();
        assert_eq!(stop(&own, &transcript), bare);
        std::fs::remove_dir(&meta).unwrap();
        // A path that is relative, has another extension or is of another type reads nothing,
        // even with the files there.
        std::fs::write(&meta, META).unwrap();
        std::fs::write(&own, format!("{first}\n")).unwrap();
        let other = subagents.join("agent-a1.txt");
        std::fs::write(&other, format!("{first}\n")).unwrap();
        std::fs::write(subagents.join("agent-a1.meta.json.txt"), META).unwrap();
        for path in [Path::new("agent-a1.jsonl"), other.as_path()] {
            let relative = Path::new(transcript.file_name().unwrap());
            assert_eq!(stop(path, relative), bare, "{}", path.display());
        }
        let mut odd = worker("a1");
        odd["agent_transcript_path"] = 7.into();
        odd["transcript_path"] = serde_json::json!(dir.path());
        assert_eq!(changes(info("SubagentStop", &transcript, odd)), bare);
    }

    #[test]
    fn the_last_assistant_entry_of_the_transcript_is_reported() {
        let text = [
            assistant("claude-opus-5-5", [1, 2, 3, 4], false),
            user("next"),
            assistant("claude-sonnet-5-5-20261101", [10, 200, 3000, 40], false),
            // A sidechain's entry is a subagent's, not the session's.
            assistant("claude-haiku-5-5", [9, 9, 9, 9], true),
            user("last"),
        ]
        .map(|line| line + "\n")
        .concat();
        let (_dir, path) = transcript(&text);
        let effort = serde_json::json!({"effort": {"level": "high"}});
        // A `Stop` that does not say what is in flight ends no subagent.
        assert_eq!(
            changes(info("Stop", &path, effort.clone())),
            [context(3250), provider(Some("Sonnet 5.5"), Some("high"))]
        );
        let effort = serde_json::json!({"effort": {"level": "high"}, "background_tasks": []});
        assert_eq!(
            info("Stop", &path, effort),
            Some(Request::AgentInfo {
                terminal: TerminalId(2),
                kind: AgentKind::Claude,
                session_id: Some("abc".into()),
                update: Update {
                    changes: vec![
                        context(3250),
                        provider(Some("Sonnet 5.5"), Some("high")),
                        stopped(),
                    ],
                },
            })
        );
        // `SessionStart` and `PostToolUse` read it too; the transcript's model wins.
        let start = serde_json::json!({"model": "opus", "session_title": "Fix the login bug"});
        assert_eq!(
            changes(info("SessionStart", &path, start)),
            [
                Change::Title(Some("Fix the login bug".into())),
                context(3250),
                provider(Some("Sonnet 5.5"), None),
            ]
        );
        assert_eq!(
            changes(info("PostToolUse", &path, Value::Null)),
            [context(3250), provider(Some("Sonnet 5.5"), None)]
        );
        // No other event reads it, and neither does a subagent's.
        let subagent = serde_json::json!({"agent_id": "a1", "agent_type": "worker"});
        assert_eq!(info("PostToolUse", &path, subagent), None);
        assert_eq!(info("PreToolUse", &path, Value::Null), None);
        assert_eq!(info("UserPromptSubmit", &path, Value::Null), None);
    }

    #[test]
    fn a_transcript_that_cannot_be_read_gives_nothing_and_no_error() {
        let first = assistant("claude-opus-5-5", [1, 2, 3, 4], false);
        let second = assistant("claude-sonnet-5-5", [5, 5, 5, 5], false);
        // The last line is still being written: the entry before it is the last one.
        let cut = second.get(..second.len() - 20).unwrap();
        let (_dir, path) = transcript(&format!("{first}\n{cut}"));
        assert_eq!(
            changes(info("Stop", &path, Value::Null)),
            [context(10), provider(Some("Opus 5.5"), None)]
        );
        // A count of another type: no context, the model stays.
        let odd = second.replace("\"input_tokens\":5", "\"input_tokens\":\"5\"");
        assert_ne!(odd, second);
        let (_dir, path) = transcript(&format!("{first}\n{odd}\n"));
        assert_eq!(
            changes(info("Stop", &path, Value::Null)),
            [provider(Some("Sonnet 5.5"), None)]
        );
        // A model of another type: no model, the tokens stay.
        let odd = second.replace("\"model\":\"claude-sonnet-5-5\"", "\"model\":5");
        assert_ne!(odd, second);
        let (_dir, path) = transcript(&format!("{odd}\n"));
        assert_eq!(changes(info("Stop", &path, Value::Null)), [context(20)]);
        // Nothing an entry could be read from.
        for text in ["", "not json\n", "{\"type\":\"assistant\"}\n"] {
            let (_dir, path) = transcript(text);
            assert_eq!(info("Stop", &path, Value::Null), None, "{text}");
        }
        // A missing file, a directory, a relative path and a path of another type: the rest
        // of the event is still reported.
        let (dir, path) = transcript("");
        let effort = serde_json::json!({"effort": {"level": "low"}});
        for path in [
            dir.path().join("missing-PATH-SECRET.jsonl"),
            dir.path().to_path_buf(),
            std::path::PathBuf::from(path.file_name().unwrap()),
        ] {
            assert_eq!(info("Stop", &path, Value::Null), None);
            assert_eq!(
                changes(info("Stop", &path, effort.clone())),
                [provider(None, Some("low"))]
            );
        }
        let odd = serde_json::json!({"transcript_path": 7, "effort": {"level": "low"}});
        assert_eq!(
            changes(info("Stop", &path, odd)),
            [provider(None, Some("low"))]
        );
    }

    #[test]
    fn only_the_last_64_kib_of_a_transcript_are_read() {
        let old = assistant("claude-opus-5-5", [1, 2, 3, 4], false);
        let new = assistant("claude-sonnet-5-5", [5, 5, 5, 5], false);
        let padding = format!("{}\n", user(&"x".repeat(1000))).repeat(70);
        assert!(padding.len() as u64 > TRANSCRIPT_TAIL);
        // The only entry is further back than the tail.
        let (_dir, path) = transcript(&format!("{old}\n{padding}"));
        let (tail, whole) = read_tail(&path).unwrap();
        assert_eq!((tail.len() as u64, whole), (TRANSCRIPT_TAIL, false));
        assert_eq!(info("Stop", &path, Value::Null), None);
        // One inside the tail is found, and the line the tail begins in is skipped.
        let (_dir, path) = transcript(&format!("{old}\n{padding}{new}\n"));
        assert_eq!(
            changes(info("Stop", &path, Value::Null)),
            [context(20), provider(Some("Sonnet 5.5"), None)]
        );
        // An entry cut by the start of the tail is not one: its end alone is no line.
        let filler = "y".repeat(usize::try_from(TRANSCRIPT_TAIL).unwrap() - 50);
        let (_dir, path) = transcript(&format!("{old}\n{new}{filler}\n"));
        assert_eq!(info("Stop", &path, Value::Null), None);
        // A short file is read whole, from its first line.
        let (_dir, path) = transcript(&format!("{old}\n"));
        assert_eq!(read_tail(&path).map(|(_, whole)| whole), Some(true));
        assert_eq!(
            changes(info("Stop", &path, Value::Null)),
            [context(10), provider(Some("Opus 5.5"), None)]
        );
    }

    #[test]
    fn an_event_without_a_name_or_a_payload_reports_no_info() {
        let doc = serde_json::json!({"effort": {"level": "high"}, "session_id": "abc"});
        assert_eq!(claude_info(TerminalId(1), None, &doc, 0), None);
        // The name can come from `--event`, and the session id may be missing.
        assert_eq!(
            claude_info(TerminalId(1), Some("PreToolUse"), &doc, 0),
            Some(Request::AgentInfo {
                terminal: TerminalId(1),
                kind: AgentKind::Claude,
                session_id: Some("abc".into()),
                update: Update {
                    changes: vec![provider(None, Some("high"))],
                },
            })
        );
        let anonymous = serde_json::json!({"effort": {"level": "high"}});
        assert!(matches!(
            claude_info(TerminalId(1), Some("Stop"), &anonymous, 0),
            Some(Request::AgentInfo {
                session_id: None,
                ..
            })
        ));
        assert_eq!(
            claude_info(TerminalId(1), Some("Stop"), &Value::Null, 0),
            None
        );
        // The agent is leaving: there is nothing to report to.
        assert_eq!(
            claude_info(TerminalId(1), Some("SessionEnd"), &doc, 0),
            None
        );
    }

    /// A reader that blocks until its sender is dropped: a stdin that never closes.
    struct Blocked(mpsc::Receiver<()>);

    impl Read for Blocked {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            let _ = self.0.recv();
            Ok(0)
        }
    }

    #[test]
    fn a_stdin_that_never_closes_gives_up_at_the_budget() {
        let (keep_open, rx) = mpsc::channel();
        // An injected clock that moves 100 ms per look: the budget is gone after five.
        let looks = Cell::new(0u32);
        let clock = || {
            looks.set(looks.get() + 1);
            Duration::from_millis(100) * looks.get()
        };
        assert_eq!(read_payload(Blocked(rx), &clock), None);
        assert_eq!(looks.get(), 5);
        drop(keep_open);
    }

    #[test]
    fn a_payload_is_read_to_its_end() {
        let clock = || Duration::ZERO;
        let data = Cursor::new(b"{\"a\":1}".to_vec());
        assert_eq!(read_payload(data, &clock), Some(b"{\"a\":1}".to_vec()));
    }

    #[test]
    fn a_payload_is_cut_at_one_mebibyte() {
        let clock = || Duration::ZERO;
        let data = Cursor::new(vec![b'x'; 2 * 1024 * 1024]);
        let read = read_payload(data, &clock).unwrap_or_default();
        assert_eq!(read.len(), 1024 * 1024);
    }

    #[test]
    fn the_event_comes_from_the_flag_or_the_payload() {
        let payload = br#"{"hook_event_name":"Stop","session_id":"abc"}"#;
        let t = TerminalId(3);
        let from_payload = request(t, AgentKind::Claude, None, payload, 7);
        assert_eq!(
            from_payload,
            Some(Request::AgentEvent {
                terminal: t,
                kind: AgentKind::Claude,
                status: Some(AgentStatus::Idle),
                session_id: Some("abc".into()),
                prompt: None,
                raw: None,
                activity: Activity::Set("done".into()),
                at_ms: 7,
            })
        );
        let flag = request(t, AgentKind::Claude, Some("UserPromptSubmit"), payload, 0);
        assert!(matches!(
            flag,
            Some(Request::AgentEvent {
                status: Some(AgentStatus::Working),
                session_id: Some(ref s),
                ..
            }) if s == "abc"
        ));
        assert_eq!(request(t, AgentKind::Claude, None, b"not json", 0), None);
        assert_eq!(
            request(t, AgentKind::Claude, Some("Notification"), payload, 0),
            None
        );

        // Only what the daemon keeps of a prompt is sent: its first line, 200 characters.
        let long = serde_json::json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": "abc",
            "prompt": format!("\n  {}\nsecond line with a secret", "p".repeat(500)),
        })
        .to_string();
        let sent = request(t, AgentKind::Claude, None, long.as_bytes(), 0);
        assert!(matches!(
            sent,
            Some(Request::AgentEvent { prompt: Some(ref p), .. }) if *p == "p".repeat(200)
        ));
    }

    #[test]
    fn antigravity_reads_its_fields_and_clips_the_prompt() {
        let payload = serde_json::json!({
            "hookEventName": "PreInvocation",
            "conversationId": "c1",
            "lastUserInput": format!("\n  {}\nsecond line", "p".repeat(500)),
            "toolCall": {"name": "run_command", "args": {"CommandLine": "cargo test"}},
        })
        .to_string();
        let sent = request(
            TerminalId(4),
            AgentKind::Antigravity,
            None,
            payload.as_bytes(),
            5,
        );
        assert_eq!(
            sent,
            Some(Request::AgentEvent {
                terminal: TerminalId(4),
                kind: AgentKind::Antigravity,
                status: Some(AgentStatus::Working),
                session_id: Some("c1".into()),
                prompt: Some("p".repeat(200)),
                raw: None,
                activity: Activity::Set("thinking".into()),
                at_ms: 5,
            })
        );
        // A tool event carries only its line, and ask_question waits.
        let ask = serde_json::json!({
            "hookEventName": "PreToolUse",
            "conversationId": "c1",
            "toolCall": {"name": "ask_question", "args": {
                "questions": [{"question": "Which one?\nsecond line"}]
            }},
        })
        .to_string();
        let sent = request(
            TerminalId(4),
            AgentKind::Antigravity,
            Some("PreToolUse"),
            ask.as_bytes(),
            0,
        );
        assert!(matches!(
            sent,
            Some(Request::AgentEvent {
                status: Some(AgentStatus::Waiting),
                prompt: None,
                activity: Activity::Set(ref line),
                ..
            }) if line == "asking: Which one?"
        ));
        assert_eq!(
            request(TerminalId(4), AgentKind::Antigravity, None, b"not json", 0,),
            None
        );
    }

    /// A model reply of an Antigravity transcript, in the shape `agy` 1.5.23 writes, with
    /// nothing read from the cache.
    fn agy_reply(kind: &str, model: &str, input: u64) -> String {
        agy_cached(kind, model, input, 0)
    }

    /// The same with `cached` tokens read from the cache.
    fn agy_cached(kind: &str, model: &str, input: u64, cached: u64) -> String {
        serde_json::json!({
            "type": kind, "model": model, "input_tokens": input,
            "cache_read_tokens": cached, "output_tokens": 415,
            "content": "CONTENT-SECRET", "thinking": "THINKING-SECRET",
            "tool_calls": [{"name": "run_command", "args": {"CommandLine": "TOOL-SECRET"}}],
        })
        .to_string()
    }

    /// A transcript line that is no model reply, `size` bytes of tool output long.
    fn agy_tool(size: usize) -> String {
        serde_json::json!({"type": "TOOL_RESULT", "content": "x".repeat(size)}).to_string()
    }

    /// What an Antigravity `event` with this transcript sends for the agent column, with no
    /// home directory (no global MCP file) and no workspace.
    fn agy_info(event: &str, path: &Path, extra: Value) -> Option<Request> {
        let mut doc = serde_json::json!({
            "hookEventName": event,
            "conversationId": "c1",
            "transcriptPath": path,
            "lastUserInput": "PAYLOAD-SECRET",
            "cwd": "",
        });
        if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        let sent = antigravity_info(TerminalId(4), None, &doc, None, 7);
        // Neither the path nor anything else of the transcript or the payload is sent.
        assert!(!format!("{sent:?}").contains("SECRET"), "{sent:?}");
        sent
    }

    fn google(model: &str) -> Change {
        Change::Provider(Some(Provider {
            name: Some("Google".into()),
            model: Some(model.into()),
            effort: None,
            id: None,
        }))
    }

    /// The last model reply of the file at `path`, how many reads found it and how many
    /// bytes they asked for.
    fn agy_scan(path: &Path) -> (Option<AntigravityTurn>, usize, u64) {
        let len = std::fs::metadata(path).unwrap().len();
        let mut file = File::open(path).unwrap();
        let (mut reads, mut bytes) = (0, 0);
        let found = scan_back(len, &mut |start, size| {
            reads += 1;
            bytes += size as u64;
            read_at(&mut file, start, size)
        });
        assert_eq!(found, antigravity_last_turn(path));
        (found, reads, bytes)
    }

    fn agy_turn(used: u64, model: &str) -> Option<AntigravityTurn> {
        Some(AntigravityTurn {
            used,
            model: Some(model.into()),
        })
    }

    /// An event of the subagent `c2` of the conversation `c1`, as `agy` 1.5.23 sends it in the
    /// parent's terminal, with its own transcript at `path`.
    fn agy_child(event: &str, path: &Path, extra: Value) -> Value {
        let mut doc = serde_json::json!({
            "hookEventName": event,
            "conversationId": "c2",
            "rootConversationId": "c1",
            "transcriptPath": path,
            "lastUserInput": "",
            "modelName": "gemini-3.6-flash-medium",
            "cwd": "/work/PAYLOAD-SECRET",
            "workspacePaths": ["/work/PAYLOAD-SECRET"],
        });
        if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        doc
    }

    fn step(step: ConversationStep) -> Change {
        Change::Conversation {
            conversation: "c2".into(),
            step,
        }
    }

    #[test]
    fn a_subagents_event_sends_no_status_and_tells_the_parents_column_about_it() {
        // The subagent's own transcript: one call, mostly read from the cache.
        let text = agy_cached("PLANNER_RESPONSE", "claude-sonnet-5-5-medium", 2412, 10_678);
        let (dir, path) = transcript(&(text + "\n"));
        // An MCP file the parent's `SessionStart` would read: a subagent's does not.
        std::fs::create_dir_all(dir.path().join(".gemini/config")).unwrap();
        std::fs::write(
            dir.path().join(".gemini/config/mcp_config.json"),
            r#"{"mcpServers": {"grep": {}}}"#,
        )
        .unwrap();
        let home = Some(dir.path());
        let sent = |event: &str, extra: Value| {
            let doc = agy_child(event, &path, extra);
            // No status, no activity line, no session id: none of them is the subagent's.
            let status = request(
                TerminalId(4),
                AgentKind::Antigravity,
                Some(event),
                doc.to_string().as_bytes(),
                7,
            );
            assert_eq!(status, None, "{event}");
            let info = antigravity_info(TerminalId(4), None, &doc, home, 7);
            assert!(!format!("{info:?}").contains("SECRET"), "{info:?}");
            info
        };
        // Its start is told with the parent's conversation as the session id.
        assert_eq!(
            sent("SessionStart", Value::Null),
            Some(Request::AgentInfo {
                terminal: TerminalId(4),
                kind: AgentKind::Antigravity,
                session_id: Some("c1".into()),
                update: Update {
                    changes: vec![step(ConversationStep::Started { started_ms: 7 })],
                },
            })
        );
        // A model call: the model and tokens of its own transcript, nothing of the parent's.
        let turn = step(ConversationStep::Turn {
            model: Some("Sonnet 5.5 Medium".into()),
            tokens: Some(13_090),
        });
        assert_eq!(
            changes(sent("PostInvocation", Value::Null)),
            std::slice::from_ref(&turn)
        );
        // Its fully idle `Stop` ends it, by its termination reason.
        let stop = serde_json::json!({"fullyIdle": true, "terminationReason": "ERROR",
            "error": "PAYLOAD-SECRET"});
        assert_eq!(
            changes(sent("Stop", stop)),
            [
                turn,
                step(ConversationStep::Ended {
                    status: SubagentStatus::Failed,
                    ended_ms: 7,
                }),
            ]
        );
        // Its other events tell nothing at all, a tool call of its own included.
        let tool = serde_json::json!({"toolCall": {"id": "t9", "name": "send_message",
            "args": {"Recipient": "parent", "Message": "PAYLOAD-SECRET"}}});
        assert_eq!(sent("PreInvocation", Value::Null), None);
        assert_eq!(sent("PreToolUse", tool.clone()), None);
        assert_eq!(sent("PostToolUse", tool), None);
    }

    #[test]
    fn the_parents_events_with_or_without_a_root_are_reported_as_before() {
        let text = agy_reply("PLANNER_RESPONSE", "gemini-3.6-flash-medium", 100) + "\n";
        let (_dir, path) = transcript(&text);
        let start = serde_json::json!({"lastUserInput": "Fix the parser"});
        // The parent's own events carry their id as the root, or no root at all.
        for root in [serde_json::json!("c1"), Value::Null] {
            let extra = serde_json::json!({"rootConversationId": root});
            let doc = |event: &str| {
                let mut doc = serde_json::json!({
                    "hookEventName": event, "conversationId": "c1", "transcriptPath": path,
                    "cwd": "",
                });
                if let (Some(doc), Some(extra), Some(start)) =
                    (doc.as_object_mut(), extra.as_object(), start.as_object())
                {
                    doc.extend(extra.clone());
                    doc.extend(start.clone());
                }
                doc
            };
            let status = request(
                TerminalId(4),
                AgentKind::Antigravity,
                None,
                doc("PreInvocation").to_string().as_bytes(),
                7,
            );
            assert!(
                matches!(
                    status,
                    Some(Request::AgentEvent { session_id: Some(ref id), prompt: Some(ref p), .. })
                        if id == "c1" && p == "Fix the parser"
                ),
                "{root}: {status:?}"
            );
            let info = antigravity_info(TerminalId(4), None, &doc("PostInvocation"), None, 7);
            assert!(
                matches!(
                    info,
                    Some(Request::AgentInfo { session_id: Some(ref id), ref update, .. })
                        if id == "c1"
                            && update.changes
                                == [context(100), google("gemini-3.6-flash-medium")]
                ),
                "{root}: {info:?}"
            );
        }
    }

    #[test]
    fn the_last_model_reply_of_an_antigravity_transcript_is_reported() {
        let text = [
            serde_json::json!({"type": "USER_INPUT", "content": "CONTENT-SECRET"}).to_string(),
            agy_reply("PLANNER_RESPONSE", "gemini-3.6-flash-medium", 100),
            agy_tool(50),
            agy_reply("CHECKPOINT", "gemini-3.6-flash-medium", 200),
            // The second call seen on a live `agy`: 2 412 input and 10 678 read from the cache.
            agy_cached("PLANNER_RESPONSE", "claude-sonnet-5-5-medium", 2412, 10_678),
            agy_tool(50),
        ]
        .map(|line| line + "\n")
        .concat();
        let (_dir, path) = transcript(&text);
        // The request carries the conversation, and of the reply only its input and cached
        // tokens, added up: the event's own model wins over the transcript's.
        let model = serde_json::json!({"modelName": "gemini-3.6-flash-medium", "fullyIdle": false});
        assert_eq!(
            agy_info("Stop", &path, model.clone()),
            Some(Request::AgentInfo {
                terminal: TerminalId(4),
                kind: AgentKind::Antigravity,
                session_id: Some("c1".into()),
                update: Update {
                    changes: vec![
                        context(13_090),
                        google("gemini-3.6-flash-medium"),
                        Change::Mcp(Some(Vec::new())),
                    ],
                },
            })
        );
        // An event without a model takes the reply's; `PostInvocation` reads the file too.
        assert_eq!(
            changes(agy_info("PostInvocation", &path, Value::Null)),
            [context(13_090), google("claude-sonnet-5-5-medium")]
        );
        // A `CHECKPOINT` that comes last is the last reply.
        let later = text + &agy_reply("CHECKPOINT", "gemini-3.6-flash-medium", 700_000) + "\n";
        let (_dir, path) = transcript(&later);
        assert_eq!(
            changes(agy_info("PostInvocation", &path, Value::Null)),
            [context(700_000), google("gemini-3.6-flash-medium")]
        );
        // No other event reads the transcript.
        for event in ["SessionStart", "PreInvocation", "PreToolUse", "PostToolUse"] {
            let sent = changes(agy_info(event, &path, model.clone()));
            assert_eq!(sent.first(), Some(&google("gemini-3.6-flash-medium")));
            assert!(!sent.iter().any(|c| matches!(c, Change::Context(_))));
        }
        // Without a conversation id the report names none; one deck installs no hook for,
        // and a payload that is not an object, report nothing.
        let anonymous = serde_json::json!({"conversationId": null});
        assert!(matches!(
            agy_info("PostInvocation", &path, anonymous),
            Some(Request::AgentInfo {
                session_id: None,
                ..
            })
        ));
        assert_eq!(agy_info("Notification", &path, model), None);
        let stop = Some("Stop");
        assert_eq!(
            antigravity_info(TerminalId(4), stop, &Value::Null, None, 7),
            None
        );
    }

    #[test]
    fn a_long_line_does_not_hide_the_last_model_reply() {
        let reply = agy_reply("PLANNER_RESPONSE", "gemini-3.6-flash-medium", 42);
        let long = agy_tool(300 * 1024);
        let found = agy_turn(42, "gemini-3.6-flash-medium");
        // A 300 KiB line before the reply: the first step finds it.
        let (_dir, path) = transcript(&format!("{long}\n{reply}\n"));
        assert_eq!(agy_scan(&path), (found.clone(), 1, SCAN_STEP));
        assert_eq!(
            changes(agy_info("PostInvocation", &path, Value::Null)),
            [context(42), google("gemini-3.6-flash-medium")]
        );
        // One after it: the read goes back over it, a step at a time.
        let (_dir, path) = transcript(&format!("{reply}\n{long}\n"));
        let (turn, reads, bytes) = agy_scan(&path);
        assert_eq!(turn, found);
        assert_eq!((reads, bytes), (5, std::fs::metadata(&path).unwrap().len()));
        // The reply itself is long, and so is the line after it.
        let big = serde_json::json!({
            "type": "PLANNER_RESPONSE", "content": "y".repeat(200 * 1024),
            "model": "gemini-3.6-flash-medium", "input_tokens": 43,
        });
        let (_dir, path) = transcript(&format!("{reply}\n{big}\n{long}\n"));
        let (turn, reads, _) = agy_scan(&path);
        assert_eq!((turn, reads), (agy_turn(43, "gemini-3.6-flash-medium"), 8));
    }

    #[test]
    fn only_complete_lines_of_an_antigravity_transcript_are_read() {
        let first = agy_reply("PLANNER_RESPONSE", "gemini-3.6-flash-medium", 1);
        let second = agy_reply("CHECKPOINT", "claude-sonnet-5-5-medium", 2);
        // The last line is still being written: cut anywhere, even where it parses.
        let cut = second.get(..second.len() - 20).unwrap();
        for text in [format!("{first}\n{cut}"), format!("{first}\n{second}")] {
            let (_dir, path) = transcript(&text);
            assert_eq!(agy_scan(&path).0, agy_turn(1, "gemini-3.6-flash-medium"));
        }
        // Whole, it is the last reply; the first line of a file is a line too.
        let (_dir, path) = transcript(&format!("{first}\n{second}\n"));
        assert_eq!(agy_scan(&path).0, agy_turn(2, "claude-sonnet-5-5-medium"));
        let (_dir, path) = transcript(&format!("{first}\n"));
        assert_eq!(
            agy_scan(&path),
            (
                agy_turn(1, "gemini-3.6-flash-medium"),
                1,
                first.len() as u64 + 1
            )
        );
        // Nothing a reply could be read from.
        for text in [
            "",
            "\n\n",
            "not json\n",
            &first,
            "{\"type\":\"CHECKPOINT\"}\n",
        ] {
            let (_dir, path) = transcript(text);
            assert_eq!(agy_scan(&path).0, None, "{text}");
            assert_eq!(agy_info("PostInvocation", &path, Value::Null), None);
        }
    }

    #[test]
    fn a_scan_that_finds_nothing_stops_after_one_mebibyte_and_sixteen_reads() {
        let reply = agy_reply("PLANNER_RESPONSE", "gemini-3.6-flash-medium", 1);
        let padding = format!("{}\n", agy_tool(1000)).repeat(1100);
        assert!(padding.len() as u64 > SCAN_MAX);
        // The only reply is further back than the last 1 MiB.
        let (_dir, path) = transcript(&format!("{reply}\n{padding}"));
        assert_eq!(agy_scan(&path), (None, 16, SCAN_MAX));
        assert_eq!(agy_info("PostInvocation", &path, Value::Null), None);
        // One line of more than 1 MiB, with or without its end.
        let huge = agy_tool(2 * 1024 * 1024);
        for text in [format!("{reply}\n{huge}\n"), format!("{reply}\n{huge}")] {
            let (_dir, path) = transcript(&text);
            assert_eq!(agy_scan(&path), (None, 16, SCAN_MAX));
        }
        // A reply that begins before the last 1 MiB is no line: its end alone is not read.
        let filler = "z".repeat(usize::try_from(SCAN_MAX).unwrap() - 50);
        let (_dir, path) = transcript(&format!("{reply}{filler}\n"));
        assert_eq!(agy_scan(&path), (None, 16, SCAN_MAX));
        // One just inside it is found, and the read stops there.
        let (_dir, path) = transcript(&format!("{padding}{reply}\n"));
        assert_eq!(
            agy_scan(&path),
            (agy_turn(1, "gemini-3.6-flash-medium"), 1, SCAN_STEP)
        );
    }

    #[test]
    fn an_antigravity_transcript_that_cannot_be_read_gives_nothing_and_no_error() {
        let first = agy_reply("PLANNER_RESPONSE", "gemini-3.6-flash-medium", 10);
        let second = agy_reply("PLANNER_RESPONSE", "claude-sonnet-5-5-medium", 20);
        // A count of another type: that line is no reply, and the one before it is the last.
        let odd = second.replace("\"input_tokens\":20", "\"input_tokens\":\"20\"");
        assert_ne!(odd, second);
        let (_dir, path) = transcript(&format!("{first}\n{odd}\n"));
        assert_eq!(
            changes(agy_info("PostInvocation", &path, Value::Null)),
            [context(10), google("gemini-3.6-flash-medium")]
        );
        // A model of another type: no model, the tokens stay.
        let odd = second.replace("\"model\":\"claude-sonnet-5-5-medium\"", "\"model\":5");
        assert_ne!(odd, second);
        let (_dir, path) = transcript(&format!("{first}\n{odd}\n"));
        assert_eq!(
            changes(agy_info("PostInvocation", &path, Value::Null)),
            [context(20)]
        );
        // A missing file, a directory and a relative path: the rest of the event is still
        // reported.
        let (dir, path) = transcript(&format!("{first}\n"));
        let model = serde_json::json!({"modelName": "gemini-3.6-flash-medium"});
        for path in [
            dir.path().join("missing-PATH-SECRET.jsonl"),
            dir.path().to_path_buf(),
            std::path::PathBuf::from(path.file_name().unwrap()),
        ] {
            assert_eq!(agy_info("PostInvocation", &path, Value::Null), None);
            assert_eq!(
                changes(agy_info("PostInvocation", &path, model.clone())),
                [google("gemini-3.6-flash-medium")]
            );
        }
        let odd = serde_json::json!({"transcriptPath": 7, "modelName": "gemini-3.6-flash-medium"});
        assert_eq!(
            changes(agy_info("PostInvocation", &path, odd)),
            [google("gemini-3.6-flash-medium")]
        );
        // A path from the home directory, as the hooks reference writes it, is read under
        // the home given, and not without one.
        let tilde = serde_json::json!({"transcriptPath": "~/PATH-SECRET.jsonl"});
        let doc = |event: &str| {
            let mut doc = tilde.clone();
            doc["hookEventName"] = event.into();
            doc
        };
        let sent = antigravity_info(
            TerminalId(4),
            None,
            &doc("PostInvocation"),
            Some(dir.path()),
            7,
        );
        assert_eq!(
            changes(sent),
            [context(10), google("gemini-3.6-flash-medium")]
        );
        assert_eq!(
            antigravity_info(TerminalId(4), None, &doc("PostInvocation"), None, 7),
            None
        );
    }

    #[test]
    fn an_invoke_subagent_call_reports_its_subagents_and_never_a_prompt() {
        let call = serde_json::json!({"toolCall": {
            "id": "toolu_01", "name": "invoke_subagent", "args": {"Subagents": [
                {"Prompt": "PROMPT-SECRET", "Role": "Review the parser", "TypeName": "reviewer"},
                {"Prompt": "PROMPT-SECRET", "Role": "Write the tests", "TypeName": "worker"},
            ]},
        }});
        let (_dir, path) = transcript("");
        let running = |id: &str, title: &str, agent: &str| {
            Change::Subagent(Subagent {
                id: id.into(),
                depth: 0,
                title: Some(title.into()),
                agent: Some(agent.into()),
                model: None,
                effort: None,
                tokens: None,
                status: SubagentStatus::Running,
                started_ms: 7,
                ended_ms: None,
                conversation: None,
            })
        };
        assert_eq!(
            changes(agy_info("PreToolUse", &path, call.clone())),
            [
                running("toolu_01/0", "Review the parser", "reviewer"),
                running("toolu_01/1", "Write the tests", "worker"),
            ]
        );
        // The call failed: its subagents did. Without an error nothing ends them.
        let mut failed = call.clone();
        failed["error"] = "ERROR-SECRET".into();
        let ended = |id: &str| Change::SubagentEnded {
            id: id.into(),
            status: SubagentStatus::Failed,
            ended_ms: 7,
        };
        assert_eq!(
            changes(agy_info("PostToolUse", &path, failed)),
            [ended("toolu_01/0"), ended("toolu_01/1")]
        );
        assert_eq!(agy_info("PostToolUse", &path, call), None);
        // The agent is fully idle: every running one is done.
        let idle = serde_json::json!({"fullyIdle": true});
        assert_eq!(
            changes(agy_info("Stop", &path, idle)),
            [
                Change::EndRunning {
                    status: SubagentStatus::Done,
                    ended_ms: 7,
                },
                Change::Mcp(Some(Vec::new())),
            ]
        );
    }

    /// A home directory with a workspace in it, for Antigravity's two MCP files.
    struct Mcp {
        home: tempfile::TempDir,
    }

    impl Mcp {
        fn new() -> Self {
            let home = tempfile::tempdir().unwrap();
            std::fs::create_dir_all(home.path().join(".gemini/config")).unwrap();
            std::fs::create_dir_all(home.path().join("work/repo/.agents")).unwrap();
            std::fs::create_dir_all(home.path().join("work/repo/src")).unwrap();
            Self { home }
        }

        fn global(&self) -> PathBuf {
            self.home.path().join(".gemini/config/mcp_config.json")
        }

        fn workspace(&self) -> PathBuf {
            self.home.path().join("work/repo/.agents/mcp_config.json")
        }

        /// The servers an event of a conversation in `cwd` reports, with these workspaces.
        fn servers(&self, event: &str, cwd: &str, workspaces: &[&str]) -> Option<Change> {
            let root = self.home.path();
            let doc = serde_json::json!({
                "hookEventName": event,
                "conversationId": "c1",
                "cwd": if cwd.is_empty() { PathBuf::new() } else { root.join(cwd) },
                "workspacePaths": workspaces.iter().map(|w| root.join(w)).collect::<Vec<_>>(),
            });
            let sent = antigravity_info(TerminalId(4), None, &doc, Some(root), 7);
            // Only the names and the flag leave the files.
            assert!(!format!("{sent:?}").contains("SECRET"), "{sent:?}");
            let home = root.to_string_lossy().into_owned();
            assert!(!format!("{sent:?}").contains(&home), "{sent:?}");
            changes(sent)
                .into_iter()
                .find(|change| matches!(change, Change::Mcp(_)))
        }

        /// The servers a `Stop` in the workspace's `src` reports.
        fn stop(&self) -> Option<Vec<(String, McpStatus)>> {
            match self.servers("Stop", "work/repo/src", &["work/other", "work/repo"]) {
                Some(Change::Mcp(servers)) => {
                    servers.map(|list| list.into_iter().map(|s| (s.name, s.status)).collect())
                }
                other => panic!("no MCP change: {other:?}"),
            }
        }
    }

    const GLOBAL_MCP: &str = r#"{"mcpServers": {
        "context7": {"serverUrl": "https://mcp.example.com/URL-SECRET",
                     "headers": {"Authorization": "Bearer HEADER-SECRET"}},
        "sqlite": {"command": "COMMAND-SECRET", "args": ["ARG-SECRET"],
                   "env": {"DB": "ENV-SECRET"}, "disabled": true},
        "grep": {"url": "https://mcp.grep.app/URL-SECRET"}
    }}"#;

    const WORKSPACE_MCP: &str = r#"{"mcpServers": {
        "sqlite": {"command": "COMMAND-SECRET"},
        "deepwiki": {"serverUrl": "https://mcp.example.com/URL-SECRET", "disabled": true}
    }}"#;

    fn named(servers: &[(&str, McpStatus)]) -> Option<Vec<(String, McpStatus)>> {
        Some(
            servers
                .iter()
                .map(|(name, status)| ((*name).to_string(), *status))
                .collect(),
        )
    }

    #[test]
    fn the_mcp_servers_come_from_the_global_file_and_the_workspaces() {
        use McpStatus::{Disabled, Enabled};
        let mcp = Mcp::new();
        // No file at all: the agent has no server.
        assert_eq!(mcp.stop(), named(&[]));
        // The global file alone: enabled unless it says `"disabled": true`.
        std::fs::write(mcp.global(), GLOBAL_MCP).unwrap();
        let global = [
            ("context7", Enabled),
            ("grep", Enabled),
            ("sqlite", Disabled),
        ];
        assert_eq!(mcp.stop(), named(&global));
        // A workspace server replaces a global one of the same name.
        std::fs::write(mcp.workspace(), WORKSPACE_MCP).unwrap();
        let both = [
            ("context7", Enabled),
            ("deepwiki", Disabled),
            ("grep", Enabled),
            ("sqlite", Enabled),
        ];
        assert_eq!(mcp.stop(), named(&both));
        // `SessionStart` reads them too, and no other event does.
        let workspaces = ["work/repo"];
        assert!(
            mcp.servers("SessionStart", "work/repo", &workspaces)
                .is_some()
        );
        for event in [
            "PreInvocation",
            "PostInvocation",
            "PreToolUse",
            "PostToolUse",
        ] {
            assert_eq!(
                mcp.servers(event, "work/repo", &workspaces),
                None,
                "{event}"
            );
        }
        // The workspace is the first listed one that contains the working directory, else
        // the working directory itself; a conversation without one has the global file only.
        let in_workspace = |cwd: &str, workspaces: &[&str]| {
            mcp.servers("Stop", cwd, workspaces)
                == Some(Change::Mcp(Some(
                    named(&both)
                        .unwrap()
                        .into_iter()
                        .map(|(name, status)| deck_core::agent_info::McpServer { name, status })
                        .collect(),
                )))
        };
        assert!(in_workspace("work/repo", &[]));
        assert!(in_workspace("work/repo/src/missing", &["work/repo"]));
        assert!(!in_workspace("work/repo/src", &[]));
        assert!(!in_workspace("work/repo/src", &["work/other"]));
        assert!(!in_workspace("work/missing", &[]));
        assert!(!in_workspace("", &["work/repo"]));
        // Without a home directory there is no global file to read.
        let doc = serde_json::json!({"hookEventName": "Stop", "cwd": "relative/dir"});
        assert_eq!(
            changes(antigravity_info(TerminalId(4), None, &doc, None, 7)),
            [Change::Mcp(Some(Vec::new()))]
        );
    }

    #[test]
    fn an_mcp_file_that_is_no_config_is_skipped_and_two_hide_the_section() {
        use McpStatus::{Disabled, Enabled};
        let mcp = Mcp::new();
        std::fs::write(mcp.global(), GLOBAL_MCP).unwrap();
        let global = [
            ("context7", Enabled),
            ("grep", Enabled),
            ("sqlite", Disabled),
        ];
        let workspace = [("deepwiki", Disabled), ("sqlite", Enabled)];
        // Longer than 64 KiB: valid, and not read.
        let long = GLOBAL_MCP.replace("ARG-SECRET", &"a".repeat(64 * 1024));
        assert!(serde_json::from_str::<Value>(&long).is_ok());
        assert!(long.len() as u64 > MCP_CONFIG_MAX);
        for invalid in ["not json", "", "[]", &GLOBAL_MCP[..40], long.as_str()] {
            // One invalid file: the other one's servers are the answer.
            std::fs::write(mcp.workspace(), invalid).unwrap();
            assert_eq!(mcp.stop(), named(&global), "{invalid:.40}");
            std::fs::write(mcp.global(), invalid).unwrap();
            // Both invalid: nothing is known.
            assert_eq!(mcp.stop(), None, "{invalid:.40}");
            std::fs::write(mcp.workspace(), WORKSPACE_MCP).unwrap();
            assert_eq!(mcp.stop(), named(&workspace), "{invalid:.40}");
            std::fs::write(mcp.global(), GLOBAL_MCP).unwrap();
        }
        // A directory in the place of a file is one that cannot be read.
        std::fs::remove_file(mcp.workspace()).unwrap();
        std::fs::create_dir(mcp.workspace()).unwrap();
        assert_eq!(mcp_file(&mcp.workspace()), McpFile::Unreadable);
        assert_eq!(mcp.stop(), named(&global));
        // A missing one, and one under a file that is no directory, are no file.
        std::fs::remove_dir(mcp.workspace()).unwrap();
        assert_eq!(mcp_file(&mcp.workspace()), McpFile::Missing);
        assert_eq!(
            mcp_file(&mcp.global().join("mcp_config.json")),
            McpFile::Missing
        );
        // A config of exactly the limit is read.
        let padded = format!("{GLOBAL_MCP}{}", " ".repeat(64 * 1024 - GLOBAL_MCP.len()));
        assert_eq!(padded.len() as u64, MCP_CONFIG_MAX);
        std::fs::write(mcp.global(), padded).unwrap();
        assert_eq!(mcp.stop(), named(&global));
    }

    #[test]
    fn the_first_32_mcp_servers_by_name_are_kept_whatever_their_order_in_the_file() {
        let mcp = Mcp::new();
        // 100 servers, the last by name first in the file: this binary's JSON parser keeps
        // the file's order, and the cut must not follow it.
        let reversed: Vec<String> = (0..100)
            .rev()
            .map(|n| format!("\"server-{n:03}\": {{\"command\": \"COMMAND-SECRET\"}}"))
            .collect();
        let text = format!("{{\"mcpServers\": {{{}}}}}", reversed.join(", "));
        std::fs::write(mcp.global(), &text).unwrap();
        let names = |from: usize| -> Vec<String> {
            (from..from + 32)
                .map(|n| format!("server-{n:03}"))
                .collect()
        };
        let kept = |mcp: &Mcp| -> Vec<String> {
            let servers = mcp.stop().unwrap();
            assert!(servers.iter().all(|(_, s)| *s == McpStatus::Enabled));
            servers.into_iter().map(|(name, _)| name).collect()
        };
        assert_eq!(kept(&mcp), names(0));
        // The same file as the workspace's, and as both.
        std::fs::write(mcp.workspace(), &text).unwrap();
        assert_eq!(kept(&mcp), names(0));
        std::fs::remove_file(mcp.global()).unwrap();
        assert_eq!(kept(&mcp), names(0));
    }

    #[test]
    fn opencode_forwards_other_events_as_they_are() {
        let r = request(
            TerminalId(1),
            AgentKind::OpenCode,
            None,
            b"{\"type\":\"x\"}",
            0,
        );
        assert!(matches!(
            r,
            Some(Request::AgentEvent { status: None, raw: Some(ref raw), .. }) if raw == "{\"type\":\"x\"}"
        ));
        assert_eq!(
            request(TerminalId(1), AgentKind::OpenCode, None, b"nope", 0),
            None
        );
    }

    #[test]
    fn an_opencode_snapshot_sends_an_info_and_no_event() {
        let marker = "MARKER-SECRET";
        let snapshot = serde_json::json!({
            "sessionID": "ses_root", "v": 1, "title": "Redesign the TUI", "version": "2.4.4",
            "provider": {"name": "Anthropic", "modelID": "claude-sonnet-5-5", "variant": "medium",
                         "apiKey": marker},
            "context": {
                "tokens": {"input": 100, "output": 20, "reasoning": 3,
                           "cache": {"read": 4000, "write": 50}},
                "limit": 1_000_000,
            },
            "mcp": [{"name": "context7", "status": "connected", "error": marker}],
            "subagents": [{
                "id": "ses_child", "depth": 1, "title": "Review the spec", "agent": "reviewer",
                "status": "failed", "created": 5, "idle": 6, "prompt": marker,
            }],
            "prompt": marker,
        });
        let doc = serde_json::json!({"type": "deck.snapshot", "data": snapshot});
        // A snapshot changes no status: no `AgentEvent` is sent for it, with the event's
        // name on the command line or without.
        let payload = doc.to_string();
        for event in [Some("deck.snapshot"), None] {
            let sent = request(
                TerminalId(3),
                AgentKind::OpenCode,
                event,
                payload.as_bytes(),
                7,
            );
            assert_eq!(sent, None);
        }
        let sent = opencode_info(TerminalId(3), &doc, 7);
        assert!(!format!("{sent:?}").contains(marker), "{sent:?}");
        let child = Subagent {
            id: "ses_child".into(),
            depth: 1,
            title: Some("Review the spec".into()),
            agent: Some("reviewer".into()),
            model: None,
            effort: None,
            tokens: None,
            status: SubagentStatus::Failed,
            started_ms: 5,
            ended_ms: Some(6),
            conversation: None,
        };
        assert_eq!(
            sent,
            Some(Request::AgentInfo {
                terminal: TerminalId(3),
                kind: AgentKind::OpenCode,
                // The root session: the daemon drops a snapshot of another one.
                session_id: Some("ses_root".into()),
                update: Update {
                    changes: vec![
                        Change::Title(Some("Redesign the TUI".into())),
                        Change::Version(Some("2.4.4".into())),
                        Change::Context(Some(Context {
                            used: 4173,
                            window: 1_000_000,
                        })),
                        Change::Mcp(Some(vec![deck_core::agent_info::McpServer {
                            name: "context7".into(),
                            status: McpStatus::Connected,
                        }])),
                        Change::Provider(None),
                        Change::Provider(Some(Provider {
                            name: Some("Anthropic".into()),
                            model: Some("Sonnet 5.5".into()),
                            effort: Some("medium".into()),
                            id: None,
                        })),
                        Change::Subagents(vec![child]),
                        Change::Shown(None),
                    ],
                },
            })
        );
        // A snapshot of a format deck does not read sends nothing at all.
        let mut newer = doc.clone();
        newer["data"]["v"] = 2.into();
        assert_eq!(opencode_info(TerminalId(3), &newer, 7), None);
        let payload = newer.to_string();
        let event = request(
            TerminalId(3),
            AgentKind::OpenCode,
            None,
            payload.as_bytes(),
            7,
        );
        assert_eq!(event, None);
        let bare = serde_json::json!({"type": "deck.snapshot"});
        assert_eq!(opencode_info(TerminalId(3), &bare, 7), None);
        // Neither does one that does not say whose it is: the daemon could not tell a
        // snapshot of the terminal's session from another's.
        for session in [Value::Null, " ".into(), 7.into(), "s".repeat(500).into()] {
            let mut anonymous = doc.clone();
            anonymous["data"]["sessionID"] = session;
            assert_eq!(opencode_info(TerminalId(3), &anonymous, 7), None);
        }
        let mut anonymous = doc.clone();
        anonymous["data"]
            .as_object_mut()
            .unwrap()
            .remove("sessionID");
        assert_eq!(opencode_info(TerminalId(3), &anonymous, 7), None);
        let payload = anonymous.to_string();
        let event = request(
            TerminalId(3),
            AgentKind::OpenCode,
            None,
            payload.as_bytes(),
            7,
        );
        assert_eq!(event, None);
        // No other event of the plugin tells the agent column anything, a snapshot's
        // fields in it or not.
        for kind in ["session.status", "deck.text", "session.created"] {
            let mut other = doc.clone();
            other["type"] = kind.into();
            assert_eq!(opencode_info(TerminalId(3), &other, 7), None, "{kind}");
            let payload = other.to_string();
            let event = request(
                TerminalId(3),
                AgentKind::OpenCode,
                None,
                payload.as_bytes(),
                7,
            );
            assert!(matches!(event, Some(Request::AgentEvent { .. })), "{kind}");
        }
    }

    #[test]
    fn an_opencode_tool_or_text_event_sends_only_its_line() {
        let marker = "MARKER-SECRET";
        let tool = serde_json::json!({"type": "session.tool.called", "data": {
            "sessionID": "s1", "id": "c1", "name": "write",
            "input": {"filePath": "/x/a.rs", "content": marker, "command": format!("ls\n{marker}")},
        }});
        let text = serde_json::json!({"type": "deck.text", "data": {
            "sessionID": "s1", "text": format!("done\n{marker}"),
        }});
        for doc in [tool, text] {
            let sent = request(
                TerminalId(1),
                AgentKind::OpenCode,
                None,
                doc.to_string().as_bytes(),
                0,
            );
            assert!(sent.is_some());
            assert!(!format!("{sent:?}").contains(marker), "{sent:?}");
        }
    }

    #[test]
    fn a_tool_event_sends_its_line_and_nothing_of_the_input() {
        let payload = serde_json::json!({
            "hook_event_name": "PreToolUse",
            "session_id": "abc",
            "tool_name": "Bash",
            "tool_input": {"command": "curl -H 'Authorization: sk-secret' x", "description": "Fetch the page"},
            "agent_id": "a1",
            "agent_type": "worker",
        })
        .to_string();
        let sent = request(
            TerminalId(2),
            AgentKind::Claude,
            None,
            payload.as_bytes(),
            99,
        );
        assert_eq!(
            sent,
            Some(Request::AgentEvent {
                terminal: TerminalId(2),
                kind: AgentKind::Claude,
                status: Some(AgentStatus::Working),
                session_id: Some("abc".into()),
                prompt: None,
                raw: None,
                activity: Activity::Set("worker: fetch the page".into()),
                at_ms: 99,
            })
        );
        assert!(!format!("{sent:?}").contains("sk-secret"));
        // A very long line is cut by the sender already.
        let long = serde_json::json!({
            "hook_event_name": "Stop",
            "last_assistant_message": format!("{}\nmore", "z".repeat(600)),
        })
        .to_string();
        let Some(Request::AgentEvent {
            activity: Activity::Set(line),
            ..
        }) = request(TerminalId(2), AgentKind::Claude, None, long.as_bytes(), 1)
        else {
            panic!("no line");
        };
        assert_eq!(line, "z".repeat(deck_core::agents::ACTIVITY_MAX));
    }

    fn words(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn a_parse_error_answers_antigravity_pre_tool_use_only() {
        assert!(wants_allow(&words(&[
            "--agent",
            "antigravity",
            "--event",
            "PreToolUse",
            "--bogus"
        ])));
        assert!(wants_allow(&words(&[
            "--agent=antigravity",
            "--event=PreToolUse"
        ])));
        assert!(!wants_allow(&words(&[
            "--agent",
            "antigravity",
            "--event",
            "Stop"
        ])));
        assert!(!wants_allow(&words(&[
            "--agent",
            "claude",
            "--event",
            "PreToolUse"
        ])));
        assert!(!wants_allow(&words(&[
            "--agent",
            "antigravity",
            "--event",
            "PreToolUse",
            "--help"
        ])));
        assert!(!wants_allow(&words(&["--agent", "antigravity"])));
    }
}
