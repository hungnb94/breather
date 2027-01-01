//! The count of the time in apps while the app runs.

use std::rc::Rc;
use std::time::Duration;

use breather_core::activity::app_time::Meter;
use jiff::ZonedDateTime;
use objc2::MainThreadMarker;

use super::Runtime;
use crate::system::presence::Observer;
use crate::system::{clock, front_app, idle};

/// The count of the time in apps, while it is switched on.
pub(super) struct AppTimer {
    pub(super) meter: Meter,
    _front: Observer,
}

/// How long a timer waits at most while app time is counted and nothing else
/// is due.
pub(super) const LONGEST_UNCOUNTED: Duration = Duration::from_secs(15);

impl Runtime {
    /// Starts or ends counting the time in apps, as the configuration says.
    pub(super) fn follow_app_time(self: &Rc<Self>, mtm: MainThreadMarker) {
        let wanted = self.engine.borrow().config().general.activity.apps;
        let counting = self.app_timer.borrow().is_some();
        if wanted == counting {
            return;
        }
        if !wanted {
            self.save_app_time();
            self.app_timer.take();
            return;
        }
        let runtime = Rc::downgrade(self);
        let front = front_app::observe(mtm, move || {
            if let Some(runtime) = runtime.upgrade() {
                let app = front_app::current();
                runtime.meter_app_time(|meter, at, idle| meter.switch(at, idle, app));
            }
        });
        let meter = Meter::new(&clock::now(), front_app::current());
        self.app_timer.replace(Some(AppTimer {
            meter,
            _front: front,
        }));
    }

    /// Lets the meter take in a change, and saves what is due.
    pub(super) fn meter_app_time(&self, change: impl FnOnce(&mut Meter, &ZonedDateTime, Duration)) {
        let mut timer = self.app_timer.borrow_mut();
        let Some(timer) = timer.as_mut() else {
            return;
        };
        let now = clock::now();
        change(&mut timer.meter, &now, idle::since_last_input());
        let due = timer.meter.take_due(&now);
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.add_app_time(due);
        }
    }

    /// Has all the time counted so far saved.
    pub(super) fn save_app_time(&self) {
        let mut timer = self.app_timer.borrow_mut();
        let Some(timer) = timer.as_mut() else {
            return;
        };
        let now = clock::now();
        timer.meter.count(&now, idle::since_last_input());
        let spent = timer.meter.take(&now);
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.add_app_time(spent);
        }
    }
}
