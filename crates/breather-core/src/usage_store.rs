//! What of the day has to outlast a restart, in `usage.json`.

use std::fs;
use std::io;
use std::path::PathBuf;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::config::BreakId;
use crate::limits::Usage;
use crate::store::StoreError;
use crate::store::atomic::{unused_path, write_atomically};
use crate::theme::ThemeId;

const FILE: &str = "usage.json";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsageFile {
    pub breaks: Vec<BreakUsage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreakUsage {
    pub id: BreakId,
    #[serde(default)]
    pub postpones: Usage,
    #[serde(default)]
    pub skips: Usage,
    #[serde(default)]
    pub completions: Usage,
    /// How often the break has started, which tells whose turn it is.
    #[serde(default)]
    pub turns: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shown: Option<ThemeId>,
}

#[derive(Debug, Clone)]
pub struct UsageStore {
    dir: PathBuf,
}

impl UsageStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// A damaged file is renamed, and the counts start from nothing, as they
    /// do before the first save.
    pub fn load(&self) -> Result<UsageFile, StoreError> {
        let path = self.dir.join(FILE);
        let read_error = |source| StoreError::Io {
            path: path.clone(),
            source,
        };
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(UsageFile::default());
            }
            Err(source) => return Err(read_error(source)),
        };
        if let Ok(usage) = serde_json::from_slice(&bytes) {
            return Ok(usage);
        }
        let stem = format!("usage.corrupt-{}", Timestamp::now().as_second());
        fs::rename(&path, unused_path(&self.dir, &stem)).map_err(read_error)?;
        Ok(UsageFile::default())
    }

    pub fn save(&self, usage: &UsageFile) -> Result<(), StoreError> {
        let bytes = serde_json::to_vec(usage).map_err(StoreError::Encode)?;
        fs::create_dir_all(&self.dir).map_err(|source| StoreError::Io {
            path: self.dir.clone(),
            source,
        })?;
        write_atomically(&self.dir.join(FILE), &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used() -> UsageFile {
        let now = "2027-01-04T09:00:00[UTC]".parse().unwrap();
        let mut skips = Usage::default();
        skips.record(&now);
        skips.next_occurrence();
        UsageFile {
            breaks: vec![BreakUsage {
                id: BreakId(2),
                postpones: Usage::default(),
                skips,
                completions: Usage::default(),
                turns: 3,
                shown: Some(ThemeId::new("clock")),
            }],
        }
    }

    #[test]
    fn saved_counts_are_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let store = UsageStore::new(dir.path().join("Breather"));
        assert_eq!(store.load().unwrap(), UsageFile::default());

        store.save(&used()).unwrap();

        assert_eq!(store.load().unwrap(), used());
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_counting_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let store = UsageStore::new(dir.path());
        fs::write(dir.path().join(FILE), b"{\"breaks\": [").unwrap();

        assert_eq!(store.load().unwrap(), UsageFile::default());

        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("usage.corrupt-"), "{names:?}");
    }
}
