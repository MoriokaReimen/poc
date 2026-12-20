//! Containing the panics of libraries that read data from outside.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};

thread_local! {
    static CONTAINED: Cell<bool> = const { Cell::new(false) };
}

/// Runs `work` and returns its result, or `None` when it panics. Such a panic does not end POC.
///
/// What `work` has changed must not be used again after a panic.
pub(crate) fn contain<T>(work: impl FnOnce() -> T) -> Option<T> {
    let before = CONTAINED.replace(true);
    let result = catch_unwind(AssertUnwindSafe(work));
    CONTAINED.set(before);
    result.ok()
}

/// Whether a panic on this thread is expected and will be handled, so that a panic hook must not
/// write a message, restore the terminal or end the program.
pub fn is_panic_contained() -> bool {
    CONTAINED.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs when the panic unwinds, after the hook.
    struct OnDrop<'a>(&'a Cell<bool>);

    impl Drop for OnDrop<'_> {
        fn drop(&mut self) {
            self.0.set(is_panic_contained());
        }
    }

    #[test]
    fn fr_13_only_panics_of_the_work_are_contained() {
        assert_eq!(contain(|| 5), Some(5));
        assert!(!is_panic_contained());
        let seen = Cell::new(false);
        let result = contain(|| {
            let _seen = OnDrop(&seen);
            // The outer work goes on after an inner one.
            contain(|| ());
            panic!("a test of contained panics");
        });
        assert_eq!(result, None::<()>);
        assert!(seen.get());
        assert!(!is_panic_contained());
    }
}
