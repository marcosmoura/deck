//! Agent status, end to end: the real `deck` in a PTY, with fake `#!/bin/sh` agents on `PATH`
//! (no real agent and no `node` is needed).

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;

use deck_core::agents::{AgentKind, AgentStatus};
use deck_core::model::TerminalId;
use deck_core::protocol::{
    ClientMsg, FrameReader, PROTOCOL_VERSION, Request, Response, Role, ServerMsg, encode,
};
use serde_json::Value;
use support::{Harness, TIMEOUT, wait_until};

const SIZE: (u16, u16) = (100, 24);
/// The sidebar's rows: the padding row, the header and a blank row, then the space on row 3
/// and its first panel on row 4.
const SPACE: usize = 3;
const PANEL: usize = 4;
const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
const ENTER: &str = "\r";
const PREFIX: &[u8] = b"\x1b ";

/// A directory with a fake agent named `name`: it prints, then waits for a line on stdin.
fn fake_agent(name: &str) -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("ag")
        .tempdir_in("/tmp")
        .unwrap();
    let script = dir.path().join(name);
    fs::write(&script, "#!/bin/sh\necho agent-ready\nread line\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// `deck` with the sidebar on, a fast detection tick and `bin` first on the shell's `PATH`.
fn attached(bin: &tempfile::TempDir) -> Harness {
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .env("PATH", &path)
        .env("DECK_TEST_AGENT_POLL_MS", "100")
        .deck();
    h.wait_for_shell(TIMEOUT);
    h
}

fn rows(h: &Harness) -> Vec<String> {
    h.rows()
}

/// The sidebar's status slot (column 25, before the margin) of the row of the first panel.
fn status_cell(h: &Harness) -> Option<char> {
    Some(h.cell(PANEL, 25).ch)
}

fn wait_status(h: &Harness, what: &str, accept: impl Fn(char) -> bool) {
    wait_until(what, TIMEOUT, || status_cell(h).is_some_and(&accept));
}

fn is_spinner(c: char) -> bool {
    SPINNER.contains(&c)
}

fn terminal_id(h: &Harness) -> TerminalId {
    let out = h.run_deck(&["ls", "--json"]);
    let doc: Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    TerminalId(
        doc["sessions"][0]["spaces"][0]["panels"][0]["terminals"][0]["id"]
            .as_u64()
            .unwrap(),
    )
}

fn agent_json(h: &Harness) -> Value {
    let out = h.run_deck(&["ls", "--json"]);
    let doc: Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    doc["sessions"][0]["spaces"][0]["panels"][0]["terminals"][0]["agent"].clone()
}

/// Sends an `AgentEvent` to the daemon of `h`, like the hooks of a later sub-spec will.
fn event(h: &Harness, terminal: TerminalId, status: AgentStatus, session_id: &str) {
    let mut stream = UnixStream::connect(h.home().socket()).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let hello = ClientMsg::Hello {
        version: PROTOCOL_VERSION,
        role: Role::Control,
        cwd: std::env::temp_dir(),
        env: Vec::new(),
        colors: None,
    };
    let request = ClientMsg::Request(Request::AgentEvent {
        terminal,
        kind: AgentKind::Claude,
        status: Some(status),
        session_id: Some(session_id.into()),
        prompt: Some("refactor the layout engine".into()),
        raw: None,
        activity: deck_core::agents::Activity::Keep,
        at_ms: 0,
    });
    stream.write_all(&encode(&hello).unwrap()).unwrap();
    stream.write_all(&encode(&request).unwrap()).unwrap();
    let mut reader = FrameReader::new();
    let mut buf = [0u8; 16 * 1024];
    loop {
        while let Some(msg) = reader.next_message::<ServerMsg>().unwrap() {
            if let ServerMsg::Response(response) = msg {
                assert_eq!(response, Response::Ok);
                return;
            }
        }
        match stream.read(&mut buf).unwrap() {
            0 => panic!("the daemon closed the connection"),
            n => reader.push(&buf[..n]),
        }
    }
}

/// Runs `deck agent-event --agent claude` the way a Claude Code hook does.
fn hook(h: &Harness, terminal: TerminalId, payload: &Value) {
    let mut cmd = h.home().deck_command(&["agent-event", "--agent", "claude"]);
    let mut child = cmd
        .env("DECK_TERMINAL_ID", terminal.0.to_string())
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

/// What the OpenCode plugin runs for one event: `deck agent-event --agent opencode --event
/// <type>` with the event on stdin.
fn opencode_event(h: &Harness, terminal: TerminalId, event: &Value) {
    let kind = event["type"].as_str().unwrap();
    let mut cmd = h
        .home()
        .deck_command(&["agent-event", "--agent", "opencode", "--event", kind]);
    let mut child = cmd
        .env("DECK_TERMINAL_ID", terminal.0.to_string())
        .stdin(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn opencode_events_set_the_status_and_the_line() {
    let bin = fake_agent("opencode");
    let mut h = attached(&bin);
    h.send_keys("opencode\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    // OpenCode v2.4 marks a turn with `session.execution.*`.
    let turn = |s: &str| serde_json::json!({"type": format!("session.execution.{s}"), "data": {"sessionID": "ses_1"}});

    opencode_event(&h, terminal, &turn("started"));
    wait_until("working from hooks", TIMEOUT, || {
        let a = agent_json(&h);
        a["status"] == "working" && a["source"] == "hooks"
    });
    assert_eq!(agent_json(&h)["activity"], "thinking");

    opencode_event(
        &h,
        terminal,
        &serde_json::json!({"type": "session.tool.called", "data": {"sessionID": "ses_1", "id": "call_1", "name": "shell", "input": {"command": "cargo test"}}}),
    );
    wait_until("the tool line", TIMEOUT, || {
        agent_json(&h)["activity"] == "running cargo test"
    });

    opencode_event(
        &h,
        terminal,
        &serde_json::json!({"type": "deck.text", "data": {"sessionID": "ses_1", "text": "All tests pass"}}),
    );
    opencode_event(&h, terminal, &turn("succeeded"));
    wait_until("idle with the last text", TIMEOUT, || {
        let a = agent_json(&h);
        a["status"] == "idle" && a["activity"] == "All tests pass"
    });

    // A question for the user is a form.
    opencode_event(
        &h,
        terminal,
        &serde_json::json!({"type": "form.created", "data": {"form": {"id": "frm_1", "sessionID": "ses_1", "title": "Pick a model"}}}),
    );
    wait_until("waiting on the question", TIMEOUT, || {
        let a = agent_json(&h);
        a["status"] == "waiting" && a["activity"] == "asking: Pick a model"
    });
}

#[test]
fn a_hook_sequence_shows_its_activity_in_ls() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    let wait_line = |want: &str| {
        wait_until(want, TIMEOUT, || agent_json(&h)["activity"] == want);
    };
    let base = |name: &str| serde_json::json!({"hook_event_name": name, "session_id": "s1"});

    let mut prompt = base("UserPromptSubmit");
    prompt["prompt"] = "fix it".into();
    hook(&h, terminal, &prompt);
    wait_line("thinking");

    let mut tool = base("PreToolUse");
    tool["tool_name"] = "Bash".into();
    tool["tool_input"] =
        serde_json::json!({"command": "cargo test", "description": "Run the tests"});
    hook(&h, terminal, &tool);
    wait_line("run the tests");
    hook(&h, terminal, &base("PostToolUse"));
    // PostToolUse keeps the line; the status is still working.
    wait_until("working", TIMEOUT, || agent_json(&h)["status"] == "working");
    assert_eq!(agent_json(&h)["activity"], "run the tests");

    let mut stop = base("Stop");
    stop["last_assistant_message"] = "## Done with **the fix**\nmore text".into();
    hook(&h, terminal, &stop);
    wait_line("Done with the fix");
    assert_eq!(agent_json(&h)["status"], "idle");

    hook(&h, terminal, &base("SessionEnd"));
    wait_until("the agent is gone", TIMEOUT, || {
        agent_json(&h)["activity"].is_null()
    });
}

/// The sidebar's line under the first panel's row, from column 4 to the margin.
fn activity_line(h: &Harness) -> String {
    let rows = rows(h);
    let line: String = rows
        .get(PANEL + 1)
        .map_or("", String::as_str)
        .chars()
        .take(28)
        .collect();
    line.chars()
        .skip(5)
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[test]
fn a_hook_sequence_changes_the_activity_line_in_the_sidebar() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    let wait_line = |want: &str| {
        wait_until(want, TIMEOUT, || activity_line(&h) == want);
    };
    let base = |name: &str| serde_json::json!({"hook_event_name": name, "session_id": "s1"});

    let mut prompt = base("UserPromptSubmit");
    prompt["prompt"] = "fix it".into();
    hook(&h, terminal, &prompt);
    wait_line("thinking");
    assert!(
        rows(&h)[PANEL].starts_with("  ✻  "),
        "the row stays: {}",
        rows(&h)[PANEL]
    );
    h.capture("activity-thinking");

    let mut tool = base("PreToolUse");
    tool["tool_name"] = "Bash".into();
    tool["tool_input"] =
        serde_json::json!({"command": "cargo test", "description": "Run the tests"});
    hook(&h, terminal, &tool);
    wait_line("run the tests");
    h.capture("activity-tool");

    let mut ask = base("PermissionRequest");
    ask["tool_name"] = "Bash".into();
    ask["tool_input"] = serde_json::json!({"command": "rm -rf target"});
    hook(&h, terminal, &ask);
    // Cut with an ellipsis before the sidebar's margin.
    wait_line("needs permission: run…");
    h.capture("activity-permission");

    let mut stop = base("Stop");
    stop["last_assistant_message"] = "All 12 tests pass\nmore text".into();
    hook(&h, terminal, &stop);
    wait_line("All 12 tests pass");
    h.capture("activity-finished");

    // The hook agent ends: its activity is gone and the last message leaves the screen. The
    // fake `claude` still runs, so row 4 may show a process-detected status word or nothing.
    hook(&h, terminal, &base("SessionEnd"));
    wait_until("no activity", TIMEOUT, || {
        agent_json(&h)["activity"].is_null() && !rows(&h)[PANEL + 1].contains("All 12 tests pass")
    });
}

/// The filled look of the spec's reference (a terminal that tells Catppuccin Mocha's colours):
/// the active panel's row is selected on both of its lines, and its icon, its status mark
/// and its activity line keep their own colours. The same in the collapsed strip.
#[test]
fn the_active_row_of_an_agent_is_selected_on_both_of_its_lines() {
    use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
    let rgb = |r, g, b| Color::Spec(Rgb { r, g, b });
    let (panel, selected) = (rgb(0x25, 0x25, 0x36), rgb(0x36, 0x37, 0x49));
    let (muted, claude) = (rgb(0x93, 0x99, 0xb2), rgb(0xd9, 0x77, 0x57));
    let (accent, warning) = (support::ACCENT, Color::Indexed(3));
    let text = Color::Named(NamedColor::Foreground);

    let bin = fake_agent("claude");
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .colors((0xcd, 0xd6, 0xf4), (0x1e, 0x1e, 0x2e))
        .env("PATH", &path)
        .env("DECK_TEST_AGENT_POLL_MS", "100")
        .deck();
    h.wait_for_shell(TIMEOUT);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    let mut prompt = serde_json::json!({"hook_event_name": "UserPromptSubmit", "session_id": "s1"});
    prompt["prompt"] = "fix it".into();
    hook(&h, terminal, &prompt);
    wait_until("thinking", TIMEOUT, || activity_line(&h) == "thinking");
    wait_status(&h, "the working spinner", is_spinner);

    // Both lines: the `selected` shade to the surface's edge (the sidebar's 28 columns and
    // its separator column, which stays blank) and the accent bar in column 0.
    for y in [PANEL, PANEL + 1] {
        assert!((0..29).all(|x| h.cell(y, x).bg == selected), "row {y}");
        assert_eq!((h.cell(y, 0).ch, h.cell(y, 0).fg), ('┃', accent), "row {y}");
        assert_eq!(h.cell(y, 28).ch, ' ', "row {y}: the separator column");
        assert!(h.is_background(h.cell(y, 29).bg), "row {y}: the gap");
        assert_eq!(h.separator_column(y), Some(28), "row {y}");
        assert!(h.is_active_row(y), "row {y}");
    }
    for y in [SPACE, PANEL + 2] {
        assert!((0..29).all(|x| h.cell(y, x).bg == panel), "row {y}");
        assert_eq!(h.cell(y, 0).ch, ' ', "row {y}");
    }
    // The name bold in the text colour; Claude's icon, the spinner and the line in their own.
    let name = h.cell(PANEL, 5);
    assert_eq!((name.ch, name.fg, name.bold()), ('f', text, true));
    assert_eq!((h.cell(PANEL, 2).ch, h.cell(PANEL, 2).fg), ('✻', claude));
    assert_eq!(h.cell(PANEL, 25).fg, accent);
    let line = h.cell(PANEL + 1, 5);
    assert_eq!((line.ch, line.fg, line.bold()), ('t', muted, false));
    h.capture("filled-active-activity");

    // The agent waits: its mark and its line turn to the warning colour, on the same shade.
    event(&h, terminal, AgentStatus::Waiting, "s1");
    wait_status(&h, "the waiting mark", |c| c == '!');
    wait_until("the warning line", TIMEOUT, || {
        h.cell(PANEL + 1, 5).fg == warning
    });
    assert_eq!(h.cell(PANEL, 25).fg, warning);
    assert!((0..29).all(|x| h.cell(PANEL + 1, x).bg == selected));
    h.capture("filled-active-waiting");

    // Collapsed: the terminal's entry is the selected one, with its mark in its own colour.
    h.send_keys("\x1b[<0;2;2M\x1b[<0;2;2m");
    wait_until("the collapsed strip", TIMEOUT, || {
        h.separator_column(0) == Some(9) && h.cell(SPACE, 0).ch == '┃'
    });
    assert!((0..10).all(|x| h.cell(SPACE, x).bg == selected));
    assert!(h.is_background(h.cell(SPACE, 10).bg));
    assert_eq!(h.cell(SPACE, 0).fg, accent);
    assert_eq!((h.cell(SPACE, 3).ch, h.cell(SPACE, 3).fg), ('!', warning));
    let number = h.cell(SPACE, 6);
    assert_eq!((number.ch, number.fg, number.bold()), ('1', text, true));
    assert!((0..10).all(|x| h.cell(PANEL, x).bg == panel));
    h.capture("filled-collapsed-active");
}

#[test]
fn a_fake_agent_is_detected_by_its_process() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    assert_eq!(status_cell(&h), Some(' '));

    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    // It just printed: the spinner.
    wait_status(&h, "the spinner", is_spinner);
    h.capture("process-detect-active");
    // Then nothing for two seconds: the quiet circle.
    wait_status(&h, "the quiet circle", |c| c == '○');
    h.capture("process-detect");
    assert_eq!(agent_json(&h)["kind"], "claude");
    assert_eq!(agent_json(&h)["source"], "process");
    assert_eq!(agent_json(&h)["status"], "quiet");

    // Its line ends: the agent exits and the glyph goes.
    h.send_keys(ENTER);
    wait_status(&h, "no glyph", |c| c == ' ');
    assert_eq!(agent_json(&h), Value::Null);
}

#[test]
fn hook_events_show_working_and_waiting_and_typing_answers() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);

    event(&h, terminal, AgentStatus::Working, "s1");
    wait_status(&h, "the working spinner", is_spinner);
    wait_until("the spinner slot and the agent's icon", TIMEOUT, || {
        rows(&h).get(PANEL).is_some_and(|row| {
            let chars: Vec<char> = row.chars().collect();
            chars.get(25).is_some_and(|c| is_spinner(*c))
                && chars
                    .get(0..5)
                    .is_some_and(|s| s.iter().collect::<String>() == "  ✻  ")
        })
    });
    event(&h, terminal, AgentStatus::Waiting, "s1");
    wait_status(&h, "the waiting mark", |c| c == '!');
    wait_until("the mark and the agent's icon", TIMEOUT, || {
        rows(&h)
            .get(PANEL)
            .is_some_and(|row| row.starts_with("  ✻  ") && row.chars().nth(25) == Some('!'))
    });
    h.capture("waiting");
    let agent = agent_json(&h);
    assert_eq!(agent["status"], "waiting");
    assert_eq!(agent["source"], "hooks");
    assert_eq!(agent["session_id"], "s1");

    // Answering the prompt: the agent works again.
    h.send_keys("y");
    wait_status(&h, "the spinner again", is_spinner);
    assert_eq!(agent_json(&h)["status"], "working");

    event(&h, terminal, AgentStatus::Idle, "s1");
    wait_status(&h, "the idle dot", |c| c == '●');
    h.capture("idle");
}

#[test]
fn a_grid_title_shows_the_glyph_and_the_agent() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    // A second terminal turns the panel into a grid with a title row per terminal.
    h.send_bytes(PREFIX);
    h.send_keys("t");
    h.wait_for_tiles(2, TIMEOUT);
    event(&h, terminal, AgentStatus::Waiting, "s1");
    // The agent's icon, its kind and the name, and the status mark at the row's right end.
    wait_until("the title", TIMEOUT, || {
        h.tile(1)
            .is_some_and(|t| t.title.starts_with("1 ✻  claude · ") && t.title.ends_with(" !"))
    });
    h.capture("grid-title");
    use alacritty_terminal::vte::ansi::{Color, Rgb};
    let tile = h.tile(1).unwrap();
    let (row, col, width) = tile.title_row();
    // The mark's slot ends two columns before the row's end, and is bold in the warning
    // colour; the icon is Claude's orange.
    let mark = h.cell(row, col + width - 4);
    assert_eq!(mark.ch, '!');
    assert!(mark.bold(), "{mark:?}");
    assert_eq!(h.text_at(row, col + width - 3, 3), "   ");
    assert_eq!(
        h.cell(row, col + 4).fg,
        Color::Spec(Rgb {
            r: 0xd9,
            g: 0x77,
            b: 0x57
        })
    );
    // The other terminal has its program's icon and no mark.
    assert_eq!(h.tile(2).unwrap().title, "2 ❯  sh");
}

/// Opens a second panel (it takes focus) and returns the names of the project and of the
/// first panel, which is now inactive, and the first panel's terminal.
fn inactive_first_panel(h: &mut Harness) -> (String, String, TerminalId) {
    let terminal = terminal_id(h);
    h.send_bytes(PREFIX);
    h.send_keys("c");
    // The first panel's agent may have a line under it, which moves the second panel down.
    wait_until("a second panel", TIMEOUT, || {
        !h.is_active_row(PANEL) && (h.is_active_row(PANEL + 1) || h.is_active_row(PANEL + 2))
    });
    let out = h.run_deck(&["ls", "--json"]);
    let doc: Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    let project = &doc["sessions"][0]["spaces"][0];
    (
        project["name"].as_str().unwrap().to_string(),
        project["panels"][0]["name"].as_str().unwrap().to_string(),
        terminal,
    )
}

/// The name of the first panel, from `deck ls --json`.
fn panel_name(h: &Harness) -> String {
    let out = h.run_deck(&["ls", "--json"]);
    let doc: Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    doc["sessions"][0]["spaces"][0]["panels"][0]["name"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The bytes the program wrote after the first `from` ones.
fn written_since(h: &Harness, from: usize) -> Vec<u8> {
    h.raw_output().get(from..).unwrap_or_default().to_vec()
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

/// Waits for a line of the daemon's log that has every one of `parts`, in any order.
fn wait_logged(h: &Harness, parts: &[&str]) {
    let log = h.home().log_file();
    let read = || fs::read_to_string(&log).unwrap_or_default();
    let start = std::time::Instant::now();
    while !read()
        .lines()
        .any(|line| line.contains("alert: ") && parts.iter().all(|p| line.contains(p)))
    {
        assert!(
            start.elapsed() < TIMEOUT,
            "no log line with {parts:?} in:\n{}",
            read()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn an_agent_that_needs_you_in_another_panel_is_marked_counted_and_notified() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let (project, _, terminal) = inactive_first_panel(&mut h);

    let before = h.raw_output().len();
    event(&h, terminal, AgentStatus::Working, "s1");
    event(&h, terminal, AgentStatus::Waiting, "s1");
    wait_until("the unseen mark", TIMEOUT, || {
        rows(&h).get(PANEL).is_some_and(|row| row.contains(" •"))
    });
    h.capture("attention");
    // The panel was named after the agent's first prompt by the events.
    let panel = panel_name(&h);
    assert_eq!(panel, "refactor the layout engine");
    let row = rows(&h)[PANEL].clone();
    // The sidebar cuts the long name to its width.
    assert!(row.starts_with("  ✻  refactor the la"), "{row}");
    assert!(
        h.cell(PANEL, 5).bold(),
        "the name of an unseen panel is bold"
    );

    let body = format!("claude needs you · {project} › {panel}");
    let expected = format!("\x1b]9;{body}\x07");
    let written = written_since(&h, before);
    assert!(contains(&written, expected.as_bytes()), "{written:?}");
    // Once only.
    let text = String::from_utf8_lossy(&written).into_owned();
    assert_eq!(text.matches("\x1b]9;").count(), 1, "{text:?}");

    // Focusing the panel clears the mark; the agent still waits.
    h.send_bytes(PREFIX);
    h.send_keys("1");
    wait_until("the mark gone", TIMEOUT, || {
        let r = rows(&h);
        r.get(PANEL).is_some_and(|row| !row.contains('•')) && h.is_active_row(PANEL)
    });
    assert_eq!(status_cell(&h), Some('!'));
    h.capture("attention-seen");
}

#[test]
fn a_system_notification_opens_its_panel_when_clicked() {
    let bin = fake_agent("claude");
    // Fake notifiers that record their arguments and "click" at once: terminal-notifier runs
    // its `-execute` command through `sh`; notify-send prints its `default` action.
    let record = bin.path().join("notified");
    let notifier = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{rec}'\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = -execute ]; then sh -c \"$2\"; fi\n  shift\ndone\n",
        rec = record.display()
    );
    let notify_send = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{rec}'\necho default\n",
        rec = record.display()
    );
    for (name, body) in [
        ("terminal-notifier", &notifier),
        ("notify-send", &notify_send),
    ] {
        let file = bin.path().join(name);
        fs::write(&file, body).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .config("notify", "\"system\"")
        .env("PATH", &path)
        // A desktop session (Linux needs its bus) and not over ssh: deck's own notifier.
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
        .env_remove("SSH_CONNECTION")
        .env_remove("SSH_TTY")
        .env("DECK_TEST_AGENT_POLL_MS", "100")
        .deck();
    h.wait_for_shell(TIMEOUT);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let (project, _, terminal) = inactive_first_panel(&mut h);

    let before = h.raw_output().len();
    event(&h, terminal, AgentStatus::Working, "s1");
    event(&h, terminal, AgentStatus::Waiting, "s1");
    // The click ran `deck focus` on the agent's terminal: its panel is the active one again.
    wait_until("the agent's panel opened by the click", TIMEOUT, || {
        h.is_active_row(PANEL)
    });
    h.capture("system-notification-opened");
    let notified = fs::read_to_string(&record).unwrap();
    let panel = panel_name(&h);
    assert!(
        notified.contains(&format!("claude needs you · {project} › {panel}")),
        "{notified}"
    );
    // The click names the terminal, and asks for deck's window to come forward.
    let id = terminal.0.to_string();
    if cfg!(target_os = "macos") {
        let click = format!("'focus' '--raise' '--session' 'main' '{id}'");
        assert!(notified.contains(&click), "{notified}");
        assert!(notified.contains(&format!("deck-main-{id}")), "{notified}");
    }
    // deck's own notification only: nothing went to the outer terminal.
    assert!(!contains(&written_since(&h, before), b"\x1b]9;"));
    // The log tells the alert's whole story, with ids only.
    let of = format!("terminal {id}");
    wait_logged(&h, &[&of, "waiting, sent to client"]);
    wait_logged(&h, &[&of, "handed to deck's own notification"]);
    wait_logged(&h, &[&format!("focus {id} with raise"), "asked to raise"]);
    wait_logged(&h, &["raise: nothing here can bring the window forward"]);
    let log = fs::read_to_string(h.home().log_file()).unwrap();
    assert!(!log.contains(&panel) && !log.contains("needs you"), "{log}");
}

#[test]
fn a_notification_macos_refuses_is_shown_by_the_terminal() {
    // terminal-notifier without the user's permission: "Notifications are not allowed for
    // this application", status 3.
    let bin = fake_agent("claude");
    let refused = bin.path().join("terminal-notifier");
    fs::write(
        &refused,
        "#!/bin/sh\necho 'Could not request notification permission' >&2\nexit 3\n",
    )
    .unwrap();
    fs::set_permissions(&refused, fs::Permissions::from_mode(0o755)).unwrap();
    let send = bin.path().join("notify-send");
    fs::write(&send, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&send, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let mut h = Harness::builder(SIZE)
        .config_unset("sidebar")
        .config("notify", "\"system\"")
        .env("PATH", &path)
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
        .env_remove("SSH_CONNECTION")
        .env_remove("SSH_TTY")
        .env("DECK_TEST_AGENT_POLL_MS", "100")
        .deck();
    h.wait_for_shell(TIMEOUT);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let (project, _, terminal) = inactive_first_panel(&mut h);
    // The user is elsewhere: focus out, and a new terminal (a grid appears) as the sync point.
    h.send_bytes(b"\x1b[O");
    h.send_bytes(PREFIX);
    h.send_keys("t");
    wait_until("a grid", TIMEOUT, || h.tiles().len() == 2);

    let before = h.raw_output().len();
    event(&h, terminal, AgentStatus::Working, "s1");
    event(&h, terminal, AgentStatus::Waiting, "s1");
    let panel = panel_name(&h);
    let expected = format!("\x1b]9;claude needs you · {project} › {panel}\x07");
    wait_until("the terminal's notification", TIMEOUT, || {
        contains(&written_since(&h, before), expected.as_bytes())
    });
    let of = format!("terminal {}", terminal.0);
    let why = if cfg!(target_os = "macos") {
        "terminal-notifier ended with status 3"
    } else {
        "notify-send ended with status 1"
    };
    wait_logged(
        &h,
        &[
            &of,
            why,
            "shown by the terminal instead",
            "the next focus gain jumps",
        ],
    );
    assert!(!h.is_active_row(PANEL));

    // The terminal's notification is clicked, whenever: the outer terminal gains focus.
    h.send_bytes(b"\x1b[I");
    wait_until("the agent's panel", TIMEOUT, || h.is_active_row(PANEL));
    wait_logged(&h, &[&of, "the terminal got focus back, jumped to"]);
}

#[test]
fn notify_bell_rings_and_none_stays_silent() {
    for (mode, rings) in [("bell", true), ("none", false)] {
        let bin = fake_agent("claude");
        let path = format!(
            "{}:{}",
            bin.path().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut h = Harness::builder(SIZE)
            .config_unset("sidebar")
            .config("notify", &format!("\"{mode}\""))
            .env("PATH", &path)
            .env("DECK_TEST_AGENT_POLL_MS", "100")
            .deck();
        h.wait_for_shell(TIMEOUT);
        h.send_keys("claude\r");
        h.wait_for_text("agent-ready", TIMEOUT);
        let (_, _, terminal) = inactive_first_panel(&mut h);

        let before = h.raw_output().len();
        event(&h, terminal, AgentStatus::Working, "s1");
        event(&h, terminal, AgentStatus::Idle, "s1");
        wait_until("the unseen mark", TIMEOUT, || {
            rows(&h).get(PANEL).is_some_and(|row| row.contains(" •"))
        });
        let written = written_since(&h, before);
        assert_eq!(contains(&written, b"\x07"), rings, "{mode}: {written:?}");
        assert!(!contains(&written, b"\x1b]9;"), "{mode}: {written:?}");
    }
}

#[test]
fn the_active_panel_alerts_only_after_the_outer_terminal_lost_focus() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);

    let before = h.raw_output().len();
    event(&h, terminal, AgentStatus::Working, "s1");
    event(&h, terminal, AgentStatus::Waiting, "s1");
    wait_status(&h, "the waiting mark", |c| c == '!');
    // Looking at it: no mark, no notification.
    assert!(!rows(&h)[PANEL].contains('•'));
    assert!(!contains(&written_since(&h, before), b"\x1b]9;"));

    // Focus out, then in: only the unfocused one notifies. A new terminal (a grid appears)
    // is the sync point: the daemon reads one client's messages in order, so the focus
    // report was handled before the events below.
    h.send_bytes(b"\x1b[O");
    h.send_bytes(PREFIX);
    h.send_keys("t");
    wait_until("a grid", TIMEOUT, || h.tiles().len() == 2);
    let before = h.raw_output().len();
    event(&h, terminal, AgentStatus::Working, "s1");
    event(&h, terminal, AgentStatus::Idle, "s1");
    wait_until("the unseen mark", TIMEOUT, || {
        rows(&h)[PANEL].contains(" •")
    });
    assert!(contains(
        &written_since(&h, before),
        b"\x1b]9;claude finished"
    ));
    h.send_bytes(b"\x1b[I");
    wait_until("the mark gone", TIMEOUT, || !rows(&h)[PANEL].contains('•'));
}

#[test]
fn coming_back_to_the_outer_terminal_after_an_alert_shows_the_panel() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    // A second panel to be in while the agent finishes.
    h.send_bytes(PREFIX);
    h.send_keys("c");
    wait_until("the second panel", TIMEOUT, || h.is_active_row(PANEL + 2));

    // Focus out; the new terminal (a grid appears) is the sync point, as in the test above.
    h.send_bytes(b"\x1b[O");
    h.send_bytes(PREFIX);
    h.send_keys("t");
    wait_until("a grid", TIMEOUT, || h.tiles().len() == 2);
    let before = h.raw_output().len();
    event(&h, terminal, AgentStatus::Working, "s1");
    event(&h, terminal, AgentStatus::Idle, "s1");
    wait_until("the unseen mark", TIMEOUT, || {
        rows(&h)[PANEL].contains(" •")
    });
    wait_until("the notification", TIMEOUT, || {
        contains(&written_since(&h, before), b"\x1b]9;claude finished")
    });
    assert!(h.is_active_row(PANEL + 2));

    // The notification is clicked: the outer terminal gains focus.
    h.send_bytes(b"\x1b[I");
    wait_until("the agent's panel", TIMEOUT, || h.is_active_row(PANEL));
    h.capture("alert-jump");
}

#[test]
fn the_jump_cycles_waiting_agents_then_unseen_idle_ones_then_flashes() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let first = terminal_id(&h);
    // Two more panels, each with a terminal that is told to be an agent.
    let mut ids = vec![first];
    for _ in 0..2 {
        h.send_bytes(PREFIX);
        h.send_keys("c");
        let count = ids.len() + 1;
        // The first panel's agent may already have a line, so rows are not counted here.
        let found = std::cell::RefCell::new(Vec::new());
        wait_until("a new panel", TIMEOUT, || {
            let out = h.run_deck(&["ls", "--json"]);
            let doc: Value = serde_json::from_str(&support::stdout(&out)).unwrap();
            let panels = doc["sessions"][0]["spaces"][0]["panels"]
                .as_array()
                .unwrap()
                .clone();
            let done = panels.len() == count;
            *found.borrow_mut() = panels;
            done
        });
        let panels = found.into_inner();
        let last = panels.last().unwrap();
        ids.push(TerminalId(last["terminals"][0]["id"].as_u64().unwrap()));
    }
    // The first and the third wait; the second is idle and unseen.
    for t in &ids {
        event(&h, *t, AgentStatus::Working, "s");
    }
    event(&h, ids[0], AgentStatus::Waiting, "s");
    event(&h, ids[1], AgentStatus::Idle, "s");
    event(&h, ids[2], AgentStatus::Waiting, "s");
    // Each panel row has its agent's line under it: the panels are on rows 4, 6 and 8.
    let waiting = |h: &Harness, row: usize| {
        rows(h)
            .get(row)
            .is_some_and(|r| r.chars().nth(25) == Some('!'))
    };
    wait_until("two waiting", TIMEOUT, || {
        waiting(&h, PANEL) && waiting(&h, PANEL + 4)
    });

    // From the third panel (active): wraps to the first, then back to the third.
    h.send_bytes(PREFIX);
    h.send_keys("a");
    wait_until("the first panel", TIMEOUT, || h.is_active_row(PANEL));
    h.capture("jump");
    h.send_bytes(PREFIX);
    h.send_keys("a");
    wait_until("the third panel", TIMEOUT, || h.is_active_row(PANEL + 4));

    // Nobody waits any more: the unseen idle panel, then the flash.
    event(&h, ids[0], AgentStatus::Working, "s");
    event(&h, ids[2], AgentStatus::Working, "s");
    wait_until("no one waiting", TIMEOUT, || {
        !waiting(&h, PANEL) && !waiting(&h, PANEL + 4)
    });
    h.send_bytes(PREFIX);
    h.send_keys("a");
    wait_until("the idle panel", TIMEOUT, || h.is_active_row(PANEL + 2));
    h.send_bytes(PREFIX);
    h.send_keys("a");
    h.wait_for_toast("no agent needs you", TIMEOUT);
    h.capture("jump-none");
}

#[test]
fn a_collapsed_project_shows_how_many_of_its_panels_wait() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    // A second panel to look at, so the first project can fold away from under the cursor.
    h.send_bytes(PREFIX);
    h.send_keys("c");
    event(&h, terminal, AgentStatus::Working, "s1");
    event(&h, terminal, AgentStatus::Waiting, "s1");
    wait_status(&h, "the waiting mark", |c| c == '!');
    // Fold the project: the sidebar's Left key.
    h.send_bytes(PREFIX);
    h.send_bytes(b"\t");
    h.send_bytes(b"\x1b[D");
    // The folded project row shows the badge, selected or not.
    wait_until("the badge", TIMEOUT, || {
        rows(&h).get(SPACE).is_some_and(|r| r.contains(" !1"))
    });
    h.send_keys("\x1b");
    wait_until("the badge", TIMEOUT, || {
        rows(&h).get(SPACE).is_some_and(|r| r.contains(" !1"))
    });
    h.capture("collapsed-badge");
}

#[test]
fn a_running_command_spins_and_stops_when_it_ends() {
    let bin = fake_agent("claude");
    let mut h = attached(&bin);
    assert_eq!(status_cell(&h), Some(' '));
    // A command of the shell: a spinner once it has run for a second.
    h.send_keys("sleep 30\r");
    wait_status(&h, "the spinner of the command", is_spinner);
    h.capture("command-busy");
    // Interrupted: the shell is in the foreground again and the slot goes.
    h.send_keys("\x03");
    wait_status(&h, "no status", |c| c == ' ');
}
