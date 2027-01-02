use breather_core::config::{Appearance, Background, DEFAULT_COLOR, GradientPreset, Rgb};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSBox, NSBoxType, NSColor,
    NSTitlePosition, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView,
};
use objc2_foundation::{NSArray, NSPoint, NSRect};
use objc2_quartz_core::CAGradientLayer;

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
            view.setFillColor(&ns_color(color, alpha));
            Retained::into_super(view)
        }
        Background::Gradient { gradient } => gradient_view(gradient, alpha, frame, mtm),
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

pub fn ns_color(color: Rgb, alpha: f64) -> Retained<NSColor> {
    let part = |value: u8| f64::from(value) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(
        part(color.red),
        part(color.green),
        part(color.blue),
        alpha,
    )
}

/// From the top left corner to the bottom right one.
fn gradient_view(
    gradient: GradientPreset,
    alpha: f64,
    frame: NSRect,
    mtm: MainThreadMarker,
) -> Retained<NSView> {
    let ends = gradient
        .colors()
        .map(|color| ns_color(color, 1.0).CGColor());
    let colors: [&AnyObject; 2] = [ends[0].as_ref(), ends[1].as_ref()];
    let layer = CAGradientLayer::new();
    // SAFETY: the colors of a gradient layer are `CGColor`s.
    unsafe { layer.setColors(Some(&NSArray::from_slice(&colors))) };
    layer.setStartPoint(NSPoint::new(0.0, 1.0));
    layer.setEndPoint(NSPoint::new(1.0, 0.0));
    let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
    // The layer is set first, which makes the view host it.
    view.setLayer(Some(&layer));
    view.setWantsLayer(true);
    view.setAlphaValue(alpha);
    view
}

/// The system appearance whose text colors can be read on the background.
pub fn text_appearance(background: Background) -> Option<Retained<NSAppearance>> {
    // SAFETY: the names are constants that AppKit initialises before any code
    // of the process runs.
    let name = unsafe {
        if has_light_text(background) {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    NSAppearance::appearanceNamed(name)
}

pub fn has_light_text(background: Background) -> bool {
    !matches!(background, Background::Color { color } if is_light(color))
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
    fn a_stored_color_keeps_its_parts_in_srgb() {
        let stored = Rgb {
            red: 255,
            green: 51,
            blue: 0,
        };

        let color = ns_color(stored, 0.5);

        let parts = [
            color.redComponent(),
            color.greenComponent(),
            color.blueComponent(),
            color.alphaComponent(),
        ];
        assert_eq!(parts, [1.0, 0.2, 0.0, 0.5]);
    }

    #[test]
    fn dark_text_only_on_light_backgrounds() {
        let rgb = |red, green, blue| Rgb { red, green, blue };

        assert!(is_light(rgb(255, 255, 255)));
        assert!(is_light(rgb(240, 230, 90)));
        assert!(!is_light(rgb(30, 30, 46)));
        assert!(!is_light(rgb(0, 0, 255)));
    }
}
