//! The window of Settings and how its parts are placed in it.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSSplitView, NSSplitViewDividerStyle, NSView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, ns_string};

use super::sidebar_view::SIDEBAR_WIDTH;
use crate::window;

/// The size of the window the first time.
const FIRST_SIZE: NSSize = NSSize::new(860.0, 620.0);
const SMALLEST_SIZE: NSSize = NSSize::new(760.0, 520.0);

/// The window, which has no content yet.
pub fn build(
    delegate: &ProtocolObject<dyn NSWindowDelegate>,
    mtm: MainThreadMarker,
) -> Retained<NSWindow> {
    let style = NSWindowStyleMask::Miniaturizable | NSWindowStyleMask::Resizable;
    let window = window::closable(FIRST_SIZE, style, mtm);
    window.setContentMinSize(SMALLEST_SIZE);
    window.setDelegate(Some(delegate));
    window.center();
    window
}

/// Gives the window the size and place of the last time, and keeps them from
/// now on. Call once the content is there.
pub fn remember_frame(window: &NSWindow) {
    window.setFrameAutosaveName(ns_string!("BreatherSettings"));
}

/// The list beside the page. The list keeps its width, the page takes the rest.
pub fn content(sidebar: &NSView, page: &NSView, mtm: MainThreadMarker) -> Retained<NSView> {
    let split = NSSplitView::initWithFrame(
        NSSplitView::alloc(mtm),
        NSRect::new(NSPoint::ZERO, FIRST_SIZE),
    );
    split.setVertical(true);
    split.setDividerStyle(NSSplitViewDividerStyle::Thin);
    for pane in [sidebar, page] {
        pane.setTranslatesAutoresizingMaskIntoConstraints(false);
        split.addArrangedSubview(pane);
    }
    sidebar
        .widthAnchor()
        .constraintEqualToConstant(SIDEBAR_WIDTH)
        .setActive(true);
    Retained::into_super(split)
}
