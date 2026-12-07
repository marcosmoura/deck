//! The agent column, end to end: the real `deck` in a PTY, with a fake `claude` on `PATH`
//! that reports `SessionStart` through deck's hook, turns the mouse on and logs every byte
//! it reads.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use support::{Harness, TIMEOUT, wait_until};

const PREFIX: &[u8] = b"\x1b ";
/// The column's default width.
const WIDTH: usize = 40;

/// A directory with a fake `claude`: it sends `SessionStart` with deck's hook, asks for the
/// mouse (SGR), and appends what it reads to `input.log` next to it.
struct Fake {
    dir: tempfile::TempDir,
}

impl Fake {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("ac")
            .tempdir_in("/tmp")
            .unwrap();
        let log = dir.path().join("input.log");
        let deck = env!("CARGO_BIN_EXE_deck");
        // Each resize prints the new size, as `size <rows> <columns>`. A trapped signal ends
        // `wait`, so it waits again while the reader runs. The reader reads the terminal
        // itself: a background command's standard input is `/dev/null`.
        let script = format!(
            "#!/bin/sh\n\
             : > '{log}'\n\
             trap 'echo \"size $(stty size)\"' WINCH\n\
             trap 'kill $! 2>/dev/null; exit 0' HUP TERM\n\
             printf '%s' '{{\"session_id\":\"s1\",\"hook_event_name\":\"SessionStart\"}}' \
             | '{deck}' agent-event --agent claude --event SessionStart\n\
             stty -icanon -echo\n\
             printf '\\033[?1000h\\033[?1006h'\n\
             echo agent-ready\n\
             cat < /dev/tty >> '{log}' &\n\
             while kill -0 $! 2>/dev/null; do wait; done\n",
            log = log.display(),
        );
        let path = dir.path().join("claude");
        fs::write(&path, script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        Self { dir }
    }

    fn log(&self) -> PathBuf {
        self.dir.path().join("input.log")
    }

    fn logged(&self) -> Vec<u8> {
        fs::read(self.log()).unwrap_or_default()
    }
}

/// A git repository on branch `main` at `dir` (deck reads `HEAD` itself; no `git` runs).
fn repo(dir: &Path) {
    fs::create_dir_all(dir.join(".git")).unwrap();
    fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
}

/// `deck` in `size`, started in `~/repo` (a repository on `main`), with the fake on `PATH`.
fn deck(fake: &Fake, size: (u16, u16), bordered: bool) -> Harness {
    let mut builder = builder(fake.dir.path(), size);
    if bordered {
        builder = builder.silent_colors();
    }
    started(builder)
}

/// The harness for `deck` in `size`, started in `~/repo`, with `bin` first on `PATH`.
fn builder(bin: &Path, size: (u16, u16)) -> support::Builder {
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    Harness::builder(size)
        .start_in("repo")
        .env("PATH", &path)
        .env("DECK_TEST_AGENT_POLL_MS", "100")
}

/// `deck` started from `builder`, its start directory a repository on `main`, with its shell
/// prompt on screen.
fn started(builder: support::Builder) -> Harness {
    let h = builder.deck();
    repo(&h.home().start_dir());
    // No sidebar: the prompt is right of the two gap columns.
    wait_until("the shell", TIMEOUT, || find(&h, "$") == Some((0, 2)));
    h
}

/// Starts the fake and waits for its column: the directory and branch on the last row.
fn start_agent(h: &mut Harness) {
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let deadline = std::time::Instant::now() + TIMEOUT;
    while !has_column(h) {
        assert!(
            std::time::Instant::now() < deadline,
            "no column; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The end of the column's last row: the repository's directory and its branch. (The client's
/// `HOME` is not the test's home, so the directory is written in full.)
const DIR_END: &str = "/repo:main";

/// Waits for the fake's last size report (it prints `size <rows> <columns>` on each
/// `SIGWINCH`) to give `cols` columns.
fn wait_for_size(h: &Harness, cols: u16) {
    let last = |h: &Harness| {
        h.rows()
            .iter()
            .rev()
            .find_map(|row| {
                let rest = row.trim().strip_prefix("size ")?;
                rest.split(' ').nth(1).map(str::to_string)
            })
            .and_then(|c| c.parse::<u16>().ok())
    };
    let deadline = std::time::Instant::now() + TIMEOUT;
    while last(h) != Some(cols) {
        assert!(
            std::time::Instant::now() < deadline,
            "the agent never had {cols} columns; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

fn has_column(h: &Harness) -> bool {
    h.screen_text().contains(DIR_END)
}

/// Where the last row's directory starts: the first `/` of the row that ends with the branch.
fn dir_at(h: &Harness) -> Option<(usize, usize)> {
    let (row, _) = find(h, DIR_END)?;
    let col = h.rows()[row].chars().position(|c| c == '/')?;
    Some((row, col))
}

/// The column of the text `text` on the screen: where the row that holds it has it.
fn find(h: &Harness, text: &str) -> Option<(usize, usize)> {
    h.rows().iter().enumerate().find_map(|(row, line)| {
        let at = line.find(text)?;
        Some((row, line[..at].chars().count()))
    })
}

#[test]
fn a_hooked_agent_gets_its_column_which_hides_with_the_key_and_in_a_narrow_window() {
    let fake = Fake::new();
    let mut h = deck(&fake, (160, 30), false);
    start_agent(&mut h);
    // A 40-column column at the window's right edge: two columns of padding, then the text.
    let text_x = 160 - WIDTH + 2;
    wait_until("the pending sections", TIMEOUT, || {
        find(&h, "Context").is_some() && find(&h, "Provider").is_some()
    });
    let (context_row, context_x) = find(&h, "Context").unwrap();
    assert_eq!(context_row, 1, "under one row of padding");
    // The caret takes one cell, then a blank.
    assert_eq!(context_x, text_x + 2);
    assert_eq!(h.cell(context_row, text_x).ch, '▼');
    assert_eq!(h.cell(context_row + 1, text_x).ch, '…');
    assert_eq!(dir_at(&h), Some((29, text_x)), "the last row");
    // The terminal keeps the rest: the fake's line is left of the column.
    let (_, ready_x) = find(&h, "agent-ready").unwrap();
    assert!(ready_x < 160 - WIDTH);
    // The agent was narrowed by the column's width: 158 columns less 40.
    wait_for_size(&h, 118);
    h.capture("column");

    // `prefix i` hides it: the terminal takes the full width.
    h.send_bytes(PREFIX);
    h.send_keys("i");
    wait_until("no column", TIMEOUT, || !has_column(&h));
    assert!(find(&h, "Provider").is_none());
    wait_for_size(&h, 158);
    h.capture("hidden");
    h.send_bytes(PREFIX);
    h.send_keys("i");
    wait_until("the column again", TIMEOUT, || has_column(&h));

    wait_for_size(&h, 118);

    // A window under 120 columns has no room for it: the agent gets the whole width (the
    // window less the two gap columns). Its new size on the screen shows the client drew the
    // narrow window.
    h.resize(119, 30);
    wait_for_size(&h, 117);
    wait_until("no column in a narrow window", TIMEOUT, || {
        !has_column(&h) && find(&h, "Provider").is_none()
    });
    h.capture("narrow");
    h.resize(160, 30);
    wait_for_size(&h, 118);
    wait_until("the column in a wide window", TIMEOUT, || has_column(&h));
}

#[test]
fn in_a_grid_the_agents_column_is_inside_its_terminal_under_its_title_row() {
    let fake = Fake::new();
    let mut h = deck(&fake, (260, 30), false);
    start_agent(&mut h);
    // A shell beside it: the panel becomes a grid with title rows.
    h.send_bytes(PREFIX);
    h.send_keys("t");
    let tiles = h.wait_for_tiles(2, TIMEOUT);
    wait_until("the column in the grid", TIMEOUT, || {
        has_column(&h) && find(&h, "Context").is_some_and(|(row, _)| row == 2)
    });
    let (title_row, ..) = tiles[0].title_row();
    let (_, right_x, ..) = tiles[1].title_row();
    let (row, x) = find(&h, "Context").unwrap();
    // Under terminal 1's title row, left of terminal 2 (its block ends two gap columns
    // before), one column only.
    assert_eq!(row, title_row + 2, "a row of padding under the title row");
    assert!(x < right_x, "{x} < {right_x}");
    assert_eq!(h.screen_text().matches(DIR_END).count(), 1);
    assert_eq!(h.screen_text().matches("Provider").count(), 1);
    // The column ends where terminal 1's block does, two gap columns before terminal 2:
    // its text starts two columns of padding into it.
    let (_, dir_x) = dir_at(&h).unwrap();
    assert_eq!(dir_x - 2 + WIDTH + 2, right_x);
    assert_eq!(x, dir_x + 2);
    h.capture("grid");
}

#[test]
fn a_click_on_a_header_folds_and_unfolds_it_and_never_reaches_the_program() {
    let fake = Fake::new();
    let mut h = deck(&fake, (160, 30), false);
    start_agent(&mut h);
    wait_until("the pending Context", TIMEOUT, || {
        find(&h, "Context").is_some()
    });
    let (row, x) = find(&h, "Context").unwrap();
    let text_x = 160 - WIDTH + 2;
    assert_eq!(h.cell(row + 1, text_x).ch, '…');

    h.click(row, x + 2);
    wait_until("Context folded", TIMEOUT, || {
        h.cell(row + 1, text_x).ch != '…'
    });
    assert_eq!(find(&h, "Provider").map(|(r, _)| r), Some(row + 2));
    h.capture("folded");
    h.click(row, x + 2);
    wait_until("Context open", TIMEOUT, || {
        h.cell(row + 1, text_x).ch == '…'
    });
    h.capture("unfolded");
    // The wheel and a click on a plain row of the column reach nothing either.
    h.send_keys(&format!("\x1b[<64;{};{}M", text_x + 5, 10));
    h.click(10, text_x + 5);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(fake.logged().is_empty(), "{:?}", fake.logged());

    // A click on the terminal reaches it: the fake logs mouse input when it gets some.
    h.click(5, 10);
    wait_until("the program's click", TIMEOUT, || {
        String::from_utf8_lossy(&fake.logged()).contains("\x1b[<0;")
    });
}

#[test]
fn the_bordered_look_draws_a_line_on_the_columns_first_cell() {
    let fake = Fake::new();
    let mut h = deck(&fake, (160, 30), true);
    start_agent(&mut h);
    let line_x = 160 - WIDTH;
    wait_until("the column's line", TIMEOUT, || {
        (0..30).all(|row| h.cell(row, line_x).ch == '│')
    });
    // The padding counts from the cell after the line.
    assert_eq!(dir_at(&h), Some((29, line_x + 3)));
    h.capture("bordered");
}

/// The limits of Claude Code's `/usage` screen on a subscription, with a five-hour window
/// open, as its TUI draws them (Claude Code 2.1.335, the blocks of the recorded u-04).
const USAGE: &str = "  Current session
  ██████▌                                            12% used
  Resets 4pm (UTC)

  Current week (all models)
  ███████▌                                           13% used
  Resets Dec 12 at 9:59am (UTC)

  Current week (Fable)
                                                     0% used
  Resets Dec 12 at 9:59am (UTC)

  What's contributing to your usage?
  ✶ Scanning local sessions…
";

/// The shell line of a fake `claude` that, started as the daemon's hidden usage run
/// (`--strict-mcp-config …`, DECK-59 sub-spec 12), plays Claude Code's TUI from the recorded
/// screens: the prompt, the completion menu once it got `/usage`, then the screen `usage`
/// once it got the `Enter`; it then waits for the daemon to end it.
fn usage_tui(usage: &Path) -> String {
    let fixtures =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../deck-core/tests/fixtures/claude-usage");
    format!(
        "if [ \"$1\" = --strict-mcp-config ]; then \
         stty -icanon -echo -icrnl min 1 time 0; \
         printf '\\033[H\\033[2J'; cat '{fx}/u-02-ready.ansi'; \
         dd bs=1 count=6 of=/dev/null 2>/dev/null; \
         printf '\\033[H\\033[2J'; cat '{fx}/u-03-menu.ansi'; \
         dd bs=1 count=1 of=/dev/null 2>/dev/null; \
         printf '\\033[H\\033[2J'; cat '{usage}'; exec sleep 300; fi\n",
        fx = fixtures.display(),
        usage = usage.display(),
    )
}

/// A directory with a fake `claude` that reports through deck's hooks: `SessionStart` with a
/// title, a model, an effort and a transcript, then a `Stop`; started as the daemon's hidden
/// usage run it plays the TUI's `/usage` with [`USAGE`] instead ([`usage_tui`]). The transcript, written here, ends
/// with an assistant entry of 123 456 tokens of `claude-opus-5-5`.
fn reporting_claude() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("ac")
        .tempdir_in("/tmp")
        .unwrap();
    let transcript = dir.path().join("session.jsonl");
    let entry = |tokens: [u64; 4], sidechain: bool| {
        serde_json::json!({
            "type": "assistant",
            "isSidechain": sidechain,
            "message": {
                "model": "claude-opus-5-5",
                "usage": {
                    "input_tokens": tokens[0],
                    "cache_creation_input_tokens": tokens[1],
                    "cache_read_input_tokens": tokens[2],
                    "output_tokens": tokens[3],
                },
            },
        })
        .to_string()
    };
    fs::write(
        &transcript,
        format!(
            "{}\n{}\n{}\n",
            entry([1, 2, 3, 4], false),
            entry([100_000, 20_000, 3_000, 456], false),
            entry([9, 9, 9, 9], true)
        ),
    )
    .unwrap();
    let payload = |event: &str, extra: serde_json::Value| {
        let mut doc = serde_json::json!({
            "session_id": "s1",
            "hook_event_name": event,
            "transcript_path": transcript,
            "effort": { "level": "high" },
        });
        for (k, v) in extra.as_object().unwrap() {
            doc[k] = v.clone();
        }
        let file = dir.path().join(format!("{event}.json"));
        fs::write(&file, doc.to_string()).unwrap();
        file
    };
    let start = payload(
        "SessionStart",
        serde_json::json!({ "session_title": "Fix the login bug", "model": "opus" }),
    );
    let stop = payload("Stop", serde_json::json!({ "background_tasks": [] }));
    let usage = dir.path().join("usage.txt");
    fs::write(&usage, USAGE).unwrap();
    let deck = env!("CARGO_BIN_EXE_deck");
    let script = format!(
        "#!/bin/sh\n\
         {tui}\
         trap 'kill $! 2>/dev/null; exit 0' HUP TERM\n\
         '{deck}' agent-event --agent claude --event SessionStart < '{start}'\n\
         echo agent-ready\n\
         '{deck}' agent-event --agent claude --event Stop < '{stop}'\n\
         sleep 300 &\n\
         wait\n",
        tui = usage_tui(&usage),
        start = start.display(),
        stop = stop.display(),
    );
    let path = dir.path().join("claude");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// The text of the column's rows, from its text's first column to its right padding.
fn column_text(h: &Harness, cols: usize) -> Vec<String> {
    let x = cols - WIDTH + 2;
    h.rows()
        .iter()
        .map(|row| {
            row.chars()
                .skip(x)
                .take(WIDTH - 4)
                .collect::<String>()
                .trim_end()
                .to_string()
        })
        .collect()
}

/// A directory with a fake `claude` whose hooks report a session and two subagents: a
/// `SessionStart`, a `SubagentStart` for each, and a `SubagentStop` for the first. The
/// session's transcript and the subagents' `.meta.json` files and transcript are fixtures
/// written here, where Claude Code writes them (`<session>/subagents/agent-<id>.*`).
fn subagent_claude() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("ac")
        .tempdir_in("/tmp")
        .unwrap();
    let assistant = |model: &str, tokens: u64| {
        serde_json::json!({
            "type": "assistant",
            "isSidechain": false,
            "message": {
                "model": model,
                "usage": {
                    "input_tokens": tokens,
                    "cache_creation_input_tokens": 0,
                    "cache_read_input_tokens": 0,
                    "output_tokens": 0,
                },
            },
        })
        .to_string()
            + "\n"
    };
    let transcript = dir.path().join("session.jsonl");
    fs::write(&transcript, assistant("claude-opus-5-5", 52_000)).unwrap();
    let subagents = dir.path().join("session/subagents");
    fs::create_dir_all(&subagents).unwrap();
    let meta = |id: &str, description: &str, agent: &str, model: &str, effort: &str| {
        let doc = serde_json::json!({
            "agentType": agent,
            "description": description,
            "model": model,
            "effort": effort,
            "spawnDepth": 1,
        });
        fs::write(
            subagents.join(format!("agent-{id}.meta.json")),
            doc.to_string(),
        )
        .unwrap();
    };
    meta("a1", "Review the spec", "spec-reviewer", "opus", "high");
    meta(
        "a2",
        "Build sub-spec 01",
        "worker",
        "claude-sonnet-5-5",
        "medium",
    );
    let a1_transcript = subagents.join("agent-a1.jsonl");
    fs::write(&a1_transcript, assistant("claude-opus-5-5", 89_000)).unwrap();
    let payload = |name: &str, doc: serde_json::Value| {
        let mut doc = doc;
        doc["session_id"] = "s1".into();
        doc["transcript_path"] = transcript.to_string_lossy().into_owned().into();
        let file = dir.path().join(format!("{name}.json"));
        fs::write(&file, doc.to_string()).unwrap();
        file
    };
    let start = payload(
        "start",
        serde_json::json!({
            "hook_event_name": "SessionStart",
            "session_title": "Fix the login bug",
            "model": "opus",
            "effort": { "level": "high" },
        }),
    );
    let sub_start = |id: &str, agent: &str| {
        payload(
            &format!("start-{id}"),
            serde_json::json!({
                "hook_event_name": "SubagentStart",
                "agent_id": id,
                "agent_type": agent,
            }),
        )
    };
    let start_a1 = sub_start("a1", "spec-reviewer");
    let start_a2 = sub_start("a2", "worker");
    let stop_a1 = payload(
        "stop-a1",
        serde_json::json!({
            "hook_event_name": "SubagentStop",
            "agent_id": "a1",
            "agent_type": "spec-reviewer",
            "agent_transcript_path": a1_transcript,
        }),
    );
    let deck = env!("CARGO_BIN_EXE_deck");
    let hook = |event: &str, file: &Path| {
        format!(
            "'{deck}' agent-event --agent claude --event {event} < '{}'\n",
            file.display()
        )
    };
    let script = format!(
        "#!/bin/sh\n\
         trap 'kill $! 2>/dev/null; exit 0' HUP TERM\n\
         {}{}{}{}\
         echo agent-ready\n\
         sleep 300 &\n\
         wait\n",
        hook("SessionStart", &start),
        hook("SubagentStart", &start_a1),
        hook("SubagentStart", &start_a2),
        hook("SubagentStop", &stop_a1),
    );
    let path = dir.path().join("claude");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// A recorded screen of DECK-59 sub-spec 10 (`deck-core/tests/fixtures/open-subagent/`).
fn recorded(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../deck-core/tests/fixtures/open-subagent")
        .join(format!("{name}.ansi"))
}

/// A directory with a fake `claude` whose hooks report one finished subagent, "Probe alpha
/// task", and which then replays recorded screens: `first`, then after each step's bytes of
/// input (logged to `keys.log`) the step's screen; later input is logged too.
fn typing_claude(first: &str, steps: &[(usize, &str)]) -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("ac")
        .tempdir_in("/tmp")
        .unwrap();
    let subagents = dir.path().join("session/subagents");
    fs::create_dir_all(&subagents).unwrap();
    let meta = serde_json::json!({
        "agentType": "general-purpose",
        "description": "Probe alpha task",
        "model": "claude-sonnet-5-5",
    });
    fs::write(subagents.join("agent-a1.meta.json"), meta.to_string()).unwrap();
    let transcript = dir.path().join("session.jsonl");
    fs::write(&transcript, "").unwrap();
    let payload = |name: &str, doc: serde_json::Value| {
        let mut doc = doc;
        doc["session_id"] = "s1".into();
        doc["transcript_path"] = transcript.to_string_lossy().into_owned().into();
        let file = dir.path().join(format!("{name}.json"));
        fs::write(&file, doc.to_string()).unwrap();
        file
    };
    let start = payload(
        "start",
        serde_json::json!({ "hook_event_name": "SessionStart", "model": "haiku" }),
    );
    let sub = |event: &str| {
        payload(
            event,
            serde_json::json!({
                "hook_event_name": event, "agent_id": "a1", "agent_type": "general-purpose",
            }),
        )
    };
    let deck = env!("CARGO_BIN_EXE_deck");
    let hook = |event: &str, file: &Path| {
        format!(
            "'{deck}' agent-event --agent claude --event {event} < '{}'\n",
            file.display()
        )
    };
    let log = dir.path().join("keys.log");
    let show = |name: &str| {
        format!(
            "printf '\\033[H\\033[2J'; cat '{}'\n",
            recorded(name).display()
        )
    };
    let mut script = format!(
        "#!/bin/sh\n{}{}{}: > '{log}'\nstty -icanon -echo -isig -icrnl -ixon min 1 time 0\n{}",
        hook("SessionStart", &start),
        hook("SubagentStart", &sub("SubagentStart")),
        hook("SubagentStop", &sub("SubagentStop")),
        show(first),
        log = log.display(),
    );
    for (bytes, next) in steps {
        script.push_str(&format!(
            "dd bs=1 count={bytes} >> '{}' 2>/dev/null\n{}",
            log.display(),
            show(next)
        ));
    }
    script.push_str(&format!("exec cat >> '{}'\n", log.display()));
    let path = dir.path().join("claude");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// Starts the typing fake in a window wide enough for its 139-column screens and the
/// column, and clicks the subagent's title row in the column.
fn click_the_subagent(bin: &Path) -> Harness {
    let mut h = started(builder(bin, (200, 60)));
    h.send_keys("claude\r");
    wait_until("the subagent's row", TIMEOUT, || {
        find(&h, "1: Probe alpha task").is_some_and(|(_, x)| x > 150)
    });
    let (row, x) = find(&h, "1: Probe alpha task").unwrap();
    h.click(row, x + 2);
    h
}

#[test]
fn a_click_on_a_claude_code_subagent_types_into_it_and_shows_its_transcript() {
    let bin = typing_claude(
        "cc-09-idle-after",
        &[
            (6, "cc-04-tasks-typed"),
            (1, "cc-10-tasks-done"),
            (3, "cc-11-tasks-second-selected"),
            (1, "cc-15-done-transcript"),
        ],
    );
    let h = click_the_subagent(bin.path());
    // deck typed `/tasks`, `Enter`, `↓`, `Enter`: the transcript view of the subagent.
    let log = bin.path().join("keys.log");
    wait_until("the keys", TIMEOUT, || {
        fs::read_to_string(&log).unwrap_or_default() == "/tasks\r\x1b[B\r"
    });
    h.wait_for_text("Probe alpha task ─", TIMEOUT);
    h.capture("claude-transcript");
}

#[test]
fn a_click_with_a_draft_in_claude_codes_prompt_says_so_and_types_nothing() {
    let bin = typing_claude("cc-02-draft", &[]);
    let h = click_the_subagent(bin.path());
    h.wait_for_text(
        "type nothing in Claude Code's prompt, then click again",
        TIMEOUT,
    );
    assert_eq!(fs::read_to_string(bin.path().join("keys.log")).unwrap(), "");
    h.capture("claude-draft");
}

#[test]
fn claude_codes_subagents_have_three_rows_each_and_a_running_clock() {
    let bin = subagent_claude();
    let mut h = started(builder(bin.path(), (160, 30)));
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    // Each row by its start (the running one's after its spinner, whose frame moves): the
    // clocks at their ends move. No tally; newest first: title, details, lane.
    let want = [
        (9, "▼ Subagents"),
        (10, " 2: Build sub-spec 01"),
        (11, "  worker · Sonnet 5.5 · medium"),
        (13, "✓ 1: Review the spec"),
        // Beside its tokens the row has 28 cells: the model is cut from its left.
        (14, "  spec-reviewer…pus 5.5 · high"),
    ];
    let matches = |rows: &[String]| {
        want.iter().all(|(row, text)| {
            rows.get(*row).is_some_and(|r| {
                if *row == 10 {
                    r.chars().skip(1).collect::<String>().starts_with(text)
                } else {
                    r.starts_with(text)
                }
            })
        })
    };
    let deadline = std::time::Instant::now() + TIMEOUT;
    while !matches(&column_text(&h, 160)) {
        assert!(
            std::time::Instant::now() < deadline,
            "the subagents never showed; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let rows = column_text(&h, 160);
    // The section starts under Context and Provider: the padding row, the title, a blank
    // row, Context's two, a blank row, Provider's two, a blank row.
    assert_eq!(rows[3], "▼ Context");
    assert_eq!(rows[6], "▼ Provider Anthropic");
    // The tokens right-aligned on the details row.
    assert!(rows[14].ends_with(" 89K"), "{}", rows[14]);
    // The lanes, whatever the time between the hooks: from the third cell to the row's end,
    // dots, one run of `━`, dots. The first one started first, so its span starts the axis;
    // the running one's reaches now, the row's end.
    let lane = |row: &str| {
        let cells: String = row.chars().skip(2).collect();
        let span = cells.trim_matches('·');
        row.starts_with("  ")
            && row.chars().count() == 36
            && !span.is_empty()
            && span.chars().all(|c| c == '━')
    };
    assert!(lane(&rows[15]), "{}", rows[15]);
    assert!(rows[15].starts_with("  ━"), "{}", rows[15]);
    assert!(lane(&rows[12]), "{}", rows[12]);
    assert!(rows[12].ends_with('━'), "{}", rows[12]);
    h.capture("subagents");

    // The running clock moves on by itself, once a second.
    let clock = |h: &Harness| {
        column_text(h, 160)[10]
            .rsplit(' ')
            .next()
            .map(str::to_string)
    };
    let first = clock(&h);
    let deadline = std::time::Instant::now() + TIMEOUT;
    while clock(&h) == first {
        assert!(
            std::time::Instant::now() < deadline,
            "the clock never moved from {first:?}; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.capture("subagents-clock");
}

#[test]
fn claude_codes_reports_and_usage_fill_the_context_and_provider_sections() {
    let bin = reporting_claude();
    // The daemon runs the agents' usage commands here: the fake answers them.
    let mut h = started(builder(bin.path(), (160, 30)).env_remove("DECK_TEST_NO_USAGE"));
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let want = [
        "",
        "Fix the login bug",
        "",
        "▼ Context",
        "123K tokens",
        "",
        "▼ Provider Anthropic",
        "Opus 5.5 · high",
        "5h 12%  7d 13%  7d Fable 0%",
        "resets Dec 12 at 9:59am",
    ];
    let deadline = std::time::Instant::now() + TIMEOUT;
    while column_text(&h, 160)[..want.len()] != want {
        assert!(
            std::time::Instant::now() < deadline,
            "the sections never filled; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(has_column(&h));
    h.capture("claude-sections");
}

/// `secs` (Unix seconds) as an RFC 3339 UTC time, as `agy usage --json` writes `reset_time`.
fn rfc3339(secs: u64) -> String {
    // Days to a civil date (Howard Hinnant's `civil_from_days`).
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// What a fake `agy usage --json` prints, shaped as `agy` 1.5.23 printed it (sub-spec 05's
/// Notes), with reset times from now: the exhausted Claude and GPT week resets in 15 h 49 m
/// (and 30 s, so the minute shown stays 49 for half a minute at least).
fn agy_usage() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    serde_json::json!({
        "conversation_id": "",
        "status": "SUCCESS",
        "num_turns": 0,
        "command": {"name": "usage", "data": {"groups": [
            {"name": "Gemini Models", "buckets": [
                {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 1,
                 "reset_time": rfc3339(now + 6 * 86_400)},
                {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.98,
                 "reset_time": rfc3339(now + 2 * 3600)},
            ]},
            {"name": "Claude and GPT models", "buckets": [
                {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 0,
                 "reset_time": rfc3339(now + 15 * 3600 + 49 * 60 + 30)},
                {"id": "3p-5h", "window": "5h", "disabled": true, "remaining_fraction": 1},
            ]},
        ]}},
    })
    .to_string()
}

/// A scratch `HOME` and `bin` for a fake `agy`: in a terminal it prints `agent-ready` and
/// waits; as the daemon's usage command (`agy usage --json`) it prints [`agy_usage`]. The
/// home has a global `mcp_config.json`, and the parent's and a subagent's transcripts.
struct AgySandbox {
    root: tempfile::TempDir,
}

impl AgySandbox {
    fn new() -> Self {
        let root = tempfile::Builder::new()
            .prefix("ac")
            .tempdir_in("/tmp")
            .unwrap();
        let sb = Self { root };
        let (home, bin) = (sb.path("home"), sb.path("bin"));
        fs::create_dir_all(home.join(".gemini/config")).unwrap();
        fs::create_dir_all(&bin).unwrap();
        // Global servers: one the workspace's file replaces, one disabled.
        fs::write(
            home.join(".gemini/config/mcp_config.json"),
            r#"{"mcpServers":{"context7":{"command":"npx"},"deepwiki":{"disabled":true},"old":{"disabled":true}}}"#,
        )
        .unwrap();
        // The transcripts' last model replies; `content` is never read.
        let reply = |model: &str, input: u64, cache: u64| {
            serde_json::json!({
                "type": "PLANNER_RESPONSE",
                "model": model,
                "input_tokens": input,
                "cache_read_tokens": cache,
                "output_tokens": 415,
                "content": "never read",
            })
            .to_string()
                + "\n"
        };
        fs::write(
            sb.path("parent.jsonl"),
            reply("gemini-3.6-flash-medium", 681_487, 9_166),
        )
        .unwrap();
        fs::write(
            sb.path("child.jsonl"),
            reply("claude-sonnet-5-5-medium", 40_000, 1_000),
        )
        .unwrap();
        let usage = sb.path("usage.json");
        fs::write(&usage, agy_usage()).unwrap();
        let script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = usage ]; then cat '{}'; exit 0; fi\n\
             trap 'kill $! 2>/dev/null; exit 0' HUP TERM\n\
             echo agent-ready\n\
             sleep 300 &\n\
             wait\n",
            usage.display()
        );
        let agy = bin.join("agy");
        fs::write(&agy, script).unwrap();
        fs::set_permissions(&agy, fs::Permissions::from_mode(0o755)).unwrap();
        sb
    }

    /// Paths are canonical: the directories a process sees are.
    fn path(&self, name: &str) -> PathBuf {
        fs::canonicalize(self.root.path()).unwrap().join(name)
    }
}

/// Runs `deck agent-event --agent antigravity --event <event>` for `terminal` the way the
/// hook does, the payload on its standard input.
fn agy_event(h: &Harness, terminal: u64, event: &str, payload: &serde_json::Value) {
    use std::io::Write as _;
    let mut child = h
        .home()
        .deck_command(&["agent-event", "--agent", "antigravity", "--event", event])
        .env("DECK_TERMINAL_ID", terminal.to_string())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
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

/// The first panel's terminal, from `deck ls --json`.
fn terminal_id(h: &Harness) -> u64 {
    let out = h.run_deck(&["ls", "--json"]);
    let doc: serde_json::Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    doc["sessions"][0]["spaces"][0]["panels"][0]["terminals"][0]["id"]
        .as_u64()
        .unwrap()
}

/// Waits for the column's rows from row 1 on to start with `want`, each row compared by its
/// start (a row's end can hold a moving clock).
fn wait_for_column(h: &Harness, cols: usize, what: &str, want: &[&str]) {
    let matches = |rows: &[String]| {
        want.iter()
            .enumerate()
            .all(|(i, w)| rows.get(i + 1).is_some_and(|r| r.starts_with(w)))
    };
    let deadline = std::time::Instant::now() + TIMEOUT;
    while !matches(&column_text(h, cols)) {
        assert!(
            std::time::Instant::now() < deadline,
            "{what} never showed; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn antigravitys_hooks_mcp_files_and_usage_fill_every_section() {
    const PARENT: &str = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    const CHILD: &str = "5b1d3a5e-0000-4000-8000-000000000002";
    let sb = AgySandbox::new();
    let mut h = started(
        builder(&sb.path("bin"), (160, 40))
            .env("HOME", &sb.path("home").display().to_string())
            .env_remove("DECK_TEST_NO_USAGE"),
    );
    // The workspace (the terminal's directory) has its own servers: `deepwiki` there replaces
    // the global, disabled one.
    let workspace = h.home().start_dir();
    fs::create_dir_all(workspace.join(".agents")).unwrap();
    fs::write(
        workspace.join(".agents/mcp_config.json"),
        r#"{"mcpServers":{"deepwiki":{"url":"https://example.invalid"},"grep":{}}}"#,
    )
    .unwrap();
    h.send_keys("agy\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let terminal = terminal_id(&h);
    let parent = |extra: serde_json::Value| {
        let mut doc = serde_json::json!({
            "conversationId": PARENT,
            "cwd": workspace,
            "workspacePaths": [workspace],
            "transcriptPath": sb.path("parent.jsonl"),
        });
        doc.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap_or_default());
        doc
    };
    let child = |extra: serde_json::Value| {
        let mut doc = serde_json::json!({
            "conversationId": CHILD,
            "rootConversationId": PARENT,
            "lastUserInput": "",
            "transcriptPath": sb.path("child.jsonl"),
        });
        doc.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap_or_default());
        doc
    };
    let invoke = |id: &str, role: &str, kind: &str| {
        parent(serde_json::json!({"toolCall": {
            "id": id,
            "name": "invoke_subagent",
            "args": {"Prompt": "never shown", "Role": role, "TypeName": kind},
        }}))
    };
    // The live sequence of sub-spec 05's Notes: the session starts, a turn with a prompt and
    // a model reply, two subagents launched; the first runs its own hooks in this terminal
    // (bound to the first call), answers and ends; the second still runs.
    agy_event(&h, terminal, "SessionStart", &parent(serde_json::json!({})));
    agy_event(
        &h,
        terminal,
        "PreInvocation",
        &parent(serde_json::json!({
            "lastUserInput": "Refactor the parser",
            "modelName": "gemini-3.6-flash-medium",
        })),
    );
    agy_event(
        &h,
        terminal,
        "PostInvocation",
        &parent(serde_json::json!({})),
    );
    agy_event(
        &h,
        terminal,
        "PreToolUse",
        &invoke("toolu_01", "Review the parser", "reviewer"),
    );
    agy_event(
        &h,
        terminal,
        "PreToolUse",
        &invoke("toolu_02", "Write the tests", "worker"),
    );
    agy_event(&h, terminal, "SessionStart", &child(serde_json::json!({})));
    agy_event(
        &h,
        terminal,
        "PostInvocation",
        &child(serde_json::json!({})),
    );
    agy_event(
        &h,
        terminal,
        "Stop",
        &child(serde_json::json!({"fullyIdle": true})),
    );

    // MCP folded (as it starts), the meters from the fake `agy usage --json`.
    wait_for_column(
        &h,
        160,
        "the sections",
        &[
            "Refactor the parser",
            "",
            "▼ Context",
            "691K tokens",
            "",
            "▶ MCP",
            "",
            "▼ Provider Google",
            "gemini-3.6-flash-medium",
            "7d Claude 100%",
            "7d Gemini 0%",
            // 15 h 49 m 30 s when the fixture was written: the minutes can have moved since.
            "resets in 15h",
            "",
            "▼ Subagents",
        ],
    );
    let deadline = std::time::Instant::now() + TIMEOUT;
    while !column_text(&h, 160)[18].starts_with("✓ 1: Review the parser") {
        assert!(
            std::time::Instant::now() < deadline,
            "the subagents never showed; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let rows = column_text(&h, 160);
    // Newest first: the second one runs, unbound (its spinner's frame moves); the bound one
    // has its own model and tokens.
    let rest: String = rows[15].chars().skip(1).collect();
    assert!(rest.starts_with(" 2: Write the tests"), "{rows:?}");
    assert_eq!(rows[16], "  worker", "{rows:?}");
    assert_eq!(
        rows[19],
        format!("  reviewer · Sonnet 5.5 Medium{}41K", " ".repeat(3)),
        "{rows:?}"
    );
    h.capture("agy-sections");

    // A click on MCP's header unfolds it: one row per server, the workspace's file winning.
    let (row, x) = find(&h, "▶ MCP").unwrap();
    h.click(row, x + 1);
    wait_for_column(
        &h,
        160,
        "the servers",
        &[
            "Refactor the parser",
            "",
            "▼ Context",
            "691K tokens",
            "",
            "▼ MCP",
            "• context7",
            "• deepwiki",
            "• grep",
            "• old",
            "",
            "▼ Provider Google",
        ],
    );
    let rows = column_text(&h, 160);
    assert!(rows[7].ends_with(" Enabled"), "{rows:?}");
    // The workspace's `deepwiki` replaced the global, disabled one.
    assert!(rows[8].starts_with("• deepwiki"), "{rows:?}");
    assert!(rows[8].ends_with(" Enabled"), "{rows:?}");
    assert!(rows[10].ends_with(" Disabled"), "{rows:?}");
    h.capture("agy-mcp-unfolded");
}

/// The root session of the OpenCode fixtures.
const OPENCODE_SESSION: &str = "ses_root";

/// A `deck.snapshot` of deck's OpenCode plugin (format `v` 1), shaped as sub-spec 06's Screen:
/// a 1.0M window with 159K tokens used, OpenCode's live MCP statuses, a provider and no usage
/// limits, and three subagents, one of them nested, one failed and one stopped.
fn opencode_snapshot() -> serde_json::Value {
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let tokens = |input: u64| {
        serde_json::json!({"input": input, "output": 0, "reasoning": 0,
                                                  "cache": {"read": 0, "write": 0}})
    };
    serde_json::json!({
        "type": "deck.snapshot",
        "data": {
            "v": 1,
            "sessionID": OPENCODE_SESSION,
            "title": "Redesign TUI to match OpenCode",
            "version": "2.4.4",
            "provider": {
                "name": "Anthropic", "model": "Claude Sonnet 5.5",
                "modelID": "claude-sonnet-5-5", "variant": "medium",
            },
            "context": {
                "tokens": {"input": 9_000, "output": 2_000, "reasoning": 1_000,
                           "cache": {"read": 140_000, "write": 7_000}},
                "limit": 1_000_000,
            },
            "mcp": [
                {"name": "context7", "status": "connected"},
                {"name": "github", "status": "connected"},
                {"name": "deepwiki", "status": "failed"},
                {"name": "grep", "status": "needs_auth"},
                {"name": "sentry", "status": "pending"},
                {"name": "linear", "status": "disabled"},
            ],
            "subagents": [
                {
                    "id": "ses_child", "depth": 0, "title": "Review TUI redesign spec",
                    "agent": "spec-reviewer", "model": "Claude Opus 5.5",
                    "modelID": "claude-opus-5-5", "variant": "medium",
                    "tokens": tokens(89_000), "status": "done",
                    "created": now - 736_000 - 60_000, "idle": now - 60_000,
                },
                {
                    "id": "ses_nested", "depth": 1, "title": "Fix the failing tests",
                    "agent": "worker", "tokens": tokens(12_000), "status": "failed",
                    "created": now - 500_000, "idle": now - 300_000,
                },
                {
                    "id": "ses_stopped", "depth": 0, "title": "Explore the layout code",
                    "agent": "explore", "status": "stopped",
                    "created": now - 200_000, "idle": now - 100_000,
                },
            ],
        },
    })
}

/// A `deck.snapshot` shaped as sub-spec 08's Screen: a session on OpenCode's Claude Agent
/// provider (`claude-agent`), and nine subagents, the last two running.
fn opencode_quota_snapshot() -> serde_json::Value {
    let now = u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let subagents: Vec<serde_json::Value> = (1..=9u64)
        .map(|n| {
            let created = now - (10 - n) * 300_000;
            let mut entry = serde_json::json!({
                "id": format!("ses_{n}"), "depth": 0, "title": format!("Task number {n}"),
                "agent": "worker", "modelID": "claude-opus-5-5", "variant": "high",
                "tokens": {"input": n * 10_000}, "status": "done",
                "created": created, "idle": created + 120_000,
            });
            if n >= 8 {
                entry["status"] = "running".into();
                entry["idle"] = serde_json::Value::Null;
            }
            entry
        })
        .collect();
    serde_json::json!({
        "type": "deck.snapshot",
        "data": {
            "v": 1,
            "sessionID": OPENCODE_SESSION,
            "title": "Plan DECK-59 sub-spec 08",
            "provider": {
                "name": "Claude Agent", "id": "claude-agent",
                "modelID": "claude-opus-5-5", "variant": "high",
            },
            "context": {"tokens": {"input": 463_000}, "limit": 1_000_000},
            "mcp": [{"name": "context7", "status": "connected"}],
            "subagents": subagents,
        },
    })
}

/// A directory with a fake `opencode` that reports as deck's plugin does, through
/// `deck agent-event --agent opencode`: with `status`, a busy then an idle `session.status`
/// first (the terminal is hooked by them); then, like the plugin's timer, the snapshot again
/// and again until it stops. Asked for its sessions (`opencode api ...`) it lists none.
fn reporting_opencode(status: bool) -> tempfile::TempDir {
    reporting_opencode_with(status, &opencode_snapshot())
}

/// [`reporting_opencode`] with this snapshot, and a fake `claude` beside it that answers the
/// daemon's hidden usage run with [`USAGE`] (for a session on OpenCode's Claude Agent).
fn reporting_opencode_with(status: bool, snapshot: &serde_json::Value) -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("ac")
        .tempdir_in("/tmp")
        .unwrap();
    let write = |name: &str, doc: &serde_json::Value| {
        let file = dir.path().join(name);
        fs::write(&file, doc.to_string()).unwrap();
        file
    };
    let state = |kind: &str| {
        // OpenCode v2's event shape, as deck's plugin forwards it: `{ type, data }`.
        serde_json::json!({"type": "session.status", "data": {
            "sessionID": OPENCODE_SESSION, "status": {"type": kind},
        }})
    };
    let busy = write("busy.json", &state("busy"));
    let idle = write("idle.json", &state("idle"));
    let snapshot = write("snapshot.json", snapshot);
    let usage = dir.path().join("usage.txt");
    fs::write(&usage, USAGE).unwrap();
    let claude = dir.path().join("claude");
    fs::write(&claude, format!("#!/bin/sh\n{}exit 1\n", usage_tui(&usage))).unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let deck = env!("CARGO_BIN_EXE_deck");
    let event = |kind: &str, file: &Path| {
        format!(
            "'{deck}' agent-event --agent opencode --event {kind} < '{}'\n",
            file.display()
        )
    };
    let statuses = if status {
        event("session.status", &busy) + &event("session.status", &idle)
    } else {
        String::new()
    };
    let script = format!(
        "#!/bin/sh\n\
         if [ \"$1\" = api ]; then printf '%s\\n' '{{\"data\":[],\"cursor\":null}}'; exit 0; fi\n\
         trap 'kill $! 2>/dev/null; exit 0' HUP TERM\n\
         {statuses}\
         echo agent-ready\n\
         while :; do\n\
         {}\
         f=\"$(dirname \"$DECK_SOCKET\")/open/$DECK_TERMINAL_ID\"\n\
         if [ -f \"$f\" ]; then echo \"opened $(head -c 128 \"$f\")\"; rm -f \"$f\"; fi\n\
         sleep 0.2 &\n\
         wait $!\n\
         done\n",
        event("deck.snapshot", &snapshot),
    );
    let path = dir.path().join("opencode");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// The column of sub-spec 06's Screen, from row 1, MCP folded: each row by its start.
const OPENCODE_ROWS: &[&str] = &[
    "Redesign TUI to match OpenCode",
    "",
    "▼ Context",
    "15.9%",
    "█████░",
    "",
    "▶ MCP",
    "",
    "▼ Provider Anthropic",
    "Sonnet 5.5 · medium",
    "",
    "▼ Subagents",
    // No tally. Newest first, each keeping its number: title, details, lane.
    "■ 3: Explore the layout code",
    "  explore",
    "  ·",
    // Nested, but not indented.
    "✕ 2: Fix the failing tests",
    "  worker",
    "  ·",
    "✓ 1: Review TUI redesign spec",
    "  spec-reviewer…",
    "  ━",
];

#[test]
fn opencodes_snapshot_fills_every_section_once_its_status_hooked_the_terminal() {
    let bin = reporting_opencode(true);
    // Usage commands on: OpenCode has none, so its Provider section still has no meter.
    let mut h = started(builder(bin.path(), (160, 40)).env_remove("DECK_TEST_NO_USAGE"));
    h.send_keys("opencode\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    // The status events came first (the fake prints `agent-ready` after them): the state is
    // the hooks', with their session, which a snapshot alone never gives (see the next test).
    let agent = opencode_agent(&h);
    assert_eq!(agent["source"], "hooks", "{agent}");
    assert_eq!(agent["session_id"], OPENCODE_SESSION, "{agent}");
    wait_for_column(&h, 160, "the snapshot's sections", OPENCODE_ROWS);
    let rows = column_text(&h, 160);
    // No version on the header; `<used> / <window>` at the share's right.
    assert_eq!(rows[3], "▼ Context", "{rows:?}");
    assert!(rows[4].ends_with("159K / 1.0M"), "{rows:?}");
    // The bar: 159K of 1.0M is 5 of 36 cells.
    assert_eq!(rows[5], format!("{}{}", "█".repeat(5), "░".repeat(31)));
    // OpenCode reports no usage limits: no meter, no reset row.
    assert!(
        rows.iter()
            .all(|r| !r.contains('%') || r.starts_with("15.9%")),
        "{rows:?}"
    );
    // The clocks of the ended subagents, right-aligned: 1:40, 3:20 and 12:16; the tokens
    // right-aligned on the details rows; every lane the full width.
    assert!(rows[13].ends_with(" 1:40"), "{rows:?}");
    assert!(rows[16].ends_with(" 3:20"), "{rows:?}");
    assert!(rows[19].ends_with(" 12:16"), "{rows:?}");
    assert!(rows[17].ends_with(" 12K"), "{rows:?}");
    assert!(rows[20].ends_with(" 89K"), "{rows:?}");
    for lane in [15, 18, 21] {
        assert_eq!(rows[lane].chars().count(), 36, "{rows:?}");
    }
    h.capture("opencode-sections");

    // MCP unfolds with OpenCode's live statuses.
    let (row, x) = find(&h, "▶ MCP").unwrap();
    h.click(row, x + 1);
    wait_for_column(
        &h,
        160,
        "the servers",
        &[
            "Redesign TUI to match OpenCode",
            "",
            "▼ Context",
            "15.9%",
            "█████░",
            "",
            "▼ MCP",
            "• context7",
            "• github",
            "• deepwiki",
            "• grep",
            "• sentry",
            "• linear",
            "",
            "▼ Provider Anthropic",
        ],
    );
    let rows = column_text(&h, 160);
    for (row, words) in [
        (8, " Connected"),
        (9, " Connected"),
        (10, " Failed"),
        (11, " Needs auth"),
        (12, " Starting"),
        (13, " Disabled"),
    ] {
        assert!(rows[row].ends_with(words), "{row}: {rows:?}");
    }
    h.capture("opencode-mcp-unfolded");
}

#[test]
fn a_click_on_an_opencode_subagent_asks_its_plugin_to_open_it() {
    // The fake `opencode` reads `<run dir>/open/<its terminal id>` as deck's plugin does,
    // and prints what it read.
    let bin = reporting_opencode(true);
    let mut h = started(builder(bin.path(), (160, 40)));
    h.send_keys("opencode\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    wait_for_column(&h, 160, "the snapshot's sections", OPENCODE_ROWS);
    // A click on the subagent's details row (not its title): its id goes to the plugin.
    let (row, _) = find(&h, "1: Review TUI redesign spec").unwrap();
    h.click(row + 1, 160 - WIDTH + 6);
    h.wait_for_text("opened ses_child", TIMEOUT);
    h.capture("opencode-open-subagent");
}

#[test]
fn opencodes_snapshot_alone_hooks_a_terminal_found_by_its_process() {
    // No status event: the agent is found by its process, and its plugin's first accepted
    // snapshot gives it its column (sub-spec 01, the accepted-report rule).
    let bin = reporting_opencode(false);
    let mut h = started(builder(bin.path(), (160, 40)));
    h.send_keys("opencode\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    wait_for_column(&h, 160, "the snapshot's sections", OPENCODE_ROWS);
    // The state is still the process's: the column came from the snapshot alone.
    let agent = opencode_agent(&h);
    assert_eq!(agent["source"], "process", "{agent}");
    h.capture("opencode-snapshot-only");
}

#[test]
fn an_opencode_session_on_claude_agent_has_claude_codes_limits_and_a_short_subagent_list() {
    let bin = reporting_opencode_with(true, &opencode_quota_snapshot());
    // The daemon runs Claude Code's hidden usage run for the Claude Agent provider: the fake
    // plays it.
    let mut h = started(builder(bin.path(), (160, 40)).env_remove("DECK_TEST_NO_USAGE"));
    h.send_keys("opencode\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    wait_for_column(
        &h,
        160,
        "the limits and the short list",
        &[
            "Plan DECK-59 sub-spec 08",
            "",
            "▼ Context",
            "46.3%",
            "████████████████░",
            "",
            "▶ MCP",
            "",
            "▼ Provider Claude Agent",
            "Opus 5.5 · high",
            "5h 12%  7d 13%  7d Fable 0%",
            "resets Dec 12 at 9:59am",
            "",
            "▼ Subagents",
        ],
    );
    let rows = column_text(&h, 160);
    // The 7 newest, 9 to 3, the running two with the spinner (whose frame moves), each in
    // three rows; then `2 more…`.
    let spinner = |row: &str| row.chars().next().is_some_and(|c| c != '✓' && c != ' ');
    for (k, n) in (3..=9).rev().enumerate() {
        let title = &rows[15 + 3 * k];
        let rest: String = title.chars().skip(1).collect();
        assert!(
            rest.starts_with(&format!(" {n}: Task number {n}")),
            "{rows:?}"
        );
        assert_eq!(spinner(title), n >= 8, "{rows:?}");
        assert!(
            rows[16 + 3 * k].starts_with("  worker · Opus 5.5 · high"),
            "{rows:?}"
        );
        assert!(rows[17 + 3 * k].starts_with("  "), "{rows:?}");
    }
    assert_eq!(rows[36], "  2 more…", "{rows:?}");
    h.capture("opencode-quota");

    // A click on `2 more…` shows all nine (the content then scrolls): subagent 2 takes the
    // row of `more…`.
    h.click(36, 160 - WIDTH + 4);
    let deadline = std::time::Instant::now() + TIMEOUT;
    while !column_text(&h, 160)[36].starts_with("✓ 2: Task number 2") {
        assert!(
            std::time::Instant::now() < deadline,
            "the full list never showed; the screen is:\n{}",
            h.screen_text()
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.capture("opencode-quota-full");
}

#[test]
fn a_shown_subagent_is_highlighted_and_the_back_row_asks_the_plugin_for_the_main_session() {
    // The plugin's snapshot says the TUI shows `ses_child`.
    let mut snapshot = opencode_snapshot();
    snapshot["data"]["shown"] = "ses_child".into();
    let bin = reporting_opencode_with(true, &snapshot);
    let mut h = started(builder(bin.path(), (160, 40)));
    h.send_keys("opencode\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    let mut rows = vec!["Redesign TUI to match OpenCode", "← Back to main"];
    rows.extend(OPENCODE_ROWS.iter().skip(1));
    wait_for_column(&h, 160, "the back row", &rows);
    h.capture("opencode-shown");
    // A click on the back row: `@main` goes to the plugin, which the fake prints.
    let (row, x) = find(&h, "Back to main").unwrap();
    h.click(row, x + 1);
    h.wait_for_text("opened @main", TIMEOUT);
    h.capture("opencode-back-to-main");
}

/// The agent state of the first panel's terminal, from `deck ls --json`.
fn opencode_agent(h: &Harness) -> serde_json::Value {
    let out = h.run_deck(&["ls", "--json"]);
    let doc: serde_json::Value = serde_json::from_str(&support::stdout(&out)).unwrap();
    doc["sessions"][0]["spaces"][0]["panels"][0]["terminals"][0]["agent"].clone()
}
