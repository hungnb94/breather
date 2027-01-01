use std::cell::OnceCell;
use std::sync::atomic::{AtomicU64, Ordering};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use super::Failure;
use super::report::Reporter;

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `Presenter` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    struct Presenter;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Presenter {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl UNUserNotificationCenterDelegate for Presenter {
        // Without this, nothing shows while a window of the app is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            completion: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            completion
                .call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
        }
    }
);

#[derive(Default)]
pub struct Notifications {
    presenter: OnceCell<Retained<Presenter>>,
}

impl Notifications {
    /// The system's center, which exists only for an app in a bundle: asking
    /// for it anywhere else ends the process.
    fn center(&self) -> Result<Retained<UNUserNotificationCenter>, Failure> {
        if NSBundle::mainBundle().bundleIdentifier().is_none() {
            return Err(Failure::NotInBundle);
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let presenter = self.presenter.get_or_init(|| {
            let this = Presenter::alloc().set_ivars(());
            // SAFETY: `init` of `NSObject` takes no arguments and returns
            // `Self`.
            unsafe { msg_send![super(this), init] }
        });
        center.setDelegate(Some(ProtocolObject::from_ref(&**presenter)));
        Ok(center)
    }

    /// Asks the user to allow notifications, which macOS does only once. A
    /// refusal shows when one is sent.
    pub fn ask_permission(&self) {
        let Ok(center) = self.center() else {
            return;
        };
        let answered = RcBlock::new(|_: Bool, _: *mut NSError| {});
        center.requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert,
            &answered,
        );
    }

    /// Hands the notification to macOS. A refusal is reported later.
    pub fn send(&self, title: &str, body: &str, reporter: Reporter) -> Result<(), Failure> {
        static SENT: AtomicU64 = AtomicU64::new(0);
        let center = self.center()?;
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        let id = format!("action-{}", SENT.fetch_add(1, Ordering::Relaxed));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&id),
            &content,
            None,
        );
        let done = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: macOS passes null or an error that lives during the call.
            if let Some(error) = unsafe { error.as_ref() } {
                let error = error.localizedDescription().to_string();
                reporter.fail(Failure::Notification(error));
            }
        });
        center.addNotificationRequest_withCompletionHandler(&request, Some(&done));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::report::Reports;
    use breather_core::config::{ActionId, BreakId};

    #[test]
    fn outside_a_bundle_a_notification_fails_instead_of_crashing() {
        let reporter = Reports::default().reporter((BreakId(1), ActionId(1)));

        let sent = Notifications::default().send("title", "body", reporter);

        assert_eq!(sent, Err(Failure::NotInBundle));
    }
}
