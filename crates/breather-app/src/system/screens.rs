use breather_core::displays::{Display, Frame};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplicationDidChangeScreenParametersNotification, NSScreen};
use objc2_foundation::{NSNotificationCenter, NSNumber, NSPoint, NSRect, NSSize, ns_string};

use super::presence::on_main_queue;

/// Calls `on_change` on the main thread when a screen is connected, removed or
/// rearranged.
pub fn observe_changes(mtm: MainThreadMarker, on_change: impl Fn() + 'static) {
    // SAFETY: the name is a constant that AppKit initialises before any code
    // of the process runs.
    let name = unsafe { NSApplicationDidChangeScreenParametersNotification };
    on_main_queue(mtm, &NSNotificationCenter::defaultCenter(), name, on_change);
}

/// The connected screens. The active one holds the window with the keyboard
/// focus.
pub fn displays(mtm: MainThreadMarker) -> Vec<Display> {
    let active = NSScreen::mainScreen(mtm).and_then(|screen| display_id(&screen));
    NSScreen::screens(mtm)
        .iter()
        .filter_map(|screen| {
            let id = display_id(&screen)?;
            let frame = screen.frame();
            Some(Display {
                id,
                frame: Frame {
                    x: frame.origin.x,
                    y: frame.origin.y,
                    width: frame.size.width,
                    height: frame.size.height,
                },
                active: Some(id) == active,
            })
        })
        .collect()
}

/// The AppKit form of a screen's frame.
pub fn rect(frame: Frame) -> NSRect {
    NSRect::new(
        NSPoint::new(frame.x, frame.y),
        NSSize::new(frame.width, frame.height),
    )
}

fn display_id(screen: &NSScreen) -> Option<u32> {
    let number = screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?;
    Some(number.downcast::<NSNumber>().ok()?.unsignedIntValue())
}
