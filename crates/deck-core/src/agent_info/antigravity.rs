//! Antigravity's sources for the agent column: what its hooks' payloads, a line of its
//! transcript and its two `mcp_config.json` files give, and the JSON of its own `agy usage`
//! command.
//!
//! The hook fields (<https://antigravity.google/docs/hooks>) and the MCP files' keys
//! (<https://antigravity.google/docs/mcp>) are the documented ones, read on 6 Dec 2026. The
//! transcript's lines and the output of `agy usage --json` are Antigravity's own formats and
//! are not documented: every field is optional, and anything unexpected gives nothing.

use serde_json::Value;

use super::{
    Change, Context, ConversationStep, MCP_MAX, METER_LABEL_MAX, METERS_MAX, McpServer, McpStatus,
    Meter, NAME_MAX, Provider, SUBAGENT_ID_MAX, SUBAGENT_TEXT_MAX, Subagent, SubagentStatus,
    Update, clean, short_model,
};
use crate::agents::{AgentKind, hook_events};

/// The provider of every Antigravity session.
pub const ANTIGRAVITY_PROVIDER: &str = "Google";
/// The most subagents read of one `invoke_subagent` call.
pub const ANTIGRAVITY_SUBAGENTS_MAX: usize = 16;
/// The longest window of a usage bucket kept in a meter's label, in characters.
pub const USAGE_WINDOW_MAX: usize = 8;
/// The tool that starts subagents.
const SUBAGENT_TOOL: &str = "invoke_subagent";
/// The transcript lines that carry a model reply's token counts.
const TURN_TYPES: [&str; 2] = ["PLANNER_RESPONSE", "CHECKPOINT"];
/// The room the `/<index>` at the end of a subagent's id takes.
const INDEX_ROOM: usize = 3;

/// What a model reply of an Antigravity transcript gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AntigravityTurn {
    /// What the model was sent, the context: the reply's `input_tokens` and
    /// `cache_read_tokens` (the input count leaves the cached part out).
    pub used: u64,
    /// The model that answered, as Antigravity names it.
    pub model: Option<String>,
}

/// One `mcp_config.json` as `deck agent-event` found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum McpFile {
    /// There is no such file.
    Missing,
    /// The file is there and was not read: it is not a regular file, or it is too long.
    Unreadable,
    /// The file's content.
    Content(Vec<u8>),
}

/// A text field that is not blank.
fn text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Whether `deck agent-event` reads the transcript for this event: `PostInvocation` (after
/// each model call) and `Stop`.
pub fn antigravity_reads_transcript(event: &str) -> bool {
    matches!(event, "PostInvocation" | "Stop")
}

/// Whether `deck agent-event` reads the `mcp_config.json` files for this event:
/// `SessionStart` and `Stop`.
pub fn antigravity_reads_mcp(event: &str) -> bool {
    matches!(event, "SessionStart" | "Stop")
}

fn contains(line: &[u8], word: &[u8]) -> bool {
    line.windows(word.len()).any(|window| window == word)
}

/// One whole transcript line, when it is a model reply: a JSON object whose `type` is
/// `PLANNER_RESPONSE` or `CHECKPOINT` with an `input_tokens` that is a whole number. The
/// context is `input_tokens + cache_read_tokens`: on a live `agy` 1.5.23 the input count left
/// the cached part out (12 727 input and none cached on a conversation's first call, 2 412
/// and 10 678 cached on the next). A missing or null `cache_read_tokens` is 0; one of another
/// type makes the line no reply deck can read. Its `model` is taken when it is a text. Nothing
/// else of the line is read, and a line that names neither type (a tool's output can be long)
/// is not even parsed.
pub fn antigravity_turn(line: &[u8]) -> Option<AntigravityTurn> {
    if !TURN_TYPES
        .iter()
        .any(|kind| contains(line, kind.as_bytes()))
    {
        return None;
    }
    let doc: Value = serde_json::from_slice(line).ok()?;
    let kind = doc.get("type").and_then(Value::as_str)?;
    if !TURN_TYPES.contains(&kind) {
        return None;
    }
    let input = doc.get("input_tokens").and_then(Value::as_u64)?;
    let cached = match doc.get("cache_read_tokens") {
        None | Some(Value::Null) => 0,
        Some(count) => count.as_u64()?,
    };
    Some(AntigravityTurn {
        used: input.checked_add(cached)?,
        model: text(doc.get("model")).map(str::to_string),
    })
}

/// The servers of one `mcp_config.json`: each object of its `mcpServers` object, `Disabled`
/// when it has `"disabled": true` and `Enabled` otherwise, the first [`MCP_MAX`] in name
/// order (never in the file's order, which a JSON parser may or may not keep). Only the names
/// and that flag are read. `None` when the file is not a JSON object.
fn mcp_config(json: &[u8]) -> Option<Vec<McpServer>> {
    let doc: Value = serde_json::from_slice(json).ok()?;
    let servers = doc
        .as_object()?
        .get("mcpServers")
        .and_then(Value::as_object);
    let servers = servers.into_iter().flatten().filter_map(|(name, server)| {
        let disabled = server.as_object()?.get("disabled").and_then(Value::as_bool);
        Some(McpServer {
            name: clean(name, NAME_MAX)?,
            status: if disabled == Some(true) {
                McpStatus::Disabled
            } else {
                McpStatus::Enabled
            },
        })
    });
    let mut servers: Vec<McpServer> = servers.collect();
    servers.sort_by(|a, b| a.name.cmp(&b.name));
    servers.truncate(MCP_MAX);
    Some(servers)
}

/// The MCP servers of a conversation, from the global `mcp_config.json` and the workspace's,
/// in name order and at most [`MCP_MAX`]: a workspace server replaces a global one of the
/// same name. A file that is missing gives no server; one that was not read or is not a JSON
/// object is skipped. `None` (nothing is known) when no file could be read and at least one
/// is there.
pub fn antigravity_mcp(global: &McpFile, workspace: &McpFile) -> Option<Vec<McpServer>> {
    let read = |file: &McpFile| match file {
        McpFile::Content(json) => mcp_config(json),
        McpFile::Missing | McpFile::Unreadable => None,
    };
    let (global_servers, workspace_servers) = (read(global), read(workspace));
    let nothing_read = global_servers.is_none() && workspace_servers.is_none();
    if nothing_read && (*global != McpFile::Missing || *workspace != McpFile::Missing) {
        return None;
    }
    let mut servers = global_servers.unwrap_or_default();
    for server in workspace_servers.unwrap_or_default() {
        match servers.iter_mut().find(|known| known.name == server.name) {
            Some(known) => *known = server,
            None => servers.push(server),
        }
    }
    servers.sort_by(|a, b| a.name.cmp(&b.name));
    servers.truncate(MCP_MAX);
    Some(servers)
}

/// A subagent's text within its bounds.
fn bounded(value: Option<&Value>) -> Option<String> {
    text(value).and_then(|t| clean(t, SUBAGENT_TEXT_MAX))
}

/// A running subagent of an `invoke_subagent` call, from its `Role` and `TypeName`.
fn launched(id: String, spec: &Value, now_ms: u64) -> Change {
    Change::Subagent(Subagent {
        id,
        depth: 0,
        title: bounded(spec.get("Role")),
        agent: bounded(spec.get("TypeName")),
        model: None,
        effort: None,
        tokens: None,
        status: SubagentStatus::Running,
        started_ms: now_ms,
        ended_ms: None,
        conversation: None,
    })
}

/// What an event of the parent conversation tells about subagents. A `PreToolUse` of
/// `invoke_subagent` adds running subagents, with their `Role` as the title and their
/// `TypeName` as the agent: one with the id `<toolCall.id>` when `toolCall.args` is the flat
/// object of one subagent `agy` 1.5.23 sends (seen live), or one per entry of
/// `toolCall.args.Subagents` (the docs' form; the first [`ANTIGRAVITY_SUBAGENTS_MAX`]) with
/// the id `<toolCall.id>/<index>`. A `PostToolUse` of that call with an `error` ends them
/// `Failed` (one without ends none: it fires when the subagent is launched); a `Stop` with
/// `fullyIdle: true` ends every running one `Done`, for a subagent whose own `Stop` was lost.
/// A `Prompt` is never read.
fn subagent_changes(event: &str, payload: &Value, now_ms: u64, changes: &mut Vec<Change>) {
    if event == "Stop" {
        if payload.get("fullyIdle").and_then(Value::as_bool) == Some(true) {
            changes.push(Change::EndRunning {
                status: SubagentStatus::Done,
                ended_ms: now_ms,
            });
        }
        return;
    }
    let Some(call) = payload
        .get("toolCall")
        .filter(|call| text(call.get("name")) == Some(SUBAGENT_TOOL))
    else {
        return;
    };
    // Without the call's id a start could not be matched with its end.
    let Some(raw_id) = text(call.get("id")) else {
        return;
    };
    let (Some(call_id), Some(indexed_id)) = (
        clean(raw_id, SUBAGENT_ID_MAX),
        clean(raw_id, SUBAGENT_ID_MAX - INDEX_ROOM),
    ) else {
        return;
    };
    let args = call.get("args").filter(|args| args.is_object());
    // The docs' array form, when the arguments name it; else the flat form of one subagent.
    let array = args.and_then(|args| args.get("Subagents"));
    let indexed = |index: usize| format!("{indexed_id}/{index}");
    match event {
        "PreToolUse" => match (args, array) {
            (Some(_), Some(specs)) => {
                let specs = specs.as_array().into_iter().flatten();
                for (index, spec) in specs.take(ANTIGRAVITY_SUBAGENTS_MAX).enumerate() {
                    changes.push(launched(indexed(index), spec, now_ms));
                }
            }
            (Some(spec), None) => changes.push(launched(call_id, spec, now_ms)),
            (None, _) => {}
        },
        "PostToolUse" if text(payload.get("error")).is_some() => {
            let failed = |id: String| Change::SubagentEnded {
                id,
                status: SubagentStatus::Failed,
                ended_ms: now_ms,
            };
            // Ending an id that never started changes nothing, so a call that does not
            // repeat its arguments ends every id it can have had.
            if array.is_none() {
                changes.push(failed(call_id));
            }
            if args.is_none() || array.is_some() {
                let count = array
                    .and_then(Value::as_array)
                    .map_or(ANTIGRAVITY_SUBAGENTS_MAX, Vec::len);
                for index in 0..count.min(ANTIGRAVITY_SUBAGENTS_MAX) {
                    changes.push(failed(indexed(index)));
                }
            }
        }
        _ => {}
    }
}

/// The conversation of a subagent whose hooks run in its parent's terminal: the
/// `conversationId` of a payload whose `rootConversationId` (seen on a live `agy` 1.5.23, not
/// in the hooks doc) is a text that is not blank and differs from it. `None` for the parent's
/// own events (`rootConversationId` equal to `conversationId`) and for a payload without the
/// field, which deck reads as the parent's, as before the field was seen.
pub fn antigravity_subagent_conversation(payload: &Value) -> Option<&str> {
    let root = text(payload.get("rootConversationId"))?;
    text(payload.get("conversationId")).filter(|conversation| *conversation != root)
}

/// The parent's conversation of a subagent's event ([`antigravity_subagent_conversation`]):
/// its `rootConversationId`, the session id its report is sent with.
pub fn antigravity_root_conversation(payload: &Value) -> Option<&str> {
    antigravity_subagent_conversation(payload)?;
    text(payload.get("rootConversationId"))
}

/// What an event of a subagent's own conversation ([`antigravity_subagent_conversation`])
/// tells the parent's agent column, as [`Change::Conversation`]s keyed by that conversation:
/// `SessionStart` starts it at `now_ms` (the daemon binds it to the oldest running subagent
/// without one, subagents start in launch order); on `PostInvocation` and `Stop` `turn`, the
/// last model reply of the subagent's own transcript, gives its tokens and its model (in the
/// short form of [`short_model`], else the event's `modelName`); a `Stop` with
/// `fullyIdle: true` ends it: `Failed` when its `terminationReason` is `ERROR`, `Stopped` when
/// it is `USER_CANCELED`, else `Done`. Nothing of the parent's title, context, provider or MCP
/// servers is in it, and nothing else of the payload is read. `None` for the parent's events,
/// another event, or nothing to tell.
pub fn reduce_antigravity_subagent(
    event: &str,
    payload: &Value,
    turn: Option<&AntigravityTurn>,
    now_ms: u64,
) -> Option<Update> {
    let conversation = clean(antigravity_subagent_conversation(payload)?, SUBAGENT_ID_MAX)?;
    let step = |step| Change::Conversation {
        conversation: conversation.clone(),
        step,
    };
    let mut changes = Vec::new();
    if event == "SessionStart" {
        changes.push(step(ConversationStep::Started { started_ms: now_ms }));
    }
    if antigravity_reads_transcript(event) {
        let model = turn
            .and_then(|t| t.model.as_deref())
            .or_else(|| text(payload.get("modelName")))
            .and_then(|model| clean(&short_model(model), SUBAGENT_TEXT_MAX));
        let tokens = turn.map(|t| t.used);
        if model.is_some() || tokens.is_some() {
            changes.push(step(ConversationStep::Turn { model, tokens }));
        }
    }
    if event == "Stop" && payload.get("fullyIdle").and_then(Value::as_bool) == Some(true) {
        let status = match payload.get("terminationReason").and_then(Value::as_str) {
            Some("ERROR") => SubagentStatus::Failed,
            Some("USER_CANCELED") => SubagentStatus::Stopped,
            _ => SubagentStatus::Done,
        };
        changes.push(step(ConversationStep::Ended {
            status,
            ended_ms: now_ms,
        }));
    }
    (!changes.is_empty()).then_some(Update { changes })
}

/// What an Antigravity hook event tells the agent column, or `None` when it tells nothing
/// (an event deck installs no hook for, a payload that is not an object): the tokens of
/// `turn` (the transcript's last model reply) on `PostInvocation` and `Stop`; the payload's
/// `modelName` as the model, as Antigravity names it, or `turn`'s when the event gave none;
/// the subagents of an `invoke_subagent` call ([`subagent_changes`]); and on `SessionStart`
/// and `Stop` the MCP servers of `mcp`, the global and the workspace's `mcp_config.json`
/// ([`antigravity_mcp`]). Nothing else of the payload is read. `now_ms` is when the event
/// began: a subagent's start or end. An event of a subagent's own conversation
/// ([`antigravity_subagent_conversation`]) gives nothing here: [`reduce_antigravity_subagent`]
/// reads it.
pub fn reduce_antigravity_hook(
    event: &str,
    payload: &Value,
    turn: Option<&AntigravityTurn>,
    mcp: Option<(&McpFile, &McpFile)>,
    now_ms: u64,
) -> Option<Update> {
    if !payload.is_object()
        || !hook_events(AgentKind::Antigravity).contains(&event)
        || antigravity_subagent_conversation(payload).is_some()
    {
        return None;
    }
    let turn = turn.filter(|_| antigravity_reads_transcript(event));
    let mut changes = Vec::new();
    if let Some(turn) = turn {
        let used = turn.used;
        changes.push(Change::Context(Some(Context { used, window: 0 })));
    }
    let model = text(payload.get("modelName"))
        .or_else(|| turn.and_then(|t| t.model.as_deref()))
        .and_then(|model| clean(model, NAME_MAX));
    if model.is_some() {
        changes.push(Change::Provider(Some(Provider {
            name: Some(ANTIGRAVITY_PROVIDER.to_string()),
            model,
            effort: None,
            id: None,
        })));
    }
    subagent_changes(event, payload, now_ms, &mut changes);
    if let Some((global, workspace)) = mcp.filter(|_| antigravity_reads_mcp(event)) {
        changes.push(Change::Mcp(antigravity_mcp(global, workspace)));
    }
    (!changes.is_empty()).then_some(Update { changes })
}

/// A run of ASCII digits of `text` as a number.
fn digits(text: &str, range: std::ops::Range<usize>) -> Option<i64> {
    let part = text.get(range)?;
    if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    part.parse().ok()
}

/// The days from 1 Jan 1970 to a date of the Gregorian calendar.
fn days_from_epoch(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let month_from_march = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_from_march + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// An RFC 3339 instant (`2026-12-13T07:18:33Z`, with a fraction of a second or a `±hh:mm`
/// offset too) in Unix milliseconds; `None` for anything else and for a time before 1970.
pub(super) fn rfc3339_ms(text: &str) -> Option<u64> {
    let at = |index: usize| text.as_bytes().get(index).copied();
    let (year, month, day) = (
        digits(text, 0..4)?,
        digits(text, 5..7)?,
        digits(text, 8..10)?,
    );
    let (hour, minute, second) = (
        digits(text, 11..13)?,
        digits(text, 14..16)?,
        digits(text, 17..19)?,
    );
    let separated = at(4) == Some(b'-')
        && at(7) == Some(b'-')
        && matches!(at(10), Some(b'T' | b't' | b' '))
        && at(13) == Some(b':')
        && at(16) == Some(b':');
    let in_range = (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 23
        && minute <= 59
        && second <= 60;
    if !separated || !in_range {
        return None;
    }
    let mut rest = text.get(19..)?;
    let mut millis = 0;
    if let Some(fraction) = rest.strip_prefix('.') {
        let count = fraction.bytes().take_while(u8::is_ascii_digit).count();
        if count == 0 {
            return None;
        }
        // The first three digits, as if there were three.
        let kept: String = fraction.chars().take(count.min(3)).collect();
        millis = digits(&format!("{kept:0<3}"), 0..3)?;
        rest = fraction.get(count..)?;
    }
    let offset_minutes = match rest {
        "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first() {
                Some(b'+') => 1,
                Some(b'-') => -1,
                _ => return None,
            };
            if rest.len() != 6 || rest.as_bytes().get(3) != Some(&b':') {
                return None;
            }
            sign * (digits(rest, 1..3)? * 60 + digits(rest, 4..6)?)
        }
    };
    let seconds = days_from_epoch(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second
        - offset_minutes * 60;
    u64::try_from(seconds * 1000 + millis).ok()
}

/// One bucket of a usage group, when it is a limit in force: its label is the window (`5h`;
/// `weekly` is `7d`; another one cut to [`USAGE_WINDOW_MAX`] characters) and the group's
/// first word.
fn usage_bucket(bucket: &Value, group: Option<&str>) -> Option<Meter> {
    if bucket.get("disabled").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let remaining = bucket
        .get("remaining_fraction")
        .and_then(Value::as_f64)
        .filter(|fraction| (0.0..=1.0).contains(fraction))?;
    let window = text(bucket.get("window")).map(|window| match window {
        "weekly" => "7d".to_string(),
        other => other.chars().take(USAGE_WINDOW_MAX).collect(),
    });
    let label = match (window, group) {
        (Some(window), Some(group)) => format!("{window} {group}"),
        (Some(window), None) => window,
        (None, Some(group)) => group.to_string(),
        (None, None) => return None,
    };
    Some(Meter {
        label: clean(&label, METER_LABEL_MAX)?,
        // The used share of a remaining one; between 0 and 100, so it fits.
        percent: ((1.0 - remaining) * 100.0) as f32,
        resets_at_ms: text(bucket.get("reset_time")).and_then(rfc3339_ms),
        reset_text: None,
    })
}

/// The usage limits in the JSON `agy usage --json` prints: one meter per bucket of
/// `command.data.groups[].buckets[]` that is not `disabled` and has a `remaining_fraction`
/// between 0 and 1, with `percent = (1 - remaining_fraction) × 100`, its `reset_time`
/// (RFC 3339) as the reset and the label of [`usage_bucket`] (`7d Gemini`, `5h Claude`). The
/// highest percents come first, and at most [`METERS_MAX`] are kept. A field it does not
/// know is ignored. `None` when the top-level `status` is not `SUCCESS`, when there is no
/// group, and when buckets that are not `disabled` are there and none of them gave a meter:
/// that is an output deck cannot read (a field was renamed), not an account without limits.
/// Without any bucket in force the answer is an empty list.
pub fn parse_agy_usage(json: &str) -> Option<Vec<Meter>> {
    let doc: Value = serde_json::from_str(json).ok()?;
    if doc.get("status").and_then(Value::as_str) != Some("SUCCESS") {
        return None;
    }
    let groups = doc.get("command")?.get("data")?.get("groups")?;
    let groups = groups.as_array().filter(|groups| !groups.is_empty())?;
    let mut meters = Vec::new();
    let mut in_force = false;
    for group in groups {
        let word = text(group.get("name")).and_then(|name| name.split_whitespace().next());
        let buckets = group.get("buckets").and_then(Value::as_array);
        for bucket in buckets.into_iter().flatten() {
            in_force |= bucket.get("disabled").and_then(Value::as_bool) != Some(true);
            meters.extend(usage_bucket(bucket, word));
        }
    }
    if in_force && meters.is_empty() {
        return None;
    }
    // A stable sort: equal shares keep the order of the output.
    meters.sort_by(|a, b| b.percent.total_cmp(&a.percent));
    meters.truncate(METERS_MAX);
    Some(meters)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::AgentInfo;
    use super::*;

    /// The common fields of the hooks reference's example payloads.
    fn payload(event: &str, extra: Value) -> Value {
        let mut doc = json!({
            "hookEventName": event,
            "cwd": "/workspace/project",
            "conversationId": "ec33ebf9-0cba-4100-8142-c61503f6c587",
            "workspacePaths": ["/workspace/project"],
            "transcriptPath": "~/.gemini/antigravity/brain/ec33ebf9-0cba-4100-8142-c61503f6c587/.system_generated/logs/transcript.jsonl",
            "artifactDirectoryPath": "~/.gemini/antigravity/brain/ec33ebf9-0cba-4100-8142-c61503f6c587",
            "modelName": "gemini-3.6-flash-medium",
        });
        if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        doc
    }

    fn provider(model: &str) -> Change {
        Change::Provider(Some(Provider {
            name: Some("Google".into()),
            model: Some(model.into()),
            effort: None,
            id: None,
        }))
    }

    fn changes(event: &str, payload: &Value) -> Vec<Change> {
        reduce_antigravity_hook(event, payload, None, None, 50)
            .map(|u| u.changes)
            .unwrap_or_default()
    }

    /// The `invoke_subagent` call of the tests: two subagents.
    fn invoke() -> Value {
        json!({
            "id": "toolu_01",
            "name": "invoke_subagent",
            "args": {"Subagents": [
                {"Prompt": "PROMPT-SECRET one", "Role": "Review the parser", "TypeName": "reviewer"},
                {"Prompt": "PROMPT-SECRET two", "Role": "Write the tests", "TypeName": "worker",
                 "Workspace": "/work/WORKSPACE-SECRET"},
            ]},
        })
    }

    fn sub(id: &str, title: &str, agent: &str) -> Subagent {
        Subagent {
            id: id.into(),
            depth: 0,
            title: Some(title.into()),
            agent: Some(agent.into()),
            model: None,
            effort: None,
            tokens: None,
            status: SubagentStatus::Running,
            started_ms: 50,
            ended_ms: None,
            conversation: None,
        }
    }

    #[test]
    fn every_installed_event_gives_the_model_as_antigravity_names_it() {
        for event in hook_events(AgentKind::Antigravity) {
            assert_eq!(
                changes(event, &payload(event, json!({}))).first().cloned(),
                Some(provider("gemini-3.6-flash-medium")),
                "{event}"
            );
        }
        // Without a model, with a blank one or with one of another type: nothing to send.
        for extra in [
            json!({"modelName": null}),
            json!({"modelName": " \n"}),
            json!({"modelName": 7}),
            json!({"modelName": {"id": "gemini"}}),
        ] {
            let doc = payload("PreInvocation", extra);
            assert_eq!(
                reduce_antigravity_hook("PreInvocation", &doc, None, None, 50),
                None,
                "{doc}"
            );
        }
        // An event deck installs no hook for, and a payload that is not an object.
        let doc = payload("Notification", json!({}));
        for event in ["Notification", "SessionEnd", "UserPromptSubmit", ""] {
            assert_eq!(
                reduce_antigravity_hook(event, &doc, None, None, 50),
                None,
                "{event}"
            );
        }
        for doc in [json!("text"), json!([1]), Value::Null] {
            assert_eq!(reduce_antigravity_hook("Stop", &doc, None, None, 50), None);
        }
        // The name is within the bounds the daemon keeps.
        let long = payload("Stop", json!({"modelName": "m".repeat(500)}));
        assert_eq!(changes("Stop", &long), [provider(&"m".repeat(NAME_MAX))]);
    }

    #[test]
    fn an_invoke_subagent_call_adds_one_running_subagent_per_entry() {
        let doc = payload("PreToolUse", json!({"toolCall": invoke(), "stepIdx": 19}));
        let update = reduce_antigravity_hook("PreToolUse", &doc, None, None, 50).unwrap();
        assert_eq!(
            update.changes,
            [
                provider("gemini-3.6-flash-medium"),
                Change::Subagent(sub("toolu_01/0", "Review the parser", "reviewer")),
                Change::Subagent(sub("toolu_01/1", "Write the tests", "worker")),
            ]
        );
        // Neither a prompt nor a subagent's workspace is in the update.
        assert!(!format!("{update:?}").contains("SECRET"), "{update:?}");
        // Another tool, a call without an id and one without a list add none.
        for call in [
            json!({"id": "toolu_01", "name": "run_command", "args": invoke()["args"]}),
            json!({"name": "invoke_subagent", "args": invoke()["args"]}),
            json!({"id": " ", "name": "invoke_subagent", "args": invoke()["args"]}),
            json!({"id": "toolu_01", "name": "invoke_subagent"}),
            json!({"id": "toolu_01", "name": "invoke_subagent", "args": {"Subagents": "two"}}),
            json!("invoke_subagent"),
        ] {
            let doc = payload("PreToolUse", json!({"toolCall": call}));
            assert_eq!(
                changes("PreToolUse", &doc),
                [provider("gemini-3.6-flash-medium")],
                "{doc}"
            );
        }
        // An entry without its fields, or of another type, is still a subagent.
        let bare = json!({"id": "t2", "name": "invoke_subagent", "args": {"Subagents": [
            {"Role": 7, "TypeName": " "}, "text", {"Role": "The third"},
        ]}});
        let doc = payload("PreToolUse", json!({"toolCall": bare, "modelName": null}));
        let nameless = |id: &str| Subagent {
            title: None,
            agent: None,
            ..sub(id, "", "")
        };
        assert_eq!(
            changes("PreToolUse", &doc),
            [
                Change::Subagent(nameless("t2/0")),
                Change::Subagent(nameless("t2/1")),
                Change::Subagent(Subagent {
                    title: Some("The third".into()),
                    ..nameless("t2/2")
                }),
            ]
        );
    }

    #[test]
    fn at_most_sixteen_subagents_of_a_call_are_read_within_their_bounds() {
        let specs: Vec<Value> = (0..40)
            .map(|n| json!({"Role": format!("{}\nsecond line", "r".repeat(500)), "TypeName": format!("type-{n}")}))
            .collect();
        let call = json!({
            "id": "i".repeat(500), "name": "invoke_subagent", "args": {"Subagents": specs},
        });
        let doc = payload("PreToolUse", json!({"toolCall": call, "modelName": null}));
        let sent = changes("PreToolUse", &doc);
        assert_eq!(sent.len(), ANTIGRAVITY_SUBAGENTS_MAX);
        let mut ids = Vec::new();
        for (index, change) in sent.iter().enumerate() {
            let Change::Subagent(subagent) = change else {
                panic!("not a subagent: {change:?}");
            };
            // The index is kept whole at the end of a long id, so no two ids are the same.
            assert!(subagent.id.chars().count() <= SUBAGENT_ID_MAX);
            assert!(
                subagent.id.ends_with(&format!("/{index}")),
                "{}",
                subagent.id
            );
            assert_eq!(subagent.title, Some("r".repeat(SUBAGENT_TEXT_MAX)));
            assert_eq!(subagent.agent, Some(format!("type-{index}")));
            ids.push(subagent.id.clone());
        }
        ids.dedup();
        assert_eq!(ids.len(), ANTIGRAVITY_SUBAGENTS_MAX);
        // The daemon keeps every one of them as it was sent.
        let mut info = AgentInfo::default();
        info.apply(&Update { changes: sent }, 50);
        assert_eq!(
            info.subagents
                .unwrap_or_default()
                .into_iter()
                .map(|s| s.id)
                .collect::<Vec<_>>(),
            ids
        );
    }

    #[test]
    fn a_failed_call_ends_its_subagents_and_a_successful_one_ends_none() {
        let ended = |id: &str| Change::SubagentEnded {
            id: id.into(),
            status: SubagentStatus::Failed,
            ended_ms: 50,
        };
        let post = |extra: Value| {
            let mut doc = payload("PostToolUse", json!({"toolCall": invoke(), "stepIdx": 5}));
            if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
                doc.extend(extra);
            }
            let update = reduce_antigravity_hook("PostToolUse", &doc, None, None, 50);
            assert!(!format!("{update:?}").contains("SECRET"), "{update:?}");
            update.map(|u| u.changes).unwrap_or_default()
        };
        assert_eq!(
            post(json!({"error": "exit status 1: ERROR-SECRET"})),
            [
                provider("gemini-3.6-flash-medium"),
                ended("toolu_01/0"),
                ended("toolu_01/1"),
            ]
        );
        // Without an error, with an empty one (the docs: "Empty if successful") or with one
        // of another type the call did not fail: the subagents keep running.
        for extra in [
            json!({}),
            json!({"error": ""}),
            json!({"error": " "}),
            json!({"error": null}),
            json!({"error": false}),
        ] {
            assert_eq!(post(extra), [provider("gemini-3.6-flash-medium")]);
        }
        // A failed call of another tool ends none.
        let other = json!({"id": "toolu_01", "name": "run_command", "args": {}});
        assert_eq!(
            post(json!({"error": "exit status 1", "toolCall": other})),
            [provider("gemini-3.6-flash-medium")]
        );
        // A failed call that does not repeat its arguments ends every id it can have had: the
        // flat form's and each index of the array form's.
        let bare = json!({"id": "toolu_01", "name": "invoke_subagent"});
        let sent = post(json!({"error": "failed", "toolCall": bare}));
        assert_eq!(sent.len(), 2 + ANTIGRAVITY_SUBAGENTS_MAX);
        assert_eq!(sent.get(1), Some(&ended("toolu_01")));
        assert_eq!(sent.get(2), Some(&ended("toolu_01/0")));
        assert_eq!(sent.last(), Some(&ended("toolu_01/15")));
        // The flat form of `agy` 1.5.23 ends its one subagent, by the call's id.
        let flat = json!({"id": "toolu_02", "name": "invoke_subagent", "args": {
            "Prompt": "PROMPT-SECRET", "Role": "Review the parser", "TypeName": "reviewer",
        }});
        assert_eq!(
            post(json!({"error": "quota", "toolCall": flat})),
            [provider("gemini-3.6-flash-medium"), ended("toolu_02")]
        );
    }

    /// An `invoke_subagent` call as `agy` 1.5.23 sends it: one subagent, flat arguments.
    fn flat(id: &str, role: &str, kind: &str) -> Value {
        json!({"id": id, "name": "invoke_subagent", "args": {
            "Prompt": "PROMPT-SECRET", "Role": role, "TypeName": kind,
        }})
    }

    #[test]
    fn a_call_with_flat_arguments_adds_one_subagent_with_the_calls_id() {
        let doc = payload(
            "PreToolUse",
            json!({"toolCall": flat("toolu_01", "Review the parser", "reviewer")}),
        );
        let update = reduce_antigravity_hook("PreToolUse", &doc, None, None, 50).unwrap();
        assert_eq!(
            update.changes,
            [
                provider("gemini-3.6-flash-medium"),
                Change::Subagent(sub("toolu_01", "Review the parser", "reviewer")),
            ]
        );
        assert!(!format!("{update:?}").contains("SECRET"), "{update:?}");
        // Flat arguments without a role or a type are still one subagent; the call's whole
        // id is kept, up to the bound of an id.
        let long = "i".repeat(500);
        let bare = json!({"id": long, "name": "invoke_subagent", "args": {"Prompt": "x"}});
        let doc = payload("PreToolUse", json!({"toolCall": bare, "modelName": null}));
        assert_eq!(
            changes("PreToolUse", &doc),
            [Change::Subagent(Subagent {
                title: None,
                agent: None,
                ..sub(&"i".repeat(SUBAGENT_ID_MAX), "", "")
            })]
        );
        // Its launch is no end: a `PostToolUse` without an error ends nothing.
        let post = payload(
            "PostToolUse",
            json!({"toolCall": flat("toolu_01", "Review the parser", "reviewer"), "error": ""}),
        );
        assert_eq!(
            changes("PostToolUse", &post),
            [provider("gemini-3.6-flash-medium")]
        );
    }

    /// A payload of the conversation `id` whose root is `root`, as `agy` 1.5.23 sends it.
    fn of(event: &str, id: &str, root: &str, extra: Value) -> Value {
        let mut doc = payload(
            event,
            json!({"conversationId": id, "rootConversationId": root, "lastUserInput": ""}),
        );
        if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        doc
    }

    #[test]
    fn a_subagents_own_events_are_told_apart_by_their_root_conversation() {
        // The parent's own events: the same id, or no root at all (an `agy` without it).
        let parent = of("PreInvocation", "p1", "p1", json!({}));
        assert_eq!(antigravity_subagent_conversation(&parent), None);
        assert_eq!(antigravity_root_conversation(&parent), None);
        assert_eq!(
            antigravity_subagent_conversation(&payload("Stop", json!({}))),
            None
        );
        // A subagent's: its own id, and the parent's as its root.
        let child = of("SessionStart", "c1", "p1", json!({}));
        assert_eq!(antigravity_subagent_conversation(&child), Some("c1"));
        assert_eq!(antigravity_root_conversation(&child), Some("p1"));
        // A root that is blank or of another type, or no id of its own: the parent's.
        for (id, root) in [
            (json!("c1"), json!("")),
            (json!("c1"), json!(" ")),
            (json!("c1"), json!(7)),
            (json!("c1"), Value::Null),
            (Value::Null, json!("p1")),
            (json!(""), json!("p1")),
        ] {
            let doc = json!({"conversationId": id, "rootConversationId": root});
            assert_eq!(antigravity_subagent_conversation(&doc), None, "{doc}");
        }
        // The parent's reducer reads none of a subagent's events, whatever they carry.
        let turn = AntigravityTurn {
            used: 10,
            model: Some("gemini-3.6-flash-medium".into()),
        };
        let files = (McpFile::Missing, McpFile::Missing);
        for event in hook_events(AgentKind::Antigravity) {
            let doc = of(
                event,
                "c1",
                "p1",
                json!({"toolCall": flat("t9", "Nested", "worker"), "fullyIdle": true}),
            );
            let mcp = Some((&files.0, &files.1));
            assert_eq!(
                reduce_antigravity_hook(event, &doc, Some(&turn), mcp, 50),
                None,
                "{event}"
            );
            // And the subagent's reducer none of the parent's.
            let parent = of(event, "p1", "p1", json!({"fullyIdle": true}));
            assert_eq!(
                reduce_antigravity_subagent(event, &parent, Some(&turn), 50),
                None
            );
        }
    }

    fn step(conversation: &str, step: ConversationStep) -> Change {
        Change::Conversation {
            conversation: conversation.into(),
            step,
        }
    }

    fn sub_changes(event: &str, doc: &Value, turn: Option<&AntigravityTurn>) -> Vec<Change> {
        reduce_antigravity_subagent(event, doc, turn, 70)
            .map(|u| u.changes)
            .unwrap_or_default()
    }

    #[test]
    fn a_subagents_events_tell_its_start_its_turns_and_its_end() {
        let turn = AntigravityTurn {
            used: 13_090,
            model: Some("claude-sonnet-5-5-medium".into()),
        };
        let started = step("c1", ConversationStep::Started { started_ms: 70 });
        assert_eq!(
            sub_changes(
                "SessionStart",
                &of("SessionStart", "c1", "p1", json!({})),
                None
            ),
            [started]
        );
        // A model call: its tokens and its model, in the short form, from its own transcript;
        // without a transcript the event's model alone.
        let filled = step(
            "c1",
            ConversationStep::Turn {
                model: Some("Sonnet 5.5 Medium".into()),
                tokens: Some(13_090),
            },
        );
        let post = of("PostInvocation", "c1", "p1", json!({}));
        assert_eq!(
            sub_changes("PostInvocation", &post, Some(&turn)),
            std::slice::from_ref(&filled)
        );
        assert_eq!(
            sub_changes("PostInvocation", &post, None),
            [step(
                "c1",
                ConversationStep::Turn {
                    model: Some("gemini-3.6-flash-medium".into()),
                    tokens: None,
                },
            )]
        );
        // A fully idle `Stop` ends it, after its last turn; how is its termination reason.
        for (reason, status) in [
            (json!("NO_TOOL_CALL"), SubagentStatus::Done),
            (json!("ERROR"), SubagentStatus::Failed),
            (json!("USER_CANCELED"), SubagentStatus::Stopped),
            (json!("MAX_INVOCATIONS"), SubagentStatus::Done),
            (Value::Null, SubagentStatus::Done),
        ] {
            let stop = of(
                "Stop",
                "c1",
                "p1",
                json!({"fullyIdle": true, "terminationReason": reason}),
            );
            let ended = step(
                "c1",
                ConversationStep::Ended {
                    status,
                    ended_ms: 70,
                },
            );
            assert_eq!(
                sub_changes("Stop", &stop, Some(&turn)),
                [filled.clone(), ended],
                "{reason}"
            );
        }
        // One that is not fully idle only tells its turn.
        let busy = of("Stop", "c1", "p1", json!({"fullyIdle": false}));
        assert_eq!(sub_changes("Stop", &busy, Some(&turn)), [filled]);
        // Its other events tell nothing; neither does a turn without a model or tokens.
        for event in ["PreInvocation", "PreToolUse", "PostToolUse", "Notification"] {
            let doc = of(event, "c1", "p1", json!({"toolCall": flat("t9", "N", "w")}));
            assert_eq!(sub_changes(event, &doc, Some(&turn)), [], "{event}");
        }
        let bare = of("PostInvocation", "c1", "p1", json!({"modelName": null}));
        assert_eq!(sub_changes("PostInvocation", &bare, None), []);
        // Nothing of the parent's parts, of the payload's paths or of a prompt is in it.
        let noisy = of(
            "Stop",
            "c1",
            "p1",
            json!({"fullyIdle": true, "cwd": "/work/MARKER-SECRET",
                "lastUserInput": "MARKER-SECRET", "error": "MARKER-SECRET"}),
        );
        let sent = sub_changes("Stop", &noisy, Some(&turn));
        assert!(!format!("{sent:?}").contains("SECRET"), "{sent:?}");
        assert!(
            sent.iter()
                .all(|c| matches!(c, Change::Conversation { .. }))
        );
    }

    /// The rows of an info: id, status, bound conversation, model, tokens.
    type Row = (
        String,
        SubagentStatus,
        Option<String>,
        Option<String>,
        Option<u64>,
    );

    fn rows(info: &AgentInfo) -> Vec<Row> {
        info.subagents
            .iter()
            .flatten()
            .map(|s| {
                (
                    s.id.clone(),
                    s.status,
                    s.conversation.clone(),
                    s.model.clone(),
                    s.tokens,
                )
            })
            .collect()
    }

    #[test]
    fn the_live_sequence_of_two_subagents_runs_through_an_info() {
        let mut info = AgentInfo::new(AgentKind::Antigravity);
        let turn = |used: u64| AntigravityTurn {
            used,
            model: Some("gemini-3.6-flash-medium".into()),
        };
        let parent = |info: &mut AgentInfo, event: &str, extra: Value, at: u64| {
            let doc = of(event, "p1", "p1", extra);
            if let Some(update) = reduce_antigravity_hook(event, &doc, Some(&turn(100)), None, at) {
                info.apply(&update, at);
            }
        };
        let child = |info: &mut AgentInfo, id: &str, event: &str, extra: Value, used, at| {
            let doc = of(event, id, "p1", extra);
            let turn = turn(used);
            if let Some(update) = reduce_antigravity_subagent(event, &doc, Some(&turn), at) {
                info.apply(&update, at);
            }
        };
        let running = SubagentStatus::Running;
        let gemini = || Some("gemini-3.6-flash-medium".to_string());
        // The parent launches two subagents, one call each.
        parent(&mut info, "SessionStart", json!({}), 1);
        let call = |id, role| json!({"toolCall": flat(id, role, "worker")});
        parent(&mut info, "PreToolUse", call("t1", "First"), 2);
        parent(&mut info, "PostToolUse", call("t1", "First"), 3);
        parent(&mut info, "PreToolUse", call("t2", "Second"), 4);
        parent(&mut info, "PostToolUse", call("t2", "Second"), 5);
        parent(&mut info, "PostInvocation", json!({}), 6);
        let context = info.context;
        let provider = info.provider.clone();
        // A conversation that never started tells nothing.
        child(&mut info, "c9", "PostInvocation", json!({}), 9, 7);
        assert_eq!(
            rows(&info),
            [
                ("t1".into(), running, None, None, None),
                ("t2".into(), running, None, None, None),
            ]
        );
        // They start in launch order, and their events interleave.
        child(&mut info, "c1", "SessionStart", json!({}), 0, 8);
        child(&mut info, "c2", "SessionStart", json!({}), 0, 9);
        child(&mut info, "c1", "SessionStart", json!({}), 0, 10);
        child(&mut info, "c2", "PostInvocation", json!({}), 222, 11);
        child(&mut info, "c1", "PostInvocation", json!({}), 111, 12);
        assert_eq!(
            rows(&info),
            [
                ("t1".into(), running, Some("c1".into()), gemini(), Some(111)),
                ("t2".into(), running, Some("c2".into()), gemini(), Some(222)),
            ]
        );
        // The parent's first `Stop` comes while they run: it ends none.
        parent(&mut info, "Stop", json!({"fullyIdle": false}), 13);
        let stop = |reason: &str| json!({"fullyIdle": true, "terminationReason": reason});
        child(&mut info, "c1", "Stop", stop("NO_TOOL_CALL"), 112, 14);
        assert_eq!(
            rows(&info)[0],
            (
                "t1".into(),
                SubagentStatus::Done,
                Some("c1".into()),
                gemini(),
                Some(112)
            )
        );
        assert_eq!(rows(&info)[1].1, running);
        child(&mut info, "c2", "Stop", stop("ERROR"), 223, 15);
        // A late event of one that ended changes its numbers, not its end.
        child(&mut info, "c1", "Stop", stop("USER_CANCELED"), 113, 16);
        let list = info.subagents.clone().unwrap_or_default();
        assert_eq!(
            list.iter()
                .map(|s| (s.status, s.started_ms, s.ended_ms))
                .collect::<Vec<_>>(),
            [
                (SubagentStatus::Done, 2, Some(14)),
                (SubagentStatus::Failed, 4, Some(15)),
            ]
        );
        // The parent's own parts were not touched by any of it.
        assert_eq!((info.context, info.provider.clone()), (context, provider));
        // A subagent that starts with no launched row left gets a row of its own.
        child(&mut info, "c3", "SessionStart", json!({}), 0, 17);
        assert_eq!(
            rows(&info).last().cloned(),
            Some(("c3".into(), running, Some("c3".into()), None, None))
        );
        // The parent's fully idle `Stop` ends what still runs.
        parent(&mut info, "Stop", json!({"fullyIdle": true}), 18);
        assert!(info.subagents.iter().flatten().all(|s| s.status != running));
    }

    #[test]
    fn a_stop_ends_the_running_subagents_only_when_the_agent_is_fully_idle() {
        let stop = |idle: Value| {
            let doc = payload(
                "Stop",
                json!({"fullyIdle": idle, "terminationReason": "NO_TOOL_CALL", "error": ""}),
            );
            changes("Stop", &doc)
        };
        assert_eq!(
            stop(json!(true)),
            [
                provider("gemini-3.6-flash-medium"),
                Change::EndRunning {
                    status: SubagentStatus::Done,
                    ended_ms: 50,
                },
            ]
        );
        for idle in [json!(false), json!("true"), json!(1), Value::Null] {
            assert_eq!(stop(idle), [provider("gemini-3.6-flash-medium")]);
        }
        // No other event ends them, whatever it says.
        for event in [
            "SessionStart",
            "PreInvocation",
            "PostInvocation",
            "PostToolUse",
        ] {
            let doc = payload(event, json!({"fullyIdle": true}));
            assert_eq!(changes(event, &doc), [provider("gemini-3.6-flash-medium")]);
        }
    }

    #[test]
    fn the_subagent_events_run_through_an_info() {
        let mut info = AgentInfo::default();
        let mut feed = |event: &str, extra: Value, at: u64| {
            let update = reduce_antigravity_hook(event, &payload(event, extra), None, None, at);
            info.apply(&update.unwrap(), at);
            info.subagents
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|s| (s.id, s.status, s.started_ms, s.ended_ms))
                .collect::<Vec<_>>()
        };
        let running = |id: &str, at: u64| (id.to_string(), SubagentStatus::Running, at, None);
        let list = feed("PreToolUse", json!({"toolCall": invoke()}), 100);
        assert_eq!(
            list,
            [running("toolu_01/0", 100), running("toolu_01/1", 100)]
        );
        // The call returned without an error: nobody says the subagents are done yet.
        let list = feed(
            "PostToolUse",
            json!({"toolCall": invoke(), "error": ""}),
            200,
        );
        assert_eq!(
            list,
            [running("toolu_01/0", 100), running("toolu_01/1", 100)]
        );
        // A second call fails: only its own subagents end.
        let mut second = invoke();
        second["id"] = "toolu_02".into();
        feed("PreToolUse", json!({"toolCall": second.clone()}), 300);
        let list = feed(
            "PostToolUse",
            json!({"toolCall": second, "error": "quota"}),
            400,
        );
        let failed = |id: &str| (id.to_string(), SubagentStatus::Failed, 300, Some(400));
        assert_eq!(
            list,
            [
                running("toolu_01/0", 100),
                running("toolu_01/1", 100),
                failed("toolu_02/0"),
                failed("toolu_02/1"),
            ]
        );
        // The turn ends with background work left: they keep running. Then it is fully idle.
        let list = feed("Stop", json!({"fullyIdle": false}), 500);
        assert_eq!(list.first(), Some(&running("toolu_01/0", 100)));
        let list = feed("Stop", json!({"fullyIdle": true}), 600);
        let done = |id: &str| (id.to_string(), SubagentStatus::Done, 100, Some(600));
        assert_eq!(
            list,
            [
                done("toolu_01/0"),
                done("toolu_01/1"),
                failed("toolu_02/0"),
                failed("toolu_02/1"),
            ]
        );
    }

    #[test]
    fn the_transcript_gives_the_context_and_the_model_the_event_lacks() {
        let turn = AntigravityTurn {
            used: 691_487,
            model: Some("claude-sonnet-5-5-medium".into()),
        };
        let context = Change::Context(Some(Context {
            used: 691_487,
            window: 0,
        }));
        // The event's model wins; the transcript's is for an event without one.
        for event in ["PostInvocation", "Stop"] {
            let got =
                reduce_antigravity_hook(event, &payload(event, json!({})), Some(&turn), None, 50);
            assert_eq!(
                got.map(|u| u.changes),
                Some(vec![context.clone(), provider("gemini-3.6-flash-medium")]),
                "{event}"
            );
            let bare = payload(event, json!({"modelName": null}));
            let got = reduce_antigravity_hook(event, &bare, Some(&turn), None, 50);
            assert_eq!(
                got.map(|u| u.changes),
                Some(vec![context.clone(), provider("claude-sonnet-5-5-medium")]),
                "{event}"
            );
        }
        // A reply without a model gives the context alone.
        let anonymous = AntigravityTurn {
            used: 5,
            model: None,
        };
        let bare = payload("Stop", json!({"modelName": null}));
        assert_eq!(
            reduce_antigravity_hook("Stop", &bare, Some(&anonymous), None, 50).map(|u| u.changes),
            Some(vec![Change::Context(Some(Context { used: 5, window: 0 }))])
        );
        // Only `PostInvocation` and `Stop` read the transcript.
        for (event, read) in [
            ("PostInvocation", true),
            ("Stop", true),
            ("SessionStart", false),
            ("PreInvocation", false),
            ("PreToolUse", false),
            ("PostToolUse", false),
        ] {
            assert_eq!(antigravity_reads_transcript(event), read, "{event}");
            let bare = payload(event, json!({"modelName": null}));
            let got = reduce_antigravity_hook(event, &bare, Some(&turn), None, 50);
            assert_eq!(got.is_some(), read, "{event}");
        }
    }

    fn reply(kind: &str, model: Value, input: Value) -> String {
        json!({
            "type": kind, "model": model, "input_tokens": input,
            "cache_read_tokens": 9166, "output_tokens": 415,
            "content": "CONTENT-SECRET", "thinking": "THINKING-SECRET",
            "tool_calls": [{"name": "run_command", "args": {"CommandLine": "TOOL-SECRET"}}],
        })
        .to_string()
    }

    #[test]
    fn a_model_reply_line_gives_its_input_and_cached_tokens_and_its_model() {
        for kind in ["PLANNER_RESPONSE", "CHECKPOINT"] {
            let line = reply(kind, json!("claude-sonnet-5-5-medium"), json!(691_487));
            let turn = antigravity_turn(line.as_bytes());
            assert_eq!(
                turn,
                Some(AntigravityTurn {
                    used: 691_487 + 9166,
                    model: Some("claude-sonnet-5-5-medium".into()),
                }),
                "{kind}"
            );
            // Nothing else of the line is kept.
            assert!(!format!("{turn:?}").contains("SECRET"));
        }
        // The two calls seen on a live `agy`: the input count leaves the cached part out, so
        // the context is their sum; the output is not added.
        let used = |input: u64, cached: Value| {
            let line = json!({"type": "PLANNER_RESPONSE", "input_tokens": input,
                "cache_read_tokens": cached, "output_tokens": 3});
            antigravity_turn(line.to_string().as_bytes()).map(|t| t.used)
        };
        assert_eq!(used(12_727, json!(0)), Some(12_727));
        assert_eq!(used(2412, json!(10_678)), Some(13_090));
        // No cached count, or a null one, is none cached.
        assert_eq!(used(10, Value::Null), Some(10));
        let bare = json!({"type": "CHECKPOINT", "input_tokens": 10});
        assert_eq!(
            antigravity_turn(bare.to_string().as_bytes()),
            Some(AntigravityTurn {
                used: 10,
                model: None
            })
        );
        // A cached count of another type, or a sum past `u64`, is no reply deck can read.
        for cached in [
            json!("7"),
            json!(-7),
            json!(1.5),
            json!([7]),
            json!(u64::MAX),
        ] {
            assert_eq!(used(10, cached.clone()), None, "{cached}");
        }
    }

    #[test]
    fn a_line_that_is_no_model_reply_or_has_a_field_of_another_type_gives_nothing() {
        // A model of another type: no model, the tokens stay.
        for model in [json!(7), json!(null), json!(" "), json!({"id": "m"})] {
            let line = reply("PLANNER_RESPONSE", model, json!(12));
            assert_eq!(
                antigravity_turn(line.as_bytes()),
                Some(AntigravityTurn {
                    used: 12 + 9166,
                    model: None
                })
            );
        }
        // A count that is not a whole number: the line is no reply deck can read.
        for input in [
            json!("12"),
            json!(-4),
            json!(1.5),
            json!(null),
            json!([12]),
            json!({}),
        ] {
            let line = reply("PLANNER_RESPONSE", json!("m"), input);
            assert_eq!(antigravity_turn(line.as_bytes()), None, "{line}");
        }
        let line = reply("PLANNER_RESPONSE", json!("m"), json!(12));
        let whole = line.as_bytes();
        for other in [
            // Another type, one that only mentions a reply's, and a type of another type.
            &br#"{"type":"USER_INPUT","content":"hello","input_tokens":5}"#[..],
            br#"{"type":"TOOL_RESULT","content":"a PLANNER_RESPONSE","input_tokens":5}"#,
            br#"{"type":["CHECKPOINT"],"input_tokens":5}"#,
            br#"{"kind":"CHECKPOINT","input_tokens":5}"#,
            // Not an object, cut short, empty, not JSON, not UTF-8.
            br#"["PLANNER_RESPONSE", 5]"#,
            br#""CHECKPOINT""#,
            &whole[..whole.len() - 9],
            b"",
            b"CHECKPOINT",
            b"\xff\xfe CHECKPOINT",
        ] {
            assert_eq!(
                antigravity_turn(other),
                None,
                "{}",
                String::from_utf8_lossy(other)
            );
        }
    }

    fn file(json: &Value) -> McpFile {
        McpFile::Content(json.to_string().into_bytes())
    }

    fn server(name: &str, status: McpStatus) -> McpServer {
        McpServer {
            name: name.into(),
            status,
        }
    }

    /// The MCP reference's example, with a disabled server.
    fn global() -> Value {
        json!({"mcpServers": {
            "sqlite-explorer": {
                "command": "node", "args": ["/usr/local/bin/COMMAND-SECRET.js"],
                "env": {"SQLITE_DB_PATH": "/var/data/ENV-SECRET.db"},
            },
            "my-remote-server": {
                "serverUrl": "https://api.example.com/URL-SECRET/",
                "headers": {"Authorization": "Bearer HEADER-SECRET"},
                "disabled": true,
            },
            "context7": {"url": "https://mcp.example.com/URL-SECRET", "disabled": false},
        }})
    }

    #[test]
    fn the_servers_of_a_config_are_enabled_unless_they_say_disabled() {
        use McpStatus::{Disabled, Enabled};
        let servers = antigravity_mcp(&file(&global()), &McpFile::Missing);
        assert_eq!(
            servers,
            Some(vec![
                server("context7", Enabled),
                server("my-remote-server", Disabled),
                server("sqlite-explorer", Enabled),
            ])
        );
        // Nothing but the names and the flag is kept.
        assert!(!format!("{servers:?}").contains("SECRET"), "{servers:?}");
        // The same file as the workspace's.
        assert_eq!(
            antigravity_mcp(&McpFile::Missing, &file(&global())),
            servers
        );
        // Only `true` disables, and an entry that is not an object is no server.
        let odd = json!({"mcpServers": {
            "a": {"disabled": "true"}, "b": {"disabled": 1}, "c": {"disabled": null},
            "d": {}, "e": "npx server", "f": null, "g": ["x"], " ": {},
        }});
        assert_eq!(
            antigravity_mcp(&file(&odd), &McpFile::Missing),
            Some(vec![
                server("a", Enabled),
                server("b", Enabled),
                server("c", Enabled),
                server("d", Enabled),
            ])
        );
    }

    #[test]
    fn a_workspace_server_replaces_a_global_one_of_the_same_name() {
        use McpStatus::{Disabled, Enabled};
        let workspace = json!({"mcpServers": {
            "sqlite-explorer": {"command": "node", "disabled": true},
            "my-remote-server": {"serverUrl": "https://other.example.com/"},
            "grep": {"serverUrl": "https://mcp.grep.app"},
        }});
        assert_eq!(
            antigravity_mcp(&file(&global()), &file(&workspace)),
            Some(vec![
                server("context7", Enabled),
                server("grep", Enabled),
                server("my-remote-server", Enabled),
                server("sqlite-explorer", Disabled),
            ])
        );
    }

    #[test]
    fn no_file_is_no_server_and_a_file_that_is_no_config_is_skipped() {
        use McpStatus::Enabled;
        let bad = |text: &str| McpFile::Content(text.as_bytes().to_vec());
        let good = file(&json!({"mcpServers": {"grep": {}}}));
        let one = Some(vec![server("grep", Enabled)]);
        // No file at all: the agent has no server.
        assert_eq!(
            antigravity_mcp(&McpFile::Missing, &McpFile::Missing),
            Some(vec![])
        );
        // A config without servers, or with a list of another type, has none either.
        for empty in [
            json!({}),
            json!({"mcpServers": {}}),
            json!({"mcpServers": ["grep"]}),
        ] {
            assert_eq!(
                antigravity_mcp(&file(&empty), &McpFile::Missing),
                Some(vec![])
            );
        }
        for invalid in [
            bad("not json"),
            bad(""),
            bad("{\"mcpServers\": {\"grep\": {}"),
            bad("[1, 2]"),
            bad("null"),
            McpFile::Content(vec![0xff, 0xfe]),
            McpFile::Unreadable,
        ] {
            // One invalid file is skipped: the other one's servers are the answer.
            assert_eq!(antigravity_mcp(&invalid, &good), one, "{invalid:?}");
            assert_eq!(antigravity_mcp(&good, &invalid), one, "{invalid:?}");
            // Both invalid, or the only file there is: nothing is known.
            assert_eq!(antigravity_mcp(&invalid, &bad("{")), None, "{invalid:?}");
            assert_eq!(antigravity_mcp(&invalid, &McpFile::Missing), None);
            assert_eq!(antigravity_mcp(&McpFile::Missing, &invalid), None);
        }
    }

    #[test]
    fn at_most_32_servers_are_kept_with_names_within_their_bounds() {
        let many: serde_json::Map<String, Value> = (0..100)
            .map(|n| (format!("server-{n:03}"), json!({})))
            .collect();
        let servers = antigravity_mcp(&file(&json!({"mcpServers": many})), &McpFile::Missing);
        assert_eq!(servers.map(|s| s.len()), Some(MCP_MAX));
        // Which 32 of a longer file are kept is decided by their names, never by their
        // order in the file: a JSON parser may keep that order or sort the keys (deck's
        // binary and this crate's own tests differ in it).
        let reversed: Vec<String> = (0..100)
            .rev()
            .map(|n| format!("\"server-{n:03}\": {{\"disabled\": {}}}", n % 2 == 1))
            .collect();
        let text = format!("{{\"mcpServers\": {{{}}}}}", reversed.join(", "));
        let first: Vec<McpServer> = (0..MCP_MAX)
            .map(|n| {
                let status = if n % 2 == 1 {
                    McpStatus::Disabled
                } else {
                    McpStatus::Enabled
                };
                server(&format!("server-{n:03}"), status)
            })
            .collect();
        let long = McpFile::Content(text.into_bytes());
        assert_eq!(
            antigravity_mcp(&long, &McpFile::Missing),
            Some(first.clone())
        );
        assert_eq!(
            antigravity_mcp(&McpFile::Missing, &long),
            Some(first.clone())
        );
        // A workspace server still replaces a global one that is among the kept ones, and
        // one with a name before them takes a place.
        let workspace = json!({"mcpServers": {"server-001": {}, "a-first": {}}});
        let mut expected = vec![server("a-first", McpStatus::Enabled)];
        expected.extend(first.iter().take(MCP_MAX - 1).cloned());
        expected[2] = server("server-001", McpStatus::Enabled);
        assert_eq!(antigravity_mcp(&long, &file(&workspace)), Some(expected));
        let long = json!({"mcpServers": {format!("{}\nsecond", "n".repeat(500)): {}}});
        assert_eq!(
            antigravity_mcp(&McpFile::Missing, &file(&long)),
            Some(vec![server(&"n".repeat(NAME_MAX), McpStatus::Enabled)])
        );
    }

    #[test]
    fn the_mcp_servers_are_reported_on_session_start_and_stop() {
        let (global, workspace) = (file(&global()), McpFile::Missing);
        let files = Some((&global, &workspace));
        for (event, read) in [
            ("SessionStart", true),
            ("Stop", true),
            ("PreInvocation", false),
            ("PostInvocation", false),
            ("PreToolUse", false),
            ("PostToolUse", false),
        ] {
            assert_eq!(antigravity_reads_mcp(event), read, "{event}");
            let doc = payload(event, json!({}));
            let update = reduce_antigravity_hook(event, &doc, None, files, 50).unwrap();
            let reported = update.changes.iter().any(|c| matches!(c, Change::Mcp(_)));
            assert_eq!(reported, read, "{event}");
            assert!(!format!("{update:?}").contains("SECRET"), "{update:?}");
        }
        // Nothing known hides the section; no file is a real "none".
        let bare = payload("SessionStart", json!({"modelName": null}));
        let unreadable = McpFile::Unreadable;
        assert_eq!(
            reduce_antigravity_hook(
                "SessionStart",
                &bare,
                None,
                Some((&unreadable, &workspace)),
                50
            )
            .map(|u| u.changes),
            Some(vec![Change::Mcp(None)])
        );
        assert_eq!(
            reduce_antigravity_hook(
                "SessionStart",
                &bare,
                None,
                Some((&workspace, &workspace)),
                50
            )
            .map(|u| u.changes),
            Some(vec![Change::Mcp(Some(vec![]))])
        );
    }

    #[test]
    fn no_field_outside_the_ones_the_column_shows_reaches_the_update() {
        let marker = "MARKER-SECRET";
        let doc = json!({
            "hookEventName": "Stop",
            "conversationId": format!("id-{marker}"),
            "cwd": format!("/work/{marker}"),
            "workspacePaths": [format!("/work/{marker}")],
            "transcriptPath": format!("/home/u/.gemini/{marker}/transcript.jsonl"),
            "artifactDirectoryPath": format!("/home/u/.gemini/{marker}"),
            "lastUserInput": marker,
            "terminationReason": marker,
            "error": marker,
            "fullyIdle": true,
            "stepIdx": 3,
            "toolCall": {"id": "t1", "name": "run_command", "args": {"CommandLine": marker}},
            "modelName": "gemini-3.6-flash-medium",
        });
        let turn = AntigravityTurn {
            used: 10,
            model: Some("gemini-3.6-flash-medium".into()),
        };
        let files = (McpFile::Missing, McpFile::Missing);
        for event in hook_events(AgentKind::Antigravity) {
            let update =
                reduce_antigravity_hook(event, &doc, Some(&turn), Some((&files.0, &files.1)), 50)
                    .unwrap();
            assert!(!format!("{update:?}").contains(marker), "{update:?}");
        }
    }

    /// What `agy` 1.5.23 printed on 6 Dec 2026, with the fields deck does not read.
    const USAGE: &str = r#"{"conversation_id":"","status":"SUCCESS","response":"Gemini Models\tWeekly Limit Remaining\t100%\t2026-12-13T07:18:33Z\n","duration_seconds":0,"num_turns":0,"usage":{"input_tokens":0,"output_tokens":0,"total_tokens":0},"command":{"name":"usage","data":{"description":"Within each group, models share a weekly limit and a 5-hour limit.","groups":[{"name":"Gemini Models","description":"Models within this group: Gemini 4 Neon","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","description":"It will fully refresh in 6 days.","window":"weekly","remaining_fraction":1,"reset_time":"2026-12-13T07:18:33Z"},{"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":1,"reset_time":"2026-12-06T12:18:33Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0,"reset_time":"2026-12-06T23:07:49Z"},{"id":"3p-5h","window":"5h","disabled":true,"remaining_fraction":1}]}]}}}"#;

    fn meter(label: &str, percent: f32, resets_at_ms: Option<u64>) -> Meter {
        Meter {
            label: label.into(),
            percent,
            resets_at_ms,
            reset_text: None,
        }
    }

    /// The usage JSON of one group with these buckets.
    fn usage(group: &str, buckets: Value) -> String {
        json!({"status": "SUCCESS", "command": {"name": "usage", "data": {
            "groups": [{"name": group, "buckets": buckets}],
        }}})
        .to_string()
    }

    #[test]
    fn the_usage_output_gives_a_meter_per_bucket_in_force_the_highest_first() {
        assert_eq!(
            parse_agy_usage(USAGE),
            Some(vec![
                meter("7d Claude", 100.0, Some(1_796_598_469_000)),
                meter("7d Gemini", 0.0, Some(1_797_146_313_000)),
                meter("5h Gemini", 0.0, Some(1_796_559_513_000)),
            ])
        );
        // A share in between, as `agy` prints it.
        let part = usage(
            "Gemini Models",
            json!([{"window": "5h", "remaining_fraction": 0.981_971_442_699_432_4}]),
        );
        let meters = parse_agy_usage(&part).unwrap();
        assert_eq!(meters.len(), 1);
        assert_eq!(meters[0].label, "5h Gemini");
        assert!(
            (meters[0].percent - 1.802_855_7).abs() < 0.001,
            "{meters:?}"
        );
        assert_eq!(meters[0].resets_at_ms, None);
    }

    #[test]
    fn a_disabled_bucket_and_one_without_a_fraction_are_skipped() {
        let buckets = json!([
            {"window": "5h", "disabled": true, "remaining_fraction": 0.5},
            {"window": "weekly"},
            {"window": "weekly", "remaining_fraction": "0.5"},
            {"window": "weekly", "remaining_fraction": null},
            {"window": "weekly", "remaining_fraction": 1.5},
            {"window": "weekly", "remaining_fraction": -0.1},
            "a bucket",
            // Only `true` disables; a reset that is no instant gives none.
            {"window": "monthly-rolling", "disabled": "true", "remaining_fraction": 0.75,
             "reset_time": "tomorrow"},
            {"window": "5h", "disabled": false, "remaining_fraction": 0.25, "reset_time": 7},
        ]);
        assert_eq!(
            parse_agy_usage(&usage("Gemini Models", buckets)),
            Some(vec![
                meter("5h Gemini", 75.0, None),
                // A window deck does not know is cut to 8 characters.
                meter("monthly- Gemini", 25.0, None),
            ])
        );
        // A bucket without a window is named after its group; one with neither has no name.
        let bare = json!([{"remaining_fraction": 0.5}]);
        assert_eq!(
            parse_agy_usage(&usage("Gemini Models", bare.clone())),
            Some(vec![meter("Gemini", 50.0, None)])
        );
        let windowed = json!([{"window": "weekly", "remaining_fraction": 0.5}]);
        assert_eq!(
            parse_agy_usage(&usage("", windowed)),
            Some(vec![meter("7d", 50.0, None)])
        );
        assert_eq!(parse_agy_usage(&usage(" ", bare)), None);
    }

    #[test]
    fn no_bucket_in_force_is_an_empty_answer_and_buckets_deck_cannot_read_are_none() {
        // Nothing is in force: every bucket is disabled, or there is no bucket at all. The
        // account has no limit to show, which is an answer.
        for buckets in [
            json!([{"window": "5h", "disabled": true, "remaining_fraction": 1}]),
            json!([{"window": "5h", "disabled": true}, {"disabled": true}]),
            json!([]),
            Value::Null,
            json!("none"),
        ] {
            let output = usage("Gemini Models", buckets);
            assert_eq!(parse_agy_usage(&output), Some(vec![]), "{output}");
        }
        let bare = json!({"status": "SUCCESS", "command": {"data": {"groups": [
            {"name": "Gemini Models"}, {"name": "Claude and GPT models", "buckets": []},
        ]}}});
        assert_eq!(parse_agy_usage(&bare.to_string()), Some(vec![]));
        // Buckets are in force and none gives a limit: `agy` renamed a field, or changed its
        // type. That is no answer, so the last one is kept and the limits do not vanish.
        let renamed = USAGE.replace("remaining_fraction", "remaining_share");
        assert_ne!(renamed, USAGE);
        assert_eq!(parse_agy_usage(&renamed), None);
        for buckets in [
            json!([{"window": "5h", "remaining": 0.5}, {"window": "weekly", "remaining": 1}]),
            json!([{"window": "5h", "remaining_fraction": "0.5"}]),
            json!([{"window": "5h", "remaining_fraction": 50}]),
            // One that is disabled beside it changes nothing.
            json!([{"window": "5h", "disabled": true, "remaining_fraction": 1}, {"window": "weekly"}]),
            json!(["5h"]),
        ] {
            let output = usage("Gemini Models", buckets);
            assert_eq!(parse_agy_usage(&output), None, "{output}");
        }
        // One bucket that reads is an answer, whatever the others are.
        let mixed = json!([{"window": "5h"}, {"window": "weekly", "remaining_fraction": 0.5}]);
        assert_eq!(
            parse_agy_usage(&usage("Gemini Models", mixed)),
            Some(vec![meter("7d Gemini", 50.0, None)])
        );
    }

    #[test]
    fn a_status_that_is_not_success_or_no_group_gives_nothing() {
        for status in ["ERROR", "success", ""] {
            let failed = USAGE.replacen(
                "\"status\":\"SUCCESS\"",
                &format!("\"status\":\"{status}\""),
                1,
            );
            assert_ne!(failed, USAGE);
            assert_eq!(parse_agy_usage(&failed), None, "{status}");
        }
        for output in [
            json!({"command": {"data": {"groups": [{"name": "Gemini", "buckets": []}]}}}),
            json!({"status": 200, "command": {"data": {"groups": [{"name": "Gemini"}]}}}),
            json!({"status": "SUCCESS"}),
            json!({"status": "SUCCESS", "command": {"name": "usage"}}),
            json!({"status": "SUCCESS", "command": {"data": {}}}),
            json!({"status": "SUCCESS", "command": {"data": {"groups": []}}}),
            json!({"status": "SUCCESS", "command": {"data": {"groups": {"name": "Gemini"}}}}),
            json!(["SUCCESS"]),
            Value::Null,
        ] {
            assert_eq!(parse_agy_usage(&output.to_string()), None, "{output}");
        }
        for output in [
            "",
            "not json",
            &USAGE[..USAGE.len() - 9],
            "You are not signed in\n",
        ] {
            assert_eq!(parse_agy_usage(output), None, "{output}");
        }
    }

    #[test]
    fn at_most_six_meters_are_kept_and_they_are_the_highest() {
        // Ten buckets over two groups, used 0%, 10%, ... 90%.
        let bucket = |n: u32| json!({"window": format!("w{n}"), "remaining_fraction": 1.0 - f64::from(n) / 10.0});
        let output = json!({"status": "SUCCESS", "command": {"data": {"groups": [
            {"name": "Gemini Models", "buckets": (0..5).map(bucket).collect::<Vec<_>>()},
            {"name": "Claude and GPT models", "buckets": (5..10).map(bucket).collect::<Vec<_>>()},
        ]}}});
        let meters = parse_agy_usage(&output.to_string()).unwrap();
        assert_eq!(
            meters.iter().map(|m| m.label.as_str()).collect::<Vec<_>>(),
            [
                "w9 Claude",
                "w8 Claude",
                "w7 Claude",
                "w6 Claude",
                "w5 Claude",
                "w4 Gemini"
            ]
        );
        assert!(
            meters
                .windows(2)
                .all(|pair| pair[0].percent >= pair[1].percent)
        );
        // A label stays within the bound the daemon keeps.
        let long = usage(
            &"g".repeat(100),
            json!([{"window": "weekly", "remaining_fraction": 0}]),
        );
        let meters = parse_agy_usage(&long).unwrap();
        assert_eq!(
            meters[0].label,
            format!("7d {}", "g".repeat(METER_LABEL_MAX - 3))
        );
    }

    #[test]
    fn an_rfc_3339_instant_is_read_in_unix_milliseconds() {
        for (text, ms) in [
            ("1970-01-01T00:00:00Z", Some(0)),
            ("2026-12-13T07:18:33Z", Some(1_797_146_313_000)),
            ("2024-02-29T23:59:59Z", Some(1_709_251_199_000)),
            ("2026-12-13t07:18:33z", Some(1_797_146_313_000)),
            ("2026-12-13 07:18:33Z", Some(1_797_146_313_000)),
            // A fraction of a second, cut to milliseconds, and an offset.
            ("2026-12-13T07:18:33.5Z", Some(1_797_146_313_500)),
            ("2026-12-13T07:18:33.123456789Z", Some(1_797_146_313_123)),
            ("2026-12-13T09:18:33+02:00", Some(1_797_146_313_000)),
            ("2026-12-13T01:48:33.25-05:30", Some(1_797_146_313_250)),
            // Before 1970, and what is no instant.
            ("1969-12-31T23:59:59Z", None),
            ("1970-01-01T00:00:00+01:00", None),
            ("2026-12-13T07:18:33", None),
            ("2026-12-13T07:18:33.Z", None),
            ("2026-12-13T07:18:33+0200", None),
            ("2026-12-13T07:18:33 UTC", None),
            ("2026-13-13T07:18:33Z", None),
            ("2026-12-32T07:18:33Z", None),
            ("2026-12-13T24:18:33Z", None),
            ("2026-12-13T07:60:33Z", None),
            ("2026/12/13T07:18:33Z", None),
            ("2026-12-13", None),
            ("+026-12-13T07:18:33Z", None),
            ("２０２６-12-13T07:18:33Z", None),
            ("", None),
        ] {
            assert_eq!(rfc3339_ms(text), ms, "{text}");
        }
    }
}
