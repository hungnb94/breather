//! Holds the page of Settings in its scroll view, where it is scrolled to and
//! which of its tabs is open.

use std::cell::{Cell, RefCell};

use breather_core::config::{SettingsMode, Tab};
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

/// What a page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub selection: Selection,
    pub mode: SettingsMode,
    pub tab: Tab,
}

/// Whether a new page is scrolled like the old one, as it shows the same thing.
fn keeps_position(shown: Option<Shown>, next: Shown) -> bool {
    shown == Some(next)
}

pub struct PageHost {
    scroll: Retained<NSScrollView>,
    /// What the page shows.
    shown: Cell<Option<Shown>>,
    /// The tab of the pages of the breaks, whichever break is shown.
    tab: Cell<Tab>,
    /// Kept while the control whose action replaced it still runs.
    previous: RefCell<Option<Retained<NSView>>>,
}

impl PageHost {
    pub fn new(tab: Tab, mtm: MainThreadMarker) -> Self {
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        Self {
            scroll,
            shown: Cell::new(None),
            tab: Cell::new(tab),
            previous: RefCell::default(),
        }
    }

    pub fn view(&self) -> &NSView {
        &self.scroll
    }

    pub fn tab(&self) -> Tab {
        self.tab.get()
    }

    pub fn set_tab(&self, tab: Tab) {
        self.tab.set(tab);
    }

    /// Replaces the shown page with `page`, which shows `next`.
    pub fn install(&self, next: Shown, page: &NSStackView, mtm: MainThreadMarker) {
        let keep_position = keeps_position(self.shown.replace(Some(next)), next);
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
        let normal = Shown {
            selection: Selection::Break(BreakId(1)),
            mode: SettingsMode::Expert,
            tab: Tab::Schedule,
        };

        assert!(keeps_position(Some(normal), normal));
        assert!(!keeps_position(None, normal));
        for other in [
            Shown {
                selection: Selection::Rules,
                ..normal
            },
            Shown {
                mode: SettingsMode::Simple,
                ..normal
            },
            Shown {
                tab: Tab::Look,
                ..normal
            },
        ] {
            assert!(!keeps_position(Some(other), normal), "{other:?}");
        }
    }
}
