//! Which apps are in front and running.

use breather_core::config::AppRef;
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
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

/// The running apps a rule can be about, by name. Apps in the menu bar are
/// among them, processes that show nothing are not.
pub fn choosable() -> Vec<AppRef> {
    let running = NSWorkspace::sharedWorkspace().runningApplications();
    let apps = running.iter().filter_map(|app| {
        if app.activationPolicy() == NSApplicationActivationPolicy::Prohibited {
            return None;
        }
        Some(AppRef {
            bundle_id: app.bundleIdentifier()?.to_string(),
            name: app.localizedName()?.to_string(),
        })
    });
    by_name(apps.collect())
}

/// In the order of their names, each bundle once.
fn by_name(mut apps: Vec<AppRef>) -> Vec<AppRef> {
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.bundle_id.clone()));
    apps.dedup_by(|a, b| a.bundle_id == b.bundle_id);
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_are_listed_by_name_and_once() {
        let app = |bundle_id: &str, name: &str| AppRef {
            bundle_id: bundle_id.to_owned(),
            name: name.to_owned(),
        };

        let listed = by_name(vec![app("z", "Zoom"), app("a", "arc"), app("z", "Zoom")]);

        assert_eq!(listed, [app("a", "arc"), app("z", "Zoom")]);
    }
}
