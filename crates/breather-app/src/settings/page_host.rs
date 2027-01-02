//! Holds the page of Settings in its scroll view, where it is scrolled to and
//! which of its tabs and folded parts are open.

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

/// What of the pages of the breaks is open, whichever break is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unfolded {
    pub tab: Tab,
    pub advanced: bool,
}

impl Default for Unfolded {
    fn default() -> Self {
        Self {
            tab: Tab::Schedule,
            advanced: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub selection: Selection,
    pub mode: SettingsMode,
    pub tab: Tab,
}

/// Where a host was when its window closed.
#[derive(Debug, Clone, Copy)]
pub struct Stop {
    shown: Option<Shown>,
    unfolded: Unfolded,
    top: f64,
}

fn keeps_position(shown: Option<Shown>, next: Shown) -> bool {
    shown == Some(next)
}

pub struct PageHost {
    scroll: Retained<NSScrollView>,
    shown: Cell<Option<Shown>>,
    unfolded: Cell<Unfolded>,
    /// Kept while the control whose action replaced it still runs.
    previous: RefCell<Option<Retained<NSView>>>,
    /// Where the first page goes, when it is the one of the last time.
    resumed: Cell<Option<f64>>,
}

impl PageHost {
    pub fn new(unfolded: Unfolded, mtm: MainThreadMarker) -> Self {
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        Self {
            scroll,
            shown: Cell::new(None),
            unfolded: Cell::new(unfolded),
            previous: RefCell::default(),
            resumed: Cell::new(None),
        }
    }

    pub fn view(&self) -> &NSView {
        &self.scroll
    }

    pub fn stop(&self) -> Stop {
        Stop {
            shown: self.shown.get(),
            unfolded: self.unfolded.get(),
            top: self.scroll.contentView().bounds().origin.y,
        }
    }

    /// Goes on where another host stopped. Call before the first page.
    pub fn resume(&self, stop: Stop) {
        self.shown.set(stop.shown);
        self.unfolded.set(stop.unfolded);
        self.resumed.set(Some(stop.top));
    }

    pub fn unfolded(&self) -> Unfolded {
        self.unfolded.get()
    }

    pub fn unfold(&self, unfolded: Unfolded) {
        self.unfolded.set(unfolded);
    }

    pub fn scroll(&self) -> Retained<NSScrollView> {
        self.scroll.clone()
    }

    pub fn keeps_position(&self, next: Shown) -> bool {
        keeps_position(self.shown.get(), next)
    }

    /// `fill` gets the height the page is about to be scrolled to.
    pub fn install(
        &self,
        next: Shown,
        page: &NSStackView,
        mtm: MainThreadMarker,
        fill: impl FnOnce(&NSScrollView, f64),
    ) {
        let keep_position = keeps_position(self.shown.replace(Some(next)), next);
        let scroll = &self.scroll;
        // SAFETY: `initWithFrame:` is the initialiser of `NSView`.
        let document: Retained<FlippedView> =
            unsafe { msg_send![FlippedView::alloc(mtm), initWithFrame: NSRect::ZERO] };
        document.addSubview(page);
        document.setTranslatesAutoresizingMaskIntoConstraints(false);
        page.setTranslatesAutoresizingMaskIntoConstraints(false);
        let mut position = scroll.contentView().bounds().origin;
        if let Some(top) = self.resumed.take() {
            position.y = top;
        }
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
        fill(scroll, if keep_position { position.y } else { 0.0 });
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
    fn pages_start_on_the_schedule_with_advanced_closed() {
        let unfolded = Unfolded::default();

        assert_eq!(unfolded.tab, Tab::Schedule);
        assert!(!unfolded.advanced);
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
