//! Creating, renaming, removing and filling lists.

use super::Core;
use crate::{Action, ItemKey, List};

impl Core {
    /// Moves the item at `index` of the list at `list` by `offset` places, unless that is outside
    /// the list. Returns its new index if it has moved.
    pub(in crate::app) fn move_item(
        &mut self,
        list: usize,
        index: usize,
        offset: isize,
    ) -> Option<usize> {
        let items = &mut self.library.lists.get_mut(list)?.items;
        let target = index.checked_add_signed(offset)?;
        if target >= items.len() {
            return None;
        }
        items.swap(index, target);
        self.request_save();
        Some(target)
    }

    /// Creates an empty list with this name, unless the name is taken.
    ///
    /// Returns the index of the list, or the actions of the error.
    pub(in crate::app) fn create_list(&mut self, name: &str) -> Result<usize, Vec<Action>> {
        if self.library.lists.iter().any(|list| list.name == name) {
            return Err(self.list_exists(name));
        }
        self.library.lists.push(List {
            name: name.to_owned(),
            items: Vec::new(),
        });
        self.request_save();
        Ok(self.library.lists.len() - 1)
    }

    /// Gives the list at `index` this name, unless another list has it.
    ///
    /// Returns the actions of the error if one has.
    pub(in crate::app) fn rename_list(
        &mut self,
        index: usize,
        name: &str,
    ) -> Result<(), Vec<Action>> {
        let mut lists = self.library.lists.iter().enumerate();
        if lists.any(|(i, list)| list.name == name && i != index) {
            return Err(self.list_exists(name));
        }
        if let Some(list) = self.library.lists.get_mut(index) {
            let old = std::mem::replace(&mut list.name, name.to_owned());
            self.player.list_renamed(&old, Some(name));
            self.request_save();
        }
        Ok(())
    }

    fn list_exists(&mut self, name: &str) -> Vec<Action> {
        let name = name.to_owned();
        self.fail(move |texts| (texts.list_exists)(&name))
    }

    /// Removes the list at `index`, and the files that only it kept.
    pub(in crate::app) fn remove_list(&mut self, index: usize) -> Vec<Action> {
        if index >= self.library.lists.len() {
            return Vec::new();
        }
        let name = self.library.lists.remove(index).name;
        self.player.list_renamed(&name, None);
        self.notify(move |texts| (texts.removed)(&name));
        self.discard_unlisted()
    }

    /// Removes `item` from the list at `index`, and its file if only the list kept it.
    pub(in crate::app) fn remove_from_list(&mut self, index: usize, item: &ItemKey) -> Vec<Action> {
        let Some(list) = self.library.lists.get_mut(index) else {
            return Vec::new();
        };
        list.items.retain(|listed| listed != item);
        self.discard_unlisted()
    }

    /// Discards the items that no list keeps any more, and saves the library.
    fn discard_unlisted(&mut self) -> Vec<Action> {
        let podcasts = self.library.remove_unlisted();
        let tracks = self.library.remove_unlisted_tracks();
        self.discard_all(&podcasts, &tracks)
    }

    /// Adds `item` at the end of the list at `index`, unless the list holds it.
    pub(in crate::app) fn add_to_list(&mut self, item: ItemKey, index: usize) {
        let Some(list) = self.library.lists.get_mut(index) else {
            return;
        };
        let name = list.name.clone();
        if list.items.contains(&item) {
            self.notify(move |texts| (texts.already_in)(&name));
            return;
        }
        list.items.push(item);
        self.notify(move |texts| (texts.added_to)(&name));
        self.request_save();
    }
}
