//! The My Lists tab: the overview, an open list, and the dialog that adds an item to a list.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Rect, Size};
use ratatui::style::{Color, Style};
use ratatui::widgets::{List as Rows, ListState, Paragraph};

use super::{App, Dialog, Input};
use crate::text::Texts;
use crate::widgets::{
    PANEL_MARGIN, clean, cut, draw_dialog, list, list_row, move_selection, panel, select_up_to,
};
use crate::{Action, ItemKey, List};

/// The size of the dialog that adds an item to a list.
const CHOICE_SIZE: Size = Size::new(60, 12);

impl App {
    /// The list that is selected in the overview. It is also the one that is shown when open.
    pub(super) fn selected_list(&self) -> Option<&List> {
        self.library.lists.get(self.lists.selected()?)
    }

    fn selected_list_mut(&mut self) -> Option<&mut List> {
        self.library.lists.get_mut(self.lists.selected()?)
    }

    /// The item that is selected in the open list.
    pub(super) fn selected_item(&self) -> Option<ItemKey> {
        let selected = self.items.as_ref()?.selected()?;
        self.selected_list()?.items.get(selected).cloned()
    }

    /// Handles a key of the My Lists tab while no dialog is open.
    pub(super) fn handle_lists_key(&mut self, code: KeyCode) -> Vec<Action> {
        if self.items.is_some() {
            return self.handle_items_key(code);
        }
        let name = self.selected_list().map(|list| list.name.clone());
        match (code, name) {
            (KeyCode::Char('a'), _) => {
                self.dialog = Some(Dialog::Input(Input::NewList, String::new()));
            }
            (KeyCode::Char('e'), Some(name)) => {
                self.dialog = Some(Dialog::Input(Input::RenameList, name));
            }
            (KeyCode::Char('x'), Some(_)) => self.dialog = Some(Dialog::RemoveList),
            (KeyCode::Enter, Some(_)) => {
                self.items = Some(ListState::default().with_selected(Some(0)));
            }
            _ => move_selection(&mut self.lists, self.library.lists.len(), code),
        }
        Vec::new()
    }

    /// Handles a key while a list is open.
    fn handle_items_key(&mut self, code: KeyCode) -> Vec<Action> {
        if code == KeyCode::Esc {
            self.items = None;
            return Vec::new();
        }
        // An empty list has no selected item, and no key to move the selection does anything.
        let Some(item) = self.selected_item() else {
            return Vec::new();
        };
        match code {
            KeyCode::Enter | KeyCode::Char('d' | 'p') => {
                let name = self.selected_list().map(|list| list.name.clone());
                return self.handle_item_key(code, item, name);
            }
            KeyCode::Char('x') => self.dialog = Some(Dialog::RemoveItem),
            KeyCode::Char('J') => return self.move_item(1),
            KeyCode::Char('K') => return self.move_item(-1),
            _ => {
                let count = self.selected_list().map_or(0, |list| list.items.len());
                if let Some(items) = &mut self.items {
                    move_selection(items, count, code);
                }
            }
        }
        Vec::new()
    }

    /// Moves the selected item by `offset` places, unless that is outside the list.
    fn move_item(&mut self, offset: isize) -> Vec<Action> {
        let selected = self.items.as_ref().and_then(ListState::selected);
        let target = selected.and_then(|index| index.checked_add_signed(offset));
        let (Some(index), Some(target), Some(list)) = (selected, target, self.selected_list_mut())
        else {
            return Vec::new();
        };
        if target >= list.items.len() {
            return Vec::new();
        }
        list.items.swap(index, target);
        self.items = self.items.map(|items| items.with_selected(Some(target)));
        vec![Action::SaveLibrary(self.library.clone())]
    }

    /// Creates an empty list with this name and selects it, unless the name is empty or taken.
    pub(super) fn create_list(&mut self, name: &str) -> Vec<Action> {
        if name.is_empty() {
            return Vec::new();
        }
        if self.library.lists.iter().any(|list| list.name == name) {
            return self.show_error(|texts| (texts.list_exists)(name));
        }
        self.dialog = None;
        self.lists.select(Some(self.library.lists.len()));
        self.library.lists.push(List {
            name: name.to_owned(),
            items: Vec::new(),
        });
        vec![Action::SaveLibrary(self.library.clone())]
    }

    /// Gives the selected list this name, unless it is empty or another list has it.
    pub(super) fn rename_list(&mut self, name: &str) -> Vec<Action> {
        if name.is_empty() {
            return Vec::new();
        }
        let mut lists = self.library.lists.iter().enumerate();
        if lists.any(|(i, list)| list.name == name && Some(i) != self.lists.selected()) {
            return self.show_error(|texts| (texts.list_exists)(name));
        }
        self.dialog = None;
        let Some(list) = self.selected_list_mut() else {
            return Vec::new();
        };
        let old = std::mem::replace(&mut list.name, name.to_owned());
        self.player.list_renamed(&old, Some(name));
        vec![Action::SaveLibrary(self.library.clone())]
    }

    /// Removes the selected list, and the files that only it kept.
    pub(super) fn remove_selected_list(&mut self) -> Vec<Action> {
        let index = self.lists.selected().unwrap_or(0);
        if index >= self.library.lists.len() {
            return Vec::new();
        }
        let list = self.library.lists.remove(index);
        select_up_to(&mut self.lists, index, self.library.lists.len());
        self.player.list_renamed(&list.name, None);
        self.show(&(self.texts.removed)(&list.name));
        self.discard_unlisted()
    }

    /// Removes the selected item from the open list, and its file if only the list kept it.
    pub(super) fn remove_selected_item(&mut self) -> Vec<Action> {
        let Some(item) = self.selected_item() else {
            return Vec::new();
        };
        let Some(list) = self.selected_list_mut() else {
            return Vec::new();
        };
        list.items.retain(|listed| *listed != item);
        let count = list.items.len();
        if let Some(items) = &mut self.items {
            select_up_to(items, items.selected().unwrap_or(0), count);
        }
        self.discard_unlisted()
    }

    /// Discards the items that no list keeps any more, and saves the library.
    fn discard_unlisted(&mut self) -> Vec<Action> {
        let podcasts = self.library.remove_unlisted();
        let tracks = self.library.remove_unlisted_tracks();
        self.discard_all(&podcasts, &tracks)
    }

    /// Asks to which list `item` is added, or says that there is none.
    pub(super) fn choose_list(&mut self, item: ItemKey) -> Vec<Action> {
        if self.library.lists.is_empty() {
            self.show(self.texts.no_lists);
        } else {
            let selection = ListState::default().with_selected(Some(0));
            self.dialog = Some(Dialog::ChooseList { item, selection });
        }
        Vec::new()
    }

    /// Handles a key while the dialog that adds an item to a list is open.
    pub(super) fn handle_choice_key(&mut self, code: KeyCode) -> Vec<Action> {
        let Some(Dialog::ChooseList { item, selection }) = &mut self.dialog else {
            return Vec::new();
        };
        match code {
            KeyCode::Esc => self.dialog = None,
            KeyCode::Enter => {
                let (item, index) = (item.clone(), selection.selected().unwrap_or(0));
                self.dialog = None;
                return self.add_to_list(item, index);
            }
            _ => move_selection(selection, self.library.lists.len(), code),
        }
        Vec::new()
    }

    /// Adds `item` at the end of the list at `index`, unless the list holds it.
    fn add_to_list(&mut self, item: ItemKey, index: usize) -> Vec<Action> {
        let Some(list) = self.library.lists.get_mut(index) else {
            return Vec::new();
        };
        if list.items.contains(&item) {
            let message = (self.texts.already_in)(&list.name);
            self.show(&message);
            return Vec::new();
        }
        list.items.push(item);
        let message = (self.texts.added_to)(&list.name);
        self.show(&message);
        vec![Action::SaveLibrary(self.library.clone())]
    }

    /// Draws the overview or the open list. There must be a list.
    pub(super) fn draw_lists(&mut self, frame: &mut Frame, area: Rect) {
        let text_width = usize::from(area.width - PANEL_MARGIN);
        let accent = self.theme.accent();
        let Some(open) = self.selected_list().filter(|_| self.items.is_some()) else {
            let rows = overview(&self.library.lists, text_width);
            let list = list(self.texts.my_lists, rows, accent);
            frame.render_stateful_widget(list, area, &mut self.lists);
            return;
        };
        let title = cut(&clean(&open.name), text_width);
        if open.items.is_empty() {
            let text = Paragraph::new(self.texts.empty_list);
            frame.render_widget(text.block(panel(&title, accent)), area);
            return;
        }
        let items = open.items.iter().filter_map(|key| self.library.item(key));
        let rows = items.map(|item| {
            let state = self.state_text(&item).unwrap_or_default();
            list_row(item.state.new, &clean(item.title), &state, text_width)
        });
        let list = list(&title, rows.collect(), accent);
        if let Some(items) = &mut self.items {
            frame.render_stateful_widget(list, area, items);
        }
    }
}

/// One row per list, with its name and its number of items.
fn overview(lists: &[List], row_width: usize) -> Vec<String> {
    let row = |list: &List| {
        let count = list.items.len().to_string();
        list_row(false, &clean(&list.name), &count, row_width)
    };
    lists.iter().map(row).collect()
}

/// Draws the dialog that adds an item to one of `lists`.
pub(super) fn draw_choice(
    frame: &mut Frame,
    lists: &[List],
    selection: &mut ListState,
    texts: &Texts,
    accent: Color,
) {
    // The keys are in the last row, below the lists.
    let rows_above = usize::from(CHOICE_SIZE.height - 3);
    let text = "\n".repeat(rows_above) + texts.choose_list_keys;
    let mut area = draw_dialog(frame, CHOICE_SIZE, texts.choose_list, &text, accent);
    area.height -= 1;
    let rows = Rows::new(overview(lists, usize::from(area.width)));
    let rows = rows.highlight_style(Style::new().reversed());
    frame.render_stateful_widget(rows, area, selection);
}
