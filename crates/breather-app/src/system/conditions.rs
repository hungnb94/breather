//! Watches what the rules ask about, and nothing else.

use std::rc::Rc;

use breather_core::conditions::{Needs, Snapshot};
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidActivateApplicationNotification,
    NSWorkspaceDidLaunchApplicationNotification, NSWorkspaceDidTerminateApplicationNotification,
};
use objc2_foundation::NSNotificationName;

use super::apps;
use super::presence::Observer;

/// The sources that are open for the current rules.
pub struct Conditions {
    mtm: MainThreadMarker,
    /// Called on the main thread when macOS tells of a change.
    changed: Rc<dyn Fn()>,
    needs: Needs,
    observers: Vec<Observer>,
    seen: Snapshot,
}

impl Conditions {
    pub fn new(mtm: MainThreadMarker, changed: impl Fn() + 'static) -> Self {
        Self {
            mtm,
            changed: Rc::new(changed),
            needs: Needs::default(),
            observers: Vec::new(),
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
        self.needs = needs;
    }

    /// The facts as they are now, if they differ from those returned before.
    /// Reading them anew also catches what no notification tells.
    pub fn changes(&mut self) -> Option<Snapshot> {
        let now = read(&self.needs);
        (now != self.seen).then(|| {
            self.seen.clone_from(&now);
            now
        })
    }
}

/// The notifications of the workspace that can change what `needs` asks about.
fn notifications(needs: &Needs) -> Vec<&'static NSNotificationName> {
    let mut names = Vec::new();
    // SAFETY: the names are constants that AppKit initialises before any code
    // of the process runs.
    unsafe {
        if needs.front_app {
            names.push(NSWorkspaceDidActivateApplicationNotification);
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

        assert_eq!(notifications(&front).len(), 1);
        assert_eq!(notifications(&running).len(), 2);
        assert!(read(&running).running_apps.is_empty());
    }
}
