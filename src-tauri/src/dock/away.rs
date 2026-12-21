//! Whether anyone can see the screen at all. While it is dark or locked, NOVA's eyes on the
//! pointer and the windows (twenty times a second and more) have nothing to see: they look twice
//! a second then, and at once again when somebody is back.

#![cfg(windows)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, Once};
use std::time::{Duration, Instant};

/// How often a loop still goes round while nobody looks, and how often it asks whether somebody does.
pub const CALM: Duration = Duration::from_millis(500);

/// Windows has switched the screens off (dimmed ones can still be seen).
static DARK: AtomicBool = AtomicBool::new(false);
/// Counts what may mean that somebody is back; whoever rests wakes up for it.
static BELL: Bell = Bell { rung: Mutex::new(0), wake: Condvar::new() };

struct Bell {
    rung: Mutex<u64>,
    wake: Condvar,
}

impl Bell {
    fn ring(&self) {
        *self.rung.lock().unwrap_or_else(|p| p.into_inner()) += 1;
        self.wake.notify_all();
    }

    /// Until it rings, at most `longest`.
    fn wait(&self, longest: Duration) {
        let rung = self.rung.lock().unwrap_or_else(|p| p.into_inner());
        let before = *rung;
        let _ = self.wake.wait_timeout_while(rung, longest, |rung| *rung == before);
    }
}

/// The screen is locked (or Windows asks for an administrator), or it is dark.
pub fn is_away() -> bool {
    static LISTENING: Once = Once::new();
    LISTENING.call_once(listen);
    DARK.load(Ordering::SeqCst) || crate::wake::mic::session_locked()
}

/// The session was locked or unlocked (shellhook.rs hears it): whoever rests looks again.
pub fn look_again() {
    BELL.ring();
}

/// One loop's rests between two rounds.
#[derive(Default)]
pub struct Rest {
    away: bool,
    asked: Option<Instant>,
}

impl Rest {
    /// Waits `usual` while somebody looks, and the calm while not.
    pub fn take(&mut self, usual: Duration) {
        self.take_with(usual, is_away, &BELL);
    }

    fn take_with(&mut self, usual: Duration, is_away: impl Fn() -> bool, bell: &Bell) {
        if self.away {
            bell.wait(CALM);
            self.away = is_away();
            self.asked = Some(Instant::now());
            return;
        }
        std::thread::sleep(usual);
        if self.asked.is_none_or(|at| at.elapsed() >= CALM) {
            self.away = is_away();
            self.asked = Some(Instant::now());
        }
    }
}

/// Asks Windows to say when it switches the screens off and on; it tells how they are right away.
fn listen() {
    use windows::Win32::Foundation::{HANDLE, WIN32_ERROR};
    use windows::Win32::System::Power::{PowerSettingRegisterNotification, DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, POWERBROADCAST_SETTING};
    use windows::Win32::UI::WindowsAndMessaging::{DEVICE_NOTIFY_CALLBACK, PBT_POWERSETTINGCHANGE};

    const GUID_CONSOLE_DISPLAY_STATE: windows::core::GUID = windows::core::GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);

    unsafe extern "system" fn told(_: *const core::ffi::c_void, kind: u32, setting: *const core::ffi::c_void) -> u32 {
        if kind == PBT_POWERSETTINGCHANGE && !setting.is_null() {
            // SAFETY: for this kind Windows passes a POWERBROADCAST_SETTING whose data is a u32.
            let screens = unsafe { (&raw const (*setting.cast::<POWERBROADCAST_SETTING>()).Data).cast::<u32>().read_unaligned() };
            // 0 off, 1 on, 2 dimmed.
            DARK.store(screens == 0, Ordering::SeqCst);
            BELL.ring();
        }
        0
    }

    // Both stay for as long as NOVA runs.
    let ears = Box::leak(Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS { Callback: Some(told), Context: std::ptr::null_mut() }));
    let mut registration = std::ptr::null_mut();
    // SAFETY: a fixed setting, a callback that only touches statics, and parameters that stay.
    let result = unsafe { PowerSettingRegisterNotification(&GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_CALLBACK, HANDLE((&raw mut *ears).cast()), &mut registration) };
    if result != WIN32_ERROR(0) {
        // Then only the lock counts.
        eprintln!("[NOVA] Windows doesn't say when the screens go dark: {}", result.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn bell() -> &'static Bell {
        Box::leak(Box::new(Bell { rung: Mutex::new(0), wake: Condvar::new() }))
    }

    #[test]
    fn looks_rarely_while_nobody_is_there_and_at_once_afterwards() {
        let bell = bell();
        let gone = Cell::new(false);
        let mut rest = Rest::default();
        let usual = Duration::from_millis(1);
        let took = |rest: &mut Rest| {
            let started = Instant::now();
            rest.take_with(usual, || gone.get(), bell);
            started.elapsed()
        };
        assert!(took(&mut rest) < Duration::from_millis(200));
        // Locked: noticed half a second later at the latest.
        gone.set(true);
        let locked = Instant::now();
        while !rest.away {
            took(&mut rest);
            assert!(locked.elapsed() < Duration::from_secs(3));
        }
        assert!(took(&mut rest) >= Duration::from_millis(490));
        assert!(rest.away);
        // Unlocked: the bell ends the rest, and the next round comes at the usual pace.
        gone.set(false);
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(60));
            bell.ring();
        });
        assert!(took(&mut rest) < Duration::from_millis(400));
        assert!(!rest.away);
        assert!(took(&mut rest) < Duration::from_millis(200));
    }

    #[test]
    fn asks_about_the_lock_only_now_and_then() {
        let asked = Cell::new(0);
        let mut rest = Rest::default();
        let started = Instant::now();
        for _ in 0..30 {
            rest.take_with(Duration::from_millis(1), || { asked.set(asked.get() + 1); false }, bell());
        }
        assert!(asked.get() as u128 <= 1 + started.elapsed().as_millis() / 500);
    }

    /// Windows answers the question itself; nothing on this PC changes by it.
    #[test]
    fn windows_tells_how_the_screens_are() {
        let before = *BELL.rung.lock().unwrap();
        is_away();
        let started = Instant::now();
        while *BELL.rung.lock().unwrap() == before {
            assert!(started.elapsed() < Duration::from_secs(5), "no word from Windows");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
