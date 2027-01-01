//! Global shortcuts through Carbon, which needs no Accessibility permission
//! and which no `objc2` crate binds.

use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use breather_core::config::{Hotkey, HotkeyAction, Hotkeys, Modifiers};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSObject, NSString};

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

type OsStatus = i32;
type EventRef = *mut c_void;
type EventTargetRef = *mut c_void;
type EventHandlerCallRef = *mut c_void;
type EventHotKeyRef = *mut c_void;
type EventHandler = extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> OsStatus;

const NO_ERROR: OsStatus = 0;
const NOT_HANDLED: OsStatus = -9874;
const KEYBOARD_EVENTS: u32 = u32::from_be_bytes(*b"keyb");
const HOT_KEY_PRESSED: u32 = 5;
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID_TYPE: u32 = u32::from_be_bytes(*b"hkid");
const SIGNATURE: u32 = u32::from_be_bytes(*b"Brth");
/// Refuses a combination that is registered already.
const EXCLUSIVE: u32 = 1;
const COMMAND_KEY: u32 = 1 << 8;
const SHIFT_KEY: u32 = 1 << 9;
const OPTION_KEY: u32 = 1 << 11;
const CONTROL_KEY: u32 = 1 << 12;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> EventTargetRef;
    fn InstallEventHandler(
        target: EventTargetRef,
        handler: EventHandler,
        count: usize,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        handler_ref: *mut *mut c_void,
    ) -> OsStatus;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: EventTargetRef,
        options: u32,
        hot_key: *mut EventHotKeyRef,
    ) -> OsStatus;
    fn UnregisterEventHotKey(hot_key: EventHotKeyRef) -> OsStatus;
    fn GetEventParameter(
        event: EventRef,
        name: u32,
        wanted_type: u32,
        actual_type: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: *mut c_void,
    ) -> OsStatus;
    fn CopySymbolicHotKeys(array: *mut *mut NSArray<NSDictionary<NSString, NSObject>>) -> OsStatus;
}

type Pressed = Box<dyn Fn(HotkeyAction)>;

/// The shortcuts this process holds.
pub struct GlobalHotkeys {
    registered: RefCell<Vec<EventHotKeyRef>>,
    _main_thread: MainThreadMarker,
}

impl GlobalHotkeys {
    /// Calls `pressed` on the main thread for every shortcut set later. The
    /// handler stays for the rest of the process. `Err` is the Carbon status.
    pub fn install(
        mtm: MainThreadMarker,
        pressed: impl Fn(HotkeyAction) + 'static,
    ) -> Result<Self, i32> {
        let pressed: *mut Pressed = Box::into_raw(Box::new(Box::new(pressed)));
        let types = EventTypeSpec {
            class: KEYBOARD_EVENTS,
            kind: HOT_KEY_PRESSED,
        };
        // SAFETY: the type list holds the one entry counted, and `pressed`
        // stays alive for as long as the handler, which is never removed.
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                handle,
                1,
                &raw const types,
                pressed.cast(),
                ptr::null_mut(),
            )
        };
        if status != NO_ERROR {
            // SAFETY: the handler was not installed, so nothing else holds the
            // box made above.
            drop(unsafe { Box::from_raw(pressed) });
            return Err(status);
        }
        Ok(Self {
            registered: RefCell::default(),
            _main_thread: mtm,
        })
    }

    /// Holds exactly the shortcuts of `wanted` and returns those that another
    /// app has.
    pub fn set(&self, wanted: &Hotkeys) -> Vec<HotkeyAction> {
        self.clear();
        let mut refused = Vec::new();
        for (id, action) in HotkeyAction::ALL.into_iter().enumerate() {
            let Some(hotkey) = wanted.get(action) else {
                continue;
            };
            match register(hotkey, id as u32) {
                Some(held) => self.registered.borrow_mut().push(held),
                None => refused.push(action),
            }
        }
        refused
    }

    /// Lets go of every shortcut, so that the keys reach the app again.
    pub fn clear(&self) {
        for held in self.registered.take() {
            // SAFETY: `held` came from a registration and is dropped from the
            // list here, so it is unregistered once.
            unsafe { UnregisterEventHotKey(held) };
        }
    }

    /// Whether `hotkey` can be had: neither macOS nor an app holds it. Call
    /// with the own shortcuts cleared.
    pub fn is_free(&self, hotkey: &Hotkey) -> bool {
        if system_holds(hotkey) {
            return false;
        }
        let Some(held) = register(hotkey, HotkeyAction::ALL.len() as u32) else {
            return false;
        };
        // SAFETY: `held` was just registered and is not kept.
        unsafe { UnregisterEventHotKey(held) };
        true
    }
}

fn carbon_modifiers(modifiers: Modifiers) -> u32 {
    [
        (modifiers.command, COMMAND_KEY),
        (modifiers.shift, SHIFT_KEY),
        (modifiers.option, OPTION_KEY),
        (modifiers.control, CONTROL_KEY),
    ]
    .into_iter()
    .filter_map(|(held, bit)| held.then_some(bit))
    .fold(0, |all, bit| all | bit)
}

/// `None` when the system refuses, as it does for a combination in use.
fn register(hotkey: &Hotkey, id: u32) -> Option<EventHotKeyRef> {
    let mut held = ptr::null_mut();
    let id = EventHotKeyId {
        signature: SIGNATURE,
        id,
    };
    // SAFETY: `held` is a place for the result, and the other arguments are
    // plain numbers.
    let status = unsafe {
        RegisterEventHotKey(
            u32::from(hotkey.key_code),
            carbon_modifiers(hotkey.modifiers),
            id,
            GetApplicationEventTarget(),
            EXCLUSIVE,
            &raw mut held,
        )
    };
    (status == NO_ERROR && !held.is_null()).then_some(held)
}

/// The shortcuts of macOS itself that are switched on, as key code and
/// modifiers. Registering one of them would succeed and never fire.
fn system_shortcuts() -> Vec<(u32, u32)> {
    let mut copied = ptr::null_mut();
    // SAFETY: `copied` is a place for the result.
    let status = unsafe { CopySymbolicHotKeys(&raw mut copied) };
    if status != NO_ERROR {
        return Vec::new();
    }
    // SAFETY: on success the function hands over one reference to an array of
    // dictionaries, which `Retained` releases. A `CFArray` is an `NSArray`.
    let Some(all) = (unsafe { Retained::from_raw(copied) }) else {
        return Vec::new();
    };
    all.iter()
        .filter_map(|entry| {
            let number = |key: &str| {
                let value = entry.objectForKey(&NSString::from_str(key))?;
                Some(value.downcast::<NSNumber>().ok()?.unsignedIntValue())
            };
            (number("kHISymbolicHotKeyEnabled")? == 1).then_some(())?;
            Some((
                number("kHISymbolicHotKeyCode")?,
                number("kHISymbolicHotKeyModifiers")?,
            ))
        })
        .collect()
}

fn system_holds(hotkey: &Hotkey) -> bool {
    let wanted = (
        u32::from(hotkey.key_code),
        carbon_modifiers(hotkey.modifiers),
    );
    system_shortcuts().contains(&wanted)
}

extern "C" fn handle(
    _next: EventHandlerCallRef,
    event: EventRef,
    user_data: *mut c_void,
) -> OsStatus {
    let mut id = EventHotKeyId {
        signature: 0,
        id: 0,
    };
    // SAFETY: Carbon passes the event of this call, and `id` has the size and
    // the layout of the parameter asked for.
    let status = unsafe {
        GetEventParameter(
            event,
            DIRECT_OBJECT,
            HOT_KEY_ID_TYPE,
            ptr::null_mut(),
            size_of::<EventHotKeyId>(),
            ptr::null_mut(),
            (&raw mut id).cast(),
        )
    };
    if status != NO_ERROR || id.signature != SIGNATURE {
        return NOT_HANDLED;
    }
    let Some(&action) = HotkeyAction::ALL.get(id.id as usize) else {
        return NOT_HANDLED;
    };
    // SAFETY: `user_data` is the box `install` gave to this handler, which is
    // never freed once installed.
    let Some(pressed) = (unsafe { user_data.cast::<Pressed>().as_ref() }) else {
        return NOT_HANDLED;
    };
    // A panic must not cross into Carbon.
    match catch_unwind(AssertUnwindSafe(|| pressed(action))) {
        Ok(()) => NO_ERROR,
        Err(_) => NOT_HANDLED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_become_the_bits_of_carbon() {
        assert_eq!(carbon_modifiers(Modifiers::default()), 0);
        let all = Modifiers {
            command: true,
            option: true,
            control: true,
            shift: true,
        };
        assert_eq!(carbon_modifiers(all), 0x1b00);
    }

    #[test]
    fn the_shortcuts_of_macos_are_seen() {
        let unused = Hotkey {
            // No keyboard has this code.
            key_code: 0x7f7f,
            modifiers: Modifiers::default(),
            key: String::new(),
        };

        assert!(!system_shortcuts().is_empty());
        assert!(!system_holds(&unused));
    }
}
