//! The My Lists tab: the overview, the open list, and adding items to a list.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Rect, Size};
use ratatui::style::Style;
use ratatui::widgets::{List as Rows, ListState, Paragraph};

use super::App;
use super::core::Core;
use super::downloads::item_row;
use super::notice::Notice;
use super::ui::{Dialog, Input, Ui, guided};
use crate::text::Texts;
use crate::widgets::{
    PANEL_MARGIN, clean, cut, draw_dialog, list, list_row, move_selection, panel, select_up_to,
};
use crate::{Action, ItemKey, List, Theme};

/// The size of the dialog that adds an item to a list.
const CHOICE_SIZE: Size = Size::new(60, 12);
/// The rows of the dialog that show lists: all but the borders and the row of the keys.
const CHOICE_ROWS: usize = (CHOICE_SIZE.height - 3) as usize;

impl App {
    /// Handles a key of the My Lists tab while no dialog is open.
    pub(super) fn handle_lists_key(&mut self, code: KeyCode) -> Vec<Action> {
        if self.ui.items.is_some() {
            return self.handle_items_key(code);
        }
        let name = self
            .ui
            .selected_list(&self.core)
            .map(|list| list.name.clone());
        match (code, name) {
            (KeyCode::Char('a'), _) => {
                self.ui.dialog = Some(Dialog::Input(Input::NewList, String::new()));
            }
            (KeyCode::Char('e'), Some(name)) => {
                self.ui.dialog = Some(Dialog::Input(Input::RenameList, name));
            }
            (KeyCode::Char('x'), Some(_)) => self.ui.dialog = Some(Dialog::RemoveList),
            (KeyCode::Enter, Some(_)) => {
                self.ui.items = Some(ListState::default().with_selected(Some(0)));
            }
            _ => {
                let page = self.ui.page(&self.core);
                move_selection(
                    &mut self.ui.lists,
                    self.core.library().lists.len(),
                    page,
                    code,
                );
            }
        }
        Vec::new()
    }

    /// Handles a key while a list is open.
    fn handle_items_key(&mut self, code: KeyCode) -> Vec<Action> {
        if code == KeyCode::Esc {
            self.ui.items = None;
            return Vec::new();
        }
        // An empty list has no selected item, and no key to move the selection does anything.
        let Some(item) = self.ui.selected_item(&self.core) else {
            return Vec::new();
        };
        match code {
            KeyCode::Enter | KeyCode::Char('d' | 'p') => {
                let name = self
                    .ui
                    .selected_list(&self.core)
                    .map(|list| list.name.clone());
                return self.handle_item_key(code, item, name);
            }
            KeyCode::Char('x') => self.ui.dialog = Some(Dialog::RemoveItem),
            KeyCode::Char('J') => self.move_item(1),
            KeyCode::Char('K') => self.move_item(-1),
            _ => {
                let count = self
                    .ui
                    .selected_list(&self.core)
                    .map_or(0, |list| list.items.len());
                let page = self.ui.page(&self.core);
                if let Some(items) = &mut self.ui.items {
                    move_selection(items, count, page, code);
                }
            }
        }
        Vec::new()
    }

    /// Moves the selected item by `offset` places, unless that is outside the list.
    fn move_item(&mut self, offset: isize) {
        let list = self.ui.lists.selected().unwrap_or(0);
        if let Some(items) = &mut self.ui.items
            && let Some(index) = items.selected()
            && let Some(target) = self.core.move_item(list, index, offset)
        {
            items.select(Some(target));
        }
    }

    /// Creates an empty list with this name and selects it, unless the name is empty or taken.
    pub(super) fn create_list(&mut self, name: &str) -> Vec<Action> {
        if name.is_empty() {
            return Vec::new();
        }
        match self.core.create_list(name) {
            Ok(index) => {
                self.ui.dialog = None;
                self.ui.lists.select(Some(index));
                Vec::new()
            }
            Err(actions) => actions,
        }
    }

    /// Gives the selected list this name, unless it is empty or another list has it.
    pub(super) fn rename_list(&mut self, name: &str) -> Vec<Action> {
        if name.is_empty() {
            return Vec::new();
        }
        let index = self.ui.lists.selected().unwrap_or(0);
        match self.core.rename_list(index, name) {
            Ok(()) => {
                self.ui.dialog = None;
                Vec::new()
            }
            Err(actions) => actions,
        }
    }

    /// Removes the selected list, and the files that only it kept.
    pub(super) fn remove_selected_list(&mut self) -> Vec<Action> {
        let index = self.ui.lists.selected().unwrap_or(0);
        let actions = self.core.remove_list(index);
        select_up_to(&mut self.ui.lists, index, self.core.library().lists.len());
        actions
    }

    /// Removes the selected item from the open list, and its file if only the list kept it.
    pub(super) fn remove_selected_item(&mut self) -> Vec<Action> {
        let Some(item) = self.ui.selected_item(&self.core) else {
            return Vec::new();
        };
        let list = self.ui.lists.selected().unwrap_or(0);
        let actions = self.core.remove_from_list(list, &item);
        let count = self.ui.lists_count(&self.core);
        if let Some(items) = &mut self.ui.items {
            select_up_to(items, items.selected().unwrap_or(0), count);
        }
        actions
    }

    /// Asks to which list `item` is added, or says that there is none.
    pub(super) fn choose_list(&mut self, item: ItemKey) -> Vec<Action> {
        if self.core.library().lists.is_empty() {
            self.ui
                .show(&Notice::info(|texts| texts.no_lists.to_owned()));
        } else {
            let selection = ListState::default().with_selected(Some(0));
            self.ui.dialog = Some(Dialog::ChooseList { item, selection });
        }
        Vec::new()
    }

    /// Handles a key while the dialog that adds an item to a list is open.
    pub(super) fn handle_choice_key(&mut self, code: KeyCode) -> Vec<Action> {
        let Some(Dialog::ChooseList { item, selection }) = &mut self.ui.dialog else {
            return Vec::new();
        };
        match code {
            KeyCode::Esc => self.ui.dialog = None,
            KeyCode::Enter => {
                let (item, index) = (item.clone(), selection.selected().unwrap_or(0));
                self.ui.dialog = None;
                self.core.add_to_list(item, index);
            }
            _ => move_selection(
                selection,
                self.core.library().lists.len(),
                CHOICE_ROWS,
                code,
            ),
        }
        Vec::new()
    }
}

impl Ui {
    /// The list that is selected in the overview. It is also the one that is shown when open.
    pub(super) fn selected_list<'a>(&self, core: &'a Core) -> Option<&'a List> {
        core.library().lists.get(self.lists.selected()?)
    }

    /// The item that is selected in the open list.
    pub(super) fn selected_item(&self, core: &Core) -> Option<ItemKey> {
        let selected = self.items.as_ref()?.selected()?;
        self.selected_list(core)?.items.get(selected).cloned()
    }

    /// Draws the overview or the open list. There must be a list.
    pub(super) fn draw_lists(&mut self, core: &Core, frame: &mut Frame, area: Rect) {
        let text_width = usize::from(area.width - PANEL_MARGIN);
        let theme = self.theme;
        let Some(open) = self.selected_list(core).filter(|_| self.items.is_some()) else {
            let rows = overview(&core.library().lists, text_width);
            let list = list(self.texts.my_lists, rows, theme);
            frame.render_stateful_widget(list, area, &mut self.lists);
            return;
        };
        let title = cut(&clean(&open.name), text_width);
        if open.items.is_empty() {
            let text = guided(self.texts.empty_list, self.texts.list_items_guide);
            let text = Paragraph::new(text);
            frame.render_widget(text.block(panel(&title, theme)), area);
            return;
        }
        let items = open.items.iter().filter_map(|key| core.library().item(key));
        let rows = items.map(|item| {
            let state = self.state_text(core, &item).unwrap_or_default();
            item_row(&item, &state, text_width)
        });
        let list = list(&title, rows.collect(), theme);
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
    theme: Theme,
) {
    // The keys are in the last row, below the lists.
    let text = "\n".repeat(CHOICE_ROWS) + texts.choose_list_keys;
    let mut area = draw_dialog(frame, CHOICE_SIZE, texts.choose_list, &text, theme);
    area.height -= 1;
    let rows = Rows::new(overview(lists, usize::from(area.width)));
    let rows = rows.highlight_style(Style::new().reversed());
    frame.render_stateful_widget(rows, area, selection);
}
