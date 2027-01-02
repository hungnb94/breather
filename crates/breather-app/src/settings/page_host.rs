//! Holds the page of Settings in its scroll view, and where it is scrolled to.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSLayoutConstraint, NSScrollView, NSStackView, NSView};
use objc2_foundation::NSRect;

use super::sidebar::Selection;

const PAGE_SIDE_MARGIN: f64 = 8.0;
const PAGE_END_MARGIN: f64 = 12.0;

define_class!(
    // SAFETY: `NSView` may be subclassed and `FlippedView` does not implement
    // `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct FlippedView;

    impl FlippedView {
        // Keeps a short page at the top of its scroll view.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

/// Whether a new page is scrolled like the old one, as it shows the same thing.
fn keeps_position(shown: Option<Selection>, next: Selection) -> bool {
    shown == Some(next)
}

pub struct PageHost {
    scroll: Retained<NSScrollView>,
    /// Whose page is shown.
    shown: Cell<Option<Selection>>,
    /// Kept while the control whose action replaced it still runs.
    previous: RefCell<Option<Retained<NSView>>>,
}

impl PageHost {
    pub fn new(mtm: MainThreadMarker) -> Self {
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        Self {
            scroll,
            shown: Cell::new(None),
            previous: RefCell::default(),
        }
    }

    pub fn view(&self) -> &NSView {
        &self.scroll
    }

    /// Replaces the shown page with `page`, the page of `selection`.
    pub fn install(&self, selection: Selection, page: &NSStackView, mtm: MainThreadMarker) {
        let keep_position = keeps_position(self.shown.replace(Some(selection)), selection);
        let scroll = &self.scroll;
        // SAFETY: `initWithFrame:` is the initialiser of `NSView`.
        let document: Retained<FlippedView> =
            unsafe { msg_send![FlippedView::alloc(mtm), initWithFrame: NSRect::ZERO] };
        document.addSubview(page);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        page.setTranslatesAutoresizingMaskIntoConstraints(false);
        let position = scroll.contentView().bounds().origin;
        self.previous.replace(scroll.documentView());
        scroll.setDocumentView(Some(&document));
        let clip = scroll.contentView();
        let pins: [Retained<NSLayoutConstraint>; 7] = [
            document
                .leadingAnchor()
                .constraintEqualToAnchor(&clip.leadingAnchor()),
            document
                .topAnchor()
                .constraintEqualToAnchor(&clip.topAnchor()),
            document
                .widthAnchor()
                .constraintEqualToAnchor(&clip.widthAnchor()),
            page.leadingAnchor()
                .constraintEqualToAnchor_constant(&document.leadingAnchor(), PAGE_SIDE_MARGIN),
            page.topAnchor()
                .constraintEqualToAnchor_constant(&document.topAnchor(), PAGE_END_MARGIN),
            document
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&page.trailingAnchor(), PAGE_SIDE_MARGIN),
            document
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&page.bottomAnchor(), PAGE_END_MARGIN),
        ];
        for pin in pins {
            pin.setActive(true);
        }
        if keep_position {
            scroll.layoutSubtreeIfNeeded();
            document.scrollPoint(position);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::BreakId;
    use objc2::ClassType;

    #[test]
    fn the_class_registers() {
        let _ = FlippedView::class();
    }

    #[test]
    fn only_the_page_of_the_same_thing_keeps_its_position() {
        let normal = Selection::Break(BreakId(1));

        assert!(keeps_position(Some(normal), normal));
        assert!(!keeps_position(Some(Selection::Rules), normal));
        assert!(!keeps_position(None, normal));
    }
}
