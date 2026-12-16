//! The few Win32 calls winit does not cover.

use crate::about::ClockTime;
use crate::sizing::Rect;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{FILETIME, HWND, POINT, RECT, SYSTEMTIME};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GW_HWNDNEXT, GetCursorPos, GetTopWindow, GetWindow, HWND_TOP, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST,
    MB_YESNO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MessageBoxW, PostMessageW, SetForegroundWindow,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Work area (screen minus taskbar) of the monitor nearest to `r`, in physical pixels.
pub fn work_area_near(r: Rect) -> Option<Rect> {
    let rect = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
    // SAFETY: plain Win32 calls with valid pointers to stack values.
    unsafe { monitor_work_area(MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST)) }
}

unsafe fn monitor_work_area(monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> Option<Rect> {
    if monitor.is_null() {
        return None;
    }
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    let w = info.rcWork;
    Some(Rect { x: w.left, y: w.top, w: w.right - w.left, h: w.bottom - w.top })
}

/// An entry in a popup menu.
pub enum MenuEntry<'a> {
    /// A grayed-out label.
    Heading(&'a str),
    Separator,
    Choice { label: &'a str, checked: bool },
}

/// Shows a popup menu at the cursor for `window` and waits for a pick. Returns the index
/// of the chosen entry, or `None` if the menu was dismissed.
pub fn popup_menu(window: &Window, entries: &[MenuEntry]) -> Option<usize> {
    let hwnd = hwnd_of(window)?;
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    // SAFETY: the menu is created, used and destroyed here; label strings are
    // NUL-terminated and outlive the AppendMenuW calls (the menu copies them); the HWND
    // belongs to a live winit window.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (i, entry) in entries.iter().enumerate() {
            // Command ids are the entry index plus one; 0 means nothing was picked.
            let id = i + 1;
            match entry {
                MenuEntry::Heading(label) => AppendMenuW(menu, MF_STRING | MF_GRAYED, id, wide(label).as_ptr()),
                MenuEntry::Separator => AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()),
                MenuEntry::Choice { label, checked } => {
                    let flags = if *checked { MF_STRING | MF_CHECKED } else { MF_STRING };
                    AppendMenuW(menu, flags, id, wide(label).as_ptr())
                }
            };
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // The documented dance so the menu closes when clicking elsewhere.
        SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, std::ptr::null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        usize::try_from(picked).ok().filter(|&id| id > 0).map(|id| id - 1)
    }
}

/// The stacking order of `windows`: indexes into it, front window first.
pub fn front_to_back(windows: &[&Window]) -> Vec<usize> {
    let hwnds: Vec<HWND> = windows.iter().filter_map(|w| hwnd_of(w)).collect();
    if hwnds.len() != windows.len() {
        return (0..windows.len()).collect();
    }
    hwnds_front_to_back(&hwnds)
}

/// Moves `window` directly behind `above`, or in front of the windows at its level if
/// `above` is `None`, without activating it.
pub fn place_below(window: &Window, above: Option<&Window>) {
    let Some(hwnd) = hwnd_of(window) else { return };
    match above.map(hwnd_of) {
        None => place_hwnd_below(hwnd, None),
        Some(Some(above)) => place_hwnd_below(hwnd, Some(above)),
        Some(None) => {}
    }
}

/// Stacks `windows` in this order, front first, in front of the other windows at their
/// level, without activating any of them.
pub fn restack(front_to_back: &[&Window]) {
    let hwnds: Vec<HWND> = front_to_back.iter().filter_map(|w| hwnd_of(w)).collect();
    restack_hwnds(&hwnds);
}

fn hwnds_front_to_back(hwnds: &[HWND]) -> Vec<usize> {
    let mut order = Vec::with_capacity(hwnds.len());
    // SAFETY: walks the top-level windows from the front; the calls only read handles.
    let mut next = unsafe { GetTopWindow(std::ptr::null_mut()) };
    while !next.is_null() && order.len() < hwnds.len() {
        if let Some(i) = hwnds.iter().position(|&h| h == next) {
            order.push(i);
        }
        next = unsafe { GetWindow(next, GW_HWNDNEXT) };
    }
    order
}

fn place_hwnd_below(hwnd: HWND, above: Option<HWND>) {
    // SAFETY: changes only the stacking order: no move, resize or activation.
    unsafe {
        SetWindowPos(hwnd, above.unwrap_or(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

fn restack_hwnds(hwnds: &[HWND]) {
    let mut above = None;
    for &hwnd in hwnds {
        place_hwnd_below(hwnd, above);
        above = Some(hwnd);
    }
}

fn hwnd_of(window: &Window) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return None;
    };
    Some(h.hwnd.get() as _)
}

/// A Yes/No question box. Returns whether Yes was chosen.
pub fn confirm(title: &str, question: &str) -> bool {
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (title, question) = (wide(title), wide(question));
    // SAFETY: both strings are NUL-terminated and outlive the call.
    let answer = unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            question.as_ptr(),
            title.as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND,
        )
    };
    answer == IDYES
}

/// Text on the clipboard, if any.
pub fn clipboard_text() -> Option<String> {
    // Standard clipboard format number for UTF-16 text.
    const CF_UNICODETEXT: u32 = 13;
    // SAFETY: the clipboard is opened and closed around the read; the locked memory is a
    // NUL-terminated UTF-16 string owned by the clipboard and is only read while locked.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut text = None;
        let handle = GetClipboardData(CF_UNICODETEXT);
        if !handle.is_null() {
            let ptr = GlobalLock(handle).cast::<u16>();
            if !ptr.is_null() {
                let len = (0..).take_while(|&i| *ptr.add(i) != 0).count();
                text = Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP};

    /// Hidden topmost windows, like the app's frames before they are shown. Hidden
    /// windows keep a place in the stacking order too.
    struct Windows(Vec<HWND>);

    impl Windows {
        fn new(n: usize) -> Self {
            let class: Vec<u16> = "STATIC".encode_utf16().chain(std::iter::once(0)).collect();
            let hwnds = (0..n)
                .map(|_| {
                    // SAFETY: a system window class and a NUL-terminated class name; every
                    // other argument is optional.
                    let hwnd = unsafe {
                        CreateWindowExW(
                            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                            class.as_ptr(),
                            std::ptr::null(),
                            WS_POPUP,
                            0,
                            0,
                            10,
                            10,
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            std::ptr::null_mut(),
                            std::ptr::null(),
                        )
                    };
                    assert!(!hwnd.is_null(), "could not create a test window");
                    hwnd
                })
                .collect();
            Self(hwnds)
        }
    }

    impl Drop for Windows {
        fn drop(&mut self) {
            for &hwnd in &self.0 {
                // SAFETY: windows this test created on this thread.
                unsafe { DestroyWindow(hwnd) };
            }
        }
    }

    #[test]
    fn restacks_and_reads_back_the_order() {
        let w = Windows::new(3);
        let (a, b, c) = (w.0[0], w.0[1], w.0[2]);
        restack_hwnds(&[b, c, a]);
        assert_eq!(hwnds_front_to_back(&w.0), [1, 2, 0]);
        restack_hwnds(&[c, a, b]);
        assert_eq!(hwnds_front_to_back(&w.0), [2, 0, 1]);
    }

    #[test]
    fn places_a_window_behind_another() {
        let w = Windows::new(3);
        let (a, b, c) = (w.0[0], w.0[1], w.0[2]);
        restack_hwnds(&[a, b, c]);
        place_hwnd_below(c, Some(a));
        assert_eq!(hwnds_front_to_back(&w.0), [0, 2, 1]);
        place_hwnd_below(b, None);
        assert_eq!(hwnds_front_to_back(&w.0), [1, 0, 2]);
    }
}

/// `unix_secs` (seconds since 1970, UTC) as this PC's local time, using the time zone
/// rules in force on that date.
pub fn local_time(unix_secs: u64) -> Option<ClockTime> {
    let utc = utc_system_time(unix_secs)?;
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live SYSTEMTIMEs; a null zone means the PC's own.
    (unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } != 0).then(|| clock(&local))
}

/// `unix_secs` as UTC.
#[cfg(test)]
fn utc_time(unix_secs: u64) -> Option<ClockTime> {
    utc_system_time(unix_secs).map(|t| clock(&t))
}

fn utc_system_time(unix_secs: u64) -> Option<SYSTEMTIME> {
    // FILETIME counts 100 ns steps from 1601; 1970 is 11,644,473,600 s later.
    let ticks = unix_secs.checked_add(11_644_473_600)?.checked_mul(10_000_000)?;
    let file_time = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are to live structs.
    (unsafe { FileTimeToSystemTime(&file_time, &mut utc) } != 0).then_some(utc)
}

fn clock(t: &SYSTEMTIME) -> ClockTime {
    ClockTime { year: t.wYear, month: t.wMonth, day: t.wDay, hour: t.wHour, minute: t.wMinute }
}

/// An information box with an OK button, shown on its own thread so the image windows
/// keep running meanwhile. Only one is open at a time; asking again while it is open
/// does nothing.
pub fn inform(title: &str, text: &str) {
    static OPEN: AtomicBool = AtomicBool::new(false);
    if OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    std::thread::spawn(move || {
        // SAFETY: both strings are NUL-terminated and outlive the call.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
            );
        }
        OPEN.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod time_tests {
    use super::*;

    fn minutes(t: ClockTime) -> i64 {
        // Days from a fixed origin are enough to compare two nearby times.
        let days = |y: i64, m: i64, d: i64| {
            let (y, m) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
            365 * y + y / 4 - y / 100 + y / 400 + (153 * (m - 3) + 2) / 5 + d
        };
        (days(t.year.into(), t.month.into(), t.day.into()) * 24 + i64::from(t.hour)) * 60 + i64::from(t.minute)
    }

    #[test]
    fn converts_to_utc() {
        let t = utc_time(1_797_431_520).unwrap();
        assert_eq!(t, ClockTime { year: 2026, month: 12, day: 16, hour: 14, minute: 32 });
    }

    #[test]
    fn local_time_is_utc_shifted_by_a_real_offset() {
        // Winter and summer, so a daylight-saving zone is checked on both sides.
        for secs in [1_797_431_520, 1_782_907_200] {
            let offset = minutes(local_time(secs).unwrap()) - minutes(utc_time(secs).unwrap());
            assert!(offset.abs() <= 14 * 60 && offset % 15 == 0, "offset {offset} min at {secs}");
        }
    }
}
