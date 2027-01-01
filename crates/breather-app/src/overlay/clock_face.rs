//! The clock theme: three hands that Core Animation turns, so that no timer
//! runs for them.

use std::f64::consts::TAU;

use jiff::civil;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView};
use objc2_foundation::{NSNumber, NSObjectNSKeyValueCoding, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming};

use super::stage::{fix_size, hosting_view};
use crate::system::clock;

const SIZE: f64 = 320.0;
const CENTER: f64 = SIZE / 2.0;
/// The key path of a layer's angle.
const ANGLE: &str = "transform.rotation.z";

struct Hand {
    width: f64,
    length: f64,
    /// Seconds of one turn.
    period: f64,
}

const HANDS: [Hand; 3] = [
    Hand {
        width: 8.0,
        length: 86.0,
        period: 43_200.0,
    },
    Hand {
        width: 5.0,
        length: 128.0,
        period: 3600.0,
    },
    Hand {
        width: 2.0,
        length: 140.0,
        period: 60.0,
    },
];

/// How far the hour, minute and second hands have gone round at `time`, in
/// turns clockwise from twelve.
fn turns(time: civil::Time) -> [f64; 3] {
    let second = f64::from(time.second()) + f64::from(time.subsec_nanosecond()) / 1e9;
    let minute = f64::from(time.minute()) + second / 60.0;
    let hour = f64::from(time.hour() % 12) + minute / 60.0;
    [hour / 12.0, minute / 60.0, second / 60.0]
}

pub fn view(mtm: MainThreadMarker) -> Retained<NSView> {
    let (view, face) = hosting_view(NSSize::new(SIZE, SIZE), mtm);
    fix_size(&view, SIZE, SIZE);

    let dial = disc(SIZE, NSPoint::new(CENTER, CENTER), 0.0, 0.35);
    dial.setBorderWidth(3.0);
    dial.setBorderColor(Some(&white(0.9).CGColor()));
    face.addSublayer(&dial);
    for mark in 0..12 {
        let angle = TAU * f64::from(mark) / 12.0;
        let place = NSPoint::new(CENTER + 142.0 * angle.sin(), CENTER + 142.0 * angle.cos());
        face.addSublayer(&disc(6.0, place, 0.9, 0.9));
    }
    for (hand, turned) in HANDS.iter().zip(turns(clock::now().time())) {
        face.addSublayer(&hand_layer(hand, turned));
    }
    face.addSublayer(&disc(12.0, NSPoint::new(CENTER, CENTER), 1.0, 1.0));
    view
}

fn white(alpha: f64) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, alpha)
}

/// A round layer of the gray `level`.
fn disc(diameter: f64, center: NSPoint, level: f64, alpha: f64) -> Retained<CALayer> {
    let layer = CALayer::layer();
    layer.setBounds(NSRect::new(NSPoint::ZERO, NSSize::new(diameter, diameter)));
    layer.setPosition(center);
    layer.setCornerRadius(diameter / 2.0);
    let color = NSColor::colorWithSRGBRed_green_blue_alpha(level, level, level, alpha);
    layer.setBackgroundColor(Some(&color.CGColor()));
    layer
}

/// A hand that starts `turned` turns past twelve and goes round for ever.
fn hand_layer(hand: &Hand, turned: f64) -> Retained<CALayer> {
    let layer = CALayer::layer();
    layer.setBounds(NSRect::new(
        NSPoint::ZERO,
        NSSize::new(hand.width, hand.length),
    ));
    layer.setAnchorPoint(NSPoint::new(0.5, 0.0));
    layer.setPosition(NSPoint::new(CENTER, CENTER));
    layer.setCornerRadius(hand.width / 2.0);
    layer.setBackgroundColor(Some(&white(1.0).CGColor()));

    // Angles of a layer grow counterclockwise.
    let from = -TAU * turned;
    let angle = NSString::from_str(ANGLE);
    // The layer itself holds the angle too, so that the hand still tells the
    // time of its start when the animation is taken away.
    // SAFETY: a rotation is a number.
    unsafe { layer.setValue_forKeyPath(Some(&NSNumber::new_f64(from)), &angle) };
    let animation = CABasicAnimation::animationWithKeyPath(Some(&angle));
    // SAFETY: a rotation is a number.
    unsafe {
        animation.setFromValue(Some(&NSNumber::new_f64(from)));
        animation.setToValue(Some(&NSNumber::new_f64(from - TAU)));
    }
    animation.setDuration(hand.period);
    animation.setRepeatCount(f32::INFINITY);
    layer.addAnimation_forKey(&animation, None);
    layer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hand_holds_its_angle_without_the_animation() {
        let layer = hand_layer(&HANDS[0], 0.25);
        layer.removeAllAnimations();

        let angle = layer.valueForKeyPath(&NSString::from_str(ANGLE));

        let angle = angle.and_then(|angle| angle.downcast::<NSNumber>().ok());
        let angle = angle.expect("a number").as_f64();
        assert!((angle + TAU / 4.0).abs() < 1e-9, "{angle}");
    }

    #[test]
    fn the_hands_start_at_the_local_time() {
        assert_eq!(turns(civil::time(3, 0, 0, 0)), [0.25, 0.0, 0.0]);
        assert_eq!(turns(civil::time(15, 0, 0, 0)), [0.25, 0.0, 0.0]);
        let [hour, minute, second] = turns(civil::time(6, 30, 30, 0));
        assert!((hour - 6.508_333_333 / 12.0).abs() < 1e-6);
        assert!((minute - 30.5 / 60.0).abs() < 1e-9);
        assert_eq!(second, 0.5);
    }
}
