//! The view of a theme, between the backdrop and the controls.

use breather_core::i18n::Language;
use breather_core::theme::Scene;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSFont, NSLayoutGuide, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::CALayer;

use super::loads::{Loaded, Loads};
use super::picture::{Arrival, Picture};
use super::web_page::{Source, WebPage};
use super::{breathing, clock_face};

/// The part of the screen, from the top, in whose middle a theme draws, so
/// that it stays clear of the controls below.
const STAGE_BAND: f64 = 0.55;
const SENTENCE_WIDTH: f64 = 0.7;

define_class!(
    // SAFETY: `NSView` may be subclassed and `StageView` does not implement
    // `Drop`.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct StageView;

    impl StageView {
        // A theme takes no click, so that it never covers a button.
        #[unsafe(method_id(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> Option<Retained<NSView>> {
            None
        }
    }
);

/// What of a theme arrives later, or can still fail.
enum Content {
    Drawn,
    Picture(Picture),
    Page(WebPage),
}

pub struct Stage {
    view: Retained<StageView>,
    content: Content,
    /// Whether the theme is there to be seen.
    ready: bool,
}

impl Stage {
    /// `None` for the Simple theme, which is the backdrop alone.
    pub fn new(
        scene: &Scene,
        language: Language,
        frame: NSRect,
        scale: f64,
        loads: &Loads,
        mtm: MainThreadMarker,
    ) -> Option<Self> {
        if matches!(scene, Scene::Simple) {
            return None;
        }
        let this = StageView::alloc(mtm).set_ivars(());
        // SAFETY: the signature is that of `NSView`'s initialiser.
        let view: Retained<StageView> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        let mut content = Content::Drawn;
        match scene {
            Scene::Simple => {}
            Scene::Page { folder, file } => {
                let (folder, file) = (folder.clone(), file.clone());
                let source = Source::Folder { folder, file };
                content = add_page(&view, source, frame, loads, mtm);
            }
            Scene::Site(address) => {
                let source = Source::Site(address.clone());
                content = add_page(&view, source, frame, loads, mtm);
            }
            Scene::Picture { path, fit } => {
                let (shown, picture) = Picture::new(path, *fit, frame, scale, loads, mtm);
                view.addSubview(&shown);
                content = Content::Picture(picture);
            }
            Scene::Sentence(sentence) => {
                let label = sentence_label(sentence, frame.size.width, mtm);
                center_in_band(&view, &label);
                label
                    .widthAnchor()
                    .constraintLessThanOrEqualToAnchor_multiplier(
                        &view.widthAnchor(),
                        SENTENCE_WIDTH,
                    )
                    .setActive(true);
            }
            Scene::Clock => center_in_band(&view, &clock_face::view(mtm)),
            Scene::Breathing => center_in_band(&view, &breathing::view(language, mtm)),
        }
        let ready = matches!(content, Content::Drawn);
        Some(Self {
            view,
            content,
            ready,
        })
    }

    /// Whether the theme is there to be seen.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Brings in what it waits for. `Shown` is said once; `Failed` also of a
    /// page that was shown before.
    pub fn take(&mut self, loaded: &Loaded) -> Arrival {
        let arrival = match &self.content {
            Content::Drawn => Arrival::Other,
            Content::Picture(picture) => picture.take(loaded),
            Content::Page(page) => page.take(loaded),
        };
        match arrival {
            Arrival::Shown if self.ready => Arrival::Other,
            Arrival::Shown => {
                self.ready = true;
                Arrival::Shown
            }
            Arrival::Other | Arrival::Failed => arrival,
        }
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }
}

fn add_page(
    stage: &NSView,
    source: Source,
    frame: NSRect,
    loads: &Loads,
    mtm: MainThreadMarker,
) -> Content {
    let page = WebPage::new(source, frame, loads, mtm);
    stage.addSubview(page.view());
    Content::Page(page)
}

fn sentence_label(sentence: &str, width: f64, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(sentence), mtm);
    label.setSelectable(false);
    label.setFont(Some(&NSFont::systemFontOfSize(40.0)));
    label.setAlignment(NSTextAlignment::Center);
    label.setPreferredMaxLayoutWidth(width * SENTENCE_WIDTH);
    label
}

/// Adds `content` in the middle of the part of the stage that the controls
/// leave free.
fn center_in_band(stage: &NSView, content: &NSView) {
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    stage.addSubview(content);
    let band = NSLayoutGuide::new();
    stage.addLayoutGuide(&band);
    for pin in [
        band.topAnchor().constraintEqualToAnchor(&stage.topAnchor()),
        band.heightAnchor()
            .constraintEqualToAnchor_multiplier(&stage.heightAnchor(), STAGE_BAND),
        content
            .centerYAnchor()
            .constraintEqualToAnchor(&band.centerYAnchor()),
        content
            .centerXAnchor()
            .constraintEqualToAnchor(&stage.centerXAnchor()),
    ] {
        pin.setActive(true);
    }
}

/// A view whose layers are all drawn by the caller, and its root layer.
pub fn hosting_view(size: NSSize, mtm: MainThreadMarker) -> (Retained<NSView>, Retained<CALayer>) {
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, size));
    let layer = CALayer::layer();
    // The layer is set first, which makes the view host it.
    view.setLayer(Some(&layer));
    view.setWantsLayer(true);
    (view, layer)
}

pub fn fix_size(view: &NSView, width: f64, height: f64) {
    view.widthAnchor()
        .constraintEqualToConstant(width)
        .setActive(true);
    view.heightAnchor()
        .constraintEqualToConstant(height)
        .setActive(true);
}
