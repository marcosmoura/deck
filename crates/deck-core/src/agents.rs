//! Coding agents (Claude Code, OpenCode, Antigravity) in terminals: the per-terminal state,
//! the urgency order and the matching of a process's argv to an agent.

use std::path::Path;
use std::time::Duration;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::config::AgentsConfig;

mod describe;
mod opencode;

pub use describe::{
    ACTIVITY_MAX, Activity, background_tasks, clean_activity, describe_antigravity_hook,
    describe_hook, describe_status,
};
pub use opencode::{OPENCODE_EVENTS, OpenCodeTracker, OpenCodeUpdate, reduce_opencode_event};

/// The agents deck knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentKind {
    Claude,
    OpenCode,
    /// The Google Antigravity CLI, `agy`.
    Antigravity,
}

impl AgentKind {
    pub const ALL: [Self; 3] = [Self::Claude, Self::OpenCode, Self::Antigravity];

    /// The name used in `config.toml` (`[agents.<name>]`), in `ls --json` and in titles.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::OpenCode => "opencode",
            Self::Antigravity => "antigravity",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// What an agent is doing in a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AgentStatus {
    None,
    Working,
    /// Needs the user: a permission prompt or a question.
    Waiting,
    /// Finished its turn, ready for the next prompt.
    Idle,
    /// Detected by process only: printing.
    Active,
    /// Detected by process only: not printing.
    Quiet,
}

impl AgentStatus {
    /// How much the user's attention is wanted: higher is more urgent. The order is
    /// waiting, working, active, idle, quiet, none.
    pub fn urgency(self) -> u8 {
        match self {
            Self::Waiting => 5,
            Self::Working => 4,
            Self::Active => 3,
            Self::Idle => 2,
            Self::Quiet => 1,
            Self::None => 0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Idle => "idle",
            Self::Active => "active",
            Self::Quiet => "quiet",
        }
    }

    /// The most urgent of some statuses (`None` for no statuses at all).
    pub fn most_urgent(statuses: impl IntoIterator<Item = Self>) -> Self {
        statuses
            .into_iter()
            .max_by_key(|s| s.urgency())
            .unwrap_or(Self::None)
    }
}

/// Where a terminal's agent state came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AgentSource {
    /// The agent's own hooks: precise.
    Hooks,
    /// The PTY's foreground process: only printing or not.
    Process,
}

impl AgentSource {
    pub fn name(self) -> &'static str {
        match self {
            Self::Hooks => "hooks",
            Self::Process => "process",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentState {
    pub kind: AgentKind,
    pub status: AgentStatus,
    pub source: AgentSource,
    pub session_id: Option<String>,
    /// The first line (at most [`PROMPT_MAX`] characters) of the session's first prompt.
    pub first_prompt: Option<String>,
    /// When the status last changed, on the daemon's clock.
    pub since: Duration,
    /// One line (at most [`ACTIVITY_MAX`] characters) on what the agent does now. Never saved.
    pub activity: Option<String>,
}

/// The longest first prompt kept, in characters.
pub const PROMPT_MAX: usize = 200;

/// The first line of a prompt, at most [`PROMPT_MAX`] characters; `None` when it is blank.
pub fn clip_prompt(prompt: &str) -> Option<String> {
    let line = prompt.lines().map(str::trim).find(|l| !l.is_empty())?;
    Some(line.chars().take(PROMPT_MAX).collect())
}

/// What a hook event tells deck.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookUpdate {
    pub status: AgentStatus,
    pub session_id: Option<String>,
    pub prompt: Option<String>,
    /// What the event does to the activity line; `describe_hook` builds it from the payload.
    pub activity: Activity,
}

/// The hook events deck installs a hook for, per agent. OpenCode has no hooks of this kind.
/// Claude Code's `SubagentStart` and `SubagentStop` tell only the agent column
/// (`agent_info::reduce_claude_hook`): [`map_hook_event`] ignores them, so they change neither
/// the status nor the activity line.
pub fn hook_events(kind: AgentKind) -> &'static [&'static str] {
    match kind {
        AgentKind::Claude => &[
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
        ],
        AgentKind::OpenCode => &[],
        AgentKind::Antigravity => &[
            "SessionStart",
            "PreInvocation",
            "PostInvocation",
            "PreToolUse",
            "PostToolUse",
            "Stop",
        ],
    }
}

/// Maps a Claude Code hook event to what it tells deck; `None` for events deck
/// ignores. The `session_id` of the payload is always passed on; the `prompt` only for
/// `UserPromptSubmit`; the `activity` as it is. A Claude Code `Stop` with `background_tasks`
/// in flight ([`background_tasks`]) still works: they wake the session when they end.
pub fn map_hook_event(
    kind: AgentKind,
    event: &str,
    notification_type: Option<&str>,
    background_tasks: usize,
    session_id: Option<&str>,
    prompt: Option<&str>,
    activity: Activity,
) -> Option<HookUpdate> {
    let status = match (kind, event) {
        (AgentKind::OpenCode, _) => return None,
        (AgentKind::Antigravity, _) => return None,
        (_, "SessionStart") => AgentStatus::Idle,
        (_, "UserPromptSubmit" | "PreToolUse" | "PostToolUse") => AgentStatus::Working,
        (_, "PermissionRequest") => AgentStatus::Waiting,
        (_, "SessionEnd") => AgentStatus::None,
        (AgentKind::Claude, "Stop") if background_tasks > 0 => AgentStatus::Working,
        (AgentKind::Claude, "Stop") => AgentStatus::Idle,
        // `idle_prompt` is not mapped: `Stop` already said the turn ended, and the prompt also
        // idles while background tasks run.
        (AgentKind::Claude, "Notification") => match notification_type {
            Some("permission_prompt" | "elicitation_dialog") => AgentStatus::Waiting,
            _ => return None,
        },
        _ => return None,
    };
    Some(HookUpdate {
        status,
        session_id: session_id.map(str::to_string),
        prompt: if event == "UserPromptSubmit" {
            prompt.map(str::to_string)
        } else {
            None
        },
        activity,
    })
}

/// Maps an Antigravity hook event to what it tells deck; `None` for an event deck ignores and
/// for a payload that is not a JSON object. Only `conversationId`, `lastUserInput`,
/// `toolCall.name` and `fullyIdle` are read here. The prompt is the raw `lastUserInput` on
/// `SessionStart` and `PreInvocation` (the CLI keeps its first line, at most [`PROMPT_MAX`]
/// characters); the activity is the line [`describe_antigravity_hook`] builds from the event.
/// A missing or non-boolean `fullyIdle` counts as false, so an unusual payload never reports
/// the agent as finished early.
pub fn map_antigravity_event(event: &str, payload: &Value) -> Option<HookUpdate> {
    if !payload.is_object() {
        return None;
    }
    let tool = payload
        .get("toolCall")
        .and_then(|call| call.get("name"))
        .and_then(Value::as_str)
        .filter(|name| !name.trim().is_empty());
    let fully_idle = payload
        .get("fullyIdle")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let status = match event {
        "SessionStart" => AgentStatus::Idle,
        "PreInvocation" | "PostInvocation" | "PostToolUse" => AgentStatus::Working,
        "PreToolUse" if tool == Some("ask_question") => AgentStatus::Waiting,
        "PreToolUse" => AgentStatus::Working,
        "Stop" if fully_idle => AgentStatus::Idle,
        "Stop" => AgentStatus::Working,
        _ => return None,
    };
    let prompt = match event {
        "SessionStart" | "PreInvocation" => payload
            .get("lastUserInput")
            .and_then(Value::as_str)
            .map(str::to_string),
        _ => None,
    };
    Some(HookUpdate {
        status,
        session_id: payload
            .get("conversationId")
            .and_then(Value::as_str)
            .map(str::to_string),
        prompt,
        activity: describe_antigravity_hook(event, payload),
    })
}

/// Programs that run a script named in their first argument.
const INTERPRETERS: [&str; 7] = ["node", "bun", "deno", "sh", "bash", "zsh", "dash"];

fn basename(path: &str) -> &str {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(path)
}

const SHELLS: [&str; 4] = ["sh", "bash", "zsh", "dash"];

/// What follows the resume command in the script of a resumed shell terminal.
pub const RESUME_EXEC_TAIL: &str = "; exec \"$0\" \"$@\"";

/// The name of the program a process runs, from its argv: the basename of `argv[0]` as typed
/// (not the resolved path) without a login dash; when that is an interpreter and `argv[1]`
/// exists and is not an option, the basename of `argv[1]` instead (the script it runs). A
/// shell that runs deck's resume wrapper (`sh -c '<command>; exec "$0" "$@"' <shell> ...`)
/// has no job control, so the agent stays in its process group: the program is then the
/// first word of the command. The extension is removed (`opencode.js` is `opencode`).
pub fn program_name(argv: &[String]) -> Option<String> {
    let first = basename(argv.first()?);
    let first = first.strip_prefix('-').unwrap_or(first);
    if SHELLS.contains(&first)
        && argv.get(1).is_some_and(|a| a == "-c")
        && let Some(command) = argv.get(2).and_then(|c| c.strip_suffix(RESUME_EXEC_TAIL))
        && let Some(word) = command.split_whitespace().next()
    {
        return Some(without_extension(basename(word)));
    }
    if INTERPRETERS.contains(&first)
        && let Some(script) = argv.get(1).filter(|a| !a.starts_with('-'))
    {
        return Some(without_extension(basename(script)));
    }
    Some(without_extension(first))
}

fn without_extension(name: &str) -> String {
    Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(name)
        .to_string()
}

/// Which agent a process is: its [`program_name`] is in an agent's `process` list.
pub fn match_argv(argv: &[String], config: &AgentsConfig) -> Option<AgentKind> {
    let name = program_name(argv)?;
    AgentKind::ALL
        .into_iter()
        .find(|k| config.get(*k).process.contains(&name))
}

/// Reads an optional agent field of a saved file (`state.json`, the handoff file) leniently:
/// an agent this build cannot read, such as one of an agent deck no longer supports
/// (Codex, before DECK-53), is read as no agent instead of failing the whole file. JSON only.
pub fn lenient_agent<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned,
{
    let value = Option::<serde_json::Value>::deserialize(d)?;
    Ok(value.and_then(|v| serde_json::from_value(v).ok()))
}

/// What the state file keeps about a terminal's agent so a restart can reopen it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentResume {
    pub kind: AgentKind,
    pub session_id: Option<String>,
}

/// The only place a session id may appear in a resume template: as a whole argument.
pub const SESSION_ID_PLACEHOLDER: &str = "{session_id}";

/// The longest session id used.
const SESSION_ID_MAX: usize = 128;

/// Whether `id` may be put on a command line: `^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$`. The
/// first character is never `-`, so an id can never become an option.
pub fn valid_session_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id.len() <= SESSION_ID_MAX
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}

/// Characters with a meaning to `sh` (quotes, escapes, expansions, operators, globs, comments).
/// They are refused in templates so the command can be joined with spaces and run by `sh -c`.
fn is_shell_syntax(c: char) -> bool {
    matches!(
        c,
        '\'' | '"'
            | '\\'
            | '$'
            | '`'
            | ';'
            | '&'
            | '|'
            | '<'
            | '>'
            | '('
            | ')'
            | '*'
            | '?'
            | '['
            | ']'
            | '{'
            | '}'
            | '#'
            | '~'
            | '!'
    ) || c.is_control()
}

/// Checks a resume template: program and arguments split on whitespace, no shell syntax,
/// and `{session_id}` only as a whole argument after the program (`allow_id`: the
/// `resume_latest` template has no id to fill in).
pub fn check_template(template: &str, allow_id: bool) -> Result<(), String> {
    if template.split_whitespace().next().is_none() {
        return Err("expected a command".to_string());
    }
    for (i, word) in template.split_whitespace().enumerate() {
        if word == SESSION_ID_PLACEHOLDER {
            if i == 0 {
                return Err("the program cannot be `{session_id}`".to_string());
            }
            if !allow_id {
                return Err("`{session_id}` is not available here".to_string());
            }
        } else if let Some(c) = word.chars().find(|c| is_shell_syntax(*c)) {
            let shown = if c.is_control() {
                "a control character".to_string()
            } else {
                format!("`{c}`")
            };
            return Err(format!(
                "{shown} is not allowed (`{{session_id}}` only as a whole argument)"
            ));
        }
    }
    Ok(())
}

/// The program and arguments of a template, with `session_id` in place of `{session_id}`.
/// Call [`check_template`] first.
pub fn render_template(template: &str, session_id: Option<&str>) -> Vec<String> {
    template
        .split_whitespace()
        .map(|w| match (w == SESSION_ID_PLACEHOLDER, session_id) {
            (true, Some(id)) => id.to_string(),
            _ => w.to_string(),
        })
        .collect()
}

/// The command (program first) that reopens an agent's conversation: the `resume` template
/// with the session id when it is valid, else `resume_latest`. `None` when the template in
/// use is not valid (a config built in code can skip the load-time check).
pub fn resume_command(agents: &AgentsConfig, resume: &AgentResume) -> Option<Vec<String>> {
    let config = agents.get(resume.kind);
    let id = resume
        .session_id
        .as_deref()
        .filter(|id| valid_session_id(id));
    let (template, allow_id) = match id {
        Some(_) => (&config.resume, true),
        None => (&config.resume_latest, false),
    };
    check_template(template, allow_id).ok()?;
    Some(render_template(template, id))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(ToString::to_string).collect()
    }

    fn matches(items: &[&str]) -> Option<AgentKind> {
        match_argv(&argv(items), &AgentsConfig::default())
    }

    #[test]
    fn agents_are_recognised_by_their_argv() {
        for (items, kind) in [
            (&["claude"][..], AgentKind::Claude),
            (&["/usr/local/bin/opencode"], AgentKind::OpenCode),
            (&["node", "/x/opencode"], AgentKind::OpenCode),
            (&["node", "/x/opencode.js"], AgentKind::OpenCode),
            (&["bun", "/x/opencode.ts"], AgentKind::OpenCode),
            (&["/bin/sh", "/tmp/fake/claude"], AgentKind::Claude),
            (&["bash", "./opencode"], AgentKind::OpenCode),
            (&["-claude"], AgentKind::Claude),
            (&["agy"], AgentKind::Antigravity),
            (&["/opt/homebrew/bin/agy", "-c"], AgentKind::Antigravity),
            (&["antigravity"], AgentKind::Antigravity),
            (&["node", "agy.js"], AgentKind::Antigravity),
            (&["node", "/x/agy.js"], AgentKind::Antigravity),
        ] {
            assert_eq!(matches(items), Some(kind), "{items:?}");
        }
        // An option after the interpreter hides the script: not matched.
        assert_eq!(matches(&["node", "--inspect", "/x/claude"]), None);
    }

    #[test]
    fn other_programs_are_not_agents() {
        assert_eq!(matches(&["vim"]), None);
        assert_eq!(matches(&["codex"]), None);
        assert_eq!(matches(&["node", "/x/server.js"]), None);
        assert_eq!(matches(&["sh"]), None);
        assert_eq!(matches(&["-zsh"]), None);
        assert_eq!(matches(&[]), None);
        assert_eq!(matches(&["/bin/sh", "-c", "claude"]), None);
    }

    #[test]
    fn a_custom_process_list_is_honoured() {
        let mut config = AgentsConfig::default();
        config.claude.process = vec!["cc".into()];
        assert_eq!(
            match_argv(&argv(&["/bin/cc"]), &config),
            Some(AgentKind::Claude)
        );
        assert_eq!(match_argv(&argv(&["claude"]), &config), None);
        config.opencode.process = vec![];
        assert_eq!(match_argv(&argv(&["opencode"]), &config), None);
    }

    #[test]
    fn the_program_name_unwraps_interpreters_only_for_scripts() {
        assert_eq!(program_name(&argv(&["-zsh"])).as_deref(), Some("zsh"));
        assert_eq!(program_name(&argv(&["node"])).as_deref(), Some("node"));
        assert_eq!(
            program_name(&argv(&["node", "-e", "x"])).as_deref(),
            Some("node")
        );
        assert_eq!(
            program_name(&argv(&["/usr/bin/env", "claude"])).as_deref(),
            Some("env")
        );
        assert_eq!(
            program_name(&argv(&["bash", "/a/b/run.sh"])).as_deref(),
            Some("run")
        );
        assert_eq!(program_name(&[]), None);
        for (items, want) in [
            (&["/bin/zsh", "-l"][..], "zsh"),
            (&["sh"], "sh"),
            (&["bash", "-c", "x"], "bash"),
            (&["node", "/x/opencode.js"], "opencode"),
            (&["/bin/sh", "/tmp/fake/claude"], "claude"),
        ] {
            assert_eq!(program_name(&argv(items)).as_deref(), Some(want));
        }
    }

    #[test]
    fn a_resume_wrapper_is_the_agent_it_runs() {
        let wrapper = argv(&[
            "/bin/sh",
            "-c",
            "claude --resume abc; exec \"$0\" \"$@\"",
            "zsh",
            "-i",
        ]);
        assert_eq!(program_name(&wrapper).as_deref(), Some("claude"));
        assert_eq!(
            match_argv(&wrapper, &AgentsConfig::default()),
            Some(AgentKind::Claude)
        );
        let abs = argv(&[
            "bash",
            "-c",
            "/opt/bin/opencode.js --continue; exec \"$0\" \"$@\"",
            "zsh",
        ]);
        assert_eq!(
            match_argv(&abs, &AgentsConfig::default()),
            Some(AgentKind::OpenCode)
        );
        // Only deck's wrapper is looked through: other `-c` scripts stay the shell.
        assert_eq!(
            program_name(&argv(&["bash", "-c", "x"])).as_deref(),
            Some("bash")
        );
        assert_eq!(matches(&["/bin/sh", "-c", "claude"]), None);
    }

    #[test]
    fn urgency_orders_the_statuses() {
        use AgentStatus::{Active, Idle, None, Quiet, Waiting, Working};
        let order = [Waiting, Working, Active, Idle, Quiet, None];
        for pair in order.windows(2) {
            assert!(pair[0].urgency() > pair[1].urgency(), "{pair:?}");
        }
        assert_eq!(AgentStatus::most_urgent([Quiet, Idle, Active]), Active);
        assert_eq!(AgentStatus::most_urgent([Idle, Working, Waiting]), Waiting);
        assert_eq!(AgentStatus::most_urgent([]), None);
    }

    #[test]
    fn prompts_keep_their_first_line_within_the_limit() {
        assert_eq!(
            clip_prompt("  \n\nfix it\nplease").as_deref(),
            Some("fix it")
        );
        assert_eq!(clip_prompt("   \n "), None);
        let long = "é".repeat(300);
        assert_eq!(
            clip_prompt(&long).map(|p| p.chars().count()),
            Some(PROMPT_MAX)
        );
    }

    /// Sample payloads written from the hook docs of Claude Code (22 Nov 2026).
    fn map(
        kind: AgentKind,
        event: &str,
        notification: Option<&str>,
    ) -> Option<(AgentStatus, bool, bool)> {
        map_hook_event(
            kind,
            event,
            notification,
            0,
            Some("s1"),
            Some("fix it"),
            Activity::Keep,
        )
        .map(|u| (u.status, u.session_id.is_some(), u.prompt.is_some()))
    }

    #[test]
    fn the_mapping_covers_every_row_of_the_table() {
        use AgentKind::Claude;
        use AgentStatus::{Idle, None as Gone, Waiting, Working};
        let rows = [
            (Claude, "SessionStart", Option::None, (Idle, true, false)),
            (
                Claude,
                "UserPromptSubmit",
                Option::None,
                (Working, true, true),
            ),
            (Claude, "PreToolUse", Option::None, (Working, true, false)),
            (Claude, "PostToolUse", Option::None, (Working, true, false)),
            (
                Claude,
                "PermissionRequest",
                Option::None,
                (Waiting, true, false),
            ),
            (
                Claude,
                "Notification",
                Some("permission_prompt"),
                (Waiting, true, false),
            ),
            (
                Claude,
                "Notification",
                Some("elicitation_dialog"),
                (Waiting, true, false),
            ),
            (Claude, "Stop", Option::None, (Idle, true, false)),
            (Claude, "SessionEnd", Option::None, (Gone, true, false)),
        ];
        for (kind, event, notification, expected) in rows {
            assert_eq!(map(kind, event, notification), Some(expected), "{event}");
        }
    }

    #[test]
    fn other_hook_events_are_ignored() {
        use AgentKind::{Claude, OpenCode};
        for (kind, event, notification) in [
            (Claude, "Notification", Some("idle_prompt")),
            (Claude, "Notification", Some("auth_success")),
            (Claude, "Notification", Some("elicitation_complete")),
            (Claude, "Notification", None),
            (Claude, "Interrupt", None),
            (OpenCode, "Stop", None),
        ] {
            assert_eq!(map(kind, event, notification), None, "{kind:?} {event}");
        }
    }

    #[test]
    fn a_stop_with_background_tasks_still_works() {
        let stop = |kind, tasks| {
            map_hook_event(kind, "Stop", None, tasks, None, None, Activity::Keep).map(|u| u.status)
        };
        assert_eq!(stop(AgentKind::Claude, 2), Some(AgentStatus::Working));
        assert_eq!(stop(AgentKind::Claude, 0), Some(AgentStatus::Idle));
    }

    #[test]
    fn a_missing_payload_field_is_not_recorded() {
        let update = map_hook_event(
            AgentKind::Claude,
            "UserPromptSubmit",
            None,
            0,
            None,
            None,
            Activity::Keep,
        );
        assert_eq!(
            update,
            Some(HookUpdate {
                status: AgentStatus::Working,
                session_id: None,
                prompt: None,
                activity: Activity::Keep,
            })
        );
    }

    #[test]
    fn the_installed_events_all_map_to_something() {
        for event in hook_events(AgentKind::Claude) {
            let notification = Some("permission_prompt");
            // The subagent events tell the agent column only: no status, no activity line.
            let column_only = matches!(*event, "SubagentStart" | "SubagentStop");
            assert_eq!(
                map(AgentKind::Claude, event, notification).is_some(),
                !column_only,
                "{event}"
            );
            if column_only {
                assert_eq!(
                    describe_hook(AgentKind::Claude, event, &json!({"agent_type": "worker"})),
                    Activity::Keep,
                    "{event}"
                );
            }
        }
    }

    #[test]
    fn antigravity_installs_its_six_events() {
        assert_eq!(
            hook_events(AgentKind::Antigravity),
            &[
                "SessionStart",
                "PreInvocation",
                "PostInvocation",
                "PreToolUse",
                "PostToolUse",
                "Stop",
            ][..]
        );
        assert!(hook_events(AgentKind::OpenCode).is_empty());
        assert_eq!(hook_events(AgentKind::Claude).len(), 10);
        for event in ["SubagentStart", "SubagentStop"] {
            assert!(hook_events(AgentKind::Claude).contains(&event), "{event}");
        }
    }

    fn antigravity(event: &str, payload: Value) -> Option<HookUpdate> {
        map_antigravity_event(event, &payload)
    }

    #[test]
    fn antigravity_events_map_to_statuses() {
        use AgentStatus::{Idle, Waiting, Working};
        let rows = [
            ("SessionStart", json!({}), Idle),
            ("PreInvocation", json!({}), Working),
            ("PostInvocation", json!({}), Working),
            (
                "PreToolUse",
                json!({"toolCall": {"name": "run_command"}}),
                Working,
            ),
            (
                "PreToolUse",
                json!({"toolCall": {"name": "ask_question"}}),
                Waiting,
            ),
            (
                "PostToolUse",
                json!({"toolCall": {"name": "run_command"}}),
                Working,
            ),
            ("Stop", json!({"fullyIdle": false}), Working),
            ("Stop", json!({"fullyIdle": true}), Idle),
            ("Stop", json!({}), Working),
        ];
        for (event, payload, status) in rows {
            assert_eq!(
                antigravity(event, payload).map(|u| u.status),
                Some(status),
                "{event}"
            );
        }
        // A non-boolean flag is false: never finished early.
        for flag in [json!(null), json!("true"), json!(1)] {
            let update = antigravity("Stop", json!({"fullyIdle": flag}));
            assert_eq!(update.map(|u| u.status), Some(Working), "{flag}");
        }
    }

    #[test]
    fn antigravity_carries_the_conversation_and_only_a_turn_prompt() {
        for event in ["SessionStart", "PreInvocation"] {
            let payload = json!({
                "conversationId": "conv-1",
                "lastUserInput": "\n  fix it\nsecond line",
                "toolCall": {"name": "run_command", "args": {"CommandLine": "ls"}},
            });
            let update = antigravity(event, payload).unwrap();
            assert_eq!(update.session_id.as_deref(), Some("conv-1"), "{event}");
            assert_eq!(
                update.prompt.as_deref().and_then(clip_prompt).as_deref(),
                Some("fix it"),
                "{event}"
            );
        }
        // The prompt is clipped to its first line and 200 characters by the CLI.
        let long = format!("\n{}", "p".repeat(10_000));
        let update = antigravity("PreInvocation", json!({"lastUserInput": long})).unwrap();
        assert_eq!(
            update
                .prompt
                .as_deref()
                .and_then(clip_prompt)
                .map(|p| p.chars().count()),
            Some(PROMPT_MAX)
        );
        // An ordinary event does not carry the user's text.
        for event in ["PostInvocation", "PreToolUse", "PostToolUse", "Stop"] {
            let payload = json!({"conversationId": "conv-1", "lastUserInput": "secret"});
            let update = antigravity(event, payload).unwrap();
            assert_eq!(update.session_id.as_deref(), Some("conv-1"), "{event}");
            assert_eq!(update.prompt, None, "{event}");
        }
        let no_id = antigravity("SessionStart", json!({})).unwrap();
        assert_eq!(no_id.session_id, None);
    }

    #[test]
    fn antigravity_updates_carry_the_activity_line() {
        let payload = json!({
            "toolCall": {"name": "read_file", "args": {"Path": "/a/b/sidebar.rs"}},
        });
        let update = antigravity("PreToolUse", payload).unwrap();
        assert_eq!(update.activity, Activity::Set("reading sidebar.rs".into()));
        let stop = antigravity("Stop", json!({"fullyIdle": true})).unwrap();
        assert_eq!(stop.activity, Activity::Set("done".into()));
    }

    #[test]
    fn antigravity_ignores_unknown_events_and_non_object_payloads() {
        for payload in [Value::Null, json!([]), json!("text"), json!(1)] {
            assert_eq!(antigravity("SessionStart", payload), None);
        }
        for event in ["UserPromptSubmit", "Notification", "SessionEnd", ""] {
            assert_eq!(
                antigravity(event, json!({"conversationId": "c1"})),
                None,
                "{event}"
            );
        }
    }

    #[test]
    fn antigravity_events_do_not_go_through_the_claude_mapping() {
        let payload = json!({
            "conversationId": "c1",
            "toolCall": {"name": "run_command", "args": {"CommandLine": "ls"}},
            "fullyIdle": true,
        });
        for event in ["SessionStart", "PreToolUse", "Stop"] {
            assert_eq!(
                map_hook_event(
                    AgentKind::Antigravity,
                    event,
                    Some("permission_prompt"),
                    0,
                    Some("c1"),
                    Some("p"),
                    Activity::Keep,
                ),
                None,
                "{event}"
            );
            assert_eq!(
                describe_hook(AgentKind::Antigravity, event, &payload),
                Activity::Keep,
                "{event}"
            );
        }
        // Claude's own events still map and describe.
        assert!(
            map_hook_event(
                AgentKind::Claude,
                "PreToolUse",
                None,
                0,
                Some("s1"),
                None,
                Activity::Keep,
            )
            .is_some()
        );
    }

    #[test]
    fn names_round_trip() {
        assert_eq!(
            AgentKind::ALL,
            [
                AgentKind::Claude,
                AgentKind::OpenCode,
                AgentKind::Antigravity
            ]
        );
        for kind in AgentKind::ALL {
            assert_eq!(AgentKind::parse(kind.name()), Some(kind));
        }
        assert_eq!(
            AgentKind::parse("antigravity"),
            Some(AgentKind::Antigravity)
        );
        assert_eq!(AgentKind::parse("vim"), None);
        assert_eq!(AgentKind::parse("codex"), None);
    }

    fn resume(kind: AgentKind, id: Option<&str>) -> AgentResume {
        AgentResume {
            kind,
            session_id: id.map(str::to_string),
        }
    }

    #[test]
    fn session_ids_are_checked() {
        for ok in [
            "abc",
            "a",
            "ses_4f2a1c",
            "0a1b-2c3d",
            "a.b:c_d-e",
            &"a".repeat(128),
        ] {
            assert!(valid_session_id(ok), "{ok}");
        }
        for bad in [
            "",
            "-p",
            "--resume",
            ".x",
            "abc; rm -rf ~",
            "a b",
            "a$b",
            "a'b",
            "a\nb",
            "é",
            &"a".repeat(129),
        ] {
            assert!(!valid_session_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn templates_are_checked_and_rendered() {
        assert!(check_template("claude --resume {session_id}", true).is_ok());
        assert!(check_template("  opencode   --continue\t ", false).is_ok());
        assert_eq!(
            render_template("claude  --resume {session_id}", Some("abc")),
            ["claude", "--resume", "abc"]
        );
        for bad in [
            "",
            "   ",
            "claude 'x'",
            "claude \"x\"",
            "claude \\x",
            "claude $HOME",
            "claude `id`",
            "claude; id",
            "claude && id",
            "claude | id",
            "claude > f",
            "claude *",
            "claude --resume={session_id}",
            "claude {session_id}x",
            "{session_id} x",
        ] {
            assert!(check_template(bad, true).is_err(), "{bad:?}");
        }
        assert!(check_template("claude --resume {session_id}", false).is_err());
    }

    #[test]
    fn the_resume_command_uses_a_valid_id_else_the_latest() {
        let agents = AgentsConfig::default();
        let cmd = |kind, id| resume_command(&agents, &resume(kind, id));
        assert_eq!(
            cmd(AgentKind::Claude, Some("abc")),
            Some(vec!["claude".into(), "--resume".into(), "abc".into()])
        );
        assert_eq!(
            cmd(AgentKind::Claude, None),
            Some(vec!["claude".into(), "--continue".into()])
        );
        assert_eq!(
            cmd(AgentKind::OpenCode, Some("-p")),
            Some(vec!["opencode".into(), "--continue".into()])
        );
        assert_eq!(
            cmd(AgentKind::OpenCode, Some("ses_1")),
            Some(vec!["opencode".into(), "--session".into(), "ses_1".into()])
        );
        assert_eq!(
            cmd(AgentKind::Antigravity, Some("conv_1")),
            Some(vec!["agy".into(), "--conversation".into(), "conv_1".into()])
        );
        assert_eq!(
            cmd(AgentKind::Antigravity, None),
            Some(vec!["agy".into(), "-c".into()])
        );
        assert_eq!(
            cmd(AgentKind::Claude, Some("abc; rm -rf ~")),
            Some(vec!["claude".into(), "--continue".into()])
        );
        let mut custom = AgentsConfig::default();
        custom.claude.resume = "claude; id".into();
        assert_eq!(
            resume_command(&custom, &resume(AgentKind::Claude, Some("abc"))),
            None
        );
    }
}
