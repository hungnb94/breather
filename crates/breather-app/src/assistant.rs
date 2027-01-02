use std::cell::{Cell, OnceCell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use breather_core::config::{BreakConfig, BreakId, Config, General, Samples};
use breather_core::i18n::{Key, Language};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSBox, NSButton, NSControl, NSControlTextEditingDelegate, NSImageScaling,
    NSImageView, NSStackView, NSTextField, NSTextFieldDelegate, NSView, NSWindow, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSRect, NSSize, NSString, ns_string};

use crate::runtime::Runtime;
use crate::settings::form::{After, Binding, Form, Page, fix_width};
use crate::settings::general::language_popup;
use crate::system::timer::{self, Repeat};
use crate::{sample_card, system, window};

const MARGIN: f64 = 20.0;
const ICON_SIZE: f64 = 64.0;
const INTRO_WIDTH: f64 = 340.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The sample breaks are there; those not chosen go.
    FirstRun,
    /// Nothing that is there changes; the chosen samples are added.
    AddBreaks,
}

impl Purpose {
    fn proposed(self) -> Samples {
        match self {
            Self::FirstRun => Samples::BOTH,
            Self::AddBreaks => Samples::NONE,
        }
    }

    fn breaks_heading(self) -> Key {
        match self {
            Self::FirstRun => Key::FirstBreaks,
            Self::AddBreaks => Key::BreaksToAdd,
        }
    }
}

/// Puts the choices into `config`, which can have changed while the window was
/// open. A choice left as it was `opened` overrides nothing.
fn finish(
    purpose: Purpose,
    opened: &General,
    chosen: &General,
    samples: Samples,
    config: &mut Config,
) {
    if chosen.language != opened.language {
        config.general.language = chosen.language;
    }
    if chosen.launch_at_login != opened.launch_at_login {
        config.general.launch_at_login = chosen.launch_at_login;
    }
    match purpose {
        Purpose::FirstRun => config.keep_samples(samples),
        Purpose::AddBreaks => config.add_samples(samples),
    }
}

struct Ivars {
    runtime: Weak<Runtime>,
    purpose: Purpose,
    opened: General,
    /// Takes the choices, of which only Done applies any.
    draft: RefCell<Config>,
    samples: Rc<Cell<Samples>>,
    bindings: RefCell<Vec<Rc<Binding>>>,
    window: OnceCell<Retained<NSWindow>>,
    /// Kept while the control whose action replaced it still runs.
    previous_content: RefCell<Option<Retained<NSView>>>,
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `Controller` does
    // not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    struct Controller;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for Controller {}

    // SAFETY: every method is optional.
    unsafe impl NSControlTextEditingDelegate for Controller {}

    // SAFETY: every method is optional.
    unsafe impl NSTextFieldDelegate for Controller {}

    // SAFETY: the signature matches the protocol's.
    unsafe impl NSWindowDelegate for Controller {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _notification: &NSNotification) {
            if let Some(runtime) = self.ivars().runtime.upgrade() {
                runtime.assistant_closed();
            }
        }
    }

    impl Controller {
        #[unsafe(method(changed:))]
        fn changed(&self, sender: &NSControl) {
            let binding = usize::try_from(sender.tag())
                .ok()
                .and_then(|tag| self.ivars().bindings.borrow().get(tag).cloned());
            let Some(binding) = binding else {
                return;
            };
            binding.apply(&mut self.ivars().draft.borrow_mut());
            if binding.rebuilds() {
                self.fill_window();
            }
        }

        #[unsafe(method(done:))]
        fn done(&self, _sender: Option<&AnyObject>) {
            // An alert about what was chosen runs the events that let go of the
            // closed assistant.
            let this = self.retain();
            let ivars = self.ivars();
            if let Some(window) = ivars.window.get() {
                window.close();
            }
            let chosen = ivars.draft.borrow().general.clone();
            if let Some(runtime) = ivars.runtime.upgrade() {
                runtime.finish_setup(|config| {
                    finish(ivars.purpose, &ivars.opened, &chosen, ivars.samples.get(), config);
                });
            }
            // AppKit still works with the button once this returns.
            timer::schedule(self.mtm(), Duration::ZERO, Repeat::Once, move |_| {
                let _ = &this;
            });
        }
    }
);

impl Controller {
    /// Builds the title and the content in the chosen language. The window
    /// takes the size of the content.
    fn fill_window(&self) {
        let ivars = self.ivars();
        let Some(window) = ivars.window.get() else {
            return;
        };
        let language = Language::resolve(
            ivars.draft.borrow().general.language,
            &system::preferred_languages(),
        );
        window.setTitle(&NSString::from_str(language.text(Key::SetupTitle)));
        let Page { view, bindings, .. } = self.page(language);
        ivars.bindings.replace(bindings);

        let content = NSView::initWithFrame(NSView::alloc(self.mtm()), NSRect::ZERO);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(&view);
        for pin in [
            view.leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), MARGIN),
            view.topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), MARGIN),
            content
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&view.trailingAnchor(), MARGIN),
            content
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&view.bottomAnchor(), MARGIN),
        ] {
            pin.setActive(true);
        }
        let size = content.fittingSize();
        ivars.previous_content.replace(window.contentView());
        window.setContentView(Some(&content));
        window.setContentSize(size);
    }

    fn page(&self, language: Language) -> Page {
        let ivars = self.ivars();
        let target: &AnyObject = self;
        let delegate = ProtocolObject::from_ref(self);
        let mut form = Form::new(target, delegate, language, self.mtm());
        let draft = ivars.draft.borrow();

        if ivars.purpose == Purpose::FirstRun {
            form.add(&introduction(language, self.mtm()));
        }
        language_popup(&mut form, draft.general.language);
        form.heading(ivars.purpose.breaks_heading());
        self.samples(&mut form);
        form.heading(Key::General);
        let label = form.text_of(Key::LaunchAtLogin);
        form.switch(
            label,
            draft.general.launch_at_login,
            After::Stay,
            |on, config| {
                config.general.launch_at_login = on;
            },
        );
        form.wrapping_note(if draft.general.menu_bar.shown {
            Key::SettingsInMenuBar
        } else {
            Key::ReopenFromFinder
        });
        form.footer(&self.done_button(language));
        form.finish()
    }

    fn samples(&self, form: &mut Form<'_>) {
        let samples = self.ivars().samples.get();
        let normal = self.sample(
            form,
            &BreakConfig::normal(BreakId(0)),
            samples.normal,
            |chosen, on| chosen.normal = on,
        );
        let micro = self.sample(
            form,
            &BreakConfig::micro(BreakId(0)),
            samples.micro,
            |chosen, on| chosen.micro = on,
        );
        form.row("", &[&normal, &micro]);
    }

    fn sample(
        &self,
        form: &mut Form<'_>,
        sample: &BreakConfig,
        on: bool,
        choose: impl Fn(&mut Samples, bool) + 'static,
    ) -> Retained<NSBox> {
        let samples = Rc::clone(&self.ivars().samples);
        let checkbox = form.inline_checkbox(&sample.name, on, move |on, _| {
            let mut chosen = samples.get();
            choose(&mut chosen, on);
            samples.set(chosen);
        });
        sample_card::view(&checkbox, sample, form.language, form.mtm)
    }

    fn done_button(&self, language: Language) -> Retained<NSButton> {
        let target: &AnyObject = self;
        // SAFETY: `done:` takes the sender, and the controller owns the window
        // and with it the button.
        let done = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(language.text(Key::Done)),
                Some(target),
                Some(sel!(done:)),
                self.mtm(),
            )
        };
        done.setKeyEquivalent(ns_string!("\r"));
        done
    }
}

fn introduction(language: Language, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let header = NSStackView::new(mtm);
    header.setSpacing(12.0);
    if let Some(icon) = NSApplication::sharedApplication(mtm).applicationIconImage() {
        let icon = NSImageView::imageViewWithImage(&icon, mtm);
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        for pin in [
            icon.widthAnchor().constraintEqualToConstant(ICON_SIZE),
            icon.heightAnchor().constraintEqualToConstant(ICON_SIZE),
        ] {
            pin.setActive(true);
        }
        header.addArrangedSubview(&icon);
    }
    let text = NSString::from_str(language.text(Key::SetupIntro));
    let intro = NSTextField::wrappingLabelWithString(&text, mtm);
    intro.setPreferredMaxLayoutWidth(INTRO_WIDTH);
    fix_width(&intro, INTRO_WIDTH);
    header.addArrangedSubview(&intro);
    header
}

/// Closing it without Done changes nothing, which leaves a first run with the
/// default breaks.
pub struct Assistant {
    controller: Retained<Controller>,
}

impl Assistant {
    pub fn new(
        runtime: Weak<Runtime>,
        purpose: Purpose,
        config: &Config,
        mtm: MainThreadMarker,
    ) -> Self {
        let this = Controller::alloc(mtm).set_ivars(Ivars {
            runtime,
            purpose,
            opened: config.general.clone(),
            draft: RefCell::new(config.clone()),
            samples: Rc::new(Cell::new(purpose.proposed())),
            bindings: RefCell::default(),
            window: OnceCell::new(),
            previous_content: RefCell::default(),
        });
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let controller: Retained<Controller> = unsafe { msg_send![super(this), init] };
        let window = window::closable(NSSize::ZERO, NSWindowStyleMask::empty(), mtm);
        let window = controller.ivars().window.get_or_init(|| window);
        window.setDelegate(Some(ProtocolObject::from_ref(&*controller)));
        controller.fill_window();
        window.center();
        Self { controller }
    }

    pub fn is_visible(&self) -> bool {
        let window = self.controller.ivars().window.get();
        window.is_some_and(|window| window.isVisible())
    }

    pub fn show(&self) {
        if let Some(window) = self.controller.ivars().window.get() {
            window::bring_to_front(window, self.controller.mtm());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_choices_change_nothing() {
        for purpose in [Purpose::FirstRun, Purpose::AddBreaks] {
            let opened = General::default();
            let mut config = Config::default();
            // Changed in Settings while the assistant was open.
            config.general.launch_at_login = true;
            config.general.language = Some(Language::Vietnamese);
            let before = config.clone();

            finish(purpose, &opened, &opened, purpose.proposed(), &mut config);

            assert_eq!(config, before, "{purpose:?}");
        }
    }

    #[test]
    fn the_choices_reach_the_configuration() {
        let opened = General::default();
        let chosen = General {
            launch_at_login: true,
            language: Some(Language::SimplifiedChinese),
            ..opened.clone()
        };
        let only_micro = Samples {
            normal: false,
            micro: true,
        };
        for (purpose, names) in [
            (Purpose::FirstRun, &["Micro"][..]),
            (Purpose::AddBreaks, &["Normal", "Micro", "Micro"]),
        ] {
            let mut config = Config::default();

            finish(purpose, &opened, &chosen, only_micro, &mut config);

            assert_eq!(config.general, chosen);
            let found: Vec<_> = config.breaks.iter().map(|b| b.name.as_str()).collect();
            assert_eq!(found, names, "{purpose:?}");
        }
    }
}
