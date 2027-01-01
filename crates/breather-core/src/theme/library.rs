//! The user's own themes, one folder each under `themes/`. The folder's name
//! is the theme's id, and `theme.json` in it says what the theme shows.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Look, Scene, ThemeId, built_in_scene, web_address};
use crate::i18n::Language;
use crate::store::StoreError;
use crate::store::atomic::write_atomically;

const FOLDER: &str = "themes";
const MANIFEST: &str = "theme.json";
const ID_PREFIX: &str = "u";
const PICTURE_PREFIX: &str = "image-";
const FILES_PREFIX: &str = "files-";
/// A copy under way, which is garbage once the app has stopped.
const IMPORT_PREFIX: &str = ".import-";
const PICTURE_EXTENSIONS: [&str; 10] = [
    "bmp", "gif", "heic", "heif", "jpeg", "jpg", "png", "tif", "tiff", "webp",
];
const PAGE_EXTENSIONS: [&str; 2] = ["htm", "html"];
/// The page a chosen folder has to have.
const INDEX_PAGE: &str = "index.html";
const LARGEST_COPY: Budget = Budget {
    bytes: 200 * 1024 * 1024,
    files: 2000,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureFit {
    /// All of the picture is seen.
    #[default]
    Whole,
    /// The screen is covered, and the edges of the picture may be cut.
    Fill,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ThemeKind {
    Text {
        sentences: Vec<String>,
    },
    Pictures {
        /// Names of files in the theme's folder.
        files: Vec<String>,
        fit: PictureFit,
    },
    /// A page copied into a folder of the theme's folder. Both are empty
    /// until one is chosen.
    Html {
        folder: String,
        file: String,
    },
    Web {
        url: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    pub id: ThemeId,
    pub name: String,
    pub kind: ThemeKind,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    name: String,
    #[serde(flatten)]
    kind: ThemeKind,
}

/// Why files were not copied into a theme.
#[derive(Debug)]
pub enum ImportError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    /// Neither a picture nor a page, whichever was asked for.
    Unsupported(PathBuf),
    TooLarge,
    TooManyFiles,
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Unsupported(path) => write!(f, "{} cannot be used", path.display()),
            Self::TooLarge => write!(f, "more than 200 MB"),
            Self::TooManyFiles => write!(f, "more than 2000 files"),
        }
    }
}

impl std::error::Error for ImportError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Unsupported(_) | Self::TooLarge | Self::TooManyFiles => None,
        }
    }
}

/// The themes as they were loaded, kept up to date by whoever changes them.
#[derive(Debug, Clone, Default)]
pub struct Library {
    dir: PathBuf,
    /// In the order they were made.
    themes: Vec<Theme>,
    unreadable: Vec<ThemeId>,
}

impl Library {
    pub fn themes(&self) -> &[Theme] {
        &self.themes
    }

    /// The themes whose `theme.json` could not be read. Their folders stay
    /// until the user removes them.
    pub fn unreadable(&self) -> &[ThemeId] {
        &self.unreadable
    }

    pub fn get(&self, id: &ThemeId) -> Option<&Theme> {
        self.themes.iter().find(|theme| theme.id == *id)
    }

    /// Takes a new theme, or the new state of one it has.
    pub fn put(&mut self, theme: Theme) {
        match self.themes.iter_mut().find(|kept| kept.id == theme.id) {
            Some(kept) => *kept = theme,
            None => self.themes.push(theme),
        }
    }

    pub fn remove(&mut self, id: &ThemeId) {
        self.themes.retain(|theme| theme.id != *id);
        self.unreadable.retain(|kept| kept != id);
    }

    /// What the break shows. A theme that is gone, or has nothing to show,
    /// shows as Simple.
    pub fn scene(&self, look: &Look, language: Language) -> Scene {
        let Some(theme) = self.get(&look.theme) else {
            return built_in_scene(look, language);
        };
        let folder = self.dir.join(theme.id.as_str());
        let round = look.round as usize;
        match &theme.kind {
            ThemeKind::Text { sentences } => {
                let shown: Vec<_> = sentences
                    .iter()
                    .map(|sentence| sentence.trim())
                    .filter(|sentence| !sentence.is_empty())
                    .collect();
                in_turn(&shown, round).map(|&text| Scene::Sentence(text.to_owned()))
            }
            ThemeKind::Pictures { files, fit } => {
                in_turn(files, round).map(|file| Scene::Picture {
                    path: folder.join(file),
                    fit: *fit,
                })
            }
            ThemeKind::Html {
                folder: pages,
                file,
            } => (!file.is_empty()).then(|| Scene::Page {
                folder: folder.join(pages),
                file: file.clone(),
            }),
            ThemeKind::Web { url } => web_address(url).map(Scene::Site),
        }
        .unwrap_or_default()
    }
}

fn in_turn<T>(items: &[T], round: usize) -> Option<&T> {
    items.get(round.checked_rem(items.len())?)
}

#[derive(Debug, Clone)]
pub struct ThemeStore {
    dir: PathBuf,
}

impl ThemeStore {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            dir: data_dir.as_ref().join(FOLDER),
        }
    }

    /// The folder of the user's theme `id`. `None` for any other text, so
    /// that an id never leads elsewhere.
    pub fn folder(&self, id: &ThemeId) -> Option<PathBuf> {
        made_at(id.as_str()).map(|_| self.dir.join(id.as_str()))
    }

    pub fn load(&self) -> Result<Library, StoreError> {
        let mut library = self.empty();
        for id in self.ids()? {
            match self.read(&id) {
                Some(theme) => library.themes.push(theme),
                None => library.unreadable.push(id),
            }
        }
        Ok(library)
    }

    /// A library with no themes yet, for a folder that cannot be read.
    pub fn empty(&self) -> Library {
        Library {
            dir: self.dir.clone(),
            themes: Vec::new(),
            unreadable: Vec::new(),
        }
    }

    /// The ids of the theme folders, oldest first.
    fn ids(&self) -> Result<Vec<ThemeId>, StoreError> {
        let error = |source| StoreError::Io {
            path: self.dir.clone(),
            source,
        };
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(missing) if missing.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(error(source)),
        };
        let mut found = Vec::new();
        for entry in entries {
            let entry = entry.map_err(error)?;
            if !entry.file_type().map_err(error)?.is_dir() {
                continue;
            }
            if let Some(name) = entry.file_name().to_str()
                && let Some(made) = made_at(name)
            {
                found.push((made, ThemeId::new(name)));
            }
        }
        found.sort_unstable_by_key(|(made, _)| *made);
        Ok(found.into_iter().map(|(_, id)| id).collect())
    }

    fn read(&self, id: &ThemeId) -> Option<Theme> {
        let bytes = fs::read(self.folder(id)?.join(MANIFEST)).ok()?;
        let Manifest { name, kind } = serde_json::from_slice(&bytes).ok()?;
        stays_inside(&kind).then(|| Theme {
            id: id.clone(),
            name,
            kind,
        })
    }

    /// Makes the folder and the file of a new theme. Its id is the time in
    /// milliseconds, so that the id of a removed theme is not given out
    /// again.
    pub fn create(&self, name: impl Into<String>, kind: ThemeKind) -> Result<Theme, StoreError> {
        let theme = Theme {
            id: self.new_folder()?,
            name: name.into(),
            kind,
        };
        self.save(&theme)?;
        Ok(theme)
    }

    fn new_folder(&self) -> Result<ThemeId, StoreError> {
        let error = |path: &Path| {
            let path = path.to_owned();
            move |source| StoreError::Io { path, source }
        };
        fs::create_dir_all(&self.dir).map_err(error(&self.dir))?;
        let mut made = Timestamp::now().as_millisecond().unsigned_abs();
        loop {
            let id = ThemeId::new(format!("{ID_PREFIX}{made}"));
            let folder = self.dir.join(id.as_str());
            match fs::create_dir(&folder) {
                Ok(()) => return Ok(id),
                Err(taken) if taken.kind() == io::ErrorKind::AlreadyExists => made += 1,
                Err(source) => return Err(error(&folder)(source)),
            }
        }
    }

    /// Writes `theme.json`. A folder that is gone is not made again, as the
    /// theme has been removed.
    pub fn save(&self, theme: &Theme) -> Result<(), StoreError> {
        let Some(folder) = self.folder(&theme.id) else {
            return Err(StoreError::Io {
                path: self.dir.clone(),
                source: io::ErrorKind::NotFound.into(),
            });
        };
        let manifest = Manifest {
            name: theme.name.clone(),
            kind: theme.kind.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(StoreError::Encode)?;
        write_atomically(&folder.join(MANIFEST), &bytes)
    }

    /// A new theme with the same content and its own copy of the files.
    pub fn duplicate(&self, theme: &Theme, name: impl Into<String>) -> Result<Theme, ImportError> {
        let failed = |error| match error {
            StoreError::Io { path, source } => ImportError::Io { path, source },
            StoreError::Encode(source) => ImportError::Io {
                path: self.dir.clone(),
                source: source.into(),
            },
            StoreError::Invalid(_) => ImportError::Unsupported(self.dir.clone()),
        };
        let id = self.new_folder().map_err(failed)?;
        let copy = Theme {
            id,
            name: name.into(),
            kind: theme.kind.clone(),
        };
        let folders = self.folder(&theme.id).zip(self.folder(&copy.id));
        let mut budget = LARGEST_COPY;
        if let Some((from, to)) = folders {
            let files = match &theme.kind {
                ThemeKind::Pictures { files, .. } => files.clone(),
                ThemeKind::Html { folder, .. } if !folder.is_empty() => vec![folder.clone()],
                ThemeKind::Html { .. } | ThemeKind::Text { .. } | ThemeKind::Web { .. } => {
                    Vec::new()
                }
            };
            let copied = files.iter().try_for_each(|file| {
                // A file that has gone missing is missing in the copy too.
                let source = from.join(file);
                if source.symlink_metadata().is_err() {
                    return Ok(());
                }
                copy_tree(&source, &to.join(file), &mut budget)
            });
            if let Err(error) = copied.and_then(|()| self.save(&copy).map_err(failed)) {
                // The first failure is the one to report.
                let _ = fs::remove_dir_all(to);
                return Err(error);
            }
        }
        Ok(copy)
    }

    /// Copies a picture into the theme's folder and returns the name it got
    /// there. `theme.json` is left to the caller to save.
    pub fn import_picture(&self, id: &ThemeId, source: &Path) -> Result<String, ImportError> {
        let unsupported = || ImportError::Unsupported(source.to_owned());
        let extension = extension_of(source, &PICTURE_EXTENSIONS).ok_or_else(unsupported)?;
        if !metadata(source)?.is_file() {
            return Err(unsupported());
        }
        let folder = self.folder(id).ok_or_else(unsupported)?;
        let suffix = format!(".{extension}");
        import(&folder, PICTURE_PREFIX, &suffix, |temporary| {
            copy_tree(source, temporary, &mut LARGEST_COPY.clone())
        })
    }

    /// Copies a page into the theme's folder and returns the folder it got
    /// there and the name of the page in it. A page file is copied alone; a
    /// folder with `index.html` is copied whole.
    pub fn import_page(
        &self,
        id: &ThemeId,
        source: &Path,
    ) -> Result<(String, String), ImportError> {
        let unsupported = || ImportError::Unsupported(source.to_owned());
        let folder = self.folder(id).ok_or_else(unsupported)?;
        let whole = metadata(source)?.is_dir();
        let page = if whole {
            if !metadata(&source.join(INDEX_PAGE)).is_ok_and(|page| page.is_file()) {
                return Err(unsupported());
            }
            INDEX_PAGE.to_owned()
        } else {
            extension_of(source, &PAGE_EXTENSIONS).ok_or_else(unsupported)?;
            let name = source.file_name().and_then(|name| name.to_str());
            name.ok_or_else(unsupported)?.to_owned()
        };
        let pages = import(&folder, FILES_PREFIX, "", |temporary| {
            let target = if whole {
                temporary.to_owned()
            } else {
                fs::create_dir(temporary).map_err(io_error(temporary))?;
                temporary.join(&page)
            };
            copy_tree(source, &target, &mut LARGEST_COPY.clone())
        })?;
        Ok((pages, page))
    }

    /// Removes what copies that did not finish left behind, and files that a
    /// readable theme no longer uses. Call before any copy starts.
    pub fn clean(&self) -> Result<(), StoreError> {
        for id in self.ids()? {
            let Some(folder) = self.folder(&id) else {
                continue;
            };
            let used = self.read(&id).map(|theme| match theme.kind {
                ThemeKind::Pictures { files, .. } => files,
                ThemeKind::Html { folder, .. } => vec![folder],
                ThemeKind::Text { .. } | ThemeKind::Web { .. } => Vec::new(),
            });
            let error = |source| StoreError::Io {
                path: folder.clone(),
                source,
            };
            for entry in fs::read_dir(&folder).map_err(error)? {
                let entry = entry.map_err(error)?;
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let unused = used.as_ref().is_some_and(|used| {
                    (is_numbered(&name, PICTURE_PREFIX) || is_numbered(&name, FILES_PREFIX))
                        && !used.contains(&name)
                });
                if name.starts_with(IMPORT_PREFIX) || unused {
                    remove(&entry.path()).map_err(error)?;
                }
            }
        }
        Ok(())
    }
}

/// When the theme with this folder name was made. `None` for another name.
fn made_at(name: &str) -> Option<u64> {
    let digits = name.strip_prefix(ID_PREFIX)?;
    digits
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| digits.parse().ok())?
}

/// Whether every file the theme names is in its own folder.
fn stays_inside(kind: &ThemeKind) -> bool {
    let plain = |name: &String| !matches!(name.as_str(), "" | "." | "..") && !name.contains('/');
    match kind {
        ThemeKind::Pictures { files, .. } => files.iter().all(plain),
        ThemeKind::Html { folder, file } => {
            (folder.is_empty() && file.is_empty()) || (plain(folder) && plain(file))
        }
        ThemeKind::Text { .. } | ThemeKind::Web { .. } => true,
    }
}

/// `image-3.png` or `files-3`, for the prefix of either.
fn is_numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .and_then(|rest| rest.split('.').next())
        .is_some_and(|number| number.parse::<u32>().is_ok())
}

fn extension_of<'a>(path: &Path, allowed: &[&'a str]) -> Option<&'a str> {
    let extension = path.extension()?.to_str()?;
    allowed
        .iter()
        .find(|known| known.eq_ignore_ascii_case(extension))
        .copied()
}

fn io_error(path: &Path) -> impl FnOnce(io::Error) -> ImportError {
    let path = path.to_owned();
    move |source| ImportError::Io { path, source }
}

/// Of the link itself, as links are not followed.
fn metadata(path: &Path) -> Result<fs::Metadata, ImportError> {
    path.symlink_metadata().map_err(io_error(path))
}

fn remove(path: &Path) -> io::Result<()> {
    if path.symlink_metadata()?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Lets `copy` fill a temporary name, which then becomes the first unused
/// `<prefix><n><suffix>`, so that a name never holds half a copy.
fn import(
    folder: &Path,
    prefix: &str,
    suffix: &str,
    copy: impl FnOnce(&Path) -> Result<(), ImportError>,
) -> Result<String, ImportError> {
    let stamp = Timestamp::now().as_nanosecond();
    let temporary = folder.join(format!("{IMPORT_PREFIX}{stamp}"));
    let moved = copy(&temporary).and_then(|()| {
        // Two copies must not both find the same name unused.
        static NAMING: Mutex<()> = Mutex::new(());
        let _naming = NAMING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut number = 1_u32;
        let mut name = format!("{prefix}{number}{suffix}");
        while folder.join(&name).symlink_metadata().is_ok() {
            number += 1;
            name = format!("{prefix}{number}{suffix}");
        }
        fs::rename(&temporary, folder.join(&name)).map_err(io_error(&temporary))?;
        Ok(name)
    });
    if moved.is_err() {
        // What is left is removed at the next start as well.
        let _ = remove(&temporary);
    }
    moved
}

/// How much may still be copied.
#[derive(Debug, Clone, Copy)]
struct Budget {
    bytes: u64,
    files: u32,
}

/// Copies a file, or a folder with all in it. Links in a folder are left out.
fn copy_tree(from: &Path, to: &Path, budget: &mut Budget) -> Result<(), ImportError> {
    let found = metadata(from)?;
    if found.is_dir() {
        fs::create_dir(to).map_err(io_error(to))?;
        for entry in fs::read_dir(from).map_err(io_error(from))? {
            let entry = entry.map_err(io_error(from))?;
            copy_tree(&entry.path(), &to.join(entry.file_name()), budget)?;
        }
    } else if found.is_file() {
        budget.files = budget
            .files
            .checked_sub(1)
            .ok_or(ImportError::TooManyFiles)?;
        budget.bytes = budget
            .bytes
            .checked_sub(found.len())
            .ok_or(ImportError::TooLarge)?;
        fs::copy(from, to).map_err(io_error(from))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn text(sentences: &[&str]) -> ThemeKind {
        ThemeKind::Text {
            sentences: sentences.iter().map(|&s| s.to_owned()).collect(),
        }
    }

    fn pictures(files: &[&str]) -> ThemeKind {
        ThemeKind::Pictures {
            files: files.iter().map(|&s| s.to_owned()).collect(),
            fit: PictureFit::Fill,
        }
    }

    fn look(theme: &ThemeId, round: u32) -> Look {
        Look {
            theme: theme.clone(),
            round,
            color: None,
        }
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn themes_come_back_in_the_order_they_were_made() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        assert!(store.load().unwrap().themes().is_empty());

        let first = store.create("Một", text(&["a"])).unwrap();
        let mut second = store.create("二", pictures(&[])).unwrap();
        second.name = "Two".to_owned();
        store.save(&second).unwrap();

        assert_ne!(first.id, second.id);
        assert_eq!(store.load().unwrap().themes(), [first, second]);
    }

    #[test]
    fn a_damaged_theme_is_listed_apart_and_its_folder_stays() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        let theme = store.create("Kept", text(&["a"])).unwrap();
        let folder = store.folder(&theme.id).unwrap();
        fs::write(folder.join(MANIFEST), b"{\"name\"").unwrap();
        let outside = store.create("Outside", pictures(&["../a.png"])).unwrap();

        let library = store.load().unwrap();

        assert!(library.themes().is_empty());
        assert_eq!(library.unreadable(), [theme.id, outside.id]);
        assert!(folder.exists());
    }

    #[test]
    fn saving_does_not_bring_back_a_removed_theme() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        let theme = store.create("Gone", text(&[])).unwrap();
        let folder = store.folder(&theme.id).unwrap();
        fs::remove_dir_all(&folder).unwrap();

        assert!(store.save(&theme).is_err());
        assert!(!folder.exists());
        assert_eq!(store.folder(&ThemeId::new("../x")), None);
        assert_eq!(store.folder(&ThemeId::new("u1/..")), None);
    }

    #[test]
    fn a_theme_shows_one_of_its_things_each_round() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        let words = store.create("Words", text(&["one", " ", "two"])).unwrap();
        let views = store.create("Views", pictures(&["image-1.png"])).unwrap();
        let empty = store.create("Empty", text(&[""])).unwrap();
        let page = ThemeKind::Html {
            folder: "files-1".to_owned(),
            file: INDEX_PAGE.to_owned(),
        };
        let page = store.create("Page", page).unwrap();
        let url = "https://example.org/".to_owned();
        let site = store.create("Site", ThemeKind::Web { url: url.clone() });
        let site = site.unwrap();
        let library = store.load().unwrap();
        let shown =
            |theme: &Theme, round| library.scene(&look(&theme.id, round), Language::English);

        assert_eq!(shown(&words, 0), Scene::Sentence("one".to_owned()));
        assert_eq!(shown(&words, 3), Scene::Sentence("two".to_owned()));
        assert_eq!(
            shown(&views, 5),
            Scene::Picture {
                path: store.folder(&views.id).unwrap().join("image-1.png"),
                fit: PictureFit::Fill,
            }
        );
        assert_eq!(shown(&empty, 0), Scene::Simple);
        assert_eq!(
            shown(&page, 0),
            Scene::Page {
                folder: store.folder(&page.id).unwrap().join("files-1"),
                file: INDEX_PAGE.to_owned(),
            }
        );
        assert_eq!(shown(&site, 0), Scene::Site(url));
        let plain = "http://example.org/".to_owned();
        let plain = store.create("Plain", ThemeKind::Web { url: plain });
        let plain = plain.unwrap();
        assert_eq!(
            store
                .load()
                .unwrap()
                .scene(&look(&plain.id, 0), Language::English),
            Scene::Simple
        );
        assert_eq!(
            library.scene(&look(&ThemeId::new("u1"), 0), Language::English),
            Scene::Simple
        );
        assert_eq!(
            library.scene(
                &look(&ThemeId::new(super::super::CLOCK), 0),
                Language::English
            ),
            Scene::Clock
        );
    }

    #[test]
    fn a_page_theme_with_no_page_yet_is_kept_copied_and_shows_as_simple() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        let kind = ThemeKind::Html {
            folder: String::new(),
            file: String::new(),
        };
        let theme = store.create("Page", kind).unwrap();

        let copy = store.duplicate(&theme, "Copy").unwrap();
        let library = store.load().unwrap();

        assert_eq!(library.themes(), [theme.clone(), copy]);
        assert_eq!(
            library.scene(&look(&theme.id, 0), Language::English),
            Scene::Simple
        );
    }

    #[test]
    fn pictures_are_copied_under_unused_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path().join("data"));
        let theme = store.create("Views", pictures(&[])).unwrap();
        let original = dir.path().join("Ảnh.PNG");
        fs::write(&original, b"picture").unwrap();
        let link = dir.path().join("link.png");
        symlink(&original, &link).unwrap();

        let first = store.import_picture(&theme.id, &original).unwrap();
        let second = store.import_picture(&theme.id, &original).unwrap();

        assert_eq!([first, second], ["image-1.png", "image-2.png"]);
        let folder = store.folder(&theme.id).unwrap();
        fs::remove_file(&original).unwrap();
        assert_eq!(fs::read(folder.join("image-1.png")).unwrap(), b"picture");
        for refused in [
            link,
            dir.path().join("notes.txt"),
            dir.path().join("no.png"),
        ] {
            assert!(store.import_picture(&theme.id, &refused).is_err());
        }
        assert_eq!(names(&folder), ["image-1.png", "image-2.png", MANIFEST]);
    }

    #[test]
    fn a_page_is_copied_alone_and_a_folder_whole_without_links() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path().join("data"));
        let theme = store.create("Page", text(&[])).unwrap();
        let site = dir.path().join("site");
        fs::create_dir_all(site.join("css")).unwrap();
        fs::write(site.join(INDEX_PAGE), b"<p>").unwrap();
        fs::write(site.join("css/a.css"), b"p{}").unwrap();
        symlink("/etc/hosts", site.join("hosts")).unwrap();

        let whole = store.import_page(&theme.id, &site).unwrap();
        let alone = store
            .import_page(&theme.id, &site.join(INDEX_PAGE))
            .unwrap();

        assert_eq!(whole, ("files-1".to_owned(), INDEX_PAGE.to_owned()));
        assert_eq!(alone, ("files-2".to_owned(), INDEX_PAGE.to_owned()));
        let folder = store.folder(&theme.id).unwrap();
        assert_eq!(names(&folder.join("files-1")), ["css", INDEX_PAGE]);
        assert_eq!(names(&folder.join("files-2")), [INDEX_PAGE]);
        assert!(store.import_page(&theme.id, &site.join("css")).is_err());
    }

    #[test]
    fn a_copy_stops_at_the_limits() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from");
        fs::create_dir(&from).unwrap();
        fs::write(from.join("a"), b"1234").unwrap();
        fs::write(from.join("b"), b"5678").unwrap();
        let copy = |name, bytes, files| {
            let mut budget = Budget { bytes, files };
            copy_tree(&from, &dir.path().join(name), &mut budget)
        };

        assert!(copy("fits", 8, 2).is_ok());
        assert!(matches!(copy("large", 7, 2), Err(ImportError::TooLarge)));
        assert!(matches!(copy("many", 8, 1), Err(ImportError::TooManyFiles)));
    }

    #[test]
    fn a_duplicate_has_its_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        let theme = store
            .create("Views", pictures(&["image-1.png", "image-2.png"]))
            .unwrap();
        let folder = store.folder(&theme.id).unwrap();
        fs::write(folder.join("image-1.png"), b"one").unwrap();

        let copy = store.duplicate(&theme, "Views copy").unwrap();

        assert_ne!(copy.id, theme.id);
        assert_eq!(copy.kind, theme.kind);
        let copied = store.folder(&copy.id).unwrap();
        assert_eq!(names(&copied), ["image-1.png", MANIFEST]);
        assert_eq!(store.load().unwrap().themes(), [theme, copy]);
    }

    #[test]
    fn cleaning_removes_only_what_no_theme_uses() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        let theme = store.create("Views", pictures(&["image-1.png"])).unwrap();
        let damaged = store.create("Bad", pictures(&[])).unwrap();
        let folder = store.folder(&theme.id).unwrap();
        let bad = store.folder(&damaged.id).unwrap();
        fs::write(bad.join(MANIFEST), b"?").unwrap();
        for at in [&folder, &bad] {
            for name in ["image-1.png", "image-2.png", ".import-7", "notes"] {
                fs::write(at.join(name), b"").unwrap();
            }
            fs::create_dir(at.join("files-1")).unwrap();
        }

        store.clean().unwrap();

        assert_eq!(names(&folder), ["image-1.png", "notes", MANIFEST]);
        assert_eq!(
            names(&bad),
            ["files-1", "image-1.png", "image-2.png", "notes", MANIFEST]
        );
    }
}
