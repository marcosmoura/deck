//! `deck hooks`: installs, removes and checks the hooks that make Claude Code and
//! Antigravity report to `deck agent-event`, and the plugin file that does it for OpenCode.
//!
//! Only the user's own agent config files are touched, and only here. A file is parsed and
//! rewritten with its key order kept, through its symlink, after a backup, by renaming a
//! temp file over it.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use clap::{Args, Subcommand, ValueEnum};
use deck_core::agent_info::OPENCODE_SNAPSHOT;
use deck_core::agents::{AgentKind, OPENCODE_EVENTS, hook_events};
use deck_core::paths::{self, EnvLookup};
use serde_json::{Map, Value, json};

/// The text between the `deck` binary and the agent's name in a hook command; it is what
/// tells deck's entries from the user's.
const MARKER: &str = " agent-event --agent ";

/// The arguments of an install: `deck hooks <agent>...` and `deck hooks install <agent>...`.
#[derive(Debug, Args)]
pub struct InstallArgs {
    /// The agents to install hooks for.
    #[arg(required_unless_present = "all", conflicts_with = "all", value_enum)]
    agents: Vec<HookAgent>,
    /// Install for every agent.
    #[arg(long)]
    all: bool,
    /// Print what would be written and write nothing.
    #[arg(long)]
    print: bool,
}

#[derive(Debug, Subcommand)]
pub enum HooksCommand {
    /// Adds deck's hooks to the agents' config files (keeps a backup; safe to repeat). The
    /// same as `deck hooks <agent>...`.
    Install(InstallArgs),
    /// Removes only deck's hooks.
    Uninstall {
        /// The agents to remove hooks from.
        #[arg(required_unless_present = "all", conflicts_with = "all", value_enum)]
        agents: Vec<HookAgent>,
        /// Remove from every agent.
        #[arg(long)]
        all: bool,
    },
    /// Says for each agent whether deck's hooks are installed.
    Status,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HookAgent {
    Claude,
    Opencode,
    Antigravity,
}

impl HookAgent {
    pub(crate) const ALL: [Self; 3] = [Self::Claude, Self::Opencode, Self::Antigravity];

    fn kind(self) -> AgentKind {
        match self {
            Self::Claude => AgentKind::Claude,
            Self::Opencode => AgentKind::OpenCode,
            Self::Antigravity => AgentKind::Antigravity,
        }
    }

    fn name(self) -> &'static str {
        self.kind().name()
    }

    /// The file that holds the agent's hooks.
    fn file(self, env: EnvLookup<'_>) -> anyhow::Result<PathBuf> {
        let set = |name: &str| env(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = || set("HOME").context("cannot find the home directory: HOME is not set");
        Ok(match self {
            Self::Claude => set("CLAUDE_CONFIG_DIR")
                .map_or_else(|| home().map(|h| h.join(".claude")), Ok)?
                .join("settings.json"),
            Self::Opencode => opencode_config_dir(env)?
                .join("plugins")
                .join(PLUGIN_DIR)
                .join(PLUGIN_FILE),
            // The global file of the CLI, app and IDE; `agy` 1.5.23 has no override.
            Self::Antigravity => home()?.join(".gemini").join("config").join("hooks.json"),
        })
    }

    /// One handler, running `command`.
    fn handler(self, command: &str) -> Value {
        match self {
            Self::Claude => json!({ "type": "command", "command": command, "async": true }),
            // Antigravity has no `async`: a handler is a command with a timeout.
            Self::Antigravity => json!({ "type": "command", "command": command, "timeout": 10 }),
            Self::Opencode => Value::Null,
        }
    }

    /// One entry of an event's list, running `command`.
    fn group(self, event: &str, command: &str) -> Value {
        match self {
            Self::Claude => json!({ "hooks": [self.handler(command)] }),
            Self::Antigravity => {
                let handler = self.handler(&format!("{command} --event {event}"));
                if antigravity_tool_event(event) {
                    json!({ "matcher": "*", "hooks": [handler] })
                } else {
                    handler
                }
            }
            Self::Opencode => Value::Null,
        }
    }

    /// A new file: Claude Code and Antigravity want a bare object.
    fn empty(self) -> Value {
        match self {
            Self::Claude | Self::Antigravity => json!({}),
            Self::Opencode => Value::Null,
        }
    }
}

/// OpenCode's config directory: `$OPENCODE_CONFIG_DIR`, else `$XDG_CONFIG_HOME/opencode`,
/// by default `~/.config/opencode`.
fn opencode_config_dir(env: EnvLookup<'_>) -> anyhow::Result<PathBuf> {
    let set = |name: &str| env(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(dir) = set("OPENCODE_CONFIG_DIR") {
        return Ok(dir);
    }
    let config = match set("XDG_CONFIG_HOME") {
        Some(config) => config,
        None => set("HOME")
            .context("cannot find the home directory: HOME is not set")?
            .join(".config"),
    };
    Ok(config.join("opencode"))
}

/// Runs `deck hooks`: the subcommand, or an install when there is none.
pub fn run(command: Option<HooksCommand>, bare: InstallArgs) -> anyhow::Result<ExitCode> {
    let env = |name: &str| std::env::var(name).ok();
    match command.unwrap_or(HooksCommand::Install(bare)) {
        HooksCommand::Install(InstallArgs { agents, all, print }) => {
            install(if all { &HookAgent::ALL } else { &agents }, print, &env)
        }
        HooksCommand::Uninstall { agents, all } => {
            uninstall(if all { &HookAgent::ALL } else { &agents }, &env)
        }
        HooksCommand::Status => status(&env),
    }
}

// --- the hook commands ---------------------------------------------------------------------

/// Whether a hook command is one of deck's.
fn is_deck_command(command: &str) -> bool {
    command.split_once(MARKER).is_some_and(|(before, _)| {
        let before = before.trim_end_matches('\'');
        before == "deck" || before.ends_with("/deck")
    })
}

/// The path of the binary a hook command runs, when it is an absolute one.
fn command_binary(command: &str) -> Option<PathBuf> {
    let path = command_program(command)?;
    path.starts_with('/').then(|| PathBuf::from(path))
}

/// The program of a deck hook command, with its shell quoting undone.
fn command_program(command: &str) -> Option<String> {
    let (before, _) = command.split_once(MARKER)?;
    Some(
        match before.strip_prefix('\'').and_then(|b| b.strip_suffix('\'')) {
            Some(inner) => inner.replace("'\\''", "'"),
            None => before.to_string(),
        },
    )
}

/// Whether the binary a hook command runs is gone: its absolute path does not exist, or a
/// bare `deck` is not on `PATH`.
fn binary_missing(command: &str, env: EnvLookup<'_>) -> bool {
    if let Some(binary) = command_binary(command) {
        return !binary.exists();
    }
    command_program(command).is_some_and(|p| p == "deck")
        && env("PATH").and_then(|p| deck_on_path(&p)).is_none()
}

fn shell_quote(path: &str) -> String {
    let plain = path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+@:,".contains(c));
    if plain {
        path.to_string()
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// The first `deck` on `PATH`.
fn deck_on_path(path: &str) -> Option<PathBuf> {
    std::env::split_paths(path)
        .map(|dir| dir.join("deck"))
        .find(|p| p.is_file())
}

/// The program a hook runs for the binary `exe` (a canonical path), and whether it is that
/// binary itself (then a rebuild or a move makes the hook stale). When the first `deck` on
/// `PATH` is this binary, the program is that entry as it is written, which an upgrade keeps
/// pointing at the new version (`/opt/homebrew/bin/deck`). Never the bare name, and never a
/// relative entry: an agent resolves a hook with its own `PATH` in the project's directory,
/// where `./node_modules/.bin` or `.` would run a `deck` that the repository supplies.
fn hook_program(exe: &Path, path: Option<&str>) -> (PathBuf, bool) {
    let entry = path
        .and_then(deck_on_path)
        .filter(|entry| entry.is_absolute() && entry.canonicalize().is_ok_and(|real| real == exe));
    match entry {
        Some(entry) => (entry, false),
        None => (exe.to_path_buf(), true),
    }
}

/// The command a hook of `agent` runs, and whether it names the binary itself (then a
/// rebuild or a move makes it stale).
fn hook_command(agent: HookAgent, env: EnvLookup<'_>) -> anyhow::Result<(String, bool)> {
    let exe = std::env::current_exe()
        .and_then(|p| p.canonicalize())
        .context("cannot find the deck executable")?;
    let (program, absolute) = hook_program(&exe, env("PATH").as_deref());
    let program = shell_quote(&program.to_string_lossy());
    Ok((format!("{program}{MARKER}{}", agent.name()), absolute))
}

// --- editing the JSON ----------------------------------------------------------------------

fn is_deck_handler(handler: &Value) -> bool {
    handler
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(is_deck_command)
}

fn handlers_mut(group: &mut Value) -> Option<&mut Vec<Value>> {
    group.get_mut("hooks").and_then(Value::as_array_mut)
}

/// Puts deck's hook into an event's list: in the place of the one already there, else last.
fn place(groups: &mut Vec<Value>, agent: HookAgent, event: &str, command: &str) {
    let fresh = agent.group(event, command);
    let handler = fresh
        .get("hooks")
        .and_then(Value::as_array)
        .and_then(|h| h.first())
        .cloned()
        .unwrap_or(Value::Null);
    let mut placed = false;
    let mut emptied = Vec::with_capacity(groups.len());
    for group in groups.iter_mut() {
        let mut removed = false;
        if let Some(list) = handlers_mut(group) {
            list.retain_mut(|h| {
                if !is_deck_handler(h) {
                    return true;
                }
                if placed {
                    removed = true;
                    return false;
                }
                *h = handler.clone();
                placed = true;
                true
            });
            removed &= list.is_empty();
        }
        emptied.push(removed);
    }
    let mut emptied = emptied.into_iter();
    groups.retain(|_| !emptied.next().unwrap_or(false));
    if !placed {
        groups.push(fresh);
    }
}

/// Whether an Antigravity event wraps its handlers in `{ "matcher": "*", "hooks": [...] }`.
fn antigravity_tool_event(event: &str) -> bool {
    matches!(event, "PreToolUse" | "PostToolUse")
}

/// Puts deck's handler into a plain Antigravity event's list: in the place of the one already
/// there, else last. The user's handlers keep their places.
fn place_handler(list: &mut Vec<Value>, fresh: Value) {
    let mut placed = false;
    list.retain_mut(|handler| {
        if !is_deck_handler(handler) {
            return true;
        }
        if placed {
            return false;
        }
        *handler = fresh.clone();
        placed = true;
        true
    });
    if !placed {
        list.push(fresh);
    }
}

/// Puts deck's matcher group into a tool event's list: in the group of the handler already
/// there, else last. A group deck emptied goes; the user's groups and handlers stay.
fn place_matcher(list: &mut Vec<Value>, fresh: &Value) {
    let handler = fresh
        .get("hooks")
        .and_then(Value::as_array)
        .and_then(|hooks| hooks.first())
        .cloned()
        .unwrap_or(Value::Null);
    let mut placed = false;
    let mut emptied = Vec::with_capacity(list.len());
    for group in list.iter_mut() {
        let mut removed = false;
        if let Some(hooks) = handlers_mut(group) {
            hooks.retain_mut(|h| {
                if !is_deck_handler(h) {
                    return true;
                }
                if placed {
                    removed = true;
                    return false;
                }
                *h = handler.clone();
                placed = true;
                true
            });
            removed &= hooks.is_empty();
        }
        emptied.push(removed);
    }
    let mut emptied = emptied.into_iter();
    list.retain(|_| !emptied.next().unwrap_or(false));
    if !placed {
        list.push(fresh.clone());
    }
}

/// Merges deck's six events into the `deck` group of Antigravity's file, keeping every other
/// group, key and handler.
fn install_antigravity(root: &mut Map<String, Value>, command: &str) -> anyhow::Result<()> {
    let group = root
        .entry("deck")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("\"deck\" is not an object")?;
    for event in hook_events(AgentKind::Antigravity) {
        let event = *event;
        let list = group
            .entry(event)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .with_context(|| format!("deck.{event} is not an array"))?;
        let fresh = HookAgent::Antigravity.group(event, command);
        if antigravity_tool_event(event) {
            place_matcher(list, &fresh);
        } else {
            place_handler(list, fresh);
        }
    }
    Ok(())
}

/// Removes deck's handlers from the `deck` group of Antigravity's file; returns how many.
/// Only a matcher group or event deck emptied goes, and the group with them when it is empty.
fn remove_antigravity(root: &mut Value) -> usize {
    let Some(root) = root.as_object_mut() else {
        return 0;
    };
    let Some(group) = root.get_mut("deck").and_then(Value::as_object_mut) else {
        return 0;
    };
    let mut removed = 0;
    let mut pruned = Vec::new();
    for (event, value) in group.iter_mut() {
        let Some(list) = value.as_array_mut() else {
            continue;
        };
        let mut touched = false;
        if antigravity_tool_event(event) {
            let mut emptied = Vec::with_capacity(list.len());
            for item in list.iter_mut() {
                let mut drop_item = false;
                if let Some(hooks) = handlers_mut(item) {
                    let before = hooks.len();
                    hooks.retain(|h| !is_deck_handler(h));
                    removed += before - hooks.len();
                    touched |= hooks.len() != before;
                    drop_item = before > 0 && hooks.is_empty();
                }
                emptied.push(drop_item);
            }
            let mut emptied = emptied.into_iter();
            list.retain(|_| !emptied.next().unwrap_or(false));
        } else {
            let before = list.len();
            list.retain(|h| !is_deck_handler(h));
            removed += before - list.len();
            touched |= list.len() != before;
        }
        if touched && list.is_empty() {
            pruned.push(event.clone());
        }
    }
    for event in pruned {
        group.remove(&event);
    }
    if group.is_empty() {
        root.remove("deck");
    }
    removed
}

fn install_into(root: &mut Value, agent: HookAgent, command: &str) -> anyhow::Result<()> {
    let root = root
        .as_object_mut()
        .context("the file is not a JSON object")?;
    if agent == HookAgent::Antigravity {
        return install_antigravity(root, command);
    }
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("\"hooks\" is not an object")?;
    for event in hook_events(agent.kind()) {
        let groups = hooks
            .entry(*event)
            .or_insert_with(|| Value::Array(Vec::new()))
            .as_array_mut()
            .with_context(|| format!("hooks.{event} is not an array"))?;
        place(groups, agent, event, command);
    }
    Ok(())
}

/// Removes every deck hook; returns how many.
fn remove_from(root: &mut Value, agent: HookAgent) -> usize {
    if agent == HookAgent::Antigravity {
        return remove_antigravity(root);
    }
    let mut removed = 0;
    let Some(root) = root.as_object_mut() else {
        return 0;
    };
    if let Some(hooks) = root.get_mut("hooks").and_then(Value::as_object_mut) {
        let mut pruned = Vec::new();
        for (event, groups) in hooks.iter_mut() {
            let Some(groups) = groups.as_array_mut() else {
                continue;
            };
            let mut touched = false;
            groups.retain_mut(|group| {
                let Some(list) = handlers_mut(group) else {
                    return true;
                };
                let before = list.len();
                list.retain(|h| !is_deck_handler(h));
                removed += before - list.len();
                touched |= list.len() != before;
                // Only a group deck emptied goes; the user's own empty ones stay.
                list.len() == before || !list.is_empty()
            });
            if touched && groups.is_empty() {
                pruned.push(event.clone());
            }
        }
        hooks.retain(|event, _| !pruned.contains(event));
    }
    let empty = root
        .get("hooks")
        .and_then(Value::as_object)
        .is_some_and(Map::is_empty);
    if empty && agent == HookAgent::Claude {
        root.remove("hooks");
    }
    removed
}

/// Every deck hook command of a file: its event and command.
fn deck_hooks(root: &Value) -> Vec<(String, String)> {
    let Some(hooks) = root.get("hooks").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (event, groups) in hooks {
        for group in groups.as_array().into_iter().flatten() {
            for handler in group
                .get("hooks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if is_deck_handler(handler)
                    && let Some(command) = handler.get("command").and_then(Value::as_str)
                {
                    found.push((event.clone(), command.to_string()));
                }
            }
        }
    }
    found
}

/// Every deck hook command of an Antigravity file: its event and command, from the `deck`
/// group only. Tool events keep their handlers inside matcher groups.
fn antigravity_deck_hooks(root: &Value) -> Vec<(String, String)> {
    let Some(group) = root.get("deck").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for (event, value) in group {
        let Some(list) = value.as_array() else {
            continue;
        };
        let handlers = if antigravity_tool_event(event) {
            list.iter()
                .filter_map(|item| item.get("hooks").and_then(Value::as_array))
                .flatten()
                .collect::<Vec<_>>()
        } else {
            list.iter().collect()
        };
        for handler in handlers {
            if is_deck_handler(handler)
                && let Some(command) = handler.get("command").and_then(Value::as_str)
            {
                found.push((event.clone(), command.to_string()));
            }
        }
    }
    found
}

// --- the files -----------------------------------------------------------------------------

/// The real file behind `path`, following symlinks; `path` itself when it does not exist.
/// A symlink to a missing file is refused: writing would replace the link.
fn real_path(path: &Path) -> anyhow::Result<PathBuf> {
    match path.canonicalize() {
        Ok(real) => Ok(real),
        Err(_) if fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) => bail!(
            "{} is a symlink to a file that does not exist; fix or remove the link first",
            path.display()
        ),
        Err(_) => Ok(path.to_path_buf()),
    }
}

fn read_json(path: &Path, agent: HookAgent) -> anyhow::Result<(Value, Option<String>)> {
    match fs::read_to_string(path) {
        Ok(text) if text.trim().is_empty() => Ok((agent.empty(), Some(text))),
        Ok(text) => {
            let value = serde_json::from_str(&text)
                .with_context(|| format!("{} is not valid JSON; left untouched", path.display()))?;
            Ok((value, Some(text)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((agent.empty(), None)),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn render(value: &Value) -> anyhow::Result<String> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    Ok(text)
}

fn backup_dir(env: EnvLookup<'_>) -> anyhow::Result<PathBuf> {
    Ok(paths::state_dir(env)?.join("backups"))
}

/// The backup directory, created with the state directory above it when missing, both for
/// the user only: a backup is a copy of an agent's settings.
fn private_backup_dir(env: EnvLookup<'_>) -> anyhow::Result<PathBuf> {
    let dir = backup_dir(env)?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .with_context(|| format!("cannot create {}", dir.display()))?;
    Ok(dir)
}

/// How many backups of one file are kept: a backup is a whole copy of an agent's settings,
/// which can hold keys, so old ones do not stay forever.
const BACKUPS_KEPT: usize = 3;

/// Deletes the backups of `stem` (`<agent>-<file>`) but `written`, the one just made, and
/// the newest of the others, [`BACKUPS_KEPT`] in all. A backup is `<stem>-<unix seconds>`
/// or `<stem>-<unix seconds>-<n>`.
fn prune_backups(dir: &Path, stem: &str, written: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut found: Vec<((u64, u32), PathBuf)> = entries
        .flatten()
        .filter(|e| e.path() != written)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let stamp = name.strip_prefix(stem)?.strip_prefix('-')?;
            let (secs, n) = stamp.split_once('-').unwrap_or((stamp, "0"));
            Some(((secs.parse().ok()?, n.parse().ok()?), e.path()))
        })
        .collect();
    found.sort_by_key(|(stamp, _)| std::cmp::Reverse(*stamp));
    for (_, old) in found.into_iter().skip(BACKUPS_KEPT - 1) {
        if let Err(e) = fs::remove_file(&old) {
            eprintln!("deck: cannot remove the old backup {}: {e}", old.display());
        }
    }
}

/// Writes a backup of `stem` (`<agent>-<file>`) that does not exist yet, `<stem>-<secs>`,
/// else `<stem>-<secs>-1`, `-2`..., then deletes the oldest ones of that file.
fn write_backup(dir: &Path, stem: &str, secs: u64, contents: &[u8]) -> anyhow::Result<()> {
    let name = format!("{stem}-{secs}");
    for n in 0u32.. {
        let file = if n == 0 {
            dir.join(&name)
        } else {
            dir.join(format!("{name}-{n}"))
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)
        {
            Ok(mut f) => {
                f.write_all(contents)
                    .with_context(|| format!("cannot write the backup {}", file.display()))?;
                prune_backups(dir, stem, &file);
                return Ok(());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(e)
                    .with_context(|| format!("cannot write the backup {}", file.display()));
            }
        }
    }
    bail!("too many backups")
}

/// Writes `text` over `target` (a real path): backup first, then a temp file in the same
/// directory renamed into place. Returns whether anything changed.
fn write_safely(
    agent: HookAgent,
    target: &Path,
    old: Option<&str>,
    text: &str,
    env: EnvLookup<'_>,
) -> anyhow::Result<bool> {
    if old == Some(text) {
        return Ok(false);
    }
    let dir = target.parent().context("the file has no directory")?;
    fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .context("the file has no name")?;
    if old.is_some() {
        let backups = private_backup_dir(env)?;
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let contents =
            fs::read(target).with_context(|| format!("cannot read {}", target.display()))?;
        write_backup(
            &backups,
            &format!("{}-{name}", agent.name()),
            secs,
            &contents,
        )?;
    }
    let tmp = dir.join(format!(".{name}.deck-{}", std::process::id()));
    let mode = fs::metadata(target).map_or(0o644, |m| m.permissions().mode() & 0o7777);
    let result = (|| -> anyhow::Result<()> {
        // Created with the target's mode, so a private file is never readable by others.
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(mode)
            .open(&tmp)?;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(&tmp, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result.with_context(|| format!("cannot write {}", target.display()))?;
    Ok(true)
}

// --- the OpenCode plugin ---------------------------------------------------------------------

/// OpenCode v2 loads a TUI plugin from `plugins/<dir>/tui.js`; the TUI runs once per terminal,
/// where `DECK_TERMINAL_ID` is the terminal's own (a server plugin would run in the one
/// shared background server).
const PLUGIN_DIR: &str = "deck";
const PLUGIN_FILE: &str = "tui.js";
const PLUGIN_TEMPLATE: &str = include_str!("opencode_plugin.js.tmpl");

/// The `plugins/deck.js` that earlier versions of deck wrote (an OpenCode v1 plugin).
fn legacy_plugin(path: &Path) -> Option<PathBuf> {
    Some(path.parent()?.parent()?.join("deck.js"))
}

/// First line of the plugin; what tells deck's file from one of the user's.
const PLUGIN_MARKER: &str = "// Written by \"deck hooks install opencode\"";

/// The plugin file: it forwards the events deck subscribes to, as they are, and nothing
/// else; deck's daemon does the interpreting. `program` is the deck binary.
fn plugin_source(program: &str) -> anyhow::Result<String> {
    let events = OPENCODE_EVENTS
        .iter()
        .map(|e| format!("  \"{e}\","))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(PLUGIN_TEMPLATE
        .replace("@MARKER@", PLUGIN_MARKER)
        .replace("@PROGRAM@", &serde_json::to_string(program)?)
        .replace("@EVENTS@", &events))
}

/// Whether a plugin file's text is deck's.
fn is_deck_plugin(text: &str) -> bool {
    text.starts_with(PLUGIN_MARKER)
}

/// The deck binary a plugin file runs.
fn plugin_program(text: &str) -> Option<String> {
    let line = text.lines().find_map(|l| l.strip_prefix("const DECK = "))?;
    serde_json::from_str(line.trim_end_matches(';')).ok()
}

fn read_plugin(path: &Path) -> anyhow::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn install_plugin(
    path: &Path,
    command: &str,
    absolute: bool,
    print: bool,
    env: EnvLookup<'_>,
) -> anyhow::Result<()> {
    let real = real_path(path)?;
    let program = command_program(command).context("cannot find the deck executable")?;
    let text = plugin_source(&program)?;
    if print {
        println!("# {}", real.display());
        print!("{text}");
        return Ok(());
    }
    let old = read_plugin(&real)?;
    if old.as_deref().is_some_and(|o| !is_deck_plugin(o)) {
        bail!(
            "{} exists and was not written by deck; left untouched",
            real.display()
        );
    }
    let changed = write_safely(HookAgent::Opencode, &real, old.as_deref(), &text, env)?;
    let what = if changed {
        "installed in"
    } else {
        "already installed in"
    };
    println!("opencode: {what} {}", real.display());
    // The v1 file would make OpenCode v2 report a plugin error on every start.
    if let Some(legacy) = legacy_plugin(path)
        && let Some(old) = read_plugin(&legacy)?.filter(|t| is_deck_plugin(t))
    {
        write_safely_removing(&legacy, &old, env)?;
        println!("  removed the old plugin {}", legacy.display());
    }
    if changed && old.is_some() {
        println!(
            "  backup of the previous file in {}",
            backup_dir(env)?.display()
        );
    }
    if absolute {
        println!(
            "  the plugin runs {program}: moving or rebuilding deck makes it stale; \
             run \"deck hooks install opencode\" again then"
        );
    }
    Ok(())
}

/// Removes the plugin at `path` and the old `deck.js` when deck wrote it. When one is a
/// symlink, the link goes and its target stays.
fn uninstall_plugin(path: &Path, env: EnvLookup<'_>) -> anyhow::Result<()> {
    let mut removed = false;
    match read_plugin(path)? {
        Some(text) if is_deck_plugin(&text) => {
            write_safely_removing(path, &text, env)?;
            println!("opencode: removed {}", path.display());
            removed = true;
            if let Some(dir) = path.parent() {
                let _ = fs::remove_dir(dir);
            }
        }
        Some(_) => bail!("{} was not written by deck; left untouched", path.display()),
        None => {}
    }
    if let Some(legacy) = legacy_plugin(path)
        && let Some(text) = read_plugin(&legacy)?.filter(|t| is_deck_plugin(t))
    {
        write_safely_removing(&legacy, &text, env)?;
        println!("opencode: removed {}", legacy.display());
        removed = true;
    }
    if !removed {
        println!("opencode: not installed");
    }
    Ok(())
}

/// Removes a plugin file (or the symlink to it) after a backup of its contents.
fn write_safely_removing(path: &Path, text: &str, env: EnvLookup<'_>) -> anyhow::Result<()> {
    let backups = private_backup_dir(env)?;
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    write_backup(
        &backups,
        &format!(
            "opencode-{}",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(PLUGIN_FILE)
        ),
        secs,
        text.as_bytes(),
    )?;
    fs::remove_file(path).with_context(|| format!("cannot remove {}", path.display()))
}

/// A dangling symlink reads as no file: `not installed`.
fn plugin_status(path: &Path, env: EnvLookup<'_>) -> anyhow::Result<String> {
    let old = legacy_plugin(path)
        .map(|legacy| read_plugin(&legacy))
        .transpose()?
        .flatten()
        .is_some_and(|t| is_deck_plugin(&t));
    let text = read_plugin(path)?.filter(|t| is_deck_plugin(t));
    if old {
        return Ok(
            "stale: an old plugin (OpenCode v1) is installed; run \"deck hooks install opencode\""
                .to_string(),
        );
    }
    let Some(text) = text else {
        return Ok("not installed".to_string());
    };
    let missing = plugin_program(&text).is_none_or(|program| {
        binary_missing(&format!("{}{MARKER}opencode", shell_quote(&program)), env)
    });
    if missing {
        return Ok(
            "stale: the deck binary of the plugin is gone; run \"deck hooks install opencode\" again"
                .to_string(),
        );
    }
    if !plugin_program(&text).is_some_and(|program| program.starts_with('/')) {
        return Ok(
            "stale: the plugin does not run deck by an absolute path; run \"deck hooks install opencode\" again"
                .to_string(),
        );
    }
    // The snapshot for the agent column counts as an event: a plugin that predates it is
    // as stale as one that lacks an event of OpenCode's.
    if !OPENCODE_EVENTS
        .iter()
        .chain([&OPENCODE_SNAPSHOT])
        .all(|e| text.contains(&format!("\"{e}\"")))
    {
        return Ok(
            "stale: the plugin lacks some events; run \"deck hooks install opencode\" again"
                .to_string(),
        );
    }
    Ok("installed".to_string())
}

// --- OpenCode's own sidebar ------------------------------------------------------------------

/// The most of OpenCode's `cli.json` that is read.
const CLI_JSON_MAX: u64 = 256 * 1024;

/// What is read of the file at `path`, at most [`CLI_JSON_MAX`] bytes of it; `None` when it
/// is missing or cannot be read.
fn read_cli_json(path: &Path) -> Option<Vec<u8>> {
    // Only a regular file is opened: a FIFO would wait for its writer.
    fs::metadata(path).ok().filter(|m| m.is_file())?;
    let mut bytes = Vec::new();
    let file = fs::File::open(path).ok()?;
    file.take(CLI_JSON_MAX).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// Whether OpenCode draws its own sidebar, by the content of its `cli.json` (JSONC; `None`
/// for a file that is missing or was not read): it does unless `session.sidebar` is
/// `"hide"`, since `"auto"` is OpenCode's default. `None` when the content is not a JSONC
/// object (one cut at the read limit included): deck cannot tell what OpenCode makes of it.
fn sidebar_shown(cli_json: Option<&[u8]>) -> Option<bool> {
    let Some(bytes) = cli_json else {
        return Some(true);
    };
    let doc = deck_core::jsonc::parse(std::str::from_utf8(bytes).ok()?).ok()?;
    let sidebar = doc
        .as_object()?
        .get("session")
        .and_then(|s| s.get("sidebar"));
    Some(sidebar.and_then(Value::as_str) != Some("hide"))
}

/// A path as the user writes it: `~/...` for one under the home directory.
fn home_relative(path: &Path, env: EnvLookup<'_>) -> String {
    let home = env("HOME").filter(|h| !h.is_empty()).map(PathBuf::from);
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The line `deck hooks status` adds after OpenCode's while OpenCode draws its own sidebar
/// beside deck's agent column. deck only reads the file: the setting is the user's to change.
fn sidebar_warning(env: EnvLookup<'_>) -> Option<String> {
    let path = opencode_config_dir(env).ok()?.join("cli.json");
    sidebar_shown(read_cli_json(&path).as_deref())?.then(|| {
        format!(
            "opencode: OpenCode's own sidebar is on; set \"session\": {{ \"sidebar\": \"hide\" }} in {}",
            home_relative(&path, env)
        )
    })
}

// --- the commands --------------------------------------------------------------------------

pub(crate) fn install(
    agents: &[HookAgent],
    print: bool,
    env: EnvLookup<'_>,
) -> anyhow::Result<ExitCode> {
    for agent in dedup(agents) {
        let (command, absolute) = hook_command(agent, env)?;
        let path = agent.file(env)?;
        if agent == HookAgent::Opencode {
            install_plugin(&path, &command, absolute, print, env)?;
            continue;
        }
        let real = real_path(&path)?;
        let (mut root, old) = read_json(&real, agent)?;
        install_into(&mut root, agent, &command)?;
        let text = render(&root)?;
        if print {
            println!("# {}", real.display());
            print!("{text}");
            continue;
        }
        let changed = write_safely(agent, &real, old.as_deref(), &text, env)?;
        let what = if changed {
            "installed in"
        } else {
            "already installed in"
        };
        println!("{}: {what} {}", agent.name(), real.display());
        if changed && old.is_some() {
            println!(
                "  backup of the previous file in {}; the file may have been reformatted",
                backup_dir(env)?.display()
            );
        }
        if absolute {
            println!(
                "  the hooks run {command}: moving or rebuilding deck makes them stale; \
                 run \"deck hooks install {}\" again then",
                agent.name()
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn uninstall(agents: &[HookAgent], env: EnvLookup<'_>) -> anyhow::Result<ExitCode> {
    for agent in dedup(agents) {
        if agent == HookAgent::Opencode {
            uninstall_plugin(&agent.file(env)?, env)?;
            continue;
        }
        let real = real_path(&agent.file(env)?)?;
        let (mut root, old) = read_json(&real, agent)?;
        let Some(old) = old else {
            println!("{}: not installed", agent.name());
            continue;
        };
        if remove_from(&mut root, agent) == 0 {
            println!("{}: not installed", agent.name());
            continue;
        }
        let text = render(&root)?;
        write_safely(agent, &real, Some(&old), &text, env)?;
        println!("{}: removed from {}", agent.name(), real.display());
    }
    Ok(ExitCode::SUCCESS)
}

fn dedup(agents: &[HookAgent]) -> Vec<HookAgent> {
    HookAgent::ALL
        .into_iter()
        .filter(|a| agents.contains(a))
        .collect()
}

/// The status line of one agent.
fn agent_status(agent: HookAgent, env: EnvLookup<'_>) -> anyhow::Result<String> {
    if agent == HookAgent::Opencode {
        return Ok(format!(
            "opencode: {}",
            plugin_status(&agent.file(env)?, env)?
        ));
    }
    let real = real_path(&agent.file(env)?)?;
    let (root, old) = read_json(&real, agent)?;
    let found = if old.is_some() {
        if agent == HookAgent::Antigravity {
            antigravity_deck_hooks(&root)
        } else {
            deck_hooks(&root)
        }
    } else {
        Vec::new()
    };
    let wanted = hook_events(agent.kind());
    let events: Vec<&str> = found.iter().map(|(e, _)| e.as_str()).collect();
    let stale = found.iter().any(|(_, c)| binary_missing(c, env));
    let bare = found.iter().any(|(_, c)| command_binary(c).is_none());
    let complete = wanted.iter().all(|e| events.contains(e));
    let line = if found.is_empty() {
        "not installed".to_string()
    } else if stale {
        "stale: the deck binary of a hook is gone; run \"deck hooks install\" again".to_string()
    } else if bare {
        // What deck 0.1 and 0.2 wrote: the agent's `PATH` chooses the `deck` that runs.
        "stale: a hook does not run deck by an absolute path; run \"deck hooks install\" again"
            .to_string()
    } else if !complete {
        "stale: some events have no hook; run \"deck hooks install\" again".to_string()
    } else {
        "installed".to_string()
    };
    Ok(format!("{}: {line}", agent.name()))
}

fn status(env: EnvLookup<'_>) -> anyhow::Result<ExitCode> {
    let mut failed = false;
    for agent in HookAgent::ALL {
        match agent_status(agent, env) {
            Ok(line) => {
                println!("{line}");
                // Only with deck's plugin there: without it deck draws no agent column.
                if agent == HookAgent::Opencode
                    && line != "opencode: not installed"
                    && let Some(warning) = sidebar_warning(env)
                {
                    println!("{warning}");
                }
            }
            Err(e) => {
                failed = true;
                eprintln!("deck: {}: {e:#}", agent.name());
            }
        }
    }
    if failed {
        bail!("could not check every agent");
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str = "deck agent-event --agent claude";
    const ANTIGRAVITY_CMD: &str = "/opt/homebrew/bin/deck agent-event --agent antigravity";

    fn installed(text: &str) -> Value {
        let mut root: Value = serde_json::from_str(text).unwrap();
        install_into(&mut root, HookAgent::Claude, CMD).unwrap();
        root
    }

    fn installed_antigravity(text: &str) -> Value {
        let mut root: Value = serde_json::from_str(text).unwrap();
        install_into(&mut root, HookAgent::Antigravity, ANTIGRAVITY_CMD).unwrap();
        root
    }

    #[test]
    fn deck_commands_are_recognised() {
        assert!(is_deck_command("deck agent-event --agent claude"));
        assert!(is_deck_command("/opt/x/deck agent-event --agent claude"));
        assert!(is_deck_command(
            "'/opt/my dir/deck' agent-event --agent claude"
        ));
        assert!(!is_deck_command("echo agent-event --agent claude"));
        assert!(!is_deck_command("deckhand agent-event --agent claude"));
        assert_eq!(
            command_binary("'/opt/my dir/deck' agent-event --agent claude"),
            Some(PathBuf::from("/opt/my dir/deck"))
        );
        assert_eq!(command_binary(CMD), None);
    }

    #[test]
    fn install_keeps_existing_hooks_and_is_idempotent() {
        let before = r#"{"model":"x","hooks":{"Stop":[{"hooks":[{"type":"command","command":"mine"}]}],"Custom":[]},"zeta":1}"#;
        let once = installed(before);
        let twice = {
            let mut again = once.clone();
            install_into(&mut again, HookAgent::Claude, CMD).unwrap();
            again
        };
        assert_eq!(render(&once).unwrap(), render(&twice).unwrap());
        let keys: Vec<&String> = once.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["model", "hooks", "zeta"]);
        let stop = once["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop[0]["hooks"][0]["command"], "mine");
        assert_eq!(stop[1]["hooks"][0]["command"], CMD);
        assert_eq!(stop[1]["hooks"][0]["async"], true);
        assert_eq!(
            deck_hooks(&once).len(),
            hook_events(AgentKind::Claude).len()
        );
    }

    #[test]
    fn a_changed_command_replaces_the_old_one_in_place() {
        let mut root = installed("{}");
        install_into(
            &mut root,
            HookAgent::Claude,
            "/new/deck agent-event --agent claude",
        )
        .unwrap();
        let found = deck_hooks(&root);
        assert_eq!(found.len(), hook_events(AgentKind::Claude).len());
        assert!(found.iter().all(|(_, c)| c.starts_with("/new/deck")));
    }

    #[test]
    fn uninstall_restores_the_hooks() {
        let before =
            r#"{"hooks":{"Stop":[{"hooks":[{"type":"command","command":"mine"}]}]},"a":1}"#;
        let mut root = installed(before);
        assert_eq!(
            remove_from(&mut root, HookAgent::Claude),
            hook_events(AgentKind::Claude).len()
        );
        assert_eq!(root, serde_json::from_str::<Value>(before).unwrap());
        let mut bare = installed("{}");
        remove_from(&mut bare, HookAgent::Claude);
        assert_eq!(bare, json!({}));
    }

    #[test]
    fn uninstall_leaves_the_users_own_empty_lists_and_groups() {
        let before = r#"{"hooks":{"Custom":[],"Stop":[{"hooks":[]}]}}"#;
        let mut root = installed(before);
        assert_eq!(
            remove_from(&mut root, HookAgent::Claude),
            hook_events(AgentKind::Claude).len()
        );
        assert_eq!(root, serde_json::from_str::<Value>(before).unwrap());
    }

    #[test]
    fn the_binary_of_a_quoted_command_is_unquoted() {
        let path = "/opt/it's here/deck";
        let command = format!("{} agent-event --agent claude", shell_quote(path));
        assert!(is_deck_command(&command));
        assert_eq!(command_binary(&command), Some(PathBuf::from(path)));
    }

    #[test]
    fn antigravity_reads_the_shared_global_hooks_file() {
        let env = |name: &str| (name == "HOME").then(|| "/home/u".to_string());
        assert_eq!(
            HookAgent::Antigravity.file(&env).unwrap(),
            PathBuf::from("/home/u/.gemini/config/hooks.json")
        );
        let unset = |_: &str| None;
        let error = HookAgent::Antigravity.file(&unset).unwrap_err();
        assert!(error.to_string().contains("HOME"), "{error}");
    }

    #[test]
    fn antigravity_install_writes_the_six_events_in_its_own_shape() {
        let expected: Value = serde_json::from_str(
            r#"{
  "deck": {
    "SessionStart": [
      {
        "type": "command",
        "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event SessionStart",
        "timeout": 10
      }
    ],
    "PreInvocation": [
      {
        "type": "command",
        "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PreInvocation",
        "timeout": 10
      }
    ],
    "PostInvocation": [
      {
        "type": "command",
        "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PostInvocation",
        "timeout": 10
      }
    ],
    "PreToolUse": [
      {
        "matcher": "*",
        "hooks": [
          {
            "type": "command",
            "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PreToolUse",
            "timeout": 10
          }
        ]
      }
    ],
    "PostToolUse": [
      {
        "matcher": "*",
        "hooks": [
          {
            "type": "command",
            "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event PostToolUse",
            "timeout": 10
          }
        ]
      }
    ],
    "Stop": [
      {
        "type": "command",
        "command": "/opt/homebrew/bin/deck agent-event --agent antigravity --event Stop",
        "timeout": 10
      }
    ]
  }
}"#,
        )
        .unwrap();
        let installed = installed_antigravity("{}");
        assert_eq!(installed, expected);
        // The whole file: no `hooks` key of Claude's, and no `async` field.
        assert!(installed.get("hooks").is_none());
        assert!(!render(&installed).unwrap().contains("async"));
        assert_eq!(antigravity_deck_hooks(&installed).len(), 6);
    }

    #[test]
    fn antigravity_install_merges_into_its_group_and_is_idempotent() {
        let before = r#"{"my-alerts":{"Stop":[{"type":"command","command":"notify-send done"}]},"deck":{"enabled":true,"SessionStart":[{"type":"command","command":"mine"}]},"theme":"dark"}"#;
        let once = installed_antigravity(before);
        let twice = {
            let mut again = once.clone();
            install_into(&mut again, HookAgent::Antigravity, ANTIGRAVITY_CMD).unwrap();
            again
        };
        assert_eq!(render(&once).unwrap(), render(&twice).unwrap());
        assert_eq!(once["theme"], "dark");
        assert_eq!(
            once["my-alerts"],
            serde_json::from_str::<Value>(before).unwrap()["my-alerts"]
        );
        assert_eq!(once["deck"]["enabled"], true);
        assert_eq!(once["deck"]["SessionStart"][0]["command"], "mine");
        assert_eq!(once["deck"]["SessionStart"].as_array().unwrap().len(), 2);
        assert_eq!(once["deck"]["PreToolUse"][0]["matcher"], "*");
        assert_eq!(once["deck"]["PreToolUse"][0]["hooks"][0]["timeout"], 10);
        assert!(once["deck"].get("hooks").is_none());
    }

    #[test]
    fn an_antigravity_command_that_changed_is_replaced_in_place() {
        let mut root = installed_antigravity("{}");
        install_into(
            &mut root,
            HookAgent::Antigravity,
            "/new/deck agent-event --agent antigravity",
        )
        .unwrap();
        let found = antigravity_deck_hooks(&root);
        assert_eq!(found.len(), hook_events(AgentKind::Antigravity).len());
        for (event, command) in found {
            assert!(command.starts_with("/new/deck"), "{command}");
            assert!(command.ends_with(&format!("--event {event}")), "{command}");
        }
    }

    #[test]
    fn antigravity_uninstall_removes_only_decks_group() {
        let before = r#"{"my-alerts":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"audit.sh"}]}]},"deck":{"enabled":true,"Stop":[{"type":"command","command":"mine"}]},"zeta":1}"#;
        let mut root = installed_antigravity(before);
        assert_eq!(
            remove_from(&mut root, HookAgent::Antigravity),
            hook_events(AgentKind::Antigravity).len()
        );
        assert_eq!(root, serde_json::from_str::<Value>(before).unwrap());
        assert!(root.get("hooks").is_none());
        // Only deck's group held deck's handlers: the group goes with them.
        let mut bare = installed_antigravity("{}");
        remove_from(&mut bare, HookAgent::Antigravity);
        assert_eq!(bare, json!({}));
    }

    #[test]
    fn the_plugin_forwards_every_subscribed_event() {
        let text = plugin_source("/opt/it's/deck").unwrap();
        assert!(is_deck_plugin(&text));
        for event in OPENCODE_EVENTS {
            assert!(text.contains(&format!("\"{event}\"")), "{event}");
        }
        assert!(!text.contains('@'), "{text}");
        assert_eq!(plugin_program(&text).as_deref(), Some("/opt/it's/deck"));
    }

    #[test]
    fn the_plugin_is_a_v2_tui_plugin_that_chains_its_calls_without_awaiting_them() {
        let text = plugin_source("deck").unwrap();
        assert!(text.contains("export default {\n  id: \"deck\",\n  setup(ctx) {"));
        assert!(text.contains("ctx.data.listen(({ details: event }) => {"));
        assert!(text.contains("ctx.ui.router.current()"));
        assert!(text.contains(
            "spawn(DECK, [\"agent-event\", \"--agent\", \"opencode\", \"--event\", event.type]"
        ));
        assert!(text.contains("child.stdin.end(JSON.stringify(event));"));
        assert!(text.contains("let queue = Promise.resolve();"));
        assert!(text.contains("queue = queue.then(() => send(event)).then(() => {}, () => {});"));
        // Only the events of this TUI's own sessions go on.
        assert!(text.contains("if (!own.has(id)) return;"));
        // Not the tab list, which OpenCode shares between the TUIs of a directory.
        assert!(!text.contains("ui.tabs"));
        // v1 forms are gone, and the handler never awaits a call.
        assert!(!text.contains("export const"));
        assert!(!text.contains("$`"));
        assert!(!text.contains("await "));
    }

    #[test]
    fn the_plugin_sends_a_tool_once_and_never_a_text_chunk() {
        let text = plugin_source("deck").unwrap();
        for part in [
            "\"session.tool.called\"",
            "sent.has(call)",
            "const MAX = 256;",
            "\"deck.text\"",
            "\"session.text.ended\"",
        ] {
            assert!(text.contains(part), "{part}");
        }
        // Streamed chunks are not an event the plugin subscribes to.
        assert!(!text.contains("text.delta") && !text.contains("tool.input.delta"));
    }

    #[test]
    fn the_plugin_sends_a_changed_snapshot_at_most_every_two_seconds() {
        let text = plugin_source("deck").unwrap();
        for part in [
            // One timer looks every 2 s, and an equal snapshot is not sent again: a burst
            // of events costs one process, and its last state goes with the next look.
            "const EVERY = 2000;",
            "const timer = setInterval(tick, EVERY);",
            "timer.unref?.();",
            "if (text === last) return;",
            "return send({ type: \"deck.snapshot\", data });",
            "clearInterval(timer);",
            // The root session of the route it shows, in format 1, with OpenCode's version.
            "snapshot(ctx.data.session.root(route.sessionID), route.sessionID)",
            "v: 1,",
            "attempt(() => ctx.app.version)",
            // The start of a turn of the root sends it again, and so does every thirtieth
            // look (a minute): a snapshot that was lost is made good.
            "if (turns.get(id) !== \"running\" && isRoot(id)) last = \"\";",
            "const RESEND = 30;",
            "if (looks % RESEND === 0) last = \"\";",
            // A read that fails sends nothing, and a snapshot that waits is replaced.
            "if (!info) return undefined;",
            "if (!data) return;",
            "subagents: subagents(root, models),",
            "if (queued) return;",
            // The turns are forgotten with the sessions, and a running one is believed only
            // while OpenCode says so.
            "turns.clear();",
            "live === \"running\"",
            // A message with no tokens yet is not the context.
            "total(message.tokens) > 0",
            // One timer per process, started after the subscription.
            "clearInterval(globalThis[TIMER]);",
            "globalThis[TIMER] = timer;",
            // Its bounds.
            "const SUBAGENTS = 64;",
            "const SERVERS = 32;",
            "const DEPTH = 4;",
            // Where its parts come from.
            "ctx.data.session.get(root)",
            "ctx.data.session.message.list(id)",
            ".family(root)",
            "ctx.data.session.status(id)",
            "ctx.data.location.mcp.server.list()",
            "ctx.data.location.provider.list()",
            "session.execution.failed",
            "session.execution.interrupted",
        ] {
            assert!(text.contains(part), "{part}");
        }
        // The model list is read once a look, not once a subagent.
        assert_eq!(text.matches("location.model.list()").count(), 1);
        // The timer starts after the subscription: a `listen` that throws leaves none.
        let listen = text.find("ctx.data.listen(").unwrap();
        let timer = text.find("setInterval(").unwrap();
        assert!(listen < timer, "{text}");
        // It rides the queue of the events, and of a message only its tokens, its agent and
        // its model are read: never its content, a summary, an error or a session's directory.
        assert_eq!(text.matches("spawn(").count(), 1);
        for part in [
            ".content",
            ".summary",
            ".error",
            ".directory",
            "location.vcs",
        ] {
            assert!(!text.contains(part), "{part}");
        }
    }

    #[test]
    fn the_plugin_watches_its_open_file_and_opens_only_a_subagent_of_its_root() {
        let text = plugin_source("deck").unwrap();
        for part in [
            // The file named after this terminal, beside the socket.
            "join(dirname(socket), \"open\")",
            "join(dir, terminal)",
            // Every event means "look at my file".
            "watch(dir, () => check())",
            // Read at most 128 bytes, then removed.
            "const OPEN_MAX = 128;",
            "readSync(fd, bytes, 0, OPEN_MAX, 0)",
            "unlinkSync(mine)",
            // Only a subagent of the root it shows.
            "ctx.data.session.family(root).includes(id)",
            "ctx.ui.router.navigate({ type: \"session\", sessionID: id })",
            // `@main`: the root of the route, and a snapshot at once after a navigation.
            "if (id === `${String.fromCharCode(64)}main`) {",
            "ctx.ui.router.navigate({ type: \"session\", sessionID: root })",
            "try {\n        look();\n      } catch {}\n      later(0);\n      later(250);\n    };",
            // Those later looks never run after the cleanup.
            "if (closed) return;",
            "closed = true;",
            // The tick also looks at its own file: a missed watch event costs one tick.
            "try {\n        pending();\n      } catch {}",
            // The subagent shown, in the snapshot: one of the root's family but the root.
            "current !== root && attempt(() => ctx.data.session.family(root).includes(current))",
            // One watcher per process, on a global symbol; closed by the cleanup.
            "const WATCHER = Symbol.for(\"deck.open.watcher\");",
            "globalThis[WATCHER] = fresh;",
            "if (globalThis[WATCHER]?.owner === owner) unwatch();",
            // Re-armed from the timer after an error or a missing or replaced directory.
            "watcher.on(\"error\"",
            // The directory is the same while its device, inode and birth time are.
            "`${s.dev}:${s.ino}:${s.birthtimeMs || s.ctimeMs}`",
            "entry.id === id",
            "arm();",
            // A file there when the watch starts: removed unread when older than the setup,
            // shown when newer (written while no watch was on).
            "const since = Date.now() - 1000;",
            "if (at < since) take();",
            "else check();",
            // A watch problem never skips a snapshot nor breaks the setup.
            "try {\n        look();\n      } catch {}\n      try {\n        arm();\n      } catch {}",
            "try {\n      unwatch();\n      arm();\n    } catch {}",
        ] {
            assert!(text.contains(part), "{part}");
        }
        // The plugin never creates a file there.
        for part in ["writeFileSync", "mkdirSync", "openSync(mine, \"w"] {
            assert!(!text.contains(part), "{part}");
        }
    }

    #[test]
    fn the_plugin_opens_a_clicked_subagent_from_a_real_directory() {
        use std::process::Command;
        if Command::new("node").arg("--version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("run");
        // No `open/` yet: the driver makes it after the first setup.
        fs::create_dir_all(&run).unwrap();
        let plugin = dir.path().join("plugin.mjs");
        fs::write(&plugin, plugin_source("/bin/false").unwrap()).unwrap();
        let driver = dir.path().join("driver.mjs");
        let head = format!(
            "import plugin from {:?};\nconst RUN = {:?};\n",
            plugin.display().to_string(),
            run.display().to_string()
        );
        let body = r#"
import { existsSync, mkdirSync, renameSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
process.env.DECK_SOCKET = join(RUN, "deck.sock");
process.env.DECK_TERMINAL_ID = "7";
const OPEN = join(RUN, "open");
let tick;
globalThis.setInterval = (look) => { tick = look; return { unref() {} }; };
globalThis.clearInterval = () => {};
const opened = [];
let shownRoute = "s1";
const ctx = {
  app: { version: "2.4.4" },
  ui: { router: {
    current: () => ({ type: "session", sessionID: shownRoute }),
    navigate: (to) => opened.push(to),
  } },
  data: {
    session: {
      root: () => "s1",
      get: () => undefined,
      family: () => ["s1", "sub", "nested"],
      status: () => "idle",
      message: { list: () => [] },
    },
    location: {},
    listen: () => () => {},
  },
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// Waits up to 10 s, the plugin's timer ticking meanwhile as it would (a missed watch event
// is made good by the next tick).
const until = async (what, done) => {
  for (let tries = 0; tries < 1000; tries++) {
    if (done()) return;
    await sleep(10);
    if (tries % 10 === 9) tick?.();
  }
  throw new Error(`${what} never happened within 10 s: ${JSON.stringify(opened)}`);
};
// As the daemon writes it: a temp file renamed.
const click = (id, name = "7") => {
  const tmp = join(OPEN, `.${name}.tmp`);
  writeFileSync(tmp, id);
  renameSync(tmp, join(OPEN, name));
};
// A click left long ago (an hour before), as of a plugin or a daemon before.
const old = (id) => {
  writeFileSync(join(OPEN, "7"), id);
  const then = Date.now() / 1000 - 3600;
  utimesSync(join(OPEN, "7"), then, then);
};
// A plugin set up before `open/` exists: no watch yet. The directory appears and a click
// is written before the timer's next look: that look watches it and shows the click.
const early = plugin.setup(ctx);
mkdirSync(OPEN);
click("nested");
tick();
await until("the click written before the watch", () => opened.length === 1);
if (opened[0].sessionID !== "nested") throw new Error(JSON.stringify(opened));
if (existsSync(join(OPEN, "7"))) throw new Error("the click is still there");
early();
opened.length = 0;
// An old click, there when a plugin sets up: removed unread.
old("sub");
const cleanup = plugin.setup(ctx);
if (existsSync(join(OPEN, "7"))) throw new Error("the old click is still there");
if (opened.length !== 0) throw new Error("an old click was replayed");
// A subagent of the root: shown, and the file removed.
click("nested");
await until("the click", () => opened.length === 1);
if (opened[0].type !== "session" || opened[0].sessionID !== "nested") throw new Error(JSON.stringify(opened));
await until("the removal", () => !existsSync(join(OPEN, "7")));
// Another terminal's file: not this plugin's, left alone.
click("sub", "8");
// An id that is no subagent of the root, and the root itself: removed, nothing shown.
click("elsewhere");
await until("the removal", () => !existsSync(join(OPEN, "7")));
click("s1");
await until("the removal", () => !existsSync(join(OPEN, "7")));
if (!existsSync(join(OPEN, "8"))) throw new Error("another terminal's file went");
// The directory replaced: the timer's next look watches the new one; an old click found
// there is removed unread.
rmSync(OPEN, { recursive: true });
tick();
mkdirSync(OPEN);
old("nested");
tick();
if (existsSync(join(OPEN, "7"))) throw new Error("the old click in the new directory stayed");
if (opened.length !== 1) throw new Error(`an old click was shown: ${JSON.stringify(opened)}`);
click("sub");
await until("the click in the new directory", () => opened.length === 2);
if (opened[1].sessionID !== "sub") throw new Error(JSON.stringify(opened));
// Set up again without the cleanup (a hot reload): one watcher, so one navigation a click.
const second = plugin.setup(ctx);
click("nested");
await until("the click after the reload", () => opened.length === 3);
await sleep(300);
if (opened.length !== 3) throw new Error(`two watchers: ${JSON.stringify(opened)}`);
// `@main` (the back row): on the root, nothing; on a subagent, the root of the route.
click("@main");
await until("the removal of @main", () => !existsSync(join(OPEN, "7")));
if (opened.length !== 3) throw new Error(`@main on the root navigated: ${JSON.stringify(opened)}`);
shownRoute = "nested";
click("@main");
await until("back to main", () => opened.length === 4);
if (opened[3].type !== "session" || opened[3].sessionID !== "s1") throw new Error(JSON.stringify(opened));
shownRoute = "s1";
// A watch event that never comes (the watcher closed behind the plugin's back, as a missed
// event looks): the timer's next tick reads the file anyway.
globalThis[Symbol.for("deck.open.watcher")].watcher.close();
click("sub");
await sleep(100);
if (opened.length !== 4) throw new Error(`a closed watcher saw it: ${JSON.stringify(opened)}`);
tick();
if (opened.length !== 5 || opened[4].sessionID !== "sub") throw new Error(`the tick missed it: ${JSON.stringify(opened)}`);
if (existsSync(join(OPEN, "7"))) throw new Error("the click the tick read is still there");
// The cleanup closes the watcher: the process can end.
cleanup();
second();
if (globalThis[Symbol.for("deck.open.watcher")]) throw new Error("the watcher is still kept");
console.log("ok");
"#;
        fs::write(&driver, format!("{head}{body}")).unwrap();
        let out = Command::new("node").arg(&driver).output().unwrap();
        assert!(
            out.status.success() && String::from_utf8_lossy(&out.stdout).contains("ok"),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn a_plugin_that_predates_the_snapshot_is_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("plugins/deck/tui.js");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let env = |_: &str| None;
        let current = plugin_source("/bin/sh").unwrap();
        assert!(current.contains("\"deck.snapshot\""));
        // The plugin of an earlier deck: every event of OpenCode's, and no snapshot.
        let older = current.replace("\"deck.snapshot\"", "\"deck.other\"");
        for event in OPENCODE_EVENTS {
            assert!(older.contains(&format!("\"{event}\"")), "{event}");
        }
        fs::write(&file, older).unwrap();
        let status = plugin_status(&file, &env).unwrap();
        assert!(
            status.starts_with("stale") && status.contains("lacks some events"),
            "{status}"
        );
        assert!(status.contains("deck hooks install opencode"), "{status}");
        fs::write(&file, &current).unwrap();
        assert_eq!(plugin_status(&file, &env).unwrap(), "installed");
    }

    #[test]
    fn opencodes_sidebar_is_on_unless_its_cli_json_hides_it() {
        let shown = |text: &str| sidebar_shown(Some(text.as_bytes()));
        // No file, or one that was not read: the default is "auto".
        assert_eq!(sidebar_shown(None), Some(true));
        for on in [
            "{}",
            r#"{"session": {}}"#,
            r#"{"session": {"sidebar": "auto"}}"#,
            r#"{"session": {"sidebar": "HIDE"}}"#,
            r#"{"session": {"sidebar": true}}"#,
            r#"{"session": "hide", "sidebar": "hide"}"#,
            "// \"session\": { \"sidebar\": \"hide\" }\n{}",
        ] {
            assert_eq!(shown(on), Some(true), "{on}");
        }
        for off in [
            r#"{"session": {"sidebar": "hide"}}"#,
            "{\n  // deck draws its own\n  \"session\": { \"sidebar\": \"hide\", /* not \"auto\" */ },\n}",
        ] {
            assert_eq!(shown(off), Some(false), "{off}");
        }
        // What deck cannot parse it does not judge: not JSONC, not an object, not UTF-8.
        for unknown in [
            "",
            "{",
            "{\"session\": {\"sidebar\": \"hide\"}",
            "[]",
            "\"hide\"",
        ] {
            assert_eq!(shown(unknown), None, "{unknown}");
        }
        assert_eq!(sidebar_shown(Some(&[0xff, 0xfe])), None);
    }

    #[test]
    fn the_cli_json_is_found_beside_the_plugins_and_read_up_to_its_limit() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().to_string_lossy().into_owned();
        let env = |name: &str| (name == "HOME").then(|| home.clone());
        let line = |path: &str| {
            format!(
                "opencode: OpenCode's own sidebar is on; set \"session\": {{ \"sidebar\": \"hide\" }} in {path}"
            )
        };
        // No file: the warning names the default path, from the home directory.
        let default = line("~/.config/opencode/cli.json");
        assert_eq!(sidebar_warning(&env), Some(default.clone()));
        let file = tmp.path().join(".config/opencode/cli.json");
        fs::create_dir_all(&file).unwrap();
        // A directory in its place cannot be read: the same line.
        assert_eq!(sidebar_warning(&env), Some(default));
        fs::remove_dir(&file).unwrap();
        fs::write(&file, r#"{"session": {"sidebar": "hide"}}"#).unwrap();
        assert_eq!(sidebar_warning(&env), None);
        // A file longer than the limit is cut, cannot be parsed and is not judged.
        let padding = " ".repeat(usize::try_from(CLI_JSON_MAX).unwrap());
        fs::write(&file, format!("{padding}{{}}")).unwrap();
        assert_eq!(
            read_cli_json(&file).map(|b| b.len() as u64),
            Some(CLI_JSON_MAX)
        );
        assert_eq!(sidebar_warning(&env), None);
        fs::write(&file, "{}").unwrap();
        // The variables that move OpenCode's config directory move the file.
        let moved = |name: &str| match name {
            "HOME" => Some(home.clone()),
            "XDG_CONFIG_HOME" => Some("/xdg".to_string()),
            _ => None,
        };
        assert_eq!(
            sidebar_warning(&moved),
            Some(line("/xdg/opencode/cli.json"))
        );
        let own = |name: &str| match name {
            "HOME" => Some(home.clone()),
            "XDG_CONFIG_HOME" => Some("/xdg".to_string()),
            "OPENCODE_CONFIG_DIR" => Some(format!("{home}/oc")),
            _ => None,
        };
        assert_eq!(sidebar_warning(&own), Some(line("~/oc/cli.json")));
        assert_eq!(
            HookAgent::Opencode.file(&own).unwrap(),
            tmp.path().join("oc/plugins/deck/tui.js")
        );
    }

    /// Runs the plugin under node (skipped when there is none) with a fake `deck` that logs
    /// its calls: a streamed answer of 500 chunks and 3 tool calls (one repeated) starts
    /// 3 + 1 processes beyond the status events, and only for the plugin's own session. The
    /// looks of the snapshot's timer are made by hand (the driver takes the timer's place):
    /// a look sends the session's state when it changed, at the start of a turn of the root
    /// and once in thirty looks, and never when a read failed or a newer state waits.
    #[test]
    fn a_streamed_answer_starts_few_processes() {
        use std::process::Command;

        use deck_core::agent_info::{
            Change, Context, McpServer, McpStatus, Provider, Subagent, SubagentStatus,
            is_opencode_snapshot, opencode_snapshot_session, reduce_opencode_snapshot,
        };
        if Command::new("node").arg("--version").output().is_err() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log");
        let fake = dir.path().join("deck");
        fs::write(
            &fake,
            format!(
                "#!/bin/sh\necho \"$@\" >> {0:?}\ncat >> {0:?}\necho >> {0:?}\n",
                log
            ),
        )
        .unwrap();
        fs::set_permissions(&fake, fs::Permissions::from_mode(0o755)).unwrap();
        let plugin = dir.path().join("plugin.mjs");
        fs::write(&plugin, plugin_source(fake.to_str().unwrap()).unwrap()).unwrap();
        let driver = dir.path().join("driver.mjs");
        let import = format!(
            "import plugin from {:?};\nimport {{ readFileSync }} from \"node:fs\";\nconst LOG = {:?};",
            plugin.display().to_string(),
            log.display().to_string()
        );
        let body = r#"
let handler;
// The timer's looks are the driver's to make: no look depends on the clock.
let tick;
globalThis.setInterval = (look) => { tick = look; return { unref() {} }; };
globalThis.clearInterval = () => {};
let broken = false;
const ref = { id: "claude-sonnet-5-5", providerID: "anthropic", variant: "medium" };
const sessions = {
  s1: { id: "s1", title: "Fix the login", model: ref, time: { created: 1 }, location: { directory: "/work/SECRET" } },
  sub: { id: "sub", parentID: "s1", title: "Review the fix", agent: "reviewer", outcome: "failed", time: { created: 2, idle: 3 } },
  // Created before `nested` but resumed later: it keeps its place, its clock starts again.
  again: { id: "again", parentID: "s1", title: "Resumed", time: { created: 4, busy: 40, idle: 41 } },
  // A child of `sub`: right after its parent.
  nested: { id: "nested", parentID: "sub", title: "Nested", time: { created: 5, idle: 6 } },
};
const messages = {
  s1: [
    { type: "user", text: "SECRET" },
    { type: "assistant", agent: "build", model: ref, tokens: { input: 10, output: 2, reasoning: 1, cache: { read: 100, write: 5 } }, content: [{ type: "text", text: "SECRET" }] },
    { type: "assistant", agent: "build", model: ref, content: [{ type: "tool", state: { input: { command: "SECRET" } } }] },
    { type: "assistant", agent: "build", model: ref, tokens: { input: 0, output: 0, reasoning: 0, cache: { read: 0, write: 0 } }, content: [] },
  ],
};
const ctx = {
  app: { version: "2.4.4", channel: "latest" },
  ui: { router: { current: () => ({ type: "session", sessionID: "s1" }) } },
  data: {
    session: {
      root: (id) => (id === "sub" ? "s1" : id),
      get: (id) => sessions[id],
      family: () => { if (broken) throw new Error("no family"); return ["s1", "sub", "again", "nested"]; },
      status: () => "idle",
      message: { list: (id) => messages[id] ?? [] },
    },
    location: {
      model: { list: () => [{ id: "claude-sonnet-5-5", modelID: "claude-sonnet-5-5", providerID: "anthropic", name: "Claude Sonnet 5.5", limit: { context: 1000000 } }] },
      provider: { list: () => [{ id: "anthropic", name: "Anthropic", headers: { Authorization: "SECRET" } }] },
      mcp: { server: { list: () => [{ name: "context7", status: { status: "connected" } }, { name: "grep", status: { status: "failed", error: "SECRET" } }] } },
    },
    listen: (h) => { handler = h; return () => {}; },
  },
};
plugin.setup(ctx);
const ev = (type, data) => handler({ details: { type, data } });
ev("session.status", { sessionID: "s1", status: { type: "busy" } });
for (let n = 0; n < 500; n++) {
  ev("session.text.delta", { sessionID: "s1", delta: "x" });
  ev("session.tool.input.delta", { sessionID: "s1", id: "c0", delta: "x" });
}
for (const id of ["c1", "c2", "c3"]) {
  ev("session.tool.input.started", { sessionID: "s1", id, name: "bash" });
  ev("session.tool.called", { sessionID: "s1", id, input: { command: "ls", content: "SECRET" } });
  ev("session.tool.called", { sessionID: "s1", id, input: { command: "ls" } });
}
ev("session.tool.called", { sessionID: "other", id: "c9", input: {} });
ev("session.created", { sessionID: "sub", parentID: "s1" });
ev("session.tool.called", { sessionID: "sub", id: "c8", input: { command: "SUBSECRET" } });
ev("session.text.ended", { sessionID: "s1", text: "All done\nSECOND" });
ev("session.status", { sessionID: "s1", status: { type: "idle" } });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// Until the fake deck has logged this many snapshots: the queue is then past them.
const arrived = async (n) => {
  for (let tries = 0; tries < 6000; tries++) {
    let text = "";
    try { text = readFileSync(LOG, "utf8"); } catch {}
    if (text.split('"type":"deck.snapshot"').length - 1 >= n) return;
    await sleep(10);
  }
  throw new Error(`snapshot ${n} did not arrive`);
};
tick();
await arrived(1);
// Nothing changed: not sent again.
tick();
// A new turn of the root sends it again; one more busy status of that turn does not.
ev("session.status", { sessionID: "s1", status: { type: "busy" } });
tick();
await arrived(2);
ev("session.status", { sessionID: "s1", status: { type: "busy" } });
tick();
// A read that fails sends nothing: no root session, then a family that cannot be read.
const root = sessions.s1;
delete sessions.s1;
tick();
sessions.s1 = { ...root, title: "Second title" };
broken = true;
tick();
broken = false;
tick();
await arrived(3);
// Two looks before deck took the first: only the newer state goes.
sessions.s1 = { ...root, title: "Third title" };
tick();
sessions.s1 = { ...root, title: "Fourth title" };
tick();
await arrived(4);
// Thirty looks with nothing new: one of them sends the unchanged snapshot again.
for (let n = 0; n < 30; n++) tick();
await arrived(5);
await sleep(2500);
"#;
        fs::write(&driver, format!("{import}{body}")).unwrap();
        let out = Command::new("node").arg(&driver).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let log = fs::read_to_string(&log).unwrap();
        // The answer's events, the two busy statuses of the next turn, and five snapshots.
        assert_eq!(
            log.matches("agent-event").count(),
            2 + 1 + 3 + 1 + 2 + 5,
            "{log}"
        );
        let snapshots: Vec<Value> = log
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(is_opencode_snapshot)
            .collect();
        // Of forty looks, five sent: the first; the one after the root's new turn began (not
        // the one after its second busy status); the one after two failed reads; the newer of
        // two states that waited together; and one of thirty looks that changed nothing.
        let titles: Vec<&str> = snapshots
            .iter()
            .filter_map(|s| s["data"]["title"].as_str())
            .collect();
        assert_eq!(
            titles,
            [
                "Fix the login",
                "Fix the login",
                "Second title",
                "Fourth title",
                "Fourth title",
            ],
            "{log}"
        );
        assert_eq!(snapshots[0], snapshots[1]);
        assert_eq!(snapshots[3], snapshots[4]);
        // The first one as deck's reducer reads it: the root's title, OpenCode's version, the
        // tokens of its last message that has any (the one still being written has none),
        // the model's limit, the servers and the subagent.
        let snapshot = &snapshots[0]["data"];
        assert_eq!(opencode_snapshot_session(snapshot), Some("s1"));
        let server = |name: &str, status| McpServer {
            name: name.into(),
            status,
        };
        assert_eq!(
            reduce_opencode_snapshot(snapshot, 9).map(|u| u.changes),
            Some(vec![
                Change::Title(Some("Fix the login".into())),
                Change::Version(Some("2.4.4".into())),
                Change::Context(Some(Context {
                    used: 118,
                    window: 1_000_000,
                })),
                Change::Mcp(Some(vec![
                    server("context7", McpStatus::Connected),
                    server("grep", McpStatus::Failed),
                ])),
                Change::Provider(None),
                Change::Provider(Some(Provider {
                    name: Some("Anthropic".into()),
                    model: Some("Sonnet 5.5".into()),
                    effort: Some("medium".into()),
                    // OpenCode's id of the provider, for its usage source.
                    id: Some("anthropic".into()),
                })),
                // In spawn order with each one's children after it; a resumed one from its
                // latest run (`time.busy`).
                Change::Subagents(vec![
                    Subagent {
                        id: "sub".into(),
                        depth: 0,
                        title: Some("Review the fix".into()),
                        agent: Some("reviewer".into()),
                        model: None,
                        effort: None,
                        tokens: None,
                        status: SubagentStatus::Failed,
                        started_ms: 2,
                        ended_ms: Some(3),
                        conversation: None,
                    },
                    Subagent {
                        id: "nested".into(),
                        depth: 1,
                        title: Some("Nested".into()),
                        agent: None,
                        model: None,
                        effort: None,
                        tokens: None,
                        status: SubagentStatus::Done,
                        started_ms: 5,
                        ended_ms: Some(6),
                        conversation: None,
                    },
                    Subagent {
                        id: "again".into(),
                        depth: 0,
                        title: Some("Resumed".into()),
                        agent: None,
                        model: None,
                        effort: None,
                        tokens: None,
                        status: SubagentStatus::Done,
                        started_ms: 40,
                        ended_ms: Some(41),
                        conversation: None,
                    },
                ]),
                // The TUI shows the root: no subagent shown.
                Change::Shown(None),
            ]),
            "{snapshot}"
        );
        assert_eq!(log.matches("session.tool.called").count() / 2, 3, "{log}");
        assert!(
            log.contains(r#""name":"bash""#) && log.contains("deck.text"),
            "{log}"
        );
        assert!(!log.contains("SECRET") && !log.contains("SECOND"), "{log}");
    }

    #[test]
    fn an_old_v1_plugin_is_stale_and_goes_with_an_install() {
        let dir = std::env::temp_dir().join(format!("deck-hooks-v1-{}", std::process::id()));
        let file = dir.join("plugins/deck/tui.js");
        let old = dir.join("plugins/deck.js");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &old,
            format!("{PLUGIN_MARKER}; do not edit.\nconst DECK = \"/bin/sh\";\n"),
        )
        .unwrap();
        let env = |_: &str| None;
        assert_eq!(legacy_plugin(&file).as_deref(), Some(old.as_path()));
        assert!(plugin_status(&file, &env).unwrap().contains("OpenCode v1"));
        fs::remove_file(&old).unwrap();
        assert_eq!(plugin_status(&file, &env).unwrap(), "not installed");
        fs::write(&file, plugin_source("/bin/sh").unwrap()).unwrap();
        assert_eq!(plugin_status(&file, &env).unwrap(), "installed");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_plugin_without_the_activity_events_is_stale() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("plugins/deck/tui.js");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let env = |_: &str| None;
        let current = plugin_source("/bin/sh").unwrap();
        for event in [
            "session.tool.input.started",
            "session.tool.called",
            "session.text.ended",
        ] {
            // The plugin of an earlier deck: the same file without this event.
            fs::write(&file, current.replace(&format!("\"{event}\""), "\"x\"")).unwrap();
            let status = plugin_status(&file, &env).unwrap();
            assert!(
                status.starts_with("stale") && status.contains("lacks some events"),
                "{status}"
            );
        }
        fs::write(&file, &current).unwrap();
        assert_eq!(plugin_status(&file, &env).unwrap(), "installed");
    }

    #[test]
    fn the_hook_program_is_an_absolute_path_never_the_bare_name() {
        let tmp = tempfile::tempdir().unwrap();
        let file = |rest: &str| {
            let path = tmp.path().join(rest);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "").unwrap();
            path
        };
        let exe = file("cellar/1.0/deck").canonicalize().unwrap();
        // What a package manager puts on `PATH`: a link to the current version.
        let bin = tmp.path().join("bin");
        fs::create_dir(&bin).unwrap();
        std::os::unix::fs::symlink(&exe, bin.join("deck")).unwrap();
        let on_path = |dirs: &[&Path]| {
            let path = std::env::join_paths(dirs).unwrap();
            hook_program(&exe, path.to_str())
        };

        // The entry as written, not what it links to: it survives an upgrade.
        assert_eq!(on_path(&[&bin]), (bin.join("deck"), false));
        assert_ne!(bin.join("deck"), exe);
        // A relative entry that runs the same binary is never written.
        let cwd = std::env::current_dir().unwrap();
        let up: PathBuf = cwd.components().skip(1).map(|_| "..").collect();
        let relative = up.join(bin.strip_prefix("/").unwrap());
        assert_eq!(relative.join("deck").canonicalize().unwrap(), exe);
        assert_eq!(on_path(&[&relative, &bin]), (exe.clone(), true));
        // Another deck comes first, or none is there: this binary, by its own path.
        let other = file("other/deck");
        assert_eq!(
            on_path(&[other.parent().unwrap(), &bin]),
            (exe.clone(), true)
        );
        assert_eq!(
            on_path(&[Path::new("/nonexistent-dir")]),
            (exe.clone(), true)
        );
        assert_eq!(hook_program(&exe, None), (exe.clone(), true));
    }

    /// Privacy review, P-5: a backup is a copy of an agent's settings, keys included.
    #[test]
    fn only_the_newest_three_backups_of_a_file_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let names = || {
            let mut names: Vec<String> = fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        // Another file's backups, and a file that is no backup, are left alone.
        for other in [
            "claude-settings.local.json-100",
            "opencode-tui.js-100",
            "claude-settings.json-notes",
        ] {
            fs::write(dir.path().join(other), b"x").unwrap();
        }
        for secs in [100, 100, 100, 200, 90] {
            write_backup(dir.path(), "claude-settings.json", secs, b"{}").unwrap();
        }
        // A clock that went back: the backup just made is never the one deleted.
        assert!(dir.path().join("claude-settings.json-90").exists());
        write_backup(dir.path(), "claude-settings.json", 1_000, b"{}").unwrap();
        assert_eq!(
            names(),
            [
                "claude-settings.json-100-2",
                "claude-settings.json-1000",
                "claude-settings.json-200",
                "claude-settings.json-notes",
                "claude-settings.local.json-100",
                "opencode-tui.js-100",
            ],
            "the newest three, by time and then by number"
        );
    }

    #[test]
    fn a_bare_deck_is_missing_when_it_is_not_on_path() {
        let none = |_: &str| Some("/nonexistent-dir".to_string());
        assert!(binary_missing(CMD, &none));
        let here = |_: &str| None;
        assert!(binary_missing(CMD, &here));
    }
}
