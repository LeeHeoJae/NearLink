//! Native controls remain accessible to keyboard navigation and Windows UI Automation.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::{
    ble::{Engine, Wake},
    config::{self, SavedPeer},
    i18n::{pw, t, tf, tn},
    model::{Model, Peer, Shared, State, notice_balloon},
    theme::{self, Theme},
    tray::Artwork,
    update,
};
use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::CreateMutexW},
        UI::{
            Controls::*,
            HiDpi::*,
            Input::KeyboardAndMouse::{EnableWindow, GetFocus, IsWindowEnabled, SetFocus},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

mod appearance;
mod dialogs;
mod draw;
mod layout;
mod main_window;
mod preview;
mod startup;
mod tray_host;
mod updates;
mod util;

use self::{appearance::battery_icon, preview::preview_model, util::*};

const CLASS: PCWSTR = w!("NearLink.NativeWindow.v1");
const WAKE: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;
const REDRAW: u32 = WM_APP + 4;
const UPDATE: u32 = WM_APP + 5;
/// Host timer that repeats the automatic update check once a day.
const UPDATE_TIMER: usize = 3;
const ADD: usize = 100;
const RETRY: usize = 101;
const STOP: usize = 102;
const ALIAS: usize = 103;
const FORGET: usize = 104;
const SETTINGS: usize = 105;
const LIST: usize = 110;
const OPEN_MAIN: usize = 106;
const QUIT: usize = 107;
const ACTIONS: usize = 108;
const CONNECT: usize = 201;
const SEARCH: usize = 202;
const BT_SETTINGS: usize = 203;
const SAVE: usize = 204;
const CANCEL: usize = 205;
const INPUT: usize = 210;
const ALERTS: usize = 211;
const FULL: usize = 212;
const STARTUP: usize = 213;
const UPDATES: usize = 214;
const CHECK_NOW: usize = 215;
const TRAY_ICON: usize = 216;
/// Item data of the tray icon choices that are not a specific device.
const TRAY_OUTLINE: isize = 0;
const TRAY_LOWEST: isize = -1;
// STATIC control's documented SS_CENTER style (winuser.h).
const SS_CENTER: u32 = 1;

/// Logical height of a device row: name and status lines beside the battery glyph.
const ROW_HEIGHT: i32 = 68;

pub fn fatal(message: &str) {
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(wide(message).as_ptr()),
            w!("NearLink"),
            MB_OK | MB_ICONERROR,
        );
    }
}

enum Kind {
    Add,
    Alias(u64),
    Settings,
}
struct Dialog {
    hwnd: HWND,
    kind: Kind,
    list: HWND,
    input: HWND,
}

struct App {
    host: HWND,
    main: HWND,
    list: HWND,
    quick: HWND,
    quick_list: HWND,
    quick_closed: Option<std::time::Instant>,
    tray_double_click: Option<std::time::Instant>,
    info: HWND,
    font: HFONT,
    heading: HFONT,
    name_font: HFONT,
    battery_font: HFONT,
    caption_font: HFONT,
    icon_font: HFONT,
    row_images: HIMAGELIST,
    theme: Theme,
    text_scale: u32,
    preview: bool,
    icon: HICON,
    tray_icon: HICON,
    tray_artwork: Option<Artwork>,
    instance: HINSTANCE,
    taskbar_message: u32,
    model: Shared,
    engine: Engine,
    directory: PathBuf,
    dialog: Option<Dialog>,
    rows: Vec<u64>,
    dpi: u32,
    callback: *const RefCell<App>,
    /// Newest released version when it is newer than this build.
    update_found: Option<String>,
    update_busy: bool,
    update_manual: bool,
    update_result: Arc<Mutex<Option<Result<String, String>>>>,
}

pub fn run() -> Result<(), String> {
    unsafe {
        let preview = theme::preview();
        if preview && !std::env::args().any(|a| a == "--data-dir") {
            return Err(t("Preview needs a separate --data-dir folder.").into());
        }
        let directory = config::directory()?;
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        // A separate profile is also a separate instance, useful for development and verification.
        let mut hash = 14695981039346656037u64;
        for byte in directory.as_os_str().to_string_lossy().bytes() {
            hash = (hash ^ byte as u64).wrapping_mul(1099511628211);
        }
        let mutex = CreateMutexW(
            None,
            false,
            PCWSTR(wide(&format!("Local\\NearLink-{hash:x}")).as_ptr()),
        )
        .map_err(|e| e.to_string())?;
        let duplicate = GetLastError() == ERROR_ALREADY_EXISTS;
        if duplicate {
            if let Ok(host) = FindWindowW(
                CLASS,
                PCWSTR(wide(&format!("NearLink host {hash:x}")).as_ptr()),
            ) {
                let _ = PostMessageW(Some(host), SHOW, WPARAM(0), LPARAM(0));
            }
            let _ = CloseHandle(mutex);
            return Ok(());
        }
        let settings = config::load(&directory)?;
        let mut initial = Model::new(settings);
        if preview {
            preview_model(&mut initial);
        }
        let model = Arc::new(Mutex::new(initial));
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES,
        });
        let instance: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
        let icon = battery_icon(instance).map_err(|e| e.to_string())?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).map_err(|e| e.to_string())?,
            hIcon: icon,
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as *mut _),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(windows::core::Error::from_thread().to_string());
        }
        // The hidden host survives closing the management window and owns the tray icon.
        let host = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            CLASS,
            PCWSTR(wide(&format!("NearLink host {hash:x}")).as_ptr()),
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
        .map_err(|e| e.to_string())?;
        let host_id = host.0 as isize;
        let wake: Wake = Arc::new(move || {
            let _ = PostMessageW(Some(HWND(host_id as *mut _)), WAKE, WPARAM(0), LPARAM(0));
        });
        let engine = Engine::new(model.clone(), wake, host_id);
        let app = Box::new(RefCell::new(App {
            host,
            main: HWND::default(),
            list: HWND::default(),
            quick: HWND::default(),
            quick_list: HWND::default(),
            quick_closed: None,
            tray_double_click: None,
            info: HWND::default(),
            font: HFONT::default(),
            heading: HFONT::default(),
            name_font: HFONT::default(),
            battery_font: HFONT::default(),
            caption_font: HFONT::default(),
            icon_font: HFONT::default(),
            row_images: HIMAGELIST::default(),
            theme: Theme::load(),
            text_scale: theme::text_scale(),
            preview,
            icon,
            tray_icon: HICON::default(),
            tray_artwork: None,
            instance,
            taskbar_message: RegisterWindowMessageW(w!("TaskbarCreated")),
            model,
            engine,
            directory,
            dialog: None,
            rows: vec![],
            dpi: 96,
            callback: std::ptr::null(),
            update_found: None,
            update_busy: false,
            update_manual: false,
            update_result: Arc::new(Mutex::new(None)),
        }));
        let pointer = app.as_ref() as *const RefCell<App>;
        app.borrow_mut().callback = pointer;
        SetWindowLongPtrW(host, GWLP_USERDATA, pointer as isize);
        app.borrow_mut().add_tray().map_err(|e| e.to_string())?;
        if !std::env::args().any(|arg| arg == "--hidden") {
            app.borrow_mut().show_main().map_err(|e| e.to_string())?;
        }
        let addresses: Vec<_> = app
            .borrow()
            .model
            .lock()
            .unwrap()
            .peers
            .values()
            .filter(|p| p.saved.enabled)
            .map(|p| p.saved.address)
            .collect();
        for address in addresses.into_iter().filter(|_| !preview) {
            app.borrow_mut().engine.start(address, false);
        }
        if !preview {
            let mut state = app.borrow_mut();
            SetTimer(Some(state.host), UPDATE_TIMER, 24 * 60 * 60 * 1000, None);
            state.auto_check_updates();
        }
        if std::env::args().any(|a| a == "--quick-view") {
            app.borrow_mut().show_quick().map_err(|e| e.to_string())?;
        }
        let mut message = MSG::default();
        loop {
            let result = GetMessageW(&mut message, None, 0, 0).0;
            if result == 0 {
                break;
            }
            if result == -1 {
                break;
            }
            let dialog = app.borrow().dialog.as_ref().map(|d| d.hwnd);
            if dialog.is_some_and(|hwnd| IsDialogMessageW(hwnd, &message).as_bool()) {
                continue;
            }
            let quick = app.borrow().quick;
            if !quick.is_invalid() && IsDialogMessageW(quick, &message).as_bool() {
                continue;
            }
            let main = app.borrow().main;
            if !main.is_invalid() && IsDialogMessageW(main, &message).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let mut state = app.borrow_mut();
        state.engine.shutdown();
        // A final BLE callback may have learned the paired identity just before
        // Quit. Persist it while the instance mutex and host still belong to us.
        if !state.preview {
            let model = state.model.lock().unwrap();
            if model.dirty {
                state.persist(&model.settings)?;
            }
        }
        state.remove_tray();
        for font in [
            state.font,
            state.heading,
            state.name_font,
            state.battery_font,
            state.caption_font,
            state.icon_font,
        ] {
            if !font.is_invalid() {
                let _ = DeleteObject(font.into());
            }
        }
        if !state.row_images.is_invalid() {
            let _ = ImageList_Destroy(Some(state.row_images));
        }
        let _ = DestroyIcon(state.icon);
        let _ = DestroyIcon(state.tray_icon);
        let _ = DestroyWindow(host);
        let _ = CloseHandle(mutex);
        Ok(())
    }
}

unsafe extern "system" fn window_proc(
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
            } else if event == NIN_BALLOONUSERCLICK && app.update_found.is_some() {
                app.open_update_page();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

impl App {
    fn persist(&self, settings: &config::Settings) -> Result<(), String> {
        if self.preview {
            Ok(())
        } else {
            config::save(&self.directory, settings)
        }
    }
}
