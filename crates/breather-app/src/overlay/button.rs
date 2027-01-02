//! The buttons of a break screen and of the question whether to start.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2_app_kit::NSButton;
use objc2_foundation::NSString;

use super::OverlayTarget;

/// A button without a title yet, which sends `action` to `target`.
pub(super) fn button(
    target: &OverlayTarget,
    action: Sel,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let target: &AnyObject = target;
    // SAFETY: the actions of `OverlayTarget` take the sender, and the target
    // outlives every panel.
    unsafe {
        NSButton::buttonWithTitle_target_action(&NSString::new(), Some(target), Some(action), mtm)
    }
}
