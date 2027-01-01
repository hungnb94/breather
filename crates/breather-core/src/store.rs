use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::config::{Config, ConfigError};

const PRIMARY: &str = "config.json";
const BACKUP: &str = "config.json.bak";

#[derive(Debug)]
pub enum StoreError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    Encode(serde_json::Error),
    Invalid(ConfigError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Parse { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Encode(source) => write!(f, "cannot encode the configuration: {source}"),
            Self::Invalid(source) => write!(f, "invalid configuration: {source}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Parse { source, .. } | Self::Encode(source) => Some(source),
            Self::Invalid(source) => Some(source),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub config: Config,
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    dir: PathBuf,
}

impl ConfigStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Returns the defaults when nothing was saved yet.
    pub fn load(&self) -> Result<Loaded, StoreError> {
        let config = match self.read(PRIMARY)? {
            Some(config) => config,
            None => self.read(BACKUP)?.unwrap_or_default(),
        };
        Ok(Loaded { config })
    }

    /// Writes the primary file, then the backup, each atomically, so that
    /// one complete file exists at every moment.
    pub fn save(&self, config: &Config) -> Result<(), StoreError> {
        config.validate().map_err(StoreError::Invalid)?;
        let bytes = serde_json::to_vec_pretty(config).map_err(StoreError::Encode)?;
        fs::create_dir_all(&self.dir).map_err(|source| io_error(&self.dir, source))?;
        self.write_atomically(PRIMARY, &bytes)?;
        self.write_atomically(BACKUP, &bytes)
    }

    fn read(&self, name: &str) -> Result<Option<Config>, StoreError> {
        let path = self.dir.join(name);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(io_error(&path, source)),
        };
        let config: Config =
            serde_json::from_slice(&bytes).map_err(|source| StoreError::Parse {
                path: path.clone(),
                source,
            })?;
        config.validate().map_err(StoreError::Invalid)?;
        Ok(Some(config))
    }

    fn write_atomically(&self, name: &str, bytes: &[u8]) -> Result<(), StoreError> {
        let target = self.dir.join(name);
        let temporary = self.dir.join(format!("{name}.tmp"));
        let write = || -> io::Result<()> {
            let mut file = File::create(&temporary)?;
            file.write_all(bytes)?;
            file.sync_all()?;
            fs::rename(&temporary, &target)?;
            sync_dir(&self.dir)
        };
        write().map_err(|source| io_error(&target, source))
    }
}

fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

fn io_error(path: &Path, source: io::Error) -> StoreError {
    StoreError::Io {
        path: path.to_owned(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BreakId;

    fn changed_config() -> Config {
        let mut config = Config::default();
        config.rename_break(BreakId(1), "Đứng dậy");
        config.general.launch_at_login = true;
        config
    }

    #[test]
    fn a_first_run_loads_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("Breather"));

        assert_eq!(store.load().unwrap().config, Config::default());
    }

    #[test]
    fn saved_values_survive_a_reload_in_both_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path().join("Breather"));
        let config = changed_config();

        store.save(&config).unwrap();

        assert_eq!(
            ConfigStore::new(dir.path().join("Breather"))
                .load()
                .unwrap()
                .config,
            config
        );
        let file = |name| fs::read(dir.path().join("Breather").join(name)).unwrap();
        assert_eq!(file(PRIMARY), file(BACKUP));
        assert_eq!(
            fs::read_dir(dir.path().join("Breather")).unwrap().count(),
            2
        );
    }

    #[test]
    fn a_half_written_temporary_file_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let config = changed_config();
        store.save(&config).unwrap();

        fs::write(dir.path().join("config.json.tmp"), b"{\"ver").unwrap();

        assert_eq!(store.load().unwrap().config, config);
    }

    #[test]
    fn an_invalid_config_is_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let mut config = changed_config();
        config.breaks[0].appearance.opacity = 0;

        assert!(matches!(store.save(&config), Err(StoreError::Invalid(_))));
        assert!(!dir.path().join(PRIMARY).exists());
    }
}
