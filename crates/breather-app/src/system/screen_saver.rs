//! Whether the screen saver runs, which macOS tells only as it starts and
//! stops. It counts as off until the first of these.

use std::cell::Cell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationSuspensionBehavior, ns_string,
};

struct Ivars {
    running: Cell<bool>,
    changed: Rc<dyn Fn()>,
}

impl Ivars {
    fn follow(&self, running: bool) {
        self.running.set(running);
        (self.changed)();
    }
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `SaverObserver`
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct SaverObserver;

    impl SaverObserver {
        #[unsafe(method(started:))]
        fn started(&self, _notification: &NSNotification) {
            self.ivars().follow(true);
        }

        #[unsafe(method(stopped:))]
        fn stopped(&self, _notification: &NSNotification) {
            self.ivars().follow(false);
        }
    }
);

/// Watches the screen saver until dropped.
pub struct ScreenSaver {
    observer: Retained<SaverObserver>,
}

impl ScreenSaver {
    /// The block API would hold these back while the app is not active.
    pub fn watch(mtm: MainThreadMarker, changed: Rc<dyn Fn()>) -> Self {
        let this = SaverObserver::alloc(mtm).set_ivars(Ivars {
            running: Cell::new(false),
            changed,
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let observer: Retained<SaverObserver> = unsafe { msg_send![super(this), init] };
        let center = NSDistributedNotificationCenter::defaultCenter();
        for (name, selector) in [
            (ns_string!("com.apple.screensaver.didstart"), sel!(started:)),
            (ns_string!("com.apple.screensaver.didstop"), sel!(stopped:)),
        ] {
            // SAFETY: both selectors take the notification, and the observer
            // is removed before it is freed.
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
        Self { observer }
    }

    pub fn running(&self) -> bool {
        self.observer.ivars().running.get()
    }
}

impl Drop for ScreenSaver {
    fn drop(&mut self) {
        // SAFETY: the observer is the object registered above.
        unsafe { NSDistributedNotificationCenter::defaultCenter().removeObserver(&self.observer) };
    }
}
