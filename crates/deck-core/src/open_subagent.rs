//! Opening a subagent in Claude Code or Antigravity by typing into the agent (DECK-59
//! sub-spec 10): neither has a plugin inside its TUI, but both have a subagent list a user
//! opens by typing. Pure: an [`Opener`] is given each screen the driver reads
//! ([`crate::screen::Screen`]) and answers the keys to send next or a verdict; the daemon
//! sends the keys, bounds the time and stops on the user's input.
//!
//! The screens are those of Claude Code 2.1.335 and Antigravity 1.5.23, recorded on 7 Dec
//! 2026 (`tests/fixtures/open-subagent/`). A screen the steps do not recognise is a stop.

use std::time::Duration;

use crate::agents::AgentKind;
use crate::keys::KeyCode;
use crate::screen::{Cell, Fg, Screen, text_of};

mod back;
#[cfg(test)]
mod tests;

pub use back::{BackToMain, shown};

/// What a daemon's driver runs: an [`Opener`] or a [`BackToMain`].
pub trait Driver: Send {
    fn agent(&self) -> Agent;
    /// The command it typed into the agent's prompt, once it did.
    fn typed(&self) -> Option<&'static str>;
    /// Whether it is closing what it opened (after a stop or [`Driver::give_up`]).
    fn closing(&self) -> bool;
    /// The stop it ends with now, with no more keys.
    fn verdict(&self) -> Stop;
    /// A timeout: what it opened is closed from the next step on, then it stops.
    fn give_up(&mut self);
    /// The next step for the screen as it is now.
    fn step(&mut self, screen: &Screen) -> Step;
}

impl Driver for Opener {
    fn agent(&self) -> Agent {
        Opener::agent(self)
    }
    fn typed(&self) -> Option<&'static str> {
        Opener::typed(self)
    }
    fn closing(&self) -> bool {
        Opener::closing(self)
    }
    fn verdict(&self) -> Stop {
        Opener::verdict(self)
    }
    fn give_up(&mut self) {
        Opener::give_up(self);
    }
    fn step(&mut self, screen: &Screen) -> Step {
        Opener::step(self, screen)
    }
}

/// The longest a step waits for the screen to change.
pub const STEP_TIMEOUT: Duration = Duration::from_secs(2);
/// The longest a driver runs before it gives up.
pub const DRIVER_TIMEOUT: Duration = Duration::from_secs(10);
/// The most keys a driver sends, closing included.
pub const MAX_KEYS: usize = 40;
/// How long after a driver ends an activity line, prompt or title equal to the command it
/// typed is still ignored: a hook's report can land late.
pub const COMMAND_QUIET: Duration = Duration::from_secs(5);

/// Claude Code's command for its list of background work.
const TASKS: &str = "/tasks";
/// Antigravity's command for its Agent Manager.
const AGENTS: &str = "/agents";
/// Antigravity's prompt mark and selection mark: SGR 94, palette colour 12.
const AG_MARK: Fg = Fg::Palette(12);
/// Antigravity's placeholder: SGR 90, palette colour 8.
const AG_PLACEHOLDER: Fg = Fg::Palette(8);

/// An agent a subagent can be opened in by keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Claude,
    Antigravity,
}

impl Agent {
    /// The agent of `kind`, when its subagents open by keys.
    pub fn of(kind: AgentKind) -> Option<Self> {
        match kind {
            AgentKind::Claude => Some(Self::Claude),
            AgentKind::Antigravity => Some(Self::Antigravity),
            AgentKind::OpenCode => None,
        }
    }

    /// Its name in a notice.
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Antigravity => "Antigravity",
        }
    }
}

/// The subagent to open, as deck knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Deck's title: Claude Code's description, Antigravity's `Role`.
    pub title: String,
    /// It runs, in deck's info.
    pub running: bool,
    /// Antigravity: its own conversation, bound by its hooks (sub-spec 05).
    pub conversation: Option<String>,
    /// Which of the subagents with the same title it is (0 first), and how many there are,
    /// in the order the agent draws its rows: deck's start order for Claude Code's panel, end
    /// order for its `/tasks` list, newest first for Antigravity ([`Target::order`]).
    pub nth: usize,
    pub of: usize,
}

/// One subagent of deck's list for [`Target::order`].
#[derive(Debug, Clone, Copy)]
pub struct Sibling<'a> {
    pub title: &'a str,
    pub running: bool,
    pub started_ms: u64,
    pub ended_ms: Option<u64>,
}

impl Target {
    /// `nth` and `of` of the subagent at `index` of deck's list (in start order) among those
    /// with its title, in the order `agent` draws them for it: Claude Code's panel (running
    /// ones, by start) or its `/tasks` list (finished ones, by end), Antigravity's manager
    /// (all, newest first).
    pub fn order(agent: Agent, list: &[Sibling<'_>], index: usize) -> (usize, usize) {
        let Some(me) = list.get(index) else {
            return (0, 0);
        };
        let mut same: Vec<(usize, &Sibling<'_>)> = list
            .iter()
            .enumerate()
            .filter(|(_, s)| s.title == me.title)
            .collect();
        match agent {
            Agent::Claude if me.running => same.retain(|(_, s)| s.running),
            Agent::Claude => {
                same.retain(|(_, s)| !s.running);
                same.sort_by_key(|(i, s)| (s.ended_ms.unwrap_or(s.started_ms), *i));
            }
            Agent::Antigravity => same.reverse(),
        }
        let nth = same.iter().position(|(i, _)| *i == index).unwrap_or(0);
        (nth, same.len())
    }
}

/// Why a driver stopped without opening the subagent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Deck has no title for it yet.
    NoTitle,
    /// The prompt holds a draft, or was not found.
    Draft,
    /// The agent shows a list or another subagent's view.
    ListOpen,
    /// Claude Code shows a subagent's transcript, and a finished one opens from the main view.
    GoBack,
    /// Claude Code's `/tasks` no longer lists it.
    NoLongerListed,
    /// Several rows show its title and their order does not tell which.
    Ambiguous,
    /// A timeout, a row not found, or a screen the steps do not recognise.
    Failed,
    /// The same, going back to the main conversation ([`BackToMain`]).
    BackFailed,
}

impl Stop {
    /// The notice for the session's clients.
    pub fn notice(self, agent: Agent) -> String {
        let name = agent.label();
        match self {
            Self::NoTitle | Self::Failed => format!("couldn't open the subagent in {name}"),
            Self::Draft => format!("type nothing in {name}'s prompt, then click again"),
            Self::ListOpen => format!("close the list in {name}, then click again"),
            Self::GoBack => {
                "go back to the main conversation in Claude Code, then click again".to_string()
            }
            Self::NoLongerListed => "Claude Code no longer lists this subagent".to_string(),
            Self::Ambiguous => format!("couldn't tell which subagent to open in {name}"),
            Self::BackFailed => format!("couldn't go back to the main conversation in {name}"),
        }
    }
}

/// What a step asks of the driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Send these keys, then read the screen again once it changed.
    Keys(Vec<KeyCode>),
    /// The screen is not there yet: read it again after the next output.
    Wait,
    /// The subagent is shown.
    Done,
    /// Stop with this notice.
    Stop(Stop),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Guard,
    /// Claude Code: moving through the panel under the prompt.
    Panel,
    /// Claude Code: `/tasks` typed, its completion menu awaited.
    TypedTasks,
    /// Claude Code: in the `/tasks` list.
    Tasks,
    /// Claude Code: `Enter` sent on the subagent's row.
    Opening,
    /// Antigravity: `/agents` typed.
    TypedAgents,
    /// Antigravity: in the Agent Manager.
    Manager,
    /// Antigravity: `Enter` sent on the subagent's row.
    Detail,
    /// Closing what the driver opened, then stopping with this.
    Closing(Stop),
}

/// Where the selection is: the selected row of a list or panel, whether a footer item has
/// the focus, whether the prompt's cursor is drawn. An arrow key moves it.
type Selection = (Option<usize>, bool, bool);

/// A view the driver opened, which one `Esc` closes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    /// Claude Code's `/tasks` list.
    Tasks,
    /// Antigravity's detail view.
    Detail,
    /// Antigravity's Agent Manager (with no detail view over it).
    Manager,
}

/// What the screen must show before the next step, after keys: the agent's own redraws (a
/// spinner, a clock) change the screen too, and must not pass for the keys' effect.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Await {
    /// An arrow key: the selection moved from where it was.
    Moved(Selection),
    /// An `Esc`: that view is gone.
    Gone(Level),
}

/// One subagent being opened: the steps, as a state machine fed with screens.
#[derive(Debug, Clone)]
pub struct Opener {
    agent: Agent,
    target: Target,
    phase: Phase,
    /// What the last keys must change before the next step. Typed text and `Enter` need
    /// nothing here: the phase they lead to waits for its own screen.
    awaiting: Option<Await>,
    /// The command it typed, if any.
    typed: Option<&'static str>,
    /// What it opened, for the closing: Claude Code's panel, its `/tasks` list, Antigravity's
    /// manager.
    panel: bool,
    list: bool,
}

impl Opener {
    /// An opener for `target` in `agent`; a stop at once when deck has no title for it (or,
    /// in Antigravity, no conversation it could check the detail view against).
    pub fn new(agent: Agent, target: Target) -> Result<Self, Stop> {
        if target.title.trim().is_empty() {
            return Err(Stop::NoTitle);
        }
        if agent == Agent::Antigravity && target.conversation.is_none() {
            return Err(Stop::Failed);
        }
        Ok(Self {
            agent,
            target,
            phase: Phase::Guard,
            awaiting: None,
            typed: None,
            panel: false,
            list: false,
        })
    }

    pub fn agent(&self) -> Agent {
        self.agent
    }

    /// The command it typed into the agent's prompt, once it did.
    pub fn typed(&self) -> Option<&'static str> {
        self.typed
    }

    /// Whether it is closing what it opened (after a stop or [`Opener::give_up`]).
    pub fn closing(&self) -> bool {
        matches!(self.phase, Phase::Closing(_))
    }

    /// The stop it ends with now, with no more keys: its closing's, else [`Stop::Failed`].
    pub fn verdict(&self) -> Stop {
        match self.phase {
            Phase::Closing(stop) => stop,
            _ => Stop::Failed,
        }
    }

    /// A timeout: what it opened is closed from the next step on, then it stops.
    pub fn give_up(&mut self) {
        if !self.closing() {
            self.phase = Phase::Closing(Stop::Failed);
        }
        self.awaiting = None;
    }

    /// The next step for the screen as it is now.
    pub fn step(&mut self, screen: &Screen) -> Step {
        let landed = match &self.awaiting {
            None => true,
            Some(Await::Moved(was)) => self.selection(screen) != *was,
            Some(Await::Gone(level)) => !self.shows(*level, screen),
        };
        if !landed {
            return Step::Wait;
        }
        self.awaiting = None;
        let step = match self.agent {
            Agent::Claude => self.claude(screen),
            Agent::Antigravity => self.antigravity(screen),
        };
        if self.awaiting.is_none()
            && let Step::Keys(keys) = &step
            && let [KeyCode::Up | KeyCode::Down] = keys.as_slice()
        {
            self.awaiting = Some(Await::Moved(self.selection(screen)));
        }
        step
    }

    /// Where the selection is on `screen`.
    fn selection(&self, screen: &Screen) -> Selection {
        match self.agent {
            Agent::Claude if claude::tasks_open(screen) => (
                claude::tasks(screen)
                    .iter()
                    .find(|r| r.selected)
                    .map(|r| r.y),
                false,
                false,
            ),
            Agent::Claude => {
                let Some(p) = claude::prompt(screen) else {
                    return (None, false, false);
                };
                let selected = claude::panel(screen, p.bottom)
                    .iter()
                    .find(|r| r.selected)
                    .map(|r| r.y);
                (selected, claude::footer_focused(screen), p.cursor)
            }
            Agent::Antigravity => (
                antigravity::manager(screen)
                    .iter()
                    .find(|r| r.selected)
                    .map(|r| r.y),
                false,
                false,
            ),
        }
    }

    /// Whether `screen` shows the view `level`.
    fn shows(&self, level: Level, screen: &Screen) -> bool {
        match level {
            Level::Tasks => claude::tasks_open(screen),
            Level::Detail => antigravity::detail_open(screen),
            Level::Manager => antigravity::manager_open(screen),
        }
    }

    /// Stops after closing what it opened: the first closing key now, or the stop.
    fn close(&mut self, stop: Stop, screen: &Screen) -> Step {
        self.phase = Phase::Closing(stop);
        self.close_step(stop, screen)
    }

    /// The next closing key, or the stop once nothing it opened is recognised on screen.
    fn close_step(&mut self, stop: Stop, screen: &Screen) -> Step {
        match self.close_key(screen) {
            Some((key, then)) => {
                self.awaiting = then;
                Step::Keys(vec![key])
            }
            None => Step::Stop(stop),
        }
    }

    /// The key that closes one level of what the driver opened and recognises on screen, and
    /// what it must change before the next step.
    fn close_key(&self, screen: &Screen) -> Option<(KeyCode, Option<Await>)> {
        match self.agent {
            Agent::Claude => {
                if self.list && claude::tasks_open(screen) {
                    Some((KeyCode::Esc, Some(Await::Gone(Level::Tasks))))
                } else if self.panel && claude::panel_engaged(screen) {
                    // Never `Esc` there: in a subagent's transcript view it stops the agent.
                    let moved = Await::Moved(self.selection(screen));
                    Some((KeyCode::Up, Some(moved)))
                } else {
                    None
                }
            }
            Agent::Antigravity if !self.list => None,
            Agent::Antigravity if antigravity::detail_open(screen) => {
                Some((KeyCode::Esc, Some(Await::Gone(Level::Detail))))
            }
            Agent::Antigravity if antigravity::manager_open(screen) => {
                Some((KeyCode::Esc, Some(Await::Gone(Level::Manager))))
            }
            Agent::Antigravity => None,
        }
    }

    fn typing(&mut self, command: &'static str, next: Phase) -> Step {
        self.typed = Some(command);
        self.phase = next;
        Step::Keys(command.chars().map(KeyCode::Char).collect())
    }

    fn claude(&mut self, screen: &Screen) -> Step {
        use claude::*;
        match self.phase {
            Phase::Guard => {
                // Its own view: the rule shows its description. With a title it shares, the
                // view may be a sibling's, so it is opened again.
                if self.target.of <= 1
                    && transcript(screen).is_some_and(|d| shows(&d, &self.target.title))
                {
                    return Step::Done;
                }
                if tasks_open(screen) {
                    return Step::Stop(Stop::ListOpen);
                }
                let Some(prompt) = prompt(screen) else {
                    return Step::Stop(Stop::Draft);
                };
                if !prompt.empty {
                    return Step::Stop(Stop::Draft);
                }
                let rows = panel(screen, prompt.bottom);
                let found = pick(
                    &rows
                        .iter()
                        .filter(|r| !r.main && r.holds(&self.target.title))
                        .map(|r| r.y)
                        .collect::<Vec<_>>(),
                    &self.target,
                );
                // The panel already holds the selection (the prompt has no cursor): from there.
                if !prompt.cursor && panel_engaged(screen) {
                    return match found {
                        Some(Ok(_)) => {
                            self.phase = Phase::Panel;
                            self.claude(screen)
                        }
                        Some(Err(stop)) => Step::Stop(stop),
                        None => Step::Stop(Stop::Failed),
                    };
                }
                if self.target.running && rows.iter().any(|r| r.main) {
                    match found {
                        Some(Ok(_)) => {
                            self.panel = true;
                            self.phase = Phase::Panel;
                            return Step::Keys(vec![KeyCode::Down]);
                        }
                        Some(Err(stop)) => return Step::Stop(stop),
                        None => {}
                    }
                }
                // A finished one (or a running one the panel does not show): `/tasks`, from the
                // main view only.
                if transcript(screen).is_some() {
                    return Step::Stop(Stop::GoBack);
                }
                self.typing(TASKS, Phase::TypedTasks)
            }
            Phase::Panel => {
                let bottom = prompt(screen).map_or(0, |p| p.bottom);
                let rows = panel(screen, bottom);
                let ys: Vec<usize> = rows
                    .iter()
                    .filter(|r| !r.main && r.holds(&self.target.title))
                    .map(|r| r.y)
                    .collect();
                let target = match pick(&ys, &self.target) {
                    Some(Ok(y)) => y,
                    Some(Err(stop)) => return self.close(stop, screen),
                    None => return self.close(Stop::Failed, screen),
                };
                match rows.iter().find(|r| r.selected) {
                    // The prompt or a footer item still has the focus: on towards `main`.
                    None => Step::Keys(vec![KeyCode::Down]),
                    Some(r) if r.y == target => {
                        self.phase = Phase::Opening;
                        Step::Keys(vec![KeyCode::Enter])
                    }
                    Some(r) if r.y < target => Step::Keys(vec![KeyCode::Down]),
                    Some(_) => Step::Keys(vec![KeyCode::Up]),
                }
            }
            Phase::TypedTasks => {
                let Some(prompt) = prompt(screen) else {
                    return Step::Wait;
                };
                if prompt.text.trim_end() != TASKS {
                    return Step::Wait;
                }
                match menu_first(screen, prompt.top) {
                    None => Step::Wait,
                    Some(first) if is_command(&first, "❯ ", TASKS) => {
                        self.list = true;
                        self.phase = Phase::Tasks;
                        Step::Keys(vec![KeyCode::Enter])
                    }
                    Some(_) => self.close(Stop::Failed, screen),
                }
            }
            Phase::Tasks => {
                if !tasks_open(screen) {
                    return Step::Wait;
                }
                let rows = tasks(screen);
                let ys: Vec<usize> = rows
                    .iter()
                    .filter(|r| {
                        r.item
                            .as_deref()
                            .is_some_and(|i| shows(i, &self.target.title))
                    })
                    .map(|r| r.y)
                    .collect();
                let target = match pick(&ys, &self.target) {
                    Some(Ok(y)) => y,
                    Some(Err(stop)) => return self.close(stop, screen),
                    None => return self.close(Stop::NoLongerListed, screen),
                };
                match rows.iter().find(|r| r.selected) {
                    Some(r) if r.y == target => {
                        self.phase = Phase::Opening;
                        Step::Keys(vec![KeyCode::Enter])
                    }
                    Some(r) if r.y > target => Step::Keys(vec![KeyCode::Up]),
                    _ => Step::Keys(vec![KeyCode::Down]),
                }
            }
            Phase::Opening => {
                if transcript(screen).is_some_and(|d| shows(&d, &self.target.title)) {
                    Step::Done
                } else {
                    Step::Wait
                }
            }
            Phase::Closing(stop) => self.close_step(stop, screen),
            Phase::TypedAgents | Phase::Manager | Phase::Detail => Step::Stop(Stop::Failed),
        }
    }

    fn antigravity(&mut self, screen: &Screen) -> Step {
        use antigravity::*;
        let conversation = self.target.conversation.clone().unwrap_or_default();
        match self.phase {
            Phase::Guard => {
                if detail_open(screen) && detail_id(screen).as_deref() == Some(&*conversation) {
                    return Step::Done;
                }
                if detail_open(screen) || manager_open(screen) {
                    return Step::Stop(Stop::ListOpen);
                }
                match prompt(screen) {
                    Some(p) if p.empty => self.typing(AGENTS, Phase::TypedAgents),
                    _ => Step::Stop(Stop::Draft),
                }
            }
            Phase::TypedAgents => {
                let Some(prompt) = prompt(screen) else {
                    return Step::Wait;
                };
                if prompt.text.trim_end() != AGENTS {
                    return Step::Wait;
                }
                let first = screen.text(prompt.bottom + 1);
                if first.trim().is_empty() {
                    Step::Wait
                } else if is_command(&first, "> ", AGENTS) {
                    self.list = true;
                    self.phase = Phase::Manager;
                    Step::Keys(vec![KeyCode::Enter])
                } else {
                    self.close(Stop::Failed, screen)
                }
            }
            Phase::Manager => {
                if !manager_open(screen) {
                    return Step::Wait;
                }
                if collapsed(screen) {
                    return self.close(Stop::Failed, screen);
                }
                let rows = manager(screen);
                let ys: Vec<usize> = rows
                    .iter()
                    .filter(|r| {
                        r.role
                            .as_deref()
                            .is_some_and(|i| shows(i, &self.target.title))
                    })
                    .map(|r| r.y)
                    .collect();
                let target = match pick(&ys, &self.target) {
                    Some(Ok(y)) => y,
                    Some(Err(stop)) => return self.close(stop, screen),
                    None => return self.close(Stop::Failed, screen),
                };
                match rows.iter().find(|r| r.selected) {
                    Some(r) if r.y == target => {
                        self.phase = Phase::Detail;
                        Step::Keys(vec![KeyCode::Enter])
                    }
                    Some(r) if r.y > target => Step::Keys(vec![KeyCode::Up]),
                    Some(_) => Step::Keys(vec![KeyCode::Down]),
                    None => self.close(Stop::Failed, screen),
                }
            }
            Phase::Detail => {
                if !detail_open(screen) {
                    return Step::Wait;
                }
                if detail_id(screen).as_deref() == Some(&*conversation) {
                    Step::Done
                } else {
                    self.close(Stop::Failed, screen)
                }
            }
            Phase::Closing(stop) => self.close_step(stop, screen),
            Phase::Panel | Phase::TypedTasks | Phase::Tasks | Phase::Opening => {
                Step::Stop(Stop::Failed)
            }
        }
    }
}

/// Whether `shown`, the text the agent draws for a subagent, is `title`: the same, or
/// `title` cut by the agent (a trailing `…` or `...`).
pub fn shows(shown: &str, title: &str) -> bool {
    let shown = shown.trim();
    let title = title.trim();
    if shown == title {
        return true;
    }
    let cut = shown
        .strip_suffix('…')
        .or_else(|| shown.strip_suffix("..."))
        .map(str::trim_end);
    cut.is_some_and(|cut| !cut.is_empty() && title.starts_with(cut))
}

/// The row of the target among the rows `ys` (top first) that show its title: by its place
/// among deck's subagents of that title. `None` when no row shows it.
fn pick(ys: &[usize], target: &Target) -> Option<Result<usize, Stop>> {
    match ys {
        [] => None,
        [y] if target.of <= 1 => Some(Ok(*y)),
        _ if ys.len() == target.of => Some(ys.get(target.nth).copied().ok_or(Stop::Ambiguous)),
        _ => Some(Err(Stop::Ambiguous)),
    }
}

/// Claude Code's prompt on `screen`, for another driver of it (the usage run,
/// `agent_info::claude_usage`): what it holds after the mark (trimmed), and whether that is no
/// draft (blank, the cursor, the dim placeholder). `None` when no prompt between its two
/// rules is drawn.
pub(crate) fn claude_prompt(screen: &Screen) -> Option<(String, bool)> {
    claude::prompt(screen).map(|p| (p.text, p.empty))
}

/// Whether the completion menu above Claude Code's prompt offers `command` first and
/// selected (`❯ /usage`).
pub(crate) fn claude_menu_offers(screen: &Screen, command: &str) -> bool {
    claude::prompt(screen)
        .and_then(|p| claude::menu_first(screen, p.top))
        .is_some_and(|row| is_command(&row, "❯ ", command))
}

/// Whether `row` (a completion menu's first row) is `command`, selected with `mark`.
fn is_command(row: &str, mark: &str, command: &str) -> bool {
    row.trim_start()
        .strip_prefix(mark)
        .and_then(|rest| rest.strip_prefix(command))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// The text of a row with its leading and trailing blanks.
fn trimmed(screen: &Screen, y: usize) -> String {
    screen.text(y).trim().to_string()
}

/// A rule: a row of `─` only.
fn is_rule(screen: &Screen, y: usize) -> bool {
    let text = trimmed(screen, y);
    text.chars().count() >= 2 && text.chars().all(|c| c == '─')
}

/// The fields of a row: its text split at two blanks or more and at ` · `.
fn fields(text: &str) -> Vec<String> {
    text.split("  ")
        .flat_map(|part| part.split(" · "))
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

mod claude {
    use super::*;

    /// The prompt: its row, the rules around it and what it holds.
    pub(super) struct Prompt {
        pub top: usize,
        pub bottom: usize,
        /// What follows the mark.
        pub text: String,
        /// Only the cursor or dim text (a placeholder) follows the mark.
        pub empty: bool,
        /// The inverse cursor is drawn: the prompt has the focus.
        pub cursor: bool,
    }

    /// The transcript view's rule (`──── <description> ─`) above the prompt: its description.
    fn rule_description(screen: &Screen, y: usize) -> Option<String> {
        let text = trimmed(screen, y);
        let inner = text.strip_suffix(" ─")?.trim_start_matches('─');
        let inner = inner.strip_prefix(' ')?;
        (!inner.is_empty() && text.starts_with('─')).then(|| inner.to_string())
    }

    /// The input line: the last row starting `❯` with a rule above it (a plain one, or the
    /// transcript view's) and a plain rule right under it. A prompt of more rows than one
    /// holds a draft.
    pub(super) fn prompt(screen: &Screen) -> Option<Prompt> {
        let y = (1..screen.rows.len()).rev().find(|&y| {
            screen.row(y).first().is_some_and(|c| c.ch == '❯')
                && (is_rule(screen, y - 1) || rule_description(screen, y - 1).is_some())
        })?;
        let bottom = (y + 1..screen.rows.len().min(y + 12)).find(|&b| is_rule(screen, b))?;
        let cells: &[Cell] = screen.row(y).get(1..).unwrap_or(&[]);
        let cursor = cells.iter().any(|c| c.inverse);
        let empty = bottom == y + 1 && holds_nothing(cells);
        Some(Prompt {
            top: y - 1,
            bottom,
            text: text_of(cells).trim().to_string(),
            empty,
            cursor,
        })
    }

    /// Whether what follows the prompt's mark is no draft: blanks, the cursor on a blank, and
    /// the dim placeholder (which the cursor may cover the first letter of). Any other text,
    /// one character under the cursor included, is a draft.
    pub(super) fn holds_nothing(cells: &[Cell]) -> bool {
        cells.iter().enumerate().all(|(i, c)| {
            if c.is_blank() || c.dim {
                return true;
            }
            // The cursor on a letter: the placeholder's first one only, so dim text follows.
            c.inverse
                && cells
                    .get(i + 1..)
                    .is_some_and(|rest| rest.iter().any(|r| r.dim && !r.is_blank()))
        })
    }

    /// The description of the subagent whose transcript Claude Code shows, if it shows one.
    pub(super) fn transcript(screen: &Screen) -> Option<String> {
        let p = prompt(screen)?;
        rule_description(screen, p.top)
    }

    /// The `/tasks` list is open: under its top edge (a row of `▔`), its footer ends
    /// `Esc to close`.
    pub(super) fn tasks_open(screen: &Screen) -> bool {
        let Some(edge) = list_edge(screen) else {
            return false;
        };
        (edge + 1..screen.rows.len())
            .rev()
            .find(|&y| !trimmed(screen, y).is_empty())
            .is_some_and(|y| trimmed(screen, y).ends_with("Esc to close"))
    }

    /// The `/tasks` list's top edge: the last row of `▔`.
    fn list_edge(screen: &Screen) -> Option<usize> {
        (0..screen.rows.len()).rev().find(|&y| {
            let text = trimmed(screen, y);
            !text.is_empty() && text.chars().all(|c| c == '▔')
        })
    }

    /// One row of the panel under the prompt.
    pub(super) struct PanelRow {
        pub y: usize,
        pub selected: bool,
        pub main: bool,
        /// Its fields after the agent type.
        pub fields: Vec<String>,
    }

    impl PanelRow {
        pub fn holds(&self, title: &str) -> bool {
            self.fields.iter().any(|f| shows(f, title))
        }
    }

    /// The panel's rows: under the prompt's bottom rule, `  ⏺ main` or `❯ ◯ main`, then
    /// `  ◯ <agent>  <fields>`.
    pub(super) fn panel(screen: &Screen, bottom: usize) -> Vec<PanelRow> {
        if bottom == 0 {
            return Vec::new();
        }
        (bottom + 1..screen.rows.len())
            .filter_map(|y| {
                let text = screen.text(y);
                let mut chars = text.chars();
                let lead: String = chars.by_ref().take(2).collect();
                let mark = chars.next()?;
                let gap = chars.next()?;
                if !matches!(lead.as_str(), "  " | "❯ ") || !matches!(mark, '⏺' | '◯') || gap != ' '
                {
                    return None;
                }
                let rest: String = chars.collect();
                let all = fields(&rest);
                Some(PanelRow {
                    y,
                    selected: lead == "❯ ",
                    main: rest.trim() == "main",
                    fields: all.into_iter().skip(1).collect(),
                })
            })
            .collect()
    }

    /// The prompt's footer row: the first row under its bottom rule.
    fn footer(screen: &Screen) -> String {
        prompt(screen).map_or_else(String::new, |p| trimmed(screen, p.bottom + 1))
    }

    /// The panel (or a footer item on the way to it) has the focus: a panel row is
    /// selected, or the footer says `enter to view tasks`.
    pub(super) fn panel_engaged(screen: &Screen) -> bool {
        let Some(p) = prompt(screen) else {
            return false;
        };
        panel(screen, p.bottom).iter().any(|r| r.selected) || footer_focused(screen)
    }

    /// A footer item has the focus: the footer says `enter to view tasks`.
    pub(super) fn footer_focused(screen: &Screen) -> bool {
        footer(screen).ends_with("enter to view tasks")
    }

    /// The first row of the completion menu above the prompt's top rule `top`.
    pub(super) fn menu_first(screen: &Screen, top: usize) -> Option<String> {
        let menu = |y: usize| {
            let text = screen.text(y);
            text.starts_with("  ❯ /")
                || text.starts_with("    /")
                || (text.starts_with("      ") && !text.trim().is_empty())
        };
        let mut first = None;
        let mut y = top;
        while y > 0 && menu(y - 1) {
            y -= 1;
            first = Some(screen.text(y));
        }
        first
    }

    /// One item row of the `/tasks` list: `  ❯ ✔ <description>   done · <model>`.
    pub(super) struct TaskRow {
        pub y: usize,
        pub selected: bool,
        /// Its first field after the mark; `None` for the **Earlier in this session** row.
        pub item: Option<String>,
    }

    /// The list's rows, under its top edge (a row of `▔`).
    pub(super) fn tasks(screen: &Screen) -> Vec<TaskRow> {
        let edge = list_edge(screen).map_or(0, |y| y + 1);
        (edge..screen.rows.len())
            .filter_map(|y| {
                let text = screen.text(y);
                let chars: Vec<char> = text.chars().collect();
                let head: String = chars.get(..4)?.iter().collect();
                if !matches!(head.as_str(), "  ❯ " | "    ") {
                    return None;
                }
                let selected = head == "  ❯ ";
                let mark = *chars.get(4)?;
                let item = if mark != ' ' && chars.get(5) == Some(&' ') {
                    let rest: String = chars.get(6..)?.iter().collect();
                    fields(&rest).into_iter().next()
                } else {
                    None
                };
                // A row that is neither an item nor the selected **Earlier** row is text.
                (item.is_some() || selected).then_some(TaskRow { y, selected, item })
            })
            .collect()
    }
}

mod antigravity {
    use super::*;

    pub(super) struct Prompt {
        pub bottom: usize,
        /// What follows the mark.
        pub text: String,
        /// Only the placeholder follows the mark.
        pub empty: bool,
    }

    /// The input line: the last row starting `>` in palette colour 12 (SGR 94) between two
    /// rules. The Agent Manager marks its selected row the same way, never between rules.
    pub(super) fn prompt(screen: &Screen) -> Option<Prompt> {
        let y = (1..screen.rows.len()).rev().find(|&y| {
            screen
                .row(y)
                .first()
                .is_some_and(|c| c.ch == '>' && c.fg == AG_MARK)
                && is_rule(screen, y - 1)
                && is_rule(screen, y + 1)
        })?;
        let cells: &[Cell] = screen.row(y).get(1..).unwrap_or(&[]);
        Some(Prompt {
            bottom: y + 1,
            text: text_of(cells).trim().to_string(),
            empty: cells.iter().all(|c| c.is_blank() || c.fg == AG_PLACEHOLDER),
        })
    }

    /// The Agent Manager is open: its `Keyboard: ↑/↓ Navigate … esc Go Back` row.
    pub(super) fn manager_open(screen: &Screen) -> bool {
        (0..screen.rows.len()).any(|y| {
            let text = trimmed(screen, y);
            text.starts_with("Keyboard: ↑/↓ Navigate") && text.ends_with("esc Go Back")
        })
    }

    /// A subagent's detail view is open: its `esc back` row.
    pub(super) fn detail_open(screen: &Screen) -> bool {
        (0..screen.rows.len()).any(|y| trimmed(screen, y) == "esc back")
    }

    /// The detail view's `ID:`.
    pub(super) fn detail_id(screen: &Screen) -> Option<String> {
        (0..screen.rows.len()).find_map(|y| {
            trimmed(screen, y)
                .strip_prefix("ID: ")
                .map(|id| id.trim().to_string())
        })
    }

    /// A group header drawn collapsed (`▸`): not recorded, so not recognised.
    pub(super) fn collapsed(screen: &Screen) -> bool {
        (0..screen.rows.len()).any(|y| trimmed(screen, y).starts_with("▸ "))
    }

    /// One selectable row of the manager: a subagent's (with its `Role`) or another one.
    pub(super) struct ManagerRow {
        pub y: usize,
        pub selected: bool,
        pub role: Option<String>,
    }

    /// The manager's rows: `    |_ * Agent(<agent>: <Role>) · <model>  <status>`, the
    /// selected one starting `>`; and the other selected row, if the selection is elsewhere.
    pub(super) fn manager(screen: &Screen) -> Vec<ManagerRow> {
        let prompt = prompt(screen).map(|p| p.bottom - 1);
        (0..screen.rows.len())
            .filter(|y| Some(*y) != prompt)
            .filter_map(|y| {
                let cells = screen.row(y);
                let selected = cells
                    .first()
                    .is_some_and(|c| c.ch == '>' && c.fg == AG_MARK);
                let text = screen.text(y);
                let rest = if selected {
                    text.get(1..).unwrap_or("")
                } else {
                    text.as_str()
                };
                let role = rest
                    .trim_start()
                    .strip_prefix("|_ ")
                    .and_then(|r| r.split_once("Agent("))
                    .and_then(|(_, r)| r.split_once(": "))
                    .and_then(|(_, r)| r.rsplit_once(')').map(|(role, _)| role))
                    .map(|role| role.split(") · ").next().unwrap_or(role).to_string());
                (role.is_some() || selected).then_some(ManagerRow { y, selected, role })
            })
            .collect()
    }
}
