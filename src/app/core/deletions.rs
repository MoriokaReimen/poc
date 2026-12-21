//! Deleting files: the one that the user selected, and those that auto-delete chooses.

use chrono::{DateTime, Utc};

use super::Core;
use crate::auto_delete::{choose, excess};
use crate::{Action, AutoDeleteConfig, ItemKey, ItemState, Library};

/// The deletions that have no result yet, and what the running auto-delete has done.
pub(super) struct Deletions {
    config: AutoDeleteConfig,
    running: Vec<Deletion>,
    /// How many files auto-delete has deleted since none of its deletions was running.
    deleted: usize,
    /// The files that it could not delete in that time. They are not tried again, and the error
    /// message stays.
    failed: Vec<String>,
}

/// A requested deletion. From the request on, the item has no file in the library.
struct Deletion {
    item: ItemKey,
    file: String,
    size: Option<u64>,
    downloaded_at: Option<DateTime<Utc>>,
    /// The time of the run of auto-delete that chose it, or `None` when the user asked for it.
    run: Option<DateTime<Utc>>,
}

impl Deletions {
    /// Creates the state without any deletion.
    pub(super) fn new(config: AutoDeleteConfig) -> Self {
        Self {
            config,
            running: Vec::new(),
            deleted: 0,
            failed: Vec::new(),
        }
    }

    /// The size limit of all files together in MB, when auto-delete is on and has one.
    pub(super) fn limit_mb(&self) -> Option<u64> {
        let AutoDeleteConfig {
            enabled,
            max_total_mb,
            ..
        } = self.config;
        (enabled && max_total_mb > 0).then_some(max_total_mb)
    }

    fn files(&self) -> Vec<String> {
        let running = self.running.iter();
        running.map(|deletion| deletion.file.clone()).collect()
    }

    /// Gives every item in `library` whose file is being deleted its file back.
    pub(super) fn undo_all(&self, library: &mut Library) {
        for deletion in &self.running {
            deletion.undo(library);
        }
    }
}

impl Deletion {
    /// Gives the item in `library` its file back, unless it has a new one.
    fn undo(&self, library: &mut Library) {
        let state = library.state_mut(&self.item);
        if let Some(state) = state.filter(|state| state.file.is_none()) {
            state.file = Some(self.file.clone());
            state.size = self.size;
            state.downloaded_at = self.downloaded_at;
        }
    }
}

impl Core {
    /// Deletes the files that the rules of auto-delete choose at the time `now`, also to go on with
    /// a run after a failure.
    pub(super) fn auto_delete(&mut self, now: DateTime<Utc>) -> Vec<Action> {
        let Deletions { config, failed, .. } = &self.deletions;
        let (loaded, deleting) = (self.player.loaded_item(), self.deletions.files());
        let chosen = choose(&self.library, config, now, loaded, &deleting, failed);
        let chosen: Vec<ItemKey> = chosen.into_iter().map(|item| item.key).collect();
        let actions = chosen
            .into_iter()
            .filter_map(|item| self.request_deletion(item, Some(now)));
        let actions = actions.collect();
        self.show_auto_deleted();
        actions
    }

    /// Stops playing `file` and deletes it, because the user has confirmed that. Does nothing when
    /// no item has it any more.
    pub(in crate::app) fn delete_file(&mut self, file: &str) -> Vec<Action> {
        let mut items = self.library.with_files();
        let item = items.find(|item| item.state.file.as_deref() == Some(file));
        let Some(item) = item.map(|item| item.key) else {
            return Vec::new();
        };
        drop(items);
        let mut actions = self.stop(&item);
        actions.extend(self.request_deletion(item, None));
        actions
    }

    /// Takes the file from `item`, and returns the action that deletes it.
    ///
    /// The library is saved after the deletion. When the program ends in between, the next start
    /// forgets the missing file.
    fn request_deletion(&mut self, item: ItemKey, run: Option<DateTime<Utc>>) -> Option<Action> {
        let title = self.title(&item);
        let state = self.library.state_mut(&item)?;
        let file = state.file.clone()?;
        self.deletions.running.push(Deletion {
            item,
            file: file.clone(),
            size: state.size,
            downloaded_at: state.downloaded_at,
            run,
        });
        state.forget_file();
        Some(Action::DeleteFile { title, file })
    }

    /// Handles the end of the deletion of `file`.
    pub(super) fn file_deleted(
        &mut self,
        title: &str,
        file: &str,
        result: Result<(), String>,
    ) -> Vec<Action> {
        let mut running = self.deletions.running.iter();
        let index = running.position(|deletion| deletion.file == file);
        // There is none when the item was removed together with its file.
        let deletion = index.map(|index| self.deletions.running.remove(index));
        match result {
            Ok(()) => {
                self.deletion_succeeded(title, file, deletion);
                Vec::new()
            }
            Err(reason) => {
                let title = title.to_owned();
                let mut actions = self.fail(move |texts| (texts.cannot_delete)(&title, &reason));
                if let Some(deletion) = deletion {
                    actions.extend(self.deletion_failed(&deletion));
                }
                actions
            }
        }
    }

    fn deletion_succeeded(&mut self, title: &str, file: &str, deletion: Option<Deletion>) {
        // Only an edited `library.json` has more items with this file.
        let states = self.library.states_mut();
        let others = states.filter(|state| state.file.as_deref() == Some(file));
        let others = others.map(ItemState::forget_file).count();
        match deletion {
            None if others == 0 => return,
            Some(deletion) if deletion.run.is_some() => {
                self.deletions.deleted += 1;
                self.show_auto_deleted();
            }
            _ => {
                let title = title.to_owned();
                self.notify(move |texts| (texts.deleted)(&title));
            }
        }
        self.request_save();
    }

    /// Gives the item its file back, unless it has a new one.
    ///
    /// Returns the actions that go on with the run of auto-delete. The size rule may need another
    /// file now. Nothing is saved, because the saved library never lost the file.
    fn deletion_failed(&mut self, deletion: &Deletion) -> Vec<Action> {
        deletion.undo(&mut self.library);
        let Some(now) = deletion.run else {
            return Vec::new();
        };
        self.deletions.failed.push(deletion.file.clone());
        self.auto_delete(now)
    }

    /// Shows what auto-delete has done once all its deletions have ended. An error message stays.
    fn show_auto_deleted(&mut self) {
        if self.deletions.running.iter().any(|d| d.run.is_some()) {
            return;
        }
        let deleted = std::mem::take(&mut self.deletions.deleted);
        if !std::mem::take(&mut self.deletions.failed).is_empty() {
            return;
        }
        let config = &self.deletions.config;
        let limit = config.max_total_mb;
        if let Some(total) = excess(&self.library, config, &self.deletions.files()) {
            self.notify(move |texts| (texts.downloads_use)(total, limit));
        } else if deleted > 0 {
            self.notify(move |texts| (texts.deleted_played)(deleted));
        }
    }
}
