//! The buttons of a break screen and of the question whether to start.

use breather_core::config::dimmed;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSButton, NSButtonType, NSColor, NSColorSpace};
use objc2_foundation::{NSRect, NSSize, NSString};

use super::OverlayTarget;

/// On a fill no brighter than this, white text has a contrast of 4.7:1.
const FILL_LUMINANCE: f64 = 0.17;
const HEIGHT_PADDING: f64 = 8.0;
const DISABLED_ALPHA: f64 = 0.4;
const PRESSED_ALPHA: f64 = 0.75;

define_class!(
    // SAFETY: `NSButton` may be subclassed and `MainButton` does not implement
    // `Drop`.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    struct MainButton;

    impl MainButton {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, dirty: NSRect) {
            self.fill();
            // SAFETY: the signature is that of `NSButton`'s method.
            unsafe { msg_send![super(self), drawRect: dirty] }
        }

        // A button that updates its layer instead is never asked to draw.
        #[unsafe(method(wantsUpdateLayer))]
        fn wants_update_layer(&self) -> bool {
            false
        }

        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            // SAFETY: the signature is that of `NSButton`'s method.
            padded(unsafe { msg_send![super(self), intrinsicContentSize] })
        }
    }
);

impl MainButton {
    fn fill(&self) {
        let alpha = if !self.isEnabled() {
            DISABLED_ALPHA
        } else if self.isHighlighted() {
            PRESSED_ALPHA
        } else {
            1.0
        };
        under_white(&NSColor::controlAccentColor())
            .colorWithAlphaComponent(alpha)
            .setFill();
        let bounds = self.bounds();
        let radius = bounds.size.height / 2.0;
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, radius, radius).fill();
    }
}

/// The size of a button around a title of size `title`, with room for its
/// round ends.
fn padded(title: NSSize) -> NSSize {
    let height = title.height + HEIGHT_PADDING;
    NSSize::new(title.width + height, height)
}

fn under_white(color: &NSColor) -> Retained<NSColor> {
    let Some(color) = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()) else {
        return NSColor::blackColor();
    };
    let parts = [
        color.redComponent(),
        color.greenComponent(),
        color.blueComponent(),
    ];
    let [red, green, blue] = dimmed(parts, FILL_LUMINANCE);
    NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)
}

/// A button that stands out in the accent color, also in a window without the
/// keyboard, where AppKit draws no accent on a bezel.
pub(super) fn main_button(
    target: &OverlayTarget,
    action: Sel,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let this = MainButton::alloc(mtm).set_ivars(());
    // SAFETY: `initWithFrame:` is an initialiser of `NSButton`.
    let button: Retained<MainButton> =
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    button.setButtonType(NSButtonType::MomentaryPushIn);
    button.setBordered(false);
    button.setContentTintColor(Some(&NSColor::whiteColor()));
    let target: &AnyObject = target;
    // SAFETY: the actions of `OverlayTarget` take the sender, and the target
    // outlives every panel.
    unsafe {
        button.setTarget(Some(target));
        button.setAction(Some(action));
    }
    button.into_super()
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::luminance;
    use objc2::ClassType;

    #[test]
    fn the_class_registers() {
        let _ = MainButton::class();
    }

    #[test]
    fn a_main_button_leaves_room_around_its_title() {
        let size = padded(NSSize::new(60.0, 16.0));

        assert_eq!(size, NSSize::new(84.0, 24.0));
    }

    #[test]
    fn white_can_be_read_on_a_main_button_whatever_the_accent_color_is() {
        let accents = [
            NSColor::systemBlueColor(),
            NSColor::systemPurpleColor(),
            NSColor::systemPinkColor(),
            NSColor::systemRedColor(),
            NSColor::systemOrangeColor(),
            NSColor::systemYellowColor(),
            NSColor::systemGreenColor(),
            NSColor::systemGrayColor(),
            NSColor::whiteColor(),
        ];

        for accent in accents {
            let fill = under_white(&accent);
            let fill = [
                fill.redComponent(),
                fill.greenComponent(),
                fill.blueComponent(),
            ];
            let contrast = 1.05 / (luminance(fill) + 0.05);
            assert!(contrast >= 4.5, "{accent:?}: {contrast}");
        }
    }
}
