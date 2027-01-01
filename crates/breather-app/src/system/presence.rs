use std::ptr::NonNull;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceScreensDidSleepNotification,
    NSWorkspaceScreensDidWakeNotification, NSWorkspaceWillSleepNotification,
};
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSOperationQueue,
    NSSystemClockDidChangeNotification, NSSystemTimeZoneDidChangeNotification, NSTimeZone,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Going to sleep, or the screens switched off.
    Away,
    Woke,
    /// The wall clock was set, or the time zone changed.
    ClockChanged,
}

/// Calls `on_signal` on the main thread for the rest of the process.
pub fn observe(mtm: MainThreadMarker, on_signal: impl Fn(Signal) + Clone + 'static) {
    let workspace = NSWorkspace::sharedWorkspace().notificationCenter();
    let general = NSNotificationCenter::defaultCenter();
    // SAFETY: the names are constants that AppKit and Foundation initialise
    // before any code of the process runs.
    let sources = unsafe {
        [
            (&workspace, NSWorkspaceWillSleepNotification, Signal::Away),
            (
                &workspace,
                NSWorkspaceScreensDidSleepNotification,
                Signal::Away,
            ),
            (&workspace, NSWorkspaceDidWakeNotification, Signal::Woke),
            (
                &workspace,
                NSWorkspaceScreensDidWakeNotification,
                Signal::Woke,
            ),
            (
                &general,
                NSSystemClockDidChangeNotification,
                Signal::ClockChanged,
            ),
            (
                &general,
                NSSystemTimeZoneDidChangeNotification,
                Signal::ClockChanged,
            ),
        ]
    };
    for (center, name, signal) in sources {
        let on_signal = on_signal.clone();
        on_main_queue(mtm, center, name, move || {
            if signal == Signal::ClockChanged {
                NSTimeZone::resetSystemTimeZone();
            }
            on_signal(signal);
        });
    }
}

/// Runs `action` on the main thread each time `name` is posted to `center`.
/// The observer is never removed. `action` need not be `Send`: the marker
/// keeps it on the thread that made it.
pub fn on_main_queue(
    _mtm: MainThreadMarker,
    center: &NSNotificationCenter,
    name: &NSNotificationName,
    action: impl Fn() + 'static,
) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| action());
    // SAFETY: the block is made on the main thread, which the marker proves,
    // and the main queue runs it there only, so it need not be sendable.
    unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        );
    }
}
