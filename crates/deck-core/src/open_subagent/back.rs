//! Going back from a subagent's view to the agent's main conversation (DECK-59 sub-spec 11),
//! and which subagent the agent shows. Pure, as the opener: a [`BackToMain`] is given each
//! screen and answers the keys to send next or a verdict.

use super::{Agent, Driver, Selection, Step, Stop, antigravity, claude, shows};
use crate::agent_info::Subagent;
use crate::keys::KeyCode;
use crate::screen::Screen;

/// The subagent `agent` shows on `screen`, among `subagents`: Claude Code's transcript view
/// whose rule ends with a subagent's description (its title in deck, after the agent's own
/// `…` cut), only when no other subagent has it; Antigravity's detail view whose `ID:` is a
/// subagent's bound conversation. `None` when the screen shows no such view.
pub fn shown(agent: Agent, screen: &Screen, subagents: &[Subagent]) -> Option<String> {
    match agent {
        Agent::Claude => {
            let description = claude::transcript(screen)?;
            let mut matching = subagents
                .iter()
                .filter(|s| s.title.as_deref().is_some_and(|t| shows(&description, t)));
            let one = matching.next()?;
            matching.next().is_none().then(|| one.id.clone())
        }
        Agent::Antigravity => {
            if !antigravity::detail_open(screen) {
                return None;
            }
            let id = antigravity::detail_id(screen)?;
            subagents
                .iter()
                .find(|s| s.conversation.as_deref() == Some(id.as_str()))
                .map(|s| s.id.clone())
        }
    }
}

/// Whether Antigravity's screen is drawn to its end: its last row is its status bar's
/// (`… │  ctx …`). A screen read while it redraws top to bottom can show the prompt of the
/// main view before the Agent Manager under it is drawn.
fn drawn_whole(screen: &Screen) -> bool {
    (0..screen.rows.len())
        .rev()
        .map(|y| screen.text(y))
        .find(|t| !t.trim().is_empty())
        .is_some_and(|t| t.contains("│  ctx "))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Guard,
    /// Claude Code: moving through the footer item and the panel to `main`.
    Panel,
    /// `Enter` sent on `main` (Claude Code), or `Esc` sent (Antigravity).
    Going,
    /// Closing what it focused, then stopping with this.
    Closing(Stop),
}

/// What the last key must change before the next step.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Await {
    /// An arrow key: the selection moved.
    Moved(Selection),
    /// An `Esc` in Antigravity: the detail view (`true`) or the manager is gone.
    Gone(bool),
}

/// Back to the main conversation, as a state machine fed with screens. Claude Code: with the
/// prompt focused `↓`, again past a focused footer item, `↑` to `main`, `Enter` on `main` only;
/// never `Esc`. Antigravity: `Esc` per recognised view (the detail view, then the Agent
/// Manager), until the prompt shows.
#[derive(Debug, Clone)]
pub struct BackToMain {
    agent: Agent,
    phase: Phase,
    awaiting: Option<Await>,
    /// It moved the focus into Claude Code's panel.
    panel: bool,
}

impl BackToMain {
    pub fn new(agent: Agent) -> Self {
        Self {
            agent,
            phase: Phase::Guard,
            awaiting: None,
            panel: false,
        }
    }

    fn selection(screen: &Screen) -> Selection {
        let Some(p) = claude::prompt(screen) else {
            return (None, false, false);
        };
        let selected = claude::panel(screen, p.bottom)
            .iter()
            .find(|r| r.selected)
            .map(|r| r.y);
        (selected, claude::footer_focused(screen), p.cursor)
    }

    fn arrow(&mut self, key: KeyCode, screen: &Screen) -> Step {
        self.awaiting = Some(Await::Moved(Self::selection(screen)));
        Step::Keys(vec![key])
    }

    fn esc(&mut self, detail: bool) -> Step {
        self.awaiting = Some(Await::Gone(detail));
        self.phase = Phase::Going;
        Step::Keys(vec![KeyCode::Esc])
    }

    fn claude(&mut self, screen: &Screen) -> Step {
        match self.phase {
            Phase::Guard => {
                if claude::tasks_open(screen) {
                    return Step::Stop(Stop::ListOpen);
                }
                let Some(prompt) = claude::prompt(screen) else {
                    return Step::Stop(Stop::BackFailed);
                };
                // The main conversation already.
                if claude::transcript(screen).is_none() {
                    return Step::Done;
                }
                let engaged = !prompt.cursor && claude::panel_engaged(screen);
                if !engaged && !prompt.empty {
                    return Step::Stop(Stop::Draft);
                }
                self.phase = Phase::Panel;
                self.panel = !engaged;
                self.claude(screen)
            }
            Phase::Panel => {
                let bottom = claude::prompt(screen).map_or(0, |p| p.bottom);
                let rows = claude::panel(screen, bottom);
                // No panel (yet): a screen read mid-redraw; the step's time bounds the wait.
                if !rows.iter().any(|r| r.main) {
                    return Step::Wait;
                }
                match rows.iter().find(|r| r.selected) {
                    // The prompt or a footer item has the focus: on towards the panel.
                    None => self.arrow(KeyCode::Down, screen),
                    // `Enter` on `main` only: never on a footer item.
                    Some(r) if r.main => {
                        self.phase = Phase::Going;
                        Step::Keys(vec![KeyCode::Enter])
                    }
                    Some(_) => self.arrow(KeyCode::Up, screen),
                }
            }
            Phase::Going => {
                if claude::transcript(screen).is_none() && claude::prompt(screen).is_some() {
                    Step::Done
                } else {
                    Step::Wait
                }
            }
            Phase::Closing(stop) => self.close_step(stop, screen),
        }
    }

    fn antigravity(&mut self, screen: &Screen) -> Step {
        match self.phase {
            Phase::Guard | Phase::Going => {
                // Each `Esc` only on a view recognised on this screen.
                if antigravity::detail_open(screen) {
                    self.esc(true)
                } else if antigravity::manager_open(screen) {
                    self.esc(false)
                } else if antigravity::prompt(screen).is_some() && drawn_whole(screen) {
                    Step::Done
                } else if self.phase == Phase::Going {
                    Step::Wait
                } else {
                    Step::Stop(Stop::BackFailed)
                }
            }
            Phase::Panel => Step::Stop(Stop::BackFailed),
            // Nothing to close: an `Esc` more could reach the prompt.
            Phase::Closing(stop) => Step::Stop(stop),
        }
    }

    /// Out of the panel it focused, with `↑` (never `Esc`, which stops the subagent there),
    /// until the prompt has the focus again.
    fn close_step(&mut self, stop: Stop, screen: &Screen) -> Step {
        if self.agent == Agent::Claude && self.panel && claude::panel_engaged(screen) {
            self.arrow(KeyCode::Up, screen)
        } else {
            Step::Stop(stop)
        }
    }
}

impl Driver for BackToMain {
    fn agent(&self) -> Agent {
        self.agent
    }

    fn typed(&self) -> Option<&'static str> {
        None
    }

    fn closing(&self) -> bool {
        matches!(self.phase, Phase::Closing(_))
    }

    fn verdict(&self) -> Stop {
        match self.phase {
            Phase::Closing(stop) => stop,
            _ => Stop::BackFailed,
        }
    }

    fn give_up(&mut self) {
        if !self.closing() {
            self.phase = Phase::Closing(Stop::BackFailed);
        }
        self.awaiting = None;
    }

    fn step(&mut self, screen: &Screen) -> Step {
        let landed = match &self.awaiting {
            None => true,
            // A screen read while the agent redraws can lack its prompt: not landed yet.
            Some(Await::Moved(was)) => {
                claude::prompt(screen).is_some() && Self::selection(screen) != *was
            }
            Some(Await::Gone(true)) => !antigravity::detail_open(screen),
            Some(Await::Gone(false)) => !antigravity::manager_open(screen),
        };
        if !landed {
            return Step::Wait;
        }
        self.awaiting = None;
        match self.agent {
            Agent::Claude => self.claude(screen),
            Agent::Antigravity => self.antigravity(screen),
        }
    }
}
