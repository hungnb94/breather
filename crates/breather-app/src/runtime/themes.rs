//! The user's themes while the app runs.

use std::cell::{Ref, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use breather_core::config::{Appearance, BreakConfig, BreakId, Config};
use breather_core::theme::library::{ImportError, Library, Theme, ThemeKind, ThemeStore};
use breather_core::theme::{Look, SIMPLE, Scene, ThemeId};
use objc2::MainThreadMarker;
use objc2_foundation::{NSFileManager, NSString, NSURL};

use super::Runtime;
use crate::notice::Notice;
use crate::overlay::Loads;
use crate::system;
use crate::system::timer::{self, Repeat};

pub(super) const THEME_REMOVED: &str = "io.github.hungnb94.breather.themeRemoved";

pub(super) const THEME_COPIED: &str = "io.github.hungnb94.breather.themeCopied";

/// What a copy of files, made on its own thread, came to.
enum Copied {
    /// The names the pictures got in the theme's folder, and why the first of
    /// the others was not copied.
    Pictures {
        id: ThemeId,
        files: Vec<String>,
        failure: Option<ImportError>,
    },
    Theme(Result<Theme, ImportError>),
    /// The folder the page got in the theme's folder, and its name there.
    Page {
        id: ThemeId,
        page: Result<(String, String), ImportError>,
    },
}

/// The theme and why it could not be moved to the Trash, if it could not.
type Removed = (ThemeId, Option<String>);

pub(super) struct Themes {
    library: RefCell<Library>,
    store: ThemeStore,
    removed: Sender<Removed>,
    removals: Receiver<Removed>,
    copied: Sender<Copied>,
    copies: Receiver<Copied>,
}

impl Themes {
    pub(super) fn new(store: ThemeStore, library: Library) -> Self {
        let (removed, removals) = mpsc::channel();
        let (copied, copies) = mpsc::channel();
        Self {
            library: RefCell::new(library),
            store,
            removed,
            removals,
            copied,
            copies,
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

/// The theme and the background that the break `id` is previewed with.
fn look_of(config: &Config, id: BreakId) -> Option<(ThemeId, Appearance)> {
    let entry = config.break_by_id(id)?;
    let theme = entry.themes.themes.first().cloned();
    Some((
        theme.unwrap_or_else(|| ThemeId::new(SIMPLE)),
        entry.appearance,
    ))
}

impl Runtime {
    pub fn library(&self) -> Ref<'_, Library> {
        self.themes.library.borrow()
    }

    /// Shows a theme on the whole screen over the background of a new break,
    /// until it is dismissed, a break comes or the user goes away.
    pub fn preview_theme(self: &Rc<Self>, id: &ThemeId) {
        self.show_preview(id, BreakConfig::normal(BreakId(0)).appearance);
    }

    /// Like `preview_theme`, with the background and the first theme of the
    /// break `id`.
    pub fn preview_break(self: &Rc<Self>, id: BreakId) {
        if let Some((theme, appearance)) = look_of(&self.config(), id) {
            self.show_preview(&theme, appearance);
        }
    }

    fn show_preview(self: &Rc<Self>, id: &ThemeId, appearance: Appearance) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let scene = self.scene_of(id);
        let runtime = Rc::downgrade(self);
        let dismiss = move || {
            let runtime = runtime.clone();
            // The window is still handling the click or key that asks for it.
            timer::schedule(mtm, Duration::ZERO, Repeat::Once, move |_| {
                if let Some(runtime) = runtime.upgrade() {
                    runtime.end_preview();
                }
            });
        };
        if let Some(overlays) = self.overlays.borrow().as_ref() {
            overlays.preview(id, &scene, appearance, Box::new(dismiss));
        }
    }

    /// The loads of a small preview, which keeps its results apart from those
    /// the break screens wait for.
    pub fn preview_loads(&self) -> Loads {
        Loads::new(self.web_rules.clone())
    }

    /// The first theme and the background of the break `id`.
    pub fn look_of_break(&self, id: BreakId) -> Option<(ThemeId, Appearance, Scene)> {
        let (theme, appearance) = look_of(&self.config(), id)?;
        let scene = self.scene_of(&theme);
        Some((theme, appearance, scene))
    }

    /// What the theme shows first.
    fn scene_of(&self, id: &ThemeId) -> Scene {
        let look = Look {
            theme: id.clone(),
            round: 0,
            color: None,
        };
        self.library().scene(&look, self.language.get())
    }

    pub(super) fn end_preview(&self) {
        if let Some(overlays) = self.overlays.borrow().as_ref() {
            overlays.end_preview();
        }
    }

    pub fn create_theme(&self, name: &str, kind: ThemeKind) {
        match self.themes.store.create(name, kind) {
            Ok(theme) => self.themes.library.borrow_mut().put(theme),
            Err(error) => self.show_not_saved(&error.to_string()),
        }
    }

    /// Copies files off the main thread, as a slow disk must not hold up
    /// anything else.
    fn copy(&self, work: impl FnOnce(&ThemeStore) -> Copied + Send + 'static) {
        let store = self.themes.store.clone();
        let copied = self.themes.copied.clone();
        thread::spawn(move || {
            if copied.send(work(&store)).is_ok() {
                system::post_on_main(THEME_COPIED);
            }
        });
    }

    pub fn duplicate_theme(&self, id: &ThemeId, name: &str) {
        let Some(theme) = self.library().get(id).cloned() else {
            return;
        };
        let name = name.to_owned();
        self.copy(move |store| Copied::Theme(store.duplicate(&theme, name)));
    }

    pub fn add_pictures(&self, id: &ThemeId, sources: Vec<PathBuf>) {
        let id = id.clone();
        self.copy(move |store| {
            let mut files = Vec::new();
            let mut failure = None;
            for source in sources {
                match store.import_picture(&id, &source) {
                    Ok(file) => files.push(file),
                    Err(error) => failure = failure.or(Some(error)),
                }
            }
            Copied::Pictures { id, files, failure }
        });
    }

    pub fn set_page(&self, id: &ThemeId, source: PathBuf) {
        let id = id.clone();
        self.copy(move |store| {
            let page = store.import_page(&id, &source);
            Copied::Page { id, page }
        });
    }

    pub(super) fn take_copies(self: &Rc<Self>) {
        let copies: Vec<_> = self.themes.copies.try_iter().collect();
        for copied in copies {
            let failure = match copied {
                Copied::Pictures { id, files, failure } => {
                    self.change_theme(&id, |theme| {
                        if let ThemeKind::Pictures { files: kept, .. } = &mut theme.kind {
                            kept.extend(files);
                        }
                    });
                    failure
                }
                Copied::Theme(Ok(theme)) => {
                    self.themes.library.borrow_mut().put(theme);
                    None
                }
                Copied::Theme(Err(error)) => Some(error),
                Copied::Page {
                    id,
                    page: Ok((pages, page)),
                } => {
                    self.change_theme(&id, |theme| {
                        if let ThemeKind::Html { folder, file } = &mut theme.kind {
                            (*folder, *file) = (pages, page);
                        }
                    });
                    None
                }
                Copied::Page {
                    page: Err(error), ..
                } => Some(error),
            };
            let settings = self.settings.borrow().clone();
            if let Some(settings) = settings {
                settings.themes_changed();
            }
            if let Some(error) = failure {
                self.show_notice(&Notice::not_copied(&error, self.language.get()));
            }
        }
    }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_break_is_previewed_with_its_background_and_first_theme() {
        let mut config = Config::default();
        config.breaks[1].themes.themes = vec![ThemeId::new("clock"), ThemeId::new("u1")];

        let (theme, appearance) = look_of(&config, BreakId(2)).unwrap();

        assert_eq!(theme, ThemeId::new("clock"));
        assert_eq!(appearance, config.breaks[1].appearance);
        config.breaks[1].themes.themes.clear();
        assert_eq!(
            look_of(&config, BreakId(2)).unwrap().0,
            ThemeId::new(SIMPLE)
        );
        assert!(look_of(&config, BreakId(99)).is_none());
    }
}
