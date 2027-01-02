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
}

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
}
