//! The few Win32 calls winit does not cover.

use crate::sizing::Rect;
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, MonitorFromWindow,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IDYES, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST,
    MB_YESNO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MessageBoxW, PostMessageW, SetForegroundWindow,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Work area (screen minus taskbar) of the monitor nearest to `r`, in physical pixels.
pub fn work_area_near(r: Rect) -> Option<Rect> {
    let rect = RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
    // SAFETY: plain Win32 calls with valid pointers to stack values.
    unsafe { monitor_work_area(MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST)) }
}

/// Work area of the monitor the window is mostly on.
pub fn work_area_of(window: &Window) -> Option<Rect> {
    let hwnd = hwnd_of(window)?;
    // SAFETY: the HWND belongs to a live winit window.
    unsafe { monitor_work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)) }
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

fn hwnd_of(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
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
