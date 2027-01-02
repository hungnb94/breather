//! The card of a sample break in the assistant, chosen with its checkbox.

use breather_core::config::BreakConfig;
use breather_core::i18n::Language;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSBox, NSBoxType, NSButton, NSColor, NSTextField, NSTitlePosition,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use crate::settings::form::{column, style_as_note};
use crate::settings::schedule_text;

const WIDTH: f64 = 200.0;
const HEIGHT: f64 = 64.0;
const CORNER_RADIUS: f64 = 8.0;
const PADDING: f64 = 10.0;

/// What VoiceOver reads of a card.
fn spoken(sample: &BreakConfig, language: Language) -> String {
    format!(
        "{}, {}",
        sample.name,
        schedule_text::summary(sample, language)
    )
}

/// A box with `checkbox`, which carries the name of `sample`, over its length
/// and interval.
pub fn view(
    checkbox: &NSButton,
    sample: &BreakConfig,
    language: Language,
    mtm: MainThreadMarker,
) -> Retained<NSBox> {
    checkbox.setAccessibilityLabel(Some(&NSString::from_str(&spoken(sample, language))));
    let summary = NSString::from_str(&schedule_text::summary(sample, language));
    let note = NSTextField::labelWithString(&summary, mtm);
    style_as_note(&note);

    let card = NSBox::new(mtm);
    card.setBoxType(NSBoxType::Custom);
    card.setTitlePosition(NSTitlePosition::NoTitle);
    card.setBorderWidth(1.0);
    card.setBorderColor(&NSColor::separatorColor());
    card.setCornerRadius(CORNER_RADIUS);
    card.setContentViewMargins(NSSize::ZERO);

    let texts = column(mtm);
    texts.addArrangedSubview(checkbox);
    texts.addArrangedSubview(&note);
    texts.setTranslatesAutoresizingMaskIntoConstraints(false);
    let content = objc2_app_kit::NSView::new(mtm);
    content.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, HEIGHT)));
    content.addSubview(&texts);
    card.setContentView(Some(&content));
    for pin in [
        card.widthAnchor().constraintEqualToConstant(WIDTH),
        card.heightAnchor().constraintEqualToConstant(HEIGHT),
        texts
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&content.leadingAnchor(), PADDING),
        texts
            .centerYAnchor()
            .constraintEqualToAnchor(&content.centerYAnchor()),
    ] {
        pin.setActive(true);
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::BreakId;

    #[test]
    fn a_card_says_the_name_and_the_schedule_of_its_sample() {
        let said = |sample| spoken(&sample, Language::English);

        assert_eq!(
            said(BreakConfig::normal(BreakId(1))),
            "Normal, 10 min every 60 min"
        );
        assert_eq!(
            said(BreakConfig::micro(BreakId(2))),
            "Micro, 15 s every 15 min"
        );
    }
}
