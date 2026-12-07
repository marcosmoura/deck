//! The command palette, `prefix ?` (the `help` action): a list dialog of the list kit
//! ([`crate::list`]) with a search field, every bindable action in its group with its keys at
//! the right, and scroll mode's fixed keys. `Enter` or a click runs the selected action as its
//! key after the prefix would.

use std::time::Instant;

use deck_core::config::HelpGroup;
use deck_core::keys::{KeyCode, KeyEvent};
use ratatui::buffer::Buffer;
use ratatui::crossterm::event as ct;

use crate::app::{App, Out};
use crate::dialog::Width;
use crate::input::{Action, Bindings, Command};
use crate::list::{self, Cursor, Gesture, Header, Heading, Items, Layout, Row, View};
use crate::modal::Editor;

/// What the search field shows while the filter is empty.
const PLACEHOLDER: &str = "Search commands";
/// The line of a list no command matches.
const EMPTY: &str = "No commands";
/// The first group, shown while the filter is empty.
const SUGGESTED: &str = "Suggested";
/// The actions of [`SUGGESTED`], in order; each is in its own group too.
const SUGGESTED_ACTIONS: [Action; 3] = [Action::NewMenu, Action::Sessions, Action::Restore];
/// The last group: scroll mode's fixed keys.
const SCROLL_MODE: &str = "Scroll mode";

/// The open palette.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Palette {
    pub filter: Editor,
    /// The selected row, among the rows that run an action, and the list's scroll.
    pub cursor: Cursor,
}

/// The palette's list, and the action of each of its rows in order.
pub(crate) struct Listing {
    pub items: Items,
    pub actions: Vec<Action>,
}

/// Whether every word of the query is in `text` or `keys`, ignoring case. `keys` is the key
/// text without the prefix, which every bound action shares.
fn matches(words: &[String], text: &str, keys: &str) -> bool {
    let (text, keys) = (text.to_lowercase(), keys.to_lowercase());
    words
        .iter()
        .all(|word| text.contains(word.as_str()) || keys.contains(word.as_str()))
}

/// The lines of the palette's list with no filter, which places the dialog.
fn listing_len(bindings: &Bindings) -> usize {
    listing(bindings, "").items.len()
}

/// The palette's list for `query`: `Suggested` while the query is empty, the groups of the
/// help in their order with the commands that match, then `Scroll mode`'s fixed keys that
/// match. A group with nothing that matches is left out; with nothing at all the list is the
/// line `No commands`.
pub(crate) fn listing(bindings: &Bindings, query: &str) -> Listing {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let commands = bindings.commands();
    let mut items = Items::default();
    let mut actions = Vec::new();
    let mut group = |name: &str, rows: Vec<&Command>| {
        if rows.is_empty() {
            return;
        }
        items.heading(Heading {
            name: name.to_string(),
            ..Heading::default()
        });
        for command in rows {
            let row = Row {
                label: command.text.clone(),
                detail: command.keys.clone(),
                ..Row::default()
            };
            match command.action {
                Some(action) => {
                    items.row(row);
                    actions.push(action);
                }
                None => items.fixed(row),
            }
        }
    };
    if words.is_empty() {
        let suggested = SUGGESTED_ACTIONS
            .iter()
            .filter_map(|a| commands.iter().find(|c| c.action == Some(*a)))
            .collect();
        group(SUGGESTED, suggested);
    }
    for help_group in HelpGroup::ALL {
        let rows = commands
            .iter()
            .filter(|c| c.group == help_group && matches(&words, &c.text, &c.key))
            .collect();
        group(help_group.title(), rows);
    }
    let fixed: Vec<&(&str, &str)> = bindings
        .scroll_keys()
        .iter()
        .filter(|(keys, text)| matches(&words, text, keys))
        .collect();
    if !fixed.is_empty() {
        items.heading(Heading {
            name: SCROLL_MODE.to_string(),
            ..Heading::default()
        });
        for (keys, text) in fixed {
            items.fixed(Row {
                label: (*text).to_string(),
                detail: (*keys).to_string(),
                ..Row::default()
            });
        }
    }
    Listing {
        items: items.or_empty(EMPTY),
        actions,
    }
}

impl App {
    /// Opens the palette, its filter empty and its first row selected.
    pub(crate) fn open_palette(&mut self) {
        self.palette = Some(Palette::default());
        self.hover = None;
        self.dirty = true;
    }

    /// The palette's list for its filter.
    pub(crate) fn palette_listing(&self) -> Option<Listing> {
        let palette = self.palette.as_ref()?;
        Some(listing(&self.bindings, &palette.filter.text()))
    }

    /// The palette as it is on screen, for the draw and the mouse: a `medium` list dialog
    /// with no band. `None` when it is closed, and in a window too small for it, where
    /// nothing of it is drawn and only its keys work.
    pub(crate) fn palette_layout(&self) -> Option<Layout> {
        let listing = self.palette_listing()?;
        let natural = listing_len(&self.bindings);
        Layout::scrolling(self.size, Width::Medium, listing.items.len(), natural)
    }

    /// Scrolls the palette's list to its selection, after the selection, the list or the
    /// window changed.
    pub(crate) fn palette_fit(&mut self) {
        let (Some(listing), shown) = (
            self.palette_listing(),
            self.palette_layout().map_or(1, |l| l.shown()),
        ) else {
            return;
        };
        if let Some(palette) = &mut self.palette {
            palette.cursor.fit(&listing.items, shown);
        }
    }

    /// Closes the palette and runs `action` as its key after the prefix would.
    fn palette_run(&mut self, action: Action, now: Instant) -> Vec<Out> {
        self.palette = None;
        self.dirty = true;
        self.hover = None;
        self.run_bound(action, now)
    }

    /// Text pasted while the palette is open: it goes into the filter.
    pub(crate) fn palette_paste(&mut self, text: &str) {
        if let Some(palette) = &mut self.palette {
            palette.filter.insert_str(text);
            palette.cursor = Cursor::default();
        }
        self.palette_fit();
    }

    /// A key while the palette is open; it never goes anywhere else, the prefix included.
    /// `Up`, `Down`, `Ctrl+p`, `Ctrl+n`, `PageUp`, `PageDown`, `Home` and `End` move the
    /// selection over the rows that run an action; `Enter` runs the selected one; `Esc`
    /// clears the filter, then closes; every other key edits the filter.
    pub(crate) fn palette_key(&mut self, key: KeyEvent, now: Instant) -> Vec<Out> {
        let page = self.palette_layout().map_or(1, |l| l.shown());
        let Some(listing) = self.palette_listing() else {
            return Vec::new();
        };
        let Some(mut palette) = self.palette.take() else {
            return Vec::new();
        };
        let plain = !key.mods.ctrl && !key.mods.alt;
        let mut moved = false;
        match key.code {
            KeyCode::Esc if plain => {
                if palette.filter.text().is_empty() {
                    self.refresh_hover();
                    return Vec::new();
                }
                palette = Palette::default();
            }
            KeyCode::Enter if plain => {
                let selected = listing.actions.get(palette.cursor.selected).copied();
                if let Some(action) = selected {
                    return self.palette_run(action, now);
                }
            }
            _ => {
                moved = palette.cursor.key(listing.actions.len(), &key, page);
                if !moved {
                    let before = palette.filter.text();
                    palette.filter.on_key(&key);
                    if palette.filter.text() != before {
                        palette.cursor = Cursor::default();
                    }
                }
            }
        }
        let last = listing.actions.len().checked_sub(1);
        self.palette = Some(palette);
        self.palette_fit();
        if moved && last.is_some_and(|last| last == self.palette_selected()) {
            self.palette_to_end(&listing.items, page);
        }
        Vec::new()
    }

    fn palette_selected(&self) -> usize {
        self.palette.as_ref().map_or(0, |p| p.cursor.selected)
    }

    /// Scrolls the list to its end, when that still shows the selection: on the last row
    /// that runs an action, the fixed rows after it (scroll mode's keys) come into view.
    fn palette_to_end(&mut self, items: &Items, shown: usize) {
        let Some(palette) = &mut self.palette else {
            return;
        };
        let mut end = palette.cursor;
        end.offset = items.len().saturating_sub(shown.max(1));
        if end.in_view(items, shown) {
            palette.cursor = end;
        }
    }

    /// The mouse while the palette is open; nothing reaches what is under it. The pointer
    /// on a row selects it, a click on a row runs it, a click on a heading selects its
    /// group's first row, the wheel scrolls the list, a click on `esc` and a press outside
    /// close the palette.
    pub(crate) fn palette_mouse(&mut self, event: ct::MouseEvent, now: Instant) -> Vec<Out> {
        let (Some(layout), Some(listing)) = (self.palette_layout(), self.palette_listing()) else {
            return Vec::new();
        };
        let Some(palette) = self.palette.as_mut() else {
            return Vec::new();
        };
        if matches!(event.kind, ct::MouseEventKind::Down(_)) {
            // The rest of the click is the palette's, even once the palette is gone.
            self.swallow_release = true;
        }
        match layout.gesture(&listing.items, palette.cursor.offset, &[], &event) {
            Gesture::Hover(row) | Gesture::Group(row) if palette.cursor.selected != row => {
                palette.cursor.selected = row;
                self.dirty = true;
            }
            Gesture::Press(row) => {
                if let Some(action) = listing.actions.get(row).copied() {
                    return self.palette_run(action, now);
                }
            }
            Gesture::Close => {
                self.palette = None;
                self.hover = None;
                self.dirty = true;
            }
            Gesture::Scroll(delta) => {
                palette.cursor.scroll(&listing.items, layout.shown(), delta);
                self.dirty = true;
            }
            _ => {}
        }
        Vec::new()
    }
}

/// Draws the palette `layout` (see [`App::palette_layout`]) over what is on screen: the
/// search field, the groups and their rows, and `esc`; `top` when no dialog is over it.
pub(crate) fn draw(buf: &mut Buffer, app: &App, layout: &Layout, top: bool) {
    let (Some(palette), Some(listing)) = (&app.palette, app.palette_listing()) else {
        return;
    };
    let view = View {
        header: Header::Search {
            placeholder: PLACEHOLDER,
            query: &palette.filter,
        },
        items: &listing.items,
        cursor: palette.cursor,
        actions: &[],
        top,
    };
    list::draw(buf, app, layout, &view);
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
