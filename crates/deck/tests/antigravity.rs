//! Antigravity (`agy`), end to end: a fake agent on `PATH`, hook events through
//! `deck agent-event`, the new-panel dialog and the restore column, all on a scratch `HOME` with
//! fixture transcripts. No real `agy`, account or transcript of the user's is used.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use support::{Harness, TIMEOUT, ToastLevel, wait_until};

const SIZE: (u16, u16) = (100, 24);
const PREFIX: &[u8] = b"\x1b ";
const ENTER: &str = "\r";
const ESC: &str = "\x1b";
const UUID: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
/// The sidebar's status slot, before the one-cell margin.
const STATUS: usize = 25;

/// A scratch `HOME`, a `bin` on `PATH` and the directory a cached conversation is in.
struct Sandbox {
    root: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        let root = tempfile::Builder::new()
            .prefix("ag")
            .tempdir_in("/tmp")
            .unwrap();
        let sandbox = Self { root };
        for dir in ["home", "home/claude", "home/opencode", "bin", "workspace"] {
            fs::create_dir_all(sandbox.path(dir)).unwrap();
        }
        sandbox
    }

    /// Paths are canonical: the directories a process sees are.
    fn path(&self, name: &str) -> PathBuf {
        fs::canonicalize(self.root.path()).unwrap().join(name)
    }

    fn builder(&self, size: (u16, u16)) -> support::Builder {
        let path = self.path("bin").display().to_string();
        Harness::builder(size)
            .config_unset("sidebar")
            .env("HOME", &self.path("home").display().to_string())
            // Never let the developer's Claude or OpenCode sessions leak into the dialog.
            .env(
                "CLAUDE_CONFIG_DIR",
                &self.path("home/claude").display().to_string(),
            )
            .env(
                "OPENCODE_CONFIG_DIR",
                &self.path("home/opencode").display().to_string(),
            )
            .env(
                "XDG_DATA_HOME",
                &self.path("home/data").display().to_string(),
            )
            .env(
                "XDG_CONFIG_HOME",
                &self.path("home/config").display().to_string(),
            )
            .env("PATH", &path)
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.path("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// A fake `agy`: it prints, records its start and waits for a line, like a real session.
    fn agy(&self) {
        let rec = self.path("bin/agy.rec");
        self.script(
            "agy",
            &format!(
                "printf '%s|%s\\n' \"$(pwd -P)\" \"$*\" >> '{}'\necho agent-ready\nread line\n",
                rec.display()
            ),
        );
    }

    /// A fake `opencode` that lists no session, so the OpenCode column is ready and empty.
    fn empty_opencode(&self) {
        self.script(
            "opencode",
            "if [ \"$1\" = api ]; then\n  printf '%s\\n' '{\"data\":[],\"cursor\":null}'\n  exit 0\nfi\nread line\n",
        );
    }

    /// The recorded starts of a fake agent.
    fn starts(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.path(&format!("bin/{name}.rec")))
            .map(|text| text.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }

    fn wait_start(&self, name: &str) -> String {
        wait_until(&format!("a start of {name}"), TIMEOUT, || {
            !self.starts(name).is_empty()
        });
        self.starts(name).remove(0)
    }

    /// Antigravity's cache and the transcript of conversation `id`, `age` seconds old.
    fn session(&self, id: &str, title: &str, workspace: &str, age: u64) {
        let data = self.path("home/.gemini/antigravity-cli");
        let cache = data.join("cache/last_conversations.json");
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        let mut map = serde_json::Map::new();
        map.insert(workspace.to_string(), Value::String(id.into()));
        fs::write(&cache, Value::Object(map).to_string()).unwrap();
        let transcript = data
            .join("brain")
            .join(id)
            .join(".system_generated/logs/transcript.jsonl");
        fs::create_dir_all(transcript.parent().unwrap()).unwrap();
        fs::write(
            &transcript,
            format!("{{\"type\":\"USER_INPUT\",\"content\":\"{title}\"}}\n"),
        )
        .unwrap();
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&transcript)
            .unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(age))
            .unwrap();
    }
}

fn rows(h: &Harness) -> Vec<String> {
    h.rows()
}

/// The terminal of the first panel, from `deck ls --json`.
fn terminal_id(h: &Harness) -> u64 {
    let out = h.run_deck(&["ls", "--json"]);
    let doc: Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    doc["sessions"][0]["spaces"][0]["panels"][0]["terminals"][0]["id"]
        .as_u64()
        .unwrap()
}

fn agent_json(h: &Harness) -> Value {
    let out = h.run_deck(&["ls", "--json"]);
    let doc: Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    doc["sessions"][0]["spaces"][0]["panels"][0]["terminals"][0]["agent"].clone()
}

/// The row of the first panel: under the sidebar's padding row, the header, its blank row and
/// the space's row.
const PANEL: usize = 4;

/// The status glyph of the first panel's row.
fn status_cell(h: &Harness) -> Option<char> {
    rows(h).get(PANEL)?.chars().nth(STATUS)
}

/// The activity line under the first panel's row, from column 4 to the margin.
fn activity_line(h: &Harness) -> String {
    rows(h)
        .get(PANEL + 1)
        .map_or("", String::as_str)
        .chars()
        .take(28)
        .skip(5)
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Runs `deck agent-event --agent antigravity --event <event>` the way a hook does.
fn agent_event(h: &Harness, terminal: u64, event: &str, payload: &Value) -> Vec<u8> {
    let mut cmd =
        h.home()
            .deck_command(&["agent-event", "--agent", "antigravity", "--event", event]);
    let mut child = cmd
        .env("DECK_TERMINAL_ID", terminal.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    out.stdout
}

fn prefixed(h: &mut Harness, key: &str) {
    h.send_bytes(PREFIX);
    h.send_keys(key);
}

#[test]
fn agy_hook_events_move_the_status_and_the_activity_line() {
    let sb = Sandbox::new();
    sb.agy();
    let mut h = sb
        .builder(SIZE)
        .env("DECK_TEST_AGENT_POLL_MS", "100")
        .deck();
    h.wait_for_shell(TIMEOUT);
    h.send_keys("agy\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    wait_until("process detection", TIMEOUT, || {
        let agent = agent_json(&h);
        agent["kind"] == "antigravity" && agent["source"] == "process"
    });
    let starts = |h: &Harness| rows(h)[PANEL].starts_with("  ✦  ");
    wait_until("the program icon", TIMEOUT, || starts(&h));

    // PreInvocation: working, with the first prompt and the thinking line.
    let mut start = serde_json::json!({
        "conversationId": UUID,
        "lastUserInput": "Fix the login redirect\nsecond line",
    });
    assert!(agent_event(&h, terminal, "PreInvocation", &start).is_empty());
    wait_until("working from the hook", TIMEOUT, || {
        let agent = agent_json(&h);
        agent["status"] == "working"
            && agent["source"] == "hooks"
            && agent["activity"] == "thinking"
            && agent["session_id"] == UUID
    });
    assert!(starts(&h), "the program slot keeps ✦");
    wait_until("the activity line", TIMEOUT, || {
        activity_line(&h) == "thinking"
    });
    h.capture("agy-working");

    // An ask_question PreToolUse: waiting, and the decision that lets the tool run.
    let ask = serde_json::json!({
        "conversationId": UUID,
        "toolCall": {
            "name": "ask_question",
            "args": { "questions": [{ "question": "Which database?\nmore text" }] },
        },
    });
    assert_eq!(
        String::from_utf8_lossy(&agent_event(&h, terminal, "PreToolUse", &ask)),
        "{\"decision\":\"allow\"}\n"
    );
    wait_until("waiting on the question", TIMEOUT, || {
        let agent = agent_json(&h);
        agent["status"] == "waiting" && agent["activity"] == "asking: Which database?"
    });
    wait_until("the waiting mark", TIMEOUT, || status_cell(&h) == Some('!'));
    wait_until("the activity line", TIMEOUT, || {
        activity_line(&h) == "asking: Which databas…"
    });
    assert!(starts(&h));
    h.capture("agy-waiting");

    // A subagent runs its own hooks in this terminal, with an id of its own and this
    // conversation as its root (as `agy` 1.5.23 does): its `PreToolUse` still gets the
    // decision, and none of its events moves the agent's status, line or session id. Each
    // command returns once the daemon answered, so the state is read right after.
    let child = |extra: Value| {
        let mut doc = serde_json::json!({
            "conversationId": "5b1d3a5e-0000-4000-8000-000000000002",
            "rootConversationId": UUID,
            "lastUserInput": "",
        });
        if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        doc
    };
    let before = agent_json(&h);
    assert!(agent_event(&h, terminal, "SessionStart", &child(Value::Null)).is_empty());
    let tool = serde_json::json!({"toolCall": {"name": "send_message", "args": {}}});
    assert_eq!(
        String::from_utf8_lossy(&agent_event(&h, terminal, "PreToolUse", &child(tool))),
        "{\"decision\":\"allow\"}\n"
    );
    let idle = serde_json::json!({"fullyIdle": true});
    assert!(agent_event(&h, terminal, "Stop", &child(idle)).is_empty());
    let after = agent_json(&h);
    assert_eq!(after["session_id"], UUID);
    assert_eq!(
        (&after["status"], &after["activity"]),
        (&before["status"], &before["activity"])
    );

    // Stop with fullyIdle: the turn is over.
    start = serde_json::json!({"conversationId": UUID, "fullyIdle": true});
    assert!(agent_event(&h, terminal, "Stop", &start).is_empty());
    wait_until("idle", TIMEOUT, || {
        let agent = agent_json(&h);
        agent["status"] == "idle" && agent["activity"] == "done"
    });
    wait_until("the idle dot", TIMEOUT, || status_cell(&h) == Some('●'));
    wait_until("the activity line", TIMEOUT, || activity_line(&h) == "done");
    h.capture("agy-idle");

    // The fake agent answers its line and leaves; the hook state clears after it.
    h.send_keys(ENTER);
    wait_until("the agent is gone", TIMEOUT, || agent_json(&h).is_null());
}

#[test]
fn the_new_panel_dialog_starts_agy_and_a_missing_one_flashes() {
    let sb = Sandbox::new();
    sb.agy();
    sb.empty_opencode();
    let mut h = sb.builder(SIZE).deck();
    h.wait_for_shell(TIMEOUT);
    prefixed(&mut h, "s");
    // The new-panel dialog's last row: the icon, the name, the digit at the right.
    wait_until("the Antigravity row", TIMEOUT, || {
        rows(&h).iter().any(|row| {
            row.find("✦  Antigravity")
                .is_some_and(|at| row[at..].trim_end().ends_with(" 4"))
        })
    });
    h.capture("new-menu-antigravity");
    h.send_keys("4");
    h.wait_for_text("agent-ready", TIMEOUT);
    wait_until("the antigravity row", TIMEOUT, || {
        rows(&h).iter().any(|row| row.starts_with("  ✦  "))
    });
    h.capture("new-menu-started-agy");

    // Without the program the daemon refuses and the client shows the exact text in a toast.
    let missing = Sandbox::new();
    let mut h = missing.builder(SIZE).deck();
    h.wait_for_shell(TIMEOUT);
    prefixed(&mut h, "s");
    h.wait_for_text("Antigravity", TIMEOUT);
    h.send_keys("4");
    let flash = "\"agy\" not found in PATH (set [agents.antigravity] command)";
    let toast = h.wait_for_toast(flash, TIMEOUT);
    h.capture("new-menu-agy-missing");
    assert_eq!(toast.level, ToastLevel::Error);
    assert_eq!(toast.text(), flash);
    assert_eq!(h.toasts().len(), 1, "one toast: {}", h.screen_text());
}

#[test]
fn the_restore_column_lists_and_resumes_the_conversation() {
    let sb = Sandbox::new();
    sb.agy();
    sb.empty_opencode();
    let workspace = sb.path("workspace");
    sb.session(
        UUID,
        "Import antigravity",
        &workspace.display().to_string(),
        4 * 3600,
    );

    // The third group of the list, the only one with a session: it is the selected one. The
    // wait is on the whole list in its places, so a frame read while it is redrawn after a
    // late answer is never taken for it.
    let loaded = |h: &Harness| {
        h.wait_for_list("every agent's answer", TIMEOUT, |list| {
            list.heading("Antigravity 1")
                .is_some_and(|(row, _)| row == list.first_row + 6)
                && list.heading("Claude Code 0").is_some()
                && list.heading("OpenCode 0").is_some()
                && list.rows.len() == 1
                && list.rows.first().is_some_and(|r| r.selected)
                && list.notes == ["no sessions", "no sessions"]
                && list.band.starts_with("resume enter")
        })
    };
    let mut h = sb.builder(SIZE).deck();
    h.wait_for_shell(TIMEOUT);
    prefixed(&mut h, "u");
    let list = loaded(&h);
    assert_eq!(list.labels(), ["Import antigravity"]);
    let row = &list.rows[0];
    assert!(row.selected, "{list:?}");
    assert!(row.detail.ends_with("workspace    4h"), "{list:?}");
    assert_eq!(row.row, list.heading("Antigravity").unwrap().0 + 1);
    assert_eq!(list.notes, ["no sessions", "no sessions"]);
    h.capture("restore-antigravity-wide");
    h.send_keys(ESC);
    h.wait_for_no_list(TIMEOUT);
    drop(h);

    // Narrow: the same list in a narrower dialog; Tab has no other agent to go to.
    let mut h = sb.builder((50, 24)).deck();
    h.wait_for_text("«", TIMEOUT);
    prefixed(&mut h, "u");
    let list = loaded(&h);
    // The title is cut two columns before the directory, which has half of the text's.
    assert_eq!(list.labels(), ["Import antigra…"]);
    assert!(list.rows[0].detail.ends_with("   4h"), "{list:?}");
    h.send_keys("\t");
    h.send_keys("\x1b[Z");
    h.wait_for_selected_row("Import antigra…", TIMEOUT);
    h.capture("restore-antigravity-narrow");
    h.send_keys(ENTER);
    let start = sb.wait_start("agy");
    assert_eq!(
        start,
        format!("{}|--conversation {UUID}", workspace.display())
    );
    wait_until("the resumed panel", TIMEOUT, || {
        rows(&h).iter().any(|row| row.starts_with("  ✦  "))
    });
    h.capture("restore-antigravity-resumed");
    // The fake agent waits; nothing else was resumed.
    sleep(Duration::from_millis(100));
    assert_eq!(sb.starts("agy").len(), 1);
}
