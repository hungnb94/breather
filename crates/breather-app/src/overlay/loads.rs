//! What the themes load off the main thread, reported to the screens that
//! wait for it.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

use super::picture::Image;
use crate::system;

/// Posted on the main thread when something a theme waits for has arrived, or
/// could not.
pub const STAGE_LOADED: &str = "io.github.hungnb94.breather.stageLoaded";

/// What came in for a ticket.
pub enum Content {
    /// `None` when the file cannot be shown.
    Picture(Option<Image>),
    /// A page that loaded, or one that cannot be shown, also after it was.
    Page { shown: bool },
}

pub struct Loaded {
    pub ticket: u64,
    pub content: Content,
}

/// What the screens are waiting for.
pub struct Loads {
    sender: Sender<Loaded>,
    loaded: Receiver<Loaded>,
    last: Cell<u64>,
    /// Where the content rules of web pages are compiled.
    web_rules: PathBuf,
}

impl Loads {
    pub fn new(web_rules: PathBuf) -> Self {
        let (sender, loaded) = mpsc::channel();
        Self {
            sender,
            loaded,
            last: Cell::new(0),
            web_rules,
        }
    }

    pub fn web_rules(&self) -> &Path {
        &self.web_rules
    }

    /// A new ticket, and the way to report what it waited for.
    pub fn reporter(&self) -> Reporter {
        let ticket = self.last.get() + 1;
        self.last.set(ticket);
        Reporter {
            ticket,
            sender: self.sender.clone(),
        }
    }

    pub fn finished(&self) -> impl Iterator<Item = Loaded> {
        self.loaded.try_iter()
    }
}

/// Reports for one ticket, from any thread.
pub struct Reporter {
    ticket: u64,
    sender: Sender<Loaded>,
}

impl Reporter {
    pub fn ticket(&self) -> u64 {
        self.ticket
    }

    pub fn send(&self, content: Content) {
        let loaded = Loaded {
            ticket: self.ticket,
            content,
        };
        if self.sender.send(loaded).is_ok() {
            system::post_on_main(STAGE_LOADED);
        }
    }
}
