//! The volume of the default sound output, through Core Audio.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_core_audio::{
    AudioObjectGetPropertyData, AudioObjectHasProperty, AudioObjectID, AudioObjectPropertyAddress,
    AudioObjectSetPropertyData, kAudioDevicePropertyVolumeScalar,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioObjectPropertyElementMain,
    kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
    kAudioObjectUnknown,
};

use super::Failure;

/// A device without one control for all has one for each side.
const SIDES: [u32; 2] = [1, 2];

/// The volume of each control of a device, from 0 to 1.
type Levels = Vec<(u32, f32)>;

/// What each output sounded like before an action changed its volume.
#[derive(Default)]
struct Remembered(HashMap<AudioObjectID, Levels>);

impl Remembered {
    /// Keeps the first levels, so that setting twice still restores what the
    /// user had.
    fn note(&mut self, device: AudioObjectID, levels: Levels) {
        self.0.entry(device).or_insert(levels);
    }

    fn take(&mut self) -> HashMap<AudioObjectID, Levels> {
        std::mem::take(&mut self.0)
    }
}

#[derive(Default)]
pub struct Volume {
    remembered: RefCell<Remembered>,
}

impl Volume {
    pub fn set(&self, percent: u8) -> Result<(), Failure> {
        let device = default_output()?;
        let levels = levels(device)?;
        let level = f32::from(percent) / 100.0;
        let wanted: Levels = levels.iter().map(|&(side, _)| (side, level)).collect();
        self.remembered.borrow_mut().note(device, levels);
        apply(device, &wanted)
    }

    /// Gives every changed output its own volume back.
    pub fn restore(&self) -> Result<(), Failure> {
        let mut result = Ok(());
        for (device, levels) in self.remembered.borrow_mut().take() {
            result = result.and(apply(device, &levels));
        }
        result
    }
}

fn volume_of(element: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: kAudioDevicePropertyVolumeScalar,
        mScope: kAudioObjectPropertyScopeOutput,
        mElement: element,
    }
}

fn default_output() -> Result<AudioObjectID, Failure> {
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyDefaultOutputDevice,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let system = kAudioObjectSystemObject.cast_unsigned();
    let device = read(system, address, kAudioObjectUnknown)?;
    if device == kAudioObjectUnknown {
        return Err(Failure::NoVolumeControl);
    }
    Ok(device)
}

fn levels(device: AudioObjectID) -> Result<Levels, Failure> {
    let has = |element: u32| {
        let address = volume_of(element);
        // SAFETY: the address is valid for the call.
        unsafe { AudioObjectHasProperty(device, NonNull::from(&address)) }
    };
    let elements: Vec<u32> = if has(kAudioObjectPropertyElementMain) {
        vec![kAudioObjectPropertyElementMain]
    } else {
        SIDES.into_iter().filter(|&side| has(side)).collect()
    };
    if elements.is_empty() {
        return Err(Failure::NoVolumeControl);
    }
    elements
        .into_iter()
        .map(|element| Ok((element, read(device, volume_of(element), 0.0_f32)?)))
        .collect()
}

fn apply(device: AudioObjectID, levels: &[(u32, f32)]) -> Result<(), Failure> {
    for &(element, level) in levels {
        write(device, volume_of(element), level)?;
    }
    Ok(())
}

/// Only for the plain numbers of Core Audio, for which every byte pattern it
/// writes is a value.
trait Number: Copy {}
impl Number for u32 {}
impl Number for f32 {}

fn read<T: Number>(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    mut value: T,
) -> Result<T, Failure> {
    let mut size = size_of::<T>() as u32;
    // SAFETY: the address and the size are valid for the call, there is no
    // qualifier, and Core Audio writes at most `size` bytes into `value`,
    // which holds that many and takes any of them.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast::<c_void>(),
        )
    };
    check(status).map(|()| value)
}

fn write<T: Number>(
    object: AudioObjectID,
    address: AudioObjectPropertyAddress,
    mut value: T,
) -> Result<(), Failure> {
    // SAFETY: the address and `value` are valid for the call, there is no
    // qualifier, and the size is that of `value`.
    let status = unsafe {
        AudioObjectSetPropertyData(
            object,
            NonNull::from(&address),
            0,
            ptr::null(),
            size_of::<T>() as u32,
            NonNull::from(&mut value).cast::<c_void>(),
        )
    };
    check(status)
}

fn check(status: i32) -> Result<(), Failure> {
    if status == 0 {
        Ok(())
    } else {
        Err(Failure::Volume(status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_levels_of_each_output_are_the_ones_restored() {
        let mut remembered = Remembered::default();

        remembered.note(7, vec![(0, 0.3)]);
        remembered.note(7, vec![(0, 0.9)]);
        remembered.note(8, vec![(1, 0.5), (2, 0.6)]);

        let taken = remembered.take();
        assert_eq!(taken[&7], [(0, 0.3)]);
        assert_eq!(taken[&8], [(1, 0.5), (2, 0.6)]);
        assert!(remembered.take().is_empty());
    }

    #[test]
    fn a_refused_read_or_write_is_an_error() {
        let address = volume_of(kAudioObjectPropertyElementMain);

        let read = read(kAudioObjectUnknown, address, 0.0_f32);
        let written = write(kAudioObjectUnknown, address, 0.0_f32);

        assert!(matches!(read, Err(Failure::Volume(_))));
        assert!(matches!(written, Err(Failure::Volume(_))));
    }
}
