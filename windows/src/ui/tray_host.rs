//! The tray icon, its hover text, balloons and menu.
use super::{dialogs::TrayChoice, *};

impl App {
    pub(super) fn tray_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.host,
            uID: 1,
            // With NOTIFYICON_VERSION_4 the shell shows szTip only when this flag stays set.
            uFlags: NIF_SHOWTIP,
            ..Default::default()
        }
    }

    pub(super) unsafe fn add_tray(&mut self) -> windows::core::Result<()> {
        let artwork = self.current_tray_artwork();
        let icon = artwork.create()?;
        let tip = self.current_tray_tip();
        let mut data = self.tray_data();
        data.uFlags |= NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = icon;
        copy_wide(&mut data.szTip, &tip);
        if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            let _ = DestroyIcon(icon);
            return Err(windows::core::Error::from_thread());
        }
        let old = std::mem::replace(&mut self.tray_icon, icon);
        if !old.is_invalid() {
            let _ = DestroyIcon(old);
        }
        self.tray_artwork = Some(artwork);
        self.tray_tip = tip;
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
        self.tray_freshness_timer(artwork);
        Ok(())
    }

    pub(super) unsafe fn current_tray_artwork(&self) -> Artwork {
        let model = self.model.lock().unwrap();
        let level = match model.settings.tray_peer {
            Some(address) => model.peers.get(&address).and_then(crate::tray::live_level),
            None if model.settings.tray_lowest => crate::tray::lowest_level(model.peers.values()),
            None => None,
        };
        Artwork::current(theme::tray_color(&self.theme), level)
    }

    pub(super) fn current_tray_tip(&self) -> String {
        let model = self.model.lock().unwrap();
        // The device behind the icon's number comes first.
        let main = match model.settings.tray_peer {
            None if model.settings.tray_lowest => crate::tray::lowest_peer(model.peers.values()),
            main => main,
        };
        crate::tray::tooltip(model.peers.values(), main)
    }

    fn tray_freshness_timer(&self, artwork: Artwork) {
        // Only a displayed number needs an expiry wake-up while all windows are closed.
        if artwork.level.is_some() {
            let minute = Duration::from_secs(60);
            self.tray_timer
                .start(slint::TimerMode::Repeated, minute, || {
                    with_app(|app| unsafe { app.update_tray_icon() });
                });
        } else {
            self.tray_timer.stop();
        }
    }

    pub(super) unsafe fn update_tray_icon(&mut self) {
        let artwork = self.current_tray_artwork();
        let tip = self.current_tray_tip();
        let mut data = self.tray_data();
        let mut icon = None;
        if self.tray_artwork != Some(artwork)
            && let Ok(created) = artwork.create()
        {
            data.uFlags |= NIF_ICON;
            data.hIcon = created;
            icon = Some(created);
        }
        let tip_changed = self.tray_tip != tip;
        if tip_changed {
            data.uFlags |= NIF_TIP;
            copy_wide(&mut data.szTip, &tip);
        }
        if icon.is_none() && !tip_changed {
            return;
        }
        if Shell_NotifyIconW(NIM_MODIFY, &data).as_bool() {
            if let Some(icon) = icon {
                let old = std::mem::replace(&mut self.tray_icon, icon);
                self.tray_artwork = Some(artwork);
                if !old.is_invalid() {
                    let _ = DestroyIcon(old);
                }
                self.tray_freshness_timer(artwork);
            }
            if tip_changed {
                self.tray_tip = tip;
            }
        } else if let Some(icon) = icon {
            let _ = DestroyIcon(icon);
        }
    }

    pub(super) unsafe fn remove_tray(&self) {
        let _ = Shell_NotifyIconW(NIM_DELETE, &self.tray_data());
    }

    pub(super) unsafe fn notices(&mut self) {
        let notices: Vec<_> = self.model.lock().unwrap().notices.drain(..).collect();
        // A balloon may be suppressed by Windows notification settings or Focus Assist.
        if let Some((title, message)) = notice_balloon(&notices) {
            self.balloon(&title, &message);
        }
    }

    pub(super) fn balloon(&mut self, title: &str, message: &str) {
        // A new balloon replaces the previous one; callers that announce an update set this again.
        self.update_balloon = false;
        let mut data = self.tray_data();
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
        copy_wide(&mut data.szInfoTitle, title);
        copy_wide(&mut data.szInfo, message);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// A click on the icon or on its balloon.
    pub(super) fn tray_event(&mut self, event: u32) {
        if event == WM_LBUTTONDBLCLK {
            self.tray_double_click = Some(Instant::now());
            self.show_main();
        } else if event == WM_LBUTTONUP || event == NIN_SELECT || event == (NIN_SELECT | 1) {
            // Clicking the icon while the flyout is open first deactivates (closes) it;
            // treat that click as a toggle instead of reopening it.
            let just_closed = self
                .quick_closed
                .take()
                .is_some_and(|at| at.elapsed() < Duration::from_millis(700));
            // The release that ends a double-click must not reopen the flyout over the app.
            let just_double_clicked = self
                .tray_double_click
                .is_some_and(|at| at.elapsed() < Duration::from_millis(500));
            if !just_closed && !just_double_clicked {
                self.show_quick();
            }
        } else if event == NIN_BALLOONUSERCLICK && self.update_balloon {
            // Battery alerts share the balloon; only the update announcement opens the page.
            self.update_balloon = false;
            self.open_update_page();
        }
    }

    unsafe fn build_menu(&self) -> Option<(HMENU, Vec<TrayChoice>)> {
        let menu = CreatePopupMenu().ok()?;
        let model = self.model.lock().unwrap();
        let choices = TrayChoice::all(&model);
        if let Ok(display) = CreatePopupMenu() {
            for (index, (_, label)) in choices.iter().enumerate() {
                let label = wide(&label.replace('&', "&&"));
                let id = TRAY_CHOICE + index;
                let _ = AppendMenuW(display, MF_STRING, id, PCWSTR(label.as_ptr()));
            }
            let current = TrayChoice::current(&model.settings);
            let selected = choices.iter().position(|(choice, _)| *choice == current);
            let _ = CheckMenuRadioItem(
                display,
                TRAY_CHOICE as u32,
                (TRAY_CHOICE + choices.len() - 1) as u32,
                (TRAY_CHOICE + selected.unwrap_or(0)) as u32,
                MF_BYCOMMAND.0,
            );
            if AppendMenuW(menu, MF_POPUP, display.0 as usize, pw("&Tray icon")).is_err()
            {
                let _ = DestroyMenu(display);
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        if model.peers.is_empty() {
            let flags = MF_STRING | MF_DISABLED;
            let _ = AppendMenuW(menu, flags, 0, pw("No connected devices"));
        }
        for peer in model.peers.values() {
            let label = format!(
                "{}   {}   {} · {}",
                peer.saved.label().replace('&', "&&"),
                peer.battery_text(),
                peer.charge_text(),
                peer.status_text()
            );
            let _ = AppendMenuW(menu, MF_STRING, OPEN, PCWSTR(wide(&label).as_ptr()));
        }
        drop(model);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, OPEN, pw("&Open Device Battery"));
        let _ = AppendMenuW(menu, MF_STRING, ADD, pw("&Add device"));
        let _ = AppendMenuW(menu, MF_STRING, SETTINGS, pw("&Settings"));
        match &self.update_found {
            Some(version) => {
                let label = tf("&Update available: {0}…", &[version]);
                let _ = AppendMenuW(menu, MF_STRING, UPDATE_PAGE, PCWSTR(wide(&label).as_ptr()));
            }
            None => {
                let flags = if self.update_busy {
                    MF_STRING | MF_DISABLED
                } else {
                    MF_STRING
                };
                let _ = AppendMenuW(menu, flags, UPDATE_CHECK, pw("Check for &updates"));
            }
        }
        let _ = AppendMenuW(menu, MF_STRING, QUIT, pw("E&xit"));
        Some((
            menu,
            choices.into_iter().map(|(choice, _)| choice).collect(),
        ))
    }

    fn tray_choice(&mut self, choice: TrayChoice) {
        match self.change_settings(|settings| choice.apply(settings)) {
            Ok(()) => self.refresh(),
            Err(error) => report(error),
        }
    }
}

const OPEN: usize = 1;
const ADD: usize = 2;
const QUIT: usize = 3;
const SETTINGS: usize = 4;
const UPDATE_PAGE: usize = 5;
const UPDATE_CHECK: usize = 6;
/// First of the tray icon choices.
const TRAY_CHOICE: usize = 1000;

/// Opens the tray menu and waits for a choice. `App` is only borrowed while the menu is built,
/// so battery updates keep arriving while it is open.
pub(super) unsafe fn menu() {
    let Some((host, Some((menu, choices)))) = with_app(|app| (app.host, app.build_menu())) else {
        return;
    };
    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    // Without a foreground window the menu wouldn't close when the user clicks elsewhere.
    let _ = SetForegroundWindow(host);
    let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
    let selected = TrackPopupMenu(menu, flags, point.x, point.y, Some(0), host, None).0 as usize;
    let _ = PostMessageW(Some(host), WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    match selected {
        OPEN => post(App::show_main),
        ADD => post(|app| app.command(Command::Add)),
        SETTINGS => post(|app| app.command(Command::Settings)),
        UPDATE_PAGE => post(|app| app.open_update_page()),
        UPDATE_CHECK => post(|app| app.start_update_check(true)),
        QUIT => {
            let _ = slint::quit_event_loop();
        }
        _ => {
            let choice = selected
                .checked_sub(TRAY_CHOICE)
                .and_then(|row| choices.get(row));
            if let Some(choice) = choice.copied() {
                post(move |app| app.tray_choice(choice));
            }
        }
    }
}
