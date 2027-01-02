pub(crate) mod atomic;
mod migration;
mod recovery;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::{Config, ConfigError};
use atomic::write_atomically;

pub use recovery::LoadNotice;

const PRIMARY: &str = "config.json";
const BACKUP: &str = "config.json.bak";

#[derive(Debug)]
pub enum StoreError {
    Io { path: PathBuf, source: io::Error },
    Encode(serde_json::Error),
    Invalid(ConfigError),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Encode(source) => write!(f, "cannot encode the file: {source}"),
            Self::Invalid(source) => write!(f, "invalid configuration: {source}"),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Encode(source) => Some(source),
            Self::Invalid(source) => Some(source),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub config: Config,
    pub notice: Option<LoadNotice>,
    /// Neither a configuration nor a backup was there, not even a damaged one.
    pub first_run: bool,
}

impl Loaded {
    /// The configuration to start with. On a first run it says that the
    /// assistant is still to be shown, also after a restart.
    pub fn into_config(self) -> Config {
        let mut config = self.config;
        config.setup_pending |= self.first_run;
        config
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    dir: PathBuf,
}

impl ConfigStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Writes the primary file, then the backup, each atomically, so that
    /// one complete file exists at every moment.
    pub fn save(&self, config: &Config) -> Result<(), StoreError> {
        config.validate().map_err(StoreError::Invalid)?;
        let bytes = serde_json::to_vec_pretty(config).map_err(StoreError::Encode)?;
        fs::create_dir_all(&self.dir).map_err(|source| io_error(&self.dir, source))?;
        write_atomically(&self.dir.join(PRIMARY), &bytes)?;
        write_atomically(&self.dir.join(BACKUP), &bytes)
    }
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
    use crate::config::{
        Action, ActionId, ActionKind, AppRef, AppliesTo, BreakId, CalendarFilter, Condition,
        Hotkey, HotkeyAction, MenuBarOptions, MenuBarValue, Modifiers, RuleOutcome, SettingsMode,
        SoundSource, Timing,
    };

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
    fn only_a_folder_without_any_configuration_is_a_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        assert!(store.load().unwrap().first_run);

        store.save(&changed_config()).unwrap();
        assert!(!store.load().unwrap().first_run);

        fs::remove_file(dir.path().join(PRIMARY)).unwrap();
        assert!(!store.load().unwrap().first_run);

        fs::write(dir.path().join(BACKUP), b"not json").unwrap();
        assert!(!store.load().unwrap().first_run);
    }

    #[test]
    fn the_setup_of_a_first_run_stays_pending_until_it_was_shown() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let started = || store.load().unwrap().into_config();
        let file = || fs::read_to_string(dir.path().join(PRIMARY)).unwrap();

        store.save(&started()).unwrap();
        let mut config = started();
        assert!(config.setup_pending);

        config.setup_pending = false;
        store.save(&config).unwrap();
        assert!(!started().setup_pending);
        assert!(!file().contains("setup_pending"));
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

    #[test]
    fn a_truncated_primary_is_kept_and_the_backup_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let config = changed_config();
        store.save(&config).unwrap();
        fs::write(dir.path().join(PRIMARY), b"{\"version\": 1, \"bre").unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.config, config);
        let Some(LoadNotice::Restored { kept }) = loaded.notice else {
            panic!("expected a restore notice");
        };
        assert_eq!(kept.len(), 1);
        assert_eq!(fs::read(&kept[0]).unwrap(), b"{\"version\": 1, \"bre");
        assert!(!dir.path().join(PRIMARY).exists());
    }

    #[test]
    fn a_missing_primary_is_restored_from_the_backup() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let config = changed_config();
        store.save(&config).unwrap();
        fs::remove_file(dir.path().join(PRIMARY)).unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.config, config);
        assert_eq!(loaded.notice, Some(LoadNotice::Restored { kept: vec![] }));
    }

    #[test]
    fn two_damaged_files_are_both_kept_and_defaults_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let mut invalid = changed_config();
        invalid.breaks[0].appearance.opacity = 0;
        fs::write(dir.path().join(PRIMARY), b"not json").unwrap();
        fs::write(
            dir.path().join(BACKUP),
            serde_json::to_vec(&invalid).unwrap(),
        )
        .unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.config, Config::default());
        let Some(LoadNotice::Reset { kept }) = loaded.notice else {
            panic!("expected a reset notice");
        };
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().all(|path| path.exists()));
    }

    #[test]
    fn a_read_error_leaves_every_file_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        fs::write(dir.path().join(PRIMARY), b"not json").unwrap();
        fs::create_dir(dir.path().join(BACKUP)).unwrap();

        assert!(matches!(store.load(), Err(StoreError::Io { .. })));
        assert_eq!(fs::read(dir.path().join(PRIMARY)).unwrap(), b"not json");
    }

    const VERSION_0: &[u8] = include_bytes!("../tests/fixtures/config-v0.json");

    #[test]
    fn an_old_version_is_upgraded_without_losing_a_value() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        fs::write(dir.path().join(PRIMARY), VERSION_0).unwrap();

        let loaded = store.load().unwrap();

        let mut expected: serde_json::Value = serde_json::from_slice(VERSION_0).unwrap();
        expected["version"] = crate::config::CONFIG_VERSION.into();
        expected["general"]["settings_mode"] = "expert".into();
        assert_eq!(serde_json::to_value(&loaded.config).unwrap(), expected);
        assert_eq!(loaded.notice, None);
        assert_eq!(
            fs::read(dir.path().join("config.v0.json")).unwrap(),
            VERSION_0
        );
    }

    const VERSION_1: &[u8] = include_bytes!("../tests/fixtures/config-v1.json");

    #[test]
    fn a_version_1_file_gains_no_actions_and_no_shortcuts() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        fs::write(dir.path().join(PRIMARY), VERSION_1).unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.notice, None);
        assert_eq!(loaded.config.version, crate::config::CONFIG_VERSION);
        assert!(loaded.config.breaks.iter().all(|b| b.actions.is_empty()));
        assert!(loaded.config.general.hotkeys.is_empty());
        let mut expected: serde_json::Value = serde_json::from_slice(VERSION_1).unwrap();
        expected["version"] = crate::config::CONFIG_VERSION.into();
        expected["general"]["settings_mode"] = "expert".into();
        assert_eq!(serde_json::to_value(&loaded.config).unwrap(), expected);
        assert_eq!(
            fs::read(dir.path().join("config.v1.json")).unwrap(),
            VERSION_1
        );
    }

    const VERSION_2: &[u8] = include_bytes!("../tests/fixtures/config-v2.json");

    #[test]
    fn a_version_2_file_keeps_every_value_and_gains_no_rules() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        fs::write(dir.path().join(PRIMARY), VERSION_2).unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.notice, None);
        assert!(loaded.config.rules.is_empty());
        let mut expected: serde_json::Value = serde_json::from_slice(VERSION_2).unwrap();
        expected["version"] = crate::config::CONFIG_VERSION.into();
        expected["general"]["settings_mode"] = "expert".into();
        assert_eq!(serde_json::to_value(&loaded.config).unwrap(), expected);
        assert_eq!(
            fs::read(dir.path().join("config.v2.json")).unwrap(),
            VERSION_2
        );
    }

    const VERSION_3: &[u8] = include_bytes!("../tests/fixtures/config-v3.json");

    #[test]
    fn a_version_3_file_keeps_every_value() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        fs::write(dir.path().join(PRIMARY), VERSION_3).unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.notice, None);
        assert_eq!(loaded.config.rules.len(), 2);
        let mut expected: serde_json::Value = serde_json::from_slice(VERSION_3).unwrap();
        expected["version"] = crate::config::CONFIG_VERSION.into();
        expected["general"]["settings_mode"] = "expert".into();
        assert_eq!(serde_json::to_value(&loaded.config).unwrap(), expected);
        assert_eq!(
            fs::read(dir.path().join("config.v3.json")).unwrap(),
            VERSION_3
        );
    }

    const VERSION_4: &[u8] = include_bytes!("../tests/fixtures/config-v4.json");

    #[test]
    fn a_version_4_file_keeps_every_value() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        fs::write(dir.path().join(PRIMARY), VERSION_4).unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.notice, None);
        let mut expected: serde_json::Value = serde_json::from_slice(VERSION_4).unwrap();
        expected["version"] = crate::config::CONFIG_VERSION.into();
        expected["general"]["settings_mode"] = "expert".into();
        assert_eq!(serde_json::to_value(&loaded.config).unwrap(), expected);
        assert_eq!(
            fs::read(dir.path().join("config.v4.json")).unwrap(),
            VERSION_4
        );
    }

    const VERSION_5: &[u8] = include_bytes!("../tests/fixtures/config-v5.json");

    #[test]
    fn a_version_5_file_keeps_every_value() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        fs::write(dir.path().join(PRIMARY), VERSION_5).unwrap();

        let loaded = store.load().unwrap();

        assert_eq!(loaded.notice, None);
        let mut expected: serde_json::Value = serde_json::from_slice(VERSION_5).unwrap();
        expected["version"] = crate::config::CONFIG_VERSION.into();
        expected["general"]["settings_mode"] = "expert".into();
        assert_eq!(serde_json::to_value(&loaded.config).unwrap(), expected);
        assert_eq!(
            fs::read(dir.path().join("config.v5.json")).unwrap(),
            VERSION_5
        );
    }

    /// `config` as the file of `version`, read back.
    fn reloaded_from(config: &Config, version: u32, name: &str) -> Config {
        let dir = tempfile::tempdir().unwrap();
        let mut document = serde_json::to_value(config).unwrap();
        document["version"] = version.into();
        fs::write(
            dir.path().join(name),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        ConfigStore::new(dir.path()).load().unwrap().config
    }

    #[test]
    fn an_older_file_without_hidden_changes_opens_in_simple() {
        let loaded = reloaded_from(&Config::default(), 5, PRIMARY);

        assert_eq!(loaded.general.settings_mode, SettingsMode::Simple);
    }

    #[test]
    fn an_older_backup_with_hidden_changes_opens_in_expert() {
        let mut config = Config::default();
        config.breaks[1].show_counts = true;

        let loaded = reloaded_from(&config, 5, BACKUP);

        assert_eq!(loaded.general.settings_mode, SettingsMode::Expert);
    }

    #[test]
    fn a_current_file_keeps_the_mode_it_says() {
        let mut config = Config::default();
        config.breaks[1].show_counts = true;
        let current = crate::config::CONFIG_VERSION;

        let simple = reloaded_from(&config, current, PRIMARY);
        assert_eq!(simple.general.settings_mode, SettingsMode::Simple);

        config.general.settings_mode = SettingsMode::Expert;
        let expert = reloaded_from(&config, current, PRIMARY);
        assert_eq!(expert, config);
    }

    #[test]
    fn the_id_of_a_removed_break_stays_taken_after_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let mut config = Config::default();
        config.remove_break(BreakId(2));
        store.save(&config).unwrap();

        let mut reloaded = store.load().unwrap().config;

        assert_eq!(reloaded.add_break("New"), BreakId(3));
    }

    #[test]
    fn the_menu_bar_options_survive_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let mut config = changed_config();
        config.general.menu_bar = MenuBarOptions {
            shown: false,
            icon: false,
            value: MenuBarValue::NameAndTime,
            long_breaks_only: true,
        };

        store.save(&config).unwrap();

        assert_eq!(store.load().unwrap().config, config);
    }

    #[test]
    fn rules_survive_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let mut config = changed_config();
        let app = AppRef {
            bundle_id: "us.zoom.xos".to_owned(),
            name: "Zoom".to_owned(),
        };
        let filter = CalendarFilter {
            calendars: vec!["work".to_owned()],
            keywords: "họp, 会议".to_owned(),
        };
        for condition in [
            Condition::AppInFront { app: app.clone() },
            Condition::AppRunning { app },
            Condition::FullScreen,
            Condition::ScreenSaver,
            Condition::Focus,
            Condition::CalendarEvent { filter },
            Condition::Script {
                path: "/tmp/check.sh".to_owned(),
            },
        ] {
            config.add_rule(condition);
        }
        config.rules[0].outcome = RuleOutcome::Postpone { minutes: 5 };
        config.rules[1].outcome = RuleOutcome::Rest;
        config.rules[2].enabled = false;
        config.rules[2].breaks = AppliesTo::Only {
            breaks: vec![BreakId(2)],
        };

        store.save(&config).unwrap();

        assert_eq!(store.load().unwrap().config, config);
    }

    #[test]
    fn actions_and_shortcuts_survive_a_reload() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let mut config = changed_config();
        config.breaks[0].actions = vec![
            Action {
                id: ActionId(1),
                timing: Timing::BeforeStart { secs: 30 },
                kind: ActionKind::Sound {
                    source: SoundSource::File {
                        path: "/tmp/gõ.aiff".to_owned(),
                    },
                    volume: 40,
                    repeat: true,
                },
            },
            Action {
                id: ActionId(2),
                timing: Timing::Skipped,
                kind: ActionKind::RestoreVolume,
            },
        ];
        config.general.hotkeys.set(
            HotkeyAction::Pause,
            Some(Hotkey {
                key_code: 35,
                modifiers: Modifiers::default(),
                key: "P".to_owned(),
            }),
        );

        store.save(&config).unwrap();

        assert_eq!(store.load().unwrap().config, config);
    }

    #[test]
    fn a_file_from_a_newer_version_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = ConfigStore::new(dir.path());
        let mut newer = serde_json::to_value(Config::default()).unwrap();
        newer["version"] = 99.into();
        let bytes = serde_json::to_vec(&newer).unwrap();
        fs::write(dir.path().join(PRIMARY), &bytes).unwrap();

        let Some(LoadNotice::Reset { kept }) = store.load().unwrap().notice else {
            panic!("expected a reset notice");
        };
        assert_eq!(fs::read(&kept[0]).unwrap(), bytes);
    }
}
