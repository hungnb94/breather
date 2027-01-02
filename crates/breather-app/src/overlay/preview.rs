//! A theme or a break seen on the whole screen, until a click or Escape.

use breather_core::config::Appearance;
use breather_core::i18n::{Key, Language};
use breather_core::theme::{SIMPLE, Scene, ThemeId};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearanceCustomization, NSAutoresizingMaskOptions, NSEvent, NSLayoutAttribute, NSStackView,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSString};

use super::backdrop::{backdrop, text_appearance};
use super::loads::{Loaded, Loads};
use super::panel::{BreakPanel, break_window, frame_controls};
use super::picture::Arrival;
use super::stage::Stage;

const ESCAPE_KEY: u16 = 53;

/// Why the preview shows Simple although another theme was asked for.
pub fn failure_note(theme: &ThemeId, scene: &Scene, language: Language) -> Option<String> {
    (*scene == Scene::Simple && theme.as_str() != SIMPLE)
        .then(|| language.text(Key::PreviewNothingToShow).to_owned())
}

define_class!(
    // SAFETY: `NSView` may be subclassed and `DismissView` does not implement
    // `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Box<dyn Fn()>]
    /// Covers the preview and takes every click and Escape.
    struct DismissView;

    impl DismissView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            (self.ivars())();
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            if event.keyCode() == ESCAPE_KEY {
                (self.ivars())();
            }
        }

        #[unsafe(method(cancelOperation:))]
        fn cancel_operation(&self, _sender: Option<&AnyObject>) {
            (self.ivars())();
        }
    }
);

impl DismissView {
    fn new(frame: NSRect, dismiss: Box<dyn Fn()>, mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(dismiss);
        // SAFETY: the signature is that of `NSView`'s initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// What a preview shows.
#[derive(Clone, Copy)]
pub struct Content<'a> {
    pub scene: &'a Scene,
    pub appearance: Appearance,
    /// Why it is not what was asked for.
    pub note: Option<&'a str>,
}

pub struct Preview {
    window: Retained<BreakPanel>,
    stage: Option<Stage>,
    hint: Retained<NSStackView>,
    language: Language,
    /// Said when what the theme waits for cannot be shown.
    failure: Key,
}

impl Preview {
    /// Opens over `screen`. `dismiss` is called on a click and on Escape, from
    /// the window's own event handling.
    pub fn open(
        screen: NSRect,
        content: Content<'_>,
        language: Language,
        dismiss: Box<dyn Fn()>,
        loads: &Loads,
        mtm: MainThreadMarker,
    ) -> Self {
        let Content {
            scene,
            appearance,
            note,
        } = content;
        let window = break_window(screen, mtm);
        window.setAppearance(text_appearance(appearance.background).as_deref());
        let bounds = NSRect::new(NSPoint::ZERO, screen.size);
        let stage = Stage::new(
            scene,
            language,
            bounds,
            window.backingScaleFactor(),
            loads,
            mtm,
        );
        let hint = NSStackView::new(mtm);
        if let Some(content) = window.contentView() {
            let sizable = NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable;
            let behind = backdrop(&appearance, bounds, mtm);
            behind.setAutoresizingMask(sizable);
            content.addSubview(&behind);
            if let Some(stage) = &stage {
                content.addSubview(stage.view());
            }
            add_hint(&content, &hint, note, language, mtm);
            let cover = DismissView::new(bounds, dismiss, mtm);
            cover.setAutoresizingMask(sizable);
            content.addSubview(&cover);
            window.makeFirstResponder(Some(&cover));
        }
        window.orderFrontRegardless();
        window.makeKeyWindow();
        Self {
            window,
            stage,
            hint,
            language,
            failure: match scene {
                Scene::Page { .. } | Scene::Site(_) => Key::PreviewPageFailed,
                _ => Key::PreviewNothingToShow,
            },
        }
    }

    /// Brings in what the theme waits for, or says that it cannot be shown.
    pub fn take_loaded(&mut self, loaded: &Loaded, mtm: MainThreadMarker) {
        let Some(stage) = &mut self.stage else {
            return;
        };
        if matches!(stage.take(loaded), Arrival::Failed) {
            stage.view().removeFromSuperview();
            self.stage = None;
            let note = self.language.text(self.failure);
            let label = NSTextField::labelWithString(&NSString::from_str(note), mtm);
            self.hint.insertArrangedSubview_atIndex(&label, 0);
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.window.orderOut(None);
    }
}

/// The reason, if any, and how to close, where the controls of a break are.
fn add_hint(
    content: &NSView,
    column: &NSStackView,
    note: Option<&str>,
    language: Language,
    mtm: MainThreadMarker,
) {
    column.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    column.setAlignment(NSLayoutAttribute::CenterX);
    column.setSpacing(8.0);
    for text in note
        .into_iter()
        .chain([language.text(Key::PreviewCloseHint)])
    {
        let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
        column.addArrangedSubview(&label);
    }
    column.setTranslatesAutoresizingMaskIntoConstraints(false);
    content.addSubview(column);
    column
        .centerXAnchor()
        .constraintEqualToAnchor(&content.centerXAnchor())
        .setActive(true);
    frame_controls(content, column, mtm);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_with_nothing_to_show_says_so() {
        let note =
            |id: &str, scene| failure_note(&ThemeId::new(id), &scene, Language::English).is_some();

        assert!(note("u1", Scene::Simple));
        assert!(!note("simple", Scene::Simple));
        assert!(!note("clock", Scene::Clock));
    }
}
