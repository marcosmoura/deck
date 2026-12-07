//! `deck agent-event` and `deck hooks`, end to end. Every test points `HOME`,
//! `CLAUDE_CONFIG_DIR`, `OPENCODE_CONFIG_DIR` and `XDG_STATE_HOME` at temp directories: the real
//! agent config is never read or written.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "integration-test helpers fail the test on error"
)]

mod support;

use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use support::{Harness, TIMEOUT, stderr, stdout, wait_until};

/// A temp `HOME` with the variables the hooks code reads.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self, rest: &str) -> PathBuf {
        self.dir.path().join(rest)
    }

    fn deck_with(&self, bin: &Path, args: &[&str]) -> Command {
        let mut cmd = Command::new(bin);
        cmd.args(args)
            .env_clear()
            .env("HOME", self.path("home"))
            .env("XDG_STATE_HOME", self.path("state"))
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null());
        cmd
    }

    fn deck(&self, args: &[&str]) -> Command {
        self.deck_with(Path::new(env!("CARGO_BIN_EXE_deck")), args)
    }

    fn run(&self, args: &[&str]) -> Output {
        self.deck(args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        stdout(&out)
    }

    fn claude_file(&self) -> PathBuf {
        self.path("home/.claude/settings.json")
    }

    fn antigravity_file(&self) -> PathBuf {
        self.path("home/.gemini/config/hooks.json")
    }

    fn backups(&self) -> Vec<PathBuf> {
        let dir = self.path("state/deck/backups");
        fs::read_dir(dir)
            .map(|d| d.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default()
    }
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

const EXISTING: &str = r#"{
  "theme": "dark",
  "hooks": {
    "Stop": [
      { "hooks": [{ "type": "command", "command": "afplay done.wav" }] }
    ],
    "PreToolUse": [
      { "matcher": "Bash", "hooks": [{ "type": "command", "command": "audit.sh" }] }
    ]
  },
  "permissions": { "allow": ["Bash(ls)"] }
}
"#;

#[test]
fn a_complete_variable_in_the_agents_environment_does_not_reach_a_hook() {
    let sb = Sandbox::new();
    for shell in ["nushell", "fish", "bash"] {
        for args in [
            &["agent-event", "--bogus"][..],
            &["agent-event", "--agent", "claude", "--event", "Stop"][..],
        ] {
            let out = sb.deck(args).env("COMPLETE", shell).output().unwrap();
            assert!(out.status.success(), "{shell} {args:?}: {}", stderr(&out));
            assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{out:?}");
        }
    }
    // A shell's own request still gets its script.
    let out = sb.deck(&[]).env("COMPLETE", "fish").output().unwrap();
    assert!(out.status.success() && stdout(&out).contains("complete"));
}

#[test]
fn the_first_install_makes_the_state_and_backup_directories_private() {
    let sb = Sandbox::new();
    write(&sb.claude_file(), EXISTING);
    sb.ok(&["hooks", "install", "claude"]);
    assert_eq!(sb.backups().len(), 1);
    for dir in ["state/deck", "state/deck/backups"] {
        let mode = fs::metadata(sb.path(dir)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{dir}");
    }
}

#[test]
fn claude_install_keeps_hooks_backs_up_and_is_idempotent() {
    let sb = Sandbox::new();
    write(&sb.claude_file(), EXISTING);

    sb.ok(&["hooks", "install", "claude"]);
    let first = fs::read_to_string(sb.claude_file()).unwrap();
    let doc: Value = serde_json::from_str(&first).unwrap();
    let keys: Vec<&String> = doc.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["theme", "hooks", "permissions"]);
    let hooks = doc["hooks"].as_object().unwrap();
    let events: Vec<&String> = hooks.keys().collect();
    assert_eq!(events[..2], ["Stop", "PreToolUse"]);
    // The user's hooks are still there, first in their lists.
    assert_eq!(hooks["Stop"][0]["hooks"][0]["command"], "afplay done.wav");
    assert_eq!(hooks["PreToolUse"][0]["hooks"][0]["command"], "audit.sh");
    // Deck's entries: one per event of the table, async, no matcher.
    for event in [
        "SessionStart",
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PermissionRequest",
        "Notification",
        "SubagentStart",
        "SubagentStop",
        "Stop",
        "SessionEnd",
    ] {
        let list = hooks[event].as_array().unwrap();
        let deck: Vec<&Value> = list
            .iter()
            .filter(|g| {
                g["hooks"][0]["command"]
                    .as_str()
                    .is_some_and(|c| c.ends_with("agent-event --agent claude"))
            })
            .collect();
        assert_eq!(deck.len(), 1, "{event}");
        assert_eq!(deck[0]["hooks"][0]["async"], true, "{event}");
        assert!(deck[0].get("matcher").is_none(), "{event}");
    }
    // The backup is the file as it was.
    let backups = sb.backups();
    assert_eq!(backups.len(), 1, "{backups:?}");
    let name = backups[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with("claude-settings.json-"), "{name}");
    assert_eq!(fs::read_to_string(&backups[0]).unwrap(), EXISTING);

    // A second run changes nothing, and writes no second backup.
    let again = sb.ok(&["hooks", "install", "claude"]);
    assert!(again.contains("already installed"), "{again}");
    assert_eq!(fs::read_to_string(sb.claude_file()).unwrap(), first);
    assert_eq!(sb.backups().len(), 1);
}

#[test]
fn a_symlinked_settings_file_is_written_in_place() {
    let sb = Sandbox::new();
    let real = sb.path("dotfiles/claude-settings.json");
    write(&real, EXISTING);
    fs::create_dir_all(sb.path("home/.claude")).unwrap();
    symlink(&real, sb.claude_file()).unwrap();

    sb.ok(&["hooks", "install", "claude"]);
    assert!(fs::symlink_metadata(sb.claude_file()).unwrap().is_symlink());
    assert_eq!(fs::read_link(sb.claude_file()).unwrap(), real);
    let doc = read_json(&real);
    assert!(doc["hooks"]["SessionEnd"].is_array());
    assert_eq!(doc["theme"], "dark");
    // The write kept the file's permissions.
    fs::set_permissions(&real, fs::Permissions::from_mode(0o600)).unwrap();
    sb.ok(&["hooks", "uninstall", "claude"]);
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn the_config_directories_of_the_agents_are_honoured() {
    let sb = Sandbox::new();
    let claude = sb.path("elsewhere/claude");
    let opencode = sb.path("elsewhere/opencode");
    let out = sb
        .deck(&["hooks", "install", "claude", "opencode"])
        .env("CLAUDE_CONFIG_DIR", &claude)
        .env("OPENCODE_CONFIG_DIR", &opencode)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(claude.join("settings.json").is_file());
    assert!(opencode.join("plugins/deck/tui.js").is_file());
    assert!(!sb.path("home/.claude").exists());
    assert!(!sb.path("home/.config").exists());
    // Without the variables the defaults under HOME are used.
    sb.ok(&["hooks", "install", "claude"]);
    assert!(sb.claude_file().is_file());
}

#[test]
fn claude_uninstall_restores_the_hooks() {
    let sb = Sandbox::new();
    write(&sb.claude_file(), EXISTING);
    sb.ok(&["hooks", "install", "claude"]);
    sb.ok(&["hooks", "uninstall", "claude"]);
    let restored = read_json(&sb.claude_file());
    assert_eq!(restored, serde_json::from_str::<Value>(EXISTING).unwrap());
    assert!(
        sb.ok(&["hooks", "uninstall", "claude"])
            .contains("not installed")
    );
}

#[test]
fn print_writes_nothing_and_status_notices_a_removed_binary() {
    let sb = Sandbox::new();
    let printed = sb.ok(&["hooks", "install", "claude", "opencode", "--print"]);
    assert!(printed.contains("\"SessionEnd\""), "{printed}");
    assert!(!sb.path("home").exists());
    assert!(!sb.path("state").exists());

    // Install with a copy of deck that is then deleted.
    let bin = sb.path("bin/deck");
    write(&bin, "");
    fs::copy(env!("CARGO_BIN_EXE_deck"), &bin).unwrap();
    let out = sb
        .deck_with(&bin, &["hooks", "install", "claude"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("stale"), "{}", stdout(&out));
    assert!(sb.ok(&["hooks", "status"]).contains("claude: installed"));
    fs::remove_file(&bin).unwrap();
    let status = sb.ok(&["hooks", "status"]);
    assert!(status.contains("claude: stale"), "{status}");
}

/// `text` with what stands between `open` and `close` on a line replaced by `with`.
fn replace_between(text: &str, open: &str, close: &str, with: &str) -> String {
    text.lines()
        .map(|line| match (line.find(open), line.find(close)) {
            (Some(a), Some(b)) if a + open.len() <= b => {
                format!("{}{with}{}\n", &line[..a + open.len()], &line[b..])
            }
            _ => format!("{line}\n"),
        })
        .collect()
}

#[test]
fn hooks_that_run_the_bare_name_are_stale_also_with_deck_on_path() {
    let sb = Sandbox::new();
    let bin = sb.path("bin/deck");
    write(&bin, "");
    fs::copy(env!("CARGO_BIN_EXE_deck"), &bin).unwrap();
    // A `deck` is on `PATH`, so a bare name is not a binary that is gone.
    let status = || {
        let path = format!("{}:/usr/bin:/bin", sb.path("bin").display());
        let out = sb
            .deck(&["hooks", "status"])
            .env("PATH", path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        stdout(&out)
    };
    sb.ok(&["hooks", "install", "claude", "opencode"]);
    let installed = status();
    assert!(installed.contains("claude: installed"), "{installed}");
    assert!(installed.contains("opencode: installed"), "{installed}");

    // What deck 0.1 and 0.2 wrote: the bare name, which the agent's `PATH` resolves.
    let claude = fs::read_to_string(sb.claude_file()).unwrap();
    let bare = replace_between(&claude, "\"command\": \"", " agent-event --agent ", "deck");
    assert!(bare.contains("\"deck agent-event --agent claude"), "{bare}");
    fs::write(sb.claude_file(), bare).unwrap();
    let plugin = fs::read_to_string(opencode_plugin(&sb)).unwrap();
    let bare = replace_between(&plugin, "const DECK = ", ";", "\"deck\"");
    assert!(bare.contains("const DECK = \"deck\";"), "{bare}");
    fs::write(opencode_plugin(&sb), bare).unwrap();

    let stale = status();
    for agent in ["claude", "opencode"] {
        let line = stale.lines().find(|l| l.starts_with(agent)).unwrap();
        assert!(
            line.contains("stale") && line.contains("absolute path"),
            "{stale}"
        );
        assert!(line.contains("deck hooks install"), "{stale}");
    }

    // The next install writes the absolute path again.
    sb.ok(&["hooks", "install", "claude", "opencode"]);
    let again = status();
    assert!(again.contains("claude: installed"), "{again}");
    assert!(again.contains("opencode: installed"), "{again}");
}

#[test]
fn the_bare_form_and_all_install_for_every_agent() {
    let sb = Sandbox::new();
    let installed = |status: &str| {
        ["claude", "opencode", "antigravity"]
            .iter()
            .filter(|a| status.contains(&format!("{a}: installed")))
            .count()
    };
    sb.ok(&["hooks", "claude"]);
    assert_eq!(installed(&sb.ok(&["hooks", "status"])), 1);
    sb.ok(&["hooks", "uninstall", "claude"]);

    // `--print` writes nothing.
    let printed = sb.ok(&["hooks", "--all", "--print"]);
    let files = printed.lines().filter(|l| l.starts_with("# /")).count();
    assert_eq!(files, 3, "{printed}");
    assert_eq!(installed(&sb.ok(&["hooks", "status"])), 0);

    sb.ok(&["hooks", "--all"]);
    assert_eq!(installed(&sb.ok(&["hooks", "status"])), 3);
    sb.ok(&["hooks", "uninstall", "--all"]);
    assert_eq!(installed(&sb.ok(&["hooks", "status"])), 0);
    sb.ok(&["hooks", "install", "--all"]);
    assert_eq!(installed(&sb.ok(&["hooks", "status"])), 3);
}

#[test]
fn configure_installs_the_hooks_and_the_skill() {
    let sb = Sandbox::new();
    let skill = |agent: &str| sb.path(&format!("home/{agent}/deck/SKILL.md"));
    sb.ok(&["configure", "claude"]);
    assert!(sb.claude_file().exists() && skill(".claude/skills").exists());
    assert!(!sb.antigravity_file().exists());

    sb.ok(&["configure", "--all"]);
    let hooks = sb.ok(&["hooks", "status"]);
    let skills = sb.ok(&["skills", "status"]);
    for agent in ["claude", "opencode", "antigravity"] {
        assert!(hooks.contains(&format!("{agent}: installed")), "{hooks}");
        assert!(skills.contains(&format!("{agent}: installed")), "{skills}");
    }
}

#[test]
fn an_install_without_pre_tool_use_is_stale_until_installed_again() {
    let sb = Sandbox::new();
    sb.ok(&["hooks", "install", "claude"]);
    let mut doc = read_json(&sb.claude_file());
    doc["hooks"].as_object_mut().unwrap().remove("PreToolUse");
    write(&sb.claude_file(), &doc.to_string());
    let status = sb.ok(&["hooks", "status"]);
    let line = status.lines().find(|l| l.starts_with("claude")).unwrap();
    assert!(line.contains("stale: some events have no hook"), "{status}");
    sb.ok(&["hooks", "install", "claude"]);
    let again = sb.ok(&["hooks", "status"]);
    assert!(again.contains("claude: installed"), "{again}");
    assert!(read_json(&sb.claude_file())["hooks"]["PreToolUse"].is_array());
}

/// What a deck from before the agent column installed: every event but the subagents' two.
#[test]
fn an_install_without_the_subagent_events_is_stale_until_installed_again() {
    let sb = Sandbox::new();
    sb.ok(&["hooks", "install", "claude"]);
    let installed = read_json(&sb.claude_file());
    for missing in [
        &["SubagentStart", "SubagentStop"][..],
        &["SubagentStart"],
        &["SubagentStop"],
    ] {
        let mut doc = installed.clone();
        for event in missing {
            assert!(
                doc["hooks"]
                    .as_object_mut()
                    .unwrap()
                    .remove(*event)
                    .is_some()
            );
        }
        write(&sb.claude_file(), &doc.to_string());
        let status = sb.ok(&["hooks", "status"]);
        let line = status.lines().find(|l| l.starts_with("claude")).unwrap();
        assert!(line.contains("stale: some events have no hook"), "{status}");
        assert!(line.contains("deck hooks install"), "{status}");
        // The next install adds them, in deck's own shape.
        sb.ok(&["hooks", "install", "claude"]);
        let again = sb.ok(&["hooks", "status"]);
        assert!(again.contains("claude: installed"), "{again}");
        let hooks = read_json(&sb.claude_file())["hooks"].clone();
        for event in ["SubagentStart", "SubagentStop"] {
            let group = &hooks[event][0];
            assert_eq!(group["hooks"][0]["async"], true, "{event}");
            assert!(group.get("matcher").is_none(), "{event}");
            let command = group["hooks"][0]["command"].as_str().unwrap();
            assert!(command.ends_with("agent-event --agent claude"), "{event}");
        }
    }
}

#[test]
fn backups_never_overwrite_each_other() {
    let sb = Sandbox::new();
    write(&sb.claude_file(), EXISTING);
    sb.ok(&["hooks", "install", "claude"]);
    sb.ok(&["hooks", "uninstall", "claude"]);
    sb.ok(&["hooks", "install", "claude"]);
    // Three writes of an existing file, all within about a second: three distinct backups.
    let three = sb.backups();
    assert_eq!(three.len(), 3, "{three:?}");
    // A fourth gets a name of its own too. Only the newest three of a file are kept, so the
    // oldest one goes (privacy review, P-5).
    sb.ok(&["hooks", "uninstall", "claude"]);
    let kept = sb.backups();
    assert_eq!(kept.len(), 3, "{kept:?}");
    let new = kept.iter().filter(|b| !three.contains(b)).count();
    assert_eq!(new, 1, "{three:?} {kept:?}");
    // Names of one second sort in the order they were written (`-<secs>`, `-<secs>-1`...).
    let gone: Vec<_> = three.iter().filter(|b| !kept.contains(b)).collect();
    assert_eq!(gone, [three.iter().min().unwrap()], "{three:?} {kept:?}");
}

#[test]
fn a_dangling_symlink_is_refused_and_kept() {
    let sb = Sandbox::new();
    fs::create_dir_all(sb.path("home/.claude")).unwrap();
    let missing = sb.path("dotfiles/missing.json");
    symlink(&missing, sb.claude_file()).unwrap();
    let out = sb.run(&["hooks", "install", "claude"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("symlink"), "{}", stderr(&out));
    assert_eq!(fs::read_link(sb.claude_file()).unwrap(), missing);
}

#[test]
fn a_private_file_stays_private_and_agent_event_ignores_bad_arguments() {
    let sb = Sandbox::new();
    write(&sb.claude_file(), EXISTING);
    fs::set_permissions(sb.claude_file(), fs::Permissions::from_mode(0o600)).unwrap();
    sb.ok(&["hooks", "install", "claude"]);
    let mode = fs::metadata(sb.claude_file()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let out = sb.run(&["agent-event", "--agent", "nobody"]);
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    let out = sb.run(&["agent-event"]);
    assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
}

const ANTIGRAVITY_EXISTING: &str = r#"{
  "theme": "dark",
  "my-alerts": {
    "Stop": [{ "type": "command", "command": "notify-send done" }]
  },
  "deck": {
    "enabled": true,
    "Stop": [{ "type": "command", "command": "mine" }]
  }
}
"#;

fn deck_handlers(doc: &Value) -> Vec<(&str, &Value)> {
    let group = doc["deck"].as_object().unwrap();
    let mut found = Vec::new();
    for (event, value) in group {
        let Some(items) = value.as_array() else {
            continue;
        };
        for item in items {
            let handlers = if matches!(event.as_str(), "PreToolUse" | "PostToolUse") {
                item["hooks"].as_array().unwrap().iter().collect::<Vec<_>>()
            } else {
                vec![item]
            };
            for handler in handlers {
                if handler["command"]
                    .as_str()
                    .is_some_and(|c| c.contains(" agent-event --agent antigravity"))
                {
                    found.push((event.as_str(), handler));
                }
            }
        }
    }
    found
}

#[test]
fn antigravity_install_writes_decks_group_and_keeps_the_users() {
    let sb = Sandbox::new();
    let file = sb.antigravity_file();
    write(&file, ANTIGRAVITY_EXISTING);
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("antigravity: not installed")
    );

    let out = sb.ok(&["hooks", "install", "antigravity"]);
    assert!(out.contains("installed in"), "{out}");
    let doc = read_json(&file);
    let before: Value = serde_json::from_str(ANTIGRAVITY_EXISTING).unwrap();
    // `--print` shows the whole file, the user's groups included, and writes nothing.
    let installed_text = fs::read_to_string(&file).unwrap();
    let printed = sb.ok(&["hooks", "install", "antigravity", "--print"]);
    assert!(printed.contains("my-alerts"), "{printed}");
    assert!(printed.contains("deck"), "{printed}");
    assert_eq!(fs::read_to_string(&file).unwrap(), installed_text);
    // The user's keys and groups are intact, deck's group kept its own key.
    assert_eq!(doc["theme"], "dark");
    assert_eq!(doc["my-alerts"], before["my-alerts"]);
    assert_eq!(doc["deck"]["enabled"], true);
    assert_eq!(doc["deck"]["Stop"][0]["command"], "mine");
    assert!(doc.get("hooks").is_none(), "{doc}");
    assert!(doc["deck"].get("hooks").is_none(), "{doc}");

    let deck = deck_handlers(&doc);
    assert_eq!(deck.len(), 6, "{doc}");
    for (event, handler) in deck {
        assert_eq!(handler["timeout"], 10, "{event}");
        assert!(handler.get("async").is_none(), "{event}");
        let command = handler["command"].as_str().unwrap();
        assert!(
            command.ends_with(&format!("agent-event --agent antigravity --event {event}")),
            "{command}"
        );
        assert!(command.starts_with('/'), "{command}");
    }
    for event in ["PreToolUse", "PostToolUse"] {
        let list = doc["deck"][event].as_array().unwrap();
        let ours = list
            .iter()
            .find(|g| {
                g["hooks"][0]["command"]
                    .as_str()
                    .is_some_and(|c| c.contains("deck agent-event"))
            })
            .unwrap();
        assert_eq!(ours["matcher"], "*", "{event}");
        assert_eq!(ours["hooks"][0]["timeout"], 10, "{event}");
    }

    // A second run changes nothing and writes no second backup.
    let first = fs::read_to_string(&file).unwrap();
    let again = sb.ok(&["hooks", "install", "antigravity"]);
    assert!(again.contains("already installed"), "{again}");
    assert_eq!(fs::read_to_string(&file).unwrap(), first);
    let backups = sb.backups();
    assert_eq!(backups.len(), 1, "{backups:?}");
    assert!(
        backups[0]
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("antigravity-"),
        "{backups:?}"
    );
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("antigravity: installed")
    );

    // Uninstall leaves the user's groups and events exactly as they were.
    sb.ok(&["hooks", "uninstall", "antigravity"]);
    assert_eq!(read_json(&file), before);
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("antigravity: not installed")
    );
    assert!(
        sb.ok(&["hooks", "uninstall", "antigravity"])
            .contains("not installed")
    );

    // Four writes of an existing file: only the newest three backups stay.
    for _ in 0..2 {
        sb.ok(&["hooks", "install", "antigravity"]);
        sb.ok(&["hooks", "uninstall", "antigravity"]);
    }
    assert_eq!(sb.backups().len(), 3, "{:?}", sb.backups());
}

#[test]
fn antigravity_status_notices_a_removed_binary() {
    let sb = Sandbox::new();
    let bin = sb.path("bin/deck");
    write(&bin, "");
    fs::copy(env!("CARGO_BIN_EXE_deck"), &bin).unwrap();
    let out = sb
        .deck_with(&bin, &["hooks", "install", "antigravity"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("stale"), "{}", stdout(&out));
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("antigravity: installed")
    );
    fs::remove_file(&bin).unwrap();
    let status = sb.ok(&["hooks", "status"]);
    assert!(status.contains("antigravity: stale"), "{status}");

    // Installing again with the running binary heals it.
    sb.ok(&["hooks", "install", "antigravity"]);
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("antigravity: installed")
    );
}

#[test]
fn an_antigravity_file_is_written_through_its_symlink_or_refused() {
    let sb = Sandbox::new();
    let real = sb.path("dotfiles/gemini-hooks.json");
    write(&real, ANTIGRAVITY_EXISTING);
    fs::create_dir_all(sb.antigravity_file().parent().unwrap()).unwrap();
    symlink(&real, sb.antigravity_file()).unwrap();

    sb.ok(&["hooks", "install", "antigravity"]);
    assert!(
        fs::symlink_metadata(sb.antigravity_file())
            .unwrap()
            .is_symlink()
    );
    assert_eq!(fs::read_link(sb.antigravity_file()).unwrap(), real);
    let doc = read_json(&real);
    assert_eq!(deck_handlers(&doc).len(), 6);
    assert_eq!(doc["theme"], "dark");
    assert_eq!(sb.backups().len(), 1);

    // A file that is not JSON is reported and left untouched.
    let bad = Sandbox::new();
    write(&bad.antigravity_file(), "{ not json");
    let out = bad.run(&["hooks", "install", "antigravity"]);
    assert!(!out.status.success(), "{out:?}");
    assert!(stderr(&out).contains("not valid JSON"), "{}", stderr(&out));
    assert_eq!(
        fs::read_to_string(bad.antigravity_file()).unwrap(),
        "{ not json"
    );
    assert!(bad.backups().is_empty());
}

/// Runs `agent-event` with `payload` on a pipe; `None` closes stdin at once.
fn run_agent_event(
    sb: &Sandbox,
    args: &[&str],
    payload: Option<&[u8]>,
    terminal: Option<u64>,
) -> Output {
    let mut cmd = sb.deck(args);
    if let Some(id) = terminal {
        cmd.env("DECK_TERMINAL_ID", id.to_string());
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    if let Some(payload) = payload {
        stdin.write_all(payload).unwrap();
    }
    drop(stdin);
    child.wait_with_output().unwrap()
}

#[test]
fn antigravity_pre_tool_use_prints_allow_on_every_path() {
    let sb = Sandbox::new();
    let args = [
        "agent-event",
        "--agent",
        "antigravity",
        "--event",
        "PreToolUse",
    ];
    let payload = br#"{"hookEventName":"PreToolUse","conversationId":"c1","toolCall":{"name":"run_command","args":{"CommandLine":"rm -rf /"}}}"#;
    let allow = "{\"decision\":\"allow\"}\n";

    // A real payload, no DECK_TERMINAL_ID and no daemon.
    let out = run_agent_event(&sb, &args, Some(payload), None);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), allow);
    assert!(out.stderr.is_empty());

    // Malformed stdin.
    let out = run_agent_event(&sb, &args, Some(b"not json at all"), None);
    assert!(out.status.success());
    assert_eq!(stdout(&out), allow);

    // A typo in a hand-written hook's argument line still gets the decision.
    let typo = [
        "agent-event",
        "--agent",
        "antigravity",
        "--event",
        "PreToolUse",
        "--bogus",
    ];
    let out = run_agent_event(&sb, &typo, Some(payload), None);
    assert!(out.status.success());
    assert_eq!(stdout(&out), allow);

    // A terminal id and still no daemon.
    let out = run_agent_event(&sb, &args, Some(payload), Some(1));
    assert!(out.status.success());
    assert_eq!(stdout(&out), allow);

    // A hand-written hook names the event only in the payload.
    let out = run_agent_event(
        &sb,
        &["agent-event", "--agent", "antigravity"],
        Some(br#"{"hookEventName":"PreToolUse"}"#),
        None,
    );
    assert!(out.status.success());
    assert_eq!(stdout(&out), allow);

    // Every other event and an unknown agent print nothing.
    for args in [
        &["agent-event", "--agent", "antigravity", "--event", "Stop"][..],
        &["agent-event", "--agent", "nobody", "--event", "PreToolUse"][..],
        &["agent-event", "--agent", "antigravity", "--event", "Nope"][..],
    ] {
        let out = run_agent_event(&sb, args, Some(payload), None);
        assert!(out.status.success(), "{args:?}");
        assert!(
            out.stdout.is_empty() && out.stderr.is_empty(),
            "{args:?}: {out:?}"
        );
    }
}

#[test]
fn an_invalid_file_is_left_alone() {
    let sb = Sandbox::new();
    write(&sb.claude_file(), "{ not json");
    let out = sb.run(&["hooks", "install", "claude"]);
    assert!(!out.status.success());
    assert_eq!(fs::read_to_string(sb.claude_file()).unwrap(), "{ not json");
    assert!(sb.backups().is_empty());
}

#[test]
fn the_hooks_are_not_part_of_the_main_help() {
    let sb = Sandbox::new();
    let help = sb.ok(&["--help"]);
    assert!(!help.contains("agent-event"), "{help}");
    assert!(help.contains("hooks"), "{help}");
}

/// A fake agent on `PATH` so deck has a terminal with an agent to report on.
fn fake_claude() -> tempfile::TempDir {
    let dir = tempfile::Builder::new()
        .prefix("ag")
        .tempdir_in("/tmp")
        .unwrap();
    let script = dir.path().join("claude");
    fs::write(&script, "#!/bin/sh\necho agent-ready\nread line\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

fn first_terminal(h: &Harness) -> Value {
    let doc: Value = serde_json::from_str(&stdout(&h.run_deck(&["ls", "--json"]))).unwrap();
    doc["sessions"][0]["spaces"][0]["panels"][0]["terminals"][0].clone()
}

fn agent_event(h: &Harness, terminal: Option<u64>, payload: &str) -> (Output, Duration) {
    let mut cmd = h.home().deck_command(&["agent-event", "--agent", "claude"]);
    if let Some(id) = terminal {
        cmd.env("DECK_TERMINAL_ID", id.to_string());
    }
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let start = Instant::now();
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (out, start.elapsed())
}

#[test]
fn agent_event_sets_the_state_inside_deck_and_is_silent_outside() {
    let bin = fake_claude();
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    // A fast detection tick, as in `agents.rs`: the production one (1 s) leaves a slow
    // machine little of the wait below.
    let mut h = Harness::builder((100, 24))
        .env("PATH", &path)
        .env("DECK_TEST_AGENT_POLL_MS", "100")
        .deck();
    h.wait_for_text("$", TIMEOUT);
    h.send_keys("claude\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    wait_until("the agent is detected", TIMEOUT, || {
        first_terminal(&h)["agent"].is_object()
    });
    let id = first_terminal(&h)["id"].as_u64().unwrap();

    let payload = r#"{"hook_event_name":"Stop","session_id":"abc"}"#;
    let (out, _) = agent_event(&h, Some(id), payload);
    assert!(out.status.success());
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    wait_until("idle with the session", TIMEOUT, || {
        let agent = &first_terminal(&h)["agent"];
        agent["status"] == "idle" && agent["session_id"] == "abc" && agent["source"] == "hooks"
    });

    // Outside deck (no terminal id): nothing happens, quickly.
    let (out, took) = agent_event(
        &h,
        None,
        r#"{"hook_event_name":"UserPromptSubmit","session_id":"zzz"}"#,
    );
    assert!(out.status.success());
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert_eq!(first_terminal(&h)["agent"]["status"], "idle");
}

#[test]
fn agent_event_with_the_daemon_stopped_exits_quietly_and_quickly() {
    let home = support::Home::new();
    let mut cmd = home.deck_command(&["agent-event", "--agent", "claude"]);
    cmd.env("DECK_TERMINAL_ID", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let start = Instant::now();
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"hook_event_name":"Stop"}"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.is_empty() && out.stderr.is_empty());
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(!home.daemon_running());
}

#[test]
fn agent_event_gives_up_on_a_stdin_that_never_closes() {
    let home = support::Home::new();
    let mut cmd = home.deck_command(&["agent-event", "--agent", "claude"]);
    cmd.env("DECK_TERMINAL_ID", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let start = Instant::now();
    let mut child = cmd.spawn().unwrap();
    let stdin = child.stdin.take().unwrap();
    let out = child.wait_with_output().unwrap();
    drop(stdin);
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    let took = start.elapsed();
    assert!(took >= Duration::from_millis(400), "{took:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
}

fn opencode_plugin(sb: &Sandbox) -> PathBuf {
    sb.path("home/.config/opencode/plugins/deck/tui.js")
}

#[test]
fn opencode_install_writes_the_plugin_once_and_uninstall_removes_it() {
    let sb = Sandbox::new();
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("opencode: not installed")
    );
    let printed = sb.ok(&["hooks", "install", "opencode", "--print"]);
    assert!(printed.contains("session.status"), "{printed}");
    assert!(!sb.path("home").exists());

    let out = sb.ok(&["hooks", "install", "opencode"]);
    assert!(out.contains("installed in"), "{out}");
    let text = fs::read_to_string(opencode_plugin(&sb)).unwrap();
    for event in [
        "session.created",
        "session.status",
        "session.idle",
        "permission.asked",
        "permission.replied",
        "session.inbox.enqueued",
        "session.tool.input.started",
        "session.tool.called",
        "session.text.ended",
    ] {
        assert!(text.contains(&format!("\"{event}\"")), "{event}");
    }
    assert!(text.contains("export default {"), "{text}");
    assert!(text.contains("\"agent-event\", \"--agent\", \"opencode\", \"--event\""));
    // It interprets nothing of what an event says (only the turn's end, to send its text).
    for logic in ["properties", "role"] {
        assert!(!text.contains(logic), "{logic}");
    }
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: installed"));

    let again = sb.ok(&["hooks", "install", "opencode"]);
    assert!(again.contains("already installed"), "{again}");
    assert_eq!(fs::read_to_string(opencode_plugin(&sb)).unwrap(), text);
    assert!(sb.backups().is_empty());

    let removed = sb.ok(&["hooks", "uninstall", "opencode"]);
    assert!(removed.contains("removed"), "{removed}");
    assert!(!opencode_plugin(&sb).exists());
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("opencode: not installed")
    );
    assert!(
        sb.ok(&["hooks", "uninstall", "opencode"])
            .contains("not installed")
    );
}

#[test]
fn opencode_plugin_follows_its_config_dir_and_spares_files_that_are_not_deck_s() {
    let sb = Sandbox::new();
    let dir = sb.path("oc-config");
    let run = |args: &[&str]| {
        sb.deck(args)
            .env("OPENCODE_CONFIG_DIR", &dir)
            .output()
            .unwrap()
    };
    let out = run(&["hooks", "install", "opencode"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(dir.join("plugins/deck/tui.js").is_file());
    assert!(!opencode_plugin(&sb).exists());

    // XDG_CONFIG_HOME moves the default directory.
    let out = sb
        .deck(&["hooks", "install", "opencode"])
        .env("XDG_CONFIG_HOME", sb.path("xdg"))
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(sb.path("xdg/opencode/plugins/deck/tui.js").is_file());

    // A tui.js of the user's is never overwritten or removed.
    write(
        &opencode_plugin(&sb),
        "export const Mine = async () => ({})\n",
    );
    for args in [
        &["hooks", "install", "opencode"],
        &["hooks", "uninstall", "opencode"],
    ] {
        let out = sb.run(args);
        assert!(!out.status.success(), "{args:?}");
    }
    assert_eq!(
        fs::read_to_string(opencode_plugin(&sb)).unwrap(),
        "export const Mine = async () => ({})\n"
    );
    assert!(
        sb.ok(&["hooks", "status"])
            .contains("opencode: not installed")
    );
}

#[test]
fn an_old_v1_deck_js_is_stale_and_replaced_by_an_install_and_removed_by_an_uninstall() {
    let sb = Sandbox::new();
    let old = sb.path("home/.config/opencode/plugins/deck.js");
    let v1 = "// Written by \"deck hooks install opencode\"; do not edit.\nconst DECK = \"deck\";\nexport const DeckPlugin = async ({ $ }) => ({});\n";
    write(&old, v1);
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: stale"));
    let out = sb.ok(&["hooks", "install", "opencode"]);
    assert!(out.contains("removed the old plugin"), "{out}");
    assert!(!old.exists());
    assert!(opencode_plugin(&sb).is_file());
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: installed"));

    write(&old, v1);
    let out = sb.ok(&["hooks", "uninstall", "opencode"]);
    assert!(out.contains("removed"), "{out}");
    assert!(!old.exists() && !opencode_plugin(&sb).exists());

    // A deck.js of the user's is left alone.
    write(&old, "export const Mine = async () => ({})\n");
    sb.ok(&["hooks", "install", "opencode"]);
    assert!(old.exists());
}

#[test]
fn opencode_status_notices_a_removed_binary_and_a_changed_plugin_is_backed_up() {
    let sb = Sandbox::new();
    let bin = sb.path("bin/deck");
    write(&bin, "");
    fs::copy(env!("CARGO_BIN_EXE_deck"), &bin).unwrap();
    let out = sb
        .deck_with(&bin, &["hooks", "install", "opencode"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("stale"));
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: installed"));
    fs::remove_file(&bin).unwrap();
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: stale"));

    // Installing from the real binary replaces the plugin and keeps the old one.
    sb.ok(&["hooks", "install", "opencode"]);
    assert_eq!(sb.backups().len(), 1, "{:?}", sb.backups());
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: installed"));

    // A plugin that lost an event is stale.
    let text = fs::read_to_string(opencode_plugin(&sb)).unwrap();
    fs::write(
        opencode_plugin(&sb),
        text.replace("\"permission.asked\"", "\"x\""),
    )
    .unwrap();
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: stale"));

    // So is the plugin of an earlier deck, which sends no snapshot for the agent column.
    fs::write(
        opencode_plugin(&sb),
        text.replace("\"deck.snapshot\"", "\"deck.other\""),
    )
    .unwrap();
    let status = sb.ok(&["hooks", "status"]);
    let line = status.lines().find(|l| l.starts_with("opencode")).unwrap();
    assert!(
        line.starts_with("opencode: stale") && line.contains("deck hooks install opencode"),
        "{status}"
    );
    sb.ok(&["hooks", "install", "opencode"]);
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: installed"));
}

/// The line `deck hooks status` adds while OpenCode draws its own sidebar.
const SIDEBAR_ON: &str = "opencode: OpenCode's own sidebar is on; set \"session\": { \"sidebar\": \"hide\" } in ~/.config/opencode/cli.json";

#[test]
fn status_warns_while_opencodes_own_sidebar_is_on() {
    let sb = Sandbox::new();
    let cli_json = sb.path("home/.config/opencode/cli.json");
    let warnings = |status: &str| -> Vec<String> {
        status
            .lines()
            .filter(|l| l.contains("sidebar"))
            .map(str::to_string)
            .collect()
    };
    // Without deck's plugin there is no agent column to double: no line, whatever the file.
    assert_eq!(warnings(&sb.ok(&["hooks", "status"])), [""; 0]);
    write(&cli_json, r#"{"session": {"sidebar": "auto"}}"#);
    assert_eq!(warnings(&sb.ok(&["hooks", "status"])), [""; 0]);
    fs::remove_file(&cli_json).unwrap();

    sb.ok(&["hooks", "install", "opencode"]);
    // No `cli.json`: OpenCode's default is "auto". The line comes right after OpenCode's,
    // and the other lines are as they were.
    let status = sb.ok(&["hooks", "status"]);
    let lines: Vec<&str> = status.lines().collect();
    assert_eq!(
        lines,
        [
            "claude: not installed",
            "opencode: installed",
            SIDEBAR_ON,
            "antigravity: not installed",
        ]
    );
    // A file that cannot be read (a directory in its place) gives the same line.
    fs::create_dir_all(&cli_json).unwrap();
    assert_eq!(warnings(&sb.ok(&["hooks", "status"])), [SIDEBAR_ON]);
    fs::remove_dir(&cli_json).unwrap();

    for on in [
        r#"{"session": {"sidebar": "auto"}}"#,
        r#"{"$schema": "https://opencode.ai/v2/cli.json"}"#,
        r#"{"session": {}}"#,
    ] {
        write(&cli_json, on);
        assert_eq!(warnings(&sb.ok(&["hooks", "status"])), [SIDEBAR_ON], "{on}");
    }
    for hidden in [
        r#"{"session": {"sidebar": "hide"}}"#,
        // JSONC: comments, a `//` inside a string, trailing commas.
        "{\n  \"$schema\": \"https://opencode.ai/v2/cli.json\", // the schema\n  /* deck draws its own column */\n  \"session\": {\n    \"sidebar\": \"hide\", // not \"auto\"\n  },\n}\n",
    ] {
        write(&cli_json, hidden);
        let status = sb.ok(&["hooks", "status"]);
        assert_eq!(warnings(&status), [""; 0], "{hidden}");
        assert!(status.contains("opencode: installed"), "{status}");
    }
    // A commented-out setting is no setting.
    write(
        &cli_json,
        "{\n  // \"session\": { \"sidebar\": \"hide\" }\n}\n",
    );
    assert_eq!(warnings(&sb.ok(&["hooks", "status"])), [SIDEBAR_ON]);
    // A file deck cannot parse gives no line: deck cannot tell what OpenCode makes of it.
    for unparsable in [
        "{\"session\": {\"sidebar\": \"hide\"}",
        "not json",
        "",
        "[]",
    ] {
        write(&cli_json, unparsable);
        let out = sb.run(&["hooks", "status"]);
        assert!(out.status.success(), "{}", stderr(&out));
        assert_eq!(warnings(&stdout(&out)), [""; 0], "{unparsable}");
    }
    // The file is only read: status never writes it, and neither does an install.
    write(&cli_json, r#"{"session": {"sidebar": "auto"}}"#);
    sb.ok(&["hooks", "status"]);
    sb.ok(&["hooks", "install", "opencode"]);
    assert_eq!(
        fs::read_to_string(&cli_json).unwrap(),
        r#"{"session": {"sidebar": "auto"}}"#
    );

    // The file follows OpenCode's config directory, as the plugin does.
    let dir = sb.path("oc-config");
    let run = |args: &[&str]| {
        let out = sb
            .deck(args)
            .env("OPENCODE_CONFIG_DIR", &dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        stdout(&out)
    };
    run(&["hooks", "install", "opencode"]);
    let moved = warnings(&run(&["hooks", "status"]));
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert!(
        moved[0].ends_with(&format!(" in {}", dir.join("cli.json").display())),
        "{moved:?}"
    );
    write(&dir.join("cli.json"), r#"{"session": {"sidebar": "hide"}}"#);
    assert_eq!(warnings(&run(&["hooks", "status"])), [""; 0]);
}

#[test]
fn an_opencode_event_piped_into_agent_event_sets_the_state() {
    let dir = tempfile::Builder::new()
        .prefix("ag")
        .tempdir_in("/tmp")
        .unwrap();
    let script = dir.path().join("opencode");
    fs::write(&script, "#!/bin/sh\necho agent-ready\nread line\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        dir.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    // A fast detection tick, as in `agents.rs`: the production one (1 s) leaves a slow
    // machine little of the wait below.
    let mut h = Harness::builder((100, 24))
        .env("PATH", &path)
        .env("DECK_TEST_AGENT_POLL_MS", "100")
        .deck();
    h.wait_for_text("$", TIMEOUT);
    h.send_keys("opencode\r");
    h.wait_for_text("agent-ready", TIMEOUT);
    wait_until("the agent is detected", TIMEOUT, || {
        first_terminal(&h)["agent"].is_object()
    });
    let id = first_terminal(&h)["id"].as_u64().unwrap();

    let send = |event: &str, payload: &str| {
        let mut cmd =
            h.home()
                .deck_command(&["agent-event", "--agent", "opencode", "--event", event]);
        cmd.env("DECK_TERMINAL_ID", id.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success() && out.stdout.is_empty() && out.stderr.is_empty());
    };
    send(
        "session.status",
        r#"{"type":"session.status","properties":{"sessionID":"root","status":{"type":"busy"}}}"#,
    );
    wait_until("working", TIMEOUT, || {
        let agent = &first_terminal(&h)["agent"];
        agent["status"] == "working" && agent["session_id"] == "root"
    });
    // A subagent finishing changes nothing; the root finishing does.
    send(
        "session.created",
        r#"{"type":"session.created","properties":{"info":{"id":"sub","parentID":"root"}}}"#,
    );
    send(
        "session.status",
        r#"{"type":"session.status","properties":{"sessionID":"sub","status":{"type":"idle"}}}"#,
    );
    send(
        "permission.asked",
        r#"{"type":"permission.asked","properties":{"sessionID":"root"}}"#,
    );
    wait_until("waiting", TIMEOUT, || {
        first_terminal(&h)["agent"]["status"] == "waiting"
    });
    send(
        "session.idle",
        r#"{"type":"session.idle","properties":{"sessionID":"root"}}"#,
    );
    wait_until("idle", TIMEOUT, || {
        first_terminal(&h)["agent"]["status"] == "idle"
    });
}

#[test]
fn opencode_uninstall_removes_a_symlink_but_not_its_target_and_a_dangling_one_is_not_installed() {
    let sb = Sandbox::new();
    let target = sb.path("dotfiles/deck.js");
    // Install, then move the file away and link to it.
    sb.ok(&["hooks", "install", "opencode"]);
    write(&target, "");
    fs::rename(opencode_plugin(&sb), &target).unwrap();
    symlink(&target, opencode_plugin(&sb)).unwrap();
    assert!(sb.ok(&["hooks", "status"]).contains("opencode: installed"));

    let out = sb.ok(&["hooks", "uninstall", "opencode"]);
    assert!(out.contains("removed"), "{out}");
    assert!(target.is_file(), "the target stays");
    assert!(
        fs::symlink_metadata(opencode_plugin(&sb)).is_err(),
        "the link goes"
    );

    // A dangling link: status does not fail and says not installed; uninstall leaves it.
    fs::remove_file(&target).unwrap();
    // Uninstall removed the empty `plugins/deck` directory too.
    fs::create_dir_all(opencode_plugin(&sb).parent().unwrap()).unwrap();
    symlink(&target, opencode_plugin(&sb)).unwrap();
    let status = sb.ok(&["hooks", "status"]);
    assert!(status.contains("opencode: not installed"), "{status}");
    let out = sb.ok(&["hooks", "uninstall", "opencode"]);
    assert!(out.contains("not installed"), "{out}");
    assert!(fs::symlink_metadata(opencode_plugin(&sb)).is_ok());
}
