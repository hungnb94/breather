//! Tells the meter of the app time which app is in front.

use breather_core::config::AppRef;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSWorkspace, NSWorkspaceDidActivateApplicationNotification};

use super::presence::Observer;

/// The app in front. `None` for a process without a bundle id or a name.
pub fn current() -> Option<AppRef> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(AppRef {
        bundle_id: app.bundleIdentifier()?.to_string(),
        name: app.localizedName()?.to_string(),
    })
}

/// Runs `changed` each time another app comes to the front, for as long as the
/// observer lives.
pub fn observe(mtm: MainThreadMarker, changed: impl Fn() + 'static) -> Observer {
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: the name is a constant that AppKit initialises before any code
    // of the process runs.
    let name = unsafe { NSWorkspaceDidActivateApplicationNotification };
    Observer::on_main_queue(mtm, &center, name, changed)
}
