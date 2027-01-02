//! The menu of the app while one of its windows is in front. It carries the
//! shortcuts for quitting, closing and editing text.

use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSApplication, NSMenu, NSMenuItem};
use objc2_foundation::NSString;

/// An entry of a submenu and the key that picks it together with Command.
struct Entry {
    title: Key,
    action: Sel,
    key: &'static str,
}

struct Submenu {
    /// `None` for the menu of the app, which is titled by its name.
    title: Option<Key>,
    entries: Vec<Entry>,
}

/// Every action is a standard one, which goes to whoever in the responder chain
/// answers it.
fn submenus() -> [Submenu; 2] {
    let entry = |title, action, key| Entry { title, action, key };
    [
        Submenu {
            title: None,
            entries: vec![
                entry(Key::CloseWindow, sel!(performClose:), "w"),
                entry(Key::QuitApp, sel!(terminate:), "q"),
            ],
        },
        Submenu {
            title: Some(Key::Edit),
            entries: vec![
                entry(Key::Undo, sel!(undo:), "z"),
                entry(Key::Redo, sel!(redo:), "Z"),
                entry(Key::Cut, sel!(cut:), "x"),
                entry(Key::Copy, sel!(copy:), "c"),
                entry(Key::Paste, sel!(paste:), "v"),
                entry(Key::SelectAll, sel!(selectAll:), "a"),
            ],
        },
    ]
}

pub fn install(app: &NSApplication, language: Language, mtm: MainThreadMarker) {
    let main_menu = NSMenu::new(mtm);
    for submenu in submenus() {
        let menu = NSMenu::new(mtm);
        let title = submenu
            .title
            .map_or("Breather", |title| language.text(title));
        menu.setTitle(&NSString::from_str(title));
        for entry in &submenu.entries {
            menu.addItem(&item(entry, language, mtm));
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        main_menu.addItem(&holder);
    }
    app.setMainMenu(Some(&main_menu));
}

fn item(entry: &Entry, language: Language, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    // SAFETY: every action takes the sender or nothing.
    unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(language.text(entry.title)),
            Some(entry.action),
            &NSString::from_str(entry.key),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn no_two_entries_share_a_key() {
        let keys: Vec<_> = submenus()
            .iter()
            .flat_map(|submenu| &submenu.entries)
            .map(|entry| entry.key)
            .collect();

        let distinct: HashSet<_> = keys.iter().collect();

        assert_eq!(distinct.len(), keys.len(), "{keys:?}");
    }

    #[test]
    fn closing_quitting_and_editing_keep_their_keys() {
        let keys: Vec<_> = submenus()
            .iter()
            .flat_map(|submenu| &submenu.entries)
            .map(|entry| entry.key)
            .collect();

        assert_eq!(keys, ["w", "q", "z", "Z", "x", "c", "v", "a"]);
    }
}
