//! What fills the break screen behind its text.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

/// The background of a new break with a color.
pub const DEFAULT_COLOR: Rgb = Rgb {
    red: 30,
    green: 30,
    blue: 46,
};

const RANDOM_BRIGHTEST: u16 = 96;
const RANDOM_DARKEST: u16 = 40;

impl Rgb {
    /// The color of the hue, dark enough for light text whatever the hue.
    pub fn of_hue(degrees: u16) -> Self {
        let degrees = degrees % 360;
        let step = degrees % 60;
        let span = RANDOM_BRIGHTEST - RANDOM_DARKEST;
        let rising = RANDOM_DARKEST + span * step / 60;
        let falling = RANDOM_BRIGHTEST - span * step / 60;
        let (red, green, blue) = match degrees / 60 {
            0 => (RANDOM_BRIGHTEST, rising, RANDOM_DARKEST),
            1 => (falling, RANDOM_BRIGHTEST, RANDOM_DARKEST),
            2 => (RANDOM_DARKEST, RANDOM_BRIGHTEST, rising),
            3 => (RANDOM_DARKEST, falling, RANDOM_BRIGHTEST),
            4 => (rising, RANDOM_DARKEST, RANDOM_BRIGHTEST),
            _ => (RANDOM_BRIGHTEST, RANDOM_DARKEST, falling),
        };
        let channel = |value: u16| u8::try_from(value).unwrap_or(u8::MAX);
        Self {
            red: channel(red),
            green: channel(green),
            blue: channel(blue),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    Color {
        color: Rgb,
    },
    Blur,
    /// Another color for each break.
    RandomColor,
    /// Stored by name, so that its shades can still be tuned.
    Gradient {
        gradient: GradientPreset,
    },
}

/// A built-in gradient, dark enough for the light text of the break screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GradientPreset {
    Ocean,
    Forest,
    Dusk,
    Plum,
    Ember,
    Midnight,
}

const fn rgb(red: u8, green: u8, blue: u8) -> Rgb {
    Rgb { red, green, blue }
}

impl GradientPreset {
    pub const ALL: [Self; 6] = [
        Self::Ocean,
        Self::Forest,
        Self::Dusk,
        Self::Plum,
        Self::Ember,
        Self::Midnight,
    ];

    /// The colors of the two ends.
    pub const fn colors(self) -> [Rgb; 2] {
        match self {
            Self::Ocean => [rgb(12, 74, 110), rgb(17, 94, 89)],
            Self::Forest => [rgb(20, 83, 45), rgb(6, 55, 48)],
            Self::Dusk => [rgb(76, 29, 149), rgb(131, 24, 67)],
            Self::Plum => [rgb(59, 7, 100), rgb(30, 27, 75)],
            Self::Ember => [rgb(124, 45, 18), rgb(88, 18, 42)],
            Self::Midnight => [rgb(30, 41, 59), rgb(15, 23, 42)],
        }
    }
}

/// WCAG relative luminance of sRGB parts from 0 to 1.
pub fn luminance(parts: [f64; 3]) -> f64 {
    let [red, green, blue] = parts.map(linear);
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

/// `parts` in the same hue, as bright as `most` allows.
pub fn dimmed(parts: [f64; 3], most: f64) -> [f64; 3] {
    let found = luminance(parts);
    if found <= most {
        return parts;
    }
    parts.map(|part| encoded(linear(part) * most / found))
}

fn linear(part: f64) -> f64 {
    if part <= 0.04045 {
        part / 12.92
    } else {
        ((part + 0.055) / 1.055).powf(2.4)
    }
}

fn encoded(linear: f64) -> f64 {
    if linear <= 0.04045 / 12.92 {
        linear * 12.92
    } else {
        1.055 * linear.powf(1.0 / 2.4) - 0.055
    }
}

/// The built-in colors beside the free choice.
pub const PRESET_COLORS: [Rgb; 6] = [
    DEFAULT_COLOR,
    rgb(15, 48, 87),
    rgb(20, 68, 52),
    rgb(68, 32, 90),
    rgb(101, 28, 46),
    rgb(51, 65, 85),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hue_gives_a_dark_color_and_hues_differ() {
        for hue in 0..360 {
            let color = Rgb::of_hue(hue);
            let luma = 213 * u32::from(color.red)
                + 715 * u32::from(color.green)
                + 72 * u32::from(color.blue);
            assert!(luma < 100_000, "{hue}: {color:?}");
        }
        assert_ne!(Rgb::of_hue(0), Rgb::of_hue(120));
        assert_eq!(Rgb::of_hue(360), Rgb::of_hue(0));
    }

    /// The default opacity of a new break.
    const COVERED: f64 = 0.92;
    /// The opacity of the system's label color in dark mode.
    const LABEL: f64 = 0.847;

    fn over(top: f64, alpha: f64, bottom: f64) -> f64 {
        top * alpha + bottom * (1.0 - alpha)
    }

    /// WCAG relative luminance of sRGB parts from 0 to 255.
    fn luminance(parts: [f64; 3]) -> f64 {
        let linear = parts.map(|part| {
            let part = part / 255.0;
            if part <= 0.04045 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]
    }

    /// The contrast of the label color on `background` over a screen of the
    /// gray `screen`.
    fn label_contrast(background: Rgb, screen: f64) -> f64 {
        let shown = [background.red, background.green, background.blue]
            .map(|part| over(f64::from(part), COVERED, screen));
        let text = shown.map(|part| over(255.0, LABEL, part));
        (luminance(text) + 0.05) / (luminance(shown) + 0.05)
    }

    #[test]
    fn the_label_color_can_be_read_on_every_built_in_background() {
        let ends = GradientPreset::ALL
            .iter()
            .flat_map(|preset| preset.colors());

        for color in ends.chain(PRESET_COLORS) {
            for screen in [0.0, 255.0] {
                let contrast = label_contrast(color, screen);
                assert!(contrast >= 4.5, "{color:?} on {screen}: {contrast}");
            }
        }
    }

    #[test]
    fn dimming_keeps_dark_colors_and_brings_bright_ones_to_the_limit() {
        let dark = [0.0, 0.2, 0.4];
        assert_eq!(dimmed(dark, 0.17), dark);

        for bright in [[1.0, 1.0, 1.0], [1.0, 0.78, 0.0], [0.04, 0.52, 1.0]] {
            let found = super::luminance(dimmed(bright, 0.17));
            assert!((found - 0.17).abs() < 0.001, "{bright:?}: {found}");
        }
    }

    #[test]
    fn a_gradient_is_stored_by_name() {
        let background = Background::Gradient {
            gradient: GradientPreset::Ocean,
        };

        let stored = serde_json::to_string(&background).unwrap();

        assert_eq!(stored, r#"{"type":"gradient","gradient":"ocean"}"#);
    }
}
