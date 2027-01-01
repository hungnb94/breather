mod actions;
mod menu_bar;
mod notice;
mod overlay;
mod rule_text;
mod runtime;
mod settings;
mod system;
mod window;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use breather_core::engine::Engine;
use breather_core::i18n::{Key, Language};
use breather_core::store::{ConfigStore, Loaded};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSApplicationDelegate, NSMenu, NSMenuItem};
use objc2_foundation::{
    NSActivityOptions, NSArray, NSNotification, NSProcessInfo, NSString, NSURL,
};

use crate::notice::Notice;
use crate::runtime::{Runtime, Stores};

struct DelegateIvars {
    runtime: Rc<Runtime>,
    /// Shown once the app has finished launching.
    notice: RefCell<Option<Notice>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `AppDelegate`
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DelegateIvars]
    struct AppDelegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let ivars = self.ivars();
            ivars.runtime.restore_login_item();
            if let Some(notice) = ivars.notice.take() {
                ivars.runtime.show_notice(&notice);
            }
        }

        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            for url in urls {
                if let Some(url) = url.absoluteString() {
                    self.ivars().runtime.open_url(&url.to_string());
                }
            }
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _app: &NSApplication, _visible: bool) -> bool {
            self.ivars().runtime.show_settings();
            false
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            self.ivars().runtime.shut_down();
        }
    }

    impl AppDelegate {
        #[unsafe(method(showRequested:))]
        fn show_requested(&self, _notification: &NSNotification) {
            self.ivars().runtime.show_settings();
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker, ivars: DelegateIvars) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ivars);
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        unsafe { msg_send![super(this), init] }
    }
}

/// The menu of the app while one of its windows is in front. It carries the
/// shortcuts for quitting, closing and editing text.
fn install_main_menu(app: &NSApplication, language: Language, mtm: MainThreadMarker) {
    let item = |title: Key, action: Sel, key: &str| {
        // SAFETY: every action is a standard one, which goes to whoever in the
        // responder chain answers it.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(language.text(title)),
                Some(action),
                &NSString::from_str(key),
            )
        }
    };
    let main_menu = NSMenu::new(mtm);
    let add_submenu = |title: &str, items: &[Retained<NSMenuItem>]| {
        let menu = NSMenu::new(mtm);
        menu.setTitle(&NSString::from_str(title));
        for item in items {
            menu.addItem(item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        main_menu.addItem(&holder);
    };
    add_submenu(
        "Breather",
        &[
            item(Key::CloseWindow, sel!(performClose:), "w"),
            item(Key::QuitApp, sel!(terminate:), "q"),
        ],
    );
    add_submenu(
        language.text(Key::Edit),
        &[
            item(Key::Undo, sel!(undo:), "z"),
            item(Key::Redo, sel!(redo:), "Z"),
            item(Key::Cut, sel!(cut:), "x"),
            item(Key::Copy, sel!(copy:), "c"),
            item(Key::Paste, sel!(paste:), "v"),
            item(Key::SelectAll, sel!(selectAll:), "a"),
        ],
    );
    app.setMainMenu(Some(&main_menu));
}

/// Loads the configuration, asking again for as long as it cannot be read.
/// `None` when the user gives up. Nothing is written after a read error.
fn load(store: &ConfigStore, mtm: MainThreadMarker) -> Option<Loaded> {
    loop {
        let error = match store.load() {
            Ok(loaded) => return Some(loaded),
            Err(error) => error,
        };
        let language = Language::resolve(None, &system::preferred_languages());
        let buttons = [language.text(Key::Retry), language.text(Key::QuitApp)];
        if Notice::unreadable(&error.to_string(), language).ask(&buttons, mtm) != Some(0) {
            return None;
        }
    }
}

/// Keeps App Nap from delaying breaks for as long as the returned activity
/// lives; the Mac may still sleep.
fn keep_breaks_on_time() -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Breaks must start on time"),
    )
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mtm = MainThreadMarker::new().ok_or("not started on the main thread")?;
    let dir = system::data_dir().ok_or("there is no home directory")?;
    let Some(_instance) = system::lock_instance(&dir)? else {
        system::ask_running_instance_to_show();
        return Ok(());
    };

    let app = NSApplication::sharedApplication(mtm);
    // Alerts may be needed before the configuration says otherwise.
    system::show_dock_icon(false, mtm);
    let stores = Stores::in_dir(&dir);
    let Some(loaded) = load(&stores.config, mtm) else {
        return Ok(());
    };
    let general = &loaded.config.general;
    let language = Language::resolve(general.language, &system::preferred_languages());
    system::show_dock_icon(!general.hide_dock_icon, mtm);
    install_main_menu(&app, language, mtm);

    let seed = jiff::Timestamp::now().as_nanosecond() as u64;
    let mut engine = Engine::new(loaded.config, &system::clock::now(), seed);
    match stores.usage.load() {
        Ok(usage) => engine.restore_usage(&usage),
        Err(error) => eprintln!("today's counts cannot be read: {error}"),
    }
    // Before any copy into a theme starts.
    if let Err(error) = stores.themes.clean() {
        eprintln!("the theme folders cannot be cleaned: {error}");
    }
    let library = stores.themes.load().unwrap_or_else(|error| {
        eprintln!("the themes cannot be read: {error}");
        stores.themes.empty()
    });
    let runtime = Runtime::new(engine, stores, library, language);
    let notice = loaded
        .notice
        .as_ref()
        .map(|notice| Notice::recovered(notice, language));
    let delegate = AppDelegate::new(
        mtm,
        DelegateIvars {
            runtime: Rc::clone(&runtime),
            notice: RefCell::new(notice),
        },
    );
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // SAFETY: `showRequested:` takes the notification, and `delegate` lives
    // until `run` returns, which is when the process ends.
    unsafe { system::observe_show_requests(&delegate, sel!(showRequested:)) };

    let _activity = keep_breaks_on_time();
    runtime.show_menu_bar(mtm);
    runtime.prepare_overlays(mtm);
    runtime.watch_system(mtm);
    runtime.register_hotkeys(mtm);
    runtime.tick();
    app.run();
    runtime.shut_down();
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Breather cannot start: {error}");
            ExitCode::FAILURE
        }
    }
}
