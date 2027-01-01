use std::path::{Path, PathBuf};

use breather_core::config::AppRef;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel, NSSavePanel};
use objc2_foundation::{NSBundle, NSString, NSURL, ns_string};

/// Asks the user for a file. `None` when they cancel.
pub fn pick_file(mtm: MainThreadMarker) -> Option<String> {
    chosen(&NSOpenPanel::openPanel(mtm))
}

/// Asks the user for one or more pictures. Empty when they cancel.
pub fn pick_pictures(mtm: MainThreadMarker) -> Vec<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(true);
    if panel.runModal() != NSModalResponseOK {
        return Vec::new();
    }
    panel
        .URLs()
        .iter()
        .filter_map(|url| Some(PathBuf::from(url.path()?.to_string())))
        .collect()
}

/// Asks the user for a page file, or a folder with one. `None` when they
/// cancel.
pub fn pick_page(mtm: MainThreadMarker) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(PathBuf::from(panel.URL()?.path()?.to_string()))
}

/// Asks the user where to save a file, which `name` is suggested for. `None`
/// when they cancel.
pub fn pick_destination(name: &str, mtm: MainThreadMarker) -> Option<PathBuf> {
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(PathBuf::from(panel.URL()?.path()?.to_string()))
}

/// Asks the user for an app. `None` when they cancel or choose a file that is
/// none.
pub fn pick_app(mtm: MainThreadMarker) -> Option<AppRef> {
    let panel = NSOpenPanel::openPanel(mtm);
    let applications = NSURL::fileURLWithPath(ns_string!("/Applications"));
    panel.setDirectoryURL(Some(&applications));
    app_at(&chosen(&panel)?)
}

fn app_at(path: &str) -> Option<AppRef> {
    let bundle = NSBundle::bundleWithPath(&NSString::from_str(path))?;
    let name = Path::new(path).file_stem()?.to_str()?;
    Some(AppRef {
        bundle_id: bundle.bundleIdentifier()?.to_string(),
        name: name.to_owned(),
    })
}

fn chosen(panel: &NSOpenPanel) -> Option<String> {
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(false);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    Some(panel.URL()?.path()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn an_app_is_read_from_its_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Notes Of Mine.app");
        fs::create_dir_all(app.join("Contents")).unwrap();
        fs::write(
            app.join("Contents/Info.plist"),
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\
             <key>CFBundleIdentifier</key><string>local.breather.test.notes</string>\
             </dict></plist>\n",
        )
        .unwrap();

        let read = app_at(app.to_str().unwrap());

        assert_eq!(
            read,
            Some(AppRef {
                bundle_id: "local.breather.test.notes".to_owned(),
                name: "Notes Of Mine".to_owned(),
            })
        );
        assert_eq!(app_at(dir.path().to_str().unwrap()), None);
    }
}
