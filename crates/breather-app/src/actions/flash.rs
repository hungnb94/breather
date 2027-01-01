//! A few pulses of light over every screen.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSPanel, NSStatusWindowLevel, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};

use crate::system::screens::{self, rect};
use crate::system::timer::{self, Repeat};

/// Light and dark each last this long: 2.5 pulses a second. More than three a
/// second can trigger seizures.
const HALF_PULSE: Duration = Duration::from_millis(200);
const PULSES: u32 = 3;
const BRIGHTNESS: f64 = 0.5;

/// Whether the light is on at the `step`th half pulse. `None` once it is over.
fn lit(step: u32) -> Option<bool> {
    (step < 2 * PULSES).then_some(step.is_multiple_of(2))
}

#[derive(Default)]
pub struct Flash {
    /// A flash asked for while one runs is dropped, which keeps the pace.
    running: Rc<Cell<bool>>,
}

impl Flash {
    pub fn pulse(&self, mtm: MainThreadMarker) {
        if self.running.replace(true) {
            return;
        }
        let panels: Vec<_> = screens::displays(mtm)
            .into_iter()
            .map(|display| light(rect(display.frame), mtm))
            .collect();
        let running = Rc::clone(&self.running);
        let step = Cell::new(0);
        show(&panels, true);
        timer::schedule(mtm, HALF_PULSE, Repeat::UntilInvalidated, move |timer| {
            step.set(step.get() + 1);
            let on = lit(step.get());
            show(&panels, on == Some(true));
            if on.is_none() {
                timer.invalidate();
                running.set(false);
            }
        });
    }
}

fn show(panels: &[Retained<NSPanel>], on: bool) {
    for panel in panels {
        if on {
            panel.orderFrontRegardless();
        } else {
            panel.orderOut(None);
        }
    }
}

/// A translucent white panel that lets every click through.
fn light(frame: objc2_foundation::NSRect, mtm: MainThreadMarker) -> Retained<NSPanel> {
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        frame,
        style,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: the timer block owns the panel, so closing must not release it.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setLevel(NSStatusWindowLevel + 1);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel.setHidesOnDeactivate(false);
    panel.setIgnoresMouseEvents(true);
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::whiteColor()));
    panel.setAlphaValue(BRIGHTNESS);
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_pulses_no_faster_than_three_a_second() {
        let states: Vec<_> = (0..).map_while(lit).collect();

        assert_eq!(states, [true, false, true, false, true, false]);
        assert!(HALF_PULSE * 2 >= Duration::from_secs(1) / 3);
    }
}
