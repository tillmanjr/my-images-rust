//! One running copy per home folder. A second launch asks the running copy to bring its
//! windows to the front, then exits.

use std::path::Path;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

pub enum Instance {
    /// This is the running copy; `Activation` fires when another launch asks for it.
    First(Activation),
    /// Another copy is running for the same folder and has been asked to come forward.
    AlreadyRunning,
}

/// The named event a second launch sets.
pub struct Activation(HANDLE);

// SAFETY: a kernel event handle may be waited on from any thread.
unsafe impl Send for Activation {}

impl Activation {
    /// Calls `on_activate` on a background thread each time another launch asks.
    pub fn watch(self, on_activate: impl Fn() + Send + 'static) {
        std::thread::spawn(move || {
            let event = self;
            loop {
                // SAFETY: the handle stays open for the life of the process.
                let result = unsafe { WaitForSingleObject(event.0, INFINITE) };
                if result != 0 {
                    break;
                }
                on_activate();
            }
        });
    }
}

pub fn claim(home: &Path) -> Instance {
    let key = folder_key(home);
    let mutex_name = wide(&format!("Local\\MyImages-{key:016x}"));
    let event_name = wide(&format!("Local\\MyImages-{key:016x}-activate"));

    // SAFETY: plain Win32 calls with NUL-terminated names that outlive them. The mutex
    // handle is intentionally never closed: holding it for the life of the process is
    // what marks this copy as running, and Windows releases it at exit.
    unsafe {
        let mutex = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
        let already = GetLastError() == ERROR_ALREADY_EXISTS;
        if mutex.is_null() || !already {
            // Auto-reset event: each SetEvent wakes the watcher once.
            let event = CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr());
            return Instance::First(Activation(event));
        }
        let event = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
        if !event.is_null() {
            // This launch was started by the user, so it may hand the foreground on.
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event);
        }
        Instance::AlreadyRunning
    }
}

/// A stable hash of the folder path, case-insensitive like Windows paths (FNV-1a).
fn folder_key(home: &Path) -> u64 {
    let path = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let text = path.to_string_lossy().to_lowercase();
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ignores_case() {
        let a = folder_key(Path::new(r"Z:\No\Such\Folder"));
        let b = folder_key(Path::new(r"z:\no\such\FOLDER"));
        assert_eq!(a, b);
        assert_ne!(a, folder_key(Path::new(r"Z:\No\Such\Other")));
    }
}
