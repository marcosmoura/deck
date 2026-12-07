//! Opening a Claude Code or Antigravity subagent by typing into the agent (DECK-59 sub-spec
//! 10): a driver per terminal runs the pure steps of `deck_core::open_subagent` against the
//! terminal's screen. It reads the screen, sends the keys a step asks for, and waits for the
//! terminal's output, bounded by the daemon's clock. Nothing of the screen is kept, logged or
//! sent but the notice.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use deck_core::agent_info::SubagentStatus;
use deck_core::keys::{self, KeyCode, KeyEvent, KeyEventKind, Modifiers};
use deck_core::open_subagent::{
    Agent, BackToMain, DRIVER_TIMEOUT, Driver, MAX_KEYS, Opener, STEP_TIMEOUT, Sibling, Step, Stop,
    Target,
};
use deck_core::protocol::{NoticeLevel, ServerMsg};
use deck_core::screen::Screen;
use tokio::sync::Notify;

use super::Shared;
use crate::lock;
use crate::terminal::TermHandle;

/// How often a wait looks at a clock that does not run by itself (tests).
const MANUAL_LOOK: Duration = Duration::from_millis(10);

/// What stops a driver: any input of the user's for its terminal.
#[derive(Debug, Default)]
pub(crate) struct OpenerStop {
    stopped: AtomicBool,
    wake: Notify,
}

impl OpenerStop {
    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake.notify_one();
    }

    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

/// The target of `id` in a terminal's info, as the steps need it; `None` when it is not
/// listed.
fn target_of(info: &deck_core::agent_info::AgentInfo, agent: Agent, id: &str) -> Option<Target> {
    let list = info.subagents.as_ref()?;
    let index = list.iter().position(|s| s.id == id)?;
    let me = list.get(index)?;
    let siblings: Vec<Sibling<'_>> = list
        .iter()
        .map(|s| Sibling {
            title: s.title.as_deref().unwrap_or(""),
            running: s.status == SubagentStatus::Running,
            started_ms: s.started_ms,
            ended_ms: s.ended_ms,
        })
        .collect();
    let (nth, of) = Target::order(agent, &siblings, index);
    Some(Target {
        title: me.title.clone().unwrap_or_default(),
        running: me.status == SubagentStatus::Running,
        conversation: me.conversation.clone(),
        nth,
        of,
    })
}

impl Shared {
    /// Starts a driver that opens subagent `id` in a hooked Claude Code or Antigravity
    /// terminal; the caller checked both. It runs on its own task: the action answers at once.
    /// A click while a driver runs in the terminal is ignored.
    pub(super) fn open_by_keys(self: &Arc<Self>, handle: Arc<TermHandle>, agent: Agent, id: &str) {
        self.start_driver(handle, agent, "open subagent", |info| {
            let target = target_of(info?, agent, id)?;
            Some(Opener::new(agent, target))
        });
    }

    /// Starts a driver that goes back to the main conversation from the subagent a hooked
    /// Claude Code or Antigravity terminal shows (DECK-59 sub-spec 11); the caller checked
    /// both. As [`Shared::open_by_keys`].
    pub(super) fn back_by_keys(self: &Arc<Self>, handle: Arc<TermHandle>, agent: Agent) {
        self.start_driver(handle, agent, "back to main", |_| {
            Some(Ok(BackToMain::new(agent)))
        });
    }

    /// Starts the driver `build` makes from the terminal's info (`None`: nothing to do), on a
    /// task of its own, unless one runs in the terminal or the daemon stops or upgrades.
    fn start_driver<D: Driver + 'static>(
        self: &Arc<Self>,
        handle: Arc<TermHandle>,
        agent: Agent,
        what: &'static str,
        build: impl FnOnce(Option<&deck_core::agent_info::AgentInfo>) -> Option<Result<D, Stop>>,
    ) {
        let terminal = handle.id;
        if self.halted() {
            tracing::info!(terminal = %terminal, "{what} refused: the daemon is stopping or upgrading");
            return;
        }
        let stop = Arc::new(OpenerStop::default());
        let opener = {
            let mut rt = lock(&handle.agent_rt);
            if rt.opener.is_some() {
                tracing::info!(terminal = %terminal, "{what} ignored: a driver runs");
                return;
            }
            let Some(built) = build(rt.info.as_ref()) else {
                return;
            };
            match built {
                Ok(opener) => {
                    rt.opener = Some(Arc::clone(&stop));
                    opener
                }
                Err(why) => {
                    drop(rt);
                    self.open_notice(&handle, agent, why);
                    return;
                }
            }
        };
        let shared = Arc::clone(self);
        self.handle.spawn(async move {
            let outcome = shared.drive(&handle, opener, &stop).await;
            let now = shared.clock.now();
            {
                let mut rt = lock(&handle.agent_rt);
                rt.opener = None;
                if let Some((_, ended)) = &mut rt.typed
                    && ended.is_none()
                {
                    *ended = Some(now);
                }
            }
            tracing::info!(terminal = %terminal, outcome = outcome_name(outcome), "{what} by keys");
            if let Some(why) = outcome {
                shared.open_notice(&handle, agent, why);
            }
        });
    }

    /// The daemon stops, upgrades or is frozen for a handoff: no driver starts or types.
    fn halted(&self) -> bool {
        let st = self.st();
        st.shutting_down || st.upgrading || st.frozen
    }

    /// Stops the terminal's driver, if one runs, for input of the user's (or of another
    /// program's) that is about to be written: under the lock the driver holds while it
    /// checks and writes, so no key of the driver's follows. The driver's end is recorded
    /// now, for the activity filter.
    pub(super) fn stop_opener(&self, handle: &TermHandle) {
        let mut rt = lock(&handle.agent_rt);
        if rt.opener.is_none() {
            return;
        }
        rt.stop_opener();
        let now = self.clock.now();
        if let Some((_, ended)) = &mut rt.typed
            && ended.is_none()
        {
            *ended = Some(now);
        }
    }

    /// Stops every driver: the daemon freezes for a handoff.
    pub(super) fn stop_openers(&self) {
        let handles: Vec<Arc<TermHandle>> = self
            .st()
            .sessions
            .iter()
            .flat_map(|s| s.terminals.values().cloned())
            .collect();
        for h in handles {
            self.stop_opener(&h);
        }
    }

    /// The notice of a stop, for the clients of the terminal's session.
    fn open_notice(&self, handle: &TermHandle, agent: Agent, why: Stop) {
        let st = self.st();
        for (_, client) in st.clients_of(handle.session) {
            client.queue.push_msg(ServerMsg::Notice {
                level: NoticeLevel::Warning,
                text: why.notice(agent),
            });
        }
    }

    /// Runs the steps until the subagent is shown (`None`), the user's input stops it
    /// (`None`, and no key more), or it stops with a notice.
    async fn drive(
        &self,
        handle: &Arc<TermHandle>,
        mut opener: impl Driver,
        stop: &OpenerStop,
    ) -> Option<Stop> {
        let started = self.clock.now();
        let mut step_from = started;
        let mut sent = 0usize;
        let over = |stop: &OpenerStop| stop.stopped() || self.halted();
        loop {
            if over(stop) {
                return None;
            }
            let screen = read_screen(handle).await?;
            if over(stop) {
                return None;
            }
            match opener.step(&screen) {
                Step::Done => return None,
                Step::Stop(why) => return Some(why),
                Step::Keys(list) => {
                    // The 10 s are over: only closing keys go on.
                    let now = self.clock.now();
                    if !opener.closing() && now.saturating_sub(started) >= DRIVER_TIMEOUT {
                        opener.give_up();
                        step_from = now;
                        continue;
                    }
                    if sent + list.len() > MAX_KEYS {
                        return Some(opener.verdict());
                    }
                    let modes = read_modes(handle).await?;
                    let bytes: Vec<u8> =
                        list.iter().flat_map(|code| encode(*code, modes)).collect();
                    if over(stop) {
                        return None;
                    }
                    {
                        // Checked and written under the lock the user's input takes to stop
                        // the driver before it writes its own: no key of the driver's follows
                        // the user's. (Only the flag here: the state lock is never taken
                        // under this one; a freeze sets the flag too.)
                        let mut rt = lock(&handle.agent_rt);
                        if stop.stopped() {
                            return None;
                        }
                        if let Some(command) = opener.typed()
                            && rt.typed.as_ref().is_none_or(|(_, ended)| ended.is_some())
                        {
                            rt.typed = Some((command.to_string(), None));
                        }
                        handle.write(bytes);
                    }
                    sent += list.len();
                    step_from = self.clock.now();
                }
                Step::Wait => {
                    let now = self.clock.now();
                    let step_left = STEP_TIMEOUT.saturating_sub(now.saturating_sub(step_from));
                    let total_left = DRIVER_TIMEOUT.saturating_sub(now.saturating_sub(started));
                    let left = if opener.closing() {
                        step_left
                    } else {
                        step_left.min(total_left)
                    };
                    if left.is_zero() {
                        if opener.closing() {
                            return Some(opener.verdict());
                        }
                        opener.give_up();
                        step_from = now;
                        continue;
                    }
                    let nap = if self.clock.runs() { left } else { MANUAL_LOOK };
                    tokio::select! {
                        () = handle.activity.notified() => {}
                        () = stop.wake.notified() => {}
                        () = tokio::time::sleep(nap) => {}
                    }
                }
            }
        }
    }
}

/// A key as the user's are sent: by `deck_core::keys` with the terminal's modes.
pub(super) fn encode(code: KeyCode, modes: deck_core::protocol::Modes) -> Vec<u8> {
    keys::encode_key(
        &KeyEvent::new(code, Modifiers::NONE),
        KeyEventKind::Press,
        modes,
    )
}

/// The terminal's screen as `deck capture --ansi` reads it; `None` once it is gone.
pub(super) async fn read_screen(handle: &Arc<TermHandle>) -> Option<Screen> {
    let id = handle.id;
    let lines = with_emu(handle, move |e| e.capture(id, None, false, true).lines).await?;
    Some(Screen::from_lines(lines.iter().map(String::as_str)))
}

async fn read_modes(handle: &Arc<TermHandle>) -> Option<deck_core::protocol::Modes> {
    with_emu(handle, |e| e.modes()).await
}

/// `f` on the terminal's emulator, off the async workers (the call blocks).
async fn with_emu<R: Send + 'static>(
    handle: &Arc<TermHandle>,
    f: impl FnOnce(&mut crate::emu::Emu) -> R + Send + 'static,
) -> Option<R> {
    let h = Arc::clone(handle);
    tokio::task::spawn_blocking(move || h.with_emu(f))
        .await
        .ok()
        .flatten()
}

fn outcome_name(outcome: Option<Stop>) -> &'static str {
    match outcome {
        None => "done or stopped",
        Some(Stop::NoTitle) => "no title",
        Some(Stop::Draft) => "draft",
        Some(Stop::ListOpen) => "list open",
        Some(Stop::GoBack) => "not the main view",
        Some(Stop::NoLongerListed) => "no longer listed",
        Some(Stop::Ambiguous) => "ambiguous",
        Some(Stop::BackFailed) => "failed going back",
        Some(Stop::Failed) => "failed",
    }
}
