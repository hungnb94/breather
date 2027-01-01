mod menu_bar;
mod overlay;
mod runtime;
mod system;

use std::process::ExitCode;
use std::rc::Rc;

use breather_core::engine::Engine;
use breather_core::i18n::{Key, Language};
use breather_core::store::ConfigStore;
use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSMenu, NSMenuItem,
};
use objc2_foundation::{NSActivityOptions, NSNotification, NSProcessInfo, NSString};

use crate::runtime::Runtime;

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `AppDelegate`
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Rc<Runtime>]
    struct AppDelegate;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for AppDelegate {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            self.ivars().shut_down();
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
    fn new(mtm: MainThreadMarker, runtime: Rc<Runtime>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(runtime);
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

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mtm = MainThreadMarker::new().ok_or("not started on the main thread")?;
    let dir = system::data_dir().ok_or("there is no home directory")?;
    let Some(_instance) = system::lock_instance(&dir)? else {
        system::ask_running_instance_to_show();
        return Ok(());
    };

    // A read error leaves the files alone, so quitting here loses nothing.
    let store = ConfigStore::new(dir);
    let loaded = store.load()?;
    if let Some(notice) = &loaded.notice {
        eprintln!("the configuration was recovered: {notice:?}");
    }

    let general = &loaded.config.general;
    let language = Language::resolve(general.language, &system::preferred_languages());
    let policy = if general.hide_dock_icon {
        NSApplicationActivationPolicy::Accessory
    } else {
        NSApplicationActivationPolicy::Regular
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(policy);
    install_main_menu(&app, language, mtm);

    let seed = jiff::Timestamp::now().as_nanosecond() as u64;
    let engine = Engine::new(loaded.config, &system::clock::now(), seed);
    let runtime = Runtime::new(engine, store, language);
    let delegate = AppDelegate::new(mtm, Rc::clone(&runtime));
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
