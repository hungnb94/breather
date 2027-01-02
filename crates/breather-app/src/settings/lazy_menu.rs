//! A pop-up whose long list of items is made when it first opens. Until then
//! it holds the chosen one and the widest one, which gives it its width.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSFont, NSFontAttributeName, NSMenu, NSMenuDelegate, NSPopUpButton, NSStringDrawing,
};
use objc2_foundation::{NSDictionary, NSString};

pub struct Ivars {
    popup: Retained<NSPopUpButton>,
    /// Taken once the pop-up has them.
    items: RefCell<Option<(Vec<String>, usize)>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `LazyMenu` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct LazyMenu;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for LazyMenu {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSMenuDelegate for LazyMenu {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, _menu: &NSMenu) {
            self.fill();
        }
    }
);

impl LazyMenu {
    /// Gives `popup` the items `titles` with the one at `selected` chosen. The
    /// menu holds its delegate weakly, so the caller keeps the result.
    pub fn install(
        popup: &Retained<NSPopUpButton>,
        titles: Vec<String>,
        selected: usize,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        for at in [widest(&titles), Some(selected)].into_iter().flatten() {
            if let Some(title) = titles.get(at) {
                popup.addItemWithTitle(&NSString::from_str(title));
            }
        }
        if let Some(title) = titles.get(selected) {
            popup.selectItemWithTitle(&NSString::from_str(title));
        }
        let this = Self::alloc(mtm).set_ivars(Ivars {
            popup: popup.clone(),
            items: RefCell::new(Some((titles, selected))),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let menu: Retained<Self> = unsafe { msg_send![super(this), init] };
        if let Some(shown) = popup.menu() {
            shown.setDelegate(Some(ProtocolObject::from_ref(&*menu)));
        }
        menu
    }

    fn fill(&self) {
        let Some((titles, selected)) = self.ivars().items.take() else {
            return;
        };
        let popup = &self.ivars().popup;
        popup.removeAllItems();
        for title in titles {
            popup.addItemWithTitle(&NSString::from_str(&title));
        }
        popup.selectItemAtIndex(selected.cast_signed());
    }
}

/// Which of `titles` takes the most room in a menu.
fn widest(titles: &[String]) -> Option<usize> {
    let font = NSFont::menuFontOfSize(0.0);
    // SAFETY: a constant string of AppKit.
    let key = unsafe { NSFontAttributeName };
    let attributes = NSDictionary::from_slices(&[key], &[&*font]);
    // SAFETY: every key and value is an object.
    let attributes = unsafe { attributes.cast_unchecked() };
    let width = |title: &String| {
        // SAFETY: the value under the font attribute is a font.
        unsafe { NSString::from_str(title).sizeWithAttributes(Some(attributes)) }.width
    };
    let widths = titles.iter().map(width).enumerate();
    widths
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(at, _)| at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::ClassType;

    #[test]
    fn the_class_matches_what_the_menu_declares() {
        // Registering a class checks every method against its protocol.
        let _ = LazyMenu::class();
    }

    #[test]
    fn the_widest_title_gives_the_width() {
        let titles = ["Mail", "A much longer name of an app", "Notes"].map(str::to_owned);

        assert_eq!(widest(&titles), Some(1));
        assert_eq!(widest(&[]), None);
    }
}
