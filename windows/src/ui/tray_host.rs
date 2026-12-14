use super::*;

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

    pub(super) unsafe fn tray_freshness_timer(&self, artwork: Artwork) {
        // Only a displayed number needs an expiry wake-up while all windows are closed.
        if artwork.level.is_some() {
            SetTimer(Some(self.host), 2, 60_000, None);
        } else {
            let _ = KillTimer(Some(self.host), 2);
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

    pub(super) unsafe fn balloon(&mut self, title: &str, message: &str) {
        // A new balloon replaces the previous one; callers that announce an update set this again.
        self.update_balloon = false;
        let mut data = self.tray_data();
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
        copy_wide(&mut data.szInfoTitle, title);
        copy_wide(&mut data.szInfo, message);
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }

    pub(super) unsafe fn tray_menu(&mut self) {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let model = self.model.lock().unwrap();
        let addresses: Vec<_> = model.peers.keys().copied().collect();
        if let Ok(display) = CreatePopupMenu() {
            let _ = AppendMenuW(display, MF_STRING, 1000, pw("Battery outline (default)"));
            let _ = AppendMenuW(display, MF_STRING, 1001, pw("Show lowest battery level"));
            for (index, peer) in model.peers.values().enumerate() {
                let label = tf("Show {0} level as number", &[&peer.saved.label().replace('&', "&&")]);
                let _ = AppendMenuW(
                    display,
                    MF_STRING,
                    1002 + index,
                    PCWSTR(wide(&label).as_ptr()),
                );
            }
            let selected = match model.settings.tray_peer {
                Some(address) => addresses
                    .iter()
                    .position(|value| *value == address)
                    .map_or(1000, |index| 1002 + index as u32),
                None if model.settings.tray_lowest => 1001,
                None => 1000,
            };
            let _ = CheckMenuRadioItem(
                display,
                1000,
                1001 + addresses.len() as u32,
                selected,
                MF_BYCOMMAND.0,
            );
            if AppendMenuW(menu, MF_POPUP, display.0 as usize, pw("&Tray icon")).is_err()
            {
                let _ = DestroyMenu(display);
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        if model.peers.is_empty() {
            let _ = AppendMenuW(
                menu,
                MF_STRING | MF_DISABLED,
                10,
                pw("No connected devices"),
            );
        }
        for (index, peer) in model.peers.values().enumerate() {
            let label = format!(
                "{}   {}   {} · {}",
                peer.saved.label().replace('&', "&&"),
                peer.battery_text(),
                peer.charge_text(),
                peer.status_text()
            );
            let _ = AppendMenuW(menu, MF_STRING, 20 + index, PCWSTR(wide(&label).as_ptr()));
        }
        drop(model);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 1, pw("&Open Device Battery"));
        let _ = AppendMenuW(menu, MF_STRING, 2, pw("&Add device"));
        let _ = AppendMenuW(menu, MF_STRING, 4, pw("&Settings"));
        match &self.update_found {
            Some(version) => {
                let label = tf("&Update available: {0}…", &[version]);
                let _ = AppendMenuW(menu, MF_STRING, 5, PCWSTR(wide(&label).as_ptr()));
            }
            None => {
                let flags = if self.update_busy { MF_STRING | MF_DISABLED } else { MF_STRING };
                let _ = AppendMenuW(menu, flags, 6, pw("Check for &updates"));
            }
        }
        let _ = AppendMenuW(menu, MF_STRING, 3, pw("E&xit"));
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(self.host);
        let selected = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            Some(0),
            self.host,
            None,
        )
        .0;
        let _ = PostMessageW(Some(self.host), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match selected {
            1000..=1017 => {
                let tray_peer = match selected {
                    1000 | 1001 => None,
                    _ => addresses.get(selected as usize - 1002).copied(),
                };
                if let Err(error) = self.change_settings(|settings| {
                    settings.tray_lowest = selected == 1001;
                    settings.tray_peer = tray_peer;
                }) {
                    fatal(&error);
                } else {
                    self.refresh();
                }
            }
            1 | 20..=35 => {
                let _ = self.show_main();
            }
            2 => {
                let _ = self.show_main();
                self.open_dialog(Kind::Add);
            }
            3 => {
                PostQuitMessage(0);
            }
            4 => {
                let _ = self.show_main();
                self.open_dialog(Kind::Settings);
            }
            5 => self.open_update_page(),
            6 => self.start_update_check(true),
            _ => {}
        }
    }
}
