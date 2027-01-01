use std::ptr::NonNull;
use std::time::Duration;

use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSRunLoop, NSRunLoopCommonModes, NSTimer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Once,
    UntilInvalidated,
}

/// Runs `action` on the main thread after `delay`, in the common modes so that
/// an open menu does not hold it back.
pub fn schedule(
    _mtm: MainThreadMarker,
    delay: Duration,
    repeat: Repeat,
    action: impl Fn(&NSTimer) + 'static,
) -> Retained<NSTimer> {
    let fire = RcBlock::new(move |timer: NonNull<NSTimer>| {
        // SAFETY: Foundation passes the timer that fired, which lives during
        // the call.
        action(unsafe { timer.as_ref() });
    });
    // SAFETY: the timer is only added to the main run loop and the marker
    // proves this is the main thread, so the block, which is not thread safe,
    // stays on it.
    let timer = unsafe {
        NSTimer::timerWithTimeInterval_repeats_block(
            delay.as_secs_f64(),
            repeat == Repeat::UntilInvalidated,
            &fire,
        )
    };
    // SAFETY: `NSRunLoopCommonModes` is a constant that Foundation initialises
    // before any code of the process runs.
    unsafe { NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
    timer
}
