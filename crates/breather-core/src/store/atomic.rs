//! Files that are whole at every moment.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::{StoreError, io_error};

/// Puts `bytes` in place of `target`, which holds either all of them or what
/// it held before. A `target` that holds them already is left alone.
pub(crate) fn write_atomically(target: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    if fs::read(target).is_ok_and(|held| held == bytes) {
        return Ok(());
    }
    let mut temporary = target.as_os_str().to_owned();
    temporary.push(".tmp");
    let write = || -> io::Result<()> {
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, target)?;
        target.parent().map_or(Ok(()), sync_dir)
    };
    write().map_err(|source| io_error(target, source))
}

/// `<stem>.json` in `dir`, or `<stem>-<n>.json` when that name is taken.
pub(crate) fn unused_path(dir: &Path, stem: &str) -> PathBuf {
    let mut path = dir.join(format!("{stem}.json"));
    let mut attempt = 1_u32;
    while path.exists() {
        path = dir.join(format!("{stem}-{attempt}.json"));
        attempt += 1;
    }
    path
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn a_file_is_replaced_only_by_other_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let file_id = || fs::metadata(&path).unwrap().ino();
        write_atomically(&path, b"one").unwrap();
        let first = file_id();

        write_atomically(&path, b"one").unwrap();
        assert_eq!(file_id(), first);

        write_atomically(&path, b"two").unwrap();
        assert_ne!(file_id(), first);
        assert_eq!(fs::read(&path).unwrap(), b"two");
    }
}
