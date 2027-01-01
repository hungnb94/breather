//! The view of a theme, between the backdrop and the controls.

use breather_core::theme::Scene;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSFont, NSLayoutGuide, NSTextAlignment, NSTextField, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSString};

/// The part of the screen, from the top, in whose middle a sentence sits, so
/// that it stays clear of the controls below.
const SENTENCE_BAND: f64 = 0.55;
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

pub struct Stage {
    view: Retained<StageView>,
}

impl Stage {
    /// `None` for the Simple theme, which is the backdrop alone.
    pub fn new(scene: &Scene, frame: NSRect, mtm: MainThreadMarker) -> Option<Self> {
        let sentence = match scene {
            Scene::Simple => return None,
            Scene::Sentence(sentence) => sentence,
        };
        let this = StageView::alloc(mtm).set_ivars(());
        // SAFETY: the signature is that of `NSView`'s initialiser.
        let view: Retained<StageView> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        add_sentence(&view, sentence, frame.size.width, mtm);
        Some(Self { view })
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }
}

fn add_sentence(stage: &NSView, sentence: &str, width: f64, mtm: MainThreadMarker) {
    let label = NSTextField::wrappingLabelWithString(&NSString::from_str(sentence), mtm);
    label.setSelectable(false);
    label.setFont(Some(&NSFont::systemFontOfSize(40.0)));
    label.setAlignment(NSTextAlignment::Center);
    label.setPreferredMaxLayoutWidth(width * SENTENCE_WIDTH);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    stage.addSubview(&label);
    let band = NSLayoutGuide::new();
    stage.addLayoutGuide(&band);
    for pin in [
        band.topAnchor().constraintEqualToAnchor(&stage.topAnchor()),
        band.heightAnchor()
            .constraintEqualToAnchor_multiplier(&stage.heightAnchor(), SENTENCE_BAND),
        label
            .centerYAnchor()
            .constraintEqualToAnchor(&band.centerYAnchor()),
        label
            .centerXAnchor()
            .constraintEqualToAnchor(&stage.centerXAnchor()),
        label
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor_multiplier(&stage.widthAnchor(), SENTENCE_WIDTH),
    ] {
        pin.setActive(true);
    }
}
