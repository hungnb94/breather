use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::bundle::BUNDLE_NAME;

/// Replaces the installed app with `bundle`. The configuration lives in
/// Application Support and is not touched.
pub fn install(bundle: &Path, applications: &Path) -> io::Result<PathBuf> {
    let installed = applications.join(BUNDLE_NAME);
    let incoming = applications.join(format!(".{BUNDLE_NAME}.new"));
    let outgoing = applications.join(format!(".{BUNDLE_NAME}.old"));
    for leftover in [&incoming, &outgoing] {
        if leftover.exists() {
            fs::remove_dir_all(leftover)?;
        }
    }

    // Copy first, so that a failure leaves the installed app as it was.
    copy_tree(bundle, &incoming)?;
    let had_previous = installed.exists();
    if had_previous {
        fs::rename(&installed, &outgoing)?;
    }
    if let Err(error) = fs::rename(&incoming, &installed) {
        if had_previous {
            fs::rename(&outgoing, &installed)?;
        }
        return Err(error);
    }
    if had_previous {
        fs::remove_dir_all(&outgoing)?;
    }
    Ok(installed)
}

pub fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_bundle(root: &Path, content: &str) -> PathBuf {
        let bundle = root.join(content).join(BUNDLE_NAME);
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join("Contents/MacOS/Breather"), content).unwrap();
        bundle
    }

    #[test]
    fn installing_replaces_the_old_app_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let applications = dir.path().join("Applications");
        fs::create_dir(&applications).unwrap();
        fs::write(applications.join("config.json"), "mine").unwrap();

        install(&fake_bundle(dir.path(), "one"), &applications).unwrap();
        let installed = install(&fake_bundle(dir.path(), "two"), &applications).unwrap();

        assert_eq!(
            fs::read_to_string(installed.join("Contents/MacOS/Breather")).unwrap(),
            "two"
        );
        assert_eq!(
            fs::read_to_string(applications.join("config.json")).unwrap(),
            "mine"
        );
        assert_eq!(fs::read_dir(&applications).unwrap().count(), 2);
    }

    #[test]
    fn a_failed_copy_keeps_the_installed_app() {
        let dir = tempfile::tempdir().unwrap();
        let applications = dir.path().join("Applications");
        fs::create_dir(&applications).unwrap();
        install(&fake_bundle(dir.path(), "one"), &applications).unwrap();

        assert!(install(&dir.path().join("missing"), &applications).is_err());

        assert!(
            applications
                .join(BUNDLE_NAME)
                .join("Contents/MacOS/Breather")
                .is_file()
        );
    }
}
