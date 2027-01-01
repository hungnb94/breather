//! How a condition of a rule is put into words.

use std::path::Path;

use breather_core::config::{AppRef, Condition};
use breather_core::i18n::{Key, Language};

pub fn condition(condition: &Condition, language: Language) -> String {
    match condition {
        Condition::AppInFront { app } => {
            about(app, Key::AppIsInFront, Key::AnAppIsInFront, language)
        }
        Condition::AppRunning { app } => {
            about(app, Key::AppIsRunning, Key::AnAppIsRunning, language)
        }
        Condition::FullScreen => language.text(Key::AnAppIsFullScreen).to_owned(),
        Condition::ScreenSaver => language.text(Key::ScreenSaverIsOn).to_owned(),
        Condition::Focus => language.text(Key::FocusIsOn).to_owned(),
        Condition::CalendarEvent { .. } => language.text(Key::DuringCalendarEvent).to_owned(),
        Condition::Script { path } => {
            let file = Path::new(path).file_name().and_then(|name| name.to_str());
            language.format(Key::ScriptMatches, &[("name", file.unwrap_or(path))])
        }
    }
}

/// `named` with the app's name, or `unnamed` while no app is chosen.
fn about(app: &AppRef, named: Key, unnamed: Key, language: Language) -> String {
    if app.bundle_id.is_empty() {
        language.text(unnamed).to_owned()
    } else {
        language.format(named, &[("app", &app.name)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_and_a_script_are_named() {
        let app = AppRef {
            bundle_id: "us.zoom.xos".to_owned(),
            name: "Zoom".to_owned(),
        };
        let script = Condition::Script {
            path: "/Users/a/on call.sh".to_owned(),
        };
        let said = |named: &Condition| condition(named, Language::English);

        assert_eq!(said(&Condition::AppRunning { app }), "Zoom is running");
        assert_eq!(said(&script), "Script on call.sh succeeds");
        let unchosen = Condition::AppInFront {
            app: AppRef::default(),
        };
        assert_eq!(said(&unchosen), "An app is in front");
    }
}
