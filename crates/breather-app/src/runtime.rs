mod queue;
mod saver;
mod themes;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use breather_core::activity::app_time::Meter;
use breather_core::activity::write_csv;
use breather_core::config::{
    Action as BreakAction, ActionKind, BreakConfig, Condition, Config, General, Hotkey,
    HotkeyAction, RuleId,
};
use breather_core::engine::{ActionRun, Effect, Engine, Event};
use breather_core::i18n::{Key, Language};
use breather_core::theme::library::Library;
use breather_core::url::{self, Request};
use jiff::civil::Date;
use jiff::{SignedDuration, ZonedDateTime};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSNotificationCenter, NSNotificationName, NSTimer, ns_string};

use crate::actions::{ActionKey, Actions, FAILED_LATER, Failure, SCRIPT_CHECKED};
use crate::menu_bar::{Action, MenuBar};
use crate::notice::Notice;
use crate::overlay::{Overlays, STAGE_LOADED};
use crate::settings::Settings;
use crate::system::calendar::{self, CALENDAR_READ};
use crate::system::clock::{self, Mark};
use crate::system::conditions::Conditions;
use crate::system::hotkeys::GlobalHotkeys;
use crate::system::presence::Observer;
use crate::system::presence::{self, Signal, on_main_queue};
use crate::system::timer::{self, Repeat};
use crate::system::{self, front_app, idle, login_item, screens};
use queue::EventQueue;
use saver::Saver;
pub use saver::{Logged, Stores};
use themes::{THEME_COPIED, THEME_REMOVED, Themes};

// A smaller step is the wall clock being kept in sync.
const CLOCK_JUMP: Duration = Duration::from_secs(2);
const LONGEST_TOLERANCE: Duration = Duration::from_millis(1500);
// A floor, so that a due time that cannot be resolved does not spin the CPU.
const SHORTEST_TIMER: Duration = Duration::from_millis(50);

const SAVE_FAILED: &str = "io.github.hungnb94.breather.saveFailed";
const LOG_READ: &str = "io.github.hungnb94.breather.logRead";

/// What is logged, or why it cannot be read.
pub type ReadLog = Result<Logged, String>;

/// The count of the time in apps, while it is switched on.
struct AppTimer {
    meter: Meter,
    _front: Observer,
}

/// How long a timer waits at most while app time is counted and nothing else
/// is due.
const LONGEST_UNCOUNTED: Duration = Duration::from_secs(15);

enum FromLog {
    Read(ReadLog),
    /// Why the log could not be exported.
    NotExported(String),
}

/// Posting from the writer would wait for the main thread, which waits for the
/// writer when the app quits.
fn announce_save_failure() {
    system::post_on_main(SAVE_FAILED);
}

/// Feeds the engine with events and carries out the effects it returns.
pub struct Runtime {
    engine: RefCell<Engine>,
    queue: EventQueue<Event>,
    timer: RefCell<Option<Retained<NSTimer>>>,
    saver: RefCell<Option<Saver>>,
    themes: Themes,
    web_rules: PathBuf,
    save_failures: Receiver<String>,
    /// What the writer says about the log.
    logs: (Sender<FromLog>, Receiver<FromLog>),
    menu_bar: RefCell<Option<MenuBar>>,
    language: Cell<Language>,
    overlays: RefCell<Option<Overlays>>,
    /// Built when first shown.
    settings: RefCell<Option<Rc<Settings>>>,
    /// The clocks at the last change of the wall clock that was handled.
    clock_mark: Cell<Mark>,
    away_mark: Cell<Option<Mark>>,
    /// The day on which the log was last rid of old records.
    pruned_on: Cell<Option<Date>>,
    app_timer: RefCell<Option<AppTimer>>,
    actions: Actions,
    hotkeys: OnceCell<GlobalHotkeys>,
    /// The configured shortcuts that could not be taken.
    refused_hotkeys: RefCell<Vec<HotkeyAction>>,
    /// Set once the system is watched.
    conditions: RefCell<Option<Conditions>>,
}

impl Runtime {
    /// Writes the configuration once, which creates it on a first run and
    /// replaces a file that was recovered.
    pub fn new(engine: Engine, stores: Stores, library: Library, language: Language) -> Rc<Self> {
        let (failed, save_failures) = mpsc::channel();
        let themes = Themes::new(stores.themes.clone(), library);
        let web_rules = stores.web_rules.clone();
        let saver = Saver::start(stores, move |error| {
            if failed.send(error).is_ok() {
                announce_save_failure();
            }
        });
        saver.save(engine.config().clone());
        Rc::new(Self {
            engine: RefCell::new(engine),
            queue: EventQueue::default(),
            timer: RefCell::default(),
            saver: RefCell::new(Some(saver)),
            themes,
            web_rules,
            save_failures,
            logs: mpsc::channel(),
            menu_bar: RefCell::default(),
            language: Cell::new(language),
            overlays: RefCell::default(),
            settings: RefCell::default(),
            clock_mark: Cell::new(Mark::now()),
            away_mark: Cell::new(None),
            pruned_on: Cell::new(None),
            app_timer: RefCell::default(),
            actions: Actions::default(),
            hotkeys: OnceCell::new(),
            refused_hotkeys: RefCell::default(),
            conditions: RefCell::default(),
        })
    }

    /// Follows sleep, wake, clock and screen changes, and what the rules ask
    /// about, from now on.
    pub fn watch_system(self: &Rc<Self>, mtm: MainThreadMarker) {
        let runtime = Rc::downgrade(self);
        let mut conditions = Conditions::new(mtm, move || {
            if let Some(runtime) = runtime.upgrade() {
                runtime.tick();
            }
        });
        conditions.watch(self.engine.borrow().config().needs());
        self.follow_app_time(mtm);
        self.conditions.replace(Some(conditions));
        let runtime = Rc::downgrade(self);
        presence::observe(mtm, move |signal| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.signal(signal);
            }
        });
        self.when_posted(mtm, ns_string!(SAVE_FAILED), |runtime| {
            runtime.report_save_failures();
        });
        self.when_posted(mtm, ns_string!(LOG_READ), |runtime| {
            runtime.take_log_answers();
        });
        self.when_posted(mtm, ns_string!(FAILED_LATER), |runtime| {
            runtime.actions.collect_reports();
            runtime.show_failures();
        });
        self.when_posted(mtm, ns_string!(STAGE_LOADED), |runtime| {
            if let Some(overlays) = runtime.overlays.borrow().as_ref() {
                overlays.show_loaded();
            }
        });
        self.when_posted(mtm, ns_string!(THEME_COPIED), |runtime| {
            runtime.take_copies();
        });
        self.when_posted(mtm, ns_string!(THEME_REMOVED), |runtime| {
            runtime.take_removals();
        });
        self.when_posted(mtm, ns_string!(SCRIPT_CHECKED), |runtime| {
            runtime.take_script_answers();
        });
        self.when_posted(mtm, ns_string!(CALENDAR_READ), |runtime| {
            runtime.tick();
            let settings = runtime.settings.borrow().clone();
            if let Some(settings) = settings {
                settings.calendar_changed();
            }
        });
        let runtime = Rc::downgrade(self);
        screens::observe_changes(mtm, move || {
            if let Some(runtime) = runtime.upgrade()
                && let Some(overlays) = runtime.overlays.borrow().as_ref()
            {
                overlays.refresh();
            }
        });
    }

    /// Runs `action` each time the app posts `name` to itself.
    fn when_posted(
        self: &Rc<Self>,
        mtm: MainThreadMarker,
        name: &NSNotificationName,
        action: impl Fn(&Rc<Self>) + 'static,
    ) {
        let runtime = Rc::downgrade(self);
        on_main_queue(
            mtm,
            &NSNotificationCenter::defaultCenter(),
            name,
            move || {
                if let Some(runtime) = runtime.upgrade() {
                    action(&runtime);
                }
            },
        );
    }

    /// Takes the global shortcuts of the configuration from now on.
    pub fn register_hotkeys(self: &Rc<Self>, mtm: MainThreadMarker) {
        let runtime = Rc::downgrade(self);
        let installed = GlobalHotkeys::install(mtm, move |action| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.press(action);
            }
        });
        match installed {
            Ok(hotkeys) => {
                // Only the first call installs; there is no second one.
                let _ = self.hotkeys.set(hotkeys);
                self.take_hotkeys();
            }
            Err(status) => eprintln!("global shortcuts are not available: error {status}"),
        }
    }

    fn take_hotkeys(&self) {
        let Some(hotkeys) = self.hotkeys.get() else {
            return;
        };
        let wanted = self.engine.borrow().config().general.hotkeys.clone();
        self.refused_hotkeys.replace(hotkeys.set(&wanted));
    }

    /// Lets the keys through while a shortcut is being recorded.
    pub fn suspend_hotkeys(&self) {
        if let Some(hotkeys) = self.hotkeys.get() {
            hotkeys.clear();
        }
    }

    pub fn resume_hotkeys(&self) {
        self.take_hotkeys();
    }

    /// Call while the shortcuts are suspended.
    pub fn hotkey_is_free(&self, hotkey: &Hotkey) -> bool {
        self.hotkeys
            .get()
            .is_none_or(|hotkeys| hotkeys.is_free(hotkey))
    }

    pub fn hotkey_refused(&self, action: HotkeyAction) -> bool {
        self.refused_hotkeys.borrow().contains(&action)
    }

    fn press(self: &Rc<Self>, action: HotkeyAction) {
        let command = self.engine.borrow().command_for(action);
        self.dispatch(Event::Command(command));
    }

    /// Does what a `breather://` URL asks; one that asks for nothing known is
    /// ignored.
    pub fn open_url(self: &Rc<Self>, url: &str) {
        let Some(request) = url::parse(url) else {
            return;
        };
        if request == Request::Settings {
            self.show_settings();
            return;
        }
        let command = self.engine.borrow().command_asked(&request);
        if let Some(command) = command {
            self.dispatch(Event::Command(command));
        }
    }

    fn signal(self: &Rc<Self>, signal: Signal) {
        let now = Mark::now();
        let event = match signal {
            Signal::Away => {
                self.end_preview();
                self.away_mark.set(self.away_mark.get().or(Some(now)));
                Event::Away
            }
            Signal::Woke => Event::Woke {
                slept: self
                    .away_mark
                    .take()
                    .map_or(Duration::ZERO, |since| since.slept(&now)),
            },
            Signal::ClockChanged => Event::ClockChanged {
                shift: self.clock_mark.replace(now).clock_shift(&now),
            },
        };
        // Events may have come in during a sleep, and a new time or zone moves
        // the window they are read in.
        if signal != Signal::Away
            && let Some(conditions) = self.conditions.borrow_mut().as_mut()
        {
            conditions.refresh_calendar();
        }
        match signal {
            Signal::Away => self.meter_app_time(|meter, at, idle| meter.set_away(at, idle, true)),
            Signal::Woke => self.meter_app_time(|meter, at, idle| meter.set_away(at, idle, false)),
            Signal::ClockChanged => self.meter_app_time(|meter, at, _| meter.skip_to(at)),
        }
        self.read_conditions();
        self.dispatch(event);
    }

    /// Starts or ends counting the time in apps, as the configuration says.
    fn follow_app_time(self: &Rc<Self>, mtm: MainThreadMarker) {
        let wanted = self.engine.borrow().config().general.activity.apps;
        let counting = self.app_timer.borrow().is_some();
        if wanted == counting {
            return;
        }
        if !wanted {
            self.save_app_time();
            self.app_timer.take();
            return;
        }
        let runtime = Rc::downgrade(self);
        let front = front_app::observe(mtm, move || {
            if let Some(runtime) = runtime.upgrade() {
                let app = front_app::current();
                runtime.meter_app_time(|meter, at, idle| meter.switch(at, idle, app));
            }
        });
        let meter = Meter::new(&clock::now(), front_app::current());
        self.app_timer.replace(Some(AppTimer {
            meter,
            _front: front,
        }));
    }

    /// Lets the meter take in a change, and saves what is due.
    fn meter_app_time(&self, change: impl FnOnce(&mut Meter, &ZonedDateTime, Duration)) {
        let mut timer = self.app_timer.borrow_mut();
        let Some(timer) = timer.as_mut() else {
            return;
        };
        let now = clock::now();
        change(&mut timer.meter, &now, idle::since_last_input());
        let due = timer.meter.take_due(&now);
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.add_app_time(due);
        }
    }

    /// Has all the time counted so far saved.
    fn save_app_time(&self) {
        let mut timer = self.app_timer.borrow_mut();
        let Some(timer) = timer.as_mut() else {
            return;
        };
        let now = clock::now();
        timer.meter.count(&now, idle::since_last_input());
        let spent = timer.meter.take(&now);
        if let Some(saver) = self.saver.borrow().as_ref() {
            saver.add_app_time(spent);
        }
    }

    /// Tells the engine what changed of the facts the rules ask about.
    fn read_conditions(self: &Rc<Self>) {
        let changes = self
            .conditions
            .borrow_mut()
            .as_mut()
            .and_then(Conditions::changes);
        if let Some(snapshot) = changes {
            self.dispatch(Event::Conditions(snapshot));
        }
    }

    fn take_log_answers(&self) {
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

    /// Shows the menu bar item; it fills on the next dispatch.
    pub fn show_menu_bar(self: &Rc<Self>, mtm: MainThreadMarker) {
        let menu_bar = MenuBar::new(Rc::downgrade(self), self.language.get(), mtm);
        self.menu_bar.replace(Some(menu_bar));
    }

    pub fn prepare_overlays(self: &Rc<Self>, mtm: MainThreadMarker) {
        let web_rules = self.web_rules.clone();
        let overlays = Overlays::new(Rc::downgrade(self), self.language.get(), web_rules, mtm);
        self.overlays.replace(Some(overlays));
    }

    pub fn run_action(self: &Rc<Self>, action: Action) {
        match action {
            Action::Engine(command) => self.dispatch(Event::Command(command)),
            Action::NewBreak => {
                let name = self.language.get().text(Key::NewBreakName);
                self.edit_config(|config| {
                    config.add_break(name);
                });
            }
            Action::Settings => self.show_settings(),
            Action::Quit => {
                if let Some(mtm) = MainThreadMarker::new() {
                    NSApplication::sharedApplication(mtm).terminate(None);
                }
            }
        }
    }

    pub fn show_settings(self: &Rc<Self>) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let existing = self.settings.borrow().clone();
        let settings = existing.unwrap_or_else(|| {
            let language = self.language.get();
            let settings = Rc::new(Settings::new(Rc::downgrade(self), language, mtm));
            self.settings.replace(Some(Rc::clone(&settings)));
            settings
        });
        settings.show();
    }

    /// A copy of the configuration the engine runs on.
    pub fn config(&self) -> Config {
        self.engine.borrow().config().clone()
    }

    pub fn apply_config(self: &Rc<Self>, config: Config) {
        let needed = self.engine.borrow().config().needs().calendar;
        let before = self.engine.borrow().config().general.clone();
        self.dispatch(Event::ConfigChanged(config));
        self.apply_general(&before);
        // The rules may ask about something new.
        self.tick();
        // Only a choice made just now asks, never the start of the app.
        if !needed && self.engine.borrow().config().needs().calendar {
            self.ask_for_calendar();
        }
    }

    pub fn ask_for_calendar(&self) {
        if let Some(conditions) = self.conditions.borrow_mut().as_mut() {
            conditions.ask_for_calendar();
        }
    }

    pub fn calendar_status(&self) -> calendar::Status {
        let conditions = self.conditions.borrow();
        calendar::Status {
            access: calendar::access(),
            calendars: conditions
                .as_ref()
                .map_or_else(Vec::new, |conditions| conditions.calendars().to_vec()),
        }
    }

    /// Why the script of a rule could not be run the last time.
    pub fn rule_failure(&self, id: RuleId) -> Option<Failure> {
        let engine = self.engine.borrow();
        let rule = engine.config().rule_by_id(id)?;
        match &rule.condition {
            Condition::Script { path } => self.actions.rule_failure(id, path),
            _ => None,
        }
    }

    /// Carries out the changes of the General page outside the break rules.
    fn apply_general(self: &Rc<Self>, before: &General) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let now = self.engine.borrow().config().general.clone();
        let settings = self.settings.borrow().clone();
        if before.activity.apps != now.activity.apps {
            self.follow_app_time(mtm);
        }
        if before.hotkeys != now.hotkeys {
            self.take_hotkeys();
        }
        if before.language != now.language {
            self.relocalize(now.language, mtm);
        }
        if before.hide_dock_icon != now.hide_dock_icon {
            let visible = settings.as_ref().filter(|settings| settings.is_visible());
            system::show_dock_icon(!now.hide_dock_icon, mtm);
            // Changing the policy can send the window to the back.
            if let Some(settings) = visible {
                settings.show();
            }
        }
        if let Some((previous, error)) = refused_login_item(before, &now, login_item::set_enabled) {
            let mut config = self.config();
            config.general.launch_at_login = previous;
            self.dispatch(Event::ConfigChanged(config));
            self.show_notice(&Notice::login_item_failed(&error, self.language.get()));
        }
    }

    /// Registers the login item again where the stored choice asks for it,
    /// which a newly installed build can lose. The choice is never changed.
    pub fn restore_login_item(&self) {
        if self.engine.borrow().config().general.launch_at_login
            && let Err(error) = login_item::set_enabled(true)
        {
            self.show_notice(&Notice::login_item_failed(&error, self.language.get()));
        }
    }

    fn relocalize(&self, choice: Option<Language>, mtm: MainThreadMarker) {
        let language = Language::resolve(choice, &system::preferred_languages());
        self.language.set(language);
        let app = NSApplication::sharedApplication(mtm);
        crate::install_main_menu(&app, language, mtm);
        if let Some(menu_bar) = self.menu_bar.borrow().as_ref() {
            menu_bar.set_language(language);
        }
        if let Some(overlays) = self.overlays.borrow().as_ref() {
            overlays.set_language(language);
        }
        let settings = self.settings.borrow().clone();
        if let Some(settings) = settings {
            settings.relocalize(language);
        }
    }

    /// Applies `change` to a fresh copy of the configuration, because the
    /// engine itself switches off a one-time break that has run.
    pub fn edit_config(self: &Rc<Self>, change: impl FnOnce(&mut Config)) {
        let mut config = self.config();
        change(&mut config);
        self.apply_config(config);
    }

    /// An event raised while effects run waits in the queue, so the engine is
    /// never entered twice.
    pub fn dispatch(self: &Rc<Self>, event: Event) {
        let ran = self.queue.run(event, |event| {
            // A timer can fire before macOS reports that the clock was set.
            if let Some(shift) = self.clock_jump() {
                self.handle(Event::ClockChanged { shift });
            }
            self.handle(event);
        });
        if ran {
            self.arm_timer();
        }
    }

    fn handle(&self, event: Event) {
        let effects = self.engine.borrow_mut().handle(&clock::now(), event);
        for effect in effects {
            self.perform(effect);
        }
    }

    fn clock_jump(&self) -> Option<SignedDuration> {
        let now = Mark::now();
        let shift = jump(self.clock_mark.get().clock_shift(&now))?;
        self.clock_mark.set(now);
        Some(shift)
    }

    /// Lets the engine catch up with the clock.
    pub fn tick(self: &Rc<Self>) {
        self.prune_daily();
        self.meter_app_time(|meter, at, idle| meter.count(at, idle));
        self.read_conditions();
        self.dispatch(Event::Tick {
            idle: idle::since_last_input(),
        });
    }

    /// Drops the old records at the start of the app and on each new day.
    fn prune_daily(&self) {
        let today = clock::now().date();
        if self.pruned_on.replace(Some(today)) != Some(today)
            && let Some(saver) = self.saver.borrow().as_ref()
        {
            saver.prune_log(today);
        }
    }

    /// Hands the engine what rule scripts said and lets it act at once.
    fn take_script_answers(self: &Rc<Self>) {
        let answers: Vec<_> = self.actions.script_answers().collect();
        if answers.is_empty() {
            return;
        }
        for answer in answers {
            self.dispatch(Event::ScriptAnswered {
                rule: answer.rule,
                check: answer.check,
                matched: answer.matched,
            });
        }
        self.tick();
    }

    /// Writes any pending change. Call before the process exits.
    pub fn shut_down(self: &Rc<Self>) {
        let settings = self.settings.borrow().clone();
        if let Some(settings) = settings {
            settings.flush();
        }
        if let Some(mtm) = MainThreadMarker::new() {
            self.actions.stop_sounds(mtm);
        }
        self.actions.stop_scripts();
        self.save_app_time();
        // The log gets the break that quitting cuts short.
        self.dispatch(Event::Quitting);
        drop(self.saver.take());
        self.report_save_failures();
    }

    pub fn show_notice(&self, notice: &Notice) {
        if let Some(mtm) = MainThreadMarker::new() {
            notice.tell(self.language.get(), mtm);
        }
    }

    fn report_save_failures(&self) {
        while let Ok(error) = self.save_failures.try_recv() {
            eprintln!("the configuration was not saved: {error}");
            self.show_notice(&Notice::not_saved(&error, self.language.get()));
        }
    }

    fn perform(&self, effect: Effect) {
        match effect {
            Effect::Save(config) => {
                self.actions.follow(&config);
                if let Some(conditions) = self.conditions.borrow_mut().as_mut() {
                    conditions.watch(config.needs());
                }
                if let Some(saver) = self.saver.borrow().as_ref() {
                    saver.save(config);
                }
                let settings = self.settings.borrow().clone();
                if let Some(settings) = settings {
                    settings.config_saved();
                }
            }
            Effect::SaveUsage(usage) => {
                if let Some(saver) = self.saver.borrow().as_ref() {
                    saver.save_usage(usage);
                }
            }
            Effect::Log(record) => {
                if let Some(saver) = self.saver.borrow().as_ref() {
                    saver.record(record);
                }
            }
            Effect::MenuChanged(view) => {
                if let Some(menu_bar) = self.menu_bar.borrow().as_ref() {
                    menu_bar.show(view);
                }
            }
            Effect::ShowBreak(view) => {
                self.meter_app_time(|meter, at, idle| meter.set_break(at, idle, true));
                if let Some(overlays) = self.overlays.borrow().as_ref() {
                    let scene = self.library().scene(&view.look, self.language.get());
                    overlays.open(view, scene);
                }
            }
            Effect::UpdateBreak(view) => {
                if let Some(overlays) = self.overlays.borrow().as_ref() {
                    overlays.update(view);
                }
            }
            Effect::EndBreak(_) => {
                self.meter_app_time(|meter, at, idle| meter.set_break(at, idle, false));
                if let Some(overlays) = self.overlays.borrow().as_ref() {
                    overlays.end();
                }
            }
            Effect::AskToStart(view) => {
                if let Some(overlays) = self.overlays.borrow().as_ref() {
                    overlays.ask(view);
                }
            }
            Effect::EndPrompt => {
                if let Some(overlays) = self.overlays.borrow().as_ref() {
                    overlays.end_question();
                }
            }
            Effect::RunAction(run) => self.run_break_action(&run),
            Effect::SilenceLoops(id) => self.actions.silence_loops(id),
            Effect::CheckScript { rule, check, path } => {
                self.actions.check_script(rule, check, &path);
                self.show_failures();
            }
        }
    }

    fn run_break_action(&self, run: &ActionRun) {
        if let Some(mtm) = MainThreadMarker::new() {
            self.actions.run(run, mtm);
        }
        self.show_failures();
    }

    /// Runs an action of `entry` now, as the Settings window asks. A sound
    /// plays once, as no break is there to end a loop.
    pub fn try_action(&self, entry: &BreakConfig, action: &BreakAction) {
        let mut action = action.clone();
        if let ActionKind::Sound { repeat, .. } = &mut action.kind {
            *repeat = false;
        }
        if matches!(action.kind, ActionKind::Notify { .. }) {
            self.actions.ask_to_notify();
        }
        self.run_break_action(&ActionRun {
            id: entry.id,
            break_name: entry.name.clone(),
            action,
        });
    }

    pub fn ask_to_notify(&self) {
        self.actions.ask_to_notify();
    }

    pub fn action_failure(&self, action: ActionKey) -> Option<Failure> {
        self.actions.failure(action)
    }

    fn show_failures(&self) {
        let settings = self.settings.borrow().clone();
        if let Some(settings) = settings {
            settings.show_failures();
        }
    }

    /// One timer, set for the moment the engine asks for.
    fn arm_timer(self: &Rc<Self>) {
        if let Some(previous) = self.timer.take() {
            previous.invalidate();
        }
        let uncounted = self.app_timer.borrow().is_some() && self.away_mark.get().is_none();
        let wakeup = self.engine.borrow().next_wakeup(&clock::now());
        let Some(wakeup) = wakeup.or(uncounted.then_some(LONGEST_UNCOUNTED)) else {
            return;
        };
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let runtime = Rc::downgrade(self);
        let interval = wakeup.max(SHORTEST_TIMER);
        let timer = timer::schedule(mtm, interval, Repeat::Once, move |_| {
            if let Some(runtime) = runtime.upgrade() {
                runtime.tick();
            }
        });
        timer.setTolerance(tolerance(wakeup).as_secs_f64());
        self.timer.replace(Some(timer));
    }
}

/// `shift` when it is large enough to be the clock set by hand.
fn jump(shift: SignedDuration) -> Option<SignedDuration> {
    (shift.unsigned_abs() >= CLOCK_JUMP).then_some(shift)
}

/// Asks `set` for a changed open-at-login choice. When that is refused, returns
/// the choice to go back to and why.
fn refused_login_item(
    before: &General,
    now: &General,
    set: impl FnOnce(bool) -> Result<(), String>,
) -> Option<(bool, String)> {
    if before.launch_at_login == now.launch_at_login {
        return None;
    }
    set(now.launch_at_login)
        .err()
        .map(|error| (before.launch_at_login, error))
}

/// None for countdown steps, which have to be on time; a tenth of a longer nap.
fn tolerance(wakeup: Duration) -> Duration {
    if wakeup <= Duration::from_secs(1) {
        Duration::ZERO
    } else {
        (wakeup / 10).min(LONGEST_TOLERANCE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use block2::RcBlock;
    use objc2_foundation::{NSNotification, NSOperationQueue};
    use std::ptr::NonNull;

    #[test]
    fn reporting_a_failed_save_does_not_wait_for_the_main_thread() {
        // As in the running app, an observer on the main queue. No test thread
        // serves that queue.
        let observer = RcBlock::new(|_: NonNull<NSNotification>| {});
        // SAFETY: the block captures nothing, so it can run on any thread.
        unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(ns_string!(SAVE_FAILED)),
                None,
                Some(&NSOperationQueue::mainQueue()),
                &observer,
            );
        }
        let (done, finished) = mpsc::channel();

        std::thread::spawn(move || {
            announce_save_failure();
            done.send(()).unwrap();
        });

        assert!(finished.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn only_a_shift_of_two_seconds_or_more_is_a_clock_jump() {
        for (millis, jumped) in [(1999, false), (-1999, false), (2000, true), (-3000, true)] {
            let shift = SignedDuration::from_millis(millis);
            assert_eq!(jump(shift), jumped.then_some(shift), "{millis}");
        }
    }

    #[test]
    fn a_refused_login_item_goes_back_to_the_old_choice() {
        let before = General::default();
        let now = General {
            launch_at_login: true,
            ..before.clone()
        };
        let refuse = |_| Err("refused".to_owned());

        assert_eq!(
            refused_login_item(&before, &now, refuse),
            Some((false, "refused".to_owned()))
        );
        assert_eq!(refused_login_item(&before, &now, |_| Ok(())), None);
        assert_eq!(
            refused_login_item(&before, &before, |_| unreachable!("nothing changed")),
            None
        );
    }

    #[test]
    fn only_countdown_steps_are_exact() {
        assert_eq!(tolerance(Duration::from_secs(1)), Duration::ZERO);
        assert_eq!(tolerance(Duration::from_secs(10)), Duration::from_secs(1));
        assert_eq!(tolerance(Duration::from_secs(15)), LONGEST_TOLERANCE);
    }
}
