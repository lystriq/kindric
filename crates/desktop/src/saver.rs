//! Writes a small file from a thread of its own. A write waits for the disk, up to seconds while
//! something else writes a lot: the thread of the window must not wait with it.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

struct Slot<T> {
    /// What the file holds.
    held: T,
    writing: Option<T>,
    /// What to write next: only the latest value counts.
    next: Option<T>,
}

struct Inner<T> {
    slot: Mutex<Slot<T>>,
    changed: Condvar,
}

impl<T> Inner<T> {
    fn slot(&self) -> MutexGuard<'_, Slot<T>> {
        self.slot.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Saver<T> {
    inner: Arc<Inner<T>>,
}

impl<T: Clone + PartialEq + Send + 'static> Saver<T> {
    /// `held` is what the file holds now; `write` says whether it wrote the value.
    pub fn new(held: T, write: impl Fn(&T) -> bool + Send + 'static) -> Self {
        let inner = Arc::new(Inner { slot: Mutex::new(Slot { held, writing: None, next: None }), changed: Condvar::new() });
        let worker = Arc::clone(&inner);
        thread::spawn(move || {
            loop {
                let mut slot = worker.changed.wait_while(worker.slot(), |slot| slot.next.is_none()).unwrap_or_else(PoisonError::into_inner);
                let Some(value) = slot.next.take() else { continue };
                slot.writing = Some(value.clone());
                drop(slot);
                let written = write(&value);
                let mut slot = worker.slot();
                slot.writing = None;
                if written {
                    slot.held = value;
                }
                drop(slot);
                worker.changed.notify_all();
            }
        });
        Self { inner }
    }

    /// Has `value` written soon, unless it is there or on its way. One whose write failed is tried
    /// again the next time it is given.
    pub fn save(&self, value: T) {
        let mut slot = self.inner.slot();
        if *slot.next.as_ref().or(slot.writing.as_ref()).unwrap_or(&slot.held) == value {
            return;
        }
        slot.next = Some(value);
        drop(slot);
        self.inner.changed.notify_all();
    }

    /// Waits until nothing is left to write, for `limit` at most. Says whether that is so.
    pub fn finish(&self, limit: Duration) -> bool {
        let busy = |slot: &mut Slot<T>| slot.next.is_some() || slot.writing.is_some();
        let (_slot, waited) = self.inner.changed.wait_timeout_while(self.inner.slot(), limit, busy).unwrap_or_else(PoisonError::into_inner);
        !waited.timed_out()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver, Sender};

    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    /// A saver of numbers, 0 held: each write tells its value, then waits for its outcome.
    fn slow() -> (Saver<u32>, Receiver<u32>, Sender<bool>) {
        let (started, writes) = mpsc::channel();
        let (outcome, outcomes) = mpsc::channel();
        let saver = Saver::new(0, move |value: &u32| {
            started.send(*value).unwrap();
            outcomes.recv().unwrap()
        });
        (saver, writes, outcome)
    }

    #[test]
    fn saving_does_not_wait_for_the_disk_and_only_the_latest_is_written_after() {
        let (saver, writes, outcome) = slow();
        saver.save(1);
        assert_eq!(writes.recv_timeout(LONG), Ok(1));
        // The write of 1 is stuck: these return all the same.
        saver.save(2);
        saver.save(3);
        assert!(!saver.finish(Duration::from_millis(20)), "a write is still stuck");
        outcome.send(true).unwrap();
        assert_eq!(writes.recv_timeout(LONG), Ok(3));
        outcome.send(true).unwrap();
        assert!(saver.finish(LONG));
        assert!(writes.try_recv().is_err());
    }

    #[test]
    fn a_value_already_there_or_on_its_way_is_not_written_again() {
        let (saver, writes, outcome) = slow();
        saver.save(0);
        assert!(saver.finish(LONG));
        saver.save(1);
        assert_eq!(writes.recv_timeout(LONG), Ok(1));
        saver.save(1);
        outcome.send(true).unwrap();
        assert!(saver.finish(LONG));
        assert!(writes.try_recv().is_err());
    }

    #[test]
    fn back_to_the_first_value_during_a_write_is_written() {
        let (saver, writes, outcome) = slow();
        saver.save(1);
        assert_eq!(writes.recv_timeout(LONG), Ok(1));
        saver.save(0);
        outcome.send(true).unwrap();
        assert_eq!(writes.recv_timeout(LONG), Ok(0));
        outcome.send(true).unwrap();
        assert!(saver.finish(LONG));
    }

    #[test]
    fn a_failed_write_is_tried_again_the_next_time() {
        let (saver, writes, outcome) = slow();
        saver.save(1);
        assert_eq!(writes.recv_timeout(LONG), Ok(1));
        outcome.send(false).unwrap();
        assert!(saver.finish(LONG));
        saver.save(1);
        assert_eq!(writes.recv_timeout(LONG), Ok(1));
        outcome.send(true).unwrap();
        assert!(saver.finish(LONG));
    }
}
