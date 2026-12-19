//! The hidden Win32 window that outlives every visible one. It owns the tray icon and receives
//! system broadcasts. Its messages arrive through Slint's event loop on the same thread, outside
//! Slint's own event handling, so a popup menu may run its modal loop here.
use super::*;
use std::sync::OnceLock;

/// Broadcast when Explorer restarts and tray icons must be added again.
fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

pub(super) unsafe fn create(
    instance: HINSTANCE,
    icon: HICON,
    name: &str,
) -> windows::core::Result<HWND> {
    let class = WNDCLASSW {
        lpfnWndProc: Some(host_proc),
        hInstance: instance,
        lpszClassName: CLASS,
        hIcon: icon,
        ..Default::default()
    };
    if RegisterClassW(&class) == 0 {
        return Err(windows::core::Error::from_thread());
    }
    taskbar_created();
    // A top-level window rather than a message-only one, which would miss broadcasts.
    CreateWindowExW(
        WINDOW_EX_STYLE::default(),
        CLASS,
        PCWSTR(wide(name).as_ptr()),
        WINDOW_STYLE::default(),
        0,
        0,
        0,
        0,
        None,
        None,
        Some(instance),
        None,
    )
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        SHOW => post(App::show_main),
        TRAY => {
            let event = lparam.0 as u32 & 0xffff;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                tray_host::menu();
            } else {
                post(move |app| app.tray_event(event));
            }
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => post(App::appearance),
        WM_ENDSESSION if wparam.0 != 0 => {
            // Windows may end the process as soon as this returns, before the event
            // loop exits, so release BLE sessions and save learned identities now.
            with_app(|app| {
                let _ = app.finish();
            });
            let _ = slint::quit_event_loop();
        }
        other if other == taskbar_created() => post(|app| {
            let _ = unsafe { app.add_tray() };
        }),
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    LRESULT(0)
}
