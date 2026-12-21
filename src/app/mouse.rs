//! The mouse (easy-controls FR-10 to FR-14): where the last screen drew what, and what a click or
//! the wheel does there.

use ratatui::crossterm::event::{KeyCode, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};
use ratatui::text::Line;
use ratatui::widgets::ListState;

use super::App;
use super::core::Core;
use super::tab::Tab;
use super::ui::{Ui, is_too_small};
use crate::Action;

/// The areas of the last drawn screen that react to clicks. An empty area reacts to none.
#[derive(Default)]
pub(super) struct Hits {
    /// The label of each tab in row 1, in the order of the tabs.
    pub(super) tabs: Vec<Rect>,
    /// The rows of the content panel, from the first shown item on.
    pub(super) list: Rect,
    /// The progress bar in the player panel, while an item is loaded.
    pub(super) bar: Rect,
}

/// Returns the area of each of `labels` as the tab bar in `area` draws them, with one divider
/// between each two.
pub(super) fn tab_areas(labels: &[Line], area: Rect) -> Vec<Rect> {
    let mut x = area.x;
    let areas = labels.iter().map(|label| {
        let width = u16::try_from(label.width()).unwrap_or(u16::MAX);
        let tab = Rect::new(x, area.y, width, 1).intersection(area);
        x = x.saturating_add(width).saturating_add(1);
        tab
    });
    areas.collect()
}

impl App {
    /// Handles a mouse event. Only a press of the left button and the wheel do something, and
    /// nothing while a dialog is open or the terminal is too small.
    ///
    /// A click is reported as a press and a release; only the press acts, so it acts once.
    pub(super) fn handle_mouse(&mut self, mouse: MouseEvent) -> Vec<Action> {
        // Anywhere on the screen, as terminals paste the selection (url-paste FR-4).
        let middle = mouse.kind == MouseEventKind::Down(MouseButton::Middle);
        if middle && self.ui.is_input_open() && !is_too_small(self.ui.size) {
            return vec![Action::ReadClipboard { primary: true }];
        }
        if self.ui.dialog.is_some() || is_too_small(self.ui.size) {
            return Vec::new();
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.click(Position::new(mouse.column, mouse.row))
            }
            MouseEventKind::ScrollDown => self.handle_tab_key(KeyCode::Down),
            MouseEventKind::ScrollUp => self.handle_tab_key(KeyCode::Up),
            _ => Vec::new(),
        }
    }

    fn click(&mut self, position: Position) -> Vec<Action> {
        let hits = &self.ui.hits;
        let mut tabs = Tab::ALL.into_iter().zip(&hits.tabs);
        if let Some((tab, _)) = tabs.find(|(_, area)| area.contains(position)) {
            self.ui.tab = tab;
            return Vec::new();
        }
        if hits.bar.contains(position) {
            return self.click_bar(position.x);
        }
        if hits.list.contains(position) {
            return self.click_row(usize::from(position.y - hits.list.y));
        }
        Vec::new()
    }

    /// Selects the item in the shown `row` of the current list, counted from 0, or opens it if it
    /// is selected (FR-11).
    fn click_row(&mut self, row: usize) -> Vec<Action> {
        let count = self.ui.current_count(&self.core);
        let list = self.ui.current_list();
        let index = list.offset() + row;
        if index >= count {
            return Vec::new();
        }
        if list.selected() == Some(index) {
            return self.handle_tab_key(KeyCode::Enter);
        }
        list.select(Some(index));
        Vec::new()
    }
}

impl Ui {
    /// The selection of the list that the content panel shows.
    fn current_list(&mut self) -> &mut ListState {
        match self.tab {
            Tab::Podcasts => self.episodes.as_mut().unwrap_or(&mut self.podcasts),
            Tab::Lists => self.items.as_mut().unwrap_or(&mut self.lists),
            Tab::Tracks => &mut self.tracks,
            // The About tab has no list, and nothing asks for one there.
            Tab::Downloads | Tab::About => &mut self.downloads,
        }
    }

    /// The number of items of the list that the content panel shows.
    fn current_count(&self, core: &Core) -> usize {
        match self.tab {
            Tab::Podcasts => self.podcasts_count(core),
            Tab::Lists => self.lists_count(core),
            Tab::Tracks => core.library().tracks.len(),
            Tab::Downloads | Tab::About => core.listed_downloads().len(),
        }
    }

    /// The number of rows of the open episode list, or else of the podcast list.
    fn podcasts_count(&self, core: &Core) -> usize {
        match self.episodes {
            Some(_) => self.selected_podcast(core).map_or(0, |p| p.episodes.len()),
            None => core.library().podcasts.len(),
        }
    }

    /// The number of rows of the open list, or else of the overview of the lists.
    pub(super) fn lists_count(&self, core: &Core) -> usize {
        match self.items {
            Some(_) => self.selected_list(core).map_or(0, |l| l.items.len()),
            None => core.library().lists.len(),
        }
    }
}
