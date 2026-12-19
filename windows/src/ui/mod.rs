//! The windows and dialogs are Slint components (see `ui/*.slint`). Win32 keeps what Slint has no
//! equivalent for: the tray icon with its menu and balloons, window ownership and system events.
#![allow(unsafe_op_in_unsafe_fn)]
use crate::{
    ble::{Engine, Wake},
    config::{self, SavedPeer},
    i18n::{self, pw, t, tf, tn},
    model::{Model, Peer, Shared, State, notice_balloon},
    theme::{self, Theme},
    tray::Artwork,
    update,
};
use slint::{ComponentHandle, Model as _, SharedString, VecModel};
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*, Threading::CreateMutexW},
        UI::{
            HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::EnableWindow,
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

mod dialogs;
mod host;
mod preview;
mod startup;
mod tray_host;
mod updates;
mod util;
mod window;

/// Code generated from `ui/app.slint`.
#[allow(clippy::all, unreachable_pub)]
mod view {
    slint::include_modules!();
}

use self::{dialogs::Dialog, preview::preview_model, util::*, view::*};

const CLASS: PCWSTR = w!("NearLink.NativeWindow.v1");
const TRAY: u32 = WM_APP + 2;
const SHOW: u32 = WM_APP + 3;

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

/// Shows an error while the app keeps running. A message box runs its own message loop, which
/// must not nest inside Slint's event handling, so it gets its own thread.
fn report(message: String) {
    std::thread::spawn(move || fatal(&message));
}

struct App {
    host: HWND,
    main: Option<MainWindow>,
    /// Set once the management window has been sized; later openings keep its place.
    main_placed: bool,
    quick: Option<QuickWindow>,
    dialog: Option<Dialog>,
    /// Rows shared by the management window and the quick view, in the order of `rows`.
    devices: Rc<VecModel<Device>>,
    rows: Vec<u64>,
    quick_closed: Option<Instant>,
    tray_double_click: Option<Instant>,
    theme: Theme,
    text_scale: u32,
    icon_font: SharedString,
    preview: bool,
    icon: HICON,
    tray_icon: HICON,
    tray_artwork: Option<Artwork>,
    /// Hover text the tray icon shows now, so it is only sent to the shell when it changes.
    tray_tip: String,
    /// Updates ages in open windows; stopped while every window is closed.
    refresh_timer: slint::Timer,
    /// Expires a number shown in the tray icon.
    tray_timer: slint::Timer,
    /// Repeats the automatic update check once a day.
    update_timer: slint::Timer,
    model: Shared,
    engine: Engine,
    directory: PathBuf,
    /// Newest released version when it is newer than this build.
    update_found: Option<String>,
    update_busy: bool,
    update_manual: bool,
    /// Whether the most recent balloon announced an update, so only that one opens the page.
    update_balloon: bool,
}

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

/// Runs `action` with the app if it is running and not in use further up the stack.
fn with_app<R>(action: impl FnOnce(&mut App) -> R) -> Option<R> {
    let app = APP.with(|slot| slot.borrow().clone())?;
    let mut app = app.try_borrow_mut().ok()?;
    Some(action(&mut app))
}

/// Queues `action` for the next event loop turn. Window procedures and Slint callbacks can run
/// while `App` is borrowed or while the window they belong to must not be destroyed yet, and
/// the BLE and update threads have no access to `App` at all.
fn post(action: impl FnOnce(&mut App) + Send + 'static) {
    let _ = slint::invoke_from_event_loop(move || {
        with_app(action);
    });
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
        let host_name = format!("NearLink host {hash:x}");
        if duplicate {
            if let Ok(host) = FindWindowW(CLASS, PCWSTR(wide(&host_name).as_ptr())) {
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
        let instance: HINSTANCE = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
        let icon = battery_icon(instance).map_err(|e| e.to_string())?;
        // The event loop must exist before anything is posted to it, also when starting hidden.
        slint::BackendSelector::new()
            .backend_name("winit".into())
            .select()
            .map_err(|e| e.to_string())?;
        let host = host::create(instance, icon, &host_name).map_err(|e| e.to_string())?;
        let wake: Wake = Arc::new(|| {
            post(|app| {
                app.refresh();
                app.notices();
            })
        });
        let engine = Engine::new(model.clone(), wake, host.0 as isize);
        let app = Rc::new(RefCell::new(App {
            host,
            main: None,
            main_placed: false,
            quick: None,
            dialog: None,
            devices: Rc::new(VecModel::default()),
            rows: vec![],
            quick_closed: None,
            tray_double_click: None,
            theme: Theme::load(),
            text_scale: theme::text_scale(),
            icon_font: theme::icon_font().into(),
            preview,
            icon,
            tray_icon: HICON::default(),
            tray_artwork: None,
            tray_tip: String::new(),
            refresh_timer: slint::Timer::default(),
            tray_timer: slint::Timer::default(),
            update_timer: slint::Timer::default(),
            model,
            engine,
            directory,
            update_found: None,
            update_busy: false,
            update_manual: false,
            update_balloon: false,
        }));
        APP.with(|slot| *slot.borrow_mut() = Some(app.clone()));
        {
            let mut state = app.borrow_mut();
            state.add_tray().map_err(|e| e.to_string())?;
            let args: Vec<_> = std::env::args().collect();
            if args.iter().any(|arg| arg == "--quick-view") {
                state.show_quick();
            } else if !args.iter().any(|arg| arg == "--hidden") {
                state.show_main();
            }
            if !preview {
                let addresses: Vec<_> = state
                    .model
                    .lock()
                    .unwrap()
                    .peers
                    .values()
                    .filter(|p| p.saved.enabled)
                    .map(|p| p.saved.address)
                    .collect();
                for address in addresses {
                    state.engine.start(address, false);
                }
                state.update_timer.start(
                    slint::TimerMode::Repeated,
                    Duration::from_secs(24 * 60 * 60),
                    || post(App::auto_check_updates),
                );
                state.auto_check_updates();
            }
        }
        let ran = slint::run_event_loop_until_quit().map_err(|e| e.to_string());
        // A final BLE callback may have learned the paired identity just before
        // Quit. Persist it while the instance mutex and host still belong to us.
        let saved = app.borrow_mut().finish();
        // Windows go before the host that owns them and before Slint's thread state.
        APP.with(|slot| slot.borrow_mut().take());
        let icons = {
            let mut state = app.borrow_mut();
            state.dialog = None;
            state.quick = None;
            state.main = None;
            [state.icon, state.tray_icon]
        };
        drop(app);
        for icon in icons {
            let _ = DestroyIcon(icon);
        }
        let _ = DestroyWindow(host);
        let _ = CloseHandle(mutex);
        saved.and(ran)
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
    fn finish(&mut self) -> Result<(), String> {
        self.engine.shutdown();
        let saved = self.save_learned();
        unsafe { self.remove_tray() };
        saved
    }

    fn command(&mut self, command: Command) {
        match command {
            Command::Add => {
                self.show_main();
                self.open_add();
            }
            Command::Settings | Command::OpenDetails => {
                self.show_main();
                self.open_settings();
            }
            Command::Reconnect => self.set_enabled(true),
            Command::Stop => self.set_enabled(false),
            Command::Nickname => self.open_nickname(),
            Command::Forget => self.open_remove(),
            Command::HideQuick => self.hide_quick(),
            Command::CloseDialog => self.close_dialog(),
            Command::Rescan => {
                if !self.preview {
                    self.engine.scan();
                }
            }
            Command::BluetoothSettings => open_uri("ms-settings:bluetooth"),
            Command::Connect => self.connect_selected(),
            Command::Save => self.save_dialog(),
            Command::CheckUpdates => self.start_update_check(true),
            Command::Confirm => self.forget(),
        }
    }
}
