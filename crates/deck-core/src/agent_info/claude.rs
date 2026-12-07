//! Claude Code's sources for the agent column: what its hooks' payloads, the tail of its
//! transcript and a subagent's own files give, the short form of a model id, and the text of
//! its own `/usage` command.
//!
//! The hook fields are the documented ones (<https://code.claude.com/docs/en/hooks>, read on
//! 6 Dec 2026). The transcript's lines, a subagent's `.meta.json` and the `/usage` text are
//! Claude Code's own formats and are not documented: every field is optional, and anything
//! unexpected gives nothing.

use serde_json::Value;

use super::{
    Change, Context, DEPTH_MAX, METERS_MAX, Meter, NAME_MAX, Provider, RESET_TEXT_MAX,
    SUBAGENT_ID_MAX, SUBAGENT_TEXT_MAX, Subagent, SubagentStatus, TITLE_MAX, Update, clean,
};

/// The provider of every Claude Code session.
pub const CLAUDE_PROVIDER: &str = "Anthropic";
/// The longest model name kept of a `Current week (<name>)` usage line, in characters.
pub const USAGE_NAME_MAX: usize = 12;
/// The model Claude Code names in an entry it wrote itself (an API error, an interruption),
/// with no tokens: such an entry says nothing about the context.
const SYNTHETIC_MODEL: &str = "<synthetic>";
/// What a turn's `message.usage` counts toward the context.
const USAGE_FIELDS: [&str; 4] = [
    "input_tokens",
    "cache_creation_input_tokens",
    "cache_read_input_tokens",
    "output_tokens",
];

/// What the last assistant entry of a Claude Code transcript gives.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaudeTurn {
    /// The tokens of the turn: its input, cached or not, and its output.
    pub used: Option<u64>,
    /// The model id that answered.
    pub model: Option<String>,
}

/// The model a subagent's `.meta.json` names when it has none of its own.
const INHERITED_MODEL: &str = "inherit";

/// What a subagent's own files give `SubagentStart` and `SubagentStop`: its `.meta.json` and
/// the last assistant entry of its transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClaudeSubagent {
    /// The meta's `description`: what the subagent was asked to do, in a few words.
    pub title: Option<String>,
    /// The meta's `agentType`.
    pub agent: Option<String>,
    /// The meta's `model`, which can be an alias.
    pub model: Option<String>,
    /// The meta's `effort`.
    pub effort: Option<String>,
    /// How deep the subagent is, from the meta's `spawnDepth`: 0 for one the main session
    /// started, 1 for one a subagent started; at most [`DEPTH_MAX`].
    pub depth: Option<u8>,
    /// The last assistant entry of the subagent's transcript.
    pub turn: Option<ClaudeTurn>,
}

/// A text field that is not blank.
fn text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Whether a hook payload is a subagent's (`agent_id`), not the main session's.
fn is_subagent(payload: &Value) -> bool {
    text(payload.get("agent_id")).is_some()
}

/// Whether `deck agent-event` reads the transcript for this event: `SessionStart`,
/// `PostToolUse` and `Stop` of the main session.
pub fn claude_reads_transcript(event: &str, payload: &Value) -> bool {
    matches!(event, "SessionStart" | "PostToolUse" | "Stop") && !is_subagent(payload)
}

/// The last assistant entry of a transcript's `tail` that is outside a sidechain and has a
/// `message.usage`. Only complete lines are read: what follows the last newline is a line
/// still being written, and unless the tail is the file `from_start`, what precedes the
/// first newline is the end of a line that began before the tail.
pub fn claude_last_turn(tail: &[u8], from_start: bool) -> Option<ClaudeTurn> {
    last_turn(tail, from_start, false)
}

/// The last assistant entry with a `message.usage` of the `tail` of a subagent's own
/// transcript, where every entry is the subagent's (Claude Code marks them as a sidechain).
/// The same lines are read as by [`claude_last_turn`].
pub fn claude_subagent_turn(tail: &[u8], from_start: bool) -> Option<ClaudeTurn> {
    last_turn(tail, from_start, true)
}

fn last_turn(tail: &[u8], from_start: bool, sidechain: bool) -> Option<ClaudeTurn> {
    let end = tail.iter().rposition(|b| *b == b'\n')?;
    let mut lines = tail.get(..end)?;
    if !from_start {
        let first = lines.iter().position(|b| *b == b'\n')?;
        lines = lines.get(first + 1..)?;
    }
    lines
        .rsplit(|b| *b == b'\n')
        .find_map(|line| turn_of(line, sidechain))
}

/// One transcript line, when it is such an entry; a sidechain's only when `sidechain`.
fn turn_of(line: &[u8], sidechain: bool) -> Option<ClaudeTurn> {
    let doc: Value = serde_json::from_slice(line).ok()?;
    if doc.get("type").and_then(Value::as_str) != Some("assistant")
        || (!sidechain && doc.get("isSidechain").and_then(Value::as_bool) == Some(true))
    {
        return None;
    }
    let message = doc.get("message")?;
    let usage = message.get("usage").filter(|u| u.is_object())?;
    let model = text(message.get("model"));
    if model == Some(SYNTHETIC_MODEL) {
        return None;
    }
    Some(ClaudeTurn {
        used: used_tokens(usage),
        model: model.map(str::to_string),
    })
}

/// The sum of a usage's token counts; `None` when one is of another type or none is there.
fn used_tokens(usage: &Value) -> Option<u64> {
    let mut total = 0u64;
    let mut any = false;
    for field in USAGE_FIELDS {
        match usage.get(field) {
            None | Some(Value::Null) => {}
            Some(count) => {
                total = total.checked_add(count.as_u64()?)?;
                any = true;
            }
        }
    }
    any.then_some(total)
}

/// What a subagent's `.meta.json` gives: its `description`, `agentType`, `model` and `effort`,
/// each only when it is a text that is not blank, and its depth, `spawnDepth - 1` (Claude
/// Code writes 1 for a subagent the main session started) within 0 to [`DEPTH_MAX`], only
/// when `spawnDepth` is an integer. Anything that is not a JSON object gives nothing.
pub fn claude_subagent_meta(meta: &[u8]) -> ClaudeSubagent {
    let doc: Value = serde_json::from_slice(meta).unwrap_or(Value::Null);
    let field = |name: &str| text(doc.get(name)).map(str::to_string);
    let depth = doc
        .get("spawnDepth")
        .and_then(Value::as_i64)
        .map(|spawn| spawn.saturating_sub(1).clamp(0, i64::from(DEPTH_MAX)))
        .and_then(|depth| u8::try_from(depth).ok());
    ClaudeSubagent {
        title: field("description"),
        agent: field("agentType"),
        model: field("model"),
        effort: field("effort"),
        depth,
        turn: None,
    }
}

/// The `agent_id` of a `SubagentStart` or `SubagentStop` that deck reports, so that
/// `deck agent-event` knows whose files to read. `None` for any other event, for a payload
/// without an id and for one whose `agent_type` is an empty text: that is one of Claude
/// Code's own internal agents (prompt suggestions, `/btw`), not a subagent of the session.
pub fn claude_subagent_id<'a>(event: &str, payload: &'a Value) -> Option<&'a str> {
    if !matches!(event, "SubagentStart" | "SubagentStop") {
        return None;
    }
    let internal = payload
        .get("agent_type")
        .and_then(Value::as_str)
        .is_some_and(|agent| agent.trim().is_empty());
    text(payload.get("agent_id")).filter(|_| !internal)
}

/// A subagent's text within its bounds.
fn bounded(text: Option<&str>) -> Option<String> {
    text.and_then(|t| clean(t, SUBAGENT_TEXT_MAX))
}

/// What `SubagentStart` and `SubagentStop` tell: the subagent with what the event and its
/// `files` give, running from `now_ms` on a start; on a stop the same fields for the known
/// subagent, then its end at `now_ms`. The transcript's model wins over the meta's alias, and
/// the event's `agent_type` over the meta's.
fn subagent_update(
    event: &str,
    payload: &Value,
    files: Option<&ClaudeSubagent>,
    now_ms: u64,
) -> Option<Update> {
    let id = clean(claude_subagent_id(event, payload)?, SUBAGENT_ID_MAX)?;
    let stopped = event == "SubagentStop";
    let turn = files.and_then(|f| f.turn.as_ref());
    let model = turn
        .and_then(|t| t.model.as_deref())
        .or_else(|| {
            files
                .and_then(|f| f.model.as_deref())
                .filter(|alias| *alias != INHERITED_MODEL)
        })
        .and_then(|model| clean(&short_model(model), SUBAGENT_TEXT_MAX));
    let subagent = Subagent {
        id: id.clone(),
        // 0 says nothing about a known subagent's depth.
        depth: files.and_then(|f| f.depth).unwrap_or(0),
        title: bounded(files.and_then(|f| f.title.as_deref())),
        agent: bounded(text(payload.get("agent_type")))
            .or_else(|| bounded(files.and_then(|f| f.agent.as_deref()))),
        model,
        effort: bounded(files.and_then(|f| f.effort.as_deref())),
        tokens: turn.and_then(|t| t.used),
        status: if stopped {
            SubagentStatus::Done
        } else {
            SubagentStatus::Running
        },
        started_ms: now_ms,
        ended_ms: None,
        conversation: None,
    };
    let mut changes = vec![Change::Subagent(subagent)];
    if stopped {
        changes.push(Change::SubagentEnded {
            id,
            status: SubagentStatus::Done,
            ended_ms: now_ms,
        });
    }
    Some(Update { changes })
}

/// What a Claude Code hook event tells the agent column, or `None` when it tells nothing:
/// the `session_title` of `SessionStart` and `UserPromptSubmit` (so a `/rename` shows at the
/// next prompt), `SessionStart`'s `model`, the main session's `effort.level`, and the tokens
/// and model of `turn` (the transcript's last assistant entry; its model wins over
/// `SessionStart`'s, which can be an alias). `SubagentStart` and `SubagentStop` tell the
/// subagent ([`claude_subagent_id`]) with what `subagent`, its own files, gives; a `Stop` of
/// the main session whose `background_tasks` is there and empty stops the subagents still
/// running (a `SubagentStop` was lost). Nothing else of the payload is read. `now_ms` is when the event
/// began: a subagent's start or end.
pub fn reduce_claude_hook(
    event: &str,
    payload: &Value,
    turn: Option<&ClaudeTurn>,
    subagent: Option<&ClaudeSubagent>,
    now_ms: u64,
) -> Option<Update> {
    // After `SessionEnd` there is no agent state left to report about.
    if !payload.is_object() || event == "SessionEnd" {
        return None;
    }
    if matches!(event, "SubagentStart" | "SubagentStop") {
        return subagent_update(event, payload, subagent, now_ms);
    }
    let start = event == "SessionStart";
    let turn = turn.filter(|_| claude_reads_transcript(event, payload));
    let mut changes = Vec::new();
    let titled = start || event == "UserPromptSubmit";
    if titled && let Some(title) = text(payload.get("session_title")) {
        changes.extend(clean(title, TITLE_MAX).map(|t| Change::Title(Some(t))));
    }
    if let Some(used) = turn.and_then(|t| t.used) {
        changes.push(Change::Context(Some(Context { used, window: 0 })));
    }
    let model = turn
        .and_then(|t| t.model.as_deref())
        .or_else(|| text(payload.get("model")).filter(|_| start))
        .and_then(|id| clean(&short_model(id), NAME_MAX));
    // A subagent's tool event carries the subagent's own effort.
    let effort = text(payload.get("effort").and_then(|e| e.get("level")))
        .filter(|_| !is_subagent(payload))
        .and_then(|level| clean(level, NAME_MAX));
    if model.is_some() || effort.is_some() {
        changes.push(Change::Provider(Some(Provider {
            name: Some(CLAUDE_PROVIDER.to_string()),
            model,
            effort,
            id: None,
        })));
    }
    // The session is done and Claude Code says nothing is in flight: a subagent still running
    // lost its stop. Without the list nobody knows, and one stopped here would drop the
    // `SubagentStop` that follows.
    let nothing_in_flight = payload
        .get("background_tasks")
        .and_then(Value::as_array)
        .is_some_and(Vec::is_empty);
    if event == "Stop" && !is_subagent(payload) && nothing_in_flight {
        changes.push(Change::EndRunning {
            status: SubagentStatus::Stopped,
            ended_ms: now_ms,
        });
    }
    (!changes.is_empty()).then_some(Update { changes })
}

fn capitalised(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn all_digits(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_digit())
}

/// A model id in a short form: `claude-opus-5-5` is `Opus 5.5` (without `claude-`, a trailing
/// 8-digit date and a `[1m]`-style suffix; words capitalised, number parts joined with `.`),
/// an alias (`opus`) is capitalised, anything else is kept as it is.
pub fn short_model(id: &str) -> String {
    let id = id.trim();
    let base = id
        .strip_suffix(']')
        .and_then(|s| s.split_once('['))
        .map_or(id, |(base, _)| base);
    if let Some(rest) = base.strip_prefix("claude-") {
        let mut parts: Vec<&str> = rest.split('-').collect();
        if parts.len() > 1 && parts.last().is_some_and(|p| p.len() == 8 && all_digits(p)) {
            parts.pop();
        }
        let plain = |p: &&str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric());
        if !parts.iter().all(plain) {
            return id.to_string();
        }
        let mut short = String::new();
        let mut after_number = false;
        for part in parts {
            let number = all_digits(part);
            if !short.is_empty() {
                short.push(if number && after_number { '.' } else { ' ' });
            }
            short.push_str(&capitalised(part));
            after_number = number;
        }
        return short;
    }
    if !base.is_empty() && base.bytes().all(|b| b.is_ascii_lowercase()) {
        return capitalised(base);
    }
    id.to_string()
}

/// `text` without its ANSI sequences and control characters; newlines stay, a tab is a space.
fn plain_text(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // CSI: parameters, then one final character.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                // OSC: to a BEL or the `ESC \` terminator.
                Some(']') => {
                    let mut escaped = false;
                    for c in chars.by_ref() {
                        if c == '\u{7}' || (escaped && c == '\\') {
                            break;
                        }
                        escaped = c == '\u{1b}';
                    }
                }
                _ => {}
            },
            '\n' => plain.push('\n'),
            '\t' => plain.push(' '),
            c if c.is_control() => {}
            c => plain.push(c),
        }
    }
    plain
}

/// A reset as Claude Code words it, without a final ` (<timezone>)`.
fn reset_text(rest: &str) -> Option<String> {
    let (_, text) = rest.split_once("resets ")?;
    let text = text.trim();
    let text = text
        .strip_suffix(')')
        .and_then(|t| t.rsplit_once(" ("))
        .map_or(text, |(before, _)| before);
    clean(text, RESET_TEXT_MAX)
}

/// One line of the `/usage` text, when it is a limit.
pub(super) fn usage_line(line: &str) -> Option<Meter> {
    let line = line.trim();
    let (label, rest) = if let Some(rest) = line.strip_prefix("Current session:") {
        ("5h".to_string(), rest)
    } else {
        let (name, rest) = line.strip_prefix("Current week (")?.split_once("):")?;
        let name: String = name.trim().chars().take(USAGE_NAME_MAX).collect();
        let name = name.trim_end();
        match name {
            "" => return None,
            "all models" => ("7d".to_string(), rest),
            _ => (format!("7d {name}"), rest),
        }
    };
    let (number, rest) = rest.split_once('%')?;
    let number = number.trim();
    if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let percent: f32 = number.parse().ok()?;
    let rest = rest.trim_start().strip_prefix("used")?;
    Some(Meter {
        label,
        percent: percent.clamp(0.0, 100.0),
        resets_at_ms: None,
        reset_text: reset_text(rest),
    })
}

/// The usage limits in the text `claude -p /usage` prints: `Current session: <n>% used` is the
/// meter `5h`, `Current week (all models): <n>% used` is `7d`, `Current week (<name>): <n>%
/// used` is `7d <name>` (the name cut to [`USAGE_NAME_MAX`] characters), each with its
/// ` · resets <text>` tail as the reset. A line it does not know is skipped; `None` when no
/// line is a limit (an API-key login, an error, another language).
pub fn parse_claude_usage(text: &str) -> Option<Vec<Meter>> {
    let meters: Vec<Meter> = plain_text(text)
        .lines()
        .filter_map(usage_line)
        .take(METERS_MAX)
        .collect();
    (!meters.is_empty()).then_some(meters)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::AgentInfo;
    use super::*;

    fn provider(model: Option<&str>, effort: Option<&str>) -> Change {
        Change::Provider(Some(Provider {
            name: Some("Anthropic".into()),
            model: model.map(Into::into),
            effort: effort.map(Into::into),
            id: None,
        }))
    }

    fn turn(used: Option<u64>, model: Option<&str>) -> ClaudeTurn {
        ClaudeTurn {
            used,
            model: model.map(Into::into),
        }
    }

    fn changes(event: &str, payload: &Value, turn: Option<&ClaudeTurn>) -> Vec<Change> {
        reduce_claude_hook(event, payload, turn, None, 0)
            .map(|u| u.changes)
            .unwrap_or_default()
    }

    #[test]
    fn a_session_start_gives_its_title_and_model_when_it_has_them() {
        let full = json!({
            "hook_event_name": "SessionStart",
            "session_title": "  Fix the login bug\nsecond line",
            "model": "claude-opus-5-5[1m]",
        });
        assert_eq!(
            changes("SessionStart", &full, None),
            [
                Change::Title(Some("Fix the login bug".into())),
                provider(Some("Opus 5.5"), None),
            ]
        );
        let only_model = json!({"model": "opus"});
        assert_eq!(
            changes("SessionStart", &only_model, None),
            [provider(Some("Opus"), None)]
        );
        let only_title = json!({"session_title": "A title"});
        assert_eq!(
            changes("SessionStart", &only_title, None),
            [Change::Title(Some("A title".into()))]
        );
        // Without either, with blank ones or with ones of another type: nothing to send.
        for payload in [
            json!({"hook_event_name": "SessionStart", "source": "startup"}),
            json!({"session_title": " \n", "model": ""}),
            json!({"session_title": 7, "model": {"id": "opus"}, "effort": "high"}),
            json!("not an object"),
            Value::Null,
        ] {
            assert_eq!(
                reduce_claude_hook("SessionStart", &payload, None, None, 0),
                None
            );
        }
        // A title or a model on another event is not read.
        let later = json!({"session_title": "A title", "model": "opus"});
        assert_eq!(
            reduce_claude_hook("PostToolUse", &later, None, None, 0),
            None
        );
    }

    #[test]
    fn a_prompt_gives_the_title_the_session_has_by_then() {
        // After a `/rename`, the next prompt carries the new title; a model is not read there.
        let renamed = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_title": "Renamed since\nsecond line",
            "model": "opus",
            "prompt": "PROMPT-SECRET",
        });
        let update = reduce_claude_hook("UserPromptSubmit", &renamed, None, None, 0);
        assert_eq!(
            update.as_ref().map(|u| u.changes.as_slice()),
            Some([Change::Title(Some("Renamed since".into()))].as_slice())
        );
        assert!(!format!("{update:?}").contains("SECRET"));
        // With its effort, and nothing without a title.
        let both = json!({"session_title": "A title", "effort": {"level": "high"}});
        assert_eq!(
            changes("UserPromptSubmit", &both, None),
            [
                Change::Title(Some("A title".into())),
                provider(None, Some("high")),
            ]
        );
        for payload in [json!({"prompt": "hello"}), json!({"session_title": " "})] {
            assert_eq!(
                reduce_claude_hook("UserPromptSubmit", &payload, None, None, 0),
                None
            );
        }
        // No other event's title is read.
        let titled = json!({"session_title": "A title"});
        for event in ["PreToolUse", "PostToolUse", "Stop", "Notification"] {
            assert_eq!(
                reduce_claude_hook(event, &titled, None, None, 0),
                None,
                "{event}"
            );
        }
    }

    #[test]
    fn any_event_of_the_main_session_gives_its_effort() {
        let payload = json!({"effort": {"level": "high"}, "tool_name": "Bash"});
        for event in ["PreToolUse", "PostToolUse", "Stop", "UserPromptSubmit"] {
            assert_eq!(
                changes(event, &payload, None),
                [provider(None, Some("high"))],
                "{event}"
            );
        }
        // A subagent's event tells its own effort, not the session's.
        let subagent = json!({"effort": {"level": "low"}, "agent_id": "a1"});
        assert_eq!(
            reduce_claude_hook("PreToolUse", &subagent, None, None, 0),
            None
        );
        // An `agent_id` that is null is the main session.
        let main = json!({"effort": {"level": "low"}, "agent_id": null});
        assert_eq!(
            changes("PreToolUse", &main, None),
            [provider(None, Some("low"))]
        );
        // The agent is leaving: nothing is reported.
        assert_eq!(
            reduce_claude_hook("SessionEnd", &payload, None, None, 0),
            None
        );
    }

    #[test]
    fn the_transcript_gives_the_context_and_its_model_wins() {
        let last = turn(Some(123_456), Some("claude-sonnet-5-5-20261101"));
        let start = json!({"model": "opus", "effort": {"level": "medium"}});
        assert_eq!(
            changes("SessionStart", &start, Some(&last)),
            [
                Change::Context(Some(Context {
                    used: 123_456,
                    window: 0
                })),
                provider(Some("Sonnet 5.5"), Some("medium")),
            ]
        );
        // An entry without a model keeps the event's; one without tokens gives no context.
        assert_eq!(
            changes("SessionStart", &start, Some(&turn(Some(5), None))),
            [
                Change::Context(Some(Context { used: 5, window: 0 })),
                provider(Some("Opus"), Some("medium")),
            ]
        );
        assert_eq!(
            changes("Stop", &json!({}), Some(&turn(None, Some("opus")))),
            [provider(Some("Opus"), None)]
        );
        // Only `SessionStart`, `PostToolUse` and `Stop` of the main session read it.
        for (event, payload, read) in [
            ("SessionStart", json!({}), true),
            ("PostToolUse", json!({}), true),
            ("Stop", json!({}), true),
            ("PreToolUse", json!({}), false),
            ("UserPromptSubmit", json!({}), false),
            ("PostToolUse", json!({"agent_id": "a1"}), false),
            ("Stop", json!({"agent_id": "a1"}), false),
        ] {
            assert_eq!(claude_reads_transcript(event, &payload), read, "{event}");
            let got = reduce_claude_hook(event, &payload, Some(&last), None, 0);
            assert_eq!(got.is_some(), read, "{event} {payload}");
        }
    }

    #[test]
    fn no_field_outside_the_ones_the_column_shows_reaches_the_update() {
        let marker = "MARKER-SECRET";
        let payload = json!({
            "hook_event_name": "SessionStart",
            "session_id": format!("id-{marker}"),
            "transcript_path": format!("/home/u/.claude/projects/{marker}.jsonl"),
            "cwd": format!("/work/{marker}"),
            "prompt": marker,
            "source": marker,
            "permission_mode": marker,
            "agent_type": marker,
            "tool_name": marker,
            "tool_input": {"command": marker, "file_path": marker},
            "tool_response": {"stdout": marker},
            "last_assistant_message": marker,
            "effort": {"level": "high", "other": marker},
            "session_title": "The title",
            "model": "claude-opus-5-5",
        });
        let last = turn(Some(10), Some("claude-opus-5-5"));
        for event in ["SessionStart", "PostToolUse", "Stop", "PreToolUse"] {
            let update = reduce_claude_hook(event, &payload, Some(&last), None, 0).unwrap();
            assert!(!format!("{update:?}").contains(marker), "{update:?}");
            assert!(update.changes.iter().all(|c| matches!(
                c,
                Change::Title(_) | Change::Context(_) | Change::Provider(_)
            )));
        }
        // What is sent is already within the bounds the daemon keeps.
        let long = json!({"session_title": "t".repeat(500), "model": "m".repeat(500)});
        let sent = changes("SessionStart", &long, None);
        assert_eq!(
            sent,
            [
                Change::Title(Some("t".repeat(TITLE_MAX))),
                provider(
                    Some(
                        &"M".chars()
                            .chain("m".repeat(63).chars())
                            .collect::<String>()
                    ),
                    None
                ),
            ]
        );
    }

    #[test]
    fn the_effort_of_one_event_and_the_model_of_another_both_stay() {
        let mut info = AgentInfo::default();
        let start = json!({"model": "opus"});
        let start = reduce_claude_hook("SessionStart", &start, None, None, 0);
        info.apply(&start.unwrap(), 0);
        let tool = json!({"effort": {"level": "high"}});
        info.apply(
            &reduce_claude_hook("PreToolUse", &tool, None, None, 0).unwrap(),
            0,
        );
        let stop = reduce_claude_hook(
            "Stop",
            &json!({}),
            Some(&turn(Some(9), Some("claude-opus-5-5"))),
            None,
            0,
        );
        info.apply(&stop.unwrap(), 0);
        assert_eq!(
            info.provider,
            Some(Provider {
                name: Some("Anthropic".into()),
                model: Some("Opus 5.5".into()),
                effort: Some("high".into()),
                id: None,
            })
        );
        assert_eq!(info.context, Some(Context { used: 9, window: 0 }));
    }

    /// The subagent a change adds or fills, as the reducer sends it.
    fn sub(id: &str, agent: Option<&str>, status: SubagentStatus, started_ms: u64) -> Subagent {
        Subagent {
            id: id.into(),
            depth: 0,
            title: None,
            agent: agent.map(Into::into),
            model: None,
            effort: None,
            tokens: None,
            status,
            started_ms,
            ended_ms: None,
            conversation: None,
        }
    }

    /// The changes of a subagent event at time 50.
    fn subagent(event: &str, payload: &Value, files: Option<&ClaudeSubagent>) -> Vec<Change> {
        reduce_claude_hook(event, payload, None, files, 50)
            .map(|u| u.changes)
            .unwrap_or_default()
    }

    /// A subagent's files as Claude Code 2.1 writes them: the whole `.meta.json`, and the
    /// last entry of its transcript.
    fn files() -> ClaudeSubagent {
        let meta = json!({
            "agentType": "spec-reviewer",
            "description": "Review TUI redesign spec",
            "model": "opus",
            "effort": "high",
        });
        ClaudeSubagent {
            turn: Some(turn(Some(89_000), Some("claude-opus-5-5"))),
            ..claude_subagent_meta(meta.to_string().as_bytes())
        }
    }

    #[test]
    fn a_subagent_start_adds_a_running_subagent() {
        let payload = json!({
            "hook_event_name": "SubagentStart",
            "session_id": "abc",
            "agent_id": "a1",
            "agent_type": "worker",
        });
        assert_eq!(
            subagent("SubagentStart", &payload, None),
            [Change::Subagent(sub(
                "a1",
                Some("worker"),
                SubagentStatus::Running,
                50
            ))]
        );
        assert_eq!(claude_subagent_id("SubagentStart", &payload), Some("a1"));
        // With its metadata when the file is already there; the event's agent type wins
        // over the meta's, and at a start there is no transcript yet.
        let meta = ClaudeSubagent {
            turn: None,
            ..files()
        };
        assert_eq!(
            subagent("SubagentStart", &payload, Some(&meta)),
            [Change::Subagent(Subagent {
                title: Some("Review TUI redesign spec".into()),
                model: Some("Opus".into()),
                effort: Some("high".into()),
                ..sub("a1", Some("worker"), SubagentStatus::Running, 50)
            })]
        );
        // An event with no agent type at all takes the meta's.
        let untyped = json!({"agent_id": "a1"});
        assert_eq!(
            subagent("SubagentStart", &untyped, Some(&meta)),
            [Change::Subagent(Subagent {
                title: Some("Review TUI redesign spec".into()),
                model: Some("Opus".into()),
                effort: Some("high".into()),
                ..sub("a1", Some("spec-reviewer"), SubagentStatus::Running, 50)
            })]
        );
        assert_eq!(
            subagent("SubagentStart", &untyped, None),
            [Change::Subagent(sub(
                "a1",
                None,
                SubagentStatus::Running,
                50
            ))]
        );
    }

    #[test]
    fn an_empty_agent_type_or_a_missing_id_is_ignored() {
        // Claude Code's own internal agents report the session's agent type: an empty text.
        for event in ["SubagentStart", "SubagentStop"] {
            for payload in [
                json!({"agent_id": "a1", "agent_type": ""}),
                json!({"agent_id": "a1", "agent_type": "  \n"}),
                json!({"agent_type": "worker"}),
                json!({"agent_id": "", "agent_type": "worker"}),
                json!({"agent_id": 7, "agent_type": "worker"}),
                json!({"agent_id": null, "agent_type": "worker"}),
                json!("not an object"),
            ] {
                assert_eq!(claude_subagent_id(event, &payload), None, "{payload}");
                assert_eq!(
                    reduce_claude_hook(event, &payload, None, Some(&files()), 50),
                    None,
                    "{event} {payload}"
                );
            }
        }
        // No other event names a subagent to read the files of.
        let payload = json!({"agent_id": "a1", "agent_type": "worker"});
        for event in ["PreToolUse", "PostToolUse", "Stop", "SessionEnd", ""] {
            assert_eq!(claude_subagent_id(event, &payload), None, "{event}");
        }
    }

    #[test]
    fn a_subagent_stop_fills_the_subagent_then_ends_it() {
        let payload = json!({
            "hook_event_name": "SubagentStop",
            "session_id": "abc",
            "agent_id": "a1",
            "agent_type": "worker",
            "agent_transcript_path": "/home/u/.claude/projects/p/abc/subagents/agent-a1.jsonl",
            "last_assistant_message": "MESSAGE-SECRET",
            "background_tasks": [],
        });
        let ended = Change::SubagentEnded {
            id: "a1".into(),
            status: SubagentStatus::Done,
            ended_ms: 50,
        };
        // The transcript's model id wins over the meta's alias.
        let sent = subagent("SubagentStop", &payload, Some(&files()));
        assert_eq!(
            sent,
            [
                Change::Subagent(Subagent {
                    title: Some("Review TUI redesign spec".into()),
                    model: Some("Opus 5.5".into()),
                    effort: Some("high".into()),
                    tokens: Some(89_000),
                    ..sub("a1", Some("worker"), SubagentStatus::Done, 50)
                }),
                ended.clone(),
            ]
        );
        // No path and no message reaches the update.
        assert!(!format!("{sent:?}").contains("SECRET"), "{sent:?}");
        assert!(!format!("{sent:?}").contains(".claude"), "{sent:?}");
        // Without its files the subagent still ends.
        assert_eq!(
            subagent("SubagentStop", &payload, None),
            [
                Change::Subagent(sub("a1", Some("worker"), SubagentStatus::Done, 50)),
                ended,
            ]
        );
        // The main session's status parts are not read from a subagent's event.
        let noisy = json!({
            "agent_id": "a1", "agent_type": "worker",
            "session_title": "A title", "model": "opus", "effort": {"level": "low"},
        });
        let last = turn(Some(5), Some("claude-haiku-5-5"));
        for event in ["SubagentStart", "SubagentStop"] {
            let update = reduce_claude_hook(event, &noisy, Some(&last), None, 50).unwrap();
            assert!(
                update.changes.iter().all(|c| matches!(
                    c,
                    Change::Subagent(Subagent {
                        model: None,
                        effort: None,
                        tokens: None,
                        ..
                    }) | Change::SubagentEnded { .. }
                )),
                "{update:?}"
            );
        }
    }

    #[test]
    fn the_subagent_events_run_through_an_info() {
        let mut info = AgentInfo::default();
        let event = |id: &str| json!({"agent_id": id, "agent_type": "worker"});
        let mut feed = |event_name: &str, payload: &Value, files: Option<&ClaudeSubagent>, at| {
            let update = reduce_claude_hook(event_name, payload, None, files, at).unwrap();
            info.apply(&update, at);
            info.subagents.clone().unwrap_or_default()
        };
        feed("SubagentStart", &event("a1"), None, 100);
        let list = feed("SubagentStart", &event("a2"), None, 200);
        assert_eq!(
            list,
            [
                sub("a1", Some("worker"), SubagentStatus::Running, 100),
                sub("a2", Some("worker"), SubagentStatus::Running, 200),
            ]
        );
        // The stop fills the fields, and keeps the start; then it ends the subagent.
        let list = feed("SubagentStop", &event("a1"), Some(&files()), 900);
        assert_eq!(
            list.first(),
            Some(&Subagent {
                title: Some("Review TUI redesign spec".into()),
                model: Some("Opus 5.5".into()),
                effort: Some("high".into()),
                tokens: Some(89_000),
                ended_ms: Some(900),
                ..sub("a1", Some("worker"), SubagentStatus::Done, 100)
            })
        );
        // A stop of an id that never started changes nothing, and neither does a second
        // start of one that still runs.
        let before = list;
        assert_eq!(
            feed("SubagentStop", &event("never"), Some(&files()), 950),
            before
        );
        assert_eq!(feed("SubagentStart", &event("a2"), None, 955), before);
        // Claude Code resumed the one that ended: it runs again from then, with what it had,
        // in its place (first, as number 1).
        let list = feed("SubagentStart", &event("a1"), None, 960);
        assert_eq!(
            list,
            [
                Subagent {
                    title: Some("Review TUI redesign spec".into()),
                    model: Some("Opus 5.5".into()),
                    effort: Some("high".into()),
                    tokens: Some(89_000),
                    ..sub("a1", Some("worker"), SubagentStatus::Running, 960)
                },
                sub("a2", Some("worker"), SubagentStatus::Running, 200),
            ]
        );
        // Its second stop ends it again.
        let list = feed("SubagentStop", &event("a1"), None, 980);
        let state = |list: &[Subagent]| {
            list.iter()
                .map(|s| (s.id.clone(), s.status, s.started_ms, s.ended_ms))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            state(&list),
            [
                ("a1".to_string(), SubagentStatus::Done, 960, Some(980)),
                ("a2".to_string(), SubagentStatus::Running, 200, None),
            ]
        );
        // A `Stop` of the main session that does not say what is in flight ends nothing.
        assert_eq!(
            reduce_claude_hook("Stop", &json!({}), None, None, 990),
            None
        );
        // One that says nothing is: the stop of the subagent still running was lost.
        let list = feed("Stop", &json!({"background_tasks": []}), None, 1000);
        assert_eq!(
            state(&list),
            [
                ("a1".to_string(), SubagentStatus::Done, 960, Some(980)),
                ("a2".to_string(), SubagentStatus::Stopped, 200, Some(1000)),
            ]
        );
    }

    #[test]
    fn a_stop_with_no_background_task_stops_the_running_subagents() {
        let end = Change::EndRunning {
            status: SubagentStatus::Stopped,
            ended_ms: 50,
        };
        // The list is there and empty.
        for payload in [
            json!({"background_tasks": []}),
            json!({"background_tasks": [], "agent_id": null, "session_crons": [{"id": "c1"}]}),
        ] {
            assert_eq!(
                subagent("Stop", &payload, None),
                std::slice::from_ref(&end),
                "{payload}"
            );
        }
        // Work is still in flight, the stop is a subagent's own, or the payload does not say
        // (Claude Code leaves the list out when it cannot reach its task registry): nothing
        // ends, since a subagent stopped here would drop the `SubagentStop` that follows.
        for payload in [
            json!({"background_tasks": [{"id": "t1", "type": "subagent", "status": "running"}]}),
            json!({"background_tasks": [], "agent_id": "a1", "agent_type": "worker"}),
            json!({}),
            json!({"agent_id": null}),
            json!({"background_tasks": null}),
            json!({"background_tasks": 0}),
            json!({"background_tasks": {}}),
            json!({"background_tasks": ""}),
        ] {
            assert!(subagent("Stop", &payload, None).is_empty(), "{payload}");
        }
        // No other event of the main session ends them.
        for event in [
            "SessionStart",
            "UserPromptSubmit",
            "PreToolUse",
            "PostToolUse",
        ] {
            let payload = json!({"background_tasks": []});
            assert!(subagent(event, &payload, None).is_empty(), "{event}");
        }
    }

    #[test]
    fn a_subagents_texts_are_within_the_bounds_the_daemon_keeps() {
        let meta = json!({
            "description": format!("{}\nsecond line", "d".repeat(500)),
            "agentType": "a".repeat(500),
            "model": "inherit",
            "effort": "e".repeat(500),
        });
        let files = claude_subagent_meta(meta.to_string().as_bytes());
        let payload = json!({"agent_id": "i".repeat(500)});
        let sent = subagent("SubagentStart", &payload, Some(&files));
        assert_eq!(
            sent,
            [Change::Subagent(Subagent {
                title: Some("d".repeat(SUBAGENT_TEXT_MAX)),
                effort: Some("e".repeat(SUBAGENT_TEXT_MAX)),
                // `inherit` names no model.
                model: None,
                ..sub(
                    &"i".repeat(SUBAGENT_ID_MAX),
                    Some(&"a".repeat(SUBAGENT_TEXT_MAX)),
                    SubagentStatus::Running,
                    50
                )
            })]
        );
    }

    #[test]
    fn a_meta_file_gives_its_four_texts_and_nothing_for_a_wrong_type() {
        // The file as Claude Code 2.1 writes it, with a field deck does not know.
        let meta = br#"{"agentType":"Explore","description":"Explore the layout code","model":"haiku","effort":"medium","spawnDepth":1,"toolUseId":"toolu_SECRET"}"#;
        let read = claude_subagent_meta(meta);
        assert_eq!(
            read,
            ClaudeSubagent {
                title: Some("Explore the layout code".into()),
                agent: Some("Explore".into()),
                model: Some("haiku".into()),
                effort: Some("medium".into()),
                depth: Some(0),
                turn: None,
            }
        );
        assert!(!format!("{read:?}").contains("SECRET"));
        // A field of another type or a blank one gives nothing for that field only.
        let odd = json!({"agentType": 7, "description": ["x"], "model": " ", "effort": "low"});
        assert_eq!(
            claude_subagent_meta(odd.to_string().as_bytes()),
            ClaudeSubagent {
                effort: Some("low".into()),
                ..ClaudeSubagent::default()
            }
        );
        // Not an object, cut short or empty: nothing, never an error.
        for meta in [
            &b"[1, 2]"[..],
            b"\"text\"",
            b"null",
            b"",
            b"not json",
            &meta[..meta.len() - 9],
            b"\xff\xfe",
        ] {
            assert_eq!(claude_subagent_meta(meta), ClaudeSubagent::default());
        }
    }

    #[test]
    fn the_spawn_depth_of_a_meta_file_is_the_depth_from_the_main_session() {
        let depth = |spawn: Value| {
            let meta = json!({"agentType": "worker", "spawnDepth": spawn});
            claude_subagent_meta(meta.to_string().as_bytes()).depth
        };
        // 1 is a subagent the main session started, 2 one a subagent started.
        for (spawn, expected) in [
            (json!(1), Some(0)),
            (json!(2), Some(1)),
            (json!(5), Some(4)),
            (json!(6), Some(DEPTH_MAX)),
            (json!(u32::MAX), Some(DEPTH_MAX)),
            (json!(0), Some(0)),
            (json!(-3), Some(0)),
            (json!(i64::MIN), Some(0)),
            // Not an integer: no depth.
            (json!(1.5), None),
            (json!("2"), None),
            (json!(true), None),
            (json!([2]), None),
            (Value::Null, None),
        ] {
            assert_eq!(depth(spawn.clone()), expected, "{spawn}");
        }
        let absent = claude_subagent_meta(br#"{"agentType":"worker"}"#);
        assert_eq!(absent.depth, None);
        // The depth reaches the subagent, on a start and on a stop; none is depth 0.
        let payload = json!({"agent_id": "a1", "agent_type": "worker"});
        for (files, expected) in [
            (claude_subagent_meta(br#"{"spawnDepth":2}"#), 1),
            (claude_subagent_meta(br#"{"spawnDepth":1}"#), 0),
            (absent, 0),
        ] {
            for event in ["SubagentStart", "SubagentStop"] {
                let sent = subagent(event, &payload, Some(&files));
                assert!(
                    matches!(
                        sent.first(),
                        Some(Change::Subagent(Subagent { depth, .. })) if *depth == expected
                    ),
                    "{event} {sent:?}"
                );
            }
        }
        // A known subagent takes a depth from its stop when the start had none.
        let mut info = AgentInfo::default();
        let nested = claude_subagent_meta(br#"{"spawnDepth":3}"#);
        for (event, files) in [("SubagentStart", None), ("SubagentStop", Some(&nested))] {
            let update = reduce_claude_hook(event, &payload, None, files, 50).unwrap();
            info.apply(&update, 50);
        }
        assert_eq!(
            info.subagents.as_deref().map(|l| (l.len(), l[0].depth)),
            Some((1, 2))
        );
    }

    #[test]
    fn a_subagents_transcript_is_read_with_its_sidechain_entries() {
        let entry = |model: &str, input: u64| {
            json!({"type": "assistant", "isSidechain": true, "agentId": "a1", "message": {
                "model": model,
                "usage": {
                    "input_tokens": input,
                    "cache_creation_input_tokens": 10,
                    "cache_read_input_tokens": 100,
                    "output_tokens": 1000,
                },
            }})
            .to_string()
        };
        let first = entry("claude-opus-5-5", 1);
        let second = entry("claude-haiku-5-5", 2);
        let user = json!({"type": "user", "isSidechain": true, "message": {"content": "x"}});
        let text = format!("{first}\n{second}\n{user}\n");
        assert_eq!(
            claude_subagent_turn(text.as_bytes(), true),
            Some(turn(Some(1112), Some("claude-haiku-5-5")))
        );
        // The main session's reader takes none of them.
        assert_eq!(claude_last_turn(text.as_bytes(), true), None);
        // The same lines are read: not a last line still being written, nor the line a tail
        // begins in.
        let cut = format!("{first}\n{}", &second[..second.len() - 9]);
        assert_eq!(
            claude_subagent_turn(cut.as_bytes(), true),
            Some(turn(Some(1111), Some("claude-opus-5-5")))
        );
        assert_eq!(claude_subagent_turn(cut.as_bytes(), false), None);
        assert_eq!(claude_subagent_turn(b"", true), None);
    }

    fn assistant(model: &str, tokens: [u64; 4]) -> String {
        json!({"type": "assistant", "isSidechain": false, "message": {
            "model": model,
            "content": [{"type": "text", "text": "hello"}],
            "usage": {
                "input_tokens": tokens[0],
                "cache_creation_input_tokens": tokens[1],
                "cache_read_input_tokens": tokens[2],
                "output_tokens": tokens[3],
            },
        }})
        .to_string()
    }

    #[test]
    fn the_last_assistant_entry_of_a_transcript_wins() {
        let first = assistant("claude-opus-5-5", [1, 2, 3, 4]);
        let second = assistant("claude-sonnet-5-5", [10, 200, 3000, 40]);
        let user = json!({"type": "user", "message": {"content": "next"}}).to_string();
        let text = format!("{first}\n{second}\n{user}\n");
        assert_eq!(
            claude_last_turn(text.as_bytes(), true),
            Some(turn(Some(3250), Some("claude-sonnet-5-5")))
        );
        // A sidechain's entry, one Claude Code wrote itself and one without a usage are not
        // the session's last turn.
        let sidechain = json!({"type": "assistant", "isSidechain": true, "message": {
            "model": "claude-haiku-5-5", "usage": {"input_tokens": 999},
        }});
        let synthetic = assistant("<synthetic>", [0, 0, 0, 0]);
        let bare = json!({"type": "assistant", "message": {"model": "claude-haiku-5-5"}});
        let text = format!("{first}\n{sidechain}\n{synthetic}\n{bare}\nnot json\n\n");
        assert_eq!(
            claude_last_turn(text.as_bytes(), true),
            Some(turn(Some(10), Some("claude-opus-5-5")))
        );
        assert_eq!(claude_last_turn(b"", true), None);
        assert_eq!(claude_last_turn(user.as_bytes(), true), None);
    }

    #[test]
    fn only_complete_lines_of_a_tail_are_read() {
        let first = assistant("claude-opus-5-5", [1, 0, 0, 0]);
        let second = assistant("claude-sonnet-5-5", [2, 0, 0, 0]);
        // The last line is still being written: cut anywhere, even where it parses.
        let cut = format!("{first}\n{}", &second[..second.len() - 9]);
        let whole = format!("{first}\n{second}");
        for text in [cut, whole] {
            assert_eq!(
                claude_last_turn(text.as_bytes(), true),
                Some(turn(Some(1), Some("claude-opus-5-5")))
            );
        }
        // A tail that does not begin the file begins inside a line.
        let text = format!("{first}\n{second}\n");
        assert_eq!(
            claude_last_turn(text.as_bytes(), false),
            Some(turn(Some(2), Some("claude-sonnet-5-5")))
        );
        let one = format!("{first}\n");
        assert_eq!(claude_last_turn(one.as_bytes(), false), None);
        assert_eq!(
            claude_last_turn(one.as_bytes(), true),
            Some(turn(Some(1), Some("claude-opus-5-5")))
        );
    }

    #[test]
    fn a_field_of_another_type_gives_nothing_for_its_part() {
        let entry = |usage: Value, model: Value| {
            let line = json!({"type": "assistant", "message": {"model": model, "usage": usage}});
            claude_last_turn(format!("{line}\n").as_bytes(), true)
        };
        // A count that is not a number: no context, the model stays.
        assert_eq!(
            entry(
                json!({"input_tokens": "12", "output_tokens": 3}),
                json!("opus")
            ),
            Some(turn(None, Some("opus")))
        );
        assert_eq!(
            entry(json!({"input_tokens": -4}), json!("opus")),
            Some(turn(None, Some("opus")))
        );
        // A model that is not a text: no model, the tokens stay. A missing or null count is 0.
        assert_eq!(
            entry(
                json!({"input_tokens": 12, "cache_read_input_tokens": null}),
                json!(7)
            ),
            Some(turn(Some(12), None))
        );
        assert_eq!(entry(json!({}), json!(null)), Some(turn(None, None)));
        assert_eq!(
            entry(
                json!({"input_tokens": u64::MAX, "output_tokens": 1}),
                json!("opus")
            ),
            Some(turn(None, Some("opus")))
        );
        // A usage that is not an object is no usage, and the reader looks further back.
        assert_eq!(entry(json!("many"), json!("opus")), None);
    }

    #[test]
    fn a_model_id_is_shown_in_a_short_form() {
        for (id, short) in [
            ("claude-opus-5-5", "Opus 5.5"),
            ("claude-sonnet-5-5-20261101", "Sonnet 5.5"),
            ("claude-opus-5-5[1m]", "Opus 5.5"),
            ("claude-fable-5-2", "Fable 5.2"),
            ("claude-sonnet-4-20250514", "Sonnet 4"),
            ("claude-3-5-sonnet-20241022", "3.5 Sonnet"),
            // An alias.
            ("opus", "Opus"),
            ("sonnet[1m]", "Sonnet"),
            ("  haiku ", "Haiku"),
            // Anything else stays.
            ("gpt-5", "gpt-5"),
            (
                "us.anthropic.claude-opus-5-5-v1:0",
                "us.anthropic.claude-opus-5-5-v1:0",
            ),
            ("Opus 5.5", "Opus 5.5"),
            ("claude-", "claude-"),
            ("claude-opus--5", "claude-opus--5"),
            ("claude-20261101", "20261101"),
            ("<synthetic>", "<synthetic>"),
            ("", ""),
        ] {
            assert_eq!(short_model(id), short, "{id}");
        }
    }

    fn meter(label: &str, percent: f32, reset: Option<&str>) -> Meter {
        Meter {
            label: label.into(),
            percent,
            resets_at_ms: None,
            reset_text: reset.map(Into::into),
        }
    }

    /// What Claude Code 2.1.335 printed on a subscription (6 Dec 2026).
    const SUBSCRIPTION: &str = "\
You are currently using your subscription to power your Claude Code usage

Current week (all models): 13% used · resets Dec 12 at 9:59am (Europe/Madrid)
Current week (Fable): 0% used · resets Dec 12 at 9:59am (Europe/Madrid)

What's contributing to your usage?
Approximate · sessions on this machine only · shares overlap

Last 24h · 5407 requests · 1065 sessions
  92%  Run fewer sessions at once · up to 29 at once
  14%  Compact before you step away · run /compact
";

    #[test]
    fn the_usage_text_of_a_subscription_gives_its_limits() {
        assert_eq!(
            parse_claude_usage(SUBSCRIPTION),
            Some(vec![
                meter("7d", 13.0, Some("Dec 12 at 9:59am")),
                meter("7d Fable", 0.0, Some("Dec 12 at 9:59am")),
            ])
        );
        // While a five-hour window is open.
        let session =
            format!("Current session: 12% used · resets 3pm (Europe/Madrid)\n{SUBSCRIPTION}");
        assert_eq!(
            parse_claude_usage(&session),
            Some(vec![
                meter("5h", 12.0, Some("3pm")),
                meter("7d", 13.0, Some("Dec 12 at 9:59am")),
                meter("7d Fable", 0.0, Some("Dec 12 at 9:59am")),
            ])
        );
    }

    #[test]
    fn colours_and_control_characters_are_removed_from_the_usage_text() {
        let text = "\u{1b}]0;claude\u{7}\u{1b}[1m\u{1b}[38;5;208mCurrent session:\u{1b}[0m \
                    \u{1b}[32m42.5%\u{1b}[39m used \u{b7} resets\t6pm\r\n\
                    \u{1b}]8;;https://x\u{1b}\\Current week (all models)\u{1b}]8;;\u{1b}\\: \
                    7% used\u{8}\r\n";
        assert_eq!(
            parse_claude_usage(text),
            Some(vec![meter("5h", 42.5, Some("6pm")), meter("7d", 7.0, None)])
        );
    }

    #[test]
    fn a_usage_text_without_a_limit_is_no_answer() {
        for text in [
            "",
            "You are currently using an API key to power your Claude Code usage\n\n\
             Total cost: $1.25\n",
            "Error: not logged in · run /login\n",
            "Semana actual (todos los modelos): 13% usado\n",
            "  92%  Run fewer sessions at once · up to 29 at once\n",
        ] {
            assert_eq!(parse_claude_usage(text), None, "{text}");
        }
    }

    #[test]
    fn an_unknown_usage_line_is_skipped_and_a_long_name_is_cut() {
        let text = "\
Current month: 50% used · resets Jan 1
Current session: lots used
Current session: 1e3% used
Current week (): 5% used
Current week (all models) 5% used
Current week (all models): 5% left
Current week (Sonnet 4.5 extended thinking): 7% used · resets in a while
Current week (all models): 250% used · resets Dec 12 at 10am (UTC) (again)
";
        assert_eq!(
            parse_claude_usage(text),
            Some(vec![
                meter("7d Sonnet 4.5 e", 7.0, Some("in a while")),
                meter("7d", 100.0, Some("Dec 12 at 10am (UTC)")),
            ])
        );
        // At most six limits, and a reset of at most 40 characters.
        let many = format!("Current session: 1% used · resets {}\n", "r".repeat(90)).repeat(9);
        let meters = parse_claude_usage(&many).unwrap();
        assert_eq!(meters.len(), METERS_MAX);
        assert_eq!(
            meters[0].reset_text.as_ref().map(String::len),
            Some(RESET_TEXT_MAX)
        );
    }
}
