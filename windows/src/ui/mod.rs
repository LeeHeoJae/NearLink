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
mod events;
mod layout;
mod main_window;
mod preview;
mod startup;
mod tray_host;
mod updates;
mod util;

use self::{appearance::battery_icon, events::window_proc, preview::preview_model, util::*};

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
    /// Hover text the tray icon shows now, so it is only sent to the shell when it changes.
    tray_tip: String,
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
    /// Whether the most recent balloon announced an update, so only that one opens the page.
    update_balloon: bool,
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
            tray_tip: String::new(),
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
            update_balloon: false,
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
        // A final BLE callback may have learned the paired identity just before
        // Quit. Persist it while the instance mutex and host still belong to us.
        let saved = state.finish();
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
        saved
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

    /// Applies a settings change and saves it while holding the model lock, so an identity a
    /// BLE worker learns at the same time is neither overwritten nor lost. Saved peers that
    /// are still listed are kept in step with the new settings.
    fn change_settings(&self, change: impl FnOnce(&mut config::Settings)) -> Result<(), String> {
        let mut model = self.model.lock().unwrap();
        let mut settings = model.settings.clone();
        change(&mut settings);
        self.persist(&settings)?;
        for saved in &settings.peers {
            if let Some(peer) = model.peers.get_mut(&saved.address) {
                peer.saved = saved.clone();
            }
        }
        model.settings = settings;
        // Everything a worker learned before this point was part of the save.
        model.dirty = false;
        Ok(())
    }

    /// Saves identity details a BLE worker learned since the last save.
    fn save_learned(&self) -> Result<(), String> {
        let settings = {
            let mut model = self.model.lock().unwrap();
            if !std::mem::take(&mut model.dirty) {
                return Ok(());
            }
            model.settings.clone()
        };
        self.persist(&settings)
    }

    /// Stops BLE work, saves what it learned and removes the tray icon. Safe to repeat.
    unsafe fn finish(&mut self) -> Result<(), String> {
        self.engine.shutdown();
        let saved = self.save_learned();
        self.remove_tray();
        saved
    }
}
