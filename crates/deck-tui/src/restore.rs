//! The Restore dialog: the recent sessions of the agents (Claude Code, OpenCode,
//! Antigravity) in one list grouped by agent, a search field that filters all of them, and the
//! resume of the chosen one in a new panel. It is a list dialog of the list kit
//! ([`crate::list`]) and opens from the sidebar's `Resume` chip, `prefix u` and `u` in sidebar
//! focus.

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use deck_core::action::{Action as Act, PanelLaunch};
use deck_core::agent_sessions::{AgentSession, age, matches, project_for, short_dir};
use deck_core::agents::AgentKind;
use deck_core::icons::{Icon, IconKind};
use deck_core::keys::{KeyCode, KeyEvent, Modifiers};
use deck_core::model::ProjectId;
use deck_core::protocol::{ClientMsg, Request};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;

use crate::app::{App, Out};
use crate::dialog::{Frame, Width, wrap};
use crate::draw::{truncate, width};
use crate::list::{self, Cursor, Gesture, Header, Heading, Items, Layout, Lead, Row, Tone, View};
use crate::modal::Editor;

/// The groups, top to bottom.
pub const AGENTS: [AgentKind; N] = [
    AgentKind::Claude,
    AgentKind::OpenCode,
    AgentKind::Antigravity,
];
/// How many groups there are.
const N: usize = 3;
/// Sessions asked for per agent.
const LIMIT: u16 = 500;
/// The sessions a group shows at most; the filter searches all of them.
const SHOWN: usize = 10;
/// What the search field shows while the filter is empty.
const PLACEHOLDER: &str = "Search agent sessions";
/// The band's actions and their keys.
pub(crate) const ACTIONS: [(&str, &str); 2] = [("resume", "enter"), ("next agent", "tab")];
/// The lines of a group whose answer has not come, and of one with no session to show.
const LOADING: &str = "loading…";
const NO_SESSIONS: &str = "no sessions";
/// The most lines an agent's error takes.
const ERROR_LINES: usize = 3;
/// The flash when there is no project to open the session in.
const NO_PROJECT: &str = "no space to restore into";

/// What a group shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    Loading,
    Error(String),
    Ready(Vec<AgentSession>),
}

/// The open dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restore {
    pub filter: Editor,
    /// What each agent's group shows, in the order of [`AGENTS`].
    pub loads: [Load; N],
    /// The selected session, among those of every group the filter lets through, and the
    /// list's scroll.
    pub cursor: Cursor,
    /// The user moved the selection: it no longer follows the first group that has a session.
    moved: bool,
    /// The time ages are counted from, epoch seconds.
    pub now: u64,
}

impl Restore {
    fn new() -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self {
            filter: Editor::default(),
            loads: std::array::from_fn(|_| Load::Loading),
            cursor: Cursor::default(),
            moved: false,
            now,
        }
    }

    /// The sessions of a group `query` lets through, all of them.
    fn matching_for(&self, group: usize, query: &str) -> Vec<&AgentSession> {
        match self.loads.get(group) {
            Some(Load::Ready(list)) => list.iter().filter(|s| matches(s, query)).collect(),
            _ => Vec::new(),
        }
    }

    /// The sessions of a group the list shows for `query`: the first [`SHOWN`] it lets
    /// through.
    fn visible_for(&self, group: usize, query: &str) -> Vec<&AgentSession> {
        let mut out = self.matching_for(group, query);
        out.truncate(SHOWN);
        out
    }

    /// The sessions of a group the list shows: the first [`SHOWN`] the filter lets through.
    pub fn visible(&self, group: usize) -> Vec<&AgentSession> {
        self.visible_for(group, &self.filter.text())
    }

    fn lens(&self) -> [usize; N] {
        std::array::from_fn(|i| self.visible(i).len())
    }

    /// The group of the selected session, and its place among that group's sessions.
    pub fn place(&self) -> Option<(usize, usize)> {
        let mut at = self.cursor.selected;
        for (group, len) in self.lens().into_iter().enumerate() {
            if at < len {
                return Some((group, at));
            }
            at -= len;
        }
        None
    }

    pub fn selected_session(&self) -> Option<&AgentSession> {
        let (group, index) = self.place()?;
        self.visible(group).get(index).copied()
    }

    /// Puts the selection on a session after the lists changed (an answer came, or the
    /// filter changed); `place` is where it was before. Until the user moves it, it is the
    /// first session of the first group that has one. After that it stays in its group, on
    /// the same place or the group's last session, and when its group has none left it goes
    /// to the first session of the nearest group that has one.
    fn reselect(&mut self, place: Option<(usize, usize)>) {
        let lens = self.lens();
        let len = |group: usize| lens.get(group).copied().unwrap_or(0);
        let row = |group: usize, index: usize| lens.iter().take(group).sum::<usize>() + index;
        self.cursor.selected = match place.filter(|_| self.moved) {
            None => 0,
            Some((group, index)) => {
                let near = (0..N)
                    .filter(|g| len(*g) > 0)
                    .min_by_key(|g| (g.abs_diff(group), *g));
                match near {
                    Some(g) if g == group => row(g, index.min(len(g) - 1)),
                    Some(g) => row(g, 0),
                    None => 0,
                }
            }
        };
    }

    /// Selects row `row` of the list, as the user's own choice.
    fn select(&mut self, row: usize) {
        self.moved = true;
        self.cursor.selected = row;
    }

    /// Applies an editing key to the filter.
    fn edit(&mut self, key: &KeyEvent) {
        let (before, place) = (self.filter.text(), self.place());
        self.filter.on_key(key);
        if self.filter.text() != before {
            self.reselect(place);
        }
    }

    /// Empties the filter.
    fn clear(&mut self) {
        let place = self.place();
        self.filter = Editor::default();
        self.reselect(place);
    }

    pub(crate) fn paste(&mut self, text: &str) {
        let place = self.place();
        self.filter.insert_str(text);
        self.reselect(place);
    }

    /// The list, for a dialog whose text is `cols` columns wide. Each agent is a group: a
    /// heading with its icon, its name and, once its answer came, the number of its sessions
    /// the filter lets through; under it the first [`SHOWN`] of those sessions and a muted
    /// `<n> more` line for the rest, or `loading…`, its error or `no sessions`. A session is
    /// its title under the heading's name and, at the right, its directory in a column as
    /// wide as the longest shown (left-aligned) and its age (right-aligned).
    fn items(&self, home: Option<&Path>, cols: u16) -> Items {
        self.items_for(&self.filter.text(), home, cols)
    }

    /// [`Self::items`] for the filter `query`; with `""` the list the dialog is placed for.
    fn items_for(&self, query: &str, home: Option<&Path>, cols: u16) -> Items {
        let home = home.unwrap_or(Path::new(""));
        let dirs = Dirs::of(self, query, home, cols);
        let mut items = Items::default();
        for (group, kind) in AGENTS.into_iter().enumerate() {
            let load = self.loads.get(group);
            let visible = self.visible_for(group, query);
            let all = self.matching_for(group, query).len();
            items.heading(Heading {
                icon: Some(Icon::Kind(agent_icon_kind(kind))),
                name: label(kind).to_string(),
                count: matches!(load, Some(Load::Ready(_))).then_some(all),
            });
            match load {
                None | Some(Load::Loading) => items.note(LOADING, Tone::Muted, true),
                Some(Load::Error(text)) => {
                    for line in error_lines(text, cols.saturating_sub(Lead::Indent.cols())) {
                        items.note(&line, Tone::Warning, true);
                    }
                }
                Some(Load::Ready(_)) if visible.is_empty() => {
                    items.note(NO_SESSIONS, Tone::Muted, true);
                }
                Some(Load::Ready(_)) => {
                    for session in &visible {
                        items.row(Row {
                            lead: Lead::Indent,
                            mark: None,
                            label: session.title.clone(),
                            detail: dirs.detail(session, home, self.now),
                        });
                    }
                    if all > visible.len() {
                        let more = format!("{} more, type to search", all - visible.len());
                        items.note(&more, Tone::Muted, true);
                    }
                }
            }
        }
        items
    }
}

impl App {
    /// The dialog's list for the window, when the dialog is open.
    fn restore_items(&self) -> Option<Items> {
        let restore = self.restore.as_ref()?;
        let cols = Frame::text_cols(self.size, Width::Large);
        Some(restore.items(self.home.as_deref(), cols))
    }

    /// The dialog's layout for a list of `lines` lines in `size`, placed for the list
    /// without its filter.
    fn restore_layout(&self, size: (u16, u16), lines: usize) -> Option<Layout> {
        let restore = self.restore.as_ref()?;
        let cols = Frame::text_cols(size, Width::Large);
        let natural = restore.items_for("", self.home.as_deref(), cols).len();
        Layout::new(size, lines, natural)
    }

    /// The dialog as it is on screen and its list, for the draw and the mouse; `None` when
    /// it is closed, and in a window too small for its frame, where nothing of it is drawn
    /// and only its keys work.
    pub(crate) fn restore_shown(&self) -> Option<(Layout, Items)> {
        let items = self.restore_items()?;
        Some((self.restore_layout(self.size, items.len())?, items))
    }

    /// Opens the dialog and asks each agent for its sessions; the answers are routed by kind.
    pub(crate) fn open_restore(&mut self, now: Instant) -> Vec<Out> {
        let has_project = self.mirror.view().is_some_and(|v| !v.projects.is_empty());
        if !has_project {
            self.set_flash(NO_PROJECT.into(), now, false);
            return Vec::new();
        }
        self.restore = Some(Restore::new());
        self.dirty = true;
        AGENTS
            .into_iter()
            .map(|kind| {
                Out::Send(ClientMsg::Request(Request::ListAgentSessions {
                    kind,
                    limit: LIMIT,
                }))
            })
            .collect()
    }

    fn close_restore(&mut self) {
        if self.restore.take().is_some() {
            self.dirty = true;
            self.refresh_hover();
        }
    }

    /// Brings the list's scroll up to date after its lines, its selection or the window
    /// changed: to the selection when `follow`, else only as far as the list still goes.
    fn restore_scroll(&mut self, follow: bool) {
        let Some(items) = self.restore_items() else {
            return;
        };
        let shown = Layout::new(self.size, items.len(), items.len()).map_or(1, |l| l.shown());
        if let Some(restore) = &mut self.restore {
            if follow {
                restore.cursor.fit(&items, shown);
            } else {
                restore.cursor.scroll(&items, shown, 0);
            }
        }
        self.dirty = true;
    }

    /// Scrolls the list so the selection is in sight.
    pub(crate) fn restore_fit(&mut self) {
        self.restore_scroll(true);
    }

    /// An agent's list arrived; one that arrives after the dialog closed is dropped. The
    /// selection stays on its session, and stays in sight if it was: a list the wheel
    /// scrolled away from it is not pulled back.
    pub(crate) fn restore_response(
        &mut self,
        kind: AgentKind,
        sessions: Vec<AgentSession>,
        error: Option<String>,
    ) {
        let Some(group) = AGENTS.iter().position(|k| *k == kind) else {
            return;
        };
        let before = self.restore_items();
        let size = self.size;
        let Some(restore) = &mut self.restore else {
            return;
        };
        let follow = before.is_none_or(|items| {
            let shown = Layout::new(size, items.len(), items.len()).map_or(1, |l| l.shown());
            restore.cursor.in_view(&items, shown)
        });
        let place = restore.place();
        if let Some(load) = restore.loads.get_mut(group) {
            *load = match error {
                Some(text) if sessions.is_empty() => Load::Error(text),
                _ => Load::Ready(sessions),
            };
        }
        restore.reselect(place);
        self.restore_scroll(follow);
    }

    /// A key while the dialog is open; it never goes anywhere else.
    pub(crate) fn restore_key(&mut self, key: KeyEvent, now: Instant) -> Vec<Out> {
        let Some(items) = self.restore_items() else {
            return Vec::new();
        };
        let page = Layout::new(self.size, items.len(), items.len()).map_or(1, |l| l.shown());
        let Some(restore) = self.restore.as_mut() else {
            return Vec::new();
        };
        if key.mods.alt {
            return Vec::new();
        }
        match key.code {
            KeyCode::Esc if !key.mods.ctrl => {
                if restore.filter.text().is_empty() {
                    self.close_restore();
                    return Vec::new();
                }
                restore.clear();
            }
            KeyCode::Enter => return self.restore_resume(now),
            KeyCode::Tab => {
                restore.moved = true;
                restore.cursor.group(&items, key.mods.shift);
            }
            // The keys of the list move the selection; every other key edits the filter.
            _ => {
                if restore.cursor.key(items.rows(), &key, page) {
                    restore.moved = true;
                } else {
                    restore.edit(&key);
                }
            }
        }
        self.restore_fit();
        Vec::new()
    }

    /// Resumes the selected session in a new panel of the project that holds its directory.
    fn restore_resume(&mut self, now: Instant) -> Vec<Out> {
        let Some(session) = self
            .restore
            .as_ref()
            .and_then(|r| r.selected_session().cloned())
        else {
            return Vec::new();
        };
        self.close_restore();
        let Some(view) = self.mirror.view() else {
            return Vec::new();
        };
        let roots: Vec<(ProjectId, PathBuf)> = view
            .projects
            .iter()
            .map(|p| (p.id, p.root.clone()))
            .collect();
        let Some(project) = project_for(&session.cwd, &roots, view.active_project) else {
            self.set_flash(NO_PROJECT.into(), now, false);
            return Vec::new();
        };
        let folded = self
            .mirror
            .find_project(project)
            .is_some_and(|p| p.collapsed);
        let action = Act::NewPanelWith {
            project,
            launch: PanelLaunch::Resume {
                kind: session.kind,
                session_id: session.id,
                cwd: session.cwd,
            },
        };
        let mut outs = vec![self.act(action, None)];
        // The keyboard leaves the sidebar once the daemon accepted the launch.
        self.launch_result = Some(self.pending.len().saturating_sub(1));
        // The new panel must be seen: a folded project unfolds.
        if folded {
            outs.push(self.act(
                Act::SetProjectCollapsed {
                    project,
                    collapsed: false,
                },
                None,
            ));
        }
        outs
    }

    /// The mouse while the dialog is open; nothing reaches what is under it. The pointer on
    /// a session selects it and a click resumes it; a click on a heading selects its group's
    /// first session; a click on an action of the band does what its key does; the wheel
    /// scrolls the list; a click on `esc` and a press outside close the dialog.
    pub(crate) fn restore_mouse(&mut self, event: ct::MouseEvent) -> Vec<Out> {
        let Some((layout, items)) = self.restore_shown() else {
            return Vec::new();
        };
        let Some(restore) = self.restore.as_mut() else {
            return Vec::new();
        };
        let gesture = layout.gesture(&items, restore.cursor.offset, &ACTIONS, &event);
        if matches!(event.kind, ct::MouseEventKind::Down(_)) {
            // The rest of the click (its release) goes to nobody.
            self.swallow_release = true;
        }
        if gesture != Gesture::None {
            self.dirty = true;
        }
        let now = Instant::now();
        match gesture {
            Gesture::None => {}
            Gesture::Close => {
                self.close_restore();
                self.hover = None;
            }
            Gesture::Hover(row) => restore.select(row),
            Gesture::Group(row) => {
                restore.select(row);
                self.restore_fit();
            }
            Gesture::Press(row) => {
                restore.select(row);
                return self.restore_resume(now);
            }
            Gesture::Action(0) => return self.restore_resume(now),
            Gesture::Action(_) => {
                return self.restore_key(KeyEvent::new(KeyCode::Tab, Modifiers::NONE), now);
            }
            Gesture::Scroll(delta) => restore.cursor.scroll(&items, layout.shown(), delta),
        }
        Vec::new()
    }
}

/// The agent's name in its heading.
fn label(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => "Claude Code",
        AgentKind::OpenCode => "OpenCode",
        AgentKind::Antigravity => "Antigravity",
    }
}

/// `text` cut to `max` columns from its left, with `…` in place of what was cut.
fn truncate_left(text: &str, max: u16) -> String {
    if width(text) <= max {
        return text.to_string();
    }
    let mut tail: Vec<char> = Vec::new();
    for c in text.chars().rev() {
        let candidate: String = std::iter::once(c).chain(tail.iter().copied()).collect();
        if width(&candidate) + 1 > max {
            break;
        }
        tail.insert(0, c);
    }
    if max == 0 {
        return String::new();
    }
    format!("…{}", tail.into_iter().collect::<String>())
}

/// The columns at the right of every session row: the directory column's width, the same
/// for every group, so the directories start in one column and the ages end in one.
struct Dirs {
    width: u16,
}

/// The age column: `now`, `59m`, `23h`, `99d` and `11mo` are at most four columns.
const AGE_COLS: u16 = 4;

impl Dirs {
    /// As wide as the longest directory a group shows, the home directory as `~`, and at most
    /// half of the `cols` columns of the dialog's text with the age, so the title keeps the
    /// other half.
    fn of(restore: &Restore, query: &str, home: &Path, cols: u16) -> Self {
        let longest = (0..N)
            .flat_map(|g| restore.visible_for(g, query))
            .map(|s| width(&short_dir(&s.cwd, home)))
            .max()
            .unwrap_or(0);
        Self {
            width: longest.min((cols / 2).saturating_sub(AGE_COLS + 2)),
        }
    }

    /// What is at the right of a session's row: its directory, cut from the left to the
    /// column and padded to it, two spaces, and its age right-aligned.
    fn detail(&self, session: &AgentSession, home: &Path, now: u64) -> String {
        let dir = truncate_left(&short_dir(&session.cwd, home), self.width);
        let pad = " ".repeat(usize::from(self.width.saturating_sub(width(&dir))));
        let age = age(now, session.updated);
        let age_pad = " ".repeat(usize::from(AGE_COLS.saturating_sub(width(&age))));
        format!("{dir}{pad}  {age_pad}{age}")
    }
}

/// An agent's error in lines of at most `cols` columns: at most three, the last ending in
/// `…` when text is cut, and one at least.
fn error_lines(text: &str, cols: u16) -> Vec<String> {
    let clean: String = text
        .chars()
        .filter(|c| c.is_whitespace() || !c.is_control())
        .collect();
    let mut lines = wrap(&clean, cols);
    if lines.len() > ERROR_LINES {
        lines.truncate(ERROR_LINES);
        if let Some(last) = lines.last_mut() {
            *last = truncate(&format!("{last}…"), cols);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// The icon kind of an agent.
fn agent_icon_kind(kind: AgentKind) -> IconKind {
    match kind {
        AgentKind::Claude => IconKind::Claude,
        AgentKind::OpenCode => IconKind::OpenCode,
        AgentKind::Antigravity => IconKind::Antigravity,
    }
}

/// Draws the dialog `layout` with its list `items` (see [`App::restore_shown`]) over what is
/// on screen; `top` when no dialog is over it.
pub(crate) fn draw(buf: &mut Buffer, app: &App, layout: &Layout, items: &Items, top: bool) {
    let Some(restore) = &app.restore else {
        return;
    };
    let view = View {
        header: Header::Search {
            placeholder: PLACEHOLDER,
            query: &restore.filter,
        },
        items,
        cursor: restore.cursor,
        actions: &ACTIONS,
        top,
    };
    list::draw(buf, app, layout, &view);
}
