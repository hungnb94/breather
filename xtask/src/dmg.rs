use std::error::Error;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::bundle::{BUNDLE_NAME, run};
use crate::install::copy_tree;

/// Has no version in it, so that the link to the latest one never changes.
const DMG_NAME: &str = "Breather.dmg";

/// Packs `app` into a disk image next to it.
pub fn create(app: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let directory = app.parent().ok_or("the app is in no folder")?;
    let contents = directory.join("dmg");
    lay_out(app, &contents)?;
    let image = directory.join(DMG_NAME);
    run(Command::new("hdiutil")
        .args(["create", "-quiet", "-ov", "-format", "UDZO"])
        .args(["-volname", "Breather", "-srcfolder"])
        .arg(&contents)
        .arg(&image))?;
    fs::remove_dir_all(&contents)?;
    Ok(image)
}

/// What the user sees in the opened image: the app, and the folder to drag it to.
fn lay_out(app: &Path, contents: &Path) -> io::Result<()> {
    if contents.exists() {
        fs::remove_dir_all(contents)?;
    }
    fs::create_dir(contents)?;
    copy_tree(app, &contents.join(BUNDLE_NAME))?;
    symlink("/Applications", contents.join("Applications"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_app(root: &Path) -> PathBuf {
        let app = root.join(BUNDLE_NAME);
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/MacOS/Breather"), "app").unwrap();
        app
    }

    #[test]
    fn the_image_offers_the_app_and_the_folder_to_drag_it_to() {
        let dir = tempfile::tempdir().unwrap();
        let contents = dir.path().join("dmg");
        let app = fake_app(dir.path());

        lay_out(&app, &contents).unwrap();
        // A second run replaces the first one.
        lay_out(&app, &contents).unwrap();

        assert!(
            contents
                .join("Breather.app/Contents/MacOS/Breather")
                .is_file()
        );
        assert_eq!(
            fs::read_link(contents.join("Applications")).unwrap(),
            Path::new("/Applications")
        );
        assert_eq!(fs::read_dir(&contents).unwrap().count(), 2);
    }

    #[test]
    fn a_new_image_replaces_the_old_one_and_is_valid() {
        let dir = tempfile::tempdir().unwrap();
        let app = fake_app(dir.path());

        create(&app).unwrap();
        let image = create(&app).unwrap();

        run(Command::new("hdiutil")
            .args(["verify", "-quiet"])
            .arg(image))
        .unwrap();
    }
}
