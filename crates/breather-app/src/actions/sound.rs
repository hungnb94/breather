use std::cell::{Cell, RefCell};
use std::time::Duration;

use breather_core::config::SoundSource;
use objc2::rc::Retained;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::NSSound;
use objc2_foundation::{NSCopying, NSString};

use super::{ActionKey, Failure};
use crate::system::timer::{self, Repeat};

const FADE_STEP: Duration = Duration::from_millis(50);

struct Playing {
    action: ActionKey,
    sound: Retained<NSSound>,
    looping: bool,
}

#[derive(Default)]
pub struct Sounds {
    playing: RefCell<Vec<Playing>>,
}

impl Sounds {
    pub fn play(
        &self,
        action: ActionKey,
        source: &SoundSource,
        volume: u8,
        looping: bool,
    ) -> Result<(), Failure> {
        let (sound, name) = load(source)?;
        sound.setVolume(f32::from(volume) / 100.0);
        sound.setLoops(looping);
        let mut playing = self.playing.borrow_mut();
        // A loop that is still going is not doubled.
        playing.retain(|other| {
            let replaced = looping && other.action == action;
            if replaced {
                other.sound.stop();
            }
            !replaced && other.sound.isPlaying()
        });
        if !sound.play() {
            return Err(Failure::SoundRefused(name));
        }
        playing.push(Playing {
            action,
            sound,
            looping,
        });
        Ok(())
    }

    /// Stops the looping sounds whose action `keep` refuses, and lets go of
    /// those that are over.
    pub fn stop_loops(&self, keep: impl Fn(ActionKey) -> bool) {
        self.playing.borrow_mut().retain(|playing| {
            let stop = playing.looping && !keep(playing.action);
            if stop {
                playing.sound.stop();
            }
            !stop && playing.sound.isPlaying()
        });
    }

    /// Stops every sound, turning it down over `fade`.
    pub fn stop_all(&self, fade: Duration, mtm: MainThreadMarker) {
        let sounds: Vec<_> = self
            .playing
            .take()
            .into_iter()
            .map(|playing| (playing.sound.volume(), playing.sound))
            .collect();
        let steps = fade_steps(fade);
        if steps == 0 || sounds.is_empty() {
            for (_, sound) in sounds {
                sound.stop();
            }
            return;
        }
        let taken = Cell::new(0);
        timer::schedule(mtm, FADE_STEP, Repeat::UntilInvalidated, move |timer| {
            taken.set(taken.get() + 1);
            for (volume, sound) in &sounds {
                sound.setVolume(faded(*volume, taken.get(), steps));
                if taken.get() >= steps {
                    sound.stop();
                }
            }
            if taken.get() >= steps {
                timer.invalidate();
            }
        });
    }
}

/// A copy of its own for every run, so that one sound can overlap itself.
fn load(source: &SoundSource) -> Result<(Retained<NSSound>, String), Failure> {
    let (sound, name) = match source {
        SoundSource::System { name } => (
            NSSound::soundNamed(&NSString::from_str(name)).map(|sound| sound.copy()),
            name,
        ),
        SoundSource::File { path } => (
            NSSound::initWithContentsOfFile_byReference(
                NSSound::alloc(),
                &NSString::from_str(path),
                true,
            ),
            path,
        ),
    };
    match sound {
        Some(sound) => Ok((sound, name.clone())),
        None => Err(Failure::SoundMissing(name.clone())),
    }
}

fn fade_steps(fade: Duration) -> u32 {
    u32::try_from(fade.as_millis().div_ceil(FADE_STEP.as_millis())).unwrap_or(u32::MAX)
}

/// The volume after `taken` of `steps` equal steps down to silence.
fn faded(volume: f32, taken: u32, steps: u32) -> f32 {
    volume * (steps.saturating_sub(taken) as f32 / steps as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_goes_down_evenly_to_silence() {
        assert_eq!(fade_steps(Duration::ZERO), 0);
        assert_eq!(fade_steps(Duration::from_millis(200)), 4);
        assert_eq!(fade_steps(Duration::from_millis(1)), 1);
        assert_eq!(faded(0.8, 1, 4), 0.6);
        assert_eq!(faded(0.8, 4, 4), 0.0);
        assert_eq!(faded(0.8, 5, 4), 0.0);
    }

    #[test]
    fn a_missing_sound_is_named() {
        let file = SoundSource::File {
            path: "/nonexistent/breather.aiff".to_owned(),
        };
        let system = SoundSource::System {
            name: "No Such Sound".to_owned(),
        };

        for (source, name) in [
            (file, "/nonexistent/breather.aiff"),
            (system, "No Such Sound"),
        ] {
            let failure = load(&source).err();
            assert_eq!(failure, Some(Failure::SoundMissing(name.to_owned())));
        }
    }
}
