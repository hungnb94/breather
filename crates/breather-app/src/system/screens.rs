use breather_core::displays::{Display, Frame};
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSNumber, ns_string};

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

fn display_id(screen: &NSScreen) -> Option<u32> {
    let number = screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?;
    Some(number.downcast::<NSNumber>().ok()?.unsignedIntValue())
}
