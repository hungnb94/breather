use std::fs;
use std::io;
use std::path::PathBuf;

use jiff::Timestamp;
use serde_json::Value;

use super::atomic::{unused_path, write_atomically};
use super::{BACKUP, ConfigStore, Loaded, PRIMARY, StoreError, io_error, migration};
use crate::config::{CONFIG_VERSION, Config, SettingsMode};

/// The first version that says how much of the options Settings shows.
const FIRST_WITH_MODE: u32 = 6;

/// What the user has to be told after a load. `kept` lists the damaged files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadNotice {
    Restored { kept: Vec<PathBuf> },
    Reset { kept: Vec<PathBuf> },
}

enum Found {
    Missing,
    Good(Box<Config>),
    Damaged,
}

impl ConfigStore {
    /// Returns the defaults with no notice when nothing was saved yet. A
    /// damaged file is renamed, never overwritten. A read error changes nothing
    /// on disk.
    pub fn load(&self) -> Result<Loaded, StoreError> {
        let primary = self.inspect(PRIMARY)?;
        if let Found::Good(config) = primary {
            return Ok(Loaded {
                config: *config,
                notice: None,
                first_run: false,
            });
        }
        let backup = self.inspect(BACKUP)?;
        if matches!((&primary, &backup), (Found::Missing, Found::Missing)) {
            return Ok(Loaded {
                config: Config::default(),
                notice: None,
                first_run: true,
            });
        }

        let mut kept = Vec::new();
        for (found, name) in [(&primary, PRIMARY), (&backup, BACKUP)] {
            if matches!(found, Found::Damaged) {
                kept.push(self.set_aside(name)?);
            }
        }
        Ok(match backup {
            Found::Good(config) => Loaded {
                config: *config,
                notice: Some(LoadNotice::Restored { kept }),
                first_run: false,
            },
            Found::Missing | Found::Damaged => Loaded {
                config: Config::default(),
                notice: Some(LoadNotice::Reset { kept }),
                first_run: false,
            },
        })
    }

    fn inspect(&self, name: &str) -> Result<Found, StoreError> {
        let path = self.dir.join(name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Found::Missing),
            Err(source) => return Err(io_error(&path, source)),
        };
        let Some((config, version)) = decode(&bytes) else {
            return Ok(Found::Damaged);
        };
        if version < CONFIG_VERSION {
            self.keep_original(version, &bytes)?;
        }
        Ok(Found::Good(Box::new(config)))
    }

    fn keep_original(&self, version: u32, bytes: &[u8]) -> Result<(), StoreError> {
        let path = unused_path(&self.dir, &format!("config.v{version}"));
        write_atomically(&path, bytes)
    }

    fn set_aside(&self, name: &str) -> Result<PathBuf, StoreError> {
        let stem = format!("config.corrupt-{}", Timestamp::now().as_second());
        let target = unused_path(&self.dir, &stem);
        let source = self.dir.join(name);
        fs::rename(&source, &target).map_err(|error| io_error(&source, error))?;
        Ok(target)
    }
}

/// The configuration and the version the bytes were written in.
fn decode(bytes: &[u8]) -> Option<(Config, u32)> {
    let mut document: Value = serde_json::from_slice(bytes).ok()?;
    let version = migration::upgrade(&mut document)?;
    let mut config: Config = serde_json::from_value(document).ok()?;
    config.validate().ok()?;
    // Who changed what Simple hides must go on seeing it.
    if version < FIRST_WITH_MODE && config.has_hidden_changes() {
        config.general.settings_mode = SettingsMode::Expert;
    }
    Some((config, version))
}
