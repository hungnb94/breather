use std::cell::Cell;
use std::ffi::c_int;
use std::ptr::NonNull;
use std::rc::Rc;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceScreensDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_core_graphics::CGSessionCopyCurrentDictionary;
use objc2_foundation::{
    NSDictionary, NSDistributedNotificationCenter, NSNotification, NSNotificationCenter,
    NSNotificationName, NSNotificationSuspensionBehavior, NSNumber, NSOperationQueue,
    NSSystemClockDidChangeNotification, NSSystemTimeZoneDidChangeNotification, NSTimeZone,
    ns_string,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Going to sleep, the screens switched off, or the screen was locked.
    Away,
    Woke,
    /// The wall clock was set, or the time zone changed.
    ClockChanged,
}

/// What takes the user's view of the screen away or gives it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Change {
    ScreensOff,
    ScreensOn,
    Locked,
    Unlocked,
}

/// The user is away while either holds, as a locked screen can stay lit.
#[derive(Debug, Clone, Copy, Default)]
struct Absence {
    screens_off: bool,
    locked: bool,
}

impl Absence {
    /// macOS may not send the unlock that ends a sleep, so the session is
    /// asked once the screens are back.
    fn correct(&mut self, change: Change, session_locked: impl FnOnce() -> Option<bool>) {
        if change == Change::ScreensOn
            && let Some(locked) = session_locked()
        {
            self.locked = locked;
        }
    }

    fn is_away(self) -> bool {
        self.screens_off || self.locked
    }

    fn follow(&mut self, change: Change) -> Option<Signal> {
        match change {
            Change::ScreensOff => self.screens_off = true,
            Change::ScreensOn => self.screens_off = false,
            Change::Locked => self.locked = true,
            Change::Unlocked => self.locked = false,
        }
        match change {
            Change::ScreensOff | Change::Locked => Some(Signal::Away),
            Change::ScreensOn | Change::Unlocked => (!self.is_away()).then_some(Signal::Woke),
        }
    }
}

/// Whether the screen of this login session is locked. `None` outside a
/// session with a screen.
fn session_locked() -> Option<bool> {
    let session = CGSessionCopyCurrentDictionary()?;
    let session: &AnyObject = (*session).as_ref();
    let session = session.downcast_ref::<NSDictionary>()?;
    // macOS leaves the key out while the screen is not locked.
    let locked = session.objectForKey(ns_string!("CGSSessionScreenIsLocked"));
    Some(locked.is_some_and(|value| {
        value
            .downcast_ref::<NSNumber>()
            .is_some_and(NSNumber::boolValue)
    }))
}

#[link(name = "CoreGraphics", kind = "framework")]
// SAFETY: the signatures are those of CoreGraphics. Both functions take and
// return plain values, so no call of them can be unsound.
unsafe extern "C" {
    safe fn CGMainDisplayID() -> u32;
    safe fn CGDisplayIsAsleep(display: u32) -> c_int;
}

/// What already holds when the app starts, as no notification tells it then.
fn absence_at_launch() -> Absence {
    Absence {
        screens_off: CGDisplayIsAsleep(CGMainDisplayID()) != 0,
        locked: session_locked().unwrap_or(false),
    }
}

type Heard = Rc<dyn Fn(Change)>;

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `LockObserver`
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Heard]
    struct LockObserver;

    impl LockObserver {
        #[unsafe(method(locked:))]
        fn locked(&self, _notification: &NSNotification) {
            (self.ivars())(Change::Locked);
        }

        #[unsafe(method(unlocked:))]
        fn unlocked(&self, _notification: &NSNotification) {
            (self.ivars())(Change::Unlocked);
        }
    }
);

/// macOS tells only through distributed notifications that the screen was
/// locked. The block API would hold them back while the app is not active.
fn observe_lock(mtm: MainThreadMarker, heard: Heard) {
    let this = LockObserver::alloc(mtm).set_ivars(heard);
    // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
    let observer: Retained<LockObserver> = unsafe { msg_send![super(this), init] };
    let center = NSDistributedNotificationCenter::defaultCenter();
    for (name, selector) in [
        (ns_string!("com.apple.screenIsLocked"), sel!(locked:)),
        (ns_string!("com.apple.screenIsUnlocked"), sel!(unlocked:)),
    ] {
        // SAFETY: both selectors take the notification, and the observer is
        // never freed.
        unsafe {
            center.addObserver_selector_name_object_suspensionBehavior(
                &observer,
                selector,
                Some(name),
                None,
                NSNotificationSuspensionBehavior::DeliverImmediately,
            );
        }
    }
    // The center does not keep its observers alive.
    std::mem::forget(observer);
}

/// Calls `on_signal` on the main thread for the rest of the process, and at
/// once with `Away` when the user is away already.
pub fn observe(mtm: MainThreadMarker, on_signal: impl Fn(Signal) + Clone + 'static) {
    let at_launch = absence_at_launch();
    let absence = Cell::new(at_launch);
    let presence = on_signal.clone();
    let heard: Heard = Rc::new(move |change| {
        let mut now = absence.get();
        now.correct(change, session_locked);
        let signal = now.follow(change);
        absence.set(now);
        if let Some(signal) = signal {
            presence(signal);
        }
    });
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the names are constants that AppKit initialises before any code
    // of the process runs.
    let screens = unsafe {
        [
            (NSWorkspaceWillSleepNotification, Change::ScreensOff),
            (NSWorkspaceScreensDidSleepNotification, Change::ScreensOff),
            (NSWorkspaceDidWakeNotification, Change::ScreensOn),
            (NSWorkspaceScreensDidWakeNotification, Change::ScreensOn),
        ]
    };
    for (name, change) in screens {
        let heard = Rc::clone(&heard);
        on_main_queue(mtm, &workspace, name, move || heard(change));
    }
    observe_lock(mtm, heard);
    let general = NSNotificationCenter::defaultCenter();
    // SAFETY: the names are constants that Foundation initialises before any
    // code of the process runs.
    let clock = unsafe {
        [
            NSSystemClockDidChangeNotification,
            NSSystemTimeZoneDidChangeNotification,
        ]
    };
    for name in clock {
        let on_signal = on_signal.clone();
        on_main_queue(mtm, &general, name, move || {
            NSTimeZone::resetSystemTimeZone();
            on_signal(Signal::ClockChanged);
        });
    }
    if at_launch.is_away() {
        on_signal(Signal::Away);
    }
}

/// An observer that is removed when dropped.
pub struct Observer {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
}

impl Observer {
    /// Like `on_main_queue`, for as long as the observer lives.
    pub fn on_main_queue(
        mtm: MainThreadMarker,
        center: &Retained<NSNotificationCenter>,
        name: &NSNotificationName,
        action: impl Fn() + 'static,
    ) -> Self {
        Self {
            center: center.clone(),
            token: add_observer(mtm, center, name, action),
        }
    }
}

impl Drop for Observer {
    fn drop(&mut self) {
        let token: &ProtocolObject<dyn NSObjectProtocol> = &self.token;
        // SAFETY: the token is what this center returned for the observer.
        unsafe { self.center.removeObserver(token.as_ref()) };
    }
}

/// Runs `action` on the main thread each time `name` is posted to `center`.
/// The observer is never removed. `action` need not be `Send`: the marker
/// keeps it on the thread that made it.
pub fn on_main_queue(
    mtm: MainThreadMarker,
    center: &NSNotificationCenter,
    name: &NSNotificationName,
    action: impl Fn() + 'static,
) {
    // The center keeps the observer alive once the token is dropped.
    add_observer(mtm, center, name, action);
}

/// The token is what removes the observer again.
fn add_observer(
    _mtm: MainThreadMarker,
    center: &NSNotificationCenter,
    name: &NSNotificationName,
    action: impl Fn() + 'static,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| action());
    // SAFETY: the block is made on the main thread, which the marker proves,
    // and the main queue runs it there only, so it need not be sendable.
    unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missed_unlock_is_made_up_when_the_screens_come_back() {
        let mut absence = Absence::default();
        absence.follow(Change::Locked);
        absence.follow(Change::ScreensOff);

        absence.correct(Change::ScreensOn, || Some(false));

        assert_eq!(absence.follow(Change::ScreensOn), Some(Signal::Woke));
    }

    #[test]
    fn a_screen_still_locked_on_wake_keeps_the_user_away() {
        let mut absence = Absence::default();
        absence.follow(Change::ScreensOff);

        absence.correct(Change::ScreensOn, || Some(true));

        assert_eq!(absence.follow(Change::ScreensOn), None);
        absence.correct(Change::Locked, || unreachable!("only on wake"));
        absence.correct(Change::ScreensOn, || None);
        assert!(absence.locked);
    }

    #[test]
    fn a_start_behind_a_dark_or_locked_screen_ends_like_any_absence() {
        for (screens_off, locked, ends) in [
            (true, false, Change::ScreensOn),
            (false, true, Change::Unlocked),
        ] {
            let mut absence = Absence {
                screens_off,
                locked,
            };

            assert!(absence.is_away());
            assert_eq!(absence.follow(ends), Some(Signal::Woke));
        }
    }

    #[test]
    fn the_user_is_back_once_the_screen_is_lit_and_unlocked() {
        use Change::{Locked, ScreensOff, ScreensOn, Unlocked};
        let away = Some(Signal::Away);
        let back = Some(Signal::Woke);
        for changes in [
            [
                (Locked, away),
                (ScreensOff, away),
                (ScreensOn, None),
                (Unlocked, back),
            ],
            [
                (ScreensOff, away),
                (Locked, away),
                (Unlocked, None),
                (ScreensOn, back),
            ],
        ] {
            let mut absence = Absence::default();
            for (change, signal) in changes {
                assert_eq!(absence.follow(change), signal, "{change:?}");
            }
        }
    }
}
