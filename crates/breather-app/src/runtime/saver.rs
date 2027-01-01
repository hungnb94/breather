use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use breather_core::config::Config;
use breather_core::store::ConfigStore;

const SAVE_DELAY: Duration = Duration::from_millis(300);

/// Writes the configuration off the main thread. The first change opens a
/// 300 ms window and the newest version at its end is written; dropping the
/// saver writes what is pending at once.
pub struct Saver {
    sender: Option<Sender<Config>>,
    writer: Option<JoinHandle<()>>,
}

impl Saver {
    /// `on_failure` is called on the writer thread when saving stops working,
    /// once until it works again.
    pub fn start(store: ConfigStore, on_failure: impl Fn(String) + Send + 'static) -> Self {
        let (sender, changes) = mpsc::channel::<Config>();
        let writer = thread::spawn(move || {
            let mut failing = false;
            while let Ok(first) = changes.recv() {
                let latest = newest_within(&changes, first, SAVE_DELAY);
                let saved = store.save(&latest);
                if let Err(error) = &saved
                    && !failing
                {
                    on_failure(error.to_string());
                }
                failing = saved.is_err();
            }
        });
        Self {
            sender: Some(sender),
            writer: Some(writer),
        }
    }

    pub fn save(&self, config: Config) {
        let sent = self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(config).is_ok());
        if !sent {
            eprintln!("the configuration was not saved: the writer has stopped");
        }
    }
}

/// The newest change of the `window` that `first` opens. A dropped sender
/// closes it at once.
fn newest_within(changes: &Receiver<Config>, first: Config, window: Duration) -> Config {
    let deadline = Instant::now() + window;
    let mut latest = first;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match changes.recv_timeout(left) {
            Ok(newer) => latest = newer,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
        }
        if left.is_zero() {
            break;
        }
    }
    latest
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.sender = None;
        if let Some(writer) = self.writer.take()
            && writer.join().is_err()
        {
            eprintln!("the configuration writer failed");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use breather_core::config::BreakId;

    fn named(name: &str) -> Config {
        let mut config = Config::default();
        config.rename_break(BreakId(1), name);
        config
    }

    #[test]
    fn dropping_the_saver_writes_the_newest_change() {
        let dir = tempfile::tempdir().unwrap();
        let saver = Saver::start(ConfigStore::new(dir.path()), |_| {});

        saver.save(named("first"));
        saver.save(named("second"));
        drop(saver);

        let loaded = ConfigStore::new(dir.path()).load().unwrap();
        assert_eq!(loaded.config, named("second"));
    }

    #[test]
    fn a_change_is_written_without_waiting_for_quit() {
        let dir = tempfile::tempdir().unwrap();
        let saver = Saver::start(ConfigStore::new(dir.path()), |_| {});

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
        let saver = Saver::start(ConfigStore::new(&file), move |error| {
            sender.send(error).unwrap();
        });

        saver.save(named("lost"));
        drop(saver);

        assert_eq!(failures.try_iter().count(), 1);
    }
}
