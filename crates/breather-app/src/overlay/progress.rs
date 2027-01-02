//! How far a break has come, drawn around its countdown.

use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSTextField, NSView, NSWorkspace};
use objc2_core_graphics::CGMutablePath;
use objc2_foundation::{NSPoint, NSSize};
use objc2_quartz_core::{
    CAMediaTimingFunction, CAShapeLayer, CATransaction, kCALineCapRound,
    kCAMediaTimingFunctionLinear,
};

use super::stage::hosting_view;

const DIAMETER: f64 = 340.0;
/// Room for a countdown that has hours.
const LONG_DIAMETER: f64 = 460.0;
const LINE_WIDTH: f64 = 8.0;
const HOUR: Duration = Duration::from_secs(3600);
/// The countdown changes once a second.
const STEP: Duration = Duration::from_secs(1);

/// The part of the break to draw as over. With motion this is where the next
/// second ends, which the ring glides to; with Reduce Motion it jumps in step
/// with the countdown.
fn drawn(duration: Duration, remaining: Duration, reduce_motion: bool) -> f64 {
    if duration.is_zero() {
        return 1.0;
    }
    let left = if reduce_motion {
        Duration::from_secs(remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0))
    } else {
        remaining.saturating_sub(STEP)
    };
    (1.0 - left.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0)
}

fn diameter(duration: Duration) -> f64 {
    if duration < HOUR {
        DIAMETER
    } else {
        LONG_DIAMETER
    }
}

/// The countdown and the ring around it.
pub struct Progress {
    view: Retained<NSView>,
    ring: Retained<NSView>,
    track: Retained<CAShapeLayer>,
    fill: Retained<CAShapeLayer>,
    width: Retained<objc2_app_kit::NSLayoutConstraint>,
    height: Retained<objc2_app_kit::NSLayoutConstraint>,
    shown: Cell<Option<(Duration, f64)>>,
}

impl Progress {
    pub fn new(countdown: &NSTextField, mtm: MainThreadMarker) -> Self {
        let view = NSView::new(mtm);
        let (ring, host) = hosting_view(NSSize::new(DIAMETER, DIAMETER), mtm);
        let track = arc_layer();
        let fill = arc_layer();
        fill.setStrokeEnd(0.0);
        host.addSublayer(&track);
        host.addSublayer(&fill);
        let label: &NSView = countdown;
        for child in [&*ring, label] {
            child.setTranslatesAutoresizingMaskIntoConstraints(false);
            view.addSubview(child);
            child
                .centerXAnchor()
                .constraintEqualToAnchor(&view.centerXAnchor())
                .setActive(true);
            child
                .centerYAnchor()
                .constraintEqualToAnchor(&view.centerYAnchor())
                .setActive(true);
        }
        let width = view.widthAnchor().constraintEqualToConstant(DIAMETER);
        let height = view.heightAnchor().constraintEqualToConstant(DIAMETER);
        for pin in [
            &width,
            &height,
            &ring
                .widthAnchor()
                .constraintEqualToAnchor(&view.widthAnchor()),
            &ring
                .heightAnchor()
                .constraintEqualToAnchor(&view.heightAnchor()),
        ] {
            pin.setActive(true);
        }
        let progress = Self {
            view,
            ring,
            track,
            fill,
            width,
            height,
            shown: Cell::new(None),
        };
        progress.lay_arcs(DIAMETER);
        progress
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }

    /// The color of the ring, which has to be seen on the background.
    pub fn set_ink(&self, ink: &NSColor) {
        self.track
            .setStrokeColor(Some(&ink.colorWithAlphaComponent(0.2).CGColor()));
        self.fill
            .setStrokeColor(Some(&ink.colorWithAlphaComponent(0.9).CGColor()));
    }

    /// A theme covers the middle of the screen, so the ring goes.
    pub fn show_ring(&self, shown: bool) {
        self.ring.setHidden(!shown);
    }

    pub fn set(&self, duration: Duration, remaining: Duration) {
        let reduce_motion = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let done = drawn(duration, remaining, reduce_motion);
        if self.shown.replace(Some((duration, done))) == Some((duration, done)) {
            return;
        }
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        let diameter = diameter(duration);
        if self.width.constant() != diameter {
            self.width.setConstant(diameter);
            self.height.setConstant(diameter);
            self.lay_arcs(diameter);
        }
        if !reduce_motion {
            CATransaction::setDisableActions(false);
            CATransaction::setAnimationDuration(STEP.as_secs_f64());
            // SAFETY: the name is a constant that Core Animation initialises
            // before any code of the process runs.
            let linear = unsafe { kCAMediaTimingFunctionLinear };
            let linear = CAMediaTimingFunction::functionWithName(linear);
            CATransaction::setAnimationTimingFunction(Some(&linear));
        }
        self.fill.setStrokeEnd(done);
        CATransaction::commit();
    }

    /// A circle from twelve o'clock, clockwise.
    fn lay_arcs(&self, diameter: f64) {
        let path = CGMutablePath::new();
        let center = NSPoint::new(diameter / 2.0, diameter / 2.0);
        // SAFETY: a null transform means none.
        unsafe {
            CGMutablePath::add_arc(
                Some(&path),
                std::ptr::null(),
                center.x,
                center.y,
                (diameter - LINE_WIDTH) / 2.0,
                FRAC_PI_2,
                FRAC_PI_2 - TAU,
                true,
            );
        }
        self.track.setPath(Some(&path));
        self.fill.setPath(Some(&path));
    }
}

fn arc_layer() -> Retained<CAShapeLayer> {
    let layer = CAShapeLayer::new();
    layer.setFillColor(None);
    layer.setLineWidth(LINE_WIDTH);
    // SAFETY: the name is a constant that Core Animation initialises before
    // any code of the process runs.
    layer.setLineCap(unsafe { kCALineCapRound });
    layer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    #[test]
    fn the_ring_glides_to_where_the_next_second_ends() {
        assert_eq!(drawn(secs(10.0), secs(10.0), false), 0.1);
        assert_eq!(drawn(secs(10.0), secs(1.0), false), 1.0);
        assert_eq!(drawn(secs(10.0), secs(0.0), false), 1.0);
    }

    #[test]
    fn with_reduce_motion_it_moves_with_the_countdown() {
        assert_eq!(drawn(secs(10.0), secs(10.0), true), 0.0);
        assert_eq!(drawn(secs(10.0), secs(4.2), true), 0.5);
        assert_eq!(drawn(secs(10.0), secs(5.0), true), 0.5);
    }

    #[test]
    fn a_break_without_length_is_over_and_hours_get_a_wider_ring() {
        assert_eq!(drawn(Duration::ZERO, Duration::ZERO, false), 1.0);
        assert!(diameter(HOUR) > diameter(HOUR - STEP));
    }
}
