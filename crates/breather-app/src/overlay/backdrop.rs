use breather_core::config::{Appearance, Background, DEFAULT_COLOR, Rgb};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBox, NSBoxType, NSColor,
    NSTitlePosition, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView,
};
use objc2_foundation::NSRect;

/// The view behind the texts. The opacity applies to it alone, so that the
/// countdown and the buttons stay solid.
pub fn backdrop(appearance: &Appearance, frame: NSRect, mtm: MainThreadMarker) -> Retained<NSView> {
    let alpha = f64::from(appearance.opacity) / 100.0;
    // The engine draws the color of a random background before it gets here.
    let background = match appearance.background {
        Background::RandomColor => Background::Color {
            color: DEFAULT_COLOR,
        },
        chosen => chosen,
    };
    match background {
        Background::Color { color } => {
            let view = NSBox::initWithFrame(NSBox::alloc(mtm), frame);
            view.setBoxType(NSBoxType::Custom);
            view.setTitlePosition(NSTitlePosition::NoTitle);
            view.setBorderWidth(0.0);
            view.setFillColor(&NSColor::colorWithSRGBRed_green_blue_alpha(
                f64::from(color.red) / 255.0,
                f64::from(color.green) / 255.0,
                f64::from(color.blue) / 255.0,
                alpha,
            ));
            Retained::into_super(view)
        }
        Background::Blur | Background::RandomColor => {
            let view = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
            view.setMaterial(NSVisualEffectMaterial::FullScreenUI);
            view.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
            view.setState(NSVisualEffectState::Active);
            view.setAlphaValue(alpha);
            Retained::into_super(view)
        }
    }
}

/// The system appearance whose text colors can be read on the background.
pub fn text_appearance(background: Background) -> Option<Retained<NSAppearance>> {
    let light = matches!(background, Background::Color { color } if is_light(color));
    // SAFETY: the names are constants that AppKit initialises before any code
    // of the process runs.
    let name = unsafe {
        if light {
            NSAppearanceNameAqua
        } else {
            NSAppearanceNameDarkAqua
        }
    };
    NSAppearance::appearanceNamed(name)
}

fn is_light(color: Rgb) -> bool {
    // Rec. 709 luma in thousandths.
    let luma =
        213 * u32::from(color.red) + 715 * u32::from(color.green) + 72 * u32::from(color.blue);
    luma > 140 * 1000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_text_only_on_light_backgrounds() {
        let rgb = |red, green, blue| Rgb { red, green, blue };

        assert!(is_light(rgb(255, 255, 255)));
        assert!(is_light(rgb(240, 230, 90)));
        assert!(!is_light(rgb(30, 30, 46)));
        assert!(!is_light(rgb(0, 0, 255)));
    }
}
