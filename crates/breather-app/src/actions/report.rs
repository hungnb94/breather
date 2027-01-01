//! Failures that show only after an action was started, from any thread.

use std::sync::mpsc::{self, Receiver, Sender};

use super::{ActionKey, FAILED_LATER, Failure};
use crate::system;

pub struct Reports {
    sender: Sender<(ActionKey, Failure)>,
    receiver: Receiver<(ActionKey, Failure)>,
}

impl Default for Reports {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { sender, receiver }
    }
}

impl Reports {
    pub fn reporter(&self, action: ActionKey) -> Reporter {
        Reporter {
            action,
            sender: self.sender.clone(),
        }
    }

    pub fn take(&self) -> impl Iterator<Item = (ActionKey, Failure)> + '_ {
        self.receiver.try_iter()
    }
}

/// Reports the failure of one action.
#[derive(Clone)]
pub struct Reporter {
    action: ActionKey,
    sender: Sender<(ActionKey, Failure)>,
}

impl Reporter {
    pub fn fail(&self, failure: Failure) {
        // Nobody listens any more once the app is quitting.
        if self.sender.send((self.action, failure)).is_ok() {
            system::post_on_main(FAILED_LATER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::{ActionId, BreakId};

    #[test]
    fn a_failure_reported_from_a_thread_arrives_with_its_action() {
        let reports = Reports::default();
        let action = (BreakId(1), ActionId(2));
        let reporter = reports.reporter(action);

        std::thread::spawn(move || reporter.fail(Failure::NothingToSay))
            .join()
            .unwrap();

        let taken: Vec<_> = reports.take().collect();
        assert_eq!(taken, [(action, Failure::NothingToSay)]);
    }
}
