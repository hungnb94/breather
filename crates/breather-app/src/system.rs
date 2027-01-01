pub mod apps;
pub mod calendar;
pub mod clock;
pub mod conditions;
pub mod front_app;
pub mod full_screen;
pub mod hotkeys;
pub mod idle;
pub mod login_item;
pub mod presence;
pub mod screen_saver;
pub mod screens;
pub mod timer;

use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSLocale, NSNotificationCenter,
    NSNotificationSuspensionBehavior, NSOperationQueue, NSString,
};

const SHOW_REQUEST: &str = "io.github.hungnb94.breather.show";

/// Where the configuration lives. `None` without a home directory.
pub fn data_dir() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Library/Application Support/Breather"))
}

/// Held for as long as this process is the only Breather.
pub struct InstanceLock {
    _file: File,
}

/// `None` when another instance holds the lock, so that two processes never
/// overwrite each other's configuration.
pub fn lock_instance(dir: &Path) -> io::Result<Option<InstanceLock>> {
    fs::create_dir_all(dir)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("instance.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(InstanceLock { _file: file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Asks the instance that holds the lock to come forward.
pub fn ask_running_instance_to_show() {
    let name = NSString::from_str(SHOW_REQUEST);
    // SAFETY: there is no user info, so nothing has to be property-list typed.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter()
            .postNotificationName_object_userInfo_deliverImmediately(&name, None, None, true);
    }
}

/// Calls `selector` on `observer` when a second instance asks to be shown.
///
/// # Safety
///
/// `selector` must name a method of `observer` that takes one notification, and
/// `observer` must stay alive for the rest of the process.
pub unsafe fn observe_show_requests(observer: &AnyObject, selector: Sel) {
    let name = NSString::from_str(SHOW_REQUEST);
    // SAFETY: the caller guarantees the selector and the observer's lifetime.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter()
            .addObserver_selector_name_object_suspensionBehavior(
                observer,
                selector,
                Some(&name),
                None,
                NSNotificationSuspensionBehavior::DeliverImmediately,
            );
    }
}

/// Posts the notification `name` on the main thread without waiting for it.
pub fn post_on_main(name: &'static str) {
    let post = RcBlock::new(move || {
        let name = NSString::from_str(name);
        // SAFETY: there is no object and no user info.
        unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(&name, None) };
    });
    // SAFETY: the block captures only a static text, so it can run on any
    // thread.
    unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&post) };
}

pub fn show_dock_icon(shown: bool, mtm: MainThreadMarker) {
    let policy = if shown {
        NSApplicationActivationPolicy::Regular
    } else {
        NSApplicationActivationPolicy::Accessory
    };
    NSApplication::sharedApplication(mtm).setActivationPolicy(policy);
}

/// The system's languages as BCP 47 tags, most preferred first.
pub fn preferred_languages() -> Vec<String> {
    NSLocale::preferredLanguages()
        .iter()
        .map(|language| language.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_holder_of_the_instance_lock() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Breather");

        let first = lock_instance(&folder).unwrap();

        assert!(first.is_some());
        assert!(lock_instance(&folder).unwrap().is_none());
        drop(first);
        assert!(lock_instance(&folder).unwrap().is_some());
    }
}
