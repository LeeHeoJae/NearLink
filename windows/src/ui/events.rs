//! The window procedure shared by the host, main, flyout and dialog windows.
use super::*;

pub(super) unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<App>;
    if pointer.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    // Layout/control creation can paint synchronously while App is borrowed.
    // Repaint after that operation, without holding App across nested messages.
    if message == REDRAW {
        let windows = if let Ok(app) = (*pointer).try_borrow() {
            [
                app.main,
                app.quick,
                app.dialog.as_ref().map(|d| d.hwnd).unwrap_or_default(),
            ]
        } else {
            return LRESULT(0);
        };
        for window in windows {
            if !window.is_invalid() && IsWindowVisible(window).as_bool() {
                let _ = RedrawWindow(
                    Some(window),
                    None,
                    None,
                    RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                );
            }
        }
        if !windows[1].is_invalid() {
            theme::cloak(windows[1], false);
        }
        return LRESULT(0);
    }
    // Win32 may synchronously reenter this procedure (control creation, dialogs, layout).
    // RefCell prevents aliasing mutable application state across those callbacks.
    let Ok(mut state) = (*pointer).try_borrow_mut() else {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    };
    // Ignore synchronous control/paint messages before borrowing application state.
    match message {
        WAKE | SHOW | UPDATE | TRAY | WM_COMMAND | WM_NOTIFY | WM_CLOSE | WM_SIZE | WM_TIMER
        | WM_DPICHANGED | WM_GETMINMAXINFO | WM_ENDSESSION | WM_ERASEBKGND | WM_CTLCOLORSTATIC
        | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX | WM_CTLCOLORBTN | WM_SETTINGCHANGE
        | WM_THEMECHANGED | WM_SYSCOLORCHANGE | WM_CONTEXTMENU | WM_ACTIVATE => {}
        other if other == state.taskbar_message => {
            let _ = state.add_tray();
            return LRESULT(0);
        }
        _ => {
            drop(state);
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
    }
    let app = &mut *state;
    match message {
        WM_ERASEBKGND => {
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            FillRect(HDC(wparam.0 as *mut _), &rect, app.theme.brush);
            LRESULT(1)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = HDC(wparam.0 as *mut _);
            SetTextColor(dc, app.theme.text);
            let input = message == WM_CTLCOLOREDIT || message == WM_CTLCOLORLISTBOX;
            SetBkColor(
                dc,
                if input {
                    app.theme.surface
                } else {
                    app.theme.background
                },
            );
            LRESULT(if input {
                app.theme.surface_brush.0
            } else {
                app.theme.brush.0
            } as isize)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            app.appearance();
            LRESULT(0)
        }
        WM_CONTEXTMENU if HWND(wparam.0 as *mut _) == app.list => {
            app.device_menu();
            LRESULT(0)
        }
        WM_ACTIVATE if hwnd == app.quick && wparam.0 & 0xffff == WA_INACTIVE as usize => {
            let _ = ShowWindow(app.quick, SW_HIDE);
            let _ = KillTimer(Some(app.quick), 1);
            app.quick_closed = Some(std::time::Instant::now());
            LRESULT(0)
        }
        WAKE => {
            app.refresh();
            app.notices();
            LRESULT(0)
        }
        SHOW => {
            let _ = app.show_main();
            LRESULT(0)
        }
        UPDATE => {
            app.update_finished();
            LRESULT(0)
        }
        WM_TIMER if hwnd == app.host && wparam.0 == UPDATE_TIMER => {
            app.auto_check_updates();
            LRESULT(0)
        }
        WM_TIMER if hwnd == app.host => {
            app.update_tray_icon();
            LRESULT(0)
        }
        WM_TIMER => {
            app.refresh();
            LRESULT(0)
        }
        WM_COMMAND => {
            app.command(hwnd, wparam.0 & 0xffff, (wparam.0 >> 16) as u16);
            LRESULT(0)
        }
        WM_NOTIFY => {
            let header = &*(lparam.0 as *const NMHDR);
            if header.code == NM_CUSTOMDRAW {
                if header.hwndFrom == app.list || header.hwndFrom == app.quick_list {
                    return app.draw_list(&mut *(lparam.0 as *mut NMLVCUSTOMDRAW));
                }
                if GetClassNameW(header.hwndFrom, &mut [0u16; 32]) > 0 {
                    return app.draw_button(&mut *(lparam.0 as *mut NMCUSTOMDRAW));
                }
            }
            if header.idFrom == LIST && header.code == LVN_GETEMPTYMARKUP {
                let markup = &mut *(lparam.0 as *mut NMLVEMPTYMARKUP);
                markup.dwFlags = EMF_CENTERED;
                copy_wide(
                    &mut markup.szMarkup,
                    t("No connected devices.\nOn Android NearLink, tap Prepare to connect, then add the device."),
                );
                return LRESULT(1);
            }
            if hwnd == app.main && header.idFrom == LIST && header.code == LVN_ITEMCHANGED {
                app.selection();
            }
            if header.idFrom == LIST
                && (header.code == NM_DBLCLK || header.code == LVN_ITEMACTIVATE)
            {
                if hwnd == app.quick {
                    let _ = app.show_main();
                } else {
                    app.device_menu();
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if hwnd == app.main || hwnd == app.quick {
                app.layout();
                let _ = PostMessageW(Some(app.host), REDRAW, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO if hwnd == app.main || hwnd == app.quick => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            let work = app.work_area(hwnd);
            info.ptMinTrackSize = POINT {
                x: app
                    .s(if hwnd == app.quick { 390 } else { 620 })
                    .min(work.right - work.left),
                y: app
                    .s(if hwnd == app.quick { 320 } else { 520 })
                    .min(work.bottom - work.top),
            };
            LRESULT(0)
        }
        WM_DPICHANGED => {
            app.dpi = (wparam.0 & 0xffff) as u32;
            app.update_font();
            app.resize_rows();
            let bounds = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            app.layout();
            app.layout_dialog();
            LRESULT(0)
        }
        WM_CLOSE => {
            if app.dialog.as_ref().is_some_and(|d| d.hwnd == hwnd) {
                app.close_dialog();
            } else if hwnd == app.main || hwnd == app.quick {
                if hwnd == app.main {
                    app.close_dialog();
                }
                let _ = KillTimer(Some(hwnd), 1);
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_ENDSESSION if wparam.0 != 0 => {
            // Windows may end the process as soon as this returns, before the message
            // loop exits, so release BLE sessions and save learned identities now.
            let _ = app.finish();
            PostQuitMessage(0);
            LRESULT(0)
        }
        TRAY => {
            let event = lparam.0 as u32 & 0xffff;
            if event == WM_LBUTTONDBLCLK {
                app.tray_double_click = Some(std::time::Instant::now());
                let _ = app.show_main();
            } else if event == WM_LBUTTONUP || event == NIN_SELECT || event == (NIN_SELECT | 1) {
                // Clicking the icon while the flyout is open first deactivates (closes) it;
                // treat that click as a toggle instead of reopening it.
                let just_closed = app
                    .quick_closed
                    .take()
                    .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(700));
                // The release that ends a double-click must not reopen the flyout over the app.
                let just_double_clicked = app
                    .tray_double_click
                    .is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(500));
                if !just_closed && !just_double_clicked {
                    let _ = app.show_quick();
                }
            } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                app.tray_menu();
            } else if event == NIN_BALLOONUSERCLICK && app.update_balloon {
                // Battery alerts share the balloon; only the update announcement opens the page.
                app.update_balloon = false;
                app.open_update_page();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}
