//! The log on disk: `activity/<year-month>.jsonl`, one record a line, in the
//! month the record started in, and the time in apps by month in
//! `activity/apps-<year-month>.json`.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use jiff::civil::{Date, date};
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use super::Record;
use super::app_time::Spent;
use crate::config::AppRef;
use crate::store::StoreError;
use crate::store::atomic::{unused_path, write_atomically};

const FOLDER: &str = "activity";
const EXTENSION: &str = "jsonl";
/// How many days of the log are kept.
const KEPT_DAYS: i32 = 365;

const APPS_PREFIX: &str = "apps-";
const APPS_EXTENSION: &str = "json";
/// Marks the name of a damaged app time file that was set aside.
const SET_ASIDE: &str = ".corrupt-";

#[derive(Debug, Serialize, Deserialize)]
struct AppTotal {
    name: String,
    secs: u32,
}

/// The totals of one month, by day and bundle id.
type Month = BTreeMap<Date, BTreeMap<String, AppTotal>>;

#[derive(Debug, Clone)]
pub struct ActivityStore {
    dir: PathBuf,
}

impl ActivityStore {
    pub fn new(data_dir: impl AsRef<Path>) -> Self {
        Self {
            dir: data_dir.as_ref().join(FOLDER),
        }
    }

    /// Appends `records` to the files of their months and takes those that
    /// are written out of the list, so that a failure leaves the others to be
    /// tried again.
    pub fn append(&self, records: &mut Vec<Record>) -> Result<(), StoreError> {
        while let Some(first) = records.first() {
            let month = month_of(first.start.date());
            let mut lines = Vec::new();
            for record in records.iter().filter(|r| month_of(r.start.date()) == month) {
                push_line(&mut lines, record)?;
            }
            fs::create_dir_all(&self.dir).map_err(failed(&self.dir))?;
            let path = self.path_of(month);
            append_lines(&path, &lines).map_err(failed(&path))?;
            records.retain(|r| month_of(r.start.date()) != month);
        }
        Ok(())
    }

    /// All records, newest first. A line that cannot be read is passed over.
    pub fn load(&self) -> Result<Vec<Record>, StoreError> {
        let mut records = Vec::new();
        for (_, path) in self.months()? {
            read_into(&path, &mut records)?;
        }
        // Of two records of one moment the later written comes first.
        records.reverse();
        records.sort_by_key(|record| std::cmp::Reverse(record.start_utc()));
        Ok(records)
    }

    /// Removes the records that are more than 365 days older than `today`.
    pub fn prune(&self, today: Date) -> Result<(), StoreError> {
        let oldest_kept = today.saturating_sub(KEPT_DAYS.days());
        let boundary = month_of(oldest_kept);
        for (month, path) in self.months()? {
            if month < boundary {
                remove(&path)?;
            } else if month == boundary {
                let mut records = Vec::new();
                read_into(&path, &mut records)?;
                let before = records.len();
                records.retain(|record| record.start.date() >= oldest_kept);
                if records.len() < before {
                    rewrite(&path, &records)?;
                }
            }
        }
        for (month, path) in self.app_months()? {
            if month < boundary {
                remove(&path)?;
            } else if month == boundary {
                let mut totals = self.read_apps(&path)?;
                let before = totals.len();
                totals.retain(|&day, _| day >= oldest_kept);
                if totals.len() < before {
                    write_apps(&path, &totals)?;
                }
            }
        }
        // What it holds cannot be told apart by day, so all of it goes as
        // soon as a part may be too old.
        for (month, path) in self.set_aside_months()? {
            if month <= boundary {
                remove(&path)?;
            }
        }
        Ok(())
    }

    /// Adds `spent` to the totals and takes what is written out of the list.
    pub fn add_app_time(&self, spent: &mut Vec<Spent>) -> Result<(), StoreError> {
        while let Some(first) = spent.first() {
            let month = month_of(first.day);
            fs::create_dir_all(&self.dir).map_err(failed(&self.dir))?;
            let path = self.apps_path_of(month);
            let mut totals = self.read_apps(&path)?;
            for one in spent.iter().filter(|one| month_of(one.day) == month) {
                let day = totals.entry(one.day).or_default();
                let total = day.entry(one.app.bundle_id.clone()).or_insert(AppTotal {
                    name: String::new(),
                    secs: 0,
                });
                total.name.clone_from(&one.app.name);
                total.secs = total.secs.saturating_add(one.secs);
            }
            write_apps(&path, &totals)?;
            spent.retain(|one| month_of(one.day) != month);
        }
        Ok(())
    }

    /// The time in each app on each day.
    pub fn load_app_time(&self) -> Result<Vec<Spent>, StoreError> {
        let mut spent = Vec::new();
        for (_, path) in self.app_months()? {
            for (day, apps) in self.read_apps(&path)? {
                spent.extend(apps.into_iter().map(|(bundle_id, total)| Spent {
                    day,
                    app: AppRef {
                        bundle_id,
                        name: total.name,
                    },
                    secs: total.secs,
                }));
            }
        }
        Ok(spent)
    }

    /// The totals in the file at `path`. A damaged file is renamed, and
    /// counting starts over.
    fn read_apps(&self, path: &Path) -> Result<Month, StoreError> {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(missing) if missing.kind() == io::ErrorKind::NotFound => {
                return Ok(Month::new());
            }
            Err(error) => return Err(failed(path)(error)),
        };
        if let Ok(month) = serde_json::from_slice(&bytes) {
            return Ok(month);
        }
        let name = path.file_stem().and_then(|stem| stem.to_str());
        let stem = format!(
            "{}{SET_ASIDE}{}",
            name.unwrap_or_default(),
            Timestamp::now().as_second()
        );
        fs::rename(path, unused_path(&self.dir, &stem)).map_err(failed(path))?;
        Ok(Month::new())
    }

    pub fn clear(&self) -> Result<(), StoreError> {
        match fs::remove_dir_all(&self.dir) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(failed(&self.dir)(error)),
            _ => Ok(()),
        }
    }

    fn apps_path_of(&self, month: Date) -> PathBuf {
        let (year, month) = (month.year(), month.month());
        let name = format!("{APPS_PREFIX}{year:04}-{month:02}.{APPS_EXTENSION}");
        self.dir.join(name)
    }

    fn path_of(&self, month: Date) -> PathBuf {
        let name = format!("{:04}-{:02}.{EXTENSION}", month.year(), month.month());
        self.dir.join(name)
    }

    fn months(&self) -> Result<Vec<(Date, PathBuf)>, StoreError> {
        self.files(|name| month_named(name, EXTENSION))
    }

    fn app_months(&self) -> Result<Vec<(Date, PathBuf)>, StoreError> {
        self.files(|name| month_named(name.strip_prefix(APPS_PREFIX)?, APPS_EXTENSION))
    }

    fn set_aside_months(&self) -> Result<Vec<(Date, PathBuf)>, StoreError> {
        self.files(set_aside_month)
    }

    /// The files whose names say a month, oldest first.
    fn files(
        &self,
        month_of_name: impl Fn(&str) -> Option<Date>,
    ) -> Result<Vec<(Date, PathBuf)>, StoreError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(missing) if missing.kind() == io::ErrorKind::NotFound => {
                return Ok(Vec::new());
            }
            Err(error) => return Err(failed(&self.dir)(error)),
        };
        let mut months = Vec::new();
        for entry in entries {
            let path = entry.map_err(failed(&self.dir))?.path();
            let month = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(&month_of_name);
            if let Some(month) = month {
                months.push((month, path));
            }
        }
        months.sort();
        Ok(months)
    }
}

fn failed(path: &Path) -> impl FnOnce(io::Error) -> StoreError {
    let path = path.to_owned();
    move |source| StoreError::Io { path, source }
}

fn remove(path: &Path) -> Result<(), StoreError> {
    fs::remove_file(path).map_err(failed(path))
}

/// The first day of the month of `day`.
fn month_of(day: Date) -> Date {
    day.first_of_month()
}

/// `text` when it is `length` digits.
fn digits(text: &str, length: usize) -> Option<&str> {
    (text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit())).then_some(text)
}

fn write_apps(path: &Path, month: &Month) -> Result<(), StoreError> {
    let bytes = serde_json::to_vec(month).map_err(StoreError::Encode)?;
    write_atomically(path, &bytes)
}

/// The month of a file named `2027-01` with `extension`.
fn month_named(name: &str, extension: &str) -> Option<Date> {
    month_of_stem(name.strip_suffix(extension)?.strip_suffix('.')?)
}

/// The month of an app time file that was set aside.
fn set_aside_month(name: &str) -> Option<Date> {
    let stem = name
        .strip_prefix(APPS_PREFIX)?
        .strip_suffix(APPS_EXTENSION)?;
    month_of_stem(stem.split_once(SET_ASIDE)?.0)
}

fn month_of_stem(stem: &str) -> Option<Date> {
    let (year, month) = stem.split_once('-')?;
    let year = digits(year, 4)?.parse().ok()?;
    let month = digits(month, 2)?.parse().ok()?;
    (1..=12).contains(&month).then(|| date(year, month, 1))
}

fn push_line(lines: &mut Vec<u8>, record: &Record) -> Result<(), StoreError> {
    serde_json::to_writer(&mut *lines, record).map_err(StoreError::Encode)?;
    lines.push(b'\n');
    Ok(())
}

/// Appends on a line of its own, also after a line that was cut off.
fn append_lines(path: &Path, lines: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    all_or_nothing(&mut file, |file| {
        if ends_mid_line(file)? {
            file.write_all(b"\n")?;
        }
        file.write_all(lines)?;
        file.sync_data()
    })
}

/// Cuts `file` back to its length when `write` fails, so that a second try
/// does not write a line twice.
fn all_or_nothing(
    file: &mut File,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let length = file.metadata()?.len();
    write(file).inspect_err(|_| {
        if let Err(error) = file.set_len(length) {
            eprintln!("a half written log was not cut back: {error}");
        }
    })
}

fn ends_mid_line(file: &mut File) -> io::Result<bool> {
    if file.metadata()?.len() == 0 {
        return Ok(false);
    }
    let mut last = [0];
    file.seek(SeekFrom::End(-1))?;
    file.read_exact(&mut last)?;
    Ok(last != *b"\n")
}

fn read_into(path: &Path, records: &mut Vec<Record>) -> Result<(), StoreError> {
    let bytes = fs::read(path).map_err(failed(path))?;
    records.extend(
        bytes
            .split(|&byte| byte == b'\n')
            .filter_map(|line| serde_json::from_slice::<Record>(line).ok()),
    );
    Ok(())
}

fn rewrite(path: &Path, records: &[Record]) -> Result<(), StoreError> {
    if records.is_empty() {
        return remove(path);
    }
    let mut lines = Vec::new();
    for record in records {
        push_line(&mut lines, record)?;
    }
    write_atomically(path, &lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Outcome;

    fn record(name: &str, start: &str) -> Record {
        Record {
            name: name.to_owned(),
            start: start.parse().unwrap(),
            offset_secs: 7 * 3600,
            secs: 20,
            outcome: Outcome::Completed,
        }
    }

    fn names(store: &ActivityStore) -> Vec<String> {
        let records = store.load().unwrap();
        records.into_iter().map(|record| record.name).collect()
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut files: Vec<_> = fs::read_dir(dir.join(FOLDER))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        files.sort();
        files
    }

    #[test]
    fn records_are_kept_by_month_and_read_back_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        assert_eq!(names(&store), Vec::<String>::new());
        let mut written = vec![
            record("new year", "2027-01-01T00:00:10"),
            record("old year", "2026-12-31T23:59:50"),
        ];

        store.append(&mut written).unwrap();
        store
            .append(&mut vec![record("later", "2027-01-02T09:00:00")])
            .unwrap();

        assert!(written.is_empty());
        assert_eq!(files(dir.path()), ["2026-12.jsonl", "2027-01.jsonl"]);
        assert_eq!(names(&store), ["later", "new year", "old year"]);
        assert_eq!(
            store.load().unwrap()[1],
            record("new year", "2027-01-01T00:00:10")
        );
    }

    #[test]
    fn records_of_two_zones_are_ordered_by_when_they_happened() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        let mut west = record("after the flight", "2027-01-02T08:00:00");
        west.offset_secs = -8 * 3600;
        let east = record("before it", "2027-01-02T20:00:00");

        store.append(&mut vec![west, east]).unwrap();

        assert_eq!(names(&store), ["after the flight", "before it"]);
    }

    #[test]
    fn a_damaged_line_loses_that_line_only() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        store
            .append(&mut vec![record("first", "2027-01-01T09:00:00")])
            .unwrap();
        let path = dir.path().join(FOLDER).join("2027-01.jsonl");
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();
        // Bytes that are no text, and a line cut off in the middle.
        file.write_all(b"\xff\xfe\n{\"name\":\"cu").unwrap();

        store
            .append(&mut vec![record("second", "2027-01-01T10:00:00")])
            .unwrap();

        assert_eq!(names(&store), ["second", "first"]);
    }

    #[test]
    fn records_older_than_365_days_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        let mut written = vec![
            record("month gone", "2025-12-31T09:00:00"),
            record("day gone", "2026-01-01T23:59:59"),
            record("oldest kept", "2026-01-02T00:00:00"),
            record("today", "2027-01-02T09:00:00"),
        ];
        store.append(&mut written).unwrap();

        store.prune(date(2027, 1, 2)).unwrap();

        assert_eq!(names(&store), ["today", "oldest kept"]);
        assert_eq!(files(dir.path()), ["2026-01.jsonl", "2027-01.jsonl"]);
    }

    fn spent(day: &str, secs: u32) -> Spent {
        Spent {
            day: day.parse().unwrap(),
            app: AppRef {
                bundle_id: "com.example.a".to_owned(),
                name: "A".to_owned(),
            },
            secs,
        }
    }

    #[test]
    fn app_time_adds_up_and_old_days_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        let mut first = vec![spent("2026-01-01", 5), spent("2027-01-02", 10)];

        store.add_app_time(&mut first).unwrap();
        store
            .add_app_time(&mut vec![spent("2027-01-02", 7), spent("2026-01-02", 3)])
            .unwrap();
        assert!(first.is_empty());
        store.prune(date(2027, 1, 2)).unwrap();

        assert_eq!(
            store.load_app_time().unwrap(),
            [spent("2026-01-02", 3), spent("2027-01-02", 17)]
        );
        assert_eq!(names(&store), Vec::<String>::new());
        store.clear().unwrap();
        assert_eq!(store.load_app_time().unwrap(), []);
    }

    #[test]
    fn a_damaged_app_time_file_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        fs::create_dir(dir.path().join(FOLDER)).unwrap();
        fs::write(dir.path().join(FOLDER).join("apps-2027-01.json"), b"{").unwrap();

        store
            .add_app_time(&mut vec![spent("2027-01-02", 7)])
            .unwrap();

        assert_eq!(store.load_app_time().unwrap(), [spent("2027-01-02", 7)]);
        let files = files(dir.path());
        assert_eq!(files.len(), 2);
        assert!(files[0].starts_with("apps-2027-01.corrupt-"), "{files:?}");
    }

    #[test]
    fn old_set_aside_files_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        let folder = dir.path().join(FOLDER);
        fs::create_dir(&folder).unwrap();
        for name in [
            "apps-2025-12.corrupt-1.json",
            "apps-2025-12.corrupt-1-1.json",
            "apps-2026-01.corrupt-2.json",
            "apps-2026-02.corrupt-3.json",
        ] {
            fs::write(folder.join(name), b"{").unwrap();
        }

        store.prune(date(2027, 1, 2)).unwrap();

        assert_eq!(files(dir.path()), ["apps-2026-02.corrupt-3.json"]);
    }

    #[test]
    fn clearing_leaves_no_log() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        store.clear().unwrap();
        store
            .append(&mut vec![record("one", "2027-01-01T09:00:00")])
            .unwrap();

        store.clear().unwrap();

        assert_eq!(names(&store), Vec::<String>::new());
    }

    #[test]
    fn a_write_that_fails_half_way_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log");
        fs::write(&path, b"kept\n").unwrap();
        let mut file = OpenOptions::new().append(true).open(&path).unwrap();

        let written = all_or_nothing(&mut file, |file| {
            file.write_all(b"half")?;
            Err(io::Error::other("disk full"))
        });

        assert!(written.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"kept\n");
    }

    #[test]
    fn a_failed_append_keeps_the_records() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("taken");
        fs::write(&file, b"").unwrap();
        let store = ActivityStore::new(&file);
        let mut waiting = vec![record("one", "2027-01-01T09:00:00")];

        assert!(store.append(&mut waiting).is_err());
        assert_eq!(waiting.len(), 1);
    }

    /// Run with `cargo test --release -p breather-core -- --ignored
    /// --nocapture reading_20_000`.
    #[test]
    #[ignore = "a timing, to be run in release mode"]
    fn reading_20_000_records_takes_under_500_ms() {
        let dir = tempfile::tempdir().unwrap();
        let store = ActivityStore::new(dir.path());
        let mut written: Vec<_> = (0..20_000)
            .map(|index| {
                let (month, day) = (index % 12 + 1, index % 28 + 1);
                record("Micro", &format!("2026-{month:02}-{day:02}T09:00:00"))
            })
            .collect();
        store.append(&mut written).unwrap();

        let started = std::time::Instant::now();
        let records = store.load().unwrap();
        let took = started.elapsed();

        assert_eq!(records.len(), 20_000);
        println!("read 20 000 records in {took:?}");
        assert!(took < std::time::Duration::from_millis(500), "{took:?}");
    }
}
