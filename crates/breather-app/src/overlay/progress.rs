//! How far a break has come, drawn at its countdown.

use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, TAU};
use std::time::Duration;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityProgressIndicatorRole, NSColor, NSLayoutConstraint,
    NSTextField, NSView, NSWorkspace,
};
use objc2_core_graphics::CGMutablePath;
use objc2_foundation::{NSSize, NSString};
use objc2_quartz_core::{
    CAMediaTimingFunction, CAShapeLayer, CATransaction, kCALineCapRound,
    kCAMediaTimingFunctionLinear,
};

use super::stage::hosting_view;

const DIAMETER: f64 = 340.0;
const BAR_LENGTH: f64 = 240.0;
/// What a countdown that has hours needs on top.
const HOURS_ROOM: f64 = 140.0;
const RING_WIDTH: f64 = 8.0;
const BAR_WIDTH: f64 = 4.0;
const BAR_GAP: f64 = 8.0;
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
    duration.saturating_sub(left).as_secs_f64() / duration.as_secs_f64()
}

fn percent_of(duration: Duration, remaining: Duration) -> String {
    format!("{:.0}%", drawn(duration, remaining, true) * 100.0)
}

/// What is drawn as over and what VoiceOver is told is over, which differ while
/// the ring glides ahead.
fn over(duration: Duration, remaining: Duration, reduce_motion: bool) -> [f64; 2] {
    [reduce_motion, true].map(|stepped| drawn(duration, remaining, stepped))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Around the countdown, on a plain screen.
    Ring,
    /// A thin line under it, which leaves the middle to a theme.
    Bar,
}

impl Shape {
    /// The diameter of the ring, or the length of the bar.
    fn width(self, duration: Duration) -> f64 {
        let short = match self {
            Self::Ring => DIAMETER,
            Self::Bar => BAR_LENGTH,
        };
        if duration < HOUR {
            short
        } else {
            short + HOURS_ROOM
        }
    }

    fn line(self) -> f64 {
        match self {
            Self::Ring => RING_WIDTH,
            Self::Bar => BAR_WIDTH,
        }
    }
}

pub struct Progress {
    view: Retained<NSView>,
    /// The ring or bar, which VoiceOver reads as the progress.
    art: Retained<NSView>,
    track: Retained<CAShapeLayer>,
    fill: Retained<CAShapeLayer>,
    width: Retained<NSLayoutConstraint>,
    ring_pins: [Retained<NSLayoutConstraint>; 4],
    bar_pins: [Retained<NSLayoutConstraint>; 4],
    shape: Cell<Shape>,
    shown: Cell<Option<(Duration, [f64; 2])>>,
}

impl Progress {
    pub fn new(countdown: &NSTextField, mtm: MainThreadMarker) -> Self {
        let view = NSView::new(mtm);
        let (art, host) = hosting_view(NSSize::new(DIAMETER, DIAMETER), mtm);
        let track = arc_layer();
        let fill = arc_layer();
        fill.setStrokeEnd(0.0);
        host.addSublayer(&track);
        host.addSublayer(&fill);
        art.setAccessibilityElement(true);
        // SAFETY: a constant string of AppKit.
        art.setAccessibilityRole(Some(unsafe { NSAccessibilityProgressIndicatorRole }));
        let label: &NSView = countdown;
        for child in [&*art, label] {
            child.setTranslatesAutoresizingMaskIntoConstraints(false);
            view.addSubview(child);
            child
                .centerXAnchor()
                .constraintEqualToAnchor(&view.centerXAnchor())
                .setActive(true);
        }
        let width = view.widthAnchor().constraintEqualToConstant(DIAMETER);
        width.setActive(true);
        art.widthAnchor()
            .constraintEqualToAnchor(&view.widthAnchor())
            .setActive(true);
        art.bottomAnchor()
            .constraintEqualToAnchor(&view.bottomAnchor())
            .setActive(true);
        let ring_pins = [
            view.heightAnchor()
                .constraintEqualToAnchor(&view.widthAnchor()),
            art.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            label
                .centerYAnchor()
                .constraintEqualToAnchor(&view.centerYAnchor()),
            label
                .widthAnchor()
                .constraintLessThanOrEqualToAnchor(&view.widthAnchor()),
        ];
        let bar_pins = [
            label.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
            art.topAnchor()
                .constraintEqualToAnchor_constant(&label.bottomAnchor(), BAR_GAP),
            art.heightAnchor().constraintEqualToConstant(BAR_WIDTH),
            label
                .widthAnchor()
                .constraintLessThanOrEqualToAnchor(&view.widthAnchor()),
        ];
        for pin in &ring_pins {
            pin.setActive(true);
        }
        let progress = Self {
            view,
            art,
            track,
            fill,
            width,
            ring_pins,
            bar_pins,
            shape: Cell::new(Shape::Ring),
            shown: Cell::new(None),
        };
        progress.lay_paths(Duration::ZERO);
        progress
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }

    pub fn set_name(&self, name: &str) {
        self.art
            .setAccessibilityLabel(Some(&NSString::from_str(name)));
    }

    pub fn set_ink(&self, ink: &NSColor) {
        self.track
            .setStrokeColor(Some(&ink.colorWithAlphaComponent(0.2).CGColor()));
        self.fill
            .setStrokeColor(Some(&ink.colorWithAlphaComponent(0.9).CGColor()));
    }

    pub fn set_shape(&self, shape: Shape) {
        if self.shape.replace(shape) == shape {
            return;
        }
        let (old, new) = match shape {
            Shape::Ring => (&self.bar_pins, &self.ring_pins),
            Shape::Bar => (&self.ring_pins, &self.bar_pins),
        };
        for pin in old {
            pin.setActive(false);
        }
        for pin in new {
            pin.setActive(true);
        }
        let duration = self
            .shown
            .get()
            .map_or(Duration::ZERO, |(duration, _)| duration);
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        self.lay_paths(duration);
        CATransaction::commit();
    }

    pub fn set(&self, duration: Duration, remaining: Duration) {
        let reduce_motion = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        let shown = over(duration, remaining, reduce_motion);
        let [done, _] = shown;
        if self.shown.replace(Some((duration, shown))) == Some((duration, shown)) {
            return;
        }
        let percent = NSString::from_str(&percent_of(duration, remaining));
        // SAFETY: the value of a progress indicator can be a text.
        unsafe { self.art.setAccessibilityValue(Some(&percent)) };
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if self.width.constant() != self.shape.get().width(duration) {
            self.lay_paths(duration);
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

    /// A circle from twelve o'clock, clockwise, or a line from the left.
    fn lay_paths(&self, duration: Duration) {
        let shape = self.shape.get();
        let (width, line) = (shape.width(duration), shape.line());
        self.width.setConstant(width);
        let path = CGMutablePath::new();
        // SAFETY: a null transform means none.
        unsafe {
            match shape {
                Shape::Ring => CGMutablePath::add_arc(
                    Some(&path),
                    std::ptr::null(),
                    width / 2.0,
                    width / 2.0,
                    (width - line) / 2.0,
                    FRAC_PI_2,
                    FRAC_PI_2 - TAU,
                    true,
                ),
                Shape::Bar => {
                    let (start, middle) = (line / 2.0, line / 2.0);
                    CGMutablePath::move_to_point(Some(&path), std::ptr::null(), start, middle);
                    CGMutablePath::add_line_to_point(
                        Some(&path),
                        std::ptr::null(),
                        width - start,
                        middle,
                    );
                }
            }
        }
        for layer in [&self.track, &self.fill] {
            layer.setLineWidth(line);
            layer.setPath(Some(&path));
        }
    }
}

fn arc_layer() -> Retained<CAShapeLayer> {
    let layer = CAShapeLayer::new();
    layer.setFillColor(None);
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
    fn the_progress_is_said_in_percent() {
        assert_eq!(percent_of(secs(10.0), secs(10.0)), "0%");
        assert_eq!(percent_of(secs(10.0), secs(2.5)), "70%");
    }

    #[test]
    fn the_last_second_changes_what_voiceover_is_told() {
        let before = over(secs(10.0), secs(1.0), false);
        let after = over(secs(10.0), secs(0.0), false);

        assert_ne!(before, after);
    }

    #[test]
    fn a_break_without_length_is_over() {
        assert_eq!(drawn(Duration::ZERO, Duration::ZERO, false), 1.0);
    }

    #[test]
    fn a_countdown_with_hours_gets_more_room() {
        for shape in [Shape::Ring, Shape::Bar] {
            assert!(shape.width(HOUR) > shape.width(HOUR - STEP), "{shape:?}");
        }
        assert!(Shape::Bar.line() < Shape::Ring.line());
    }
}
