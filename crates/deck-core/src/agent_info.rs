//! What an agent reports about its session, for the agent column: the title, the context, the
//! MCP servers, the provider, the usage limits and the subagents, with their bounds and the
//! rules of an update. Pure: every rule that needs the time takes `now_ms` (Unix
//! milliseconds).

use serde::{Deserialize, Serialize};

use crate::agents::AgentKind;

mod antigravity;
mod claude;
pub mod claude_usage;
mod opencode;

pub use antigravity::{
    ANTIGRAVITY_PROVIDER, ANTIGRAVITY_SUBAGENTS_MAX, AntigravityTurn, McpFile, USAGE_WINDOW_MAX,
    antigravity_mcp, antigravity_reads_mcp, antigravity_reads_transcript,
    antigravity_root_conversation, antigravity_subagent_conversation, antigravity_turn,
    parse_agy_usage, reduce_antigravity_hook, reduce_antigravity_subagent,
};
pub use claude::{
    CLAUDE_PROVIDER, ClaudeSubagent, ClaudeTurn, USAGE_NAME_MAX, claude_last_turn,
    claude_reads_transcript, claude_subagent_id, claude_subagent_meta, claude_subagent_turn,
    parse_claude_usage, reduce_claude_hook, short_model,
};
pub use opencode::{
    OPENCODE_SNAPSHOT, OPENCODE_SNAPSHOT_VERSION, is_opencode_snapshot, opencode_snapshot_session,
    parse_opencode_usage, reduce_opencode_snapshot,
};

/// The longest title, in characters.
pub const TITLE_MAX: usize = 200;
/// The longest agent version.
pub const VERSION_MAX: usize = 32;
/// The longest name of an MCP server or a provider, and the longest model or effort.
pub const NAME_MAX: usize = 64;
/// The most MCP servers kept.
pub const MCP_MAX: usize = 32;
/// The most usage limits kept.
pub const METERS_MAX: usize = 6;
/// The longest label of a usage limit.
pub const METER_LABEL_MAX: usize = 24;
/// The longest reset text of a usage limit.
pub const RESET_TEXT_MAX: usize = 40;
/// The most subagents kept.
pub const SUBAGENTS_MAX: usize = 64;
/// The most entries of a whole-list report (`Change::Subagents`) that are read: more than are
/// kept, so that the oldest ended ones are the ones dropped, and still a bound on what an
/// untrusted client can make the daemon do.
pub const REPORT_MAX: usize = 256;
/// The longest subagent id.
pub const SUBAGENT_ID_MAX: usize = 128;
/// The longest title, agent, model or effort of a subagent.
pub const SUBAGENT_TEXT_MAX: usize = 120;
/// The deepest a subagent is counted (0: started by the root).
pub const DEPTH_MAX: u8 = 4;
/// The most changes of one update that are applied.
pub const CHANGES_MAX: usize = 128;

/// One part of an [`AgentInfo`]. Each [`Change`] belongs to one part and touches no other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Part {
    Title,
    Version,
    Context,
    Mcp,
    Provider,
    Meters,
    Subagents,
}

/// The session's context as the agent itself reports it, in tokens. `window` is 0 when the
/// agent does not give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    pub used: u64,
    pub window: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum McpStatus {
    Connected,
    Enabled,
    Pending,
    NeedsAuth,
    Failed,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    pub status: McpStatus,
}

/// The provider, the model and the effort; each is `None` until the agent gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub name: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// OpenCode's id of the provider (`claude-agent`, `opencode-go`), at most [`NAME_MAX`]
    /// characters: it says whose usage limits the terminal shows ([`usage_source`]), and is
    /// never drawn. Claude Code and Antigravity send none.
    pub id: Option<String>,
}

/// Whose usage limits a terminal shows: the command the daemon runs for them, and the account
/// that command sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UsageSource {
    /// `claude -p /usage`: Claude Code, and OpenCode's built-in Claude Agent provider.
    Claude,
    /// `agy usage --json`.
    Antigravity,
    /// `opencode api experimental.usage.limits`: OpenCode's Go plan.
    OpenCodeGo,
}

/// OpenCode's id of its built-in Claude Agent provider, which signs in with Claude Code's
/// login.
pub const OPENCODE_CLAUDE_AGENT: &str = "claude-agent";
/// OpenCode's id of its Go plan's provider.
pub const OPENCODE_GO: &str = "opencode-go";

/// Whose usage limits a terminal of `kind` whose provider is `provider_id` (OpenCode's)
/// shows: none for a provider deck has no source for.
pub fn usage_source(kind: AgentKind, provider_id: Option<&str>) -> Option<UsageSource> {
    match kind {
        AgentKind::Claude => Some(UsageSource::Claude),
        AgentKind::Antigravity => Some(UsageSource::Antigravity),
        AgentKind::OpenCode => match provider_id? {
            OPENCODE_CLAUDE_AGENT => Some(UsageSource::Claude),
            OPENCODE_GO => Some(UsageSource::OpenCodeGo),
            _ => None,
        },
    }
}

impl AgentInfo {
    /// The usage source of this info for an agent of `kind`.
    pub fn usage_source(&self, kind: AgentKind) -> Option<UsageSource> {
        usage_source(kind, self.provider.as_ref().and_then(|p| p.id.as_deref()))
    }
}

/// One usage limit of the agent's account.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meter {
    pub label: String,
    /// The used share, 0 to 100.
    pub percent: f32,
    /// When the limit resets, in Unix milliseconds.
    pub resets_at_ms: Option<u64>,
    /// The reset as the agent words it, when it gives no instant.
    pub reset_text: Option<String>,
}

/// The share is compared bit by bit, so equality is total and a message that holds a meter
/// can stay `Eq`.
impl PartialEq for Meter {
    fn eq(&self, other: &Self) -> bool {
        self.label == other.label
            && self.percent.to_bits() == other.percent.to_bits()
            && self.resets_at_ms == other.resets_at_ms
            && self.reset_text == other.reset_text
    }
}

impl Eq for Meter {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubagentStatus {
    Running,
    Done,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subagent {
    pub id: String,
    /// 0 for one the root started; at most [`DEPTH_MAX`].
    pub depth: u8,
    pub title: Option<String>,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub tokens: Option<u64>,
    pub status: SubagentStatus,
    /// Unix milliseconds; 0 in a change means "now".
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
    /// The subagent's own conversation, once a [`Change::Conversation`] bound it (Antigravity
    /// runs a subagent's hooks in the parent's terminal); at most [`SUBAGENT_ID_MAX`]
    /// characters. Only the daemon keeps it: it is not on the wire, so a client never gets it
    /// and a `Change::Subagent` cannot set it.
    #[serde(skip)]
    pub conversation: Option<String>,
}

/// What a subagent's own hooks tell about it, in a [`Change::Conversation`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConversationStep {
    /// The conversation started (`started_ms` 0: now). It is bound to the oldest running
    /// subagent that has no conversation yet; with none, it is a running subagent of its own,
    /// whose id is the conversation's.
    Started { started_ms: u64 },
    /// The model and tokens of its last model call, for the subagent it is bound to.
    Turn {
        model: Option<String>,
        tokens: Option<u64>,
    },
    /// It ended: the subagent it is bound to ends with `status`, when it still runs
    /// (`ended_ms` 0: now).
    Ended {
        status: SubagentStatus,
        ended_ms: u64,
    },
}

/// What a terminal's agent reported. A part that is `None` is one the agent does not supply
/// (its section is hidden); `Some` of an empty list is a real "none".
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInfo {
    pub title: Option<String>,
    pub version: Option<String>,
    pub context: Option<Context>,
    pub mcp: Option<Vec<McpServer>>,
    pub provider: Option<Provider>,
    /// The usage limits of the agent's account. Only the daemon sets them.
    pub meters: Option<Vec<Meter>>,
    /// In start order.
    pub subagents: Option<Vec<Subagent>>,
    /// The parts the agent will fill and has not spoken of yet (see [`fills`]).
    pub pending: Vec<Part>,
    /// The id of the subagent the agent shows (its own view of it), always one of
    /// `subagents`.
    pub shown: Option<String>,
}

/// One change of an [`AgentInfo`]. `Title` to `Meters` carry their part: `Some` sets it, `None`
/// says the agent has none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    Title(Option<String>),
    Version(Option<String>),
    Context(Option<Context>),
    Mcp(Option<Vec<McpServer>>),
    /// `Some` sets only the fields it has and keeps the others.
    Provider(Option<Provider>),
    Meters(Option<Vec<Meter>>),
    /// The whole current list: a running subagent it leaves out has ended.
    Subagents(Vec<Subagent>),
    /// Adds a running subagent, or fills the fields of a known one; `Running` for one that
    /// ended starts it again.
    Subagent(Subagent),
    /// Ends a running subagent (`ended_ms` 0: now).
    SubagentEnded {
        id: String,
        status: SubagentStatus,
        ended_ms: u64,
    },
    /// Ends every running subagent (`ended_ms` 0: now).
    EndRunning {
        status: SubagentStatus,
        ended_ms: u64,
    },
    /// What the hooks of the subagent whose own conversation is `conversation` tell (see
    /// [`ConversationStep`]). A step other than `Started` for a conversation no subagent is
    /// bound to changes nothing.
    Conversation {
        conversation: String,
        step: ConversationStep,
    },
    /// The subagent the agent shows now (`None`: its main conversation). An id that is not
    /// one of the subagents clears it.
    Shown(Option<String>),
}

impl Change {
    pub fn part(&self) -> Part {
        match self {
            Self::Title(_) => Part::Title,
            Self::Version(_) => Part::Version,
            Self::Context(_) => Part::Context,
            Self::Mcp(_) => Part::Mcp,
            Self::Provider(_) => Part::Provider,
            Self::Meters(_) => Part::Meters,
            Self::Subagents(_)
            | Self::Subagent(_)
            | Self::SubagentEnded { .. }
            | Self::EndRunning { .. }
            | Self::Conversation { .. }
            | Self::Shown(_) => Part::Subagents,
        }
    }
}

/// The payload of `Request::AgentInfo`: changes, applied in order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Update {
    pub changes: Vec<Change>,
}

impl Update {
    /// The update without its `Meters` changes: an agent's report never sets the usage limits.
    #[must_use]
    pub fn without_meters(mut self) -> Self {
        self.changes.retain(|c| c.part() != Part::Meters);
        self
    }
}

/// The parts an agent with deck's hooks fills, which show a pending row until its first
/// report of them. Subagents are never pending (an empty list is hidden anyway), and neither
/// are the usage limits, which belong to the Provider section.
pub fn fills(kind: AgentKind) -> &'static [Part] {
    match kind {
        AgentKind::Claude => &[Part::Context, Part::Provider],
        AgentKind::OpenCode | AgentKind::Antigravity => &[Part::Context, Part::Mcp, Part::Provider],
    }
}

/// The first line of `text` that is not blank, without control characters, at most `max`
/// characters; `None` when nothing is left.
fn clean(text: &str, max: usize) -> Option<String> {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty())?;
    let kept: String = line.chars().filter(|c| !c.is_control()).take(max).collect();
    let kept = kept.trim();
    (!kept.is_empty()).then(|| kept.to_string())
}

fn clean_opt(text: Option<&String>, max: usize) -> Option<String> {
    text.and_then(|t| clean(t, max))
}

impl McpServer {
    fn cleaned(&self) -> Option<Self> {
        Some(Self {
            name: clean(&self.name, NAME_MAX)?,
            status: self.status,
        })
    }
}

impl Meter {
    fn cleaned(&self) -> Self {
        let percent = if self.percent.is_finite() {
            // Adding zero turns a negative zero into a positive one.
            self.percent.clamp(0.0, 100.0) + 0.0
        } else {
            0.0
        };
        Self {
            label: clean(&self.label, METER_LABEL_MAX).unwrap_or_default(),
            percent,
            resets_at_ms: self.resets_at_ms,
            reset_text: clean_opt(self.reset_text.as_ref(), RESET_TEXT_MAX),
        }
    }
}

impl Subagent {
    /// The subagent within its bounds; `None` when its id is blank.
    fn cleaned(&self) -> Option<Self> {
        let text = |t: &Option<String>| clean_opt(t.as_ref(), SUBAGENT_TEXT_MAX);
        Some(Self {
            id: clean(&self.id, SUBAGENT_ID_MAX)?,
            depth: self.depth.min(DEPTH_MAX),
            title: text(&self.title),
            agent: text(&self.agent),
            model: text(&self.model),
            effort: text(&self.effort),
            tokens: self.tokens,
            status: self.status,
            started_ms: self.started_ms,
            ended_ms: self.ended_ms,
            // Only a `Change::Conversation` binds one.
            conversation: None,
        })
    }

    fn end(&mut self, status: SubagentStatus, ended_ms: u64, now_ms: u64) {
        self.status = status;
        self.ended_ms = Some(if ended_ms == 0 { now_ms } else { ended_ms });
    }
}

impl AgentInfo {
    /// An empty info whose pending parts are the ones `kind` fills.
    pub fn new(kind: AgentKind) -> Self {
        Self {
            pending: fills(kind).to_vec(),
            ..Self::default()
        }
    }

    /// A new session of the same agent: everything goes but the usage limits, which belong
    /// to the agent's account.
    pub fn clear_session(&mut self, kind: AgentKind) {
        let meters = self.meters.take();
        *self = Self {
            meters,
            ..Self::new(kind)
        };
    }

    /// Applies an update, at most [`CHANGES_MAX`] changes of it, enforcing every bound again
    /// (a client is not trusted). A part leaves `pending` with the first change that speaks of
    /// it. Returns whether anything changed.
    pub fn apply(&mut self, update: &Update, now_ms: u64) -> bool {
        let before = self.clone();
        for change in update.changes.iter().take(CHANGES_MAX) {
            let part = change.part();
            self.pending.retain(|p| *p != part);
            self.change(change, now_ms);
            // After each change, so the list a later change searches stays short.
            if part == Part::Subagents {
                self.trim_subagents();
                // The shown subagent is always one of the list.
                if let Some(id) = &self.shown
                    && !self.subagents.iter().flatten().any(|s| &s.id == id)
                {
                    self.shown = None;
                }
            }
        }
        *self != before
    }

    /// Keeps at most [`SUBAGENTS_MAX`] subagents, in the order the agent sent them (never
    /// sorted: OpenCode's tree order stays, and a resumed subagent keeps its place). Past the
    /// limit the ended one that started first goes, then the running one that started first
    /// (among equal start times, the earlier in the list).
    fn trim_subagents(&mut self) {
        let Some(list) = &mut self.subagents else {
            return;
        };
        while list.len() > SUBAGENTS_MAX {
            let oldest = |running: bool| {
                list.iter()
                    .enumerate()
                    .filter(|(_, s)| (s.status == SubagentStatus::Running) == running)
                    .min_by_key(|(i, s)| (s.started_ms, *i))
                    .map(|(i, _)| i)
            };
            let Some(at) = oldest(false).or_else(|| oldest(true)) else {
                break;
            };
            list.remove(at);
        }
    }

    fn change(&mut self, change: &Change, now_ms: u64) {
        match change {
            Change::Title(title) => self.title = clean_opt(title.as_ref(), TITLE_MAX),
            Change::Version(version) => self.version = clean_opt(version.as_ref(), VERSION_MAX),
            Change::Context(context) => self.context = *context,
            Change::Mcp(servers) => {
                self.mcp = servers.as_ref().map(|list| {
                    list.iter()
                        .filter_map(McpServer::cleaned)
                        .take(MCP_MAX)
                        .collect()
                });
            }
            Change::Provider(None) => self.provider = None,
            Change::Provider(Some(new)) => {
                let stored = self.provider.get_or_insert_with(Provider::default);
                for (slot, value) in [
                    (&mut stored.name, &new.name),
                    (&mut stored.model, &new.model),
                    (&mut stored.effort, &new.effort),
                    (&mut stored.id, &new.id),
                ] {
                    if let Some(value) = clean_opt(value.as_ref(), NAME_MAX) {
                        *slot = Some(value);
                    }
                }
            }
            Change::Meters(meters) => {
                self.meters = meters
                    .as_ref()
                    .map(|list| list.iter().take(METERS_MAX).map(Meter::cleaned).collect());
            }
            Change::Subagents(list) => self.report(list, now_ms),
            Change::Subagent(subagent) => self.upsert(subagent, now_ms),
            Change::SubagentEnded {
                id,
                status,
                ended_ms,
            } => {
                let Some(id) = clean(id, SUBAGENT_ID_MAX) else {
                    return;
                };
                if *status == SubagentStatus::Running {
                    return;
                }
                if let Some(known) = self
                    .subagents
                    .iter_mut()
                    .flatten()
                    .find(|s| s.id == id && s.status == SubagentStatus::Running)
                {
                    known.end(*status, *ended_ms, now_ms);
                }
            }
            Change::EndRunning { status, ended_ms } => {
                if *status == SubagentStatus::Running {
                    return;
                }
                for running in self
                    .subagents
                    .iter_mut()
                    .flatten()
                    .filter(|s| s.status == SubagentStatus::Running)
                {
                    running.end(*status, *ended_ms, now_ms);
                }
            }
            Change::Conversation { conversation, step } => {
                self.conversation(conversation, step, now_ms);
            }
            Change::Shown(id) => {
                self.shown = id.as_ref().and_then(|id| clean(id, SUBAGENT_ID_MAX));
            }
        }
    }

    /// What the hooks of the subagent whose own conversation is `conversation` tell
    /// ([`ConversationStep`]): a start binds it to the oldest running subagent without one, or
    /// adds a running subagent of its own; a turn fills the bound subagent's model and tokens;
    /// an end ends it when it runs. Any step but a start for an unbound conversation, and a
    /// second start of a bound one, change nothing.
    fn conversation(&mut self, conversation: &str, step: &ConversationStep, now_ms: u64) {
        let Some(conversation) = clean(conversation, SUBAGENT_ID_MAX) else {
            return;
        };
        let had_list = self.subagents.is_some();
        let list = self.subagents.get_or_insert_with(Vec::new);
        let bound = list
            .iter()
            .position(|s| s.conversation.as_deref() == Some(conversation.as_str()));
        match (step, bound) {
            (ConversationStep::Started { started_ms }, None) => {
                // The oldest one by its start (the list keeps the agent's order, not start
                // order); among equal starts, the earlier in the list.
                let free = list
                    .iter_mut()
                    .enumerate()
                    .filter(|(_, s)| {
                        s.status == SubagentStatus::Running && s.conversation.is_none()
                    })
                    .min_by_key(|(i, s)| (s.started_ms, *i))
                    .map(|(_, s)| s);
                if let Some(free) = free {
                    free.conversation = Some(conversation);
                } else if !list.iter().any(|s| s.id == conversation) {
                    let started_ms = if *started_ms == 0 {
                        now_ms
                    } else {
                        *started_ms
                    };
                    list.push(Subagent {
                        id: conversation.clone(),
                        depth: 0,
                        title: None,
                        agent: None,
                        model: None,
                        effort: None,
                        tokens: None,
                        status: SubagentStatus::Running,
                        started_ms,
                        ended_ms: None,
                        conversation: Some(conversation),
                    });
                }
            }
            (ConversationStep::Turn { model, tokens }, Some(at)) => {
                let Some(row) = list.get_mut(at) else {
                    return;
                };
                if let Some(model) = clean_opt(model.as_ref(), SUBAGENT_TEXT_MAX) {
                    row.model = Some(model);
                }
                if tokens.is_some() {
                    row.tokens = *tokens;
                }
            }
            (ConversationStep::Ended { status, ended_ms }, Some(at)) => {
                if let Some(row) = list.get_mut(at)
                    && *status != SubagentStatus::Running
                    && row.status == SubagentStatus::Running
                {
                    row.end(*status, *ended_ms, now_ms);
                }
            }
            (ConversationStep::Started { .. }, Some(_))
            | (ConversationStep::Turn { .. } | ConversationStep::Ended { .. }, None) => {}
        }
        // A change that added nothing leaves a list that was not there unset.
        if !had_list && self.subagents.as_ref().is_some_and(Vec::is_empty) {
            self.subagents = None;
        }
    }

    /// One subagent by id: an unknown one is added when it runs; a known one takes the fields
    /// the change has, and no status or time, with one exception: a change that says `Running`
    /// for one that ended starts it again, now (the agent resumed it). Its depth is taken when
    /// it is not 0.
    fn upsert(&mut self, subagent: &Subagent, now_ms: u64) {
        let Some(new) = subagent.cleaned() else {
            return;
        };
        if let Some(known) = self.subagents.iter_mut().flatten().find(|s| s.id == new.id) {
            if new.status == SubagentStatus::Running && known.status != SubagentStatus::Running {
                known.status = SubagentStatus::Running;
                known.started_ms = now_ms;
                known.ended_ms = None;
            }
            for (slot, value) in [
                (&mut known.title, new.title),
                (&mut known.agent, new.agent),
                (&mut known.model, new.model),
                (&mut known.effort, new.effort),
            ] {
                if value.is_some() {
                    *slot = value;
                }
            }
            if new.tokens.is_some() {
                known.tokens = new.tokens;
            }
            if new.depth != 0 {
                known.depth = new.depth;
            }
            return;
        }
        if new.status != SubagentStatus::Running {
            return;
        }
        let started_ms = if new.started_ms == 0 {
            now_ms
        } else {
            new.started_ms
        };
        self.subagents.get_or_insert_with(Vec::new).push(Subagent {
            started_ms,
            ended_ms: None,
            ..new
        });
    }

    /// The whole current list: known ids take its fields, status and end; a running one it
    /// leaves out ended; an ended one that runs in it started again; new ones are added; the
    /// stored list takes its order, the ones it left out after it (a stable sort). The
    /// first [`REPORT_MAX`] entries are read, wherever they stand in the list: what is kept of
    /// them past [`SUBAGENTS_MAX`] is decided by [`AgentInfo::trim_subagents`], never by an
    /// entry's place.
    fn report(&mut self, list: &[Subagent], now_ms: u64) {
        let stored = self.subagents.get_or_insert_with(Vec::new);
        let mut seen: Vec<String> = Vec::new();
        for new in list.iter().filter_map(Subagent::cleaned).take(REPORT_MAX) {
            if seen.contains(&new.id) {
                continue;
            }
            seen.push(new.id.clone());
            let runs = new.status == SubagentStatus::Running;
            match stored.iter_mut().find(|s| s.id == new.id) {
                Some(known) => {
                    let restarted = runs && known.status != SubagentStatus::Running;
                    let started_ms = if restarted { now_ms } else { known.started_ms };
                    let ended_ms = if runs {
                        None
                    } else {
                        new.ended_ms.or(known.ended_ms).or(Some(now_ms))
                    };
                    *known = Subagent {
                        started_ms,
                        ended_ms,
                        conversation: known.conversation.take(),
                        ..new
                    };
                }
                None => {
                    let started_ms = if new.started_ms == 0 {
                        now_ms
                    } else {
                        new.started_ms
                    };
                    let ended_ms = if runs {
                        None
                    } else {
                        new.ended_ms.or(Some(now_ms))
                    };
                    stored.push(Subagent {
                        started_ms,
                        ended_ms,
                        ..new
                    });
                }
            }
        }
        for gone in stored
            .iter_mut()
            .filter(|s| s.status == SubagentStatus::Running && !seen.contains(&s.id))
        {
            gone.end(SubagentStatus::Done, now_ms, now_ms);
        }
        // The list's order is the agent's (OpenCode's tree order): its entries in that order,
        // then the ones it left out, in the order they had.
        let place = |s: &Subagent| seen.iter().position(|id| *id == s.id).unwrap_or(usize::MAX);
        stored.sort_by_key(place);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000_000;

    fn update(changes: Vec<Change>) -> Update {
        Update { changes }
    }

    fn apply(info: &mut AgentInfo, changes: Vec<Change>) -> bool {
        info.apply(&update(changes), NOW)
    }

    fn sub(id: &str, status: SubagentStatus) -> Subagent {
        Subagent {
            id: id.into(),
            depth: 0,
            title: None,
            agent: None,
            model: None,
            effort: None,
            tokens: None,
            status,
            started_ms: 0,
            ended_ms: None,
            conversation: None,
        }
    }

    fn running(id: &str) -> Subagent {
        sub(id, SubagentStatus::Running)
    }

    fn subs(info: &AgentInfo) -> Vec<(&str, SubagentStatus)> {
        info.subagents
            .iter()
            .flatten()
            .map(|s| (s.id.as_str(), s.status))
            .collect()
    }

    fn find<'a>(info: &'a AgentInfo, id: &str) -> &'a Subagent {
        info.subagents
            .iter()
            .flatten()
            .find(|s| s.id == id)
            .unwrap()
    }

    fn meter(label: &str, percent: f32) -> Meter {
        Meter {
            label: label.into(),
            percent,
            resets_at_ms: Some(5),
            reset_text: None,
        }
    }

    fn conversation(id: &str, step: ConversationStep) -> Change {
        Change::Conversation {
            conversation: id.into(),
            step,
        }
    }

    fn started(id: &str) -> Change {
        conversation(id, ConversationStep::Started { started_ms: 0 })
    }

    fn bound(info: &AgentInfo) -> Vec<(&str, Option<&str>)> {
        info.subagents
            .iter()
            .flatten()
            .map(|s| (s.id.as_str(), s.conversation.as_deref()))
            .collect()
    }

    #[test]
    fn a_conversation_binds_the_oldest_running_subagent_without_one() {
        let mut info = AgentInfo::default();
        let at = |id: &str, ms| Subagent {
            started_ms: ms,
            ..running(id)
        };
        apply(
            &mut info,
            vec![
                Change::Subagent(at("b", 20)),
                Change::Subagent(at("a", 10)),
                Change::Subagent(at("ended", 5)),
                Change::SubagentEnded {
                    id: "ended".into(),
                    status: SubagentStatus::Done,
                    ended_ms: 0,
                },
            ],
        );
        // By start time, not by place in the list (kept as it arrived), and never an ended one.
        assert!(apply(&mut info, vec![started("c1")]));
        assert!(apply(&mut info, vec![started("c2")]));
        assert_eq!(
            bound(&info),
            [("b", Some("c2")), ("a", Some("c1")), ("ended", None)]
        );
        // A second start of a bound conversation changes nothing.
        assert!(!apply(&mut info, vec![started("c1")]));
        // With none left to bind, it is a running subagent of its own, started now.
        assert!(apply(&mut info, vec![started("c3")]));
        assert_eq!(
            info.subagents.as_ref().and_then(|l| l.last()),
            Some(&Subagent {
                started_ms: NOW,
                conversation: Some("c3".into()),
                ..running("c3")
            })
        );
        // A later `Subagent` change of a bound one keeps its conversation, and cannot set one.
        apply(
            &mut info,
            vec![Change::Subagent(Subagent {
                conversation: Some("forged".into()),
                ..running("a")
            })],
        );
        apply(
            &mut info,
            vec![Change::Subagent(Subagent {
                conversation: Some("forged".into()),
                ..running("new")
            })],
        );
        assert_eq!(
            bound(&info),
            [
                ("b", Some("c2")),
                ("a", Some("c1")),
                ("ended", None),
                ("c3", Some("c3")),
                ("new", None),
            ]
        );
    }

    #[test]
    fn a_conversations_turn_and_end_reach_its_subagent_only() {
        let mut info = AgentInfo::default();
        apply(
            &mut info,
            vec![
                Change::Subagent(running("a")),
                Change::Subagent(running("b")),
                started("c1"),
            ],
        );
        let turn = |model: &str, tokens| {
            conversation(
                "c1",
                ConversationStep::Turn {
                    model: Some(model.into()),
                    tokens: Some(tokens),
                },
            )
        };
        assert!(apply(&mut info, vec![turn("Sonnet 5.5\nsecond line", 42)]));
        assert_eq!(find(&info, "a").model.as_deref(), Some("Sonnet 5.5"));
        assert_eq!(find(&info, "a").tokens, Some(42));
        assert_eq!(find(&info, "b").tokens, None);
        // A turn without a model or tokens keeps what it had.
        apply(
            &mut info,
            vec![conversation(
                "c1",
                ConversationStep::Turn {
                    model: Some(" ".into()),
                    tokens: None,
                },
            )],
        );
        assert_eq!(find(&info, "a").model.as_deref(), Some("Sonnet 5.5"));
        assert_eq!(find(&info, "a").tokens, Some(42));
        let ended = |id: &str, status| {
            conversation(
                id,
                ConversationStep::Ended {
                    status,
                    ended_ms: 0,
                },
            )
        };
        // `Running` is no end; then it ends, once.
        assert!(!apply(
            &mut info,
            vec![ended("c1", SubagentStatus::Running)]
        ));
        assert!(apply(&mut info, vec![ended("c1", SubagentStatus::Failed)]));
        assert!(!apply(&mut info, vec![ended("c1", SubagentStatus::Done)]));
        assert_eq!(
            subs(&info),
            [
                ("a", SubagentStatus::Failed),
                ("b", SubagentStatus::Running)
            ]
        );
        assert_eq!(find(&info, "a").ended_ms, Some(NOW));
        // A conversation bound to nothing changes nothing, and adds no list where there was
        // none; a blank one is no conversation.
        let stray = conversation(
            "c9",
            ConversationStep::Turn {
                model: Some("x".into()),
                tokens: Some(1),
            },
        );
        assert!(!apply(
            &mut info,
            vec![stray, ended("c9", SubagentStatus::Done)]
        ));
        // A turn of one that ended still fills its numbers; its end stays.
        assert!(apply(&mut info, vec![turn("Opus 5.5", 43)]));
        assert_eq!(
            (find(&info, "a").status, find(&info, "a").tokens),
            (SubagentStatus::Failed, Some(43))
        );
        let mut empty = AgentInfo::default();
        assert!(!apply(
            &mut empty,
            vec![
                conversation(
                    "c9",
                    ConversationStep::Turn {
                        model: None,
                        tokens: Some(1)
                    }
                ),
                ended("c9", SubagentStatus::Done),
                started(" \n"),
            ]
        ));
        assert_eq!(empty.subagents, None);
        // An empty list the agent reported stays an empty list.
        let mut reported = AgentInfo::default();
        apply(&mut reported, vec![Change::Subagents(Vec::new())]);
        apply(&mut reported, vec![ended("c9", SubagentStatus::Done)]);
        assert_eq!(reported.subagents, Some(Vec::new()));
    }

    #[test]
    fn a_conversation_is_bounded_and_never_on_the_wire() {
        let mut info = AgentInfo::default();
        let long = "c".repeat(500);
        apply(&mut info, vec![started(&long)]);
        let row = info.subagents.as_ref().and_then(|l| l.first()).unwrap();
        assert_eq!(row.id, "c".repeat(SUBAGENT_ID_MAX));
        assert_eq!(row.conversation, Some("c".repeat(SUBAGENT_ID_MAX)));
        // A client gets the row without it: it is the daemon's own.
        let bytes = postcard::to_stdvec(&info).unwrap();
        let sent: AgentInfo = postcard::from_bytes(&bytes).unwrap();
        let row = sent.subagents.as_ref().and_then(|l| l.first()).unwrap();
        assert_eq!(row.conversation, None);
        assert_eq!(row.id, "c".repeat(SUBAGENT_ID_MAX));
        // The change itself goes over the wire as it is.
        let change = started("c1");
        let bytes = postcard::to_stdvec(&change).unwrap();
        assert_eq!(postcard::from_bytes::<Change>(&bytes).unwrap(), change);
    }

    #[test]
    fn everything_is_empty_by_default_and_an_empty_update_changes_nothing() {
        let mut info = AgentInfo::default();
        assert_eq!(info.title, None);
        assert_eq!(info.subagents, None);
        assert!(info.pending.is_empty());
        assert!(!apply(&mut info, Vec::new()));
        assert_eq!(info, AgentInfo::default());
    }

    #[test]
    fn texts_are_cut_to_their_first_line_and_cleaned() {
        let mut info = AgentInfo::default();
        let long = format!("\n  \u{1b}[1mFix\tthe{}\nsecond line", "é".repeat(300));
        assert!(apply(
            &mut info,
            vec![
                Change::Title(Some(long)),
                Change::Version(Some("v".repeat(100))),
            ]
        ));
        let title = info.title.clone().unwrap();
        assert_eq!(title.chars().count(), TITLE_MAX);
        assert!(title.starts_with("[1mFixtheé"), "{title}");
        assert!(!title.contains("second"));
        assert_eq!(info.version.as_deref(), Some("v".repeat(32).as_str()));
        // A blank text is no text.
        assert!(apply(
            &mut info,
            vec![Change::Title(Some(" \n\u{7}".into()))]
        ));
        assert_eq!(info.title, None);
        // The same value again changes nothing.
        apply(&mut info, vec![Change::Title(Some("a".into()))]);
        assert!(!apply(&mut info, vec![Change::Title(Some("a".into()))]));
    }

    #[test]
    fn lists_are_cut_to_their_bounds() {
        let mut info = AgentInfo::default();
        let servers = (0..40)
            .map(|i| McpServer {
                name: format!("{i}-{}", "n".repeat(100)),
                status: McpStatus::Connected,
            })
            .chain([McpServer {
                name: " \n".into(),
                status: McpStatus::Failed,
            }])
            .collect();
        let meters = (0..10)
            .map(|i| Meter {
                label: "l".repeat(50),
                percent: [f32::NAN, -3.0, 250.0, 42.5, f32::INFINITY, -0.0]
                    .get(i)
                    .copied()
                    .unwrap_or(1.0),
                resets_at_ms: None,
                reset_text: Some("r".repeat(90)),
            })
            .collect();
        apply(
            &mut info,
            vec![
                Change::Mcp(Some(servers)),
                Change::Meters(Some(meters)),
                Change::Provider(Some(Provider {
                    name: Some("p".repeat(100)),
                    model: Some("m".repeat(100)),
                    effort: Some("e".repeat(100)),
                    id: Some("i".repeat(100)),
                })),
            ],
        );
        let mcp = info.mcp.clone().unwrap();
        assert_eq!(mcp.len(), MCP_MAX);
        assert!(mcp.iter().all(|s| s.name.chars().count() == NAME_MAX));
        let meters = info.meters.clone().unwrap();
        assert_eq!(meters.len(), METERS_MAX);
        assert!(meters.iter().all(|m| m.label.len() == METER_LABEL_MAX));
        assert!(
            meters
                .iter()
                .all(|m| m.reset_text.as_ref().map(String::len) == Some(RESET_TEXT_MAX))
        );
        let shares: Vec<u32> = meters.iter().map(|m| m.percent.to_bits()).collect();
        let want = [0.0f32, 0.0, 100.0, 42.5, 0.0, 0.0].map(f32::to_bits);
        assert_eq!(shares, want);
        let provider = info.provider.clone().unwrap();
        for field in [provider.name, provider.model, provider.effort, provider.id] {
            assert_eq!(field.map(|f| f.len()), Some(NAME_MAX));
        }
        // An empty list is a real "none", `None` hides the part.
        apply(&mut info, vec![Change::Mcp(Some(Vec::new()))]);
        assert_eq!(info.mcp, Some(Vec::new()));
        apply(&mut info, vec![Change::Mcp(None), Change::Context(None)]);
        assert_eq!(info.mcp, None);
    }

    #[test]
    fn each_change_touches_only_its_part() {
        let mut info = AgentInfo::default();
        apply(
            &mut info,
            vec![
                Change::Title(Some("t".into())),
                Change::Version(Some("1.2".into())),
                Change::Context(Some(Context {
                    used: 10,
                    window: 200,
                })),
                Change::Mcp(Some(vec![McpServer {
                    name: "docs".into(),
                    status: McpStatus::NeedsAuth,
                }])),
                Change::Provider(Some(Provider {
                    name: Some("Anthropic".into()),
                    model: Some("opus".into()),
                    effort: None,
                    id: Some("claude-agent".into()),
                })),
                Change::Meters(Some(vec![meter("7d", 9.0)])),
                Change::Subagent(running("a")),
            ],
        );
        let full = info.clone();
        // The model and the effort can come in different events: each keeps the other.
        apply(
            &mut info,
            vec![Change::Provider(Some(Provider {
                name: None,
                model: None,
                effort: Some("high".into()),
                id: None,
            }))],
        );
        // The id is merged like the others: `None` keeps it.
        assert_eq!(
            info.provider,
            Some(Provider {
                name: Some("Anthropic".into()),
                model: Some("opus".into()),
                effort: Some("high".into()),
                id: Some("claude-agent".into()),
            })
        );
        assert_eq!(info.meters, full.meters);
        // A provider the agent does not have keeps the meters too.
        apply(&mut info, vec![Change::Provider(None)]);
        assert_eq!(info.provider, None);
        assert_eq!(info.meters, Some(vec![meter("7d", 9.0)]));
        for (change, part) in [
            (Change::Title(None), Part::Title),
            (Change::Version(None), Part::Version),
            (Change::Context(None), Part::Context),
            (Change::Mcp(None), Part::Mcp),
            (Change::Meters(None), Part::Meters),
            (Change::Subagents(Vec::new()), Part::Subagents),
        ] {
            assert_eq!(change.part(), part);
            let mut one = full.clone();
            assert!(apply(&mut one, vec![change]), "{part:?}");
            let same = [
                (Part::Title, one.title == full.title),
                (Part::Version, one.version == full.version),
                (Part::Context, one.context == full.context),
                (Part::Mcp, one.mcp == full.mcp),
                (Part::Provider, one.provider == full.provider),
                (Part::Meters, one.meters == full.meters),
                (Part::Subagents, one.subagents == full.subagents),
            ];
            for (other, kept) in same {
                assert_eq!(kept, other != part, "{part:?} against {other:?}");
            }
        }
    }

    #[test]
    fn an_update_without_meters_drops_only_them() {
        let update = update(vec![
            Change::Title(Some("t".into())),
            Change::Meters(Some(vec![meter("5h", 50.0)])),
            Change::Meters(None),
            Change::Provider(None),
        ])
        .without_meters();
        assert_eq!(
            update.changes,
            [Change::Title(Some("t".into())), Change::Provider(None)]
        );
    }

    #[test]
    fn an_upsert_adds_a_running_subagent_and_fills_a_known_one() {
        let mut info = AgentInfo::default();
        // An unknown id that does not run is not added.
        assert!(!apply(
            &mut info,
            vec![Change::Subagent(sub("gone", SubagentStatus::Done))]
        ));
        assert_eq!(info.subagents, None);
        apply(
            &mut info,
            vec![Change::Subagent(Subagent {
                depth: 9,
                title: Some("t".repeat(300)),
                started_ms: 500,
                ended_ms: Some(7),
                ..running(&"i".repeat(200))
            })],
        );
        let id = "i".repeat(SUBAGENT_ID_MAX);
        let added = find(&info, &id).clone();
        assert_eq!(added.depth, DEPTH_MAX);
        assert_eq!(
            added.title.as_ref().map(String::len),
            Some(SUBAGENT_TEXT_MAX)
        );
        assert_eq!((added.started_ms, added.ended_ms), (500, None));
        // Without a time of its own, it started now.
        apply(&mut info, vec![Change::Subagent(running("b"))]);
        assert_eq!(find(&info, "b").started_ms, NOW);
        // A known id takes the fields the change has, and no status or time.
        apply(
            &mut info,
            vec![Change::Subagent(Subagent {
                agent: Some("explore".into()),
                tokens: Some(1200),
                depth: 2,
                started_ms: 9,
                ended_ms: Some(10),
                ..sub("b", SubagentStatus::Failed)
            })],
        );
        let b = find(&info, "b");
        assert_eq!(b.agent.as_deref(), Some("explore"));
        assert_eq!((b.tokens, b.depth), (Some(1200), 2));
        assert_eq!(
            (b.status, b.started_ms, b.ended_ms),
            (SubagentStatus::Running, NOW, None)
        );
        apply(
            &mut info,
            vec![Change::Subagent(Subagent {
                model: Some("haiku".into()),
                ..running("b")
            })],
        );
        let b = find(&info, "b");
        assert_eq!(b.agent.as_deref(), Some("explore"));
        assert_eq!((b.model.as_deref(), b.depth), (Some("haiku"), 2));
        // A blank id names nothing.
        assert!(!apply(&mut info, vec![Change::Subagent(running(" \n"))]));
    }

    #[test]
    fn an_end_ends_a_running_subagent_only() {
        let mut info = AgentInfo::default();
        apply(
            &mut info,
            vec![
                Change::Subagent(running("a")),
                Change::Subagent(running("b")),
                Change::Subagent(running("c")),
            ],
        );
        let end = |id: &str, status, ended_ms| Change::SubagentEnded {
            id: id.into(),
            status,
            ended_ms,
        };
        // An unknown id is ignored.
        assert!(!apply(&mut info, vec![end("x", SubagentStatus::Done, 5)]));
        assert!(apply(&mut info, vec![end("a", SubagentStatus::Failed, 77)]));
        assert_eq!(
            (find(&info, "a").status, find(&info, "a").ended_ms),
            (SubagentStatus::Failed, Some(77))
        );
        // An ended one is not ended again, and an upsert that does not say it runs changes
        // neither its status nor its times.
        assert!(!apply(&mut info, vec![end("a", SubagentStatus::Done, 99)]));
        for status in [SubagentStatus::Done, SubagentStatus::Stopped] {
            let upsert = Subagent {
                started_ms: 5,
                ended_ms: Some(6),
                ..sub("a", status)
            };
            assert!(!apply(&mut info, vec![Change::Subagent(upsert)]));
        }
        assert_eq!(find(&info, "a").status, SubagentStatus::Failed);
        // An end that says "running" ends nothing.
        assert!(!apply(
            &mut info,
            vec![end("b", SubagentStatus::Running, 5)]
        ));
        // Every running one at once, at the time of the update when it gives none.
        assert!(apply(
            &mut info,
            vec![Change::EndRunning {
                status: SubagentStatus::Stopped,
                ended_ms: 0,
            }]
        ));
        assert_eq!(
            subs(&info),
            [
                ("a", SubagentStatus::Failed),
                ("b", SubagentStatus::Stopped),
                ("c", SubagentStatus::Stopped),
            ]
        );
        assert_eq!(find(&info, "a").ended_ms, Some(77));
        assert_eq!(find(&info, "b").ended_ms, Some(NOW));
    }

    #[test]
    fn a_running_upsert_of_an_ended_subagent_starts_it_again() {
        let mut info = AgentInfo::default();
        let first = Subagent {
            title: Some("the task".into()),
            tokens: Some(40),
            started_ms: 100,
            ..running("a")
        };
        let other = Subagent {
            started_ms: 200,
            ..running("b")
        };
        apply(
            &mut info,
            vec![Change::Subagent(first), Change::Subagent(other)],
        );
        // While it runs, a second start changes neither its status nor its start.
        let again = Subagent {
            started_ms: 300,
            ..running("a")
        };
        assert!(!apply(&mut info, vec![Change::Subagent(again.clone())]));
        assert_eq!(find(&info, "a").started_ms, 100);
        apply(
            &mut info,
            vec![Change::SubagentEnded {
                id: "a".into(),
                status: SubagentStatus::Done,
                ended_ms: 250,
            }],
        );
        assert_eq!(find(&info, "a").ended_ms, Some(250));
        // Ended, it starts again at the time of the update, whatever start the change names;
        // it keeps the fields it had and takes the ones the change has.
        let resumed = Subagent {
            model: Some("Opus".into()),
            ..again
        };
        assert!(apply(&mut info, vec![Change::Subagent(resumed)]));
        assert_eq!(
            find(&info, "a"),
            &Subagent {
                title: Some("the task".into()),
                model: Some("Opus".into()),
                tokens: Some(40),
                started_ms: NOW,
                ..running("a")
            }
        );
        // It keeps its place in the list (never sorted again), and can end again.
        assert_eq!(
            subs(&info),
            [
                ("a", SubagentStatus::Running),
                ("b", SubagentStatus::Running)
            ]
        );
        apply(
            &mut info,
            vec![Change::SubagentEnded {
                id: "a".into(),
                status: SubagentStatus::Stopped,
                ended_ms: 0,
            }],
        );
        let a = find(&info, "a");
        assert_eq!(
            (a.status, a.started_ms, a.ended_ms),
            (SubagentStatus::Stopped, NOW, Some(NOW))
        );
    }

    #[test]
    fn a_whole_list_ends_by_absence_and_restarts() {
        let mut info = AgentInfo::default();
        info.apply(
            &update(vec![Change::Subagents(vec![
                Subagent {
                    started_ms: 100,
                    title: Some("first".into()),
                    ..running("a")
                },
                Subagent {
                    started_ms: 200,
                    ..running("b")
                },
                Subagent {
                    started_ms: 300,
                    ..sub("c", SubagentStatus::Failed)
                },
            ])]),
            1_000,
        );
        assert_eq!(find(&info, "a").started_ms, 100);
        // A new one that ended has its end, now when it gives none.
        assert_eq!(find(&info, "c").ended_ms, Some(1_000));
        // `a` is left out: it is done. `b` takes the list's fields and end.
        info.apply(
            &update(vec![Change::Subagents(vec![
                Subagent {
                    tokens: Some(5),
                    ended_ms: Some(1_500),
                    started_ms: 999,
                    ..sub("b", SubagentStatus::Stopped)
                },
                running("d"),
            ])]),
            2_000,
        );
        let a = find(&info, "a");
        assert_eq!((a.status, a.ended_ms), (SubagentStatus::Done, Some(2_000)));
        assert_eq!(a.title.as_deref(), Some("first"));
        let b = find(&info, "b");
        assert_eq!(
            (b.status, b.started_ms, b.ended_ms, b.tokens),
            (SubagentStatus::Stopped, 200, Some(1_500), Some(5))
        );
        // `c` ended earlier and stays as it was; `d` is new and started now.
        assert_eq!(find(&info, "c").ended_ms, Some(1_000));
        assert_eq!(find(&info, "d").started_ms, 2_000);
        // An ended one that runs in the list starts again, now.
        info.apply(&update(vec![Change::Subagents(vec![running("a")])]), 3_000);
        let a = find(&info, "a");
        assert_eq!(
            (a.status, a.started_ms, a.ended_ms),
            (SubagentStatus::Running, 3_000, None)
        );
        assert_eq!(find(&info, "d").status, SubagentStatus::Done);
        // In the last list's order, then the ones it left out as they were.
        let order: Vec<&str> = subs(&info).iter().map(|(id, _)| *id).collect();
        // (The second list was `b`, `d`: then `a` and `c`, which it left out.)
        assert_eq!(order, ["a", "b", "d", "c"]);
        // An empty list ends what runs and stays a real list.
        info.apply(&update(vec![Change::Subagents(Vec::new())]), 4_000);
        assert!(
            subs(&info)
                .iter()
                .all(|(_, s)| *s != SubagentStatus::Running)
        );
        assert_eq!(info.subagents.as_ref().map(Vec::len), Some(4));
    }

    #[test]
    fn the_shown_subagent_is_always_one_of_the_list() {
        let mut info = AgentInfo::default();
        // Not a subagent (none yet): nothing shown.
        info.apply(&update(vec![Change::Shown(Some("a".into()))]), 1_000);
        assert_eq!(info.shown, None);
        info.apply(
            &update(vec![
                Change::Subagents(vec![running("a"), running("b")]),
                Change::Shown(Some("b".into())),
            ]),
            1_000,
        );
        assert_eq!(info.shown.as_deref(), Some("b"));
        // Another id that is not listed clears it; `None` too.
        info.apply(&update(vec![Change::Shown(Some("zz".into()))]), 1_000);
        assert_eq!(info.shown, None);
        info.apply(&update(vec![Change::Shown(Some("a".into()))]), 1_000);
        info.apply(&update(vec![Change::Shown(None)]), 1_000);
        assert_eq!(info.shown, None);
        // It leaves the list (trimmed away): cleared.
        info.apply(&update(vec![Change::Shown(Some("a".into()))]), 1_000);
        let many: Vec<Subagent> = (0..SUBAGENTS_MAX + 2)
            .map(|i| {
                let mut s = running(&format!("n{i}"));
                s.started_ms = 10_000 + i as u64;
                s
            })
            .collect();
        info.apply(
            &update(vec![Change::EndRunning {
                status: SubagentStatus::Done,
                ended_ms: 0,
            }]),
            2_000,
        );
        for s in many {
            info.apply(&update(vec![Change::Subagent(s)]), 3_000);
        }
        assert!(!subs(&info).iter().any(|(id, _)| *id == "a"));
        assert_eq!(info.shown, None);
    }

    #[test]
    fn a_whole_list_keeps_the_agents_order_not_start_order() {
        // OpenCode's tree order: `child` of `a` right after it, though `b` started before it.
        let at = |id: &str, ms| Subagent {
            started_ms: ms,
            ..running(id)
        };
        let mut info = AgentInfo::default();
        let list = vec![at("a", 100), at("child", 300), at("b", 200)];
        info.apply(&update(vec![Change::Subagents(list.clone())]), 1_000);
        let order = |info: &AgentInfo| -> Vec<String> {
            subs(info).iter().map(|(id, _)| (*id).to_string()).collect()
        };
        assert_eq!(order(&info), ["a", "child", "b"]);
        // The next snapshot, unchanged, keeps it; an upsert changes no place.
        info.apply(&update(vec![Change::Subagents(list)]), 2_000);
        apply(&mut info, vec![Change::Subagent(at("b", 0))]);
        assert_eq!(order(&info), ["a", "child", "b"]);
    }

    #[test]
    fn a_resumed_subagent_keeps_its_place_and_its_number() {
        let at = |id: &str, ms| Subagent {
            started_ms: ms,
            ..running(id)
        };
        let mut info = AgentInfo::default();
        apply(
            &mut info,
            vec![
                Change::Subagent(at("first", 100)),
                Change::Subagent(at("second", 200)),
                Change::SubagentEnded {
                    id: "first".into(),
                    status: SubagentStatus::Done,
                    ended_ms: 300,
                },
            ],
        );
        // Resumed: it runs again from now, still first in the list (number 1).
        apply(&mut info, vec![Change::Subagent(at("first", 0))]);
        assert_eq!(
            subs(&info),
            [
                ("first", SubagentStatus::Running),
                ("second", SubagentStatus::Running)
            ]
        );
        assert_eq!(find(&info, "first").started_ms, NOW);
    }

    #[test]
    fn past_the_limit_the_oldest_ended_subagents_go_first() {
        let mut info = AgentInfo::default();
        let started = |i: u64| Subagent {
            started_ms: i + 1,
            ..running(&format!("s{i}"))
        };
        apply(
            &mut info,
            (0..64).map(|i| Change::Subagent(started(i))).collect(),
        );
        let end = |i: u64| Change::SubagentEnded {
            id: format!("s{i}"),
            status: SubagentStatus::Done,
            ended_ms: 0,
        };
        apply(&mut info, vec![end(10), end(20)]);
        apply(&mut info, vec![Change::Subagent(started(64))]);
        let list = info.subagents.clone().unwrap();
        assert_eq!(list.len(), SUBAGENTS_MAX);
        assert!(list.iter().all(|s| s.id != "s10"));
        assert!(list.iter().any(|s| s.id == "s20"));
        apply(
            &mut info,
            vec![Change::Subagent(started(65)), Change::Subagent(started(66))],
        );
        // No ended one is left: the oldest running one goes.
        let list = info.subagents.clone().unwrap();
        assert_eq!(list.len(), SUBAGENTS_MAX);
        assert!(list.iter().all(|s| s.id != "s20" && s.id != "s0"));
        assert_eq!(list.first().map(|s| s.id.as_str()), Some("s1"));
        assert_eq!(list.last().map(|s| s.id.as_str()), Some("s66"));
    }

    /// `s<i>`, started at `i + 1`.
    fn numbered(i: u64, status: SubagentStatus) -> Subagent {
        Subagent {
            started_ms: i + 1,
            ..sub(&format!("s{i}"), status)
        }
    }

    fn ids(info: &AgentInfo) -> Vec<String> {
        subs(info).iter().map(|(id, _)| (*id).to_string()).collect()
    }

    #[test]
    fn a_whole_list_longer_than_the_limit_drops_the_oldest_ended_not_its_tail() {
        // 70 subagents: the first 20 ended, the last 50 still run.
        let list: Vec<Subagent> = (0..70)
            .map(|i| {
                let status = if i < 20 {
                    SubagentStatus::Done
                } else {
                    SubagentStatus::Running
                };
                numbered(i, status)
            })
            .collect();
        let mut info = AgentInfo::default();
        assert!(apply(&mut info, vec![Change::Subagents(list.clone())]));
        let kept: Vec<String> = (6..70).map(|i| format!("s{i}")).collect();
        assert_eq!(ids(&info), kept, "the six oldest ended ones are dropped");
        for i in 20..70 {
            let s = find(&info, &format!("s{i}"));
            assert_eq!((s.status, s.ended_ms), (SubagentStatus::Running, None));
        }
        // The same report again: the running ones past the 64th place are known and still in
        // the list, so they are not ended, and nothing changes.
        assert!(!apply(&mut info, vec![Change::Subagents(list.clone())]));
        assert_eq!(ids(&info), kept);
        assert_eq!(find(&info, "s69").status, SubagentStatus::Running);
        // A later report where one of them is left out still ends that one.
        let mut shorter = list;
        shorter.retain(|s| s.id != "s69");
        assert!(apply(&mut info, vec![Change::Subagents(shorter)]));
        let last = find(&info, "s69");
        assert_eq!(
            (last.status, last.ended_ms),
            (SubagentStatus::Done, Some(NOW))
        );
    }

    #[test]
    fn more_running_subagents_than_the_limit_keep_the_newest() {
        // No ended one to drop: the oldest running ones go, in a whole list as in upserts.
        let running_list = |n: u64| -> Vec<Subagent> {
            (0..n)
                .map(|i| numbered(i, SubagentStatus::Running))
                .collect()
        };
        let mut info = AgentInfo::default();
        apply(&mut info, vec![Change::Subagents(running_list(70))]);
        let newest: Vec<String> = (6..70).map(|i| format!("s{i}")).collect();
        assert_eq!(ids(&info), newest);
        assert!(
            subs(&info)
                .iter()
                .all(|(_, s)| *s == SubagentStatus::Running)
        );
        // The same report again changes nothing: the dropped ones do not come back as ended.
        assert!(!apply(&mut info, vec![Change::Subagents(running_list(70))]));
        assert_eq!(ids(&info), newest);
        // An ended one goes before any running one, however new it is.
        let mut with_ended = running_list(70);
        with_ended.push(numbered(70, SubagentStatus::Failed));
        apply(&mut info, vec![Change::Subagents(with_ended)]);
        assert_eq!(ids(&info), newest);
        // Without times of their own they all started now: the later in the list are kept.
        let mut untimed = AgentInfo::default();
        let list = (0..70).map(|i| running(&format!("u{i}"))).collect();
        apply(&mut untimed, vec![Change::Subagents(list)]);
        let later: Vec<String> = (6..70).map(|i| format!("u{i}")).collect();
        assert_eq!(ids(&untimed), later);
        // A report is read up to 256 entries; of those the newest 64 are kept.
        let mut long = AgentInfo::default();
        apply(&mut long, vec![Change::Subagents(running_list(300))]);
        let read: Vec<String> = (192..256).map(|i| format!("s{i}")).collect();
        assert_eq!(ids(&long), read);
        // Several lists in one update never grow the list past the limit either.
        let mut many = AgentInfo::default();
        let changes = (0..5)
            .map(|_| Change::Subagents(running_list(300)))
            .collect();
        apply(&mut many, changes);
        assert_eq!(ids(&many), read);
    }

    #[test]
    fn an_update_is_cut_at_128_changes() {
        let mut info = AgentInfo::default();
        let changes = (0..200)
            .map(|i| Change::Title(Some(format!("t{i}"))))
            .collect();
        apply(&mut info, changes);
        assert_eq!(info.title.as_deref(), Some("t127"));
    }

    #[test]
    fn the_table_of_pending_parts() {
        use Part::{Context, Mcp, Provider};
        assert_eq!(fills(AgentKind::Claude), [Context, Provider]);
        assert_eq!(fills(AgentKind::OpenCode), [Context, Mcp, Provider]);
        assert_eq!(fills(AgentKind::Antigravity), [Context, Mcp, Provider]);
        for kind in AgentKind::ALL {
            assert_eq!(AgentInfo::new(kind).pending, fills(kind));
            assert!(!fills(kind).contains(&Part::Subagents));
            assert!(!fills(kind).contains(&Part::Meters));
        }
    }

    #[test]
    fn a_part_stays_pending_until_a_change_speaks_of_it() {
        let mut info = AgentInfo::new(AgentKind::OpenCode);
        // A first report without context: a title and a subagent leave every part pending.
        assert!(apply(
            &mut info,
            vec![
                Change::Title(Some("t".into())),
                Change::Subagent(running("a")),
                Change::Meters(None),
            ]
        ));
        assert_eq!(info.pending, [Part::Context, Part::Mcp, Part::Provider]);
        // `Some` and `None` both end the wait, and that alone is a change.
        assert!(apply(&mut info, vec![Change::Mcp(None)]));
        assert_eq!(info.pending, [Part::Context, Part::Provider]);
        assert!(apply(
            &mut info,
            vec![Change::Context(Some(Context { used: 1, window: 0 }))]
        ));
        assert_eq!(info.pending, [Part::Provider]);
        assert!(apply(&mut info, vec![Change::Provider(None)]));
        assert!(info.pending.is_empty());
    }

    #[test]
    fn a_new_session_keeps_only_the_meters() {
        let mut info = AgentInfo::new(AgentKind::Claude);
        apply(
            &mut info,
            vec![
                Change::Title(Some("t".into())),
                Change::Context(Some(Context { used: 1, window: 0 })),
                Change::Meters(Some(vec![meter("7d", 9.0)])),
                Change::Subagent(running("a")),
            ],
        );
        info.clear_session(AgentKind::Claude);
        assert_eq!(
            info,
            AgentInfo {
                meters: Some(vec![meter("7d", 9.0)]),
                ..AgentInfo::new(AgentKind::Claude)
            }
        );
    }

    #[test]
    fn an_info_survives_postcard() {
        let mut info = AgentInfo::new(AgentKind::Antigravity);
        apply(
            &mut info,
            vec![
                Change::Title(Some("t".into())),
                Change::Meters(Some(vec![meter("5h", 12.5)])),
                Change::Subagents(vec![running("a"), sub("b", SubagentStatus::Failed)]),
            ],
        );
        let bytes = postcard::to_allocvec(&info).unwrap();
        assert_eq!(postcard::from_bytes::<AgentInfo>(&bytes).unwrap(), info);
    }
}
