//! Watches what the rules ask about, and nothing else.

use std::rc::Rc;

use breather_core::conditions::{CalendarEvent, Needs, Snapshot};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceActiveSpaceDidChangeNotification,
    NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidLaunchApplicationNotification,
    NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::NSNotificationName;

use super::calendar::{Calendar, CalendarInfo};
use super::presence::Observer;
use super::screen_saver::ScreenSaver;
use super::{apps, full_screen};

/// The sources that are open for the current rules.
pub struct Conditions {
    mtm: MainThreadMarker,
    /// Called on the main thread when macOS tells of a change.
    changed: Rc<dyn Fn()>,
    needs: Needs,
    observers: Vec<Observer>,
    screen_saver: Option<ScreenSaver>,
    calendar: Option<Calendar>,
    /// The events of the last read; `seen` holds none of them.
    events: Vec<CalendarEvent>,
    events_changed: bool,
    /// A Focus with the filter of Breather is on, as macOS said last.
    focus: bool,
    seen: Snapshot,
}

impl Conditions {
    pub fn new(mtm: MainThreadMarker, changed: impl Fn() + 'static) -> Self {
        Self {
            mtm,
            changed: Rc::new(changed),
            needs: Needs::default(),
            observers: Vec::new(),
            screen_saver: None,
            calendar: None,
            events: Vec::new(),
            events_changed: false,
            focus: false,
            seen: Snapshot::default(),
        }
    }

    /// Opens the sources `needs` asks for and closes the others.
    pub fn watch(&mut self, needs: Needs) {
        if needs == self.needs {
            return;
        }
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        self.observers = notifications(&needs)
            .into_iter()
            .map(|name| {
                let changed = Rc::clone(&self.changed);
                Observer::on_main_queue(self.mtm, &center, name, move || changed())
            })
            .collect();
        // One that is open stays, as it knows whether the saver runs.
        self.screen_saver = needs.screen_saver.then(|| {
            let open = self.screen_saver.take();
            open.unwrap_or_else(|| ScreenSaver::watch(self.mtm, Rc::clone(&self.changed)))
        });
        self.calendar = needs.calendar.then(|| {
            let open = self.calendar.take();
            open.unwrap_or_else(|| Calendar::watch(self.mtm))
        });
        if !needs.calendar && !self.events.is_empty() {
            self.events.clear();
            self.events_changed = true;
        }
        self.needs = needs;
    }

    pub fn set_focus(&mut self, active: bool) {
        self.focus = active;
    }

    /// Reads the calendars anew, as after a sleep or a clock change.
    pub fn refresh_calendar(&mut self) {
        if let Some(calendar) = &mut self.calendar {
            calendar.refresh();
        }
    }

    /// Lets macOS ask the user for the calendars. Opens the source if no rule
    /// that is on needs it.
    pub fn ask_for_calendar(&mut self) {
        let mtm = self.mtm;
        self.calendar
            .get_or_insert_with(|| Calendar::watch(mtm))
            .ask();
    }

    pub fn calendars(&self) -> &[CalendarInfo] {
        self.calendar.as_ref().map_or(&[], Calendar::calendars)
    }

    /// The facts as they are now, if they differ from those returned before.
    /// Reading them anew also catches what no notification tells.
    pub fn changes(&mut self) -> Option<Snapshot> {
        let mut now = read(&self.needs);
        now.full_screen = self.needs.full_screen && full_screen::any(self.mtm);
        now.screen_saver = self.screen_saver.as_ref().is_some_and(ScreenSaver::running);
        now.focus = self.focus;
        if let Some(events) = self.calendar.as_mut().and_then(Calendar::take)
            && events != self.events
        {
            self.events = events;
            self.events_changed = true;
        }
        if !std::mem::take(&mut self.events_changed) && now == self.seen {
            return None;
        }
        self.seen.clone_from(&now);
        now.events.clone_from(&self.events);
        Some(now)
    }
}

/// The notifications of the workspace that can change what `needs` asks about.
fn notifications(needs: &Needs) -> Vec<&'static NSNotificationName> {
    let mut names = Vec::new();
    // SAFETY: the names are constants that AppKit initialises before any code
    // of the process runs.
    unsafe {
        if needs.front_app || needs.full_screen {
            names.push(NSWorkspaceDidActivateApplicationNotification);
        }
        if needs.full_screen {
            names.push(NSWorkspaceActiveSpaceDidChangeNotification);
        }
        if !needs.apps.is_empty() {
            names.push(NSWorkspaceDidLaunchApplicationNotification);
            names.push(NSWorkspaceDidTerminateApplicationNotification);
        }
    }
    names
}

fn read(needs: &Needs) -> Snapshot {
    Snapshot {
        front_app: needs.front_app.then(apps::front).flatten(),
        running_apps: apps::running(&needs.apps),
        ..Snapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_watched_or_read_without_a_rule_for_it() {
        assert!(notifications(&Needs::default()).is_empty());
        assert_eq!(read(&Needs::default()), Snapshot::default());
    }

    #[test]
    fn only_the_sources_that_are_asked_for_are_watched() {
        let front = Needs {
            front_app: true,
            ..Needs::default()
        };
        let running = Needs {
            apps: vec!["local.breather.NoSuchApp".to_owned()],
            ..Needs::default()
        };

        let full_screen = Needs {
            full_screen: true,
            ..front.clone()
        };

        assert_eq!(notifications(&front).len(), 1);
        assert_eq!(notifications(&full_screen).len(), 2);
        assert_eq!(notifications(&running).len(), 2);
        assert!(read(&running).running_apps.is_empty());
    }
}
