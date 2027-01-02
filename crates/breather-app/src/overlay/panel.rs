use std::cell::Cell;
use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use breather_core::config::{Appearance, Background, dimmed};
use breather_core::displays::Overlay;
use breather_core::engine::{BreakView, Button};
use breather_core::i18n::{Key, Language};
use breather_core::theme::Scene;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAnimatablePropertyContainer, NSAnimationContext, NSAppearance, NSAppearanceCustomization,
    NSAppearanceNameDarkAqua, NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSBox,
    NSBoxType, NSButton, NSColor, NSColorSpace, NSControlSize, NSEvent, NSEventModifierFlags,
    NSFont, NSFontWeightRegular, NSLayoutAttribute, NSLayoutConstraint, NSPanel, NSStackView,
    NSStatusWindowLevel, NSTextField, NSTitlePosition, NSUserInterfaceLayoutOrientation, NSView,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowOcclusionState,
    NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSString};

use super::backdrop::{backdrop, has_light_text, text_appearance};
use super::loads::{Loaded, Loads};
use super::picture::Arrival;
use super::progress::{Progress, Shape};
use super::stage::Stage;
use super::{OverlayTarget, PanelText};
use crate::system::screens::rect;
use crate::system::timer::{self, Repeat};

define_class!(
    // SAFETY: `NSPanel` may be subclassed and `BreakPanel` does not implement
    // `Drop`.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    pub(super) struct BreakPanel;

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

fn animate_alpha(window: &Retained<BreakPanel>, alpha: f64, length: Duration) {
    let window = window.clone();
    let changes = RcBlock::new(move |context: NonNull<NSAnimationContext>| {
        // SAFETY: AppKit passes the current context, which lives during the
        // call.
        unsafe { context.as_ref() }.setDuration(length.as_secs_f64());
        window.animator().setAlphaValue(alpha);
    });
    NSAnimationContext::runAnimationGroup(&changes);
}

/// How long a closing overlay stays up to fade. Nothing fades out of sight,
/// where an animation does not progress.
fn fade_on_close(fade_out_ms: u32, on_screen: bool) -> Option<Duration> {
    (on_screen && fade_out_ms > 0).then(|| Duration::from_millis(u64::from(fade_out_ms)))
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

const BUTTON_FONT: f64 = 17.0;

/// On a bezel no brighter than this, white text has a contrast of 4.7:1.
const BEZEL_LUMINANCE: f64 = 0.17;

/// Only End Break stands out. It gets no key, as Return would end a break by
/// accident. The title stays the light one of AppKit, which is also drawn in a
/// window without the keyboard, where the bezel is not.
fn bezel(button: Key) -> Option<Retained<NSColor>> {
    (button == Key::EndBreak).then(|| under_white(&NSColor::controlAccentColor()))
}

/// `color` dark enough for a white title.
fn under_white(color: &NSColor) -> Retained<NSColor> {
    let Some(color) = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace()) else {
        return NSColor::blackColor();
    };
    let parts = [
        color.redComponent(),
        color.greenComponent(),
        color.blueComponent(),
    ];
    let [red, green, blue] = dimmed(parts, BEZEL_LUMINANCE);
    NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)
}

/// The color of what is drawn straight on the background.
fn ink(background: Background) -> Retained<NSColor> {
    if has_light_text(background) {
        NSColor::whiteColor()
    } else {
        NSColor::blackColor()
    }
}

/// Between the controls and the edge of the dark plate behind them.
const PLATE_PADDING: f64 = 24.0;
const PLATE_FROM_BOTTOM: f64 = 48.0;
/// Red, green, blue and alpha.
const PLATE_COLOR: [f64; 4] = [0.0, 0.0, 0.0, 0.72];

/// The dark box that keeps the controls readable over any theme.
fn plate(mtm: MainThreadMarker) -> Retained<NSBox> {
    let plate = NSBox::new(mtm);
    plate.setBoxType(NSBoxType::Custom);
    plate.setTitlePosition(NSTitlePosition::NoTitle);
    plate.setBorderWidth(0.0);
    plate.setCornerRadius(16.0);
    let [red, green, blue, alpha] = PLATE_COLOR;
    plate.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
        red, green, blue, alpha,
    ));
    plate.setTranslatesAutoresizingMaskIntoConstraints(false);
    plate
}

/// What `frame_controls` added, to take away again.
pub(super) struct Framed {
    plate: Retained<NSBox>,
    bottom: Retained<NSLayoutConstraint>,
}

impl Framed {
    fn remove(self, column: &NSStackView) {
        self.bottom.setActive(false);
        self.plate.removeFromSuperview();
        column.setAppearance(None);
    }
}

/// Puts the controls at the bottom on a plate, with light texts whatever the
/// theme and the background are.
pub(super) fn frame_controls(
    content: &NSView,
    column: &NSStackView,
    mtm: MainThreadMarker,
) -> Framed {
    // SAFETY: the name is a constant that AppKit initialises before any code
    // of the process runs.
    let dark = unsafe { NSAppearanceNameDarkAqua };
    column.setAppearance(NSAppearance::appearanceNamed(dark).as_deref());
    let plate = plate(mtm);
    content.addSubview_positioned_relativeTo(&plate, NSWindowOrderingMode::Below, Some(column));
    let bottom = column.bottomAnchor().constraintEqualToAnchor_constant(
        &content.bottomAnchor(),
        -(PLATE_FROM_BOTTOM + PLATE_PADDING),
    );
    bottom.setActive(true);
    for pin in [
        plate
            .topAnchor()
            .constraintEqualToAnchor_constant(&column.topAnchor(), -PLATE_PADDING),
        plate
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&column.bottomAnchor(), PLATE_PADDING),
        plate
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&column.leadingAnchor(), -PLATE_PADDING),
        plate
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&column.trailingAnchor(), PLATE_PADDING),
    ] {
        pin.setActive(true);
    }
    Framed { plate, bottom }
}

/// An empty borderless panel above everything, on every space.
pub(super) fn break_window(frame: NSRect, mtm: MainThreadMarker) -> Retained<BreakPanel> {
    let this = BreakPanel::alloc(mtm).set_ivars(());
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    // SAFETY: the signature is that of `NSPanel`'s initialiser.
    let window: Retained<BreakPanel> = unsafe {
        msg_send![
            super(this),
            initWithContentRect: frame,
            styleMask: style,
            backing: NSBackingStoreType::Buffered,
            defer: false,
        ]
    };
    // SAFETY: `Panel` owns the window, so closing must not release it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setAnimationBehavior(NSWindowAnimationBehavior::None);
    window.setLevel(NSStatusWindowLevel);
    window.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    window.setHidesOnDeactivate(false);
    // An alert can be up when a break is due. The buttons and Cmd+Q must
    // still reach the break screen.
    window.setWorksWhenModal(true);
    window.setOpaque(false);
    window.setBackgroundColor(Some(&NSColor::clearColor()));
    window
}

pub struct Panel {
    overlay: Overlay,
    appearance: Appearance,
    window: Retained<BreakPanel>,
    backdrop: Option<Retained<NSView>>,
    /// `None` for the Simple theme, and once a theme has failed.
    stage: Option<Stage>,
    column: Retained<NSStackView>,
    /// Holds the controls in the middle, while they are not on the plate.
    centered: Option<Retained<NSLayoutConstraint>>,
    framed: Option<Framed>,
    name: Retained<NSTextField>,
    countdown: Retained<NSTextField>,
    progress: Progress,
    lock: Retained<NSTextField>,
    counts: Retained<NSTextField>,
    postpone: Retained<NSButton>,
    skip: Retained<NSButton>,
    end_early: Retained<NSButton>,
}

impl Panel {
    pub fn open(
        overlay: Overlay,
        appearance: Appearance,
        scene: &Scene,
        language: Language,
        loads: &Loads,
        target: &OverlayTarget,
        mtm: MainThreadMarker,
    ) -> Self {
        let window = break_window(rect(overlay.frame), mtm);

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
        let bounds = NSRect::new(NSPoint::ZERO, rect(overlay.frame).size);
        let countdown = label(96.0, mtm);
        let progress = Progress::new(&countdown, mtm);
        let mut panel = Self {
            overlay,
            appearance,
            backdrop: None,
            stage: Stage::new(
                scene,
                language,
                bounds,
                window.backingScaleFactor(),
                loads,
                mtm,
            ),
            column: NSStackView::new(mtm),
            centered: None,
            framed: None,
            name: label(34.0, mtm),
            countdown,
            progress,
            lock: label(15.0, mtm),
            counts: label(13.0, mtm),
            postpone: button(sel!(postpone:)),
            skip: button(sel!(skip:)),
            end_early: button(sel!(endEarly:)),
            window,
        };
        panel.lay_out(mtm);
        panel.paint(appearance, mtm);
        panel
    }

    fn lay_out(&mut self, mtm: MainThreadMarker) {
        let buttons = self.button_row(mtm);
        let column = self.column.clone();
        column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        column.setAlignment(NSLayoutAttribute::CenterX);
        column.setSpacing(24.0);
        let rows: [&NSView; 5] = [
            &self.name,
            self.progress.view(),
            &buttons,
            &self.lock,
            &self.counts,
        ];
        for row in rows {
            column.addArrangedSubview(row);
        }
        let Some(content) = self.window.contentView() else {
            return;
        };
        if let Some(stage) = &self.stage {
            content.addSubview(stage.view());
        }
        column.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(&column);
        column
            .centerXAnchor()
            .constraintEqualToAnchor(&content.centerXAnchor())
            .setActive(true);
        let centered = column
            .centerYAnchor()
            .constraintEqualToAnchor(&content.centerYAnchor());
        centered.setActive(true);
        self.centered = Some(centered);
        self.progress.set_shape(if self.stage.is_some() {
            Shape::Bar
        } else {
            Shape::Ring
        });
        if self.stage.as_ref().is_some_and(Stage::ready) {
            self.frame(mtm);
        }
    }

    fn button_row(&self, mtm: MainThreadMarker) -> Retained<NSStackView> {
        let buttons = NSStackView::new(mtm);
        buttons.setSpacing(16.0);
        for (button, key) in [
            (&self.postpone, Key::Postpone),
            (&self.skip, Key::Skip),
            (&self.end_early, Key::EndBreak),
        ] {
            button.setControlSize(NSControlSize::Large);
            button.setFont(Some(&NSFont::systemFontOfSize(BUTTON_FONT)));
            button.setBezelColor(bezel(key).as_deref());
            buttons.addArrangedSubview(button);
        }
        buttons
    }

    fn frame(&mut self, mtm: MainThreadMarker) {
        if self.framed.is_none()
            && let Some(centered) = &self.centered
            && let Some(content) = self.window.contentView()
        {
            centered.setActive(false);
            self.framed = Some(frame_controls(&content, &self.column, mtm));
            self.ink_progress();
        }
    }

    /// Takes the controls off the plate, back to the middle.
    fn unframe(&mut self) {
        if let Some(framed) = self.framed.take()
            && let Some(centered) = &self.centered
        {
            framed.remove(&self.column);
            centered.setActive(true);
            self.ink_progress();
        }
    }

    /// The plate is dark, whatever the background is.
    fn ink_progress(&self) {
        let ink = if self.framed.is_some() {
            NSColor::whiteColor()
        } else {
            ink(self.appearance.background)
        };
        self.progress.set_ink(&ink);
    }

    /// Brings in what the theme waits for, or makes the screen Simple when
    /// that cannot be shown.
    pub fn take_loaded(&mut self, loaded: &Loaded, mtm: MainThreadMarker) {
        let Some(stage) = &mut self.stage else {
            return;
        };
        match stage.take(loaded) {
            Arrival::Other => {}
            Arrival::Shown => self.frame(mtm),
            Arrival::Failed => {
                stage.view().removeFromSuperview();
                self.stage = None;
                self.progress.set_shape(Shape::Ring);
                self.unframe();
            }
        }
    }

    pub fn paint(&mut self, appearance: Appearance, mtm: MainThreadMarker) {
        self.appearance = appearance;
        self.window
            .setAppearance(text_appearance(appearance.background).as_deref());
        if let Some(previous) = self.backdrop.take() {
            previous.removeFromSuperview();
        }
        self.ink_progress();
        let Some(content) = self.window.contentView() else {
            return;
        };
        let view = backdrop(&appearance, content.bounds(), mtm);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, None);
        self.backdrop = Some(view);
    }

    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    pub fn overlay(&self) -> Overlay {
        self.overlay
    }

    /// Fades the overlay in without activating the app.
    pub fn show(&self, take_keyboard: bool) {
        let fade = Duration::from_millis(u64::from(self.appearance.fade_in_ms));
        self.window
            .setAlphaValue(if fade.is_zero() { 1.0 } else { 0.0 });
        self.window.orderFrontRegardless();
        if take_keyboard {
            self.window.makeKeyWindow();
        }
        if !fade.is_zero() {
            animate_alpha(&self.window, 1.0, fade);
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
        let duration = Duration::from_secs(u64::from(view.duration.as_secs()));
        self.progress.set_name(language.text(Key::BreakProgress));
        self.progress.set(duration, view.remaining);
        set(&self.lock, text.lock.as_deref().unwrap_or_default());
        set(&self.counts, text.counts.as_deref().unwrap_or_default());
        self.counts.setHidden(text.counts.is_none());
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

    /// Fades the overlay out. Clicks and keys reach the other apps at once.
    /// The window goes away on a timer, whether or not the fade ran, and the
    /// theme's view is released with it.
    pub fn close(&mut self) {
        let stage = self.stage.take();
        let on_screen = self
            .window
            .occlusionState()
            .contains(NSWindowOcclusionState::Visible);
        self.window.setIgnoresMouseEvents(true);
        self.window.orderOut(None);
        let Some(fade) = fade_on_close(self.appearance.fade_out_ms, on_screen) else {
            return;
        };
        self.window.orderFrontRegardless();
        animate_alpha(&self.window, 0.0, fade);
        let window = self.window.clone();
        let stage = Cell::new(stage);
        timer::schedule(self.window.mtm(), fade, Repeat::Once, move |_| {
            window.orderOut(None);
            drop(stage.take());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_end_break_stands_out() {
        assert!(bezel(Key::EndBreak).is_some());
        assert!(bezel(Key::Postpone).is_none());
        assert!(bezel(Key::Skip).is_none());
    }

    #[test]
    fn white_can_be_read_on_end_break_whatever_the_accent_color_is() {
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
            let bezel = under_white(&accent);
            let bezel = [
                bezel.redComponent(),
                bezel.greenComponent(),
                bezel.blueComponent(),
            ];
            let contrast = 1.05 / (breather_core::config::luminance(bezel) + 0.05);
            assert!(contrast >= 4.5, "{accent:?}: {contrast}");
        }
    }

    /// The opacity of the system's label color in dark mode.
    const LABEL: f64 = 0.847;

    /// WCAG relative luminance of sRGB parts from 0 to 1.
    fn luminance(parts: [f64; 3]) -> f64 {
        let [red, green, blue] = parts.map(|part| {
            if part <= 0.04045 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    /// The contrast of the label color on the plate over a `pixel`.
    fn label_contrast(pixel: [f64; 3]) -> f64 {
        let [red, green, blue, alpha] = PLATE_COLOR;
        let shown = [0, 1, 2].map(|i| [red, green, blue][i] * alpha + pixel[i] * (1.0 - alpha));
        let text = shown.map(|part| LABEL + part * (1.0 - LABEL));
        (luminance(text) + 0.05) / (luminance(shown) + 0.05)
    }

    // A busy picture is any mix of pixels, and the corners of the color cube
    // bound them all.
    #[test]
    fn the_plate_keeps_the_texts_readable_over_any_picture() {
        for corner in 0..8_u8 {
            let pixel = [1, 2, 4].map(|bit| f64::from(u8::from(corner & bit != 0)));

            let contrast = label_contrast(pixel);

            assert!(contrast >= 4.5, "over {pixel:?}: {contrast}");
        }
    }

    #[test]
    fn a_closing_overlay_fades_only_where_it_can_be_seen() {
        assert_eq!(fade_on_close(500, true), Some(Duration::from_millis(500)));
        assert_eq!(fade_on_close(500, false), None);
        assert_eq!(fade_on_close(0, true), None);
    }
}
