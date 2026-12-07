//! The new-panel dialog: a list dialog of the list kit ([`crate::list`]) that starts a
//! separate panel with a shell or an agent in a space. Every way of asking for a new panel
//! opens it: `prefix s`, `s` in sidebar focus, the sidebar's `New` chip (the collapsed
//! sidebar's `+`) and the `New panel` item of a space's menu.

use std::time::Instant;

use deck_core::action::{Action as Act, PanelLaunch};
use deck_core::agents::AgentKind;
use deck_core::icons::{Icon, IconKind};
use deck_core::keys::{KeyCode, KeyEvent, Modifiers};
use deck_core::model::ProjectId;
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;

use crate::app::{App, Out};
use crate::dialog::Width;
use crate::list::{self, Cursor, Gesture, Header, Items, Layout, Lead, Row, View};

/// The dialog's rows, in order; the digit that chooses one is its position from 1.
pub const ITEMS: [&str; 4] = ["Terminal", "Claude", "OpenCode", "Antigravity"];
/// The icon of each row, in the order of [`ITEMS`].
pub const ICONS: [IconKind; 4] = [
    IconKind::Terminal,
    IconKind::Claude,
    IconKind::OpenCode,
    IconKind::Antigravity,
];
/// The toast when there is no space to start a panel in.
pub(crate) const NO_SPACE: &str = "no space";

/// The open dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewMenu {
    pub project: ProjectId,
    /// The space's name when the dialog opened, for the title and the closing message.
    pub name: String,
    /// The selected row.
    pub cursor: Cursor,
}

/// What a row sends for `project`.
pub fn item_action(project: ProjectId, index: usize) -> Option<Act> {
    let agent = |kind| Act::NewPanelWith {
        project,
        launch: PanelLaunch::Agent(kind),
    };
    match index {
        0 => Some(Act::NewPanel {
            project,
            name: None,
        }),
        1 => Some(agent(AgentKind::Claude)),
        2 => Some(agent(AgentKind::OpenCode)),
        3 => Some(agent(AgentKind::Antigravity)),
        _ => None,
    }
}

/// The list: one row per item, its icon, its name and its digit at the right.
fn items() -> Items {
    let mut items = Items::default();
    for (i, (label, kind)) in ITEMS.iter().zip(ICONS).enumerate() {
        items.row(Row {
            lead: Lead::Icon(Icon::Kind(kind)),
            label: (*label).to_string(),
            detail: (i + 1).to_string(),
            ..Row::default()
        });
    }
    items
}

/// The dialog's title for a space.
fn title(name: &str) -> String {
    format!("New panel in {name}")
}

impl App {
    /// Opens the dialog for a space; the toast `no space` without one.
    pub(crate) fn open_new_menu(&mut self, project: Option<ProjectId>, now: Instant) {
        let Some(p) = project.and_then(|id| self.mirror.find_project(id)) else {
            self.set_flash(NO_SPACE.into(), now, false);
            return;
        };
        self.menu = Some(NewMenu {
            project: p.id,
            name: p.name.clone(),
            cursor: Cursor::default(),
        });
        self.hover = None;
        self.dirty = true;
    }

    fn close_menu(&mut self) {
        if self.menu.take().is_some() {
            self.dirty = true;
        }
    }

    /// The dialog as it is on screen, for the draw and the mouse; `None` when it is closed,
    /// and in a window too small for it, where nothing of it is drawn and only its keys work.
    pub(crate) fn menu_layout(&self) -> Option<Layout> {
        self.menu.as_ref()?;
        let rows = u16::try_from(ITEMS.len()).unwrap_or(u16::MAX);
        Layout::fixed(self.size, Width::Medium, rows)
    }

    fn menu_choose(&mut self, index: usize) -> Vec<Out> {
        let Some(menu) = self.menu.take() else {
            return Vec::new();
        };
        self.dirty = true;
        let Some(action) = item_action(menu.project, index) else {
            return Vec::new();
        };
        let mut outs = vec![self.act(action, None)];
        // The keyboard leaves the sidebar once the daemon accepted the launch.
        self.launch_result = Some(self.pending.len().saturating_sub(1));
        // The new panel must be seen: a folded space unfolds.
        if self
            .mirror
            .find_project(menu.project)
            .is_some_and(|p| p.collapsed)
        {
            outs.push(self.act(
                Act::SetProjectCollapsed {
                    project: menu.project,
                    collapsed: false,
                },
                None,
            ));
        }
        outs
    }

    /// A key while the dialog is open; it never goes anywhere else. `Up`/`k`, `Down`/`j` and
    /// `Ctrl+p`/`Ctrl+n` move around the ends, `Enter` chooses the selected row and `1` to
    /// `4` that row, `Esc` and `q` close.
    pub(crate) fn menu_key(&mut self, key: KeyEvent) -> Vec<Out> {
        let Some(menu) = self.menu.as_mut() else {
            return Vec::new();
        };
        let (ctrl, alt) = (key.mods.ctrl, key.mods.alt);
        if alt {
            return Vec::new();
        }
        let plain = |code| Some(KeyEvent::new(code, Modifiers::NONE));
        let moved = match key.code {
            KeyCode::Char('k') if !ctrl => plain(KeyCode::Up),
            KeyCode::Char('j') if !ctrl => plain(KeyCode::Down),
            KeyCode::Up | KeyCode::Down => Some(key),
            KeyCode::Char('p' | 'n') if ctrl => Some(key),
            _ => None,
        };
        if let Some(moved) = moved {
            menu.cursor.key(ITEMS.len(), &moved, 1);
            return Vec::new();
        }
        match key.code {
            KeyCode::Enter => {
                let index = menu.cursor.selected;
                return self.menu_choose(index);
            }
            KeyCode::Char(c @ '1'..='4') if !ctrl => {
                let index = usize::from(c as u8 - b'1');
                return self.menu_choose(index);
            }
            KeyCode::Esc | KeyCode::Char('q') if !ctrl => {
                self.close_menu();
                self.refresh_hover();
            }
            _ => {}
        }
        Vec::new()
    }

    /// The mouse while the dialog is open; nothing reaches what is under it. The pointer on a
    /// row selects it, a click on a row chooses it, a click on `esc` and a press outside close
    /// the dialog.
    pub(crate) fn menu_mouse(&mut self, event: ct::MouseEvent) -> Vec<Out> {
        let (Some(layout), Some(menu)) = (self.menu_layout(), self.menu.as_mut()) else {
            return Vec::new();
        };
        if matches!(event.kind, ct::MouseEventKind::Down(_)) {
            // The rest of the click is the dialog's, even once the dialog is gone.
            self.swallow_release = true;
        }
        match layout.gesture(&items(), 0, &[], &event) {
            Gesture::Hover(row) if menu.cursor.selected != row => {
                menu.cursor.selected = row;
                self.dirty = true;
            }
            Gesture::Press(row) => return self.menu_choose(row),
            Gesture::Close => {
                self.close_menu();
                self.hover = None;
            }
            _ => {}
        }
        Vec::new()
    }

    /// Closes the dialog with a message when its space is gone.
    pub(crate) fn check_menu_target(&mut self, now: Instant) {
        let Some(menu) = &self.menu else { return };
        if self.mirror.find_project(menu.project).is_some() {
            return;
        }
        let text = format!("space \"{}\" was closed", menu.name);
        self.menu = None;
        self.set_flash(text, now, false);
    }
}

/// Draws the dialog `layout` (see [`App::menu_layout`]) over what is on screen: the title,
/// the four rows and `esc`; `top` when no dialog is over it.
pub(crate) fn draw(buf: &mut Buffer, app: &App, layout: &Layout, top: bool) {
    let Some(menu) = &app.menu else {
        return;
    };
    let items = items();
    let title = title(&menu.name);
    let view = View {
        header: Header::Title(&title),
        items: &items,
        cursor: menu.cursor,
        actions: &[],
        top,
    };
    list::draw(buf, app, layout, &view);
}
