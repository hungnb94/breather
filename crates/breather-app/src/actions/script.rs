//! Scripts and shortcuts, which run as processes of their own beside the app.

use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use breather_core::config::{RuleId, Timing};

use super::failure::Ended;
use super::report::Reporter;
use super::{Failure, SCRIPT_CHECKED};
use crate::system;

pub const LIMIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);
/// A process that a script left behind can keep its error output open.
const LAST_WORDS: Duration = Duration::from_millis(500);
const KEPT_ERROR_BYTES: usize = 2048;

unsafe extern "C" {
    // Takes plain numbers and only sends a signal, so any call is sound.
    safe fn killpg(group: i32, signal: i32) -> i32;
}
const SIGKILL: i32 = 9;

pub fn script(path: &str) -> Result<Command, Failure> {
    let path = Path::new(path);
    let shown = path.display().to_string();
    let Ok(metadata) = path.metadata() else {
        return Err(Failure::FileMissing(shown));
    };
    if !metadata.is_file() {
        return Err(Failure::NotExecutable(shown));
    }
    let mode = metadata.permissions().mode();
    let extension = path.extension().and_then(|extension| extension.to_str());
    let interpreter = match extension.map(str::to_ascii_lowercase).as_deref() {
        Some("scpt" | "applescript") => Some("/usr/bin/osascript"),
        Some("sh") if mode & 0o111 == 0 => Some("/bin/sh"),
        _ if mode & 0o111 != 0 => None,
        _ => return Err(Failure::NotExecutable(shown)),
    };
    Ok(match interpreter {
        Some(interpreter) => {
            let mut command = Command::new(interpreter);
            command.arg(path);
            command
        }
        None => Command::new(path),
    })
}

pub fn shortcut(name: &str) -> Result<Command, Failure> {
    // A leading dash would be read as an option.
    if name.trim().is_empty() || name.starts_with('-') {
        return Err(Failure::NoShortcut);
    }
    let mut command = Command::new("/usr/bin/shortcuts");
    command.args(["run", name]);
    Ok(command)
}

fn event(timing: Timing) -> &'static str {
    match timing {
        Timing::BeforeStart { .. } => "before_start",
        Timing::Start => "start",
        Timing::End => "end",
        Timing::Postponed => "postponed",
        Timing::Skipped => "skipped",
    }
}

/// What the script of a rule said to one of its runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptAnswer {
    pub rule: RuleId,
    pub check: u64,
    pub matched: bool,
}

/// The answers of rule scripts, which come from their threads.
pub struct Answers {
    sender: Sender<ScriptAnswer>,
    receiver: Receiver<ScriptAnswer>,
}

impl Default for Answers {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self { sender, receiver }
    }
}

impl Answers {
    /// Takes whether the run matched, and announces it on the main thread.
    pub fn answer_to(&self, rule: RuleId, check: u64) -> impl FnOnce(bool) + Send + 'static {
        let sender = self.sender.clone();
        move |matched| {
            let answer = ScriptAnswer {
                rule,
                check,
                matched,
            };
            // Nobody listens any more once the app is quitting.
            if sender.send(answer).is_ok() {
                system::post_on_main(SCRIPT_CHECKED);
            }
        }
    }

    pub fn take(&self) -> impl Iterator<Item = ScriptAnswer> + '_ {
        self.receiver.try_iter()
    }
}

/// The process groups that still run.
#[derive(Clone, Default)]
pub struct Processes(Arc<Mutex<Vec<i32>>>);

impl Processes {
    /// Starts `command` and returns at once. The break's name and the event
    /// reach it as variables, never as part of a command line. It is stopped
    /// after `limit`.
    pub fn start(
        &self,
        mut command: Command,
        break_name: &str,
        timing: Timing,
        limit: Duration,
        reporter: Reporter,
    ) -> Result<(), Failure> {
        command
            .env("BREATHER_BREAK", break_name)
            .env("BREATHER_EVENT", event(timing))
            .stderr(Stdio::piped());
        let child = self
            .spawn(&mut command)
            .map_err(|error| Failure::NotStarted(error.to_string()))?;
        let processes = self.clone();
        thread::spawn(move || {
            if let Err(failure) = wait(child, limit, &processes) {
                reporter.fail(failure);
            }
        });
        Ok(())
    }

    /// Runs the script of a rule and hands `answer` whether it exited with 0
    /// within `limit`. One script answers for every break, so it gets no name.
    /// An error says why it could not be started; `answer` then gets `false`.
    pub fn check(
        &self,
        mut command: Command,
        limit: Duration,
        answer: impl FnOnce(bool) + Send + 'static,
    ) -> Result<(), Failure> {
        command
            .env("BREATHER_EVENT", "rule")
            .env_remove("BREATHER_BREAK")
            .stderr(Stdio::null());
        let mut child = match self.spawn(&mut command) {
            Ok(child) => child,
            Err(error) => {
                answer(false);
                return Err(Failure::NotStarted(error.to_string()));
            }
        };
        let processes = self.clone();
        thread::spawn(move || {
            let status = finished(&mut child, limit, &processes);
            answer(status.is_ok_and(|status| status.success()));
        });
        Ok(())
    }

    /// Starts `command` in a group of its own, so that what it starts can be
    /// stopped with it.
    fn spawn(&self, command: &mut Command) -> io::Result<Child> {
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()?;
        self.lock().push(group_of(&child));
        Ok(child)
    }

    pub fn stop_all(&self) {
        for group in self.lock().drain(..) {
            killpg(group, SIGKILL);
        }
    }

    /// The exit status once `child` has ended. Its group is forgotten under
    /// the same lock, as the number of a reaped process can be given anew.
    fn reap(&self, child: &mut Child) -> io::Result<Option<ExitStatus>> {
        let mut running = self.lock();
        let status = child.try_wait()?;
        if status.is_some() {
            running.retain(|&group| group != group_of(child));
        }
        Ok(status)
    }

    fn lock(&self) -> MutexGuard<'_, Vec<i32>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn group_of(child: &Child) -> i32 {
    child.id().cast_signed()
}

fn wait(mut child: Child, limit: Duration, processes: &Processes) -> Result<(), Failure> {
    let (said, last_words) = mpsc::channel();
    if let Some(mut errors) = child.stderr.take() {
        thread::spawn(move || {
            let mut kept = Vec::new();
            let mut chunk = [0; 512];
            while let Ok(read @ 1..) = errors.read(&mut chunk) {
                kept.extend_from_slice(&chunk[..read]);
                let excess = kept.len().saturating_sub(KEPT_ERROR_BYTES);
                kept.drain(..excess);
            }
            // The waiter may have given up on a pipe left open.
            let _ = said.send(kept);
        });
    }
    let status = finished(&mut child, limit, processes)?;
    if status.success() {
        return Ok(());
    }
    let errors = last_words.recv_timeout(LAST_WORDS).unwrap_or_default();
    let errors = String::from_utf8_lossy(&errors);
    let detail = errors.lines().rev().find(|line| !line.trim().is_empty());
    Err(Failure::Exit {
        ended: ended(status),
        detail: detail.unwrap_or_default().to_owned(),
    })
}

/// The status `child` ends with. It is stopped, with what it started, once
/// `limit` is over.
fn finished(
    child: &mut Child,
    limit: Duration,
    processes: &Processes,
) -> Result<ExitStatus, Failure> {
    let started = Instant::now();
    loop {
        match processes.reap(child) {
            Ok(Some(status)) => return Ok(status),
            Ok(None) if started.elapsed() < limit => thread::sleep(POLL),
            Ok(None) => {
                killpg(group_of(child), SIGKILL);
                // Reaps the process; it was told to die.
                let _ = child.wait();
                processes.lock().retain(|&group| group != group_of(child));
                return Err(Failure::TimedOut);
            }
            Err(error) => return Err(Failure::NotStarted(error.to_string())),
        }
    }
}

fn ended(status: ExitStatus) -> Ended {
    // Without an exit code, a signal ended the process.
    status.code().map_or_else(
        || Ended::Signal(status.signal().unwrap_or_default()),
        Ended::Code,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::actions::report::Reports;
    use breather_core::config::{ActionId, BreakId};
    use std::fs;
    use std::path::PathBuf;

    fn written(dir: &Path, name: &str, body: &str, mode: u32) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path
    }

    /// Runs the script to its end and returns what it reported.
    fn ran(path: &Path, limit: Duration) -> Result<(), Failure> {
        let mut command = script(path.to_str().unwrap())?;
        let child = command.stderr(Stdio::piped()).process_group(0).spawn();
        wait(child.unwrap(), limit, &Processes::default())
    }

    fn first_report(reports: &Reports) -> Failure {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some((_, failure)) = reports.take().next() {
                return failure;
            }
            assert!(Instant::now() < deadline, "the script did not report");
            thread::sleep(POLL);
        }
    }

    #[test]
    fn stopping_all_ends_what_still_runs() {
        let dir = tempfile::tempdir().unwrap();
        let path = written(dir.path(), "slow.sh", "sleep 30 & sleep 30", 0o644);
        let reports = Reports::default();
        let reporter = reports.reporter((BreakId(1), ActionId(1)));
        let processes = Processes::default();
        let command = script(path.to_str().unwrap()).unwrap();
        processes
            .start(command, "a", Timing::Start, LIMIT, reporter)
            .unwrap();

        processes.stop_all();

        // The report comes only once the shell is gone.
        assert!(matches!(
            first_report(&reports),
            Failure::Exit {
                ended: Ended::Signal(SIGKILL),
                ..
            }
        ));
        assert!(processes.lock().is_empty());
    }

    #[test]
    fn a_script_gets_the_break_and_the_event_as_variables() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let body = format!(
            "printf '%s|%s' \"$BREATHER_BREAK\" \"$BREATHER_EVENT\" > '{}'; exit 3",
            out.display()
        );
        let path = written(dir.path(), "plain.sh", &body, 0o644);
        let reports = Reports::default();
        let reporter = reports.reporter((BreakId(1), ActionId(1)));

        let command = script(path.to_str().unwrap()).unwrap();
        Processes::default()
            .start(command, "$(rm) \"x\"", Timing::Skipped, LIMIT, reporter)
            .unwrap();

        let failure = first_report(&reports);
        assert_eq!(fs::read_to_string(out).unwrap(), "$(rm) \"x\"|skipped");
        assert!(matches!(
            failure,
            Failure::Exit {
                ended: Ended::Code(3),
                ..
            }
        ));
    }

    #[test]
    fn the_last_error_line_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let body = "#!/bin/sh\necho first >&2\necho 'not allowed' >&2\nexit 1\n";
        let path = written(dir.path(), "fails", body, 0o755);

        let failure = ran(&path, LIMIT).unwrap_err();

        assert!(matches!(failure, Failure::Exit { detail, .. } if detail == "not allowed"));
    }

    #[test]
    fn a_script_over_the_limit_is_stopped_with_what_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let path = written(dir.path(), "slow.sh", "sleep 30 & sleep 30", 0o644);
        let started = Instant::now();

        let stopped = ran(&path, Duration::from_millis(200));

        assert_eq!(stopped, Err(Failure::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_rule_script_matches_only_when_it_exits_with_0_in_time() {
        let dir = tempfile::tempdir().unwrap();
        for (body, limit, matched) in [
            ("test \"$BREATHER_EVENT\" = rule", LIMIT, true),
            ("exit 1", LIMIT, false),
            ("sleep 30", Duration::from_millis(200), false),
        ] {
            let path = written(dir.path(), "rule.sh", body, 0o644);
            let command = script(path.to_str().unwrap()).unwrap();
            let (answer, answered) = mpsc::channel();
            let processes = Processes::default();

            let started = processes.check(command, limit, move |matched| {
                answer.send(matched).unwrap();
            });
            assert_eq!(started, Ok(()));

            let answered = answered.recv_timeout(Duration::from_secs(10));
            assert_eq!(answered, Ok(matched), "{body}");
            assert!(processes.lock().is_empty());
        }
    }

    #[test]
    fn what_cannot_run_is_refused_before_it_starts() {
        let dir = tempfile::tempdir().unwrap();
        let plain = written(dir.path(), "notes.txt", "x", 0o644);
        let refused = |path: &Path| script(path.to_str().unwrap()).unwrap_err();

        let missing = dir.path().join("missing.sh");
        assert!(matches!(refused(&missing), Failure::FileMissing(_)));
        assert!(matches!(refused(&plain), Failure::NotExecutable(_)));
        assert!(matches!(refused(dir.path()), Failure::NotExecutable(_)));
        assert_eq!(shortcut("  ").unwrap_err(), Failure::NoShortcut);
        assert_eq!(shortcut("--help").unwrap_err(), Failure::NoShortcut);
        let named = shortcut("Đèn tắt").unwrap();
        assert_eq!(named.get_args().collect::<Vec<_>>(), ["run", "Đèn tắt"]);
    }
}
