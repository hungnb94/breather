//! The buttons of a break screen and of the question whether to start.

use breather_core::config::dimmed;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSButton, NSButtonType, NSColor, NSColorSpace};
use objc2_foundation::{NSRect, NSSize};

use super::OverlayTarget;

/// On a fill no brighter than this, white text has a contrast of 4.7:1.
const FILL_LUMINANCE: f64 = 0.17;
/// The height of a button for each point of the height of its title.
const HEIGHT_PER_TITLE: f64 = 1.75;
const DISABLED_ALPHA: f64 = 0.4;
const PRESSED_ALPHA: f64 = 0.75;
/// How much of the label color fills a button that does not stand out.
const PLAIN_ALPHA: f64 = 0.14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Emphasis {
    /// Filled in the accent color.
    Main,
    /// Filled in a shade of the text color of its window.
    Plain,
}

define_class!(
    // SAFETY: `NSButton` may be subclassed and `RoundButton` does not implement
    // `Drop`.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Emphasis]
    struct RoundButton;

    impl RoundButton {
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

        #[unsafe(method(drawFocusRingMask))]
        fn draw_focus_ring_mask(&self) {
            self.outline().fill();
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn focus_ring_mask_bounds(&self) -> NSRect {
            self.bounds()
        }
    }
);

impl RoundButton {
    /// The shape of the button, with round ends.
    fn outline(&self) -> Retained<NSBezierPath> {
        let bounds = self.bounds();
        let radius = bounds.size.height / 2.0;
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, radius, radius)
    }

    fn fill(&self) {
        let (color, alpha, pressed) = match self.ivars() {
            Emphasis::Main => (
                under_white(&NSColor::controlAccentColor()),
                1.0,
                PRESSED_ALPHA,
            ),
            Emphasis::Plain => (NSColor::labelColor(), PLAIN_ALPHA, 2.0 * PLAIN_ALPHA),
        };
        let alpha = if !self.isEnabled() {
            alpha * DISABLED_ALPHA
        } else if self.isHighlighted() {
            pressed
        } else {
            alpha
        };
        color.colorWithAlphaComponent(alpha).setFill();
        self.outline().fill();
    }
}

/// The size of a button around a title of size `title`, with room for its
/// round ends.
fn padded(title: NSSize) -> NSSize {
    let height = (title.height * HEIGHT_PER_TITLE).round();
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
    round_button(Emphasis::Main, target, action, mtm)
}

/// A button in the shape of the main one that does not stand out.
pub(super) fn button(
    target: &OverlayTarget,
    action: Sel,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    round_button(Emphasis::Plain, target, action, mtm)
}

/// A button without a title yet, which sends `action` to `target`.
fn round_button(
    emphasis: Emphasis,
    target: &OverlayTarget,
    action: Sel,
    mtm: MainThreadMarker,
) -> Retained<NSButton> {
    let this = RoundButton::alloc(mtm).set_ivars(emphasis);
    // SAFETY: `initWithFrame:` is an initialiser of `NSButton`.
    let button: Retained<RoundButton> =
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    button.setButtonType(NSButtonType::MomentaryPushIn);
    button.setBordered(false);
    let title = match emphasis {
        Emphasis::Main => NSColor::whiteColor(),
        Emphasis::Plain => NSColor::labelColor(),
    };
    button.setContentTintColor(Some(&title));
    let target: &AnyObject = target;
    // SAFETY: the actions of `OverlayTarget` take the sender, and the target
    // outlives every panel.
    unsafe {
        button.setTarget(Some(target));
        button.setAction(Some(action));
    }
    button.into_super()
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::luminance;
    use objc2::ClassType;

    #[test]
    fn the_class_registers() {
        let _ = RoundButton::class();
    }

    #[test]
    fn a_button_leaves_room_around_its_title() {
        let size = padded(NSSize::new(60.0, 16.0));

        assert_eq!(size, NSSize::new(88.0, 28.0));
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
