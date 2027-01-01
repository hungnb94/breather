//! The breathing theme: a circle that grows while breathing in and shrinks
//! while breathing out. With Reduce Motion it only grows stronger and fainter.

use breather_core::i18n::{Key, Language};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSColor, NSFont, NSLayoutAttribute, NSStackView, NSTextField, NSUserInterfaceLayoutOrientation,
    NSView, NSWorkspace,
};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{
    CAKeyframeAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, kCAAnimationDiscrete,
    kCAMediaTimingFunctionEaseInEaseOut,
};

use super::stage::{fix_size, hosting_view};

const DIAMETER: f64 = 240.0;
const IN_SECS: f64 = 4.0;
const OUT_SECS: f64 = 6.0;

/// What of the circle changes, and its values at the start of a breath, full,
/// and at its end.
fn circle_motion(reduce_motion: bool) -> (&'static str, [f64; 3]) {
    if reduce_motion {
        ("opacity", [0.35, 1.0, 0.35])
    } else {
        ("transform.scale", [0.55, 1.0, 0.55])
    }
}

pub fn view(language: Language, mtm: MainThreadMarker) -> Retained<NSView> {
    let reduce_motion = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    let column = NSStackView::new(mtm);
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::CenterX);
    column.setSpacing(16.0);
    column.addArrangedSubview(&circle(reduce_motion, mtm));
    column.addArrangedSubview(&words(language, mtm));
    Retained::into_super(column)
}

fn circle(reduce_motion: bool, mtm: MainThreadMarker) -> Retained<NSView> {
    let (view, host) = hosting_view(NSSize::new(DIAMETER, DIAMETER), mtm);
    fix_size(&view, DIAMETER, DIAMETER);
    let disc = CALayer::layer();
    disc.setBounds(NSRect::new(NSPoint::ZERO, NSSize::new(DIAMETER, DIAMETER)));
    disc.setPosition(NSPoint::new(DIAMETER / 2.0, DIAMETER / 2.0));
    disc.setCornerRadius(DIAMETER / 2.0);
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(0.35, 0.65, 0.9, 0.85);
    disc.setBackgroundColor(Some(&color.CGColor()));

    let (key_path, values) = circle_motion(reduce_motion);
    let animation = breath(key_path, &values, &[0.0, in_share(), 1.0]);
    // SAFETY: the name is a constant that Core Animation initialises before
    // any code of the process runs.
    let ease = unsafe { kCAMediaTimingFunctionEaseInEaseOut };
    let ease = CAMediaTimingFunction::functionWithName(ease);
    animation.setTimingFunctions(Some(&NSArray::from_slice(&[&*ease, &*ease])));
    disc.addAnimation_forKey(&animation, None);
    host.addSublayer(&disc);
    view
}

/// The part of a breath spent breathing in.
fn in_share() -> f64 {
    IN_SECS / (IN_SECS + OUT_SECS)
}

/// One breath, over and over.
fn breath(key_path: &str, values: &[f64], key_times: &[f64]) -> Retained<CAKeyframeAnimation> {
    let numbers = |list: &[f64]| {
        let numbers: Vec<_> = list.iter().map(|&value| NSNumber::new_f64(value)).collect();
        NSArray::from_retained_slice(&numbers)
    };
    let animation = CAKeyframeAnimation::animationWithKeyPath(Some(&NSString::from_str(key_path)));
    // SAFETY: scales and opacities are numbers.
    unsafe { animation.setValues(Some(numbers(values).cast_unchecked())) };
    animation.setKeyTimes(Some(&numbers(key_times)));
    animation.setDuration(IN_SECS + OUT_SECS);
    animation.setRepeatCount(f32::INFINITY);
    animation
}

/// "Breathe in" and "Breathe out" in one place, each shown in its turn.
fn words(language: Language, mtm: MainThreadMarker) -> Retained<NSView> {
    let place = NSView::new(mtm);
    for (key, shown) in [(Key::BreatheIn, [1.0, 0.0]), (Key::BreatheOut, [0.0, 1.0])] {
        let label = NSTextField::labelWithString(&NSString::from_str(language.text(key)), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(28.0)));
        label.setWantsLayer(true);
        label.setAlphaValue(shown[0]);
        label.setTranslatesAutoresizingMaskIntoConstraints(false);
        place.addSubview(&label);
        for pin in [
            label
                .centerXAnchor()
                .constraintEqualToAnchor(&place.centerXAnchor()),
            label
                .topAnchor()
                .constraintEqualToAnchor(&place.topAnchor()),
            label
                .bottomAnchor()
                .constraintEqualToAnchor(&place.bottomAnchor()),
            label
                .widthAnchor()
                .constraintLessThanOrEqualToAnchor(&place.widthAnchor()),
        ] {
            pin.setActive(true);
        }
        let turn = breath("opacity", &shown, &[0.0, in_share(), 1.0]);
        // SAFETY: the mode is a constant that Core Animation initialises
        // before any code of the process runs.
        turn.setCalculationMode(unsafe { kCAAnimationDiscrete });
        if let Some(layer) = label.layer() {
            layer.addAnimation_forKey(&turn, None);
        }
    }
    place
        .widthAnchor()
        .constraintEqualToConstant(DIAMETER)
        .setActive(true);
    place
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduce_motion_changes_only_the_strength_of_the_circle() {
        assert_eq!(circle_motion(true).0, "opacity");
        assert_eq!(circle_motion(false).0, "transform.scale");
        assert_eq!(in_share(), 0.4);
    }
}
