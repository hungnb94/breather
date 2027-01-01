use std::path::PathBuf;

use breather_core::i18n::{Key, Language};
use breather_core::store::LoadNotice;
use breather_core::theme::library::ImportError;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSModalResponse};
use objc2_foundation::NSString;

/// Something the user has to be told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub detail: String,
}

impl Notice {
    fn new(title: Key, detail: String, language: Language) -> Self {
        Self {
            title: language.text(title).to_owned(),
            detail,
        }
    }

    pub fn recovered(loaded: &LoadNotice, language: Language) -> Self {
        let (title, detail, kept) = match loaded {
            LoadNotice::Restored { kept } => {
                (Key::SettingsRestoredTitle, Key::SettingsRestored, kept)
            }
            LoadNotice::Reset { kept } => (Key::SettingsResetTitle, Key::SettingsReset, kept),
        };
        let mut detail = language.text(detail).to_owned();
        if !kept.is_empty() {
            detail.push_str("\n\n");
            detail.push_str(&language.format(Key::DamagedFilesKept, &[("files", &list(kept))]));
        }
        Self::new(title, detail, language)
    }

    pub fn unreadable(error: &str, language: Language) -> Self {
        let detail = language.format(Key::SettingsUnreadable, &[("error", error)]);
        Self::new(Key::SettingsUnreadableTitle, detail, language)
    }

    pub fn not_saved(error: &str, language: Language) -> Self {
        let detail = language.format(Key::SettingsNotSaved, &[("error", error)]);
        Self::new(Key::SettingsNotSavedTitle, detail, language)
    }

    pub fn not_copied(error: &ImportError, language: Language) -> Self {
        let detail = match error {
            // The text of the system names the cause.
            ImportError::Io { .. } => error.to_string(),
            ImportError::Unsupported(path) => language.format(
                Key::ImportUnsupported,
                &[("file", &path.display().to_string())],
            ),
            ImportError::TooLarge => language.text(Key::ImportTooLarge).to_owned(),
            ImportError::TooManyFiles => language.text(Key::ImportTooManyFiles).to_owned(),
        };
        Self::new(Key::ThemeNotCopiedTitle, detail, language)
    }

    pub fn not_trashed(error: &str, language: Language) -> Self {
        Self::new(Key::ThemeNotTrashedTitle, error.to_owned(), language)
    }

    pub fn login_item_failed(error: &str, language: Language) -> Self {
        Self::new(Key::LoginItemFailedTitle, error.to_owned(), language)
    }

    fn alert(&self, buttons: &[&str], mtm: MainThreadMarker) -> Retained<NSAlert> {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(&self.title));
        alert.setInformativeText(&NSString::from_str(&self.detail));
        for button in buttons {
            alert.addButtonWithTitle(&NSString::from_str(button));
        }
        alert
    }

    /// Waits for the user and returns the index of the chosen button. `None`
    /// when the alert ended without one.
    pub fn ask(&self, buttons: &[&str], mtm: MainThreadMarker) -> Option<usize> {
        let alert = self.alert(buttons, mtm);
        NSApplication::sharedApplication(mtm).activate();
        chosen(alert.runModal(), buttons.len())
    }

    pub fn tell(&self, language: Language, mtm: MainThreadMarker) {
        self.ask(&[language.text(Key::Ok)], mtm);
    }
}

/// The button that `response` stands for among the first `buttons`.
fn chosen(response: NSModalResponse, buttons: usize) -> Option<usize> {
    usize::try_from(response.checked_sub(NSAlertFirstButtonReturn)?)
        .ok()
        .filter(|&index| index < buttons)
}

fn list(files: &[PathBuf]) -> String {
    let names: Vec<String> = files
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    names.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_response_that_is_no_button_chooses_nothing() {
        let response = |button| NSAlertFirstButtonReturn + button;

        assert_eq!(chosen(response(0), 2), Some(0));
        assert_eq!(chosen(response(1), 2), Some(1));
        assert_eq!(chosen(response(2), 2), None);
        // `NSModalResponseAbort`.
        assert_eq!(chosen(-1001, 2), None);
    }

    #[test]
    fn a_recovery_notice_names_the_kept_files() {
        let loaded = LoadNotice::Restored {
            kept: vec![PathBuf::from("/tmp/config.corrupt-1.json")],
        };

        let notice = Notice::recovered(&loaded, Language::English);

        assert_eq!(notice.title, "Your settings were restored from the backup");
        assert!(notice.detail.ends_with("/tmp/config.corrupt-1.json"));
    }

    #[test]
    fn a_refused_copy_is_explained_in_the_users_language() {
        let notice = Notice::not_copied(&ImportError::TooLarge, Language::Vietnamese);

        assert_eq!(notice.detail, "Các tệp lớn hơn 200 MB.");
    }

    #[test]
    fn losing_the_settings_is_said_plainly() {
        let reset = Notice::recovered(&LoadNotice::Reset { kept: vec![] }, Language::English);

        assert_eq!(reset.title, "Your settings could not be recovered");
        assert!(reset.detail.contains("default breaks"));
        assert!(!reset.detail.contains("kept"));
    }
}
