//! Which apps are in front and running.

use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_foundation::NSString;

/// The bundle id of the app in front.
pub fn front() -> Option<String> {
    let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
    Some(app.bundleIdentifier()?.to_string())
}

/// Those of `bundle_ids` that have a running app, apps without a window among
/// them.
pub fn running(bundle_ids: &[String]) -> Vec<String> {
    let runs = |id: &&String| {
        let id = NSString::from_str(id);
        !NSRunningApplication::runningApplicationsWithBundleIdentifier(&id).is_empty()
    };
    bundle_ids.iter().filter(runs).cloned().collect()
}
