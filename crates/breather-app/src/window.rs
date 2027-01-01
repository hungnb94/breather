use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSApplication, NSBackingStoreType, NSWindow, NSWindowStyleMask};
use objc2_foundation::{NSPoint, NSRect, NSSize};

/// A window with a title and a close button, and `extra` in its style. It
/// belongs to the caller and can be shown again after it was closed.
pub fn closable(
    size: NSSize,
    extra: NSWindowStyleMask,
    mtm: MainThreadMarker,
) -> Retained<NSWindow> {
    // SAFETY: a plain window with a valid style and backing store.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::ZERO, size),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | extra,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: the caller owns the window, so closing must not release it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setAutorecalculatesKeyViewLoop(true);
    window
}

/// Shows the window over those of other apps.
pub fn bring_to_front(window: &NSWindow, mtm: MainThreadMarker) {
    NSApplication::sharedApplication(mtm).activate();
    window.makeKeyAndOrderFront(None);
}
