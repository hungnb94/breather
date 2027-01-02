//! The small panel that asks whether a due break may start.

use breather_core::engine::{Button, PromptView};
use breather_core::i18n::{Key, Language, clock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSColor, NSFont, NSLayoutAttribute, NSLineBreakMode, NSPanel,
    NSScreen, NSStackView, NSStatusWindowLevel, NSTextField, NSUserInterfaceLayoutOrientation,
    NSView, NSWindowCollectionBehavior, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::OverlayTarget;

const SIZE: NSSize = NSSize::new(360.0, 120.0);
/// Between the panel and the edges of the screen.
const MARGIN: f64 = 16.0;

define_class!(
    // SAFETY: `NSPanel` may be subclassed and `QuietPanel` does not implement
    // `Drop`.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    struct QuietPanel;

    impl QuietPanel {
        // A key typed for another app must never press Skip.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            false
        }
    }
);

/// The top right corner of a screen whose free part is `visible`.
fn corner(visible: NSRect, size: NSSize) -> NSPoint {
    NSPoint::new(
        visible.origin.x + visible.size.width - size.width - MARGIN,
        visible.origin.y + visible.size.height - size.height - MARGIN,
    )
}

fn window(mtm: MainThreadMarker) -> Retained<QuietPanel> {
    let this = QuietPanel::alloc(mtm).set_ivars(());
    let style = NSWindowStyleMask::Titled | NSWindowStyleMask::NonactivatingPanel;
    let frame = NSRect::new(NSPoint::ZERO, SIZE);
    // SAFETY: the signature is that of `NSPanel`'s initialiser.
    let window: Retained<QuietPanel> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: frame,
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: false,
        ]
    };
    // SAFETY: `Prompt` owns the window, so closing must not release it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setLevel(NSStatusWindowLevel);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    window.setHidesOnDeactivate(false);
    window.setWorksWhenModal(true);
    // The name stands in the panel. The title is still set, for VoiceOver.
    window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    window
}

/// Kept for the next question, as a button of it closes it.
pub struct Prompt {
    window: Retained<QuietPanel>,
    name: Retained<NSTextField>,
    countdown: Retained<NSTextField>,
    start: Retained<NSButton>,
    postpone: Retained<NSButton>,
    skip: Retained<NSButton>,
}

impl Prompt {
    pub fn new(target: &OverlayTarget, mtm: MainThreadMarker) -> Self {
        let button = |action: Sel| {
            let target: &AnyObject = target;
            // SAFETY: the actions of `OverlayTarget` take the sender, and the
            // target outlives the panel.
            unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::new(),
                    Some(target),
                    Some(action),
                    mtm,
                )
            }
        };
        let name = NSTextField::labelWithString(&NSString::new(), mtm);
        name.setFont(Some(&NSFont::boldSystemFontOfSize(15.0)));
        name.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        let prompt = Self {
            window: window(mtm),
            name,
            countdown: NSTextField::labelWithString(&NSString::new(), mtm),
            start: button(sel!(startAsked:)),
            postpone: button(sel!(postponeAsked:)),
            skip: button(sel!(skipAsked:)),
        };
        prompt
            .start
            .setBezelColor(Some(&NSColor::controlAccentColor()));
        prompt.lay_out(mtm);
        prompt
    }

    fn lay_out(&self, mtm: MainThreadMarker) {
        let buttons = NSStackView::new(mtm);
        buttons.setSpacing(8.0);
        for button in [&self.start, &self.postpone, &self.skip] {
            buttons.addArrangedSubview(button);
        }
        let column = NSStackView::new(mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::CenterX);
        column.setSpacing(8.0);
        let rows: [&NSView; 3] = [&self.name, &self.countdown, &buttons];
        for row in rows {
            column.addArrangedSubview(row);
        }
        self.name
            .widthAnchor()
            .constraintLessThanOrEqualToConstant(SIZE.width - 2.0 * MARGIN)
            .setActive(true);
        let Some(content) = self.window.contentView() else {
            return;
        };
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(&column);
        column
            .centerXAnchor()
            .constraintEqualToAnchor(&content.centerXAnchor())
            .setActive(true);
        column
            .centerYAnchor()
            .constraintEqualToAnchor(&content.centerYAnchor())
            .setActive(true);
    }

    /// Shows the question, or brings the one on screen up to date.
    pub fn show(&self, view: &PromptView, language: Language) {
        let set = |field: &NSTextField, value: &str| {
            field.setStringValue(&NSString::from_str(value));
        };
        set(&self.name, &view.name);
        let time = clock(view.remaining);
        set(
            &self.countdown,
            &language.format(Key::StartsIn, &[("time", &time)]),
        );
        self.window.setTitle(&NSString::from_str(&view.name));
        for (button, key, state) in [
            (&self.start, Key::StartBreak, Button::Enabled),
            (&self.postpone, Key::Postpone, view.postpone),
            (&self.skip, Key::Skip, view.skip),
        ] {
            button.setTitle(&NSString::from_str(language.text(key)));
            button.setHidden(state == Button::Hidden);
            button.setEnabled(state == Button::Enabled);
        }
        if !self.window.isVisible() {
            if let Some(screen) = NSScreen::mainScreen(self.window.mtm()) {
                let place = corner(screen.visibleFrame(), self.window.frame().size);
                self.window.setFrameOrigin(place);
            }
            self.window.orderFrontRegardless();
        }
    }

    pub fn hide(&self) {
        self.window.orderOut(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::ClassType;

    #[test]
    fn the_panel_never_takes_the_keyboard() {
        // SAFETY: the method reads nothing of the panel, which therefore is
        // only allocated and then leaked, as a window needs the main thread
        // to be set up.
        let takes: bool = unsafe {
            let panel: *mut AnyObject = msg_send![QuietPanel::class(), alloc];
            msg_send![panel, canBecomeKeyWindow]
        };

        assert!(!takes);
    }

    #[test]
    fn the_panel_sits_in_the_top_right_corner() {
        let visible = NSRect::new(NSPoint::new(100.0, 50.0), NSSize::new(1000.0, 700.0));

        assert_eq!(corner(visible, SIZE), NSPoint::new(724.0, 614.0));
    }
}
