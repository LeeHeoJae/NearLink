//! Small Win32 helpers shared by the window modules.
use super::*;

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(super) unsafe fn send(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    SendMessageW(hwnd, message, Some(wparam), Some(lparam))
}

pub(super) unsafe fn set_text_if_changed(hwnd: HWND, text: &str) {
    let text = wide(text);
    let mut current = vec![0; GetWindowTextLengthW(hwnd) as usize + 1];
    GetWindowTextW(hwnd, &mut current);
    if current == text {
        return;
    }
    // STATIC can paint synchronously during WM_SETTEXT, while App is borrowed.
    // Defer that paint so the parent's theme callbacks can borrow App normally.
    // Only restore redraw for visible controls: WM_SETREDRAW(TRUE) adds WS_VISIBLE.
    let visible = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
    if visible {
        send(hwnd, WM_SETREDRAW, WPARAM(0), LPARAM(0));
    }
    let _ = SetWindowTextW(hwnd, PCWSTR(text.as_ptr()));
    if visible {
        send(hwnd, WM_SETREDRAW, WPARAM(1), LPARAM(0));
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

pub(super) unsafe fn enable_if_changed(hwnd: HWND, enabled: bool) {
    if IsWindowEnabled(hwnd).as_bool() == enabled {
        return;
    }
    let visible = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
    if visible {
        send(hwnd, WM_SETREDRAW, WPARAM(0), LPARAM(0));
    }
    let _ = EnableWindow(hwnd, enabled);
    if visible {
        send(hwnd, WM_SETREDRAW, WPARAM(1), LPARAM(0));
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub(super) fn copy_wide<const N: usize>(target: &mut [u16; N], value: &str) {
    target.fill(0);
    let mut offset = 0;
    for ch in value.chars() {
        let mut buf = [0u16; 2];
        let units = ch.encode_utf16(&mut buf);
        if offset + units.len() >= N {
            break;
        }
        target[offset..offset + units.len()].copy_from_slice(units);
        offset += units.len();
    }
}

/// Recoverable input problems stay attached to the dialog the user is working in.
pub(super) unsafe fn warn(owner: HWND, message: &str) {
    MessageBoxW(
        Some(owner),
        PCWSTR(wide(message).as_ptr()),
        w!("NearLink"),
        MB_OK | MB_ICONWARNING,
    );
}

pub(super) unsafe fn set_checked(hwnd: HWND, value: bool) {
    send(
        hwnd,
        BM_SETCHECK,
        WPARAM(if value {
            BST_CHECKED.0 as usize
        } else {
            BST_UNCHECKED.0 as usize
        }),
        LPARAM(0),
    );
}

pub(super) unsafe fn checked(hwnd: HWND) -> bool {
    send(hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED.0 as isize
}

pub(super) unsafe fn control_text(hwnd: HWND) -> String {
    let mut text = vec![0u16; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
    let count = GetWindowTextW(hwnd, &mut text);
    String::from_utf16_lossy(&text[..count as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestWindow(HWND);
    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.0);
            }
        }
    }

    #[test]
    fn text_updates_leave_unchanged_and_hidden_controls_alone() {
        unsafe {
            // An offscreen parent lets this exercise real native controls without
            // opening a window or relying on BLE, timers, or screenshot timing.
            let parent = TestWindow(
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!(""),
                    WS_OVERLAPPED,
                    0,
                    0,
                    200,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap(),
            );
            let label = TestWindow(
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!("연결됨"),
                    WS_CHILD | WS_VISIBLE,
                    0,
                    0,
                    180,
                    30,
                    Some(parent.0),
                    None,
                    None,
                    None,
                )
                .unwrap(),
            );
            let _ = ValidateRect(Some(label.0), None);
            set_text_if_changed(label.0, "연결됨");
            assert!(!GetUpdateRect(label.0, None, false).as_bool());
            assert!(!GetUpdateRect(parent.0, None, false).as_bool());

            set_text_if_changed(label.0, "연결 중");
            let mut text = [0u16; 32];
            let length = GetWindowTextW(label.0, &mut text) as usize;
            assert_eq!(String::from_utf16_lossy(&text[..length]), "연결 중");
            assert!(!GetUpdateRect(parent.0, None, false).as_bool());
            let _ = ValidateRect(Some(label.0), None);
            set_text_if_changed(label.0, "연결 중");
            assert!(!GetUpdateRect(label.0, None, false).as_bool());

            let _ = ShowWindow(label.0, SW_HIDE);
            set_text_if_changed(label.0, "수신 전");
            enable_if_changed(label.0, false);
            assert_eq!(
                GetWindowLongPtrW(label.0, GWL_STYLE) as u32 & WS_VISIBLE.0,
                0
            );
            assert!(!IsWindowEnabled(label.0).as_bool());
        }
    }
}
