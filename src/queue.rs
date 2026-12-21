//! The download queue: which downloads run, wait or have failed.
//!
//! It only keeps the state. The app starts and cancels the downloads and passes on the results.

use crate::ItemKey;

const MEGABYTE: u64 = 1_000_000;

/// A requested download that has not finished.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Download {
    /// Names this request. A later request has a higher ID, also for the same item.
    pub(crate) id: u64,
    /// What is downloaded.
    pub(crate) item: ItemKey,
    /// How far it is.
    pub(crate) state: DownloadState,
}

/// The state of a [`Download`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DownloadState {
    /// It waits until fewer than the allowed number of downloads run.
    Queued,
    /// It runs. Both numbers are in bytes; until the first progress they are 0 and `None`.
    Running { received: u64, total: Option<u64> },
    /// It has failed, and stays listed until it is requested again or removed.
    Failed,
}

/// All requested downloads that have not finished. No two are for the same item.
#[derive(Debug)]
pub(crate) struct Queue {
    parallel: usize,
    /// The ID of the next request.
    next_id: u64,
    /// In the order they were requested.
    downloads: Vec<Download>,
}

impl Queue {
    /// Creates an empty queue that lets `parallel` downloads run at once.
    pub(crate) fn new(parallel: usize) -> Self {
        Self {
            parallel,
            next_id: 0,
            downloads: Vec::new(),
        }
    }

    /// Adds a download of `item` at the end. A failed one is replaced; a queued or running one
    /// stays as it is, and nothing is added.
    pub(crate) fn request(&mut self, item: ItemKey) {
        match self.state(&item) {
            Some(DownloadState::Queued | DownloadState::Running { .. }) => return,
            Some(DownloadState::Failed) => {
                self.remove(&item);
            }
            None => {}
        }
        self.downloads.push(Download {
            id: self.next_id,
            item,
            state: DownloadState::Queued,
        });
        self.next_id += 1;
    }

    /// Marks as many queued downloads as may start now as running, in the order they were
    /// requested, and returns them. The caller must start them.
    pub(crate) fn start_next(&mut self) -> Vec<Download> {
        let is_running = |d: &&Download| matches!(d.state, DownloadState::Running { .. });
        let running = self.downloads.iter().filter(is_running).count();
        let queued = self.downloads.iter_mut();
        queued
            .filter(|download| download.state == DownloadState::Queued)
            .take(self.parallel.saturating_sub(running))
            .map(|download| {
                download.state = DownloadState::Running {
                    received: 0,
                    total: None,
                };
                download.clone()
            })
            .collect()
    }

    /// Updates the progress of the running download `id`, and returns the bytes that it has
    /// received since its last progress. Any other ID is ignored and gives 0.
    pub(crate) fn progress(&mut self, id: u64, received: u64, total: Option<u64>) -> u64 {
        let Some(index) = self.running(id) else {
            return 0;
        };
        let state = &mut self.downloads[index].state;
        let before = match *state {
            DownloadState::Running { received, .. } => received,
            _ => 0,
        };
        *state = DownloadState::Running { received, total };
        received.saturating_sub(before)
    }

    /// Removes the running download `id`, because it has finished, and returns its item.
    ///
    /// Returns `None` when it is not running, such as after [`Queue::remove`].
    pub(crate) fn finish(&mut self, id: u64) -> Option<ItemKey> {
        let index = self.running(id)?;
        Some(self.downloads.remove(index).item)
    }

    /// Marks the running download `id` as failed, and returns its item.
    ///
    /// Returns `None` when it is not running, such as after [`Queue::remove`].
    pub(crate) fn fail(&mut self, id: u64) -> Option<ItemKey> {
        let index = self.running(id)?;
        let download = &mut self.downloads[index];
        download.state = DownloadState::Failed;
        Some(download.item.clone())
    }

    /// The index of the running download `id`.
    fn running(&self, id: u64) -> Option<usize> {
        self.downloads.iter().position(|download| {
            download.id == id && matches!(download.state, DownloadState::Running { .. })
        })
    }

    /// Removes the download of `item` and returns it as it was, or `None` when there is none.
    ///
    /// The caller must cancel it when it was running.
    pub(crate) fn remove(&mut self, item: &ItemKey) -> Option<Download> {
        let index = self.downloads.iter().position(|d| d.item == *item)?;
        Some(self.downloads.remove(index))
    }

    /// The state of the download of `item`, or `None` when there is none.
    pub(crate) fn state(&self, item: &ItemKey) -> Option<DownloadState> {
        let download = self.downloads.iter().find(|d| d.item == *item)?;
        Some(download.state)
    }

    /// The running downloads, then the queued and then the failed ones, each in the order they
    /// were requested.
    pub(crate) fn listed(&self) -> Vec<&Download> {
        let mut listed: Vec<&Download> = self.downloads.iter().collect();
        // The sort keeps the order of equal states.
        listed.sort_by_key(|download| match download.state {
            DownloadState::Running { .. } => 0,
            DownloadState::Queued => 1,
            DownloadState::Failed => 2,
        });
        listed
    }
}

/// Returns the progress as `<n>%`, at most `100%`, or as `<n> MB` when `total` is unknown. Both
/// are rounded down. A `total` of 0 gives `100%`.
pub(crate) fn progress_text(received: u64, total: Option<u64>) -> String {
    match total {
        None => format!("{} MB", received / MEGABYTE),
        Some(total) => format!("{}%", percent(received, total)),
    }
}

/// The share of `total` that `received` is, in percent from 0 to 100, rounded down. A `total` of 0
/// gives 100.
fn percent(received: u64, total: u64) -> u128 {
    let percent = u128::from(received) * 100 / u128::from(total.max(1));
    if total == 0 { 100 } else { percent.min(100) }
}

/// Returns the progress of a running download as the Downloads tab shows it after `↓ ` (charts
/// FR-10): a gauge of 10 cells, `▰` for every full 10 % and `▱` for the rest, a space and the
/// percentage of [`progress_text`]. When `total` is unknown, it is [`progress_text`] alone.
pub(crate) fn progress_gauge(received: u64, total: Option<u64>) -> String {
    let Some(total) = total else {
        return progress_text(received, None);
    };
    let percent = percent(received, total);
    // At most 10, because `percent` is at most 100.
    let full = (percent / 10) as usize;
    format!("{}{} {percent}%", "▰".repeat(full), "▱".repeat(10 - full))
}

/// Returns the size of a file as `<n> MB`, rounded up. 1 MB is 1,000,000 bytes.
pub(crate) fn size_text(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(MEGABYTE))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNNING: DownloadState = DownloadState::Running {
        received: 0,
        total: None,
    };

    fn item(id: &str) -> ItemKey {
        ItemKey::Episode {
            podcast: "https://a.example/feed".to_owned(),
            id: id.to_owned(),
        }
    }

    /// A queue after requesting `ids` in this order and starting what may run.
    fn queue(parallel: usize, ids: &[&str]) -> Queue {
        let mut queue = Queue::new(parallel);
        for id in ids {
            queue.request(item(id));
        }
        queue.start_next();
        queue
    }

    /// The ID of the request for `id`.
    fn request_id(queue: &Queue, id: &str) -> u64 {
        let item = item(id);
        let listed = queue.listed();
        listed.iter().find(|d| d.item == item).unwrap().id
    }

    fn listed(queue: &Queue) -> Vec<(ItemKey, DownloadState)> {
        let listed = queue.listed().into_iter();
        listed.map(|d| (d.item.clone(), d.state)).collect()
    }

    #[test]
    fn fr_2_empty_queue_starts_nothing() {
        let mut queue = Queue::new(3);
        assert_eq!(queue.start_next(), []);
        assert!(queue.listed().is_empty());
        assert_eq!(queue.state(&item("a")), None);
    }

    #[test]
    fn fr_2_downloads_start_in_the_order_they_were_requested() {
        let mut queue = Queue::new(2);
        for id in ["c", "a", "b", "d"] {
            queue.request(item(id));
            assert_eq!(queue.state(&item(id)), Some(DownloadState::Queued));
        }
        let started = queue.start_next();
        let items: Vec<ItemKey> = started.iter().map(|d| d.item.clone()).collect();
        assert_eq!(items, [item("c"), item("a")]);
        assert!(started.iter().all(|d| d.state == RUNNING), "{started:?}");
        assert_eq!(queue.start_next(), []);

        assert_eq!(queue.finish(started[1].id), Some(item("a")));
        let next = queue.start_next();
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].item, item("b"));
        assert_eq!(queue.state(&item("a")), None);
        assert_eq!(queue.state(&item("d")), Some(DownloadState::Queued));
    }

    #[test]
    fn fr_2_failed_or_removed_download_makes_room_for_the_next_one() {
        let mut queue = queue(1, &["a", "b", "c"]);
        assert_eq!(queue.fail(request_id(&queue, "a")), Some(item("a")));
        assert_eq!(queue.start_next()[0].item, item("b"));
        assert_eq!(queue.remove(&item("b")).unwrap().state, RUNNING);
        assert_eq!(queue.start_next()[0].item, item("c"));
    }

    #[test]
    fn fr_1_queued_or_running_item_is_not_added_again() {
        let mut queue = queue(1, &["a", "b"]);
        let before = listed(&queue);
        queue.request(item("a"));
        queue.request(item("b"));
        assert_eq!(listed(&queue), before);
        assert_eq!(queue.start_next(), []);
    }

    /// Episode IDs are unique only in their podcast.
    #[test]
    fn fr_1_same_id_in_another_podcast_is_another_item() {
        let other = ItemKey::Episode {
            podcast: "https://b.example/feed".to_owned(),
            id: "a".to_owned(),
        };
        let mut queue = queue(1, &["a"]);
        queue.request(other.clone());
        assert_eq!(queue.state(&other), Some(DownloadState::Queued));
        assert_eq!(queue.state(&item("a")), Some(RUNNING));
    }

    #[test]
    fn fr_1_failed_item_is_requested_again_at_the_end() {
        let mut queue = queue(1, &["a", "b"]);
        let first = request_id(&queue, "a");
        queue.fail(first);
        queue.request(item("a"));
        let queued = DownloadState::Queued;
        assert_eq!(listed(&queue), [(item("b"), queued), (item("a"), queued)]);
        assert_ne!(request_id(&queue, "a"), first);
    }

    #[test]
    fn fr_9_progress_is_kept_for_a_running_download_only() {
        let mut queue = queue(1, &["a", "b"]);
        let (a, b) = (request_id(&queue, "a"), request_id(&queue, "b"));
        queue.progress(a, 5, Some(10));
        queue.progress(b, 5, Some(10));
        queue.progress(b + 1, 5, Some(10));
        let running = DownloadState::Running {
            received: 5,
            total: Some(10),
        };
        assert_eq!(queue.state(&item("a")), Some(running));
        assert_eq!(queue.state(&item("b")), Some(DownloadState::Queued));
        queue.fail(a);
        queue.progress(a, 6, Some(10));
        assert_eq!(queue.state(&item("a")), Some(DownloadState::Failed));
    }

    #[test]
    fn fr_10_running_come_before_queued_and_failed_ones() {
        let mut queue = queue(2, &["a", "b", "c", "d", "e", "f"]);
        // `a` and `c` fail, so `b` and `d` run.
        queue.fail(request_id(&queue, "a"));
        queue.start_next();
        queue.fail(request_id(&queue, "c"));
        queue.start_next();
        assert_eq!(
            listed(&queue),
            [
                (item("b"), RUNNING),
                (item("d"), RUNNING),
                (item("e"), DownloadState::Queued),
                (item("f"), DownloadState::Queued),
                (item("a"), DownloadState::Failed),
                (item("c"), DownloadState::Failed),
            ]
        );
    }

    #[test]
    fn fr_11_every_state_can_be_removed() {
        let mut queue = queue(1, &["a", "b", "c"]);
        queue.fail(request_id(&queue, "a"));
        queue.start_next();
        for (id, state) in [
            ("a", DownloadState::Failed),
            ("c", DownloadState::Queued),
            ("b", RUNNING),
        ] {
            assert_eq!(queue.remove(&item(id)).unwrap().state, state, "{id}");
            assert_eq!(queue.remove(&item(id)), None, "{id}");
        }
        assert!(queue.listed().is_empty());
    }

    #[test]
    fn fr_11_late_result_of_a_removed_download_is_ignored() {
        let mut queue = queue(1, &["a"]);
        let old = queue.remove(&item("a")).unwrap().id;
        assert_eq!(queue.finish(old), None);
        assert_eq!(queue.fail(old), None);

        // The same item again is another download.
        queue.request(item("a"));
        let new = queue.start_next()[0].id;
        assert_ne!(new, old);
        queue.progress(old, 5, Some(10));
        assert_eq!(queue.finish(old), None);
        assert_eq!(queue.fail(old), None);
        assert_eq!(queue.state(&item("a")), Some(RUNNING));
        assert_eq!(queue.finish(new), Some(item("a")));
        assert_eq!(queue.finish(new), None);
    }

    #[test]
    fn fr_9_progress_is_rounded_down() {
        for (received, total, expected) in [
            (0, Some(1000), "0%"),
            (250, Some(1000), "25%"),
            (999, Some(1000), "99%"),
            (1000, Some(1000), "100%"),
            (2000, Some(1000), "100%"),
            (0, Some(0), "100%"),
            (5_000_000_000, Some(10_000_000_000), "50%"),
            (0, None, "0 MB"),
            (999_999, None, "0 MB"),
            (2_500_000, None, "2 MB"),
        ] {
            let text = progress_text(received, total);
            assert_eq!(text, expected, "{received} of {total:?}");
        }
    }

    #[test]
    fn charts_fr_10_gauge_has_a_full_cell_per_full_10_percent() {
        for (received, total, full, percent) in [
            (450, 1000, 4, "45%"),
            (0, 1000, 0, "0%"),
            (99, 1000, 0, "9%"),
            (100, 1000, 1, "10%"),
            (999, 1000, 9, "99%"),
            (1000, 1000, 10, "100%"),
            (2000, 1000, 10, "100%"),
            (0, 0, 10, "100%"),
            (u64::MAX, u64::MAX, 10, "100%"),
            (5_000_000_000, 10_000_000_000, 5, "50%"),
        ] {
            let expected = format!("{}{} {percent}", "▰".repeat(full), "▱".repeat(10 - full));
            let text = progress_gauge(received, Some(total));
            assert_eq!(text, expected, "{received} of {total}");
        }
    }

    #[test]
    fn charts_fr_10_unknown_size_keeps_the_megabytes() {
        for (received, expected) in [(0, "0 MB"), (999_999, "0 MB"), (3_000_000, "3 MB")] {
            assert_eq!(progress_gauge(received, None), expected, "{received}");
        }
    }

    #[test]
    fn fr_10_size_is_rounded_up() {
        for (bytes, expected) in [
            (0, "0 MB"),
            (1, "1 MB"),
            (1_000_000, "1 MB"),
            (1_000_001, "2 MB"),
            (1_200_000, "2 MB"),
            (1_234_000_000, "1234 MB"),
        ] {
            assert_eq!(size_text(bytes), expected, "{bytes}");
        }
    }
}
