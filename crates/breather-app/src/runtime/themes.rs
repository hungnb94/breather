//! The user's themes while the app runs.

use std::cell::{Ref, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};

use breather_core::theme::ThemeId;
use breather_core::theme::library::{Library, Theme, ThemeKind, ThemeStore};
use objc2_foundation::{NSFileManager, NSString, NSURL};

use super::Runtime;
use crate::notice::Notice;
use crate::system;

pub(super) const THEME_REMOVED: &str = "io.github.hungnb94.breather.themeRemoved";

/// The theme and why it could not be moved to the Trash, if it could not.
type Removed = (ThemeId, Option<String>);

pub(super) struct Themes {
    library: RefCell<Library>,
    store: ThemeStore,
    removed: Sender<Removed>,
    removals: Receiver<Removed>,
}

impl Themes {
    pub(super) fn new(store: ThemeStore, library: Library) -> Self {
        let (removed, removals) = mpsc::channel();
        Self {
            library: RefCell::new(library),
            store,
            removed,
            removals,
        }
    }
}

fn move_to_trash(folder: &Path) -> Result<(), String> {
    // Nothing is left to move.
    if !folder.exists() {
        return Ok(());
    }
    let path = folder.to_str().ok_or("the path is not text")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|error| error.localizedDescription().to_string())
}

impl Runtime {
    pub fn library(&self) -> Ref<'_, Library> {
        self.themes.library.borrow()
    }

    pub fn create_theme(&self, name: &str, kind: ThemeKind) {
        match self.themes.store.create(name, kind) {
            Ok(theme) => self.themes.library.borrow_mut().put(theme),
            Err(error) => self.show_not_saved(&error.to_string()),
        }
    }

    pub fn duplicate_theme(&self, id: &ThemeId, name: &str) {
        let Some(theme) = self.library().get(id).cloned() else {
            return;
        };
        match self.themes.store.duplicate(&theme, name) {
            Ok(copy) => self.themes.library.borrow_mut().put(copy),
            Err(error) => self.show_not_saved(&error.to_string()),
        }
    }

    /// Changes a theme and has it saved.
    pub fn change_theme(&self, id: &ThemeId, change: impl FnOnce(&mut Theme)) {
        let Some(before) = self.library().get(id).cloned() else {
            return;
        };
        let mut theme = before.clone();
        change(&mut theme);
        if theme == before {
            return;
        }
        self.themes.library.borrow_mut().put(theme.clone());
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.save_theme(theme);
        }
    }

    /// Moves the theme's folder to the Trash. The breaks let go of it once
    /// that has worked.
    pub fn trash_theme(&self, id: &ThemeId) {
        let Some(folder) = self.themes.store.folder(id) else {
            return;
        };
        let removed = self.themes.removed.clone();
        let theme = id.clone();
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.remove_theme(id.clone(), move || {
                let result = move_to_trash(&folder);
                let worked = result.is_ok();
                if removed.send((theme, result.err())).is_ok() {
                    system::post_on_main(THEME_REMOVED);
                }
                worked
            });
        }
    }

    pub(super) fn take_removals(self: &Rc<Self>) {
        let removals: Vec<_> = self.themes.removals.try_iter().collect();
        for (id, failure) in removals {
            if let Some(error) = failure {
                self.show_notice(&Notice::not_trashed(&error, self.language.get()));
                continue;
            }
            self.themes.library.borrow_mut().remove(&id);
            self.edit_config(|config| config.forget_theme(&id));
            let settings = self.settings.borrow().clone();
            if let Some(settings) = settings {
                settings.themes_changed();
            }
        }
    }

    fn show_not_saved(&self, error: &str) {
        self.show_notice(&Notice::not_saved(error, self.language.get()));
    }
}
