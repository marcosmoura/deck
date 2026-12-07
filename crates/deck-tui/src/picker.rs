//! The session picker: its state, keys, mouse, the requests it sends and its drawing. It is
//! a list dialog of the list kit ([`crate::list`]): a search field, one row per session and
//! the action band.

use std::time::Instant;

use deck_core::keys::{KeyCode, KeyEvent, Modifiers};
use deck_core::protocol::{ClientMsg, Request, Response, SessionSummary};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;

use crate::app::{App, Out};
use crate::list::{self, Cursor, Gesture, Header, Items, Layout, Row, Tone, View};
use crate::modal::{Confirm, Editor, Modal, PromptKind, Retry, Target};

/// What the search field shows while the filter is empty.
const PLACEHOLDER: &str = "Search sessions";
/// The line of a list with no session.
const EMPTY: &str = "No sessions";
/// The line shown until the first list arrives.
const LOADING: &str = "loading…";
/// The mark of the session the client is attached to.
const CURRENT: &str = "●";
/// The band's actions and their keys: `switch` at the left, the others at the right.
pub(crate) const ACTIONS: [(&str, &str); 4] = [
    ("switch", "enter"),
    ("new", "ctrl+o"),
    ("rename", "ctrl+r"),
    ("kill", "ctrl+x"),
];

/// The key that runs action `i` of [`ACTIONS`].
fn action_key(i: usize) -> Option<KeyEvent> {
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), Modifiers::CTRL);
    match i {
        0 => Some(KeyEvent::new(KeyCode::Enter, Modifiers::NONE)),
        1 => Some(ctrl('o')),
        2 => Some(ctrl('r')),
        3 => Some(ctrl('x')),
        _ => None,
    }
}

/// What a request sent to the daemon was for, so its answer can be used. Answers come back in
/// the order of the requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Req {
    List,
    /// A new session; the prompt to reopen when the daemon refuses.
    Create(Option<Retry>),
    Rename(Retry),
    Kill,
    /// The text of a selection to copy.
    Copy(crate::copy::Copied),
    /// A search from the copy cursor, for the query it asked.
    Search {
        terminal: deck_core::model::TerminalId,
        query: String,
        /// The search generation it was asked in.
        epoch: u32,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picker {
    pub filter: Editor,
    /// Most recently attached first.
    sessions: Vec<SessionSummary>,
    /// The selected row, an index into [`Picker::visible`], and the list's scroll.
    pub cursor: Cursor,
    /// The first list has arrived.
    loaded: bool,
    /// Keys typed before it did, replayed once it has: they act on the list.
    held: Vec<KeyEvent>,
}

impl Picker {
    fn set_sessions(&mut self, mut sessions: Vec<SessionSummary>) {
        let keep = self.selected_session().map(|s| s.name.clone());
        sessions.sort_by(|a, b| {
            b.last_attached
                .cmp(&a.last_attached)
                .then_with(|| a.name.cmp(&b.name))
        });
        self.sessions = sessions;
        self.loaded = true;
        let (found, len) = {
            let visible = self.visible();
            let found = keep.and_then(|name| visible.iter().position(|s| s.name == name));
            (found, visible.len())
        };
        self.cursor.selected =
            found.unwrap_or_else(|| self.cursor.selected.min(len.saturating_sub(1)));
    }

    /// The sessions the filter lets through (a case-insensitive substring of the name).
    pub fn visible(&self) -> Vec<&SessionSummary> {
        let needle = self.filter.text().to_lowercase();
        self.sessions
            .iter()
            .filter(|s| s.name.to_lowercase().contains(&needle))
            .collect()
    }

    pub fn selected_session(&self) -> Option<&SessionSummary> {
        self.visible().get(self.cursor.selected).copied()
    }

    /// The list: one row per session the filter lets through, its name and at the right
    /// its spaces and terminals; `current`, the session the client is attached to, has the
    /// mark. Without a session it is one muted line.
    fn items(&self, current: Option<&str>) -> Items {
        let mut items = Items::default();
        for s in self.visible() {
            items.row(Row {
                mark: (current == Some(s.name.as_str())).then_some(CURRENT),
                label: s.name.clone(),
                detail: format!(
                    "{} · {}",
                    count(s.projects, "space", "spaces"),
                    count(s.terminals, "terminal", "terminals")
                ),
                ..Row::default()
            });
        }
        if !self.loaded && items.len() == 0 {
            items.note(LOADING, Tone::Muted, false);
        }
        items.or_empty(EMPTY)
    }

    /// Applies an editing key to the filter; the selection returns to the top when the text
    /// changed.
    fn edit(&mut self, key: &KeyEvent) {
        let before = self.filter.text();
        self.filter.on_key(key);
        if self.filter.text() != before {
            self.cursor = Cursor::default();
        }
    }

    pub(crate) fn paste(&mut self, text: &str) {
        self.filter.insert_str(text);
        self.cursor = Cursor::default();
    }
}

impl App {
    /// Sends a request; its answer comes back in order, with `req` saying what it was for.
    pub(crate) fn request(&mut self, request: Request, req: Req) -> Out {
        self.requests.push_back(req);
        Out::Send(ClientMsg::Request(request))
    }

    pub(crate) fn open_picker(&mut self) -> Vec<Out> {
        self.picker = Some(Picker::default());
        vec![self.request(Request::ListSessions, Req::List)]
    }

    /// The picker as it is on screen, for the draw and the mouse; `None` when it is closed,
    /// and in a window too small for its frame, where nothing of it is drawn and only its
    /// keys work.
    pub(crate) fn picker_layout(&self) -> Option<Layout> {
        let picker = self.picker.as_ref()?;
        Layout::new(
            self.size,
            picker.visible().len().max(1),
            picker.sessions.len().max(1),
        )
    }

    /// Scrolls the picker's list to its selection, after the selection, the list or the
    /// window changed.
    pub(crate) fn picker_fit(&mut self) {
        let shown = self.picker_layout().map_or(1, |l| l.shown());
        if let Some(picker) = &mut self.picker {
            let items = picker.items(None);
            picker.cursor.fit(&items, shown);
        }
    }

    /// The mouse while the picker is open and nothing is on top of it; nothing reaches what
    /// is under it. The pointer on a session selects it and a click switches to it; a click
    /// on an action of the band does what its key does; the wheel scrolls the list; a
    /// click on `esc` and a press outside close the picker like `Esc`.
    pub(crate) fn picker_mouse(&mut self, event: ct::MouseEvent) -> Vec<Out> {
        let (Some(layout), Some(picker)) = (self.picker_layout(), self.picker.as_mut()) else {
            return Vec::new();
        };
        let items = picker.items(None);
        let gesture = layout.gesture(&items, picker.cursor.offset, &ACTIONS, &event);
        let key = match gesture {
            Gesture::None => None,
            Gesture::Close => {
                self.picker = None;
                None
            }
            Gesture::Hover(row) | Gesture::Group(row) => {
                picker.cursor.selected = row;
                None
            }
            Gesture::Press(row) => {
                picker.cursor.selected = row;
                action_key(0)
            }
            Gesture::Action(i) => action_key(i),
            Gesture::Scroll(delta) => {
                picker.cursor.scroll(&items, layout.shown(), delta);
                None
            }
        };
        if matches!(event.kind, ct::MouseEventKind::Down(_)) {
            // The rest of the click is the picker's, even once the picker is gone.
            self.swallow_release = true;
        }
        if gesture != Gesture::None {
            self.dirty = true;
        }
        key.map_or_else(Vec::new, |key| self.picker_key(key))
    }

    /// A key while the picker is open and nothing is on top of it.
    pub(crate) fn picker_key(&mut self, key: KeyEvent) -> Vec<Out> {
        let page = self.picker_layout().map_or(1, |l| l.shown());
        let Some(mut picker) = self.picker.take() else {
            return Vec::new();
        };
        let (ctrl, alt) = (key.mods.ctrl, key.mods.alt);
        if !picker.loaded && !(key.code == KeyCode::Esc && !ctrl && !alt) {
            // Filter text shows at once; keys that act on the list wait for it, and so does
            // everything typed after them, to keep the order.
            let moves = matches!(
                key.code,
                KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::PageUp
                    | KeyCode::PageDown
                    | KeyCode::Home
                    | KeyCode::End
            );
            let action = moves
                || key.code == KeyCode::Enter
                || (ctrl && !alt && matches!(key.code, KeyCode::Char('p' | 'n' | 'o' | 'r' | 'x')));
            if action || !picker.held.is_empty() {
                picker.held.push(key);
            } else {
                picker.edit(&key);
            }
            self.picker = Some(picker);
            return Vec::new();
        }
        let current = self.mirror.session_name().map(str::to_string);
        let selected = picker
            .selected_session()
            .map(|s| (s.name.clone(), s.terminals));
        let mut outs = Vec::new();
        match key.code {
            KeyCode::Esc if !ctrl && !alt => return Vec::new(),
            KeyCode::Enter => match selected {
                Some((name, _)) if current.as_deref() == Some(name.as_str()) => return outs,
                Some((name, _)) => return vec![Out::Switch(name)],
                None => {}
            },
            KeyCode::Char('o') if ctrl && !alt => {
                let name = picker.filter.text().trim().to_string();
                if name.is_empty() {
                    self.open_prompt(PromptKind::NewSession, "", None);
                } else {
                    let request = Request::NewSession {
                        name: Some(name),
                        cwd: self.cwd.clone(),
                    };
                    outs.push(self.request(request, Req::Create(None)));
                }
            }
            KeyCode::Char('r') if ctrl && !alt => {
                if let Some((name, _)) = selected {
                    let kind = PromptKind::RenameSession {
                        current: current.as_deref() == Some(name.as_str()),
                        from: name.clone(),
                    };
                    self.open_prompt(kind, &name, None);
                }
            }
            KeyCode::Char('x') if ctrl && !alt => {
                if let Some((name, terminals)) = selected {
                    let question = format!(
                        "Kill session \"{name}\" and its {terminals} {}?",
                        if terminals == 1 {
                            "terminal"
                        } else {
                            "terminals"
                        }
                    );
                    self.modal = Some(Modal::Confirm(Confirm::new(
                        Target::Session(name),
                        question,
                    )));
                }
            }
            // The keys of the list move the selection; every other key edits the filter.
            _ => {
                let rows = picker.visible().len();
                if !picker.cursor.key(rows, &key, page) {
                    picker.edit(&key);
                }
            }
        }
        self.picker = Some(picker);
        self.picker_fit();
        outs
    }

    /// The daemon's answer to the oldest request sent.
    pub(crate) fn response(&mut self, response: Response, now: Instant) -> Vec<Out> {
        // A session listing arrives when it is done, out of order, and is routed by its kind:
        // it is never the answer of the oldest request. The restore dialog takes it, or
        // drops it when the dialog is closed.
        if let Response::AgentSessions {
            kind,
            sessions,
            error,
        } = response
        {
            self.restore_response(kind, sessions, error);
            return Vec::new();
        }
        // The recent directories come out of order too: the directory picker takes them.
        if let Response::RecentRoots { roots } = response {
            self.on_recent_roots(roots);
            return Vec::new();
        }
        let req = self.requests.pop_front();
        match (req, response) {
            (Some(Req::Copy(how)), Response::Text { text, truncated }) => {
                self.copied(how, &text, truncated, now)
            }
            (
                Some(Req::Search {
                    terminal, epoch, ..
                }),
                Response::Found {
                    start,
                    end,
                    wrapped,
                },
            ) => self.search_found(terminal, epoch, (start, end), wrapped, now),
            (
                Some(Req::Search {
                    terminal,
                    query,
                    epoch,
                }),
                Response::NotFound,
            ) => self.search_missing(terminal, epoch, &query, now),
            (Some(Req::Search { epoch, .. }), Response::Error(text)) => {
                self.search_failed(epoch);
                self.set_flash(text, now, true);
                Vec::new()
            }
            (_, Response::Sessions(list)) => {
                let Some(picker) = &mut self.picker else {
                    return Vec::new();
                };
                picker.set_sessions(list);
                let held = std::mem::take(&mut picker.held);
                let mut outs = Vec::new();
                for key in held {
                    // A key may close the picker or open a dialog; the rest follow the rules.
                    outs.extend(if self.modal.is_some() {
                        self.modal_key(key, deck_core::keys::KeyEventKind::Press, now)
                    } else if self.picker.is_some() {
                        self.picker_key(key)
                    } else {
                        Vec::new()
                    });
                }
                self.picker_fit();
                // A confirmation a held key opened: an `Enter` held after it pressed nothing,
                // and its delay starts now.
                self.settle_confirm(now);
                outs
            }
            (Some(Req::Create(_)), Response::Session { name, .. }) => vec![Out::Switch(name)],
            (Some(Req::Rename(_) | Req::Kill), Response::Ok) if self.picker.is_some() => {
                vec![self.request(Request::ListSessions, Req::List)]
            }
            (req, Response::Error(text)) => {
                // A list that cannot be had must not leave the picker waiting.
                if let (Some(Req::List), Some(picker)) = (&req, &mut self.picker) {
                    picker.loaded = true;
                    picker.held.clear();
                }
                self.set_flash(text, now, true);
                let retry = match req {
                    Some(Req::Create(retry)) => retry,
                    Some(Req::Rename(retry)) => Some(retry),
                    _ => None,
                };
                if let (Some(retry), None) = (retry, &self.modal) {
                    self.modal = Some(Modal::Prompt(retry.prompt));
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Asks for the list again when the picker is open, after something changed.
    pub(crate) fn refresh_picker(&mut self) -> Vec<Out> {
        if self.picker.is_some() {
            vec![self.request(Request::ListSessions, Req::List)]
        } else {
            Vec::new()
        }
    }
}

fn count(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// Draws the picker `layout` (see [`App::picker_layout`]) over what is on screen: the search
/// field, the sessions with the attached one marked, and the band; `top` when no dialog is
/// over it.
pub(crate) fn draw(buf: &mut Buffer, app: &App, layout: &Layout, top: bool) {
    let Some(picker) = &app.picker else {
        return;
    };
    let items = picker.items(app.mirror.session_name());
    let view = View {
        header: Header::Search {
            placeholder: PLACEHOLDER,
            query: &picker.filter,
        },
        items: &items,
        cursor: picker.cursor,
        actions: &ACTIONS,
        top,
    };
    list::draw(buf, app, layout, &view);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mirror::tests::{frame, no_sidebar, view};
    use crate::surface::Outer;
    use deck_core::action::Action as Act;
    use deck_core::model::SessionId;
    use deck_core::protocol::ServerMsg;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;
    use ratatui::style::{Color, Modifier};

    fn summary(
        name: &str,
        projects: u32,
        terminals: u32,
        attached: u32,
        last: u64,
    ) -> SessionSummary {
        SessionSummary {
            id: SessionId(last + 1),
            name: name.into(),
            attached_clients: attached,
            terminals,
            projects,
            last_attached: last,
        }
    }

    fn sessions() -> Vec<SessionSummary> {
        vec![
            summary("main", 3, 7, 1, 5),
            summary("Workshop", 1, 1, 1, 3),
            summary("work", 1, 2, 0, 4),
            summary("never", 1, 1, 0, 0),
        ]
    }

    fn app() -> App {
        let mut app = App::new(&no_sidebar(), (100, 30), &[]);
        app.on_server(ServerMsg::SessionView(view(None)));
        app.on_server(ServerMsg::Frame(frame(true, (98, 27), vec![])));
        app
    }

    fn open(app: &mut App) {
        let out = app.open_picker();
        assert_eq!(out, [Out::Send(ClientMsg::Request(Request::ListSessions))]);
        app.on_server(ServerMsg::Response(Response::Sessions(sessions())));
    }

    fn press(app: &mut App, code: ct::KeyCode, mods: ct::KeyModifiers) -> Vec<Out> {
        app.on_event(
            ct::Event::Key(ct::KeyEvent::new(code, mods)),
            Instant::now(),
        )
    }

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            press(app, ct::KeyCode::Char(c), ct::KeyModifiers::NONE);
        }
    }

    fn ctrl(app: &mut App, c: char) -> Vec<Out> {
        press(app, ct::KeyCode::Char(c), ct::KeyModifiers::CONTROL)
    }

    fn names(app: &App) -> Vec<String> {
        let picker = app.picker.as_ref().unwrap();
        picker.visible().iter().map(|s| s.name.clone()).collect()
    }

    fn buffer(app: &App) -> Buffer {
        let mut t = Terminal::new(TestBackend::new(app.size.0, app.size.1)).unwrap();
        t.draw(|f| crate::draw::draw(f, app)).unwrap();
        t.backend().buffer().clone()
    }

    fn render(app: &App) -> Vec<String> {
        let buf = buffer(app);
        (0..buf.area.height)
            .map(|y| (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect())
            .collect()
    }

    /// Columns `from..to` of row `y`.
    fn text(buf: &Buffer, y: u16, from: u16, to: u16) -> String {
        (from..to).map(|x| buf[(x, y)].symbol()).collect()
    }

    /// In the 100 by 30 window of [`app`] the picker is 88 columns from column 6 and starts
    /// on row 7: its header is row 8, its text is in columns 10 to 89 and its list starts on
    /// row 10.
    const X: u16 = 6;
    const TEXT_X: u16 = 10;
    const RIGHT: u16 = 90;
    const END: u16 = 94;
    const HEADER: u16 = 8;
    const LIST: u16 = 10;
    /// `mock.py`'s `PANEL`, `ELEMENT`, `SELECT` and `MUTED` for its terminal.
    const PANEL: Color = Color::Rgb(0x25, 0x25, 0x36);
    const ELEMENT: Color = Color::Rgb(0x2d, 0x2e, 0x3f);
    const SELECT: Color = Color::Rgb(0x36, 0x37, 0x49);
    const MUTED: Color = Color::Rgb(0x93, 0x99, 0xb2);

    /// [`app`] in the filled look, on the terminal of `mock.py`.
    fn filled() -> App {
        let mut a = app();
        a.outer = Outer::new(
            Some((0xcd, 0xd6, 0xf4)),
            Some((0x1e, 0x1e, 0x2e)),
            [None; 16],
        );
        assert!(a.filled());
        a
    }

    fn mouse(app: &mut App, kind: ct::MouseEventKind, column: u16, row: u16) -> Vec<Out> {
        app.on_event(
            ct::Event::Mouse(ct::MouseEvent {
                kind,
                column,
                row,
                modifiers: ct::KeyModifiers::NONE,
            }),
            Instant::now(),
        )
    }

    /// A left click: the press and its release.
    fn click(app: &mut App, column: u16, row: u16) -> Vec<Out> {
        let left = ct::MouseButton::Left;
        let mut outs = mouse(app, ct::MouseEventKind::Down(left), column, row);
        outs.extend(mouse(app, ct::MouseEventKind::Up(left), column, row));
        outs
    }

    #[test]
    fn sessions_are_ordered_by_recent_attach_and_filtered_by_substring_ignoring_case() {
        let mut a = app();
        open(&mut a);
        assert_eq!(names(&a), ["main", "work", "Workshop", "never"]);
        typed(&mut a, "WORK");
        assert_eq!(names(&a), ["work", "Workshop"]);
        typed(&mut a, "s");
        assert_eq!(names(&a), ["Workshop"]);
        ctrl(&mut a, 'u');
        assert_eq!(names(&a).len(), 4);
    }

    #[test]
    fn the_selection_moves_with_arrows_and_ctrl_p_n_and_returns_to_the_top_when_filtering() {
        let mut a = app();
        open(&mut a);
        press(&mut a, ct::KeyCode::Down, ct::KeyModifiers::NONE);
        ctrl(&mut a, 'n');
        assert_eq!(sel(&a), 2);
        ctrl(&mut a, 'p');
        press(&mut a, ct::KeyCode::Up, ct::KeyModifiers::NONE);
        assert_eq!(sel(&a), 0);
        // Around the ends: up from the first session is the last one, and down from it the
        // first again.
        press(&mut a, ct::KeyCode::Up, ct::KeyModifiers::NONE);
        assert_eq!(sel(&a), 3);
        ctrl(&mut a, 'n');
        assert_eq!(sel(&a), 0);
        for _ in 0..3 {
            press(&mut a, ct::KeyCode::Down, ct::KeyModifiers::NONE);
        }
        assert_eq!(sel(&a), 3);
        typed(&mut a, "w");
        assert_eq!(sel(&a), 0);
    }

    #[test]
    fn pages_and_the_ends_move_the_selection_and_the_arrows_edit_the_filter() {
        let mut a = app();
        open(&mut a);
        press(&mut a, ct::KeyCode::End, ct::KeyModifiers::NONE);
        assert_eq!(sel(&a), 3);
        press(&mut a, ct::KeyCode::Home, ct::KeyModifiers::NONE);
        assert_eq!(sel(&a), 0);
        // A page is the lines the list shows, and stops at the ends.
        press(&mut a, ct::KeyCode::PageDown, ct::KeyModifiers::NONE);
        assert_eq!(sel(&a), 3);
        press(&mut a, ct::KeyCode::PageUp, ct::KeyModifiers::NONE);
        assert_eq!(sel(&a), 0);
        // `Left`, `Right`, `Backspace`, `Delete` and `Ctrl+w` are the search field's.
        typed(&mut a, "wrk");
        press(&mut a, ct::KeyCode::Left, ct::KeyModifiers::NONE);
        press(&mut a, ct::KeyCode::Left, ct::KeyModifiers::NONE);
        typed(&mut a, "o");
        assert_eq!(a.picker.as_ref().unwrap().filter.text(), "work");
        assert_eq!(names(&a), ["work", "Workshop"]);
        press(&mut a, ct::KeyCode::Right, ct::KeyModifiers::NONE);
        press(&mut a, ct::KeyCode::Backspace, ct::KeyModifiers::NONE);
        press(&mut a, ct::KeyCode::Delete, ct::KeyModifiers::NONE);
        assert_eq!(a.picker.as_ref().unwrap().filter.text(), "wo");
        typed(&mut a, " x");
        ctrl(&mut a, 'w');
        assert_eq!(a.picker.as_ref().unwrap().filter.text(), "wo ");
    }

    fn sel(a: &App) -> usize {
        a.picker.as_ref().unwrap().cursor.selected
    }

    #[test]
    fn enter_switches_to_the_selected_session_and_closes_on_the_current_one() {
        let mut a = app();
        open(&mut a);
        // The first row is the current session: nothing to switch to.
        assert!(press(&mut a, ct::KeyCode::Enter, ct::KeyModifiers::NONE).is_empty());
        assert!(a.picker.is_none());
        open(&mut a);
        typed(&mut a, "shop");
        assert_eq!(
            press(&mut a, ct::KeyCode::Enter, ct::KeyModifiers::NONE),
            [Out::Switch("Workshop".into())]
        );
        assert!(a.picker.is_none());
        open(&mut a);
        press(&mut a, ct::KeyCode::Esc, ct::KeyModifiers::NONE);
        assert!(a.picker.is_none());
    }

    #[test]
    fn keys_in_the_picker_never_reach_the_terminal_or_the_prefix() {
        let mut a = app();
        open(&mut a);
        assert!(press(&mut a, ct::KeyCode::Char(' '), ct::KeyModifiers::ALT).is_empty());
        assert!(!a.armed);
        assert!(typed_out(&mut a).is_empty());
        ctrl(&mut a, 'u');
        a.on_event(ct::Event::Paste("wor\nk".into()), Instant::now());
        assert_eq!(names(&a), ["work", "Workshop"]);
    }

    fn typed_out(a: &mut App) -> Vec<Out> {
        press(a, ct::KeyCode::Char('x'), ct::KeyModifiers::NONE)
    }

    #[test]
    fn ctrl_o_creates_from_the_filter_or_asks_for_a_name() {
        let mut a = app();
        a = a.with_dirs("/work".into(), None);
        open(&mut a);
        typed(&mut a, "third");
        let new = |name: Option<&str>| {
            Out::Send(ClientMsg::Request(Request::NewSession {
                name: name.map(str::to_string),
                cwd: "/work".into(),
            }))
        };
        assert_eq!(ctrl(&mut a, 'o'), [new(Some("third"))]);
        assert_eq!(
            a.on_server(ServerMsg::Response(Response::Session {
                id: SessionId(9),
                name: "third".into()
            })),
            [Out::Switch("third".into())]
        );

        // An empty filter prompts.
        let mut a = app().with_dirs("/work".into(), None);
        open(&mut a);
        assert!(ctrl(&mut a, 'o').is_empty());
        let Some(Modal::Prompt(p)) = &a.modal else {
            panic!("no prompt")
        };
        assert_eq!(p.label(), "New session:");
        typed(&mut a, "fresh");
        let out = press(&mut a, ct::KeyCode::Enter, ct::KeyModifiers::NONE);
        assert_eq!(out, [new(Some("fresh"))]);
        // A refusal reopens the prompt with the error.
        a.on_server(ServerMsg::Response(Response::Error(
            "a session named \"fresh\" already exists".into(),
        )));
        assert!(matches!(a.modal, Some(Modal::Prompt(_))));
        assert!(a.flash_error());
        assert!(a.picker.is_some());
    }

    #[test]
    fn ctrl_x_kills_another_session_by_request_and_the_current_one_by_action() {
        let mut a = app();
        open(&mut a);
        press(&mut a, ct::KeyCode::Down, ct::KeyModifiers::NONE);
        ctrl(&mut a, 'x');
        let Some(Modal::Confirm(c)) = &a.modal else {
            panic!("no confirmation")
        };
        assert_eq!(c.question, "Kill session \"work\" and its 2 terminals?");
        assert!(typed_out(&mut a).is_empty());
        assert!(a.modal.is_some());
        assert_eq!(
            typed_y(&mut a),
            [Out::Send(ClientMsg::Request(Request::KillSession {
                name: "work".into()
            }))]
        );
        // The list is asked again once it is done.
        assert_eq!(
            a.on_server(ServerMsg::Response(Response::Ok)),
            [Out::Send(ClientMsg::Request(Request::ListSessions))]
        );

        let mut a = app();
        open(&mut a);
        ctrl(&mut a, 'x');
        assert_eq!(
            typed_y(&mut a),
            [Out::Send(ClientMsg::Action(Act::KillSession))]
        );
        // `n` and Escape keep the session and the picker.
        let mut a = app();
        open(&mut a);
        ctrl(&mut a, 'x');
        typed(&mut a, "n");
        assert!(a.modal.is_none() && a.picker.is_some());
    }

    fn typed_y(a: &mut App) -> Vec<Out> {
        press(a, ct::KeyCode::Char('y'), ct::KeyModifiers::NONE)
    }

    #[test]
    fn ctrl_r_renames_another_session_by_request_and_a_refusal_reopens_the_prompt() {
        let mut a = app();
        open(&mut a);
        press(&mut a, ct::KeyCode::Down, ct::KeyModifiers::NONE);
        ctrl(&mut a, 'r');
        ctrl(&mut a, 'u');
        typed(&mut a, "renamed");
        assert_eq!(
            press(&mut a, ct::KeyCode::Enter, ct::KeyModifiers::NONE),
            [Out::Send(ClientMsg::Request(Request::RenameSession {
                from: "work".into(),
                to: "renamed".into()
            }))]
        );
        assert!(a.modal.is_none());
        a.on_server(ServerMsg::Response(Response::Error("no".into())));
        let Some(Modal::Prompt(p)) = &a.modal else {
            panic!("no prompt")
        };
        assert_eq!(p.editor.text(), "renamed");

        // The current session is renamed by an action, which refreshes the list.
        let mut a = app();
        open(&mut a);
        ctrl(&mut a, 'r');
        typed(&mut a, "2");
        assert_eq!(
            press(&mut a, ct::KeyCode::Enter, ct::KeyModifiers::NONE),
            [Out::Send(ClientMsg::Action(Act::RenameSession {
                name: "main2".into()
            }))]
        );
        assert_eq!(
            a.on_server(ServerMsg::ActionResult(Ok(()))),
            [Out::Send(ClientMsg::Request(Request::ListSessions))]
        );
    }

    #[test]
    fn the_picker_is_a_list_dialog_with_the_current_session_marked() {
        let mut a = filled();
        open(&mut a);
        let buf = buffer(&a);
        // Four sessions: the header's three rows, the list, a blank row and the band.
        let layout = a.picker_layout().unwrap();
        assert_eq!(layout.frame.rect, Rect::new(X, 7, 88, 11));
        assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 16), "Search sessions ");
        assert_eq!(text(&buf, HEADER, RIGHT - 3, RIGHT), "esc");
        // One row per session: its name, and at the right its spaces and terminals.
        assert_eq!(text(&buf, LIST, X, TEXT_X + 5), "┃ ● main ");
        assert_eq!(
            text(&buf, LIST, RIGHT - 22, RIGHT),
            "3 spaces · 7 terminals"
        );
        assert_eq!(text(&buf, LIST + 1, X, TEXT_X + 5), "    work ");
        assert_eq!(
            text(&buf, LIST + 1, RIGHT - 22, RIGHT),
            " 1 space · 2 terminals"
        );
        assert_eq!(text(&buf, LIST + 2, X, TEXT_X + 9), "    Workshop ");
        assert_eq!(
            text(&buf, LIST + 3, RIGHT - 21, RIGHT),
            " 1 space · 1 terminal"
        );
        // The attached session's mark is in accent; the selected row is the lighter one.
        assert_eq!(buf[(TEXT_X - 2, LIST)].fg, a.surface().accent());
        assert_eq!(buf[(TEXT_X, LIST)].bg, SELECT);
        assert_eq!(buf[(TEXT_X, LIST + 1)].bg, PANEL);
        assert_eq!(buf[(RIGHT - 1, LIST)].fg, MUTED);
        // The band: `switch` at the left, the others at the right.
        let band = layout.frame.band().unwrap().y + 1;
        assert_eq!(text(&buf, band, TEXT_X, TEXT_X + 13), "switch enter ");
        assert_eq!(
            text(&buf, band, RIGHT - 41, RIGHT),
            " new ctrl+o   rename ctrl+r   kill ctrl+x"
        );
        assert_eq!(buf[(TEXT_X, band)].bg, ELEMENT);
        // The screen behind is darkened, and the terminal's cursor is hidden.
        assert_eq!(buf[(0, 0)].bg, Color::Rgb(0x0c, 0x0c, 0x13));
        assert!(a.overlay_open());
        // A filter shows in the search field, and narrows the list and the dialog.
        typed(&mut a, "wo");
        let buf = buffer(&a);
        assert_eq!(text(&buf, HEADER, TEXT_X, TEXT_X + 4), "wo  ");
        assert!(
            buf[(TEXT_X + 2, HEADER)]
                .modifier
                .contains(Modifier::REVERSED)
        );
        assert_eq!(a.picker_layout().unwrap().frame.rect.height, 9);
        assert_eq!(text(&buf, LIST, X, TEXT_X + 5), "┃   work ");
    }

    #[test]
    fn an_empty_list_says_so_and_a_list_not_yet_here_is_loading() {
        let mut a = filled();
        a.open_picker();
        assert_eq!(text(&buffer(&a), LIST, TEXT_X, TEXT_X + 9), "loading… ");
        a.on_server(ServerMsg::Response(Response::Sessions(sessions())));
        typed(&mut a, "zzz");
        let buf = buffer(&a);
        assert_eq!(text(&buf, LIST, X, TEXT_X + 12), "    No sessions ");
        assert_eq!(buf[(TEXT_X, LIST)].fg, MUTED);
        assert_eq!(a.picker_layout().unwrap().frame.rect.height, 8);
        // Nothing is selected: `Enter` and a click on the line do nothing.
        assert!(press(&mut a, ct::KeyCode::Enter, ct::KeyModifiers::NONE).is_empty());
        assert!(click(&mut a, TEXT_X, LIST).is_empty());
        assert!(a.picker.is_some());
    }

    #[test]
    fn a_click_on_a_session_switches_to_it_and_the_pointer_selects() {
        let mut a = filled();
        open(&mut a);
        mouse(&mut a, ct::MouseEventKind::Moved, TEXT_X + 30, LIST + 2);
        assert_eq!(sel(&a), 2);
        assert!(a.picker.is_some());
        // Anywhere on the row, its first and last columns too.
        assert_eq!(
            click(&mut a, END - 1, LIST + 1),
            [Out::Switch("work".into())]
        );
        assert!(a.picker.is_none());
        assert!(!a.swallow_release, "the release went nowhere");
        // A click on the attached session closes the picker, as `Enter` on it does.
        open(&mut a);
        assert!(click(&mut a, X, LIST).is_empty());
        assert!(a.picker.is_none());
        // The blank row under the list and the header do nothing.
        open(&mut a);
        assert!(click(&mut a, TEXT_X, LIST + 4).is_empty());
        assert!(click(&mut a, TEXT_X, HEADER).is_empty());
        assert!(a.picker.is_some());
    }

    #[test]
    fn a_click_on_esc_and_a_press_outside_close_the_picker_and_go_no_further() {
        let mut a = filled();
        open(&mut a);
        assert!(click(&mut a, RIGHT - 2, HEADER).is_empty());
        assert!(a.picker.is_none());
        open(&mut a);
        // A press on the terminal behind reaches no program and keeps the focus.
        let focused = a.mirror.focused_id();
        assert!(click(&mut a, 2, 2).is_empty());
        assert!(a.picker.is_none());
        assert_eq!(a.mirror.focused_id(), focused);
        assert!(!a.swallow_release);
        // The wheel and the pointer over the dialog never reach what is under it.
        open(&mut a);
        for kind in [
            ct::MouseEventKind::ScrollDown,
            ct::MouseEventKind::ScrollUp,
            ct::MouseEventKind::Moved,
        ] {
            assert!(mouse(&mut a, kind, TEXT_X, LIST).is_empty());
            assert!(mouse(&mut a, kind, 2, 2).is_empty());
        }
        assert!(a.picker.is_some());
    }

    #[test]
    fn a_click_on_an_action_of_the_band_does_what_its_key_does() {
        let mut a = filled().with_dirs("/work".into(), None);
        open(&mut a);
        let band = a.picker_layout().unwrap().frame.band().unwrap().y + 1;
        press(&mut a, ct::KeyCode::Down, ct::KeyModifiers::NONE);
        // `kill ctrl+x` ends at the text's right edge, `rename ctrl+r` three columns before.
        click(&mut a, RIGHT - 1, band);
        let Some(Modal::Confirm(c)) = &a.modal else {
            panic!("no confirmation")
        };
        assert_eq!(c.question, "Kill session \"work\" and its 2 terminals?");
        // The confirmation is over the picker: a press outside it, on a row of the picker,
        // closes the confirmation and does not reach the picker.
        assert!(click(&mut a, TEXT_X, LIST).is_empty());
        assert!(a.modal.is_none() && a.picker.is_some());
        assert_eq!(sel(&a), 1);
        click(&mut a, RIGHT - 16, band);
        let Some(Modal::Prompt(p)) = &a.modal else {
            panic!("no prompt")
        };
        assert_eq!(
            (p.title(), p.editor.text()),
            ("Rename session", "work".into())
        );
        press(&mut a, ct::KeyCode::Esc, ct::KeyModifiers::NONE);
        // `new ctrl+o` with an empty filter asks for a name.
        click(&mut a, RIGHT - 31, band);
        assert!(matches!(&a.modal, Some(Modal::Prompt(p)) if p.title() == "New session"));
        press(&mut a, ct::KeyCode::Esc, ct::KeyModifiers::NONE);
        // `switch enter`, at the left.
        assert_eq!(click(&mut a, TEXT_X, band), [Out::Switch("work".into())]);
        // The pointer on an action lights it.
        open(&mut a);
        mouse(&mut a, ct::MouseEventKind::Moved, TEXT_X, band);
        let buf = buffer(&a);
        assert_eq!(buf[(TEXT_X, band)].bg, SELECT);
        assert_eq!(buf[(TEXT_X + 20, band)].bg, ELEMENT);
    }

    #[test]
    fn under_a_confirmation_the_band_has_no_hover() {
        let mut a = filled();
        open(&mut a);
        let band = a.picker_layout().unwrap().frame.band().unwrap().y + 1;
        ctrl(&mut a, 'x');
        assert!(matches!(a.modal, Some(Modal::Confirm(_))));
        // The pointer on `rename ctrl+r`, under the confirmation's rows.
        let rename = RIGHT - 16;
        let confirm = a.shown_dialog().unwrap().frame.rect;
        assert!(band >= confirm.bottom(), "{confirm:?}");
        mouse(&mut a, ct::MouseEventKind::Moved, rename, band);
        assert_eq!(a.pointer, Some((rename, band)));
        let buf = buffer(&a);
        // The band is darkened with the rest, and the action has the band's shade.
        assert_ne!(buf[(rename, band)].bg, ELEMENT);
        assert_eq!(buf[(rename, band)].bg, buf[(TEXT_X + 20, band)].bg);
        // Once the confirmation is gone the picker is the topmost again, and it lights up.
        press(&mut a, ct::KeyCode::Esc, ct::KeyModifiers::NONE);
        mouse(&mut a, ct::MouseEventKind::Moved, rename, band);
        assert_eq!(buffer(&a)[(rename, band)].bg, SELECT);
    }

    fn many(a: &mut App, count: u64) {
        a.open_picker();
        let list: Vec<SessionSummary> = (0..count)
            .map(|i| summary(&format!("s{i:02}"), 1, 1, 0, 100 - i))
            .collect();
        a.on_server(ServerMsg::Response(Response::Sessions(list)));
    }

    #[test]
    fn a_long_list_scrolls_to_keep_the_selection_in_sight_and_the_wheel_scrolls_it() {
        // 20 rows: 6 lines, the dialog centred from row 4.
        let mut a = App::new(&no_sidebar(), (100, 20), &[]);
        a.on_server(ServerMsg::SessionView(view(None)));
        many(&mut a, 20);
        let layout = a.picker_layout().unwrap();
        assert_eq!(layout.frame.rect, Rect::new(X, 4, 88, 13));
        assert_eq!(layout.shown(), 6);
        let list = layout.list().y;
        for _ in 0..12 {
            press(&mut a, ct::KeyCode::Down, ct::KeyModifiers::NONE);
        }
        let buf = buffer(&a);
        assert_eq!(text(&buf, list, TEXT_X, TEXT_X + 4), "s07 ");
        assert_eq!(text(&buf, list + 5, TEXT_X, TEXT_X + 4), "s12 ");
        assert!(
            buf[(TEXT_X, list + 5)]
                .modifier
                .contains(Modifier::REVERSED)
        );
        // A page is those 6 lines.
        press(&mut a, ct::KeyCode::PageUp, ct::KeyModifiers::NONE);
        assert_eq!(sel(&a), 6);
        assert_eq!(text(&buffer(&a), list, TEXT_X, TEXT_X + 4), "s06 ");
        // The wheel scrolls three lines a notch and leaves the selection where it is.
        mouse(&mut a, ct::MouseEventKind::ScrollDown, TEXT_X, list);
        assert_eq!(text(&buffer(&a), list, TEXT_X, TEXT_X + 4), "s09 ");
        assert_eq!(sel(&a), 6);
        for _ in 0..10 {
            mouse(&mut a, ct::MouseEventKind::ScrollDown, TEXT_X, list);
        }
        assert_eq!(text(&buffer(&a), list + 5, TEXT_X, TEXT_X + 4), "s19 ");
        // A click acts on the row under the pointer, scrolled or not.
        assert_eq!(click(&mut a, TEXT_X, list + 5), [Out::Switch("s19".into())]);
        // The wheel outside the list does nothing.
        many(&mut a, 20);
        mouse(&mut a, ct::MouseEventKind::ScrollDown, TEXT_X, list - 2);
        mouse(&mut a, ct::MouseEventKind::ScrollDown, 0, 0);
        assert_eq!(a.picker.as_ref().unwrap().cursor.offset, 0);
        // A list that shrinks under a scrolled view comes back into it.
        for _ in 0..3 {
            mouse(&mut a, ct::MouseEventKind::ScrollDown, TEXT_X, list);
        }
        a.on_server(ServerMsg::Response(Response::Sessions(sessions())));
        assert_eq!(a.picker.as_ref().unwrap().cursor.offset, 0);
    }

    #[test]
    fn the_bordered_look_draws_the_picker_with_a_border_and_the_reversed_band() {
        let mut a = app();
        open(&mut a);
        let buf = buffer(&a);
        assert_eq!(buf[(X, 7)].symbol(), "╭");
        assert_eq!(text(&buf, LIST, X, TEXT_X + 5), "│ ● main ");
        assert!(buf[(TEXT_X, LIST)].modifier.contains(Modifier::REVERSED));
        assert!(!buf[(X, LIST)].modifier.contains(Modifier::REVERSED));
        assert!(
            !buf[(TEXT_X, LIST + 1)]
                .modifier
                .contains(Modifier::REVERSED)
        );
        // No darkening: the screen behind keeps the default background.
        assert_eq!(buf[(0, 0)].bg, Color::Reset);
        // The same cells take the mouse.
        assert_eq!(
            click(&mut a, TEXT_X, LIST + 1),
            [Out::Switch("work".into())]
        );
    }

    #[test]
    fn a_window_too_small_for_the_dialog_draws_nothing_and_the_keys_still_work() {
        let mut a = App::new(&no_sidebar(), (40, 6), &[]);
        a.on_server(ServerMsg::SessionView(view(None)));
        a.open_picker();
        a.on_server(ServerMsg::Response(Response::Sessions(sessions())));
        assert_eq!(a.picker_layout(), None);
        let joined = render(&a).join("\n");
        assert!(
            !joined.contains("main") && !joined.contains("switch"),
            "{joined}"
        );
        // The pointer does nothing; the keys do what they do.
        assert!(click(&mut a, 5, 3).is_empty());
        assert!(a.picker.is_some());
        press(&mut a, ct::KeyCode::Down, ct::KeyModifiers::NONE);
        assert_eq!(
            press(&mut a, ct::KeyCode::Enter, ct::KeyModifiers::NONE),
            [Out::Switch("work".into())]
        );
        // Seven rows are enough: the header, one line and the band.
        let mut a = App::new(&no_sidebar(), (40, 7), &[]);
        a.on_server(ServerMsg::SessionView(view(None)));
        a.open_picker();
        a.on_server(ServerMsg::Response(Response::Sessions(sessions())));
        let rows = render(&a);
        assert!(rows[1].contains("Search sessions") && rows[1].contains("esc"));
        assert!(rows[3].contains("● main"), "{rows:#?}");
        assert!(rows[5].contains("switch enter"), "{rows:#?}");
    }

    #[test]
    fn keys_typed_before_the_list_arrives_are_replayed_on_it() {
        let mut a = app();
        a.open_picker();
        assert!(ctrl(&mut a, 'x').is_empty());
        assert!(a.modal.is_none());
        a.on_server(ServerMsg::Response(Response::Sessions(sessions())));
        let Some(Modal::Confirm(c)) = &a.modal else {
            panic!("no confirmation")
        };
        assert!(c.question.starts_with("Kill session \"main\""));
        // Escape does not wait.
        let mut a = app();
        a.open_picker();
        press(&mut a, ct::KeyCode::Esc, ct::KeyModifiers::NONE);
        assert!(a.picker.is_none());
    }

    #[test]
    fn filter_text_typed_while_loading_shows_at_once_and_keeps_its_order_with_actions() {
        let mut a = app();
        a.open_picker();
        typed(&mut a, "wor");
        assert_eq!(a.picker.as_ref().unwrap().filter.text(), "wor");
        // `m`, `^x`, `y`: the filter gets `m`, then the kill is asked of the first match
        // and `y` answers it instead of going into the filter.
        typed(&mut a, "k");
        ctrl(&mut a, 'x');
        let out_y = typed_y(&mut a);
        assert!(out_y.is_empty());
        assert_eq!(a.picker.as_ref().unwrap().filter.text(), "work");
        let out = a.on_server(ServerMsg::Response(Response::Sessions(sessions())));
        assert_eq!(
            out,
            [Out::Send(ClientMsg::Request(Request::KillSession {
                name: "work".into()
            }))]
        );
        assert!(a.modal.is_none());
        assert_eq!(a.picker.as_ref().unwrap().filter.text(), "work");
    }

    #[test]
    fn an_agent_session_listing_never_takes_the_place_of_a_pending_request() {
        let mut a = app();
        a.open_picker();
        // The listing of another request arrives before the picker's own answer.
        a.on_server(ServerMsg::Response(Response::AgentSessions {
            kind: deck_core::agents::AgentKind::OpenCode,
            sessions: Vec::new(),
            error: Some("timed out".into()),
        }));
        assert_eq!(a.requests.len(), 1, "the picker's request is still pending");
        assert!(!a.flash_error());
        a.on_server(ServerMsg::Response(Response::Sessions(sessions())));
        assert!(a.requests.is_empty());
        assert_eq!(a.picker.as_ref().unwrap().visible().len(), 4);
    }

    #[test]
    fn a_failed_list_request_does_not_leave_the_picker_waiting() {
        let mut a = app();
        a.open_picker();
        ctrl(&mut a, 'x');
        a.on_server(ServerMsg::Response(Response::Error("no list".into())));
        assert!(a.modal.is_none() && a.flash_error());
        typed(&mut a, "w");
        assert_eq!(a.picker.as_ref().unwrap().filter.text(), "w");
    }

    #[test]
    fn switching_forgets_what_belongs_to_the_old_session() {
        let mut a = app();
        open(&mut a);
        a.reset_session();
        assert!(a.picker.is_none() && a.mirror.view().is_none());
        assert!(a.pending.is_empty() && a.requests.is_empty());
    }
}
