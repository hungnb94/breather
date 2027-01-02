mod backdrop;
mod breathing;
mod button;
mod clock_face;
mod loads;
mod panel;
mod picture;
mod preview;
mod progress;
mod prompt;
mod refresh;
mod stage;
mod surface;
mod web_page;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Weak;

use breather_core::config::{Appearance, ScreenScope};
use breather_core::displays::{Overlay, OverlayChange, reconcile};
use breather_core::engine::{BreakView, Command, Event, PromptView};
use breather_core::i18n::{Key, Language, clock};
use breather_core::theme::{Scene, ThemeId};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};

use crate::runtime::Runtime;
use crate::system::screens;
pub use backdrop::{backdrop, ns_color, text_appearance};
pub use loads::{Loads, STAGE_LOADED};
use panel::Panel;
pub use picture::Arrival;
use preview::{Content, Preview};
use prompt::Prompt;
pub use stage::Stage;

/// The texts of a break screen that change while it is shown.
struct PanelText {
    countdown: String,
    lock: Option<String>,
    counts: Option<String>,
}

impl PanelText {
    fn new(view: &BreakView, language: Language) -> Self {
        let lock = (!view.lock_remaining.is_zero()).then(|| {
            language.format(
                Key::ButtonsUnlockIn,
                &[("time", &clock(view.lock_remaining))],
            )
        });
        Self {
            countdown: clock(view.remaining),
            lock,
            counts: view.counts.map(|counts| {
                language.format(
                    Key::TodayCounts,
                    &[
                        ("completed", &counts.completed.to_string()),
                        ("postponed", &counts.postponed.to_string()),
                        ("skipped", &counts.skipped.to_string()),
                    ],
                )
            }),
        }
    }
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements and `OverlayTarget`
    // does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Weak<Runtime>]
    struct OverlayTarget;

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for OverlayTarget {}

    impl OverlayTarget {
        #[unsafe(method(postpone:))]
        fn postpone(&self, _sender: Option<&AnyObject>) {
            self.send(Command::Postpone);
        }

        #[unsafe(method(skip:))]
        fn skip(&self, _sender: Option<&AnyObject>) {
            self.send(Command::Skip);
        }

        #[unsafe(method(endEarly:))]
        fn end_early(&self, _sender: Option<&AnyObject>) {
            self.send(Command::EndEarly);
        }

        // The three answers of the panel that asks whether to start.
        #[unsafe(method(startAsked:))]
        fn start_asked(&self, _sender: Option<&AnyObject>) {
            self.send(Command::StartNext);
        }

        #[unsafe(method(postponeAsked:))]
        fn postpone_asked(&self, _sender: Option<&AnyObject>) {
            self.send(Command::PostponeNext);
        }

        #[unsafe(method(skipAsked:))]
        fn skip_asked(&self, _sender: Option<&AnyObject>) {
            self.send(Command::SkipNext);
        }
    }
);

impl OverlayTarget {
    fn send(&self, command: Command) {
        if let Some(runtime) = self.ivars().upgrade() {
            runtime.dispatch(Event::Command(command));
        }
    }
}

pub struct Overlays {
    mtm: MainThreadMarker,
    target: Retained<OverlayTarget>,
    language: Cell<Language>,
    view: RefCell<Option<BreakView>>,
    /// What the theme of that break draws, also on a screen plugged in later.
    scene: RefCell<Scene>,
    panels: RefCell<Vec<Panel>>,
    /// The question on screen.
    asked: RefCell<Option<PromptView>>,
    preview: RefCell<Option<Preview>>,
    loads: Loads,
    /// Built for the first question.
    prompt: OnceCell<Prompt>,
}

impl Overlays {
    pub fn new(
        runtime: Weak<Runtime>,
        language: Language,
        web_rules: PathBuf,
        mtm: MainThreadMarker,
    ) -> Self {
        let this = OverlayTarget::alloc(mtm).set_ivars(runtime);
        // SAFETY: `init` of `NSObject` takes no arguments and returns `Self`.
        let target = unsafe { msg_send![super(this), init] };
        Self {
            mtm,
            target,
            language: Cell::new(language),
            view: RefCell::default(),
            scene: RefCell::default(),
            panels: RefCell::default(),
            asked: RefCell::default(),
            preview: RefCell::default(),
            loads: Loads::new(web_rules),
            prompt: OnceCell::new(),
        }
    }

    pub fn open(&self, view: BreakView, scene: Scene) {
        self.end_preview();
        self.scene.replace(scene);
        self.update(view);
    }

    /// Brings the open screens up to date.
    pub fn update(&self, view: BreakView) {
        self.view.replace(Some(view));
        self.refresh();
    }

    /// Shows `theme` over the background of `appearance` on the screen in
    /// use. A break on screen or a question comes first. `dismiss` is called
    /// when the user wants it gone.
    pub fn preview(
        &self,
        theme: &ThemeId,
        scene: &Scene,
        appearance: Appearance,
        dismiss: Box<dyn Fn()>,
    ) {
        self.end_preview();
        if self.view.borrow().is_some() || self.asked.borrow().is_some() {
            return;
        }
        let displays = screens::displays(self.mtm);
        let screen = reconcile(&[], &displays, ScreenScope::Active)
            .into_iter()
            .find_map(|change| match change {
                OverlayChange::Open(overlay) => Some(screens::rect(overlay.frame)),
                OverlayChange::Move(_) | OverlayChange::Close { .. } => None,
            });
        let Some(screen) = screen else {
            return;
        };
        let language = self.language.get();
        let note = preview::failure_note(theme, scene, language);
        let preview = Preview::open(
            screen,
            Content {
                scene,
                appearance,
                note: note.as_deref(),
            },
            language,
            dismiss,
            &self.loads,
            self.mtm,
        );
        self.preview.replace(Some(preview));
    }

    /// Hands what was loaded to the screens that wait for it.
    pub fn show_loaded(&self) {
        for loaded in self.loads.finished() {
            for panel in self.panels.borrow_mut().iter_mut() {
                panel.take_loaded(&loaded, self.mtm);
            }
            if let Some(preview) = self.preview.borrow_mut().as_mut() {
                preview.take_loaded(&loaded, self.mtm);
            }
        }
    }

    pub fn end_preview(&self) {
        self.preview.take();
    }

    pub fn ask(&self, view: PromptView) {
        self.end_preview();
        self.asked.replace(Some(view));
        self.show_question();
    }

    pub fn end_question(&self) {
        self.asked.take();
        if let Some(prompt) = self.prompt.get() {
            prompt.hide();
        }
    }

    fn show_question(&self) {
        if let Some(view) = self.asked.borrow().as_ref() {
            let prompt = self
                .prompt
                .get_or_init(|| Prompt::new(&self.target, self.mtm));
            prompt.show(view, self.language.get());
        }
    }

    pub fn set_language(&self, language: Language) {
        self.language.set(language);
        self.refresh();
        self.show_question();
    }

    pub fn end(&self) {
        self.view.take();
        for mut panel in self.panels.take() {
            panel.close();
        }
    }

    /// Matches the screens that are connected now to the running break.
    pub fn refresh(&self) {
        let view = self.view.borrow();
        let Some(view) = view.as_ref() else {
            return;
        };
        let mut panels = self.panels.borrow_mut();
        let open: Vec<Overlay> = panels.iter().map(Panel::overlay).collect();
        let displays = screens::displays(self.mtm);
        let changes = reconcile(&open, &displays, view.appearance.screens);
        let active = displays.iter().find(|display| display.active);
        for change in changes {
            match change {
                OverlayChange::Open(overlay) => {
                    let scene = self.scene.borrow();
                    let panel = Panel::open(
                        overlay,
                        view.appearance,
                        &scene,
                        self.language.get(),
                        &self.loads,
                        &self.target,
                        self.mtm,
                    );
                    panel.update(view, self.language.get());
                    let alone = panels.is_empty();
                    panel.show(alone || active.is_some_and(|d| d.id == overlay.display));
                    panels.push(panel);
                }
                OverlayChange::Move(overlay) => {
                    if let Some(panel) = panels
                        .iter_mut()
                        .find(|panel| panel.overlay().display == overlay.display)
                    {
                        panel.move_to(overlay);
                    }
                }
                OverlayChange::Close { display } => panels.retain_mut(|panel| {
                    let keep = panel.overlay().display != display;
                    if !keep {
                        panel.close();
                    }
                    keep
                }),
            }
        }
        for panel in panels.iter_mut() {
            if panel.appearance() != view.appearance {
                panel.paint(view.appearance, self.mtm);
            }
            panel.update(view, self.language.get());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use breather_core::config::{BreakConfig, BreakId};
    use breather_core::engine::{Button, Counts};
    use breather_core::theme::{Look, SIMPLE, ThemeId};

    fn view(remaining: u64, lock: u64) -> BreakView {
        let entry = BreakConfig::micro(BreakId(1));
        BreakView {
            id: entry.id,
            name: entry.name,
            duration: entry.duration,
            remaining: Duration::from_secs(remaining),
            appearance: entry.appearance,
            postpone: Button::Disabled,
            skip: Button::Disabled,
            end_early: Button::Hidden,
            lock_remaining: Duration::from_secs(lock),
            counts: None,
            look: Look {
                theme: ThemeId::new(SIMPLE),
                round: 0,
                color: None,
            },
        }
    }

    #[test]
    fn the_break_screen_counts_down_and_says_when_the_buttons_unlock() {
        let locked = PanelText::new(&view(75, 5), Language::English);
        let open = PanelText::new(&view(9, 0), Language::English);

        assert_eq!(locked.countdown, "1:15");
        assert_eq!(locked.lock.as_deref(), Some("Buttons unlock in 0:05"));
        assert_eq!(open.countdown, "0:09");
        assert_eq!(open.lock, None);
        assert_eq!(open.counts, None);
    }

    #[test]
    fn todays_counts_are_said_when_the_break_shows_them() {
        let mut shown = view(9, 0);
        shown.counts = Some(Counts {
            postponed: 2,
            skipped: 1,
            completed: 3,
        });

        let text = PanelText::new(&shown, Language::English);

        assert_eq!(
            text.counts.as_deref(),
            Some("Today: 3 completed, 2 postponed, 1 skipped")
        );
    }
}
