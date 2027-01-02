use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

/// Events handled one at a time, in the order they were raised.
pub struct EventQueue<E> {
    waiting: RefCell<VecDeque<E>>,
    busy: Cell<bool>,
}

impl<E> Default for EventQueue<E> {
    fn default() -> Self {
        Self {
            waiting: RefCell::default(),
            busy: Cell::new(false),
        }
    }
}

/// Lets the next event in even after a panic, which a request from outside
/// survives.
struct Idle<'a>(&'a Cell<bool>);

impl Drop for Idle<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

impl<E> EventQueue<E> {
    /// Handles `event` and every event raised while doing so. An event raised
    /// by `handle` only waits; `false` says that an outer call will take it.
    pub fn run(&self, event: E, mut handle: impl FnMut(E)) -> bool {
        self.waiting.borrow_mut().push_back(event);
        if self.busy.replace(true) {
            return false;
        }
        let _idle = Idle(&self.busy);
        while let Some(event) = self.next() {
            handle(event);
        }
        true
    }

    // Apart, so that the queue is not borrowed while an event is handled.
    fn next(&self) -> Option<E> {
        self.waiting.borrow_mut().pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[test]
    fn an_event_raised_while_handling_waits_for_its_turn() {
        let queue = EventQueue::default();
        let mut log = Vec::new();

        let ran = queue.run(1, |event| {
            log.push(format!("begin {event}"));
            if event == 1 {
                assert!(!queue.run(2, |_| unreachable!("entered twice")));
                assert!(!queue.run(3, |_| unreachable!("entered twice")));
            }
            log.push(format!("end {event}"));
        });

        assert!(ran);
        assert_eq!(
            log,
            ["begin 1", "end 1", "begin 2", "end 2", "begin 3", "end 3"]
        );
        assert!(queue.run(4, |_| {}));
    }

    #[test]
    fn a_panic_does_not_block_the_events_after_it() {
        let queue = EventQueue::default();
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            queue.run(1, |_| panic!("expected by the test"))
        }));
        let mut handled = Vec::new();

        let ran = queue.run(2, |event| handled.push(event));

        assert!(panicked.is_err());
        assert!(ran);
        assert_eq!(handled, [2]);
    }
}
