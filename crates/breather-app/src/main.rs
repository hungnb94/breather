mod menu_bar;
mod notice;
mod overlay;
mod runtime;
mod system;

use std::cell::RefCell;
use std::process::ExitCode;
use std::rc::Rc;

use breather_core::engine::Engine;
use breather_core::i18n::{Key, Language};
use breather_core::store::{ConfigStore, Loaded};
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSMenu, NSMenuItem,
};
use objc2_foundation::{NSActivityOptions, NSNotification, NSProcessInfo, NSString};

use crate::notice::Notice;
use crate::runtime::Runtime;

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
            if let Some(notice) = ivars.notice.take() {
                ivars.runtime.show_notice(&notice);
            }
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            self.ivars().runtime.shut_down();
        }
    }

    impl AppDelegate {
        #[unsafe(method(showRequested:))]
        fn show_requested(&self, _notification: &NSNotification) {
            NSApplication::sharedApplication(self.mtm()).activate();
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

/// Only Quit for now; its shortcut must work whenever the app is active.
fn install_main_menu(app: &NSApplication, language: Language, mtm: MainThreadMarker) {
    // SAFETY: `terminate:` is a method of `NSApplication`, which receives the
    // action through the responder chain.
    let quit = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(language.text(Key::QuitApp)),
            Some(sel!(terminate:)),
            &NSString::from_str("q"),
        )
    };
    let app_menu = NSMenu::new(mtm);
    app_menu.addItem(&quit);
    let app_item = NSMenuItem::new(mtm);
    app_item.setSubmenu(Some(&app_menu));
    let main_menu = NSMenu::new(mtm);
    main_menu.addItem(&app_item);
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
        if Notice::unreadable(&error.to_string(), language).ask(&buttons, mtm) != 0 {
            return None;
        }
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mtm = MainThreadMarker::new().ok_or("not started on the main thread")?;
    let dir = system::data_dir().ok_or("there is no home directory")?;
    let Some(_instance) = system::lock_instance(&dir)? else {
        system::ask_running_instance_to_show();
        return Ok(());
    };

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let store = ConfigStore::new(dir);
    let Some(loaded) = load(&store, mtm) else {
        return Ok(());
    };

    let general = &loaded.config.general;
    let language = Language::resolve(general.language, &system::preferred_languages());
    let policy = if general.hide_dock_icon {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    app.setActivationPolicy(policy);
    install_main_menu(&app, language, mtm);

    let seed = jiff::Timestamp::now().as_nanosecond() as u64;
    let engine = Engine::new(loaded.config, &system::clock::now(), seed);
    let runtime = Runtime::new(engine, store, language);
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

    // Keeps App Nap from delaying breaks; the Mac may still sleep.
    let _activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Breaks must start on time"),
    );
    runtime.show_menu_bar(mtm);
    runtime.prepare_overlays(mtm);
    runtime.watch_system();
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
