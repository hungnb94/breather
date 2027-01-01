use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use breather_core::config::Config;
use breather_core::store::{ConfigStore, StoreError};
use breather_core::theme::ThemeId;
use breather_core::theme::library::{Theme, ThemeStore};
use breather_core::usage_store::{UsageFile, UsageStore};

const SAVE_DELAY: Duration = Duration::from_millis(300);
const RETRY_DELAY: Duration = Duration::from_secs(10);

/// The files the app writes.
pub struct Stores {
    pub config: ConfigStore,
    pub usage: UsageStore,
    pub themes: ThemeStore,
    /// Where WebKit keeps the compiled rules of web pages.
    pub web_rules: PathBuf,
}

impl Stores {
    pub fn in_dir(dir: &Path) -> Self {
        Self {
            config: ConfigStore::new(dir),
            usage: UsageStore::new(dir),
            themes: ThemeStore::new(dir),
            web_rules: dir.join("web-rules"),
        }
    }
}

/// Takes a theme's folder away and says whether it did.
type Removal = Box<dyn FnOnce() -> bool + Send>;

enum Job {
    Config(Config),
    Usage(UsageFile),
    Theme(Theme),
    Remove(ThemeId, Removal),
}

/// What is still to be written, the newest of each kind.
#[derive(Default)]
struct Pending {
    config: Option<Config>,
    usage: Option<UsageFile>,
    themes: Vec<Theme>,
    removals: Vec<(ThemeId, Removal)>,
}

impl Pending {
    fn add(&mut self, job: Job) {
        match job {
            Job::Config(config) => self.config = Some(config),
            Job::Usage(usage) => self.usage = Some(usage),
            Job::Theme(theme) => {
                self.themes.retain(|older| older.id != theme.id);
                self.themes.push(theme);
            }
            Job::Remove(id, removal) => self.removals.push((id, removal)),
        }
    }

    fn is_empty(&self) -> bool {
        self.config.is_none()
            && self.usage.is_none()
            && self.themes.is_empty()
            && self.removals.is_empty()
    }

    /// Takes in what comes during the `window` that a first job opens. A
    /// dropped sender closes it at once.
    fn add_within(&mut self, jobs: &Receiver<Job>, window: Duration) {
        let deadline = Instant::now() + window;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match jobs.recv_timeout(left) {
                Ok(job) => self.add(job),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            }
            if left.is_zero() {
                break;
            }
        }
    }
}

/// Writes `pending` and keeps it when that fails. `report` hears of the first
/// failure only, until a write works again.
fn write_pending<T>(
    pending: &mut Option<T>,
    failing: &mut bool,
    save: impl FnOnce(&T) -> Result<(), StoreError>,
    report: impl FnOnce(String),
) {
    let Some(latest) = pending else {
        return;
    };
    match save(latest) {
        Ok(()) => {
            *pending = None;
            *failing = false;
        }
        Err(error) => {
            if !*failing {
                report(error.to_string());
            }
            *failing = true;
        }
    }
}

/// Removes the themes that were asked for, then writes the changed ones. A
/// removed theme is not written any more.
fn write_themes(
    pending: &mut Pending,
    removed: &mut Vec<ThemeId>,
    failing: &mut bool,
    store: &ThemeStore,
    report: impl Fn(String),
) {
    for (id, removal) in pending.removals.drain(..) {
        if removal() {
            removed.push(id);
        }
    }
    pending.themes.retain(|theme| {
        if removed.contains(&theme.id) {
            return false;
        }
        match store.save(theme) {
            Ok(()) => {
                *failing = false;
                false
            }
            Err(error) => {
                if !*failing {
                    report(error.to_string());
                }
                *failing = true;
                true
            }
        }
    });
}

/// Writes the files off the main thread. The first change opens a 300 ms
/// window and the newest version at its end is written; dropping the saver
/// writes what is pending at once. A version that could not be written is
/// tried again every 10 s and when the saver is dropped.
pub struct Saver {
    sender: Option<Sender<Job>>,
    writer: Option<JoinHandle<()>>,
}

impl Saver {
    /// `on_failure` is called on the writer thread when saving the
    /// configuration or a theme stops working, once until it works again.
    /// Counts that cannot be saved are only logged.
    pub fn start(stores: Stores, on_failure: impl Fn(String) + Send + 'static) -> Self {
        Self::start_retrying(stores, RETRY_DELAY, on_failure)
    }

    fn start_retrying(
        stores: Stores,
        retry_delay: Duration,
        on_failure: impl Fn(String) + Send + 'static,
    ) -> Self {
        let (sender, jobs) = mpsc::channel::<Job>();
        let writer = thread::spawn(move || {
            let mut pending = Pending::default();
            let (mut config_failing, mut usage_failing) = (false, false);
            let mut theme_failing = false;
            let mut removed = Vec::new();
            let mut open = true;
            while open {
                let received = if pending.is_empty() {
                    jobs.recv().map_err(|_| RecvTimeoutError::Disconnected)
                } else {
                    jobs.recv_timeout(retry_delay)
                };
                match received {
                    Ok(first) => {
                        pending.add(first);
                        pending.add_within(&jobs, SAVE_DELAY);
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => open = false,
                }
                write_pending(
                    &mut pending.config,
                    &mut config_failing,
                    |config| stores.config.save(config),
                    &on_failure,
                );
                write_pending(
                    &mut pending.usage,
                    &mut usage_failing,
                    |usage| stores.usage.save(usage),
                    |error| eprintln!("today's counts were not saved: {error}"),
                );
                write_themes(
                    &mut pending,
                    &mut removed,
                    &mut theme_failing,
                    &stores.themes,
                    &on_failure,
                );
            }
        });
        Self {
            sender: Some(sender),
            writer: Some(writer),
        }
    }

    pub fn save(&self, config: Config) {
        self.send(Job::Config(config));
    }

    pub fn save_usage(&self, usage: UsageFile) {
        self.send(Job::Usage(usage));
    }

    pub fn save_theme(&self, theme: Theme) {
        self.send(Job::Theme(theme));
    }

    /// Runs `removal` on the writer thread, so that no write of the theme
    /// runs beside it.
    pub fn remove_theme(&self, id: ThemeId, removal: impl FnOnce() -> bool + Send + 'static) {
        self.send(Job::Remove(id, Box::new(removal)));
    }

    fn send(&self, job: Job) {
        let sent = self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(job).is_ok());
        if !sent {
            eprintln!("a file was not saved: the writer has stopped");
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.sender = None;
        if let Some(writer) = self.writer.take()
            && writer.join().is_err()
        {
            eprintln!("the writer failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::BreakId;
    use breather_core::theme::library::ThemeKind;
    use breather_core::usage_store::BreakUsage;

    fn named(name: &str) -> Config {
        let mut config = Config::default();
        config.rename_break(BreakId(1), name);
        config
    }

    #[test]
    fn dropping_the_saver_writes_the_newest_change() {
        let dir = tempfile::tempdir().unwrap();
        let saver = Saver::start(Stores::in_dir(dir.path()), |_| {});

        saver.save(named("first"));
        saver.save(named("second"));
        drop(saver);

        let loaded = ConfigStore::new(dir.path()).load().unwrap();
        assert_eq!(loaded.config, named("second"));
    }

    #[test]
    fn a_change_is_written_without_waiting_for_quit() {
        let dir = tempfile::tempdir().unwrap();
        let saver = Saver::start(Stores::in_dir(dir.path()), |_| {});

        saver.save(named("kept"));

        let deadline = Instant::now() + Duration::from_secs(5);
        while !dir.path().join("config.json.bak").exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        let loaded = ConfigStore::new(dir.path()).load().unwrap();
        assert_eq!(loaded.config, named("kept"));
    }

    #[test]
    fn a_save_that_fails_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("taken");
        std::fs::write(&file, b"").unwrap();
        let (sender, failures) = mpsc::channel();
        let saver = Saver::start(Stores::in_dir(&file), move |error| {
            sender.send(error).unwrap();
        });

        saver.save(named("lost"));
        drop(saver);

        assert_eq!(failures.try_iter().count(), 1);
    }

    #[test]
    fn counts_are_written_beside_the_configuration() {
        let dir = tempfile::tempdir().unwrap();
        let saver = Saver::start(Stores::in_dir(dir.path()), |_| {});
        let usage = UsageFile {
            breaks: vec![BreakUsage {
                id: BreakId(1),
                postpones: Default::default(),
                skips: Default::default(),
                completions: Default::default(),
                turns: 1,
                shown: None,
            }],
        };

        saver.save(named("kept"));
        saver.save_usage(usage.clone());
        drop(saver);

        assert_eq!(UsageStore::new(dir.path()).load().unwrap(), usage);
        let loaded = ConfigStore::new(dir.path()).load().unwrap();
        assert_eq!(loaded.config, named("kept"));
    }

    #[test]
    fn a_removed_theme_is_not_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThemeStore::new(dir.path());
        let kind = ThemeKind::Text { sentences: vec![] };
        let mut kept = store.create("Kept", kind.clone()).unwrap();
        let mut gone = store.create("Gone", kind).unwrap();
        let folder = store.folder(&gone.id).unwrap();
        let (sender, failures) = mpsc::channel();
        let saver = Saver::start(Stores::in_dir(dir.path()), move |error| {
            sender.send(error).unwrap();
        });

        kept.name = "Renamed".to_owned();
        gone.name = "Renamed too".to_owned();
        saver.save_theme(kept.clone());
        saver.save_theme(gone.clone());
        let removed = folder.clone();
        saver.remove_theme(gone.id.clone(), move || {
            std::fs::remove_dir_all(removed).is_ok()
        });
        drop(saver);

        assert_eq!(store.load().unwrap().themes(), [kept]);
        assert!(!folder.exists());
        assert_eq!(failures.try_iter().count(), 0);
    }

    /// A saver on a folder that a file is in the way of, after its first
    /// failure.
    fn blocked(dir: &std::path::Path, retry_delay: Duration) -> Saver {
        std::fs::write(dir, b"").unwrap();
        let (sender, failures) = mpsc::channel();
        let saver = Saver::start_retrying(Stores::in_dir(dir), retry_delay, move |error| {
            sender.send(error).unwrap();
        });
        saver.save(named("kept"));
        failures.recv_timeout(Duration::from_secs(5)).unwrap();
        saver
    }

    #[test]
    fn a_failed_save_is_tried_again_when_the_saver_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("data");
        let saver = blocked(&folder, Duration::from_secs(3600));

        std::fs::remove_file(&folder).unwrap();
        drop(saver);

        let loaded = ConfigStore::new(&folder).load().unwrap();
        assert_eq!(loaded.config, named("kept"));
    }

    #[test]
    fn a_failed_save_is_tried_again_while_the_app_runs() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("data");
        let _saver = blocked(&folder, Duration::from_millis(50));

        std::fs::remove_file(&folder).unwrap();

        let deadline = Instant::now() + Duration::from_secs(5);
        while !folder.join("config.json.bak").exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(20));
        }
        let loaded = ConfigStore::new(&folder).load().unwrap();
        assert_eq!(loaded.config, named("kept"));
    }
}
