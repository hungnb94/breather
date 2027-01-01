//! The log while the app runs: reading, exporting, clearing and pruning it.

use std::path::PathBuf;

use breather_core::activity::write_csv;
use breather_core::i18n::Key;

use super::{Logged, Runtime};
use crate::notice::Notice;
use crate::system::{self, clock};

pub(super) const LOG_READ: &str = "io.github.hungnb94.breather.logRead";

/// What is logged, or why it cannot be read.
pub type ReadLog = Result<Logged, String>;

pub(super) enum FromLog {
    Read(ReadLog),
    /// Why the log could not be exported.
    NotExported(String),
}

impl Runtime {
    pub(super) fn take_log_answers(&self) {
        let answers: Vec<_> = self.logs.1.try_iter().collect();
        for answer in answers {
            match answer {
                FromLog::Read(log) => {
                    let settings = self.settings.borrow().clone();
                    if let Some(settings) = settings {
                        settings.log_read(log);
                    }
                }
                FromLog::NotExported(error) => {
                    self.show_notice(&Notice {
                        title: self.language.get().text(Key::NotExportedTitle).to_owned(),
                        detail: error,
                    });
                }
            }
        }
    }

    /// Writes the log as a CSV file at `path`, on the writer thread.
    pub fn export_log(&self, path: PathBuf) {
        let sender = self.logs.0.clone();
        let language = self.language.get();
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.read_log(move |log| {
                let written = log.and_then(|log| {
                    write_csv(&path, &log.records, language).map_err(|error| error.to_string())
                });
                if let Err(error) = written
                    && sender.send(FromLog::NotExported(error)).is_ok()
                {
                    system::post_on_main(LOG_READ);
                }
            });
        }
    }

    /// Has the log read, which Settings hears of once it is.
    pub fn read_log(&self) {
        self.save_app_time();
        let sender = self.logs.0.clone();
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.read_log(move |log| {
                if sender.send(FromLog::Read(log)).is_ok() {
                    system::post_on_main(LOG_READ);
                }
            });
        }
    }

    pub fn clear_log(&self) {
        if let Some(timer) = self.app_timer.borrow_mut().as_mut() {
            timer.meter.discard();
        }
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.clear_log();
        }
    }

    /// Drops the old records at the start of the app and on each new day.
    pub(super) fn prune_daily(&self) {
        let today = clock::now().date();
        if self.pruned_on.replace(Some(today)) != Some(today)
            && let Some(saver) = self.saver.borrow().as_ref()
        {
            saver.prune_log(today);
        }
    }
}
