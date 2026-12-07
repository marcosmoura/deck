//! Which subagent a Claude Code or Antigravity terminal shows (DECK-59 sub-spec 11): after
//! the terminal's output, at most every [`SHOWN_EVERY`] per terminal with one held read done
//! when the throttle allows, the daemon reads the screen with sub-spec 10's reader and sets
//! `AgentInfo.shown` from `deck_core::open_subagent::shown`. Only for a hooked terminal whose
//! column is shown and lists subagents. The screen text is never kept or logged.

use std::sync::Arc;
use std::time::Duration;

use deck_core::agent_info::{Change, Update};
use deck_core::layout;
use deck_core::open_subagent::{self, Agent};

use super::info::{terminal_ref, unix_ms};
use super::open_keys::read_screen;
use super::{Shared, State};
use crate::lock;
use crate::terminal::TermHandle;

/// The least time between two reads of one terminal's screen for the shown subagent.
pub(crate) const SHOWN_EVERY: Duration = Duration::from_millis(500);
/// How often a wait looks at a clock that does not run by itself (tests).
const MANUAL_LOOK: Duration = Duration::from_millis(10);

/// Whether the terminal has subagents its agent could show: no lock but the terminal's.
fn has_subagents(h: &TermHandle) -> bool {
    let rt = lock(&h.agent_rt);
    rt.hooked
        && rt
            .info
            .as_ref()
            .and_then(|i| i.subagents.as_ref())
            .is_some_and(|l| !l.is_empty())
}

impl Shared {
    /// The agent whose screen is read for the subagent it shows: a hooked Claude Code or
    /// Antigravity terminal with subagents whose column is shown, which is the case only in
    /// the session's active panel and where the column fits (`layout::terminal_split`, as
    /// `apply_sizes` carves it).
    fn shown_agent(&self, st: &State, h: &TermHandle) -> Option<Agent> {
        if st.shutting_down || st.upgrading || st.frozen || !has_subagents(h) {
            return None;
        }
        let sess = st.session(h.session)?;
        let t = terminal_ref(&sess.model, h.id)?;
        let agent = Agent::of(t.agent.as_ref()?.kind)?;
        let panel = sess.active_panel_model()?;
        let i = panel.terminals.iter().position(|p| p.id == h.id)?;
        let (cols, rows) = sess.viewport.unwrap_or(super::DEFAULT_VIEWPORT);
        let area = layout::Rect::new(0, 0, cols, rows);
        let n = panel.terminals.len();
        let gaps = self.gaps();
        let rect = *layout::panel_rects(area, n, &panel.ratios, gaps).get(i)?;
        let sidebar = lock(&self.config).agent_sidebar;
        let column = sidebar.column(true, t.info_hidden, st.agent_sidebar_width);
        let split = layout::terminal_split(rect, n, area, gaps, true, column);
        split.column().is_some().then_some(agent)
    }

    /// The terminal printed: its screen is read for the shown subagent now, or once the
    /// throttle allows (one read held for every output meanwhile).
    pub(crate) fn screen_output(self: &Arc<Self>, h: &Arc<TermHandle>) {
        if !has_subagents(h) || lock(&h.agent_rt).shown_read_pending {
            return;
        }
        if self.shown_agent(&self.st(), h).is_none() {
            return;
        }
        let due = {
            let mut rt = lock(&h.agent_rt);
            if rt.shown_read_pending {
                return;
            }
            rt.shown_read_pending = true;
            rt.shown_read_at.map(|at| at + SHOWN_EVERY)
        };
        let (shared, h) = (Arc::clone(self), Arc::clone(h));
        self.handle.spawn(async move {
            if let Some(due) = due {
                loop {
                    let now = shared.clock.now();
                    if now >= due {
                        break;
                    }
                    let nap = if shared.clock.runs() {
                        due - now
                    } else {
                        MANUAL_LOOK
                    };
                    tokio::time::sleep(nap).await;
                }
            }
            {
                let mut rt = lock(&h.agent_rt);
                rt.shown_read_pending = false;
                rt.shown_read_at = Some(shared.clock.now());
            }
            shared.read_shown(&h).await;
        });
    }

    /// Reads the screen and sets the info's `shown` from it.
    async fn read_shown(self: &Arc<Self>, h: &Arc<TermHandle>) {
        // No capture when no read is wanted any more (the column hid, the window narrowed).
        if self.shown_agent(&self.st(), h).is_none() {
            return;
        }
        let Some(screen) = read_screen(h).await else {
            return;
        };
        let mut st = self.st();
        let Some(agent) = self.shown_agent(&st, h) else {
            return;
        };
        let changed = {
            let mut rt = lock(&h.agent_rt);
            let Some(info) = rt.info.as_mut() else {
                return;
            };
            let list = info.subagents.as_deref().unwrap_or(&[]);
            let id = open_subagent::shown(agent, &screen, list);
            if info.shown == id {
                false
            } else {
                let update = Update {
                    changes: vec![Change::Shown(id)],
                };
                let changed = info.apply(&update, unix_ms());
                rt.info_dirty |= changed;
                changed
            }
        };
        if changed {
            self.flush_info(&mut st, h);
        }
    }
}
