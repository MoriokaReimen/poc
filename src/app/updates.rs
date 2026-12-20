//! The check for updates: when one starts, which feeds load, and what it has found.

use std::collections::VecDeque;
use std::mem;
use std::time::Duration;

use super::App;
use super::podcasts::reason;
use crate::{Action, LoadError, Podcast, UpdateConfig};

/// How many feeds a check loads at the same time.
const PARALLEL: usize = 4;

/// The running check, and when the next one is due.
pub(super) struct Updates {
    /// Whether the check at startup is still to come.
    on_startup: bool,
    /// `None` when no check starts by time.
    interval: Option<Duration>,
    /// The time of the last tick, since the start of the program like all times here.
    now: Duration,
    /// When the interval began: at the start of the program or of the last check.
    last: Duration,
    check: Option<Check>,
    /// The ID of the next load.
    next_id: u64,
}

/// A running check. At least one of its loads has no result yet.
struct Check {
    /// Whether the user started it.
    by_key: bool,
    /// The URLs of the feeds that are not loading yet.
    waiting: VecDeque<String>,
    loading: Vec<Load>,
    /// The number of new episodes so far.
    found: usize,
    /// Whether a feed has failed.
    failed: bool,
}

/// A feed that is loading.
struct Load {
    id: u64,
    /// The URL, or `None` when the podcast was removed, so that the result is ignored.
    url: Option<String>,
}

impl Updates {
    /// Creates the state at the start of the program, without a check.
    pub(super) fn new(config: UpdateConfig) -> Self {
        let minutes = config.interval_minutes;
        Self {
            on_startup: config.on_startup,
            interval: (minutes > 0).then(|| Duration::from_secs(60 * minutes)),
            now: Duration::ZERO,
            last: Duration::ZERO,
            check: None,
            next_id: 0,
        }
    }

    /// Leaves the podcast with this `url`, which was removed, out of the running check.
    pub(super) fn podcast_removed(&mut self, url: &str) {
        let Some(check) = &mut self.check else {
            return;
        };
        check.waiting.retain(|waiting| waiting != url);
        for load in &mut check.loading {
            load.url.take_if(|loading| loading == url);
        }
    }

    /// Starts as many of the waiting loads as may run now.
    fn load_next(&mut self) -> Vec<Action> {
        let Some(check) = &mut self.check else {
            return Vec::new();
        };
        let free = PARALLEL.saturating_sub(check.loading.len());
        let mut actions = Vec::new();
        for url in check.waiting.drain(..free.min(check.waiting.len())) {
            let id = self.next_id;
            self.next_id += 1;
            check.loading.push(Load {
                id,
                url: Some(url.clone()),
            });
            actions.push(Action::CheckFeed { id, url });
        }
        actions
    }
}

impl App {
    /// Handles that `time` has passed since the start of the program, and starts a check if one is
    /// due. One that comes due during a check starts after it.
    pub(super) fn tick(&mut self, time: Duration) -> Vec<Action> {
        let updates = &mut self.updates;
        updates.now = time;
        let on_startup = mem::take(&mut updates.on_startup);
        let passed = time.saturating_sub(updates.last);
        let is_due = updates.interval.is_some_and(|interval| passed >= interval);
        if updates.check.is_some() || !(on_startup || is_due) {
            return Vec::new();
        }
        // Also without podcasts, when no check starts.
        updates.last = time;
        self.start_check(false)
    }

    /// Starts a check of all feeds, unless one is running or there are no podcasts.
    ///
    /// `by_key` says whether the user asked for it, and wants to see that it runs.
    pub(super) fn start_check(&mut self, by_key: bool) -> Vec<Action> {
        if self.updates.check.is_some() || self.library.podcasts.is_empty() {
            return Vec::new();
        }
        if by_key {
            self.show(self.texts.checking_for_updates);
        }
        let podcasts = self.library.podcasts.iter();
        self.updates.last = self.updates.now;
        self.updates.check = Some(Check {
            by_key,
            waiting: podcasts.map(|podcast| podcast.url.clone()).collect(),
            loading: Vec::new(),
            found: 0,
            failed: false,
        });
        self.updates.load_next()
    }

    /// Handles the end of the load `id`. Any ID that is not of the running check is ignored.
    pub(super) fn feed_checked(
        &mut self,
        id: u64,
        result: Result<Podcast, LoadError>,
    ) -> Vec<Action> {
        let Some(mut check) = self.updates.check.take() else {
            return Vec::new();
        };
        let mut actions = Vec::new();
        if let Some(index) = check.loading.iter().position(|load| load.id == id) {
            let url = check.loading.remove(index).url;
            actions = url.map_or_else(Vec::new, |url| self.apply_feed(&mut check, &url, result));
        }
        if check.loading.is_empty() && check.waiting.is_empty() {
            self.show_result(&check);
        } else {
            self.updates.check = Some(check);
            actions.extend(self.updates.load_next());
        }
        actions
    }

    /// Updates the podcast with this `url`, or shows why its feed cannot be loaded.
    fn apply_feed(
        &mut self,
        check: &mut Check,
        url: &str,
        result: Result<Podcast, LoadError>,
    ) -> Vec<Action> {
        let feed = match result {
            Ok(feed) => feed,
            Err(error) => {
                check.failed = true;
                let podcast = self.library.podcasts.iter().find(|p| p.url == url);
                let title = podcast.map_or(url, |podcast| &podcast.title).to_owned();
                return self
                    .show_error(|texts| (texts.cannot_update)(&title, &reason(texts, &error)));
            }
        };
        let selected = self.selected_episode();
        let Some(added) = self.library.merge_feed(feed) else {
            return Vec::new();
        };
        check.found += added;
        if let Some(item) = selected {
            self.reselect_episode(&item);
        }
        vec![Action::SaveLibrary(self.library.clone())]
    }

    /// Shows how many new episodes the finished `check` has found, if the user wants to know.
    fn show_result(&mut self, check: &Check) {
        if !check.failed && (check.by_key || check.found > 0) {
            self.show(&(self.texts.new_episodes)(check.found));
        }
    }
}
