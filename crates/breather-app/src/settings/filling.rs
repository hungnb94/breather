//! The parts of a page that are built after it is shown, those in view first,
//! so that a long page does not hold back what can be seen of it.

use std::collections::HashMap;
use std::time::Duration;

use breather_core::config::Config;
use objc2::rc::Retained;
use objc2_app_kit::{NSLayoutConstraint, NSStackView, NSView};

use super::form::Form;

/// Long enough for input and drawing to get their turn between two parts.
pub const PAUSE: Duration = Duration::from_millis(5);

type Build = Box<dyn FnOnce(&mut Form<'_>, &Config)>;

pub struct LaterPart {
    /// Says which part of the next page takes the place of this one.
    pub key: String,
    /// Where the part stands on the page, empty until it is built.
    pub slot: Retained<NSStackView>,
    pub build: Build,
    /// Keeps the height of the part it replaces, so that nothing below moves.
    pub placeholder: Option<Retained<NSLayoutConstraint>>,
}

#[derive(Default)]
pub struct Parts {
    slots: Vec<(String, Retained<NSStackView>)>,
    pending: Vec<LaterPart>,
}

impl Parts {
    pub fn new(mut parts: Vec<LaterPart>, heights: &HashMap<String, f64>) -> Self {
        for part in &mut parts {
            if let Some(&height) = heights.get(&part.key) {
                let pin = part.slot.heightAnchor().constraintEqualToConstant(height);
                pin.setActive(true);
                part.placeholder = Some(pin);
            }
        }
        let slots = parts
            .iter()
            .map(|part| (part.key.clone(), part.slot.clone()))
            .collect();
        Self {
            slots,
            pending: parts,
        }
    }

    pub fn heights(&self) -> HashMap<String, f64> {
        self.slots
            .iter()
            .map(|(key, slot)| (key.clone(), slot.frame().size.height))
            .filter(|&(_, height)| height > 0.0)
            .collect()
    }

    pub fn is_done(&self) -> bool {
        self.pending.is_empty()
    }

    pub fn take_in_view(&mut self, document: &NSView, top: f64, bottom: f64) -> Option<LaterPart> {
        let spans = self.pending.iter().map(|part| {
            let frame = part
                .slot
                .convertRect_toView(part.slot.bounds(), Some(document));
            (frame.origin.y, frame.origin.y + frame.size.height)
        });
        let index = first_in_view(spans, top, bottom)?;
        Some(self.pending.remove(index))
    }

    pub fn take_first(&mut self) -> Option<LaterPart> {
        (!self.pending.is_empty()).then(|| self.pending.remove(0))
    }
}

fn first_in_view(
    mut spans: impl Iterator<Item = (f64, f64)>,
    top: f64,
    bottom: f64,
) -> Option<usize> {
    spans.position(|(start, end)| start < bottom && end >= top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_built_first_is_the_first_one_in_view() {
        let spans = [(0.0, 90.0), (100.0, 190.0), (200.0, 290.0)];
        let first = |top, bottom| first_in_view(spans.into_iter(), top, bottom);

        assert_eq!(first(0.0, 600.0), Some(0));
        assert_eq!(first(95.0, 250.0), Some(1));
        assert_eq!(first(195.0, 250.0), Some(2));
        assert_eq!(first(300.0, 600.0), None);
        assert_eq!(first(91.0, 100.0), None);
    }

    #[test]
    fn an_empty_part_shows_where_it_stands() {
        let at = |place: f64| first_in_view(std::iter::once((place, place)), 0.0, 600.0);

        assert_eq!(at(590.0), Some(0));
        assert_eq!(at(600.0), None);
    }
}
