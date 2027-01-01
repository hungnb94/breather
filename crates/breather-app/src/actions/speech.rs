use std::cell::OnceCell;

use objc2::rc::Retained;
use objc2_avf_audio::{AVSpeechSynthesizer, AVSpeechUtterance};
use objc2_foundation::NSString;

use super::Failure;

#[derive(Default)]
pub struct Speech {
    /// Made when first needed; it has to live while it speaks.
    synthesizer: OnceCell<Retained<AVSpeechSynthesizer>>,
}

impl Speech {
    pub fn speak(&self, text: &str, break_name: &str) -> Result<(), Failure> {
        let spoken = spoken(text, break_name).ok_or(Failure::NothingToSay)?;
        // SAFETY: `new` of a synthesizer has no requirements.
        let synthesizer = self
            .synthesizer
            .get_or_init(|| unsafe { AVSpeechSynthesizer::new() });
        // SAFETY: the utterance takes any string.
        let utterance =
            unsafe { AVSpeechUtterance::speechUtteranceWithString(&NSString::from_str(&spoken)) };
        // SAFETY: the utterance is new, so no synthesizer holds it yet.
        unsafe { synthesizer.speakUtterance(&utterance) };
        Ok(())
    }
}

/// `text` with the break's name filled in. `None` when nothing is left to say.
fn spoken(text: &str, break_name: &str) -> Option<String> {
    let spoken = text.replace("{break}", break_name);
    (!spoken.trim().is_empty()).then_some(spoken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_the_break_is_filled_in() {
        assert_eq!(
            spoken("{break} starts, {break}!", "Micro").as_deref(),
            Some("Micro starts, Micro!")
        );
        assert_eq!(spoken("  ", "Micro"), None);
        assert_eq!(spoken("{break}", ""), None);
    }
}
