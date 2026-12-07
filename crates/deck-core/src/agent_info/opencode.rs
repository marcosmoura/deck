//! OpenCode's source for the agent column: the snapshot of a root session that deck's TUI
//! plugin builds from OpenCode's own session data and sends as an event of its own shape,
//! `{ "type": "deck.snapshot", "data": <snapshot> }`.
//!
//! The snapshot is deck's own format (`v` 1), written by `opencode_plugin.js.tmpl` from the
//! TUI plugin context of `@opencode/plugin` 2.4.4 (`dist/tui/context.d.ts`) and the types of
//! `@opencode/client` 2.4.4, read on 6 Dec 2026. A plugin is not trusted to have kept its
//! bounds: every field is optional, every text is cut again, and anything unexpected gives
//! nothing.

use serde_json::Value;

use super::{
    Change, Context, DEPTH_MAX, MCP_MAX, McpServer, McpStatus, Meter, NAME_MAX, Provider,
    REPORT_MAX, SUBAGENT_ID_MAX, SUBAGENT_TEXT_MAX, Subagent, SubagentStatus, TITLE_MAX, Update,
    VERSION_MAX, clean, short_model,
};

/// The type of the plugin's snapshot event.
pub const OPENCODE_SNAPSHOT: &str = "deck.snapshot";
/// The snapshot format this reducer reads.
pub const OPENCODE_SNAPSHOT_VERSION: u64 = 1;

/// A text field that is not blank.
fn text(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// A time in Unix milliseconds: a whole number above 0.
fn time(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|ms| *ms > 0)
}

/// Whether an event of the plugin is its snapshot: `deck agent-event` sends no status for it.
pub fn is_opencode_snapshot(event: &Value) -> bool {
    event.get("type").and_then(Value::as_str) == Some(OPENCODE_SNAPSHOT)
}

/// The root session a snapshot is about.
pub fn opencode_snapshot_session(snapshot: &Value) -> Option<&str> {
    text(snapshot.get("sessionID")).filter(|id| id.chars().count() <= SUBAGENT_ID_MAX)
}

/// The tokens of an assistant message (OpenCode's `TokenUsageInfo`: `input`, `output`,
/// `reasoning`, `cache.read`, `cache.write`), added up; `None` when none of them is a whole
/// number.
fn tokens(value: Option<&Value>) -> Option<u64> {
    let tokens = value?.as_object()?;
    let cache = tokens.get("cache");
    let counts = [
        tokens.get("input"),
        tokens.get("output"),
        tokens.get("reasoning"),
        cache.and_then(|c| c.get("read")),
        cache.and_then(|c| c.get("write")),
    ];
    let mut total = None;
    for count in counts.into_iter().flatten().filter_map(Value::as_u64) {
        total = Some(total.unwrap_or(0u64).saturating_add(count));
    }
    total
}

/// The model of a snapshot entry in at most `max` characters: an id of Claude's own form
/// (`claude-opus-5-5`) in the short form Claude Code's column shows (`Opus 5.5`), any other
/// model by the name OpenCode gives it (`model`), else by its id (`modelID`).
fn model(entry: &Value, max: usize) -> Option<String> {
    let id = text(entry.get("modelID"));
    let short = id
        .filter(|id| id.starts_with("claude-"))
        .map(short_model)
        .filter(|short| Some(short.as_str()) != id);
    let name = short
        .as_deref()
        .or_else(|| text(entry.get("model")))
        .or(id)?;
    clean(name, max)
}

/// The session's context: the tokens of its last assistant message, and the model's context
/// limit as the window (0 when the plugin found none).
fn context(value: Option<&Value>) -> Option<Context> {
    let context = value?;
    Some(Context {
        used: tokens(context.get("tokens"))?,
        window: context.get("limit").and_then(Value::as_u64).unwrap_or(0),
    })
}

/// The provider, the model and the variant (the effort) of the session's last assistant
/// message, the provider by the name OpenCode gives it. `None` when the snapshot names none
/// of them.
fn provider(value: Option<&Value>) -> Option<Provider> {
    let entry = value.filter(|v| v.is_object())?;
    let provider = Provider {
        name: text(entry.get("name")).and_then(|name| clean(name, NAME_MAX)),
        model: model(entry, NAME_MAX),
        effort: text(entry.get("variant")).and_then(|variant| clean(variant, NAME_MAX)),
        // OpenCode's id of the provider: whose usage limits the terminal shows.
        id: text(entry.get("id")).and_then(|id| clean(id, NAME_MAX)),
    };
    (provider != Provider::default()).then_some(provider)
}

/// The MCP servers, in OpenCode's order and at most [`MCP_MAX`]: `None` when the snapshot
/// has no list (OpenCode has not loaded it yet). A server without a name, or with a status
/// that is not one of OpenCode's five, is left out: deck cannot tell what it is.
fn mcp(value: Option<&Value>) -> Option<Vec<McpServer>> {
    let servers = value?.as_array()?.iter().filter_map(|server| {
        let status = match text(server.get("status"))? {
            "connected" => McpStatus::Connected,
            "pending" => McpStatus::Pending,
            "disabled" => McpStatus::Disabled,
            "failed" => McpStatus::Failed,
            "needs_auth" => McpStatus::NeedsAuth,
            _ => return None,
        };
        Some(McpServer {
            name: clean(text(server.get("name"))?, NAME_MAX)?,
            status,
        })
    });
    Some(servers.take(MCP_MAX).collect())
}

/// One subagent session of the snapshot; `None` without an id or one of the four statuses.
/// It started when its session was created (`now_ms` when the snapshot does not say) and,
/// unless it runs, ended when its session last became idle; an end the snapshot does not
/// give, or one before the start, is left to the daemon, which keeps the one it knows.
fn subagent(entry: &Value, now_ms: u64) -> Option<Subagent> {
    let status = match text(entry.get("status"))? {
        "running" => SubagentStatus::Running,
        "done" => SubagentStatus::Done,
        "failed" => SubagentStatus::Failed,
        "stopped" => SubagentStatus::Stopped,
        _ => return None,
    };
    let bounded = |name: &str| text(entry.get(name)).and_then(|t| clean(t, SUBAGENT_TEXT_MAX));
    let depth = entry.get("depth").and_then(Value::as_u64).unwrap_or(0);
    let started_ms = time(entry.get("created")).unwrap_or(now_ms);
    let ended_ms = time(entry.get("idle"))
        .filter(|ended| status != SubagentStatus::Running && *ended >= started_ms);
    Some(Subagent {
        id: clean(text(entry.get("id"))?, SUBAGENT_ID_MAX)?,
        depth: u8::try_from(depth.min(u64::from(DEPTH_MAX))).unwrap_or(DEPTH_MAX),
        title: bounded("title"),
        agent: bounded("agent"),
        model: model(entry, SUBAGENT_TEXT_MAX),
        effort: bounded("variant"),
        tokens: tokens(entry.get("tokens")),
        status,
        started_ms,
        ended_ms,
        conversation: None,
    })
}

/// What a snapshot of the plugin tells the agent column, or `None` for one that is not an
/// object or whose `v` is not [`OPENCODE_SNAPSHOT_VERSION`]. A snapshot is the whole state of
/// its session, so the update speaks of every part OpenCode fills: the title, OpenCode's
/// version (`version`, the plugin's `ctx.app.version`), the context, the MCP servers and the
/// provider are set, or cleared when the snapshot has none (the
/// provider is cleared first, so a model without a variant does not keep the last one's),
/// and the subagents are one whole list of at most [`REPORT_MAX`] entries, in the snapshot's
/// order. There is never a `Meters` change: OpenCode reports no usage limits. `now_ms` is
/// when the event began: the start of a subagent whose session has no creation time.
pub fn reduce_opencode_snapshot(snapshot: &Value, now_ms: u64) -> Option<Update> {
    let version = snapshot.as_object()?.get("v").and_then(Value::as_u64);
    if version != Some(OPENCODE_SNAPSHOT_VERSION) {
        return None;
    }
    let title = text(snapshot.get("title")).and_then(|title| clean(title, TITLE_MAX));
    let version = text(snapshot.get("version")).and_then(|v| clean(v, VERSION_MAX));
    let mut changes = vec![
        Change::Title(title),
        Change::Version(version),
        Change::Context(context(snapshot.get("context"))),
        Change::Mcp(mcp(snapshot.get("mcp"))),
        Change::Provider(None),
    ];
    if let Some(provider) = provider(snapshot.get("provider")) {
        changes.push(Change::Provider(Some(provider)));
    }
    let subagents = snapshot.get("subagents").and_then(Value::as_array);
    let subagents = subagents
        .into_iter()
        .flatten()
        .filter_map(|entry| subagent(entry, now_ms))
        .take(REPORT_MAX);
    changes.push(Change::Subagents(subagents.collect()));
    // The subagent the TUI shows; absent: the root (a whole-state snapshot clears it). After
    // the list, so an id that is not one of its subagents is no subagent.
    let shown = text(snapshot.get("shown")).and_then(|id| clean(id, SUBAGENT_ID_MAX));
    changes.push(Change::Shown(shown));
    Some(Update { changes })
}

/// An instant of OpenCode's usage answer: an RFC 3339 text, or a number of Unix milliseconds
/// (seconds when it is too small to be milliseconds of a time after 1973).
fn instant(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    if let Some(text) = value.as_str() {
        return super::antigravity::rfc3339_ms(text.trim());
    }
    let n = value.as_u64().filter(|n| *n > 0)?;
    Some(if n < 100_000_000_000 {
        n.saturating_mul(1000)
    } else {
        n
    })
}

/// The usage limits in the JSON `opencode api experimental.usage.limits` prints (OpenCode's
/// `{ location, data }`): `data.go.rolling`, `data.go.weekly` and `data.go.monthly`, each with
/// `percent` (0 to 100) and `resetsAt`, as the meters `5h`, `7d` and `30d`, in that order. A
/// window that is not there is left out. `data` null, or no `go` in it, is an account without
/// OpenCode Go's limits: an empty list. `None` for an output deck cannot read: not JSON, no
/// `data`, or a `go` none of whose windows has a percent.
pub fn parse_opencode_usage(json: &str) -> Option<Vec<Meter>> {
    let doc: Value = serde_json::from_str(json).ok()?;
    let data = doc.as_object()?.get("data")?;
    if data.is_null() {
        return Some(Vec::new());
    }
    let Some(go) = data.as_object()?.get("go").filter(|go| !go.is_null()) else {
        return Some(Vec::new());
    };
    let go = go.as_object()?;
    let meters: Vec<Meter> = [("rolling", "5h"), ("weekly", "7d"), ("monthly", "30d")]
        .into_iter()
        .filter_map(|(window, label)| {
            let entry = go.get(window)?;
            let percent = entry.get("percent").and_then(Value::as_f64)?;
            Some(Meter {
                label: label.into(),
                // A share of at most 100 (the info clamps it again).
                percent: percent.clamp(0.0, 100.0) as f32,
                resets_at_ms: instant(entry.get("resetsAt")),
                reset_text: None,
            })
        })
        .collect();
    (!meters.is_empty() || go.is_empty()).then_some(meters)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::{AgentInfo, Part, SUBAGENTS_MAX};
    use super::*;
    use crate::agents::AgentKind;

    const NOW: u64 = 1_796_600_000_000;

    /// The snapshot of the sub-spec's screen, in the plugin's shape.
    fn full() -> Value {
        json!({
            "sessionID": "ses_root",
            "v": 1,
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
                {"name": "deepwiki", "status": "failed"},
                {"name": "grep", "status": "needs_auth"},
                {"name": "linear", "status": "disabled"},
                {"name": "sentry", "status": "pending"},
            ],
            "subagents": [{
                "id": "ses_child", "depth": 0, "title": "Review TUI redesign spec",
                "agent": "spec-reviewer", "model": "Claude Opus 5.5",
                "modelID": "claude-opus-5-5", "variant": "medium",
                "tokens": {"input": 80_000, "output": 4_000, "reasoning": 0,
                           "cache": {"read": 5_000, "write": 0}},
                "status": "done", "created": NOW - 60_000, "idle": NOW - 10_000,
            }],
        })
    }

    fn reduce(snapshot: &Value) -> Vec<Change> {
        reduce_opencode_snapshot(snapshot, NOW)
            .map(|u| u.changes)
            .unwrap_or_default()
    }

    /// The snapshot `full` with `extra` over it.
    fn with(extra: Value) -> Value {
        let mut doc = full();
        if let (Some(doc), Value::Object(extra)) = (doc.as_object_mut(), extra) {
            doc.extend(extra);
        }
        doc
    }

    fn server(name: &str, status: McpStatus) -> McpServer {
        McpServer {
            name: name.into(),
            status,
        }
    }

    fn child() -> Subagent {
        Subagent {
            id: "ses_child".into(),
            depth: 0,
            title: Some("Review TUI redesign spec".into()),
            agent: Some("spec-reviewer".into()),
            model: Some("Opus 5.5".into()),
            effort: Some("medium".into()),
            tokens: Some(89_000),
            status: SubagentStatus::Done,
            started_ms: NOW - 60_000,
            ended_ms: Some(NOW - 10_000),
            conversation: None,
        }
    }

    /// The subagents a snapshot with these entries reports.
    fn subagents(entries: Value) -> Vec<Subagent> {
        let changes = reduce(&with(json!({"subagents": entries})));
        match changes.iter().find(|c| matches!(c, Change::Subagents(_))) {
            Some(Change::Subagents(list)) => list.clone(),
            other => panic!("not a list: {other:?}"),
        }
    }

    #[test]
    fn a_full_snapshot_sets_every_part_opencode_fills() {
        use McpStatus::{Connected, Disabled, Failed, NeedsAuth, Pending};
        assert_eq!(
            reduce_opencode_snapshot(&full(), NOW),
            Some(Update {
                changes: vec![
                    Change::Title(Some("Redesign TUI to match OpenCode".into())),
                    Change::Version(Some("2.4.4".into())),
                    Change::Context(Some(Context {
                        used: 159_000,
                        window: 1_000_000,
                    })),
                    Change::Mcp(Some(vec![
                        server("context7", Connected),
                        server("deepwiki", Failed),
                        server("grep", NeedsAuth),
                        server("linear", Disabled),
                        server("sentry", Pending),
                    ])),
                    Change::Provider(None),
                    Change::Provider(Some(Provider {
                        name: Some("Anthropic".into()),
                        model: Some("Sonnet 5.5".into()),
                        effort: Some("medium".into()),
                        id: None,
                    })),
                    Change::Subagents(vec![child()]),
                    Change::Shown(None),
                ],
            })
        );
        assert_eq!(opencode_snapshot_session(&full()), Some("ses_root"));
        assert!(is_opencode_snapshot(
            &json!({"type": "deck.snapshot", "data": full()})
        ));
        assert!(!is_opencode_snapshot(
            &json!({"type": "deck.text", "data": full()})
        ));
        assert!(!is_opencode_snapshot(&full()));
    }

    #[test]
    fn a_snapshot_tells_the_subagent_the_tui_shows() {
        let list = json!([{"id": "ses_child", "status": "running", "created": NOW - 5}]);
        let apply = |info: &mut AgentInfo, extra: Value| {
            let mut doc = json!({"subagents": list});
            if let (Some(doc), Some(extra)) = (doc.as_object_mut(), extra.as_object()) {
                doc.extend(extra.clone());
            }
            let changes = reduce(&with(doc));
            info.apply(&Update { changes }, NOW);
        };
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        // Present: shown.
        apply(&mut info, json!({"shown": "ses_child"}));
        assert_eq!(info.shown.as_deref(), Some("ses_child"));
        // Absent: the root, cleared.
        apply(&mut info, json!({}));
        assert_eq!(info.shown, None);
        // Not one of the subagents: nothing shown.
        apply(&mut info, json!({"shown": "ses_other"}));
        assert_eq!(info.shown, None);
    }

    #[test]
    fn a_snapshot_never_changes_the_meters() {
        let usage = json!({
            "meters": [{"label": "7d", "percent": 9}],
            "usage": {"limits": [{"label": "5h", "percent": 50}]},
        });
        for snapshot in [full(), with(usage), json!({"v": 1})] {
            let changes = reduce(&snapshot);
            assert!(!changes.is_empty());
            assert!(changes.iter().all(|c| c.part() != Part::Meters));
            // Applied, it leaves the limits the daemon's own command gave as they are.
            let mut info = AgentInfo::new(AgentKind::OpenCode);
            info.apply(&Update { changes }, NOW);
            assert_eq!(info.meters, None);
        }
    }

    #[test]
    fn a_snapshot_without_subagents_reports_an_empty_list() {
        for extra in [
            json!({"subagents": []}),
            json!({"subagents": null}),
            json!({"subagents": "none"}),
            json!({"subagents": {"id": "ses_child", "status": "running"}}),
        ] {
            let changes = reduce(&with(extra));
            assert_eq!(changes.get(6), Some(&Change::Subagents(Vec::new())));
            assert_eq!(changes.len(), 8);
        }
        // An empty list ends what ran: the subagent of the last snapshot is done.
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        let running = json!([{"id": "ses_child", "status": "running", "created": NOW - 5}]);
        let first = Update {
            changes: reduce(&with(json!({"subagents": running}))),
        };
        info.apply(&first, NOW);
        let second = Update {
            changes: reduce(&with(json!({"subagents": []}))),
        };
        info.apply(&second, NOW + 9);
        let list = info.subagents.unwrap_or_default();
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].status, list[0].started_ms, list[0].ended_ms),
            (SubagentStatus::Done, NOW - 5, Some(NOW + 9))
        );
    }

    #[test]
    fn a_snapshot_of_another_version_or_shape_is_dropped() {
        for v in [
            json!(0),
            json!(2),
            json!("1"),
            json!(1.5),
            json!(-1),
            json!(null),
            json!([1]),
        ] {
            let snapshot = with(json!({"v": v}));
            assert_eq!(reduce_opencode_snapshot(&snapshot, NOW), None, "{v}");
        }
        let mut versionless = full();
        versionless.as_object_mut().unwrap().remove("v");
        assert_eq!(reduce_opencode_snapshot(&versionless, NOW), None);
        for other in [json!("text"), json!([full()]), json!(1), Value::Null] {
            assert_eq!(reduce_opencode_snapshot(&other, NOW), None);
        }
    }

    #[test]
    fn a_part_the_snapshot_lacks_is_cleared() {
        // A new session before its first answer: no title, no message, nothing loaded.
        assert_eq!(
            reduce(&json!({"v": 1, "sessionID": "ses_root"})),
            [
                Change::Title(None),
                Change::Version(None),
                Change::Context(None),
                Change::Mcp(None),
                Change::Provider(None),
                Change::Subagents(Vec::new()),
                Change::Shown(None),
            ]
        );
        // A field of another type is no field.
        let odd = json!({
            "title": {"text": "t"}, "context": [159_000], "mcp": {"context7": "connected"},
            "provider": "Anthropic", "version": 2.4,
        });
        assert_eq!(
            reduce(&with(odd))[..5],
            [
                Change::Title(None),
                Change::Version(None),
                Change::Context(None),
                Change::Mcp(None),
                Change::Provider(None),
            ]
        );
        // No server is a real "none", and a context without a limit has no window.
        let bare = json!({"mcp": [], "context": {"tokens": {"input": 12}}});
        let changes = reduce(&with(bare));
        assert_eq!(
            changes[2..4],
            [
                Change::Context(Some(Context {
                    used: 12,
                    window: 0
                })),
                Change::Mcp(Some(Vec::new())),
            ]
        );
        // Tokens that are no whole numbers give no context.
        for tokens in [
            json!({}),
            json!({"input": "12", "output": 1.5, "reasoning": -3, "cache": {"read": null}}),
            json!(159_000),
            Value::Null,
        ] {
            let changes = reduce(&with(json!({"context": {"tokens": tokens, "limit": 5}})));
            assert_eq!(changes[2], Change::Context(None));
        }
        // A provider that clears the variant: the daemon does not keep the last one's.
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        info.apply(
            &Update {
                changes: reduce(&full()),
            },
            NOW,
        );
        let plain =
            json!({"provider": {"name": "OpenAI", "model": "GPT-5.2", "modelID": "gpt-5.2"}});
        info.apply(
            &Update {
                changes: reduce(&with(plain)),
            },
            NOW,
        );
        assert_eq!(
            info.provider,
            Some(Provider {
                name: Some("OpenAI".into()),
                model: Some("GPT-5.2".into()),
                effort: None,
                id: None,
            })
        );
        assert!(info.pending.is_empty());
    }

    #[test]
    fn a_model_is_claudes_short_form_else_opencodes_name_else_its_id() {
        let named = |entry: Value| model(&entry, NAME_MAX);
        for (entry, expected) in [
            (
                json!({"model": "Claude Opus 5.5", "modelID": "claude-opus-5-5"}),
                Some("Opus 5.5"),
            ),
            (
                json!({"modelID": "claude-sonnet-5-5-20261101"}),
                Some("Sonnet 5.5"),
            ),
            // Another provider's id of a Claude model is not of Claude's own form.
            (
                json!({"model": "Claude Sonnet 5.5", "modelID": "anthropic/claude-sonnet-5.5"}),
                Some("Claude Sonnet 5.5"),
            ),
            (
                json!({"model": "GPT-5.2 Codex", "modelID": "gpt-5.2-codex"}),
                Some("GPT-5.2 Codex"),
            ),
            (json!({"modelID": "gpt-5.2-codex"}), Some("gpt-5.2-codex")),
            (json!({"modelID": "opus"}), Some("opus")),
            (json!({"model": "Big Pickle"}), Some("Big Pickle")),
            (json!({"model": " ", "modelID": 7}), None),
            (json!({}), None),
        ] {
            assert_eq!(named(entry.clone()).as_deref(), expected, "{entry}");
        }
    }

    #[test]
    fn every_text_and_list_is_cut_to_its_bounds() {
        let long = |c: &str| format!("\n  {}\nsecond line", c.repeat(500));
        let servers: Vec<Value> = (0..100)
            .map(|n| json!({"name": format!("{n:03}-{}", "s".repeat(500)), "status": "connected"}))
            .collect();
        let entries: Vec<Value> = (0..300u64)
            .map(|n| {
                json!({
                    "id": format!("{n:03}-{}", "i".repeat(500)), "depth": 3,
                    "title": long("t"), "agent": long("a"), "model": long("m"),
                    "variant": long("v"), "status": "running", "created": NOW + n,
                })
            })
            .collect();
        let snapshot = json!({
            "v": 1,
            "title": long("T"),
            "version": long("9"),
            "provider": {"name": long("p"), "model": long("m"), "variant": long("v")},
            "context": {"tokens": {"input": u64::MAX, "output": 5}, "limit": 7},
            "mcp": servers,
            "subagents": entries,
        });
        let changes = reduce(&snapshot);
        assert_eq!(changes[0], Change::Title(Some("T".repeat(TITLE_MAX))));
        assert_eq!(changes[1], Change::Version(Some("9".repeat(VERSION_MAX))));
        // The counts never wrap.
        assert_eq!(
            changes[2],
            Change::Context(Some(Context {
                used: u64::MAX,
                window: 7
            }))
        );
        let Change::Mcp(Some(servers)) = &changes[3] else {
            panic!("no servers: {changes:?}");
        };
        assert_eq!(servers.len(), MCP_MAX);
        assert!(servers.iter().all(|s| s.name.chars().count() == NAME_MAX));
        assert_eq!(servers[31].name.get(..3), Some("031"));
        assert_eq!(
            changes[5],
            Change::Provider(Some(Provider {
                name: Some("p".repeat(NAME_MAX)),
                model: Some("m".repeat(NAME_MAX)),
                effort: Some("v".repeat(NAME_MAX)),
                id: None,
            }))
        );
        let Change::Subagents(list) = &changes[6] else {
            panic!("no subagents: {changes:?}");
        };
        assert_eq!(list.len(), REPORT_MAX);
        for (n, subagent) in list.iter().enumerate() {
            assert_eq!(subagent.id.chars().count(), SUBAGENT_ID_MAX);
            assert_eq!(subagent.id.get(..3), Some(format!("{n:03}").as_str()));
            for field in [
                &subagent.title,
                &subagent.agent,
                &subagent.model,
                &subagent.effort,
            ] {
                let field = field.as_deref().unwrap_or_default();
                assert_eq!(field.chars().count(), SUBAGENT_TEXT_MAX, "{field}");
                assert!(!field.contains("second"));
            }
        }
        // The daemon keeps the newest 64 of them.
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        info.apply(&Update { changes }, NOW);
        let kept = info.subagents.unwrap_or_default();
        assert_eq!(kept.len(), SUBAGENTS_MAX);
        assert_eq!(kept[0].id.get(..3), Some("192"));
        // A session id longer than an id can be names no session.
        let long_id = json!({"sessionID": "s".repeat(SUBAGENT_ID_MAX + 1)});
        assert_eq!(opencode_snapshot_session(&long_id), None);
        assert_eq!(opencode_snapshot_session(&json!({"sessionID": " "})), None);
    }

    #[test]
    fn a_depth_is_cut_at_four() {
        let entry = |depth: Value| json!({"id": "c", "status": "running", "depth": depth});
        for (depth, expected) in [
            (json!(0), 0),
            (json!(1), 1),
            (json!(4), 4),
            (json!(5), 4),
            (json!(250), 4),
            (json!(u64::MAX), 4),
            // A depth that is no whole number is the root's own subagent.
            (json!(-1), 0),
            (json!(2.5), 0),
            (json!("3"), 0),
            (Value::Null, 0),
        ] {
            let list = subagents(json!([entry(depth.clone())]));
            assert_eq!(list.first().map(|s| s.depth), Some(expected), "{depth}");
        }
        // The nesting of a family reaches the info as it was sent.
        let family = json!([
            {"id": "a", "status": "running", "depth": 0, "created": NOW - 3},
            {"id": "b", "status": "running", "depth": 1, "created": NOW - 2},
            {"id": "c", "status": "running", "depth": 9, "created": NOW - 1},
        ]);
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        info.apply(
            &Update {
                changes: reduce(&with(json!({"subagents": family}))),
            },
            NOW,
        );
        let depths: Vec<u8> = info.subagents.iter().flatten().map(|s| s.depth).collect();
        assert_eq!(depths, [0, 1, DEPTH_MAX]);
    }

    #[test]
    fn a_failed_subagent_is_an_error_and_an_interrupted_one_stopped() {
        let entry = |id: &str, status: &str| json!({"id": id, "status": status, "created": NOW - 500, "idle": NOW - 100});
        let list = subagents(json!([
            entry("run", "running"),
            entry("ok", "done"),
            entry("bad", "failed"),
            entry("cut", "stopped"),
            // A status deck does not know, and an entry without an id, are no subagents.
            entry("odd", "succeeded"),
            entry("odd", ""),
            {"id": "odd"},
            {"status": "running"},
            {"id": " ", "status": "running"},
            "ses_text",
        ]));
        let got: Vec<(&str, SubagentStatus, Option<u64>)> = list
            .iter()
            .map(|s| (s.id.as_str(), s.status, s.ended_ms))
            .collect();
        assert_eq!(
            got,
            [
                // A running one has no end, whatever idle time its session still has.
                ("run", SubagentStatus::Running, None),
                ("ok", SubagentStatus::Done, Some(NOW - 100)),
                ("bad", SubagentStatus::Failed, Some(NOW - 100)),
                ("cut", SubagentStatus::Stopped, Some(NOW - 100)),
            ]
        );
        // The daemon's tally counts the failed one as an error.
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        info.apply(
            &Update {
                changes: vec![Change::Subagents(list)],
            },
            NOW,
        );
        let failed = info
            .subagents
            .iter()
            .flatten()
            .filter(|s| s.status == SubagentStatus::Failed)
            .count();
        assert_eq!(failed, 1);
    }

    #[test]
    fn a_subagents_times_come_from_its_session_else_from_now() {
        let times = |entry: Value| {
            let list = subagents(json!([entry]));
            list.first().map(|s| (s.started_ms, s.ended_ms))
        };
        // Without a creation time it started at the fixed `now_ms`.
        for created in [json!(null), json!(0), json!("5"), json!(-5), json!(1.5)] {
            assert_eq!(
                times(json!({"id": "c", "status": "running", "created": created})),
                Some((NOW, None))
            );
        }
        // An end the session does not give, or one before its start, is not invented.
        for idle in [json!(null), json!(0), json!("5"), json!(41)] {
            assert_eq!(
                times(json!({"id": "c", "status": "done", "created": 42, "idle": idle})),
                Some((42, None))
            );
        }
        assert_eq!(
            times(json!({"id": "c", "status": "failed", "created": 42, "idle": 42})),
            Some((42, Some(42)))
        );
        // The daemon then keeps the end it knows, and gives a new one this moment's.
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        let done = json!([{"id": "c", "status": "done", "created": 42}]);
        for at in [NOW, NOW + 5_000] {
            info.apply(
                &Update {
                    changes: reduce(&with(json!({"subagents": done.clone()}))),
                },
                at,
            );
            let ended = info.subagents.iter().flatten().map(|s| s.ended_ms).next();
            assert_eq!(ended, Some(Some(NOW)));
        }
    }

    #[test]
    fn nothing_but_the_fields_the_column_shows_reaches_the_update() {
        let marker = "MARKER-SECRET";
        let snapshot = with(json!({
            "directory": format!("/work/{marker}"),
            "prompt": marker,
            "messages": [{"type": "assistant", "content": [{"type": "text", "text": marker}]}],
            "provider": {"name": "Anthropic", "modelID": "claude-opus-5-5", "apiKey": marker,
                         "headers": {"Authorization": marker}},
            "context": {"tokens": {"input": 1}, "text": marker},
            "mcp": [{"name": "grep", "status": "failed", "error": marker, "url": marker}],
            "subagents": [{"id": "c", "status": "running", "prompt": marker,
                           "input": {"command": marker}, "path": format!("/work/{marker}")}],
        }));
        let update = reduce_opencode_snapshot(&snapshot, NOW).unwrap();
        assert!(!format!("{update:?}").contains(marker), "{update:?}");
    }

    #[test]
    fn the_providers_id_is_passed_on_and_names_the_usage_source() {
        use super::super::{UsageSource, usage_source};
        use crate::agents::AgentKind;
        let snapshot = |id: &str| {
            json!({"v": 1, "sessionID": "s",
                "provider": {"name": "Claude Agent", "id": id, "modelID": "claude-opus-5-5"}})
        };
        let mut info = AgentInfo::default();
        info.apply(
            &reduce_opencode_snapshot(&snapshot("claude-agent"), NOW).unwrap(),
            NOW,
        );
        let provider = info.provider.clone().unwrap();
        assert_eq!(provider.id.as_deref(), Some("claude-agent"));
        assert_eq!(
            info.usage_source(AgentKind::OpenCode),
            Some(UsageSource::Claude)
        );
        info.apply(
            &reduce_opencode_snapshot(&snapshot("opencode-go"), NOW).unwrap(),
            NOW,
        );
        assert_eq!(
            info.usage_source(AgentKind::OpenCode),
            Some(UsageSource::OpenCodeGo)
        );
        info.apply(
            &reduce_opencode_snapshot(&snapshot("anthropic"), NOW).unwrap(),
            NOW,
        );
        assert_eq!(info.usage_source(AgentKind::OpenCode), None);
        // Claude Code and Antigravity have their own whatever the id; OpenCode without one none.
        assert_eq!(
            usage_source(AgentKind::Claude, None),
            Some(UsageSource::Claude)
        );
        assert_eq!(
            usage_source(AgentKind::Antigravity, Some("x")),
            Some(UsageSource::Antigravity)
        );
        assert_eq!(usage_source(AgentKind::OpenCode, None), None);
        assert_eq!(usage_source(AgentKind::OpenCode, Some("agy")), None);
    }

    #[test]
    fn opencode_go_usage_is_three_windows_and_null_data_is_none_of_them() {
        // The answer of 7 Dec 2026: no limits, not a failure.
        assert_eq!(
            parse_opencode_usage(r#"{"location":{"directory":"/"},"data":null}"#),
            Some(Vec::new())
        );
        assert_eq!(
            parse_opencode_usage(r#"{"data":{"other":1}}"#),
            Some(Vec::new())
        );
        let doc = json!({"data": {"go": {
            "rolling": {"percent": 12.5, "resetsAt": "2026-12-07T18:00:00Z"},
            "weekly": {"percent": 40, "resetsAt": 1_796_000_000_000u64},
            "monthly": {"percent": 150},
        }}});
        let meters = parse_opencode_usage(&doc.to_string()).unwrap();
        let labels: Vec<&str> = meters.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(labels, ["5h", "7d", "30d"]);
        assert_eq!(meters[0].percent.to_bits(), 12.5f32.to_bits());
        assert_eq!(meters[0].resets_at_ms, Some(1_796_666_400_000));
        assert_eq!(meters[1].resets_at_ms, Some(1_796_000_000_000));
        assert_eq!(meters[2].percent.to_bits(), 100f32.to_bits());
        assert_eq!(meters[2].resets_at_ms, None);
        // A window left out is left out.
        let one = json!({"data": {"go": {"weekly": {"percent": 3}}}});
        assert_eq!(parse_opencode_usage(&one.to_string()).unwrap().len(), 1);
        // Unreadable: a failed run.
        for bad in [
            "not json",
            "[]",
            r#"{"location":{}}"#,
            r#"{"data":"x"}"#,
            r#"{"data":{"go":{"rolling":{"used":3}}}}"#,
        ] {
            assert_eq!(parse_opencode_usage(bad), None, "{bad}");
        }
    }
}
