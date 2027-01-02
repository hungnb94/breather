//! The window of Settings, its toolbar and how its parts are placed in it.

use breather_core::config::SettingsMode;
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSSegmentSwitchTracking, NSSegmentedControl, NSSplitViewController,
    NSSplitViewItem, NSToolbar, NSToolbarDelegate, NSToolbarDisplayMode,
    NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem, NSToolbarItemIdentifier,
    NSToolbarSidebarTrackingSeparatorItemIdentifier, NSView, NSViewController, NSWindow,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, ns_string};

use super::sidebar_view::SIDEBAR_WIDTH;
use crate::window;

pub const FIRST_SIZE: NSSize = NSSize::new(860.0, 620.0);
const SMALLEST_SIZE: NSSize = NSSize::new(760.0, 520.0);

/// The modes in the order of their segments.
const MODES: [(SettingsMode, Key); 2] = [
    (SettingsMode::Simple, Key::ModeSimple),
    (SettingsMode::Expert, Key::ModeExpert),
];

pub fn mode_at(segment: isize) -> Option<SettingsMode> {
    let (mode, _) = MODES.get(usize::try_from(segment).ok()?)?;
    Some(*mode)
}

fn segment_of(mode: SettingsMode) -> isize {
    let segment = MODES.iter().position(|(other, _)| *other == mode);
    segment.unwrap_or(0).cast_signed()
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `ModeSwitch` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<NSSegmentedControl>]
    pub struct ModeSwitch;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for ModeSwitch {}

    // SAFETY: the signatures match the protocol's.
    unsafe impl NSToolbarDelegate for ModeSwitch {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item(
            &self,
            _toolbar: &NSToolbar,
            identifier: &NSToolbarItemIdentifier,
            _inserted: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            let item = NSToolbarItem::initWithItemIdentifier(
                NSToolbarItem::alloc(self.mtm()),
                identifier,
            );
            item.setView(Some(self.ivars()));
            Some(item)
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_items(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            identifiers()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_items(
            &self,
            _toolbar: &NSToolbar,
        ) -> Retained<NSArray<NSToolbarItemIdentifier>> {
            identifiers()
        }
    }
);

fn identifiers() -> Retained<NSArray<NSToolbarItemIdentifier>> {
    // SAFETY: constant strings of AppKit.
    let (separator, space) = unsafe {
        (
            NSToolbarSidebarTrackingSeparatorItemIdentifier,
            NSToolbarFlexibleSpaceItemIdentifier,
        )
    };
    // The title stands over the page, after the edge of the sidebar.
    NSArray::from_slice(&[separator, space, ns_string!("mode")])
}

impl ModeSwitch {
    /// The caller keeps the result as long as the toolbar.
    pub fn install(
        window: &NSWindow,
        target: &AnyObject,
        language: Language,
        mtm: MainThreadMarker,
    ) -> Retained<Self> {
        let labels = MODES.map(|(_, label)| NSString::from_str(language.text(label)));
        let labels = NSArray::from_retained_slice(&labels);
        // SAFETY: the action takes the sender, and the target owns the window
        // and with it the control.
        let control = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &labels,
                NSSegmentSwitchTracking::SelectOne,
                Some(target),
                Some(sel!(modeChosen:)),
                mtm,
            )
        };
        control.setAccessibilityLabel(Some(&NSString::from_str(
            language.text(Key::SettingsModeLabel),
        )));
        let this = Self::alloc(mtm).set_ivars(control);
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let switch: Retained<Self> = unsafe { msg_send![super(this), init] };
        let toolbar = NSToolbar::initWithIdentifier(
            NSToolbar::alloc(mtm),
            ns_string!("BreatherSettingsToolbar"),
        );
        toolbar.setDelegate(Some(ProtocolObject::from_ref(&*switch)));
        // Room for labels under the items would leave a strip under the title.
        toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
        window.setToolbar(Some(&toolbar));
        switch
    }

    pub fn show(&self, mode: SettingsMode) {
        self.ivars().setSelectedSegment(segment_of(mode));
    }
}

pub fn build(
    delegate: &ProtocolObject<dyn NSWindowDelegate>,
    mtm: MainThreadMarker,
) -> Retained<NSWindow> {
    // The sidebar reaches the top of the window, under the title bar.
    let style = NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    let window = window::closable(FIRST_SIZE, style, mtm);
    window.setContentMinSize(SMALLEST_SIZE);
    window.setDelegate(Some(delegate));
    window
}

/// Gives the window the size and place of the last time, or the first size in
/// the middle of the screen, and keeps them from now on. Call once the content
/// and the toolbar are there, as both can change the size.
pub fn remember_frame(window: &NSWindow) {
    window.setContentSize(FIRST_SIZE);
    window.center();
    window.setFrameAutosaveName(ns_string!("BreatherSettings"));
}

/// The list beside the page, as a sidebar of the system. The list keeps its
/// width, the page takes the rest.
pub fn content(
    sidebar: &NSView,
    page: &NSView,
    mtm: MainThreadMarker,
) -> Retained<NSSplitViewController> {
    let split = NSSplitViewController::new(mtm);
    let list = NSSplitViewItem::sidebarWithViewController(&below_title_bar(sidebar, mtm));
    list.setCanCollapse(false);
    list.setMinimumThickness(SIDEBAR_WIDTH);
    list.setMaximumThickness(SIDEBAR_WIDTH);
    split.addSplitViewItem(&list);
    let page = below_title_bar(page, mtm);
    split.addSplitViewItem(&NSSplitViewItem::splitViewItemWithViewController(&page));
    split
}

/// A pane whose content stays clear of the title bar, so that nothing scrolls
/// under it.
fn below_title_bar(content: &NSView, mtm: MainThreadMarker) -> Retained<NSViewController> {
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, FIRST_SIZE));
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.addSubview(content);
    let safe = view.safeAreaLayoutGuide();
    for pin in [
        content
            .leadingAnchor()
            .constraintEqualToAnchor(&safe.leadingAnchor()),
        content
            .trailingAnchor()
            .constraintEqualToAnchor(&safe.trailingAnchor()),
        content
            .topAnchor()
            .constraintEqualToAnchor(&safe.topAnchor()),
        content
            .bottomAnchor()
            .constraintEqualToAnchor(&safe.bottomAnchor()),
    ] {
        pin.setActive(true);
    }
    let controller = NSViewController::new(mtm);
    controller.setView(&view);
    controller
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::ClassType;

    #[test]
    fn the_class_matches_what_the_toolbar_declares() {
        // Registering a class checks every method against its protocol.
        let _ = ModeSwitch::class();
    }

    #[test]
    fn the_title_starts_where_the_sidebar_ends() {
        // SAFETY: a constant string of AppKit.
        let separator = unsafe { NSToolbarSidebarTrackingSeparatorItemIdentifier };

        assert_eq!(&*identifiers().objectAtIndex(0), separator);
    }

    #[test]
    fn every_mode_has_its_own_segment() {
        for mode in [SettingsMode::Simple, SettingsMode::Expert] {
            assert_eq!(mode_at(segment_of(mode)), Some(mode));
        }
        assert_eq!(mode_at(-1), None);
        assert_eq!(mode_at(2), None);
    }
}
