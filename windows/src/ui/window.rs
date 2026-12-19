//! The management window and the quick view: creation, placement, theme and the Win32 traits
//! (owner, icon, dark title bar) that Slint doesn't expose.
use super::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{CloseRequestResponse, Global, PhysicalPosition, PhysicalSize, SharedString, Window};

/// Logical sizes at 100% text size, matching `ui/app.slint`.
const MAIN_SIZE: (f32, f32) = (720.0, 728.0);
const MAIN_LEAST: (f32, f32) = (600.0, 480.0);
const QUICK_WIDTH: f32 = 430.0;
const ROW_HEIGHT: f32 = 68.0;
/// Quick view height besides its rows: padding, spacing and the button row.
const QUICK_CHROME: f32 = 62.0;
const REFRESH_INTERVAL: Duration = Duration::from_secs(10);

/// A window to bring up once the system has created it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Target {
    Main,
    Quick,
    Dialog,
}

/// The system window behind a component. Slint creates it one event loop turn after the
/// component, so a component that was just created has none yet.
pub(super) fn hwnd(window: &Window) -> Option<HWND> {
    match window.window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
        _ => None,
    }
}

/// Places a window of `size` at `at`, kept inside `work`. The position goes first: moving to a
/// monitor with another DPI rescales the window.
fn place(window: &Window, at: POINT, size: (i32, i32), work: RECT) {
    let x = at.x.clamp(work.left, (work.right - size.0).max(work.left));
    let y = at.y.clamp(work.top, (work.bottom - size.1).max(work.top));
    window.set_position(PhysicalPosition::new(x, y));
}

unsafe fn work_area(monitor: HMONITOR) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(monitor, &mut info);
    info.rcWork
}

/// The quick view closes as soon as another window becomes active, like a system flyout.
unsafe extern "system" fn quick_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_ACTIVATE && wparam.0 & 0xffff == WA_INACTIVE as usize {
        post(App::quick_deactivated);
    }
    DefSubclassProc(hwnd, message, wparam, lparam)
}

/// Why the selected device's value looks the way it does, shown under the list.
fn detail_text(peer: &Peer) -> String {
    // While disconnected, why the attempt failed matters more than how old the value is.
    if peer.state != State::Connected && !peer.detail.is_empty() {
        peer.detail.clone()
    } else if peer.stale() {
        t("This value hasn't been updated for over 15 minutes. If the battery doesn't change, the received time can get old.").into()
    } else if peer.confirmed_unchanged() {
        t("The battery hasn't changed, so the received time is old, but a recent connection check succeeded and this is the current value.").into()
    } else if !peer.detail.is_empty() {
        peer.detail.clone()
    } else if peer.state != State::Connected && peer.updated.is_some() {
        t("This is the last level received and may differ from the current value.").into()
    } else {
        t("The value updates automatically when the battery changes. The last received time is based on battery data reception.").into()
    }
}

fn device(peer: &Peer) -> Device {
    Device {
        name: peer.saved.label().into(),
        glyph: peer.battery_glyph().into(),
        status: peer.row_status().into(),
        reading: peer.battery_text().into(),
        badge: peer.charge_badge().into(),
        spoken: peer.accessible_text().into(),
        detail: detail_text(peer).into(),
        known: peer.level.is_some(),
        muted: peer.muted(),
        attention: peer.needs_attention(),
        stopped: peer.state == State::Stopped,
    }
}

impl App {
    /// Text scale as a factor; the DPI scale is Slint's own.
    pub(super) fn scale(&self) -> f32 {
        self.text_scale as f32 / 100.0
    }

    /// Fills the `Ui` global of a new component: every component has its own copy.
    pub(super) fn connect<'a, C>(&self, component: &'a C)
    where
        C: ComponentHandle,
        Ui<'a>: Global<'a, C>,
    {
        let ui = component.global::<Ui>();
        ui.on_t(|message| i18n::lookup(&message).into());
        ui.on_caption(|label| {
            let (before, key, after) = caption(&label);
            Caption {
                before: before.into(),
                key: key.into(),
                after: after.into(),
            }
        });
        ui.on_plain(|label| plain(&label).into());
        ui.on_hit(|label, typed| is_access_key(&label, &typed));
        ui.on_truncate(|text, count| {
            text.chars()
                .take(count.max(0) as usize)
                .collect::<String>()
                .into()
        });
        ui.on_run(|command| post(move |app| app.command(command)));
        self.paint(component);
    }

    /// Applies the current palette and text size to one component.
    pub(super) fn paint<'a, C>(&self, component: &'a C)
    where
        C: ComponentHandle,
        Ui<'a>: Global<'a, C>,
    {
        let ui = component.global::<Ui>();
        let theme = &self.theme;
        ui.set_dark(theme.dark);
        ui.set_contrast(theme.contrast);
        ui.set_background(color(theme.background));
        ui.set_surface(color(theme.surface));
        ui.set_text(color(theme.text));
        ui.set_secondary(color(theme.secondary));
        ui.set_accent(color(theme.accent));
        ui.set_on_accent(color(theme.on_accent));
        ui.set_selected(color(theme.selected));
        ui.set_on_selected(color(theme.on_selected));
        ui.set_border(color(theme.border));
        ui.set_warning(color(theme.warning));
        ui.set_icon_font(self.icon_font.clone());
        ui.set_scale(self.scale());
    }

    /// Windows changed its theme, contrast, colors or text size.
    pub(super) fn appearance(&mut self) {
        unsafe {
            self.theme = Theme::load();
            self.text_scale = theme::text_scale();
            self.update_tray_icon();
        }
        if let Some(main) = &self.main {
            self.paint(main);
            if let Some(hwnd) = hwnd(main.window()) {
                unsafe { self.fit_main(hwnd, false) };
            }
        }
        if let Some(quick) = &self.quick {
            self.paint(quick);
        }
        if let Some(dialog) = &self.dialog {
            dialog.paint(self);
        }
        for target in [Target::Main, Target::Quick, Target::Dialog] {
            if let Some(hwnd) = self.window(target).and_then(hwnd) {
                unsafe { self.dress(target, hwnd) };
            }
        }
    }

    fn window(&self, target: Target) -> Option<&Window> {
        match target {
            Target::Main => self.main.as_ref().map(|c| c.window()),
            Target::Quick => self.quick.as_ref().map(|c| c.window()),
            Target::Dialog => self.dialog.as_ref().map(|dialog| dialog.window()),
        }
    }

    pub(super) fn main_hwnd(&self) -> Option<HWND> {
        self.window(Target::Main).and_then(hwnd)
    }

    fn visible(&self, target: Target) -> bool {
        self.window(target)
            .is_some_and(|window| window.is_visible())
    }

    pub(super) fn show_main(&mut self) {
        self.hide_quick();
        if self.main.is_none() {
            let main = match MainWindow::new() {
                Ok(main) => main,
                Err(error) => return report(error.to_string()),
            };
            self.connect(&main);
            main.set_preview(self.preview);
            main.set_devices(self.devices.clone().into());
            main.window().on_close_requested(|| {
                post(App::close_dialog);
                CloseRequestResponse::HideWindow
            });
            self.main = Some(main);
        }
        self.refresh();
        self.bring_up(Target::Main);
    }

    pub(super) fn show_quick(&mut self) {
        if self.quick.is_none() {
            let quick = match QuickWindow::new() {
                Ok(quick) => quick,
                Err(error) => return report(error.to_string()),
            };
            self.connect(&quick);
            quick.set_preview(self.preview);
            quick.set_devices(self.devices.clone().into());
            self.quick = Some(quick);
        }
        self.refresh();
        self.bring_up(Target::Quick);
    }

    pub(super) fn hide_quick(&mut self) {
        if let Some(quick) = &self.quick {
            let _ = quick.hide();
        }
    }

    fn quick_deactivated(&mut self) {
        if self.visible(Target::Quick) {
            self.hide_quick();
            self.quick_closed = Some(Instant::now());
        }
    }

    /// Places, shows and activates a window, waiting for the system window if needed.
    pub(super) fn bring_up(&mut self, target: Target) {
        let Some(window) = self.window(target) else {
            return;
        };
        // A dialog needs its owner on screen first.
        let owner_ready = target != Target::Dialog || self.visible(Target::Main);
        let (Some(hwnd), true) = (hwnd(window), owner_ready) else {
            // Not `post`: an event that keeps posting itself starves the loop's idle step, which
            // is where the system window gets created.
            slint::Timer::single_shot(Duration::from_millis(1), move || {
                with_app(|app| app.bring_up(target));
            });
            return;
        };
        let shown = window.is_visible();
        unsafe {
            if !shown {
                self.dress(target, hwnd);
                match target {
                    Target::Main => {
                        // Closing only hides the window, so its size and place are kept.
                        if window.size().width == 0 || !self.main_placed {
                            self.fit_main(hwnd, true);
                        }
                    }
                    Target::Quick => self.place_quick(),
                    Target::Dialog => self.place_dialog(),
                }
            }
            match target {
                Target::Main => {
                    if let Some(main) = &self.main {
                        let _ = main.show();
                        if !shown {
                            main.invoke_focus_start();
                        }
                    }
                }
                Target::Quick => {
                    if let Some(quick) = &self.quick {
                        let _ = quick.show();
                        quick.invoke_focus_start();
                    }
                }
                Target::Dialog => {
                    if let Some(dialog) = &self.dialog {
                        dialog.show();
                    }
                    if let Some(main) = self.main_hwnd() {
                        let _ = EnableWindow(main, false);
                    }
                }
            }
            // Showing a window makes winit write its own style bits again.
            self.dress(target, hwnd);
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
        if target == Target::Main {
            self.main_placed = true;
        }
        self.refresh_timer
            .start(slint::TimerMode::Repeated, REFRESH_INTERVAL, || {
                with_app(App::tick);
            });
    }

    /// Keeps "N min ago" current while something is open.
    fn tick(&mut self) {
        if self.visible(Target::Main) || self.visible(Target::Quick) {
            self.refresh();
        } else {
            self.refresh_timer.stop();
        }
    }

    /// Native window traits: title bar theme, icon and owner.
    unsafe fn dress(&self, target: Target, hwnd: HWND) {
        self.theme.window(hwnd);
        for kind in [ICON_SMALL, ICON_BIG] {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(kind as usize)),
                Some(LPARAM(self.icon.0 as isize)),
            );
        }
        match target {
            Target::Main => {}
            Target::Quick => {
                // An owned tool window stays out of the taskbar and Alt+Tab.
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, self.host.0 as isize);
                let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_TOOLWINDOW.0 as isize);
                let _ = SetWindowSubclass(hwnd, Some(quick_proc), 1, 0);
            }
            Target::Dialog => {
                if let Some(main) = self.main_hwnd() {
                    SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, main.0 as isize);
                }
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let boxes = (WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0) as isize;
                SetWindowLongPtrW(hwnd, GWL_STYLE, style & !boxes);
            }
        }
    }

    /// Sizes the management window for the text scale within the work area. `initial` also
    /// centers it; otherwise it only grows when larger text needs more room.
    unsafe fn fit_main(&self, hwnd: HWND, initial: bool) {
        let Some(main) = &self.main else {
            return;
        };
        let work = work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST));
        let dpi = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        let _ = GetWindowRect(hwnd, &mut outer);
        let _ = GetClientRect(hwnd, &mut inner);
        let frame = (
            outer.right - outer.left - inner.right,
            outer.bottom - outer.top - inner.bottom,
        );
        let room = (
            (work.right - work.left - frame.0) as f32,
            (work.bottom - work.top - frame.1) as f32,
        );
        let pixels = |size: (f32, f32)| {
            (
                (size.0 * self.scale() * dpi).min(room.0),
                (size.1 * self.scale() * dpi).min(room.1),
            )
        };
        let least = pixels(MAIN_LEAST);
        main.set_least_width(least.0 / dpi);
        main.set_least_height(least.1 / dpi);
        let size = if initial {
            pixels(MAIN_SIZE)
        } else {
            (
                least.0.max(inner.right as f32),
                least.1.max(inner.bottom as f32),
            )
        };
        let size = (size.0.round() as i32, size.1.round() as i32);
        if !initial && (IsZoomed(hwnd).as_bool() || size == (inner.right, inner.bottom)) {
            return;
        }
        let window = main.window();
        window.set_size(PhysicalSize::new(size.0 as u32, size.1 as u32));
        if initial {
            let total = (size.0 + frame.0, size.1 + frame.1);
            let at = POINT {
                x: (work.left + work.right - total.0) / 2,
                y: (work.top + work.bottom - total.1) / 2,
            };
            place(window, at, total, work);
        }
    }

    /// Puts the quick view above the pointer, which is on the tray icon.
    unsafe fn place_quick(&self) {
        let Some(quick) = &self.quick else {
            return;
        };
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let work = work_area(monitor);
        let (mut dpi, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let dpi = dpi as f32 / 96.0;
        let rows = self.rows.len().clamp(1, 6) as f32;
        let width = (QUICK_WIDTH * self.scale()).min((work.right - work.left) as f32 / dpi);
        let height = ((rows * ROW_HEIGHT + QUICK_CHROME) * self.scale())
            .min((work.bottom - work.top) as f32 / dpi);
        quick.set_fixed_width(width);
        quick.set_fixed_height(height);
        let size = ((width * dpi).round() as i32, (height * dpi).round() as i32);
        let at = POINT {
            x: point.x - size.0 / 2,
            y: point.y - size.1,
        };
        place(quick.window(), at, size, work);
        quick
            .window()
            .set_size(PhysicalSize::new(size.0 as u32, size.1 as u32));
    }

    /// Centers the open dialog on the management window.
    unsafe fn place_dialog(&self) {
        let (Some(dialog), Some(main)) = (&self.dialog, self.main_hwnd()) else {
            return;
        };
        let work = work_area(MonitorFromWindow(main, MONITOR_DEFAULTTONEAREST));
        let dpi = GetDpiForWindow(main).max(96) as f32 / 96.0;
        let mut owner = RECT::default();
        let _ = GetWindowRect(main, &mut owner);
        // Leave room for the title bar, which is about 32 units high.
        let room = (
            (work.right - work.left) as f32 / dpi - 16.0,
            (work.bottom - work.top) as f32 / dpi - 40.0,
        );
        dialog.set_room(room);
        let width = (600.0 * self.scale()).min(room.0);
        let height = (dialog.height() * self.scale()).min(room.1);
        let size = ((width * dpi).round() as i32, (height * dpi).round() as i32);
        let title = (32.0 * dpi) as i32;
        let at = POINT {
            x: (owner.left + owner.right - size.0) / 2,
            y: (owner.top + owner.bottom - size.1 - title) / 2,
        };
        place(dialog.window(), at, (size.0, size.1 + title), work);
        dialog
            .window()
            .set_size(PhysicalSize::new(size.0 as u32, size.1 as u32));
    }

    pub(super) fn selected(&self) -> Option<u64> {
        let row = self.main.as_ref()?.get_current();
        self.rows.get(usize::try_from(row).ok()?).copied()
    }

    /// Brings the tray icon and every open window up to date with the model.
    pub(super) fn refresh(&mut self) {
        if let Err(error) = self.save_learned() {
            self.model.lock().unwrap().message = error;
        }
        unsafe { self.update_tray_icon() };
        self.refresh_devices();
        self.refresh_dialog();
    }

    fn refresh_devices(&mut self) {
        if self.main.is_none() && self.quick.is_none() {
            return;
        }
        let (rows, devices, message) = {
            let model = self.model.lock().unwrap();
            let rows: Vec<_> = model.peers.keys().copied().collect();
            let devices: Vec<_> = model.peers.values().map(device).collect();
            (rows, devices, SharedString::from(&model.message))
        };
        if rows == self.rows {
            // Only touch rows that changed, so keyboard focus and screen readers stay put.
            for (index, device) in devices.into_iter().enumerate() {
                if self.devices.row_data(index).as_ref() != Some(&device) {
                    self.devices.set_row_data(index, device);
                }
            }
        } else {
            let selected = self.selected();
            self.rows = rows;
            self.devices.set_vec(devices);
            if let Some(main) = &self.main {
                let row = self
                    .rows
                    .iter()
                    .position(|address| Some(*address) == selected);
                main.set_current(row.map_or(-1, |row| row as i32));
            }
        }
        if let Some(main) = &self.main {
            main.set_message(message);
        }
    }

    pub(super) fn set_enabled(&mut self, enabled: bool) {
        let Some(address) = self.selected() else {
            return;
        };
        if let Err(error) = self.change_settings(|settings| {
            if let Some(peer) = settings.peers.iter_mut().find(|p| p.address == address) {
                peer.enabled = enabled;
            }
        }) {
            return report(error);
        }
        if self.preview {
            if let Some(peer) = self.model.lock().unwrap().peers.get_mut(&address) {
                peer.state = if enabled {
                    State::Retrying
                } else {
                    State::Stopped
                };
            }
        } else if enabled {
            self.engine.start(address, true);
        } else {
            self.engine.stop(address);
        }
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    #[test]
    fn a_failed_connection_is_explained_before_the_age_of_the_value() {
        let mut peer = Peer::new(SavedPeer::new(1, "Phone".into(), false));
        peer.level = Some(40);
        peer.updated = Some(SystemTime::now() - Duration::from_secs(1000));
        peer.detail = "Device not responding".into();
        peer.state = State::Retrying;
        assert_eq!(detail_text(&peer), "Device not responding");
        peer.state = State::Connected;
        assert!(detail_text(&peer).starts_with("This value hasn't been updated"));
    }

    #[test]
    fn rows_carry_the_state_the_view_needs() {
        let mut peer = Peer::new(SavedPeer::new(1, "Phone".into(), false));
        peer.state = State::Stopped;
        let row = device(&peer);
        assert!(row.stopped && row.muted && !row.known);
        assert_eq!(row.spoken, peer.accessible_text());
    }
}
