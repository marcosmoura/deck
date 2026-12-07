//! Prompts and confirmations: what takes the keyboard before anything
//! else, and the one-line editor of the prompts. A confirmation and a one-line input are
//! dialogs of the kit ([`crate::dialog`]): this module lays them out, draws them and gives
//! them the mouse.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use deck_core::action::{Action as Act, ActionError};
use deck_core::keys::{KeyCode, KeyEvent, KeyEventKind};
use deck_core::model::{PanelId, ProjectId, TerminalId};
use deck_core::protocol::{ClientMsg, Request};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;
use ratatui::layout::Position;

use crate::app::{App, Out};
use crate::dialog::{Frame, Width, wrap};
use crate::draw::truncate;
use crate::picker::Req;

/// How long `Enter` presses nothing after a confirmation opens: the `Enter` that chose
/// `Close` in a menu, held a moment too long or sent twice, must not also confirm it. A
/// terminal without the kitty keyboard protocol sends a held key as presses.
pub(crate) const ENTER_DELAY: Duration = Duration::from_millis(300);
/// The rows of a confirmation or a one-line input around its text: the three above the body,
/// a blank row, the buttons and the last row.
const FIXED_ROWS: u16 = 6;

/// What a prompt or confirmation is about; when it goes away meanwhile the dialog closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Panel(PanelId, String),
    Project(ProjectId, String),
    /// A terminal and its 1-based index in the panel.
    Terminal(TerminalId, usize),
    /// A session, by name; it is not tracked while the dialog is open.
    Session(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptKind {
    RenamePanel(PanelId),
    RenameProject(ProjectId),
    /// `New session:`, from the picker; an empty name lets the daemon choose.
    NewSession,
    /// `Rename session:`; `current` is the attached session, renamed by an action.
    RenameSession {
        from: String,
        current: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub kind: PromptKind,
    pub editor: Editor,
    pub target: Option<Target>,
}

impl Prompt {
    pub fn label(&self) -> &'static str {
        match self.kind {
            PromptKind::RenamePanel(_) => "Rename panel:",
            PromptKind::RenameProject(_) => "Rename space:",
            PromptKind::NewSession => "New session:",
            PromptKind::RenameSession { .. } => "Rename session:",
        }
    }

    /// The dialog's title: the label without its colon.
    pub fn title(&self) -> &'static str {
        self.label().trim_end_matches(':')
    }

    /// The label of the dialog's one button.
    pub fn button(&self) -> &'static str {
        match self.kind {
            PromptKind::NewSession => "Create",
            _ => "Save",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirm {
    pub target: Target,
    pub question: String,
    /// `Cancel` is the active button; the action is when the dialog opens.
    pub cancel: bool,
    /// When it opened: `Enter` presses nothing for [`ENTER_DELAY`] after it. `None` until
    /// the event that opened it is over ([`App::settle_confirm`]), and `Enter` presses
    /// nothing then either.
    pub opened: Option<Instant>,
}

impl Confirm {
    /// A confirmation with its action button active.
    pub fn new(target: Target, question: String) -> Self {
        Self {
            target,
            question,
            cancel: false,
            opened: None,
        }
    }

    /// Whether `Enter` presses the active button at `now`: not right after the dialog
    /// opened.
    fn takes_enter(&self, now: Instant) -> bool {
        self.opened
            .is_some_and(|at| now.saturating_duration_since(at) >= ENTER_DELAY)
    }

    /// The dialog's title.
    pub fn title(&self) -> &'static str {
        match self.target {
            Target::Terminal(..) => "Close terminal",
            Target::Panel(..) => "Close panel",
            Target::Project(..) => "Close space",
            Target::Session(_) => "Kill session",
        }
    }

    /// The label of the button that does what the dialog asks about.
    pub fn action(&self) -> &'static str {
        match self.target {
            Target::Session(_) => "Kill",
            _ => "Close",
        }
    }

    /// The index of the active button among `Cancel` and the action.
    fn active(&self) -> usize {
        usize::from(!self.cancel)
    }
}

/// A confirmation or a one-line input as it is on screen: its frame, the wrapped lines of
/// its text (the question, or the refusal under the field) and its row of buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Shown {
    pub frame: Frame,
    lines: Vec<String>,
    buttons_y: u16,
    labels: Vec<&'static str>,
}

impl Shown {
    /// Whether the dialog has rows of text: a question, or the message under a field.
    pub(crate) fn has_text(&self) -> bool {
        !self.lines.is_empty()
    }

    /// The button that holds the cell `at`, a column and a row.
    fn button_at(&self, at: (u16, u16)) -> Option<usize> {
        self.frame.button_at(self.buttons_y, &self.labels, at)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Modal {
    Prompt(Prompt),
    Confirm(Confirm),
}

/// What to reopen when the daemon refuses the action a prompt submitted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Retry {
    pub prompt: Prompt,
}

/// A one-line text editor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Editor {
    chars: Vec<char>,
    cursor: usize,
}

impl Editor {
    /// An editor with `text`, the cursor at its end.
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        Self {
            cursor: chars.len(),
            chars,
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// The text before the cursor and the text from it on.
    pub fn split(&self) -> (String, String) {
        let (a, b) = self.chars.split_at(self.cursor);
        (a.iter().collect(), b.iter().collect())
    }

    /// Inserts text at the cursor; control characters (newlines among them) are dropped.
    pub fn insert_str(&mut self, text: &str) {
        for c in text.chars().filter(|c| !c.is_control()) {
            self.chars.insert(self.cursor, c);
            self.cursor += 1;
        }
    }

    /// Applies an editing key; false for a key that edits nothing.
    pub fn on_key(&mut self, key: &KeyEvent) -> bool {
        let (ctrl, alt) = (key.mods.ctrl, key.mods.alt);
        match key.code {
            KeyCode::Char('u') if ctrl && !alt => {
                self.chars.clear();
                self.cursor = 0;
            }
            KeyCode::Char('w') if ctrl && !alt => {
                // The word before the cursor, and the blanks between it and the cursor.
                let mut from = self.cursor;
                while from > 0 && self.chars.get(from - 1) == Some(&' ') {
                    from -= 1;
                }
                while from > 0 && self.chars.get(from - 1).is_some_and(|c| *c != ' ') {
                    from -= 1;
                }
                self.chars.drain(from..self.cursor);
                self.cursor = from;
            }
            KeyCode::Char(c) if !ctrl && !alt => self.insert_str(c.encode_utf8(&mut [0; 4])),
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.chars.len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.chars.len(),
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.chars.remove(self.cursor);
            }
            KeyCode::Delete if self.cursor < self.chars.len() => {
                self.chars.remove(self.cursor);
            }
            _ => return false,
        }
        true
    }
}

/// A directory the user typed, made absolute: `~` is the home directory and a relative path
/// is against `cwd`; `.` and `..` are resolved in the text.
pub fn resolve_dir(text: &str, cwd: &Path, home: Option<&Path>) -> PathBuf {
    let text = text.trim();
    let path = if text.is_empty() {
        cwd.to_path_buf()
    } else if let (Some(home), true) = (home, text == "~") {
        home.to_path_buf()
    } else if let (Some(home), Some(rest)) = (home, text.strip_prefix("~/")) {
        home.join(rest)
    } else if Path::new(text).is_absolute() {
        PathBuf::from(text)
    } else {
        cwd.join(text)
    };
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl App {
    pub(crate) fn open_prompt(&mut self, kind: PromptKind, text: &str, target: Option<Target>) {
        self.modal = Some(Modal::Prompt(Prompt {
            kind,
            editor: Editor::new(text),
            target,
        }));
    }

    pub(crate) fn open_rename_panel(&mut self, panel: PanelId) {
        let Some((_, p)) = self.mirror.find_panel(panel) else {
            return;
        };
        let name = p.name.clone();
        self.open_prompt(
            PromptKind::RenamePanel(panel),
            &name,
            Some(Target::Panel(panel, name.clone())),
        );
    }

    pub(crate) fn open_rename_project(&mut self, project: ProjectId) {
        let Some(p) = self.mirror.find_project(project) else {
            return;
        };
        let name = p.name.clone();
        self.open_prompt(
            PromptKind::RenameProject(project),
            &name,
            Some(Target::Project(project, name.clone())),
        );
    }

    pub(crate) fn confirm_close_panel(&mut self, panel: PanelId) {
        let Some((_, p)) = self.mirror.find_panel(panel) else {
            return;
        };
        let question = format!(
            "Close panel \"{}\" and its {}?",
            p.name,
            if p.terminals.len() == 1 {
                "terminal".to_string()
            } else {
                plural(p.terminals.len(), "terminal", "terminals")
            }
        );
        let target = Target::Panel(panel, p.name.clone());
        self.modal = Some(Modal::Confirm(Confirm::new(target, question)));
    }

    /// Asks before closing a terminal; a kept terminal whose process already ended closes at
    /// once.
    pub(crate) fn confirm_close_terminal(
        &mut self,
        terminal: TerminalId,
        now: Instant,
    ) -> Vec<Out> {
        let found = self
            .mirror
            .find_terminal(terminal)
            .map(|(_, index, t)| (terminal, index, t.exit_status.is_some()));
        let Some((focused, index, exited)) = found else {
            self.set_flash("no terminal to close".into(), now, false);
            return Vec::new();
        };
        if exited {
            return vec![self.act(Act::CloseTerminal { terminal: focused }, None)];
        }
        let question = format!("Close terminal {}?", index + 1);
        let target = Target::Terminal(focused, index + 1);
        self.modal = Some(Modal::Confirm(Confirm::new(target, question)));
        Vec::new()
    }

    pub(crate) fn confirm_close_project(&mut self, project: ProjectId) {
        let Some(p) = self.mirror.find_project(project) else {
            return;
        };
        let terminals: usize = p.panels.iter().map(|x| x.terminals.len()).sum();
        let question = format!(
            "Close space \"{}\" and its {}?",
            p.name,
            plural(terminals, "terminal", "terminals")
        );
        let target = Target::Project(project, p.name.clone());
        self.modal = Some(Modal::Confirm(Confirm::new(target, question)));
    }

    /// The open confirmation or one-line input as it is drawn, for the draw and the mouse;
    /// `None` without one, and in a window too small for its frame (under 20 columns or 7
    /// rows), where nothing of it is drawn and only its keys work. Text that wraps to more
    /// rows than the window has for it is cut to those rows, the last one ending in `…`, so
    /// a long question or refusal never makes the dialog too tall to draw.
    pub(crate) fn shown_dialog(&self) -> Option<Shown> {
        let cols = Frame::text_cols(self.size, Width::Medium);
        let (mut lines, above, labels) = match &self.modal {
            Some(Modal::Confirm(c)) => (wrap(&c.question, cols), 0, vec!["Cancel", c.action()]),
            // The refusal of what the prompt sent shows under its field while it is live.
            Some(Modal::Prompt(p)) => {
                let refusal = self.flash().map(|flash| wrap(&flash.text, cols));
                (refusal.unwrap_or_default(), 1, vec![p.button()])
            }
            _ => return None,
        };
        // A question keeps one row at least: a window with no row for it has no dialog.
        let least = usize::from(above == 0);
        let room = usize::from(self.size.1.saturating_sub(FIXED_ROWS + above)).max(least);
        if lines.len() > room {
            lines.truncate(room);
            if let Some(last) = lines.last_mut() {
                *last = truncate(&format!("{last}…"), cols);
            }
        }
        // The body: the text (and the field above it), a blank row and the buttons.
        let text = above + u16::try_from(lines.len()).unwrap_or(u16::MAX);
        let body = text.saturating_add(2);
        let frame = Frame::new(self.size, Width::Medium, body, false)?;
        Some(Shown {
            buttons_y: frame.body_y() + text + 1,
            frame,
            lines,
            labels,
        })
    }

    /// Whether the open one-line input shows the client's live message itself, on the rows
    /// under its field. When it does not (no dialog is drawn, or the window has no row for
    /// it), the message is a toast.
    pub(crate) fn dialog_shows_flash(&self) -> bool {
        matches!(self.modal, Some(Modal::Prompt(_)))
            && self.shown_dialog().is_some_and(|s| s.has_text())
    }

    /// Notes when a confirmation opened, once the event that opened it is over: `Enter`
    /// presses nothing for [`ENTER_DELAY`] from `now`.
    pub(crate) fn settle_confirm(&mut self, now: Instant) {
        if let Some(Modal::Confirm(c)) = &mut self.modal
            && c.opened.is_none()
        {
            c.opened = Some(now);
        }
    }

    /// Presses button `i` of the open confirmation or one-line input.
    fn press_button(&mut self, i: usize) -> Vec<Out> {
        match self.modal.take() {
            Some(Modal::Confirm(_)) if i == 0 => Vec::new(),
            Some(Modal::Confirm(confirm)) => self.confirmed(confirm),
            Some(Modal::Prompt(prompt)) => self.submit(prompt),
            other => {
                self.modal = other;
                Vec::new()
            }
        }
    }

    /// The mouse while a confirmation or a one-line input is open; nothing reaches what is
    /// under it. A press outside the dialog and a click on `esc` close it like `Esc`, a click
    /// on a button presses it at once, and the pointer on a button makes it the active one.
    pub(crate) fn dialog_mouse(&mut self, event: ct::MouseEvent) -> Vec<Out> {
        let Some(shown) = self.shown_dialog() else {
            return Vec::new();
        };
        let at = (event.column, event.row);
        match event.kind {
            ct::MouseEventKind::Moved => {
                if let (Some(i), Some(Modal::Confirm(c))) = (shown.button_at(at), &mut self.modal)
                    && c.active() != i
                {
                    c.cancel = i == 0;
                    self.dirty = true;
                }
                Vec::new()
            }
            ct::MouseEventKind::Down(button) => {
                // The rest of the click is the dialog's, even once the dialog is gone.
                self.swallow_release = true;
                let inside = shown.frame.rect.contains(Position::from(at));
                let left = button == ct::MouseButton::Left;
                // Closing is what `Esc` does to both dialogs: nothing is sent.
                if !inside || (left && shown.frame.esc().contains(Position::from(at))) {
                    self.modal = None;
                    self.dirty = true;
                    return Vec::new();
                }
                let Some(i) = shown.button_at(at).filter(|_| left) else {
                    return Vec::new();
                };
                self.dirty = true;
                self.press_button(i)
            }
            _ => Vec::new(),
        }
    }

    /// Does what an accepted confirmation asked about.
    fn confirmed(&mut self, confirm: Confirm) -> Vec<Out> {
        let action = match confirm.target {
            Target::Panel(panel, _) => Act::ClosePanel { panel },
            Target::Project(project, _) => Act::CloseProject { project },
            Target::Terminal(terminal, _) => Act::CloseTerminal { terminal },
            Target::Session(name) => {
                if self.mirror.session_name() == Some(name.as_str()) {
                    Act::KillSession
                } else {
                    return vec![self.request(Request::KillSession { name }, Req::Kill)];
                }
            }
        };
        vec![self.act(action, None)]
    }

    /// Text pasted into an open prompt.
    pub(crate) fn modal_paste(&mut self, text: &str) {
        if let Some(Modal::Prompt(p)) = &mut self.modal {
            p.editor.insert_str(text);
        }
    }

    /// A key while a dialog is open; it never goes anywhere else. `kind` tells a repeat,
    /// which never presses a button, and `now` is when the key came: `Enter` presses
    /// nothing right after a confirmation opened ([`ENTER_DELAY`]).
    pub(crate) fn modal_key(
        &mut self,
        key: KeyEvent,
        kind: KeyEventKind,
        now: Instant,
    ) -> Vec<Out> {
        let Some(modal) = self.modal.take() else {
            return Vec::new();
        };
        let plain = !key.mods.ctrl && !key.mods.alt;
        let repeat = kind == KeyEventKind::Repeat;
        match modal {
            Modal::Confirm(mut confirm) => {
                // `Left`, `Right`, `Tab` and `Shift+Tab` move the active button.
                let cancel = match key.code {
                    KeyCode::Char('y') if plain => return self.confirmed(confirm),
                    KeyCode::Char('n') | KeyCode::Esc if plain => return Vec::new(),
                    // `Enter` presses the active button, unless it is a repeat or came
                    // right after the dialog opened: then it does nothing.
                    KeyCode::Enter if plain && !repeat && confirm.takes_enter(now) => {
                        return if confirm.cancel {
                            Vec::new()
                        } else {
                            self.confirmed(confirm)
                        };
                    }
                    KeyCode::Enter => confirm.cancel,
                    KeyCode::Left if plain => true,
                    KeyCode::Right if plain => false,
                    KeyCode::Tab if plain => !confirm.cancel,
                    _ => confirm.cancel,
                };
                confirm.cancel = cancel;
                self.modal = Some(Modal::Confirm(confirm));
                Vec::new()
            }
            Modal::Prompt(mut prompt) => match key.code {
                KeyCode::Esc if plain => Vec::new(),
                // A repeat never presses the button: an `Enter` held on one prompt must not
                // save the next one too.
                KeyCode::Enter if repeat => {
                    self.modal = Some(Modal::Prompt(prompt));
                    Vec::new()
                }
                KeyCode::Enter => self.submit(prompt),
                _ => {
                    prompt.editor.on_key(&key);
                    self.modal = Some(Modal::Prompt(prompt));
                    Vec::new()
                }
            },
        }
    }

    fn submit(&mut self, prompt: Prompt) -> Vec<Out> {
        let text = prompt.editor.text();
        match prompt.kind.clone() {
            PromptKind::RenamePanel(panel) => {
                let action = Act::RenamePanel { panel, name: text };
                vec![self.act(action, Some(Retry { prompt }))]
            }
            PromptKind::NewSession => {
                let name = (!text.trim().is_empty()).then(|| text.clone());
                let request = Request::NewSession {
                    name,
                    cwd: self.cwd.clone(),
                };
                let retry = Retry { prompt };
                vec![self.request(request, Req::Create(Some(retry)))]
            }
            PromptKind::RenameSession { from, current } => {
                let retry = Retry { prompt };
                if current {
                    let action = Act::RenameSession { name: text };
                    vec![self.act(action, Some(retry))]
                } else {
                    let request = Request::RenameSession { from, to: text };
                    vec![self.request(request, Req::Rename(retry))]
                }
            }
            PromptKind::RenameProject(project) => {
                let action = Act::RenameProject {
                    project,
                    name: text,
                };
                vec![self.act(action, Some(Retry { prompt }))]
            }
        }
    }

    /// Sends an action; its answer comes back in order, with `retry` to reopen on an error.
    pub(crate) fn act(&mut self, action: Act, retry: Option<Retry>) -> Out {
        self.pending.push_back((retry, false));
        Out::Send(ClientMsg::Action(action))
    }

    /// Like [`App::act`], for an action whose refusal is not shown.
    pub(crate) fn act_silent(&mut self, action: Act) -> Out {
        self.pending.push_back((None, true));
        Out::Send(ClientMsg::Action(action))
    }

    /// The daemon's answer to the oldest action sent.
    pub(crate) fn action_result(
        &mut self,
        result: Result<(), ActionError>,
        now: std::time::Instant,
    ) {
        let (retry, silent) = self.pending.pop_front().unwrap_or((None, false));
        // The daemon's view came before the move's answer: the preview ends with it, and a
        // refused move falls back to the daemon's order.
        self.row_drop = match self.row_drop {
            Some((_, 0)) => {
                self.dirty = true;
                None
            }
            Some((reorder, ahead)) => Some((reorder, ahead - 1)),
            None => None,
        };
        match self.launch_result {
            Some(0) => {
                self.launch_result = None;
                if result.is_ok() {
                    self.sidebar_focus = false;
                }
            }
            Some(n) => self.launch_result = Some(n - 1),
            None => {}
        }
        let Err(error) = result else { return };
        if silent {
            return;
        }
        self.set_flash(error.to_string(), now, true);
        if let (Some(retry), None) = (retry, &self.modal) {
            self.modal = Some(Modal::Prompt(retry.prompt));
        }
    }

    fn has_terminal(&self, id: TerminalId) -> bool {
        self.mirror.view().is_some_and(|v| {
            v.projects
                .iter()
                .flat_map(|p| &p.panels)
                .flat_map(|p| &p.terminals)
                .any(|t| t.id == id)
        })
    }

    /// Closes a dialog whose panel or project is gone, with a flash.
    pub(crate) fn check_modal_target(&mut self, now: std::time::Instant) {
        let target = match &self.modal {
            Some(Modal::Prompt(p)) => p.target.clone(),
            Some(Modal::Confirm(c)) => Some(c.target.clone()),
            _ => None,
        };
        let text = match target {
            Some(Target::Panel(id, name)) if self.mirror.find_panel(id).is_none() => {
                format!("panel \"{name}\" was closed")
            }
            Some(Target::Project(id, name)) if self.mirror.find_project(id).is_none() => {
                format!("space \"{name}\" was closed")
            }
            Some(Target::Terminal(id, index)) if !self.has_terminal(id) => {
                format!("terminal {index} was closed")
            }
            _ => return,
        };
        self.modal = None;
        self.set_flash(text, now, false);
    }
}

/// Draws the confirmation or the one-line input `shown` (see [`App::shown_dialog`]). A
/// confirmation: the title, the question in `muted`, then `Cancel` and the action. A one-line
/// input: the title, the field, the client's live message under it (a refusal in `error`, any
/// other in `warning`), then its button.
pub(crate) fn draw_dialog(buf: &mut Buffer, app: &App, shown: &Shown) {
    let kit = app.dialog_kit();
    let frame = &shown.frame;
    kit.frame(buf, frame);
    let labels = shown.labels.as_slice();
    match &app.modal {
        Some(Modal::Confirm(c)) => {
            kit.header(buf, frame, c.title());
            kit.lines(buf, frame, frame.body_y(), &shown.lines, kit.muted());
            kit.buttons(buf, frame, shown.buttons_y, labels, c.active());
        }
        Some(Modal::Prompt(p)) => {
            kit.header(buf, frame, p.title());
            kit.field(buf, frame, frame.body_y(), &p.editor);
            let refusal = crate::draw::color(if app.flash_error() {
                app.theme.error
            } else {
                app.theme.warning
            });
            kit.lines(buf, frame, frame.body_y() + 1, &shown.lines, refusal);
            kit.buttons(buf, frame, shown.buttons_y, labels, 0);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deck_core::keys::Modifiers;

    fn k(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, Modifiers::NONE)
    }

    fn type_str(e: &mut Editor, s: &str) {
        for c in s.chars() {
            e.on_key(&k(KeyCode::Char(c)));
        }
    }

    #[test]
    fn the_editor_inserts_moves_and_deletes() {
        let mut e = Editor::new("abc");
        assert_eq!(e.split(), ("abc".into(), String::new()));
        e.on_key(&k(KeyCode::Left));
        e.on_key(&k(KeyCode::Char('X')));
        assert_eq!(e.text(), "abXc");
        assert_eq!(e.split(), ("abX".into(), "c".into()));
        e.on_key(&k(KeyCode::Home));
        e.on_key(&k(KeyCode::Delete));
        assert_eq!(e.text(), "bXc");
        e.on_key(&k(KeyCode::Backspace));
        assert_eq!(e.text(), "bXc");
        e.on_key(&k(KeyCode::End));
        e.on_key(&k(KeyCode::Backspace));
        assert_eq!(e.text(), "bX");
        e.on_key(&k(KeyCode::Right));
        e.on_key(&k(KeyCode::Delete));
        assert_eq!(e.text(), "bX");
        type_str(&mut e, "é日");
        assert_eq!(e.text(), "bXé日");
        e.on_key(&k(KeyCode::Left));
        e.on_key(&k(KeyCode::Backspace));
        assert_eq!(e.text(), "bX日");
    }

    #[test]
    fn ctrl_u_clears_and_other_chords_edit_nothing() {
        let mut e = Editor::new("abc");
        assert!(e.on_key(&KeyEvent::new(KeyCode::Char('u'), Modifiers::CTRL)));
        assert_eq!(e.text(), "");
        assert!(!e.on_key(&KeyEvent::new(KeyCode::Char('a'), Modifiers::CTRL)));
        // The prefix, Alt and Space, inserts nothing.
        assert!(!e.on_key(&KeyEvent::new(KeyCode::Char(' '), Modifiers::ALT)));
        assert!(!e.on_key(&k(KeyCode::Up)));
        assert!(!e.on_key(&k(KeyCode::Enter)));
        assert_eq!(e.text(), "");
    }

    #[test]
    fn pasted_text_drops_newlines() {
        let mut e = Editor::new("a");
        e.insert_str("b\nc\r\nd\te");
        assert_eq!(e.text(), "abcde");
    }

    #[test]
    fn directories_resolve_on_the_client() {
        let cwd = Path::new("/work/proj");
        let home = Some(Path::new("/home/me"));
        let r = |t: &str| resolve_dir(t, cwd, home);
        assert_eq!(r("~"), Path::new("/home/me"));
        assert_eq!(r("~/code"), Path::new("/home/me/code"));
        assert_eq!(r("/srv/api/"), Path::new("/srv/api"));
        assert_eq!(r("sub"), Path::new("/work/proj/sub"));
        assert_eq!(r("../other"), Path::new("/work/other"));
        assert_eq!(r("./a/./b"), Path::new("/work/proj/a/b"));
        assert_eq!(r(""), cwd);
        assert_eq!(r("  /x  "), Path::new("/x"));
        assert_eq!(resolve_dir("~", cwd, None), Path::new("/work/proj/~"));
    }
}
