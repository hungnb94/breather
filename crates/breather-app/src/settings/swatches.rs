//! The built-in backgrounds of a break as a row of small squares each.

use block2::RcBlock;
use breather_core::config::{Background, BreakId, GradientPreset, PRESET_COLORS, Rgb};
use breather_core::i18n::Key;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2_app_kit::{
    NSAccessibility, NSBezierPath, NSButton, NSColor, NSColorWell, NSGradient, NSImage, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::form::{Form, edit_break};

const SIZE: f64 = 24.0;
const CORNER_RADIUS: f64 = 5.0;
/// The ring around the chosen square, inside it.
const RING_WIDTH: f64 = 3.0;

const GRADIENT_NAMES: [Key; 6] = [
    Key::GradientOcean,
    Key::GradientForest,
    Key::GradientDusk,
    Key::GradientPlum,
    Key::GradientEmber,
    Key::GradientMidnight,
];

/// The names of `PRESET_COLORS`, in their order.
const COLOR_NAMES: [Key; 6] = [
    Key::ColorCharcoal,
    Key::ColorNavy,
    Key::ColorPine,
    Key::ColorPlum,
    Key::ColorWine,
    Key::ColorSlate,
];

fn gradients() -> impl Iterator<Item = (Background, Key)> {
    let backgrounds = GradientPreset::ALL.map(|gradient| Background::Gradient { gradient });
    backgrounds.into_iter().zip(GRADIENT_NAMES)
}

fn colors() -> impl Iterator<Item = (Background, Key)> {
    let backgrounds = PRESET_COLORS.map(|color| Background::Color { color });
    backgrounds.into_iter().zip(COLOR_NAMES)
}

/// A square and the background it stands for.
type Square = (Background, Retained<NSButton>);

pub struct Squares(Vec<Square>);

impl Squares {
    /// Moves the ring to the square of `shown`, if it has one.
    pub fn show(&self, shown: Background) {
        for (background, button) in &self.0 {
            let chosen = *background == shown;
            if button.isAccessibilitySelected() != chosen {
                button.setImage(Some(&square(ends(*background), chosen)));
                button.setAccessibilitySelected(chosen);
            }
        }
    }
}

/// A row of gradients, and a row of colors with `well`, the free choice.
pub fn rows(form: &mut Form<'_>, id: BreakId, shown: Background, well: &NSColorWell) -> Squares {
    let label = form.text_of(Key::BackgroundGradient);
    let mut squares = buttons(form, id, shown, label, gradients());
    row(form, label, &squares, None);
    let label = form.text_of(Key::Color);
    let colors = buttons(form, id, shown, label, colors());
    row(form, label, &colors, Some(well));
    squares.extend(colors);
    Squares(squares)
}

fn row(form: &mut Form<'_>, label: &str, squares: &[Square], well: Option<&NSView>) {
    let mut views: Vec<&NSView> = squares
        .iter()
        .map(|(_, button)| -> &NSView { button })
        .collect();
    views.extend(well);
    form.row(label, &views);
}

fn buttons(
    form: &mut Form<'_>,
    id: BreakId,
    shown: Background,
    group: &str,
    choices: impl Iterator<Item = (Background, Key)>,
) -> Vec<Square> {
    choices
        .map(|(background, key)| {
            let name = form.text_of(key);
            let chosen = background == shown;
            let label = format!("{group}: {name}");
            let button = form.picture_button(
                &square(ends(background), chosen),
                &label,
                chosen,
                move |config| {
                    edit_break(config, id, |entry| entry.appearance.background = background);
                },
            );
            button.setToolTip(Some(&NSString::from_str(name)));
            (background, button)
        })
        .collect()
}

/// The colors at the two ends of a square.
fn ends(background: Background) -> [Rgb; 2] {
    match background {
        Background::Color { color } => [color, color],
        Background::Gradient { gradient } => gradient.colors(),
        Background::Blur | Background::RandomColor => [PRESET_COLORS[0]; 2],
    }
}

fn color_of(color: Rgb) -> Retained<NSColor> {
    let part = |value: u8| f64::from(value) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(
        part(color.red),
        part(color.green),
        part(color.blue),
        1.0,
    )
}

/// Drawn anew each time, so that the ring follows the accent color.
fn square(ends: [Rgb; 2], chosen: bool) -> Retained<NSImage> {
    let draw = RcBlock::new(move |bounds: NSRect| -> Bool {
        let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
            bounds,
            CORNER_RADIUS,
            CORNER_RADIUS,
        );
        let [start, end] = ends.map(color_of);
        if let Some(gradient) =
            NSGradient::initWithStartingColor_endingColor(NSGradient::alloc(), &start, &end)
        {
            gradient.drawInBezierPath_angle(&path, -45.0);
        }
        if chosen {
            let inside = NSRect::new(
                NSPoint::new(
                    bounds.origin.x + RING_WIDTH / 2.0,
                    bounds.origin.y + RING_WIDTH / 2.0,
                ),
                NSSize::new(
                    bounds.size.width - RING_WIDTH,
                    bounds.size.height - RING_WIDTH,
                ),
            );
            let ring = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                inside,
                CORNER_RADIUS,
                CORNER_RADIUS,
            );
            ring.setLineWidth(RING_WIDTH);
            NSColor::controlAccentColor().setStroke();
            ring.stroke();
        }
        Bool::YES
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(SIZE, SIZE), false, &draw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_background_has_a_square_with_its_own_name() {
        let choices: Vec<_> = gradients().chain(colors()).collect();

        assert_eq!(choices.len(), 12);
        for (index, (background, _)) in choices.iter().enumerate() {
            assert!(
                choices[..index]
                    .iter()
                    .all(|(other, _)| other != background)
            );
        }
        for names in [GRADIENT_NAMES, COLOR_NAMES] {
            for (index, name) in names.iter().enumerate() {
                assert!(!names[..index].contains(name), "{name:?}");
            }
        }
    }
}
