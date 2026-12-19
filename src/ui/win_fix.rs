//! Windows: sharp rendering for the undecorated window.
//!
//! winit gives undecorated windows a drop shadow with a hack in WM_NCCALCSIZE that moves the client
//! area down by 1 px (see winit `event_loop.rs`: "small black 1px border on the top"). DWM then shows
//! the swapchain shifted/resampled by one row, which blurs everything vertically in windowed mode
//! (maximized windows take another path and stay sharp). We subclass the window and answer
//! WM_NCCALCSIZE ourselves while not maximized: client area == window rect, no shift.

#[cfg(windows)]
pub fn install(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::Shell::SetWindowSubclass;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };
    let Ok(h) = cc.window_handle() else { return };
    let RawWindowHandle::Win32(w) = h.as_raw() else { return };
    let hwnd = w.hwnd.get() as windows_sys::Win32::Foundation::HWND;
    super::tray::set_hwnd(hwnd);
    unsafe {
        if SetWindowSubclass(hwnd, Some(subclass_proc), 0x4b41_5441, 0) != 0 {
            // recompute the client area with the new rule
            SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        // Windows 11: rounded corners and the system shadow (Windows 10 ignores this attribute).
        use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
        let pref = DWMWCP_ROUND;
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &pref as *const _ as *const core::ffi::c_void, std::mem::size_of_val(&pref) as u32);
    }
}

#[cfg(not(windows))]
pub fn install(_cc: &eframe::CreationContext<'_>) {}

#[cfg(windows)]
unsafe extern "system" fn subclass_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::UI::Shell::DefSubclassProc;
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsZoomed, WM_NCCALCSIZE};
    // Not maximized: keep the proposed rect as client area (no 1 px shift). Maximized: let winit fit
    // the window to the monitor work area.
    if msg == WM_NCCALCSIZE && wparam != 0 && unsafe { IsZoomed(hwnd) } == 0 {
        return 0;
    }
    // Tray-Symbol oder Benachrichtigung angeklickt: Fenster nach vorn holen
    if msg == super::tray::MSG {
        use windows_sys::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
        use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW, WM_LBUTTONUP};
        let ev = (lparam & 0xFFFF) as u32;
        if ev == WM_LBUTTONUP || ev == NIN_BALLOONUSERCLICK {
            unsafe {
                ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(hwnd);
            }
        }
        return 0;
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

// change 001 - WM_NCCALCSIZE selbst beantworten - Fix fuer unscharfes Bild im Fenstermodus (winit 1px-Schatten-Hack)
// change 002 - abgerundete Fensterecken unter Windows 11 (DWMWA_WINDOW_CORNER_PREFERENCE)
// change 003 - Fensterhandle fuer das Tray-Symbol, Klick auf Tray oder Benachrichtigung holt das Fenster nach vorn
