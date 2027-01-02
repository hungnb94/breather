//! Changes to controls that are brought up to date every second. AppKit lays
//! out and draws a control again even when it is given what it already shows.

use breather_core::engine::Button;
use objc2_app_kit::{NSButton, NSTextField};
use objc2_foundation::NSString;

pub fn set_text(field: &NSTextField, text: &str) {
    let text = NSString::from_str(text);
    if *field.stringValue() != *text {
        field.setStringValue(&text);
    }
}

pub fn set_button(button: &NSButton, title: &str, state: Button) {
    let title = NSString::from_str(title);
    if *button.title() != *title {
        button.setTitle(&title);
    }
    let hidden = state == Button::Hidden;
    if button.isHidden() != hidden {
        button.setHidden(hidden);
    }
    let enabled = state == Button::Enabled;
    if button.isEnabled() != enabled {
        button.setEnabled(enabled);
    }
}
