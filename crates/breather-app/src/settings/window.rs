//! The window of Settings and how its parts are placed in it.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSScrollView, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::sidebar_view::SIDEBAR_WIDTH;
use crate::window;

pub const WINDOW: NSSize = NSSize::new(860.0, 620.0);

/// The window, which has no content yet.
pub fn build(
    delegate: &ProtocolObject<dyn NSWindowDelegate>,
    mtm: MainThreadMarker,
) -> Retained<NSWindow> {
    let window = window::closable(WINDOW, NSWindowStyleMask::Miniaturizable, mtm);
    window.setDelegate(Some(delegate));
    window.center();
    window
}

/// An empty content view and the scroll view in it that takes the page.
pub fn content(mtm: MainThreadMarker) -> (Retained<NSView>, Retained<NSScrollView>) {
    let content = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, WINDOW));
    let detail = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        frame(
            SIDEBAR_WIDTH + 24.0,
            12.0,
            WINDOW.width - SIDEBAR_WIDTH - 36.0,
            WINDOW.height - 24.0,
        ),
    );
    detail.setHasVerticalScroller(true);
    detail.setDrawsBackground(false);
    content.addSubview(&detail);
    (content, detail)
}

pub fn frame(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
