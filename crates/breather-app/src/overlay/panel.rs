use breather_core::displays::{Frame, Overlay};
use breather_core::engine::{BreakView, Button};
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSApplication,
    NSBackingStoreType, NSButton, NSColor, NSEvent, NSEventModifierFlags, NSFont,
    NSFontWeightRegular, NSLayoutAttribute, NSPanel, NSStackView, NSStatusWindowLevel, NSTextField,
    NSUserInterfaceLayoutOrientation, NSView, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::{OverlayTarget, PanelText};

define_class!(
    // SAFETY: `NSPanel` may be subclassed and `BreakPanel` does not implement
    // `Drop`.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    struct BreakPanel;

    impl BreakPanel {
        // A borderless panel refuses the keyboard unless it says otherwise.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        // The app is not active under a nonactivating panel, so its menu may
        // not get Cmd+Q. The user must always be able to quit.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            let quit = event.modifierFlags().contains(NSEventModifierFlags::Command)
                && event
                    .charactersIgnoringModifiers()
                    .is_some_and(|keys| keys.to_string() == "q");
            if quit {
                NSApplication::sharedApplication(self.mtm()).terminate(None);
            }
            // SAFETY: the signature is that of `NSPanel`'s method.
            quit || unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }
    }
);

fn rect(frame: Frame) -> NSRect {
    NSRect::new(
        NSPoint::new(frame.x, frame.y),
        NSSize::new(frame.width, frame.height),
    )
}

fn label(size: f64, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::new(), mtm);
    // SAFETY: the weight is a constant that AppKit initialises before any code
    // of the process runs.
    let weight = unsafe { NSFontWeightRegular };
    label.setFont(Some(&NSFont::monospacedDigitSystemFontOfSize_weight(
        size, weight,
    )));
    label
}

/// The overlay of one screen.
pub struct Panel {
    overlay: Overlay,
    window: Retained<BreakPanel>,
    name: Retained<NSTextField>,
    countdown: Retained<NSTextField>,
    lock: Retained<NSTextField>,
    postpone: Retained<NSButton>,
    skip: Retained<NSButton>,
    end_early: Retained<NSButton>,
}

impl Panel {
    pub fn open(overlay: Overlay, target: &OverlayTarget, mtm: MainThreadMarker) -> Self {
        let this = BreakPanel::alloc(mtm).set_ivars(());
        let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
        // SAFETY: the signature is that of `NSPanel`'s initialiser.
        let window: Retained<BreakPanel> = unsafe {
            msg_send![
                super(this),
                initWithContentRect: rect(overlay.frame),
                styleMask: style,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        // SAFETY: `Panel` owns the window, so closing must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setLevel(NSStatusWindowLevel);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        window.setHidesOnDeactivate(false);
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
            0.08, 0.08, 0.12, 0.95,
        )));
        // SAFETY: the name is a constant that AppKit initialises before any
        // code of the process runs.
        let dark = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua });
        window.setAppearance(dark.as_deref());

        let button = |action: Sel| {
            let target: &AnyObject = target;
            // SAFETY: the actions of `OverlayTarget` take the sender, and the
            // target outlives every panel.
            unsafe {
                NSButton::buttonWithTitle_target_action(
                    &NSString::new(),
                    Some(target),
                    Some(action),
                    mtm,
                )
            }
        };
        let panel = Self {
            overlay,
            name: label(34.0, mtm),
            countdown: label(96.0, mtm),
            lock: label(15.0, mtm),
            postpone: button(sel!(postpone:)),
            skip: button(sel!(skip:)),
            end_early: button(sel!(endEarly:)),
            window,
        };
        panel.lay_out(mtm);
        panel
    }

    fn lay_out(&self, mtm: MainThreadMarker) {
        let buttons = NSStackView::new(mtm);
        buttons.setSpacing(16.0);
        for button in [&self.postpone, &self.skip, &self.end_early] {
            buttons.addArrangedSubview(button);
        }
        let column = NSStackView::new(mtm);
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::CenterX);
        column.setSpacing(24.0);
        let rows: [&NSView; 4] = [&self.name, &self.countdown, &buttons, &self.lock];
        for row in rows {
            column.addArrangedSubview(row);
        }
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

    pub fn overlay(&self) -> Overlay {
        self.overlay
    }

    /// Puts the overlay on screen without activating the app.
    pub fn show(&self, take_keyboard: bool) {
        self.window.orderFrontRegardless();
        if take_keyboard {
            self.window.makeKeyWindow();
        }
    }

    pub fn move_to(&mut self, overlay: Overlay) {
        self.overlay = overlay;
        self.window.setFrame_display(rect(overlay.frame), true);
    }

    pub fn update(&self, view: &BreakView, language: Language) {
        let text = PanelText::new(view, language);
        let set = |field: &NSTextField, value: &str| {
            field.setStringValue(&NSString::from_str(value));
        };
        set(&self.name, &view.name);
        set(&self.countdown, &text.countdown);
        set(&self.lock, text.lock.as_deref().unwrap_or_default());
        for (button, key, state) in [
            (&self.postpone, Key::Postpone, view.postpone),
            (&self.skip, Key::Skip, view.skip),
            (&self.end_early, Key::EndBreak, view.end_early),
        ] {
            button.setTitle(&NSString::from_str(language.text(key)));
            button.setHidden(state == Button::Hidden);
            button.setEnabled(state == Button::Enabled);
        }
    }

    pub fn close(&self) {
        self.window.orderOut(None);
    }
}
