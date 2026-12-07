//! `config.toml`: parsing, defaults and the default binding table.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use toml::Value;

use crate::agents::{AgentKind, check_template};
use crate::keys::KeySpec;
use crate::theme::Theme;

mod validate;

pub use validate::{Finding, Report, Severity, validate};

/// The documented defaults, printed by `deck config default` (DECK-08).
pub const DEFAULT_CONFIG_TOML: &str = include_str!("config/default.toml");

/// The group an action is listed under in the command palette, in the order it shows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpGroup {
    Session,
    Panels,
    Projects,
    /// The open-ended group: actions of later specs land here unless they name another.
    Terminal,
    Sidebar,
}

impl HelpGroup {
    pub const ALL: [Self; 5] = [
        Self::Session,
        Self::Panels,
        Self::Projects,
        Self::Terminal,
        Self::Sidebar,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Session => "Session",
            Self::Panels => "Panels",
            Self::Projects => "Spaces",
            Self::Terminal => "Terminal",
            Self::Sidebar => "Sidebar",
        }
    }
}

/// One bindable action and its default keys (pressed after the prefix).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionDef {
    pub name: &'static str,
    pub keys: &'static [&'static str],
    pub group: HelpGroup,
    /// The action's row in the command palette, worded as a command.
    pub help: &'static str,
}

const fn def(
    name: &'static str,
    keys: &'static [&'static str],
    group: HelpGroup,
    help: &'static str,
) -> ActionDef {
    ActionDef {
        name,
        keys,
        group,
        help,
    }
}

/// The single list of actions; later specs extend it.
pub const DEFAULT_BINDINGS: &[ActionDef] = &[
    def(
        "detach",
        &["d"],
        HelpGroup::Session,
        "Detach from the session",
    ),
    def(
        "sessions",
        &["S"],
        HelpGroup::Session,
        "Switch, create or kill sessions",
    ),
    def(
        "rename_session",
        &[],
        HelpGroup::Session,
        "Rename the session",
    ),
    def(
        "restore",
        &["u"],
        HelpGroup::Session,
        "Resume an agent session",
    ),
    def("scroll", &["v"], HelpGroup::Terminal, "View the history"),
    def(
        "new_terminal",
        &["t"],
        HelpGroup::Terminal,
        "New terminal in the panel",
    ),
    def(
        "close_terminal",
        &["x"],
        HelpGroup::Terminal,
        "Close the focused terminal",
    ),
    def(
        "focus_left",
        &["Left", "h"],
        HelpGroup::Terminal,
        "Focus the terminal on the left",
    ),
    def(
        "focus_right",
        &["Right", "l"],
        HelpGroup::Terminal,
        "Focus the terminal on the right",
    ),
    def(
        "focus_up",
        &["Up", "k"],
        HelpGroup::Terminal,
        "Focus the terminal above",
    ),
    def(
        "focus_down",
        &["Down", "j"],
        HelpGroup::Terminal,
        "Focus the terminal below",
    ),
    def(
        "resize_left",
        &["H"],
        HelpGroup::Terminal,
        "Resize the focused terminal to the left",
    ),
    def(
        "resize_right",
        &["L"],
        HelpGroup::Terminal,
        "Resize the focused terminal to the right",
    ),
    def(
        "resize_up",
        &["K"],
        HelpGroup::Terminal,
        "Resize the focused terminal upward",
    ),
    def(
        "resize_down",
        &["J"],
        HelpGroup::Terminal,
        "Resize the focused terminal downward",
    ),
    def(
        "reset_layout",
        &["="],
        HelpGroup::Terminal,
        "Reset the panel's terminal sizes",
    ),
    def("new_panel", &["c"], HelpGroup::Panels, "New panel"),
    def("next_panel", &["n"], HelpGroup::Panels, "Next panel"),
    def("prev_panel", &["p"], HelpGroup::Panels, "Previous panel"),
    def("panel_1", &["1"], HelpGroup::Panels, "Focus panel 1"),
    def("panel_2", &["2"], HelpGroup::Panels, "Focus panel 2"),
    def("panel_3", &["3"], HelpGroup::Panels, "Focus panel 3"),
    def("panel_4", &["4"], HelpGroup::Panels, "Focus panel 4"),
    def("panel_5", &["5"], HelpGroup::Panels, "Focus panel 5"),
    def("panel_6", &["6"], HelpGroup::Panels, "Focus panel 6"),
    def("panel_7", &["7"], HelpGroup::Panels, "Focus panel 7"),
    def("panel_8", &["8"], HelpGroup::Panels, "Focus panel 8"),
    def("panel_9", &["9"], HelpGroup::Panels, "Focus panel 9"),
    def(
        "rename_panel",
        &["r"],
        HelpGroup::Panels,
        "Rename the panel",
    ),
    def("close_panel", &["X"], HelpGroup::Panels, "Close the panel"),
    def(
        "new_space",
        &["o"],
        HelpGroup::Projects,
        "Open a folder as a new space",
    ),
    def(
        "new_menu",
        &["s"],
        HelpGroup::Projects,
        "New session: terminal or agent",
    ),
    def(
        "rename_space",
        &["R"],
        HelpGroup::Projects,
        "Rename the space",
    ),
    def("close_space", &[], HelpGroup::Projects, "Close the space"),
    def(
        "toggle_sidebar",
        &["b"],
        HelpGroup::Sidebar,
        "Show or hide the sidebar",
    ),
    def(
        "collapse_sidebar",
        &["B"],
        HelpGroup::Sidebar,
        "Collapse or expand the sidebar",
    ),
    def(
        "focus_sidebar",
        &["Tab"],
        HelpGroup::Sidebar,
        "Move focus into the sidebar",
    ),
    def(
        "next_attention",
        &["a"],
        HelpGroup::Panels,
        "Jump to the next agent that needs you",
    ),
    def(
        "toggle_agent_sidebar",
        &["i"],
        HelpGroup::Panels,
        "Show or hide the agent column of the focused terminal",
    ),
    def("help", &["?"], HelpGroup::Sidebar, "Show the commands"),
];

/// Every key accepted at the top level of `config.toml`.
pub const TOP_LEVEL_KEYS: &[&str] = &[
    "prefix",
    "shell",
    "shell_args",
    "scrollback_lines",
    "sidebar",
    "sidebar_width",
    "sidebar_collapsed",
    "sidebar_space_gap",
    "gaps",
    "padding",
    "notify",
    "resume_agents",
    "keys",
    "theme",
    "agents",
    "agent_sidebar",
];

/// The sidebar width, in columns, accepted by `sidebar_width`.
pub const SIDEBAR_WIDTH_RANGE: std::ops::RangeInclusive<u16> = 20..=60;

/// The width of the agent column, in columns: `[agent_sidebar] width` is clamped to it.
pub const AGENT_SIDEBAR_WIDTH_RANGE: std::ops::RangeInclusive<u16> = 24..=80;

/// `[agent_sidebar]`: the column beside each terminal that runs an agent with deck's hooks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSidebar {
    /// Whether the column is shown at all.
    pub enabled: bool,
    /// Its width in columns, within [`AGENT_SIDEBAR_WIDTH_RANGE`].
    pub width: u16,
    /// Whether the daemon runs the agents' own usage commands for the usage limits.
    pub usage: bool,
}

impl Default for AgentSidebar {
    fn default() -> Self {
        Self {
            enabled: true,
            width: 40,
            usage: true,
        }
    }
}

impl AgentSidebar {
    /// The width of a terminal's agent column, for `layout::terminal_split`: `Some` when the
    /// column is enabled and the terminal runs an agent that had a hook event (`hooked`)
    /// whose column the user did not hide; the window may still be too small for it. Its
    /// width is the one the user dragged every column to (`dragged`, kept by the daemon),
    /// else `width`.
    pub fn column(&self, hooked: bool, hidden: bool, dragged: Option<u16>) -> Option<u16> {
        (self.enabled && hooked && !hidden).then_some(dragged.unwrap_or(self.width))
    }
}

/// The blank rows between spaces accepted by `sidebar_space_gap`.
pub const SIDEBAR_SPACE_GAP_RANGE: std::ops::RangeInclusive<u8> = 0..=3;

/// How the client tells the user that an agent needs them or finished.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NotifyMode {
    /// deck's own desktop notification (`terminal-notifier` on macOS, `notify-send` on
    /// Linux), which opens its panel when clicked; `Terminal` when neither is installed.
    #[default]
    System,
    /// OSC 9 to the outer terminal, a desktop notification in terminals that know it.
    Terminal,
    Bell,
    None,
}

impl NotifyMode {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "system" => Some(Self::System),
            // `osc9` is the old name of `terminal`.
            "terminal" | "osc9" => Some(Self::Terminal),
            "bell" => Some(Self::Bell),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// The resolved config. This is the wire form too: plain types that postcard encodes. The
/// TOML shapes that accept a string or an array, or a string or an integer, exist only
/// while loading (`apply`), where they are converted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub prefix: KeySpec,
    pub shell: Option<String>,
    pub shell_args: Vec<String>,
    pub scrollback_lines: usize,
    /// Whether the sidebar is shown (unless the window is too narrow).
    pub sidebar: bool,
    pub sidebar_width: u16,
    /// Whether each client starts with the sidebar collapsed to its narrow strip.
    pub sidebar_collapsed: bool,
    /// Blank rows between two spaces in the sidebar.
    pub sidebar_space_gap: u8,
    pub notify: NotifyMode,
    /// Reopen each terminal's agent on its conversation after a daemon restart.
    pub resume_agents: bool,
    /// Action name to its keys; every action of [`DEFAULT_BINDINGS`] is present.
    pub keys: BTreeMap<String, Vec<KeySpec>>,
    pub theme: Theme,
    pub agents: AgentsConfig,
    /// Blank gaps between the terminals of a panel and between the sidebar and them (two
    /// columns, one row between rows); off, terminals touch. Last, as `Config` travels in a
    /// positional payload.
    pub gaps: bool,
    /// Padding inside each terminal's block: two columns on either side, a row above and
    /// below its screen. After `gaps`, for the same reason.
    pub padding: bool,
    pub agent_sidebar: AgentSidebar,
}

/// How deck finds one agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Program names (the basename of the command as typed, or of the script an interpreter
    /// runs, without extension) that mean this agent.
    pub process: Vec<String>,
    /// The command a new panel for this agent runs: a program and arguments split on
    /// whitespace.
    pub command: String,
    /// The command that reopens a conversation; `{session_id}` is a whole argument.
    pub resume: String,
    /// The command that reopens the most recent conversation, for when no valid session id
    /// is known.
    pub resume_latest: String,
}

/// `[agents.<kind>]`: one table per agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentsConfig {
    pub claude: AgentConfig,
    pub opencode: AgentConfig,
    pub antigravity: AgentConfig,
}

impl AgentsConfig {
    pub fn get(&self, kind: AgentKind) -> &AgentConfig {
        match kind {
            AgentKind::Claude => &self.claude,
            AgentKind::OpenCode => &self.opencode,
            AgentKind::Antigravity => &self.antigravity,
        }
    }

    fn get_mut(&mut self, kind: AgentKind) -> &mut AgentConfig {
        match kind {
            AgentKind::Claude => &mut self.claude,
            AgentKind::OpenCode => &mut self.opencode,
            AgentKind::Antigravity => &mut self.antigravity,
        }
    }
}

impl Default for AgentsConfig {
    fn default() -> Self {
        let one = |name: &str, resume: &str, resume_latest: &str| AgentConfig {
            process: vec![name.to_string()],
            command: name.to_string(),
            resume: resume.to_string(),
            resume_latest: resume_latest.to_string(),
        };
        Self {
            claude: one(
                "claude",
                "claude --resume {session_id}",
                "claude --continue",
            ),
            opencode: one(
                "opencode",
                "opencode --session {session_id}",
                "opencode --continue",
            ),
            antigravity: AgentConfig {
                // The CLI is `agy`; the binary is also named `antigravity`.
                process: vec!["agy".to_string(), "antigravity".to_string()],
                command: "agy".to_string(),
                resume: "agy --conversation {session_id}".to_string(),
                resume_latest: "agy -c".to_string(),
            },
        }
    }
}

impl Default for Config {
    #[expect(
        clippy::expect_used,
        reason = "the built-in bindings and prefix are verified by the default config tests"
    )]
    fn default() -> Self {
        let keys = DEFAULT_BINDINGS
            .iter()
            .map(|a| {
                let specs = a
                    .keys
                    .iter()
                    .map(|k| KeySpec::parse(k).expect("default bindings are valid keys"))
                    .collect();
                (a.name.to_string(), specs)
            })
            .collect();
        Self {
            prefix: KeySpec::parse("M-Space").expect("valid default prefix"),
            shell: None,
            shell_args: vec!["-l".to_string()],
            scrollback_lines: 10_000,
            sidebar: true,
            sidebar_width: 28,
            sidebar_collapsed: false,
            sidebar_space_gap: 1,
            notify: NotifyMode::default(),
            resume_agents: true,
            keys,
            theme: Theme::default(),
            agents: AgentsConfig::default(),
            gaps: true,
            padding: true,
            agent_sidebar: AgentSidebar::default(),
        }
    }
}

/// A parsed config and the warnings found on the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedConfig {
    pub config: Config,
    pub warnings: Vec<String>,
}

/// Something wrong but harmless in the file; `key` is its full name, e.g. `keys.teleport`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub key: String,
    pub message: String,
}

impl Warning {
    pub(crate) fn unknown_key(key: &str) -> Self {
        Self {
            key: key.to_string(),
            message: format!("unknown config key `{key}`"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    #[error("config is not valid TOML: {0}")]
    Syntax(String),
    #[error("config key `{key}`: {message}")]
    Value { key: String, message: String },
}

fn bad(key: &str, message: impl Into<String>) -> ConfigError {
    ConfigError::Value {
        key: key.to_string(),
        message: message.into(),
    }
}

fn string(key: &str, value: &Value) -> Result<String, ConfigError> {
    value
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| bad(key, "expected a string"))
}

fn key_spec(key: &str, value: &Value) -> Result<KeySpec, ConfigError> {
    KeySpec::parse(&string(key, value)?).map_err(|e| bad(key, e.to_string()))
}

/// Everything found in a config table: the config and every error and warning.
#[derive(Debug)]
pub(crate) struct Loaded {
    pub config: Config,
    pub errors: Vec<ConfigError>,
    pub warnings: Vec<Warning>,
}

impl Config {
    /// Parses config text; every key is optional. The first error is returned.
    pub fn parse(text: &str) -> Result<ParsedConfig, ConfigError> {
        let table: toml::Table = text
            .parse()
            .map_err(|e: toml::de::Error| ConfigError::Syntax(e.to_string()))?;
        let loaded = load(&table);
        if let Some(error) = loaded.errors.into_iter().next() {
            return Err(error);
        }
        Ok(ParsedConfig {
            config: loaded.config,
            warnings: loaded.warnings.into_iter().map(|w| w.message).collect(),
        })
    }
}

/// Reads a whole config table, collecting every error instead of stopping at the first.
pub(crate) fn load(table: &toml::Table) -> Loaded {
    let mut config = Config::default();
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let mut explicit: Vec<String> = Vec::new();
    for (key, value) in table {
        if !TOP_LEVEL_KEYS.contains(&key.as_str()) {
            warnings.push(Warning::unknown_key(key));
            continue;
        }
        if let Err(e) = apply(
            &mut config,
            key,
            value,
            &mut explicit,
            &mut errors,
            &mut warnings,
        ) {
            errors.push(e);
        }
    }
    resolve_conflicts(&mut config, &explicit, &mut errors, &mut warnings);
    Loaded {
        config,
        errors,
        warnings,
    }
}

/// Reads one top-level key. Errors of single entries in `[keys]` go to `errors` so the
/// others are still read.
fn apply(
    config: &mut Config,
    key: &str,
    value: &Value,
    explicit: &mut Vec<String>,
    errors: &mut Vec<ConfigError>,
    warnings: &mut Vec<Warning>,
) -> Result<(), ConfigError> {
    match key {
        "prefix" => config.prefix = key_spec(key, value)?,
        "shell" => config.shell = Some(string(key, value)?),
        "shell_args" => {
            let items = value
                .as_array()
                .ok_or_else(|| bad(key, "expected an array of strings"))?;
            config.shell_args = items
                .iter()
                .map(|v| string(key, v))
                .collect::<Result<_, _>>()?;
        }
        "scrollback_lines" => {
            let n = value
                .as_integer()
                .ok_or_else(|| bad(key, "expected an integer"))?;
            config.scrollback_lines = usize::try_from(n)
                .map_err(|_| bad(key, format!("must not be negative, got {n}")))?;
        }
        "sidebar" => {
            config.sidebar = value
                .as_bool()
                .ok_or_else(|| bad(key, "expected true or false"))?;
        }
        "sidebar_collapsed" => {
            config.sidebar_collapsed = value
                .as_bool()
                .ok_or_else(|| bad(key, "expected true or false"))?;
        }
        "sidebar_width" => {
            let n = value
                .as_integer()
                .ok_or_else(|| bad(key, "expected an integer"))?;
            let (min, max) = (*SIDEBAR_WIDTH_RANGE.start(), *SIDEBAR_WIDTH_RANGE.end());
            config.sidebar_width = u16::try_from(n)
                .ok()
                .filter(|w| SIDEBAR_WIDTH_RANGE.contains(w))
                .ok_or_else(|| bad(key, format!("must be between {min} and {max}, got {n}")))?;
        }
        "sidebar_space_gap" => {
            let n = value
                .as_integer()
                .ok_or_else(|| bad(key, "expected an integer"))?;
            let (min, max) = (
                *SIDEBAR_SPACE_GAP_RANGE.start(),
                *SIDEBAR_SPACE_GAP_RANGE.end(),
            );
            config.sidebar_space_gap = u8::try_from(n)
                .ok()
                .filter(|g| SIDEBAR_SPACE_GAP_RANGE.contains(g))
                .ok_or_else(|| bad(key, format!("must be between {min} and {max}, got {n}")))?;
        }
        "gaps" => {
            config.gaps = value
                .as_bool()
                .ok_or_else(|| bad(key, "expected true or false"))?;
        }
        "padding" => {
            config.padding = value
                .as_bool()
                .ok_or_else(|| bad(key, "expected true or false"))?;
        }
        "notify" => {
            config.notify = value.as_str().and_then(NotifyMode::parse).ok_or_else(|| {
                bad(
                    key,
                    "expected \"system\", \"terminal\", \"bell\" or \"none\"",
                )
            })?;
        }
        "resume_agents" => {
            config.resume_agents = value
                .as_bool()
                .ok_or_else(|| bad(key, "expected true or false"))?;
        }
        "keys" => {
            let keys = value
                .as_table()
                .ok_or_else(|| bad(key, "expected a table"))?;
            for (action, value) in keys {
                let path = format!("keys.{action}");
                if !DEFAULT_BINDINGS.iter().any(|a| a.name == action) {
                    warnings.push(Warning {
                        key: path.clone(),
                        message: format!("unknown action `{path}`"),
                    });
                    continue;
                }
                let specs = match value {
                    Value::Array(items) => items
                        .iter()
                        .map(|v| key_spec(&path, v))
                        .collect::<Result<Vec<_>, _>>(),
                    single => key_spec(&path, single).map(|spec| vec![spec]),
                };
                match specs {
                    Ok(specs) => {
                        config.keys.insert(action.clone(), specs);
                        explicit.push(action.clone());
                    }
                    Err(e) => errors.push(e),
                }
            }
        }
        "theme" => {
            let theme = value
                .as_table()
                .ok_or_else(|| bad(key, "expected a table"))?;
            config.theme = Theme::parse(theme, warnings).map_err(|e| bad(&e.key, e.message))?;
        }
        "agents" => {
            let agents = value
                .as_table()
                .ok_or_else(|| bad(key, "expected a table"))?;
            for (name, value) in agents {
                // Codex was dropped (DECK-53): its section in an old config is ignored
                // without a warning, whatever it holds.
                if name == "codex" {
                    continue;
                }
                let path = format!("agents.{name}");
                let Some(kind) = AgentKind::parse(name) else {
                    warnings.push(Warning::unknown_key(&path));
                    continue;
                };
                let table = value
                    .as_table()
                    .ok_or_else(|| bad(&path, "expected a table"))?;
                for (field, value) in table {
                    let path = format!("{path}.{field}");
                    let agent = config.agents.get_mut(kind);
                    match field.as_str() {
                        "process" => {
                            let items = value
                                .as_array()
                                .ok_or_else(|| bad(&path, "expected an array of strings"))?;
                            agent.process = items
                                .iter()
                                .map(|v| string(&path, v))
                                .collect::<Result<_, _>>()?;
                        }
                        "command" => {
                            let command = string(&path, value)?;
                            check_command(&command).map_err(|e| bad(&path, e))?;
                            agent.command = command;
                        }
                        "resume" | "resume_latest" => {
                            let template = string(&path, value)?;
                            check_template(&template, field == "resume")
                                .map_err(|e| bad(&path, e))?;
                            if field == "resume" {
                                agent.resume = template;
                            } else {
                                agent.resume_latest = template;
                            }
                        }
                        _ => warnings.push(Warning::unknown_key(&path)),
                    }
                }
            }
        }
        "agent_sidebar" => {
            let table = value
                .as_table()
                .ok_or_else(|| bad(key, "expected a table"))?;
            for (field, value) in table {
                let path = format!("{key}.{field}");
                let flag = || {
                    value
                        .as_bool()
                        .ok_or_else(|| bad(&path, "expected true or false"))
                };
                match field.as_str() {
                    "enabled" => config.agent_sidebar.enabled = flag()?,
                    "usage" => config.agent_sidebar.usage = flag()?,
                    "width" => {
                        let n = value
                            .as_integer()
                            .ok_or_else(|| bad(&path, "expected an integer"))?;
                        let (min, max) = (
                            *AGENT_SIDEBAR_WIDTH_RANGE.start(),
                            *AGENT_SIDEBAR_WIDTH_RANGE.end(),
                        );
                        let width =
                            u16::try_from(n.clamp(i64::from(min), i64::from(max))).unwrap_or(min);
                        if i64::from(width) != n {
                            warnings.push(Warning {
                                key: path.clone(),
                                message: format!(
                                    "`{path}` must be between {min} and {max}, got {n}; using {width}"
                                ),
                            });
                        }
                        config.agent_sidebar.width = width;
                    }
                    _ => warnings.push(Warning::unknown_key(&path)),
                }
            }
        }
        _ => unreachable!("key checked against TOP_LEVEL_KEYS"),
    }
    Ok(())
}

/// Checks an agent's `command`: a template without placeholders whose program, when it has
/// a `/`, is an absolute path.
fn check_command(command: &str) -> Result<(), String> {
    check_template(command, false)?;
    match command.split_whitespace().next() {
        Some(program) if program.contains('/') && !program.starts_with('/') => {
            Err("a program with a `/` must be an absolute path".to_string())
        }
        _ => Ok(()),
    }
}

/// Makes every key belong to one action. A key the user set wins over the default keys of
/// the other actions, with a warning; a key the user set for two actions is an error.
fn resolve_conflicts(
    config: &mut Config,
    explicit: &[String],
    errors: &mut Vec<ConfigError>,
    warnings: &mut Vec<Warning>,
) {
    let mut explicit: Vec<&String> = explicit.iter().collect();
    explicit.sort();
    explicit.dedup();
    for (i, first) in explicit.iter().enumerate() {
        let Some(first_specs) = config.keys.get(*first) else {
            continue;
        };
        for second in explicit.iter().skip(i + 1) {
            let Some(second_specs) = config.keys.get(*second) else {
                continue;
            };
            for spec in first_specs {
                if second_specs.iter().any(|k| k.matches(&spec.to_event())) {
                    errors.push(bad(
                        &format!("keys.{second}"),
                        format!("key \"{spec}\" is bound to both {first} and {second}"),
                    ));
                }
            }
        }
    }
    for winner in &explicit {
        let Some(specs) = config.keys.get(*winner).cloned() else {
            continue;
        };
        for (other, list) in &mut config.keys {
            if explicit.contains(&other) {
                continue;
            }
            for spec in &specs {
                let before = list.len();
                list.retain(|k| !k.matches(&spec.to_event()));
                if list.len() != before {
                    warnings.push(Warning {
                        key: format!("keys.{winner}"),
                        message: format!("key \"{spec}\" of {winner} replaces {other}'s"),
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(s: &str) -> KeySpec {
        KeySpec::parse(s).unwrap()
    }

    #[test]
    fn defaults() {
        let c = Config::default();
        assert_eq!(c.prefix, spec("M-Space"));
        assert_eq!(c.shell, None);
        assert_eq!(c.shell_args, ["-l"]);
        assert_eq!(c.scrollback_lines, 10_000);
        assert!(c.sidebar);
        assert_eq!(c.sidebar_width, 28);
        assert_eq!(c.sidebar_space_gap, 1);
        assert_eq!(c.keys["detach"], [spec("d")]);
        assert_eq!(c.keys["scroll"], [spec("v")]);
        let parsed = Config::parse("").unwrap();
        assert_eq!(parsed.config, c);
        assert!(parsed.warnings.is_empty());
    }

    /// Whether `default.toml` has `name` set, as a table, or as a `# name = ...` example.
    /// `table` is the dotted name of the table the key lives in ("" at the top level); an
    /// example line only counts inside that table's section of the file.
    fn documented(parsed: &toml::Table, table: &str, name: &str) -> bool {
        let mut section = String::new();
        parsed.contains_key(name)
            || DEFAULT_CONFIG_TOML.lines().any(|l| {
                if let Some(header) = l.strip_prefix('[') {
                    section = header.trim_end_matches(']').to_string();
                }
                section == table && l.starts_with(&format!("# {name} ="))
            })
    }

    /// Every key of `value` (a serialized default) must be documented in `parsed`.
    fn assert_documented(prefix: &str, value: &toml::Table, parsed: &toml::Table) {
        for (key, inner) in value {
            let path = format!("{prefix}{key}");
            let table = prefix.trim_end_matches('.');
            assert!(
                documented(parsed, table, key),
                "{path} missing from default.toml"
            );
            // Descend only into tables the file also has as tables (`keys`, `theme`).
            if let (Some(inner), Some(Value::Table(documented))) =
                (inner.as_table(), parsed.get(key))
            {
                assert_documented(&format!("{path}."), inner, documented);
            }
        }
    }

    #[test]
    fn default_toml_matches_defaults() {
        let parsed = Config::parse(DEFAULT_CONFIG_TOML).unwrap();
        assert!(parsed.warnings.is_empty(), "{:?}", parsed.warnings);
        assert_eq!(parsed.config, Config::default());

        let table: toml::Table = DEFAULT_CONFIG_TOML.parse().unwrap();
        // Every key of the defaults, serialized, and the keys that have no default value.
        let mut defaults = Value::try_from(Config::default()).unwrap();
        // Not a key: it records whether `muted` is set.
        defaults["theme"]
            .as_table_mut()
            .unwrap()
            .remove("muted_set")
            .unwrap();
        assert_documented("", defaults.as_table().unwrap(), &table);
        for key in TOP_LEVEL_KEYS {
            assert!(
                documented(&table, "", key),
                "{key} missing from default.toml"
            );
        }
        let keys = table["keys"].as_table().unwrap();
        for action in DEFAULT_BINDINGS {
            assert!(
                keys.contains_key(action.name),
                "{} missing from default.toml",
                action.name
            );
        }
        let theme = table["theme"].as_table().unwrap();
        for role in crate::theme::ROLES {
            // `muted` is an example only: set, it would replace the filled look's grey.
            if role == "muted" {
                assert!(!theme.contains_key(role), "theme.muted must stay unset");
                assert!(documented(&table, "theme", role), "theme.muted missing");
            } else {
                assert!(theme.contains_key(role), "theme.{role} missing");
            }
        }
        assert!(theme.contains_key("border_style"));
        assert!(theme.contains_key("look"));
        for shade in ["panel", "element", "selected"] {
            assert!(!theme.contains_key(shade), "theme.{shade} must stay unset");
            assert!(documented(&table, "theme", shade), "theme.{shade} missing");
        }
        for removed in [
            "icons",
            "icon_images",
            "glyphs",
            "icon_glyphs",
            "icon_colors",
        ] {
            assert!(!theme.contains_key(removed), "theme.{removed} is removed");
        }
    }

    #[test]
    fn notify_defaults_to_system_and_takes_its_values() {
        assert_eq!(Config::default().notify, NotifyMode::System);
        for (text, mode) in [
            ("system", NotifyMode::System),
            ("terminal", NotifyMode::Terminal),
            // The old name of `terminal`.
            ("osc9", NotifyMode::Terminal),
            ("bell", NotifyMode::Bell),
            ("none", NotifyMode::None),
        ] {
            let p = Config::parse(&format!("notify = \"{text}\"")).unwrap();
            assert_eq!(p.config.notify, mode);
        }
        for text in ["notify = \"toast\"", "notify = true"] {
            let err = Config::parse(text).unwrap_err();
            assert!(err.to_string().contains("`notify`"), "{err}");
        }
    }

    #[test]
    fn agent_commands_are_checked() {
        let p = Config::parse(
            "[agents.claude]\ncommand = \"claude --model fast\"\n[agents.opencode]\ncommand = \"/opt/bin/opencode\"",
        )
        .unwrap();
        assert_eq!(p.config.agents.claude.command, "claude --model fast");
        assert_eq!(p.config.agents.opencode.command, "/opt/bin/opencode");
        for text in [
            "[agents.claude]\ncommand = \"claude $HOME\"",
            "[agents.claude]\ncommand = \"claude 'x'\"",
            "[agents.claude]\ncommand = \"claude \\\\x\"",
            "[agents.claude]\ncommand = \"\"",
            "[agents.claude]\ncommand = \"  \"",
            "[agents.claude]\ncommand = \"claude {session_id}\"",
            "[agents.claude]\ncommand = \"bin/claude\"",
            "[agents.claude]\ncommand = \"./claude\"",
            "[agents.claude]\ncommand = 1",
        ] {
            match Config::parse(text) {
                Err(ConfigError::Value { key, .. }) => {
                    assert_eq!(key, "agents.claude.command", "{text}");
                }
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn resume_templates_and_the_switch_default_and_can_be_set() {
        let c = Config::default();
        assert!(c.resume_agents);
        assert_eq!(c.agents.claude.command, "claude");
        assert_eq!(c.agents.opencode.command, "opencode");
        assert_eq!(c.agents.claude.resume, "claude --resume {session_id}");
        assert_eq!(c.agents.opencode.resume_latest, "opencode --continue");
        let p = Config::parse(
            "resume_agents = false\n[agents.claude]\nresume = \"cc -r {session_id}\"\nresume_latest = \"cc -c\"",
        )
        .unwrap();
        assert!(!p.config.resume_agents);
        assert_eq!(p.config.agents.claude.resume, "cc -r {session_id}");
        assert_eq!(p.config.agents.claude.resume_latest, "cc -c");
        assert_eq!(p.config.agents.opencode, c.agents.opencode);
        for (text, key) in [
            (
                "[agents.claude]\nresume = \"claude 'x'\"",
                "agents.claude.resume",
            ),
            (
                "[agents.opencode]\nresume = \"opencode $HOME\"",
                "agents.opencode.resume",
            ),
            ("[agents.opencode]\nresume = \"\"", "agents.opencode.resume"),
            (
                "[agents.opencode]\nresume_latest = \"oc \\\\x\"",
                "agents.opencode.resume_latest",
            ),
            (
                "[agents.opencode]\nresume_latest = \"oc {session_id}\"",
                "agents.opencode.resume_latest",
            ),
            ("[agents.claude]\nresume = 1", "agents.claude.resume"),
            ("resume_agents = \"yes\"", "resume_agents"),
        ] {
            match Config::parse(text) {
                Err(ConfigError::Value { key: k, .. }) => assert_eq!(k, key, "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn the_agent_process_lists_default_and_can_be_set() {
        let c = Config::default();
        assert_eq!(c.agents.claude.process, ["claude"]);
        assert_eq!(c.agents.opencode.process, ["opencode"]);
        let p = Config::parse(
            "[agents.claude]\nprocess = [\"claude\", \"cc\"]\n[agents.vim]\nx = 1\n[agents.opencode]\nrun = 1",
        )
        .unwrap();
        assert_eq!(p.config.agents.claude.process, ["claude", "cc"]);
        assert_eq!(p.config.agents.opencode.process, ["opencode"]);
        assert_eq!(p.warnings.len(), 2, "{:?}", p.warnings);
        for text in [
            "agents = 1",
            "[agents]\nclaude = 1",
            "[agents.claude]\nprocess = \"x\"",
            "[agents.claude]\nprocess = [1]",
        ] {
            assert!(Config::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn antigravity_defaults_and_a_partial_section() {
        let want = AgentConfig {
            process: vec!["agy".into(), "antigravity".into()],
            command: "agy".into(),
            resume: "agy --conversation {session_id}".into(),
            resume_latest: "agy -c".into(),
        };
        let mut c = Config::default();
        assert_eq!(c.agents.antigravity, want);
        assert_eq!(c.agents.get(AgentKind::Antigravity), &want);
        // `get_mut` is the one the loader uses: it returns the same section.
        c.agents.get_mut(AgentKind::Antigravity).command = "/opt/bin/agy".into();
        assert_eq!(c.agents.get(AgentKind::Antigravity).command, "/opt/bin/agy");

        // A user's section overrides each field it names and keeps the other defaults.
        let p = Config::parse("[agents.antigravity]\ncommand = \"/opt/bin/agy\"").unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert_eq!(p.config.agents.antigravity.command, "/opt/bin/agy");
        assert_eq!(p.config.agents.antigravity.process, want.process);
        assert_eq!(p.config.agents.antigravity.resume, want.resume);
        assert_eq!(
            p.config.agents.antigravity.resume_latest,
            want.resume_latest
        );
    }

    #[test]
    fn an_old_codex_section_is_ignored_silently() {
        let p = Config::parse(
            "[agents.codex]\nprocess = [\"codex\"]\ncommand = \"codex $HOME\"\nresume = 1\nrun = 1",
        )
        .unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert_eq!(p.config.agents, AgentsConfig::default());
    }

    #[test]
    fn parses_values() {
        let p = Config::parse(
            r#"
            prefix = "C-a"
            shell = "/bin/zsh"
            shell_args = []
            scrollback_lines = 5
            [keys]
            detach = "q"
            scroll = ["F5", "z"]
            "#,
        )
        .unwrap();
        assert!(p.warnings.is_empty());
        assert_eq!(p.config.prefix, spec("C-a"));
        assert_eq!(p.config.shell.as_deref(), Some("/bin/zsh"));
        assert!(p.config.shell_args.is_empty());
        assert_eq!(p.config.scrollback_lines, 5);
        assert_eq!(p.config.keys["detach"], [spec("q")]);
        assert_eq!(p.config.keys["scroll"], [spec("F5"), spec("z")]);
    }

    #[test]
    fn unknown_names_warn() {
        let p = Config::parse("colour = 1\n[keys]\nteleport = \"t\"\ndetach = \"w\"").unwrap();
        assert_eq!(p.warnings.len(), 2, "{:?}", p.warnings);
        assert!(p.warnings.iter().any(|w| w.contains("colour")));
        assert!(p.warnings.iter().any(|w| w.contains("keys.teleport")));
        assert_eq!(p.config.keys["detach"], [spec("w")]);
        assert!(!p.config.keys.contains_key("teleport"));
    }

    #[test]
    fn bad_values_name_the_key() {
        for (text, key) in [
            ("scrollback_lines = -1", "scrollback_lines"),
            ("scrollback_lines = \"x\"", "scrollback_lines"),
            ("prefix = \"C-\"", "prefix"),
            ("prefix = 3", "prefix"),
            ("shell = 1", "shell"),
            ("shell_args = [1]", "shell_args"),
            ("shell_args = \"-l\"", "shell_args"),
            ("[keys]\ndetach = \"X-a\"", "keys.detach"),
            ("[keys]\ndetach = [\"d\", 2]", "keys.detach"),
            ("keys = 1", "keys"),
            ("sidebar = 1", "sidebar"),
            ("sidebar_collapsed = 1", "sidebar_collapsed"),
            ("sidebar_width = 19", "sidebar_width"),
            ("sidebar_width = 61", "sidebar_width"),
            ("sidebar_width = -3", "sidebar_width"),
            ("sidebar_width = \"x\"", "sidebar_width"),
            ("sidebar_space_gap = -1", "sidebar_space_gap"),
            ("sidebar_space_gap = 4", "sidebar_space_gap"),
            ("sidebar_space_gap = \"x\"", "sidebar_space_gap"),
            ("theme = 1", "theme"),
            ("[theme]\naccent = \"purple\"", "theme.accent"),
        ] {
            let err = Config::parse(text).unwrap_err();
            match &err {
                ConfigError::Value { key: k, .. } => assert_eq!(k, key, "{text}"),
                other => panic!("{text}: {other:?}"),
            }
            assert!(err.to_string().contains(&format!("`{key}`")), "{err}");
        }
        assert!(matches!(
            Config::parse("prefix = "),
            Err(ConfigError::Syntax(_))
        ));
    }

    #[test]
    fn the_agent_sidebar_loads_with_its_defaults() {
        let defaults = AgentSidebar {
            enabled: true,
            width: 40,
            usage: true,
        };
        assert_eq!(Config::default().agent_sidebar, defaults);
        for text in ["", "[agent_sidebar]"] {
            let p = Config::parse(text).unwrap();
            assert!(p.warnings.is_empty());
            assert_eq!(p.config.agent_sidebar, defaults);
        }
        let p =
            Config::parse("[agent_sidebar]\nenabled = false\nwidth = 56\nusage = false").unwrap();
        assert!(p.warnings.is_empty());
        assert_eq!(
            p.config.agent_sidebar,
            AgentSidebar {
                enabled: false,
                width: 56,
                usage: false,
            }
        );
        // One key keeps the others.
        let p = Config::parse("[agent_sidebar]\nusage = false").unwrap();
        assert_eq!(
            p.config.agent_sidebar,
            AgentSidebar {
                usage: false,
                ..defaults
            }
        );
    }

    #[test]
    fn the_agent_sidebar_width_is_clamped_with_a_warning() {
        for (n, width) in [(24, 24), (80, 80), (40, 40)] {
            let p = Config::parse(&format!("[agent_sidebar]\nwidth = {n}")).unwrap();
            assert!(p.warnings.is_empty(), "{n}");
            assert_eq!(p.config.agent_sidebar.width, width);
        }
        for (n, width) in [(23, 24), (0, 24), (-5, 24), (81, 80), (100_000, 80)] {
            let p = Config::parse(&format!("[agent_sidebar]\nwidth = {n}")).unwrap();
            assert_eq!(p.config.agent_sidebar.width, width, "{n}");
            assert_eq!(p.warnings.len(), 1, "{n}");
            let warning = &p.warnings[0];
            assert!(warning.contains("`agent_sidebar.width`"), "{warning}");
            assert!(warning.contains(&format!("got {n}")), "{warning}");
        }
    }

    #[test]
    fn bad_agent_sidebar_values_name_their_key() {
        for (text, key) in [
            ("agent_sidebar = true", "agent_sidebar"),
            ("[agent_sidebar]\nenabled = 1", "agent_sidebar.enabled"),
            ("[agent_sidebar]\nusage = \"no\"", "agent_sidebar.usage"),
            ("[agent_sidebar]\nwidth = \"wide\"", "agent_sidebar.width"),
            ("[agent_sidebar]\nwidth = 40.5", "agent_sidebar.width"),
        ] {
            match Config::parse(text) {
                Err(ConfigError::Value { key: found, .. }) => assert_eq!(found, key, "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
        let p = Config::parse("[agent_sidebar]\ncolour = \"red\"").unwrap();
        assert_eq!(p.warnings, ["unknown config key `agent_sidebar.colour`"]);
        assert_eq!(p.config.agent_sidebar, AgentSidebar::default());
    }

    #[test]
    fn the_sidebar_space_gap_takes_0_to_3() {
        for n in 0..=3u8 {
            let p = Config::parse(&format!("sidebar_space_gap = {n}")).unwrap();
            assert!(p.warnings.is_empty());
            assert_eq!(p.config.sidebar_space_gap, n);
        }
    }

    #[test]
    fn gaps_default_to_true_and_parse_and_refuse_a_non_boolean() {
        assert!(Config::default().gaps);
        let p = Config::parse("gaps = false").unwrap();
        assert!(p.warnings.is_empty());
        assert!(!p.config.gaps);
        assert!(Config::parse("gaps = true").unwrap().config.gaps);
        for text in ["gaps = 1", "gaps = \"no\"", "gaps = [true]"] {
            let err = Config::parse(text).unwrap_err();
            assert!(
                matches!(&err, ConfigError::Value { key, .. } if key == "gaps"),
                "{text}: {err:?}"
            );
            assert!(err.to_string().contains("`gaps`"), "{err}");
        }
    }

    #[test]
    fn padding_defaults_to_true_and_parses_and_refuses_a_non_boolean() {
        assert!(Config::default().padding);
        let p = Config::parse("padding = false").unwrap();
        assert!(p.warnings.is_empty());
        assert!(!p.config.padding);
        assert!(p.config.gaps, "the gaps are a setting of their own");
        assert!(Config::parse("padding = true").unwrap().config.padding);
        for text in ["padding = 2", "padding = \"yes\"", "padding = [false]"] {
            let err = Config::parse(text).unwrap_err();
            assert!(
                matches!(&err, ConfigError::Value { key, .. } if key == "padding"),
                "{text}: {err:?}"
            );
            assert!(err.to_string().contains("`padding`"), "{err}");
        }
    }

    #[test]
    fn sidebar_collapsed_defaults_to_false_and_parses() {
        assert!(!Config::default().sidebar_collapsed);
        let p = Config::parse("sidebar_collapsed = true").unwrap();
        assert!(p.warnings.is_empty());
        assert!(p.config.sidebar_collapsed);
        let p = Config::parse("[keys]\ncollapse_sidebar = \"B\"").unwrap();
        assert_eq!(p.config.keys["collapse_sidebar"], [spec("B")]);
    }

    #[test]
    fn the_sidebar_keys_and_the_binding_table() {
        let p = Config::parse("sidebar = false\nsidebar_width = 60\n[keys]\nnew_panel = \"T\"")
            .unwrap();
        assert!(p.warnings.is_empty());
        assert!(!p.config.sidebar);
        assert_eq!(p.config.sidebar_width, 60);
        assert_eq!(p.config.keys["new_panel"], [spec("T")]);
        assert_eq!(
            Config::parse("sidebar_width = 20")
                .unwrap()
                .config
                .sidebar_width,
            20
        );

        let c = Config::default();
        for (action, key) in [
            ("new_panel", "c"),
            ("next_panel", "n"),
            ("prev_panel", "p"),
            ("panel_1", "1"),
            ("panel_9", "9"),
            ("rename_panel", "r"),
            ("close_panel", "X"),
            ("new_space", "o"),
            ("new_menu", "s"),
            ("sessions", "S"),
            ("restore", "u"),
            ("scroll", "v"),
            ("rename_space", "R"),
            ("toggle_sidebar", "b"),
            ("collapse_sidebar", "B"),
            ("focus_sidebar", "Tab"),
            ("next_attention", "a"),
            ("toggle_agent_sidebar", "i"),
            ("help", "?"),
        ] {
            assert_eq!(c.keys[action], [spec(key)], "{action}");
        }
        let agent = DEFAULT_BINDINGS
            .iter()
            .find(|d| d.name == "toggle_agent_sidebar")
            .unwrap();
        assert_eq!(agent.group, HelpGroup::Panels);
        assert_eq!(
            agent.help,
            "Show or hide the agent column of the focused terminal"
        );
        assert!(c.keys["rename_session"].is_empty());
        assert!(c.keys["close_space"].is_empty());
        // No key is bound twice.
        let mut seen: Vec<&KeySpec> = Vec::new();
        for (action, keys) in &c.keys {
            for key in keys {
                assert!(!seen.contains(&key), "{action}: {key:?} bound twice");
                seen.push(key);
            }
        }
        let def = DEFAULT_BINDINGS
            .iter()
            .find(|d| d.name == "collapse_sidebar")
            .unwrap();
        assert_eq!(def.group, HelpGroup::Sidebar);
        assert_eq!(def.help, "Collapse or expand the sidebar");
        for def in DEFAULT_BINDINGS {
            assert!(!def.help.is_empty(), "{} has no help text", def.name);
        }
    }

    #[test]
    fn every_action_has_a_group_and_a_help_text_that_reads_as_a_command() {
        for def in DEFAULT_BINDINGS {
            assert!(HelpGroup::ALL.contains(&def.group), "{}", def.name);
            assert!(!def.help.trim().is_empty(), "{} has no help text", def.name);
            assert!(
                !def.help.starts_with("This"),
                "{}: {:?}",
                def.name,
                def.help
            );
            // The same text is the action's comment in default.toml.
            let line = DEFAULT_CONFIG_TOML
                .lines()
                .find(|l| l.starts_with(&format!("{} = ", def.name)))
                .unwrap();
            assert!(line.ends_with(&format!("# {}", def.help)), "{line}");
        }
        let help = |name: &str| {
            DEFAULT_BINDINGS
                .iter()
                .find(|d| d.name == name)
                .unwrap()
                .help
        };
        assert_eq!(help("help"), "Show the commands");
        assert_eq!(help("new_menu"), "New session: terminal or agent");
        assert_eq!(help("sessions"), "Switch, create or kill sessions");
        assert_eq!(help("restore"), "Resume an agent session");
        assert_eq!(help("new_space"), "Open a folder as a new space");
        assert_eq!(help("scroll"), "View the history");
    }

    #[test]
    fn old_keys_come_back_through_keys() {
        // Unbound by default: setting the old key warns about nothing.
        let p = Config::parse("[keys]\nrename_session = \"$\"\nclose_space = \"Q\"").unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        assert_eq!(p.config.keys["rename_session"], [spec("$")]);
        assert_eq!(p.config.keys["close_space"], [spec("Q")]);
        // An old key that is another action's default now takes it, with the warning.
        let p = Config::parse("[keys]\nsessions = \"s\"").unwrap();
        assert_eq!(p.config.keys["sessions"], [spec("s")]);
        assert!(p.config.keys["new_menu"].is_empty());
        assert_eq!(p.warnings, ["key \"s\" of sessions replaces new_menu's"]);
        let p = Config::parse("[keys]\nrestore = \"R\"\nscroll = \"[\"").unwrap();
        assert_eq!(p.config.keys["restore"], [spec("R")]);
        assert_eq!(p.config.keys["scroll"], [spec("[")]);
        assert!(p.config.keys["rename_space"].is_empty());
        assert_eq!(p.warnings, ["key \"R\" of restore replaces rename_space's"]);
    }

    #[test]
    fn new_menu_defaults_to_s_in_the_projects_group_and_can_be_overridden() {
        let def = DEFAULT_BINDINGS
            .iter()
            .find(|d| d.name == "new_menu")
            .unwrap();
        assert_eq!(def.group, HelpGroup::Projects);
        assert_eq!(Config::default().keys["new_menu"], [spec("s")]);
        let p = Config::parse("[keys]\nnew_menu = \"M\"").unwrap();
        assert_eq!(p.config.keys["new_menu"], [spec("M")]);
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn restore_defaults_to_u_in_the_session_group_and_can_be_overridden() {
        let def = DEFAULT_BINDINGS
            .iter()
            .find(|d| d.name == "restore")
            .unwrap();
        assert_eq!(def.group, HelpGroup::Session);
        assert_eq!(Config::default().keys["restore"], [spec("u")]);
        let p = Config::parse("[keys]\nrestore = \"Z\"").unwrap();
        assert_eq!(p.config.keys["restore"], [spec("Z")]);
        assert!(p.warnings.is_empty());
    }

    #[test]
    fn an_explicit_key_replaces_the_default_of_another_action() {
        let p = Config::parse("[keys]\ntoggle_sidebar = \"c\"\ndetach = \"X\"").unwrap();
        assert_eq!(p.config.keys["toggle_sidebar"], [spec("c")]);
        assert!(p.config.keys["new_panel"].is_empty());
        assert_eq!(p.config.keys["detach"], [spec("X")]);
        assert!(p.config.keys["close_panel"].is_empty());
        assert!(
            p.warnings
                .contains(&"key \"c\" of toggle_sidebar replaces new_panel's".to_string())
        );
        assert!(
            p.warnings
                .contains(&"key \"X\" of detach replaces close_panel's".to_string())
        );
        assert_eq!(p.warnings.len(), 2);
    }

    #[test]
    fn two_explicit_settings_on_one_key_are_an_error_naming_both() {
        let err = Config::parse("[keys]\nscroll = \"z\"\ndetach = \"z\"").unwrap_err();
        let text = err.to_string();
        assert!(
            text.contains("detach") && text.contains("scroll") && text.contains("\"z\""),
            "{text}"
        );
        assert!(matches!(err, ConfigError::Value { ref key, .. } if key == "keys.scroll"));
        // The defaults alone never conflict.
        assert!(Config::parse("").unwrap().warnings.is_empty());
    }

    #[test]
    fn a_user_key_taking_a_default_warns_and_wins() {
        let p = Config::parse("[keys]\ndetach = \"n\"").unwrap();
        assert_eq!(p.config.keys["detach"], [spec("n")]);
        assert!(p.config.keys["next_panel"].is_empty());
        assert_eq!(p.warnings, ["key \"n\" of detach replaces next_panel's"]);
        // Both set: the user's own choice for next_panel is not taken away.
        let err = Config::parse("[keys]\ndetach = \"n\"\nnext_panel = \"n\"").unwrap_err();
        assert!(err.to_string().contains("detach") && err.to_string().contains("next_panel"));
        // Unbinding.
        let p = Config::parse("[keys]\ndetach = []").unwrap();
        assert!(p.config.keys["detach"].is_empty() && p.warnings.is_empty());
    }

    #[test]
    fn the_raw_shapes_load_and_the_resolved_config_round_trips_through_postcard() {
        let one = Config::parse("[keys]\ndetach = \"d\"\n[theme]\naccent = 4").unwrap();
        let many =
            Config::parse("[keys]\ndetach = [\"d\", \"q\"]\n[theme]\naccent = \"blue\"").unwrap();
        assert_eq!(one.config.keys["detach"], [spec("d")]);
        assert_eq!(many.config.keys["detach"], [spec("d"), spec("q")]);
        assert_eq!(one.config.theme.accent, many.config.theme.accent);
        for config in [Config::default(), one.config, many.config] {
            let bytes = postcard::to_stdvec(&config).unwrap();
            assert_eq!(postcard::from_bytes::<Config>(&bytes).unwrap(), config);
        }
        let themed = Config::parse(
            "shell = \"/bin/zsh\"\n[theme]\naccent = \"#cba6f7\"\nborder_style = \"plain\"",
        )
        .unwrap()
        .config;
        let bytes = postcard::to_stdvec(&themed).unwrap();
        assert_eq!(postcard::from_bytes::<Config>(&bytes).unwrap(), themed);
    }
}
