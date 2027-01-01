use breather_core::config::{
    Appearance, Background, BreakConfig, BreakId, Config, DEFAULT_COLOR, ScreenScope,
};
use breather_core::i18n::Key;

use super::form::{Form, edit_break};

const SCOPES: [ScreenScope; 2] = [ScreenScope::All, ScreenScope::Active];

#[derive(Debug, Clone, Copy)]
enum Fade {
    In,
    Out,
}

/// The background of the chosen kind, keeping the color of a color background.
fn background(current: Background, kind: usize) -> Background {
    match (kind, current) {
        (0, Background::Color { color }) => Background::Color { color },
        (0, Background::Blur | Background::RandomColor) => Background::Color {
            color: DEFAULT_COLOR,
        },
        (1, _) => Background::Blur,
        _ => Background::RandomColor,
    }
}

/// The place of the background's kind in the menu that `background` reads.
fn kind_of(background: Background) -> usize {
    match background {
        Background::Color { .. } => 0,
        Background::Blur => 1,
        Background::RandomColor => 2,
    }
}

/// Seconds such as `1.5`, as milliseconds.
pub(super) fn parse_seconds(text: &str) -> Option<u32> {
    let seconds: f64 = text.trim().replace(',', ".").parse().ok()?;
    let millis = (seconds * 1000.0).round();
    (0.0..=f64::from(u32::MAX))
        .contains(&millis)
        .then_some(millis as u32)
}

pub(super) fn format_seconds(millis: u32) -> String {
    (f64::from(millis) / 1000.0).to_string()
}

fn edit(config: &mut Config, id: BreakId, change: impl FnOnce(&mut Appearance)) {
    edit_break(config, id, |entry| change(&mut entry.appearance));
}

pub fn section(form: &mut Form<'_>, config: &Config, entry: &BreakConfig) {
    let id = entry.id;
    let shown = entry.appearance;
    form.heading(Key::AppearanceHeading);

    let titles = [
        form.text_of(Key::AllScreens),
        form.text_of(Key::ActiveScreen),
    ];
    let selected = usize::from(shown.screens == ScreenScope::Active);
    form.popup(Key::Cover, &titles, selected, move |index, config| {
        if let Some(scope) = SCOPES.get(index) {
            edit(config, id, |appearance| appearance.screens = *scope);
        }
    });

    let titles = [
        form.text_of(Key::BackgroundColor),
        form.text_of(Key::BackgroundBlur),
        form.text_of(Key::BackgroundRandom),
    ];
    let selected = kind_of(shown.background);
    form.popup(
        Key::BackgroundKind,
        &titles,
        selected,
        move |kind, config| {
            edit(config, id, |appearance| {
                appearance.background = background(appearance.background, kind);
            });
        },
    );
    if let Background::Color { color } = shown.background {
        form.color(Key::Color, color, move |color, config| {
            edit(config, id, |appearance| {
                appearance.background = Background::Color { color };
            });
        });
    }

    form.percent(Key::Opacity, shown.opacity, move |opacity, config| {
        edit(config, id, |appearance| appearance.opacity = opacity);
    });
    fade_field(form, config, id, Key::FadeIn, Fade::In);
    fade_field(form, config, id, Key::FadeOut, Fade::Out);
}

fn fade_field(form: &mut Form<'_>, config: &Config, id: BreakId, label: Key, fade: Fade) {
    let label = form.text_of(label);
    let field = form.number(
        label,
        60.0,
        move |config| {
            let appearance = config.break_by_id(id)?.appearance;
            Some(format_seconds(match fade {
                Fade::In => appearance.fade_in_ms,
                Fade::Out => appearance.fade_out_ms,
            }))
        },
        config,
        move |text, config| {
            if let Some(millis) = parse_seconds(text) {
                edit(config, id, |appearance| match fade {
                    Fade::In => appearance.fade_in_ms = millis,
                    Fade::Out => appearance.fade_out_ms = millis,
                });
            }
        },
    );
    form.row(label, &[&field]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::Rgb;

    #[test]
    fn seconds_are_read_with_either_decimal_mark() {
        assert_eq!(parse_seconds("1.5"), Some(1500));
        assert_eq!(parse_seconds("0,25"), Some(250));
        assert_eq!(parse_seconds("0"), Some(0));
        for refused in ["", "-1", "nan", "inf", "x"] {
            assert_eq!(parse_seconds(refused), None, "{refused}");
        }
        assert_eq!(format_seconds(1500), "1.5");
        assert_eq!(format_seconds(1000), "1");
    }

    #[test]
    fn choosing_color_again_keeps_the_chosen_color() {
        let color = Rgb {
            red: 1,
            green: 2,
            blue: 3,
        };
        let chosen = Background::Color { color };

        assert_eq!(background(chosen, 0), chosen);
        assert_eq!(background(chosen, 1), Background::Blur);
        for kind in 0..3 {
            assert_eq!(kind_of(background(chosen, kind)), kind);
        }
        assert_eq!(
            background(Background::Blur, 0),
            Background::Color {
                color: DEFAULT_COLOR
            }
        );
    }
}
