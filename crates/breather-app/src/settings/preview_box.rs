//! The small picture of a break on its page.

use breather_core::config::Appearance;
use breather_core::i18n::{Key, Language};
use breather_core::theme::Scene;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityImageRole, NSAppearanceCustomization,
    NSAutoresizingMaskOptions, NSFont, NSImage, NSImageView, NSLayoutAttribute, NSStackView,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString, ns_string};

use crate::overlay::{Arrival, Loads, Stage, backdrop, text_appearance};

const SHOWN: NSSize = NSSize::new(320.0, 200.0);
/// A theme is laid out for a screen of this size and then shrunk, as some of
/// what it draws has a size of its own.
const SCREEN: NSSize = NSSize::new(1280.0, 800.0);
/// Pictures are read sharp enough for a Retina screen.
const PIXELS_PER_POINT: f64 = 2.0;
const CORNER_RADIUS: f64 = 8.0;

/// The symbol that stands for a page, which only a break or the full preview
/// loads. `None` for a theme that the box draws itself.
fn card_symbol(scene: &Scene) -> Option<&'static str> {
    match scene {
        Scene::Site(_) => Some("globe"),
        Scene::Page { .. } => Some("doc.richtext"),
        Scene::Simple
        | Scene::Sentence(_)
        | Scene::Clock
        | Scene::Breathing
        | Scene::Picture { .. } => None,
    }
}

/// What the box shows: a theme over the background of a break.
pub struct Look<'a> {
    pub scene: &'a Scene,
    pub appearance: Appearance,
    /// The name of the theme.
    pub name: &'a str,
}

/// Whether `new` has another backdrop than `old`.
fn repaints(old: &Appearance, new: &Appearance) -> bool {
    old.background != new.background || old.opacity != new.opacity
}

pub struct PreviewBox {
    view: Retained<NSView>,
    backdrop: Retained<NSView>,
    appearance: Appearance,
    stage: Option<Stage>,
    loads: Loads,
}

impl PreviewBox {
    pub fn new(look: &Look<'_>, language: Language, loads: Loads, mtm: MainThreadMarker) -> Self {
        let bounds = NSRect::new(NSPoint::ZERO, SHOWN);
        let view = NSView::initWithFrame(NSView::alloc(mtm), bounds);
        view.setWantsLayer(true);
        if let Some(layer) = view.layer() {
            layer.setCornerRadius(CORNER_RADIUS);
            layer.setMasksToBounds(true);
        }
        for pin in [
            view.widthAnchor().constraintEqualToConstant(SHOWN.width),
            view.heightAnchor().constraintEqualToConstant(SHOWN.height),
        ] {
            pin.setActive(true);
        }
        view.setAppearance(text_appearance(look.appearance.background).as_deref());
        name_as_image(
            &view,
            &language.format(Key::PreviewLabel, &[("theme", look.name)]),
        );
        let backdrop = behind(&look.appearance, bounds, mtm);
        view.addSubview(&backdrop);
        let stage = match card_symbol(look.scene) {
            Some(symbol) => {
                add_card(&view, symbol, look.name, mtm);
                None
            }
            None => add_theme(&view, look.scene, language, &loads, mtm),
        };
        Self {
            view,
            backdrop,
            appearance: look.appearance,
            stage,
            loads,
        }
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }

    /// Follows a background or an opacity that is being dragged.
    pub fn paint(&mut self, appearance: Appearance, mtm: MainThreadMarker) {
        if !repaints(&self.appearance, &appearance) {
            return;
        }
        self.appearance = appearance;
        self.view
            .setAppearance(text_appearance(appearance.background).as_deref());
        let backdrop = behind(&appearance, self.view.bounds(), mtm);
        self.view.replaceSubview_with(&self.backdrop, &backdrop);
        self.backdrop = backdrop;
    }

    /// Brings in the picture the theme waits for.
    pub fn show_loaded(&mut self) {
        for loaded in self.loads.finished() {
            let Some(stage) = &mut self.stage else {
                continue;
            };
            if matches!(stage.take(&loaded), Arrival::Failed) {
                stage.view().removeFromSuperview();
                self.stage = None;
            }
        }
    }
}

/// VoiceOver reads the box as one picture.
fn name_as_image(view: &NSView, label: &str) {
    view.setAccessibilityElement(true);
    // SAFETY: a constant string of AppKit.
    view.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
    view.setAccessibilityLabel(Some(&NSString::from_str(label)));
}

/// The background of the break. A blur in the box blurs the window, not what
/// is behind it.
fn behind(appearance: &Appearance, bounds: NSRect, mtm: MainThreadMarker) -> Retained<NSView> {
    let view = backdrop(appearance, bounds, mtm);
    if let Some(blur) = view.downcast_ref::<NSVisualEffectView>() {
        blur.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
    }
    view
}

fn add_theme(
    view: &NSView,
    scene: &Scene,
    language: Language,
    loads: &Loads,
    mtm: MainThreadMarker,
) -> Option<Stage> {
    let screen = NSRect::new(NSPoint::ZERO, SCREEN);
    let scale = PIXELS_PER_POINT * SHOWN.width / SCREEN.width;
    let stage = Stage::new(scene, language, screen, scale, loads, mtm)?;
    let shrunk = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, SHOWN));
    shrunk.setBoundsSize(SCREEN);
    // Resizing would follow the frame of `shrunk`, not its larger bounds.
    stage
        .view()
        .setAutoresizingMask(NSAutoresizingMaskOptions::ViewNotSizable);
    shrunk.addSubview(stage.view());
    view.addSubview(&shrunk);
    Some(stage)
}

fn add_card(view: &NSView, symbol: &str, name: &str, mtm: MainThreadMarker) {
    let card = NSStackView::new(mtm);
    card.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    card.setAlignment(NSLayoutAttribute::CenterX);
    let symbol = NSString::from_str(symbol);
    if let Some(image) =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&symbol, Some(ns_string!("")))
    {
        let icon = NSImageView::imageViewWithImage(&image, mtm);
        icon.widthAnchor()
            .constraintEqualToConstant(48.0)
            .setActive(true);
        icon.heightAnchor()
            .constraintEqualToConstant(48.0)
            .setActive(true);
        icon.setImageScaling(objc2_app_kit::NSImageScaling::ScaleProportionallyUpOrDown);
        card.addArrangedSubview(&icon);
    }
    let label = NSTextField::labelWithString(&NSString::from_str(name), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(15.0)));
    card.addArrangedSubview(&label);
    card.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.addSubview(&card);
    for pin in [
        card.centerXAnchor()
            .constraintEqualToAnchor(&view.centerXAnchor()),
        card.centerYAnchor()
            .constraintEqualToAnchor(&view.centerYAnchor()),
        label
            .widthAnchor()
            .constraintLessThanOrEqualToAnchor(&view.widthAnchor()),
    ] {
        pin.setActive(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::{Background, BreakConfig, BreakId};
    use breather_core::theme::library::PictureFit;

    #[test]
    fn only_the_background_and_the_opacity_paint_the_box_anew() {
        let old = BreakConfig::normal(BreakId(1)).appearance;
        let mut faded = old;
        faded.opacity -= 1;
        let blurred = Appearance {
            background: Background::Blur,
            ..old
        };
        let slower = Appearance {
            fade_in_ms: old.fade_in_ms + 1,
            ..old
        };

        assert!(repaints(&old, &faded));
        assert!(repaints(&old, &blurred));
        assert!(!repaints(&old, &slower));
    }

    #[test]
    fn a_page_is_never_loaded_into_the_box() {
        let page = Scene::Page {
            folder: "f".into(),
            file: "index.html".to_owned(),
        };
        let site = Scene::Site("https://example.com".to_owned());

        assert_eq!(card_symbol(&page), Some("doc.richtext"));
        assert_eq!(card_symbol(&site), Some("globe"));
        let picture = Scene::Picture {
            path: "p.png".into(),
            fit: PictureFit::Fill,
        };
        for drawn in [Scene::Simple, Scene::Clock, Scene::Breathing, picture] {
            assert_eq!(card_symbol(&drawn), None, "{drawn:?}");
        }
    }
}
