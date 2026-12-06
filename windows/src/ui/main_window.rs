use super::*;

impl App {
    pub(super) unsafe fn device_list(&mut self, parent: HWND) -> HWND {
        let list = self.control(
            parent,
            WC_LISTVIEWW,
            t("Device Battery"),
            WS_TABSTOP
                | WINDOW_STYLE(
                    LVS_REPORT
                        | LVS_SINGLESEL
                        | LVS_SHOWSELALWAYS
                        | LVS_NOCOLUMNHEADER
                        | LVS_SHAREIMAGELISTS,
                ),
            LIST,
        );
        send(
            list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            WPARAM(0),
            LPARAM((LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP) as isize),
        );
        let mut name = wide(t("Device Battery"));
        let column = LVCOLUMNW {
            mask: LVCF_TEXT | LVCF_WIDTH,
            pszText: windows::core::PWSTR(name.as_mut_ptr()),
            cx: self.s(500),
            ..Default::default()
        };
        send(
            list,
            LVM_INSERTCOLUMNW,
            WPARAM(0),
            LPARAM(&column as *const _ as isize),
        );
        if self.row_images.is_invalid() {
            self.row_images = ImageList_Create(1, self.s(ROW_HEIGHT), ILC_COLOR32, 1, 1);
        }
        send(
            list,
            LVM_SETIMAGELIST,
            WPARAM(LVSIL_SMALL as usize),
            LPARAM(self.row_images.0),
        );
        send(
            list,
            LVM_SETBKCOLOR,
            WPARAM(0),
            LPARAM(self.theme.background.0 as isize),
        );
        send(
            list,
            LVM_SETTEXTCOLOR,
            WPARAM(0),
            LPARAM(self.theme.text.0 as isize),
        );
        list
    }

    pub(super) unsafe fn show_main(&mut self) -> windows::core::Result<()> {
        if !self.quick.is_invalid() {
            let _ = ShowWindow(self.quick, SW_HIDE);
            let _ = KillTimer(Some(self.quick), 1);
        }
        if !self.main.is_invalid() {
            let _ = ShowWindow(self.main, SW_RESTORE);
            let _ = SetForegroundWindow(self.main);
            SetTimer(Some(self.main), 1, 10_000, None);
            self.refresh();
            return Ok(());
        }
        self.main = CreateWindowExW(
            WS_EX_CONTROLPARENT,
            CLASS,
            if self.preview {
                pw("NearLink · Preview")
            } else {
                w!("NearLink")
            },
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            960,
            570,
            None,
            None,
            Some(self.instance),
            None,
        )?;
        SetWindowLongPtrW(self.main, GWLP_USERDATA, self.callback as isize);
        self.dpi = GetDpiForWindow(self.main);
        self.update_font();
        self.control(
            self.main,
            w!("STATIC"),
            t("Device Battery"),
            WINDOW_STYLE::default(),
            300,
        );
        self.control(
            self.main,
            w!("STATIC"),
            t("Check the battery of nearby phones and tablets."),
            WINDOW_STYLE::default(),
            301,
        );
        for (text, id) in [
            (t("&Add device"), ADD),
            (t("&Reconnect"), RETRY),
            (t("&Stop receiving"), STOP),
            (t("&Nickname"), ALIAS),
            (t("Re&move from list"), FORGET),
            (t("S&ettings"), SETTINGS),
            (t("Device a&ctions"), ACTIONS),
        ] {
            self.button(self.main, text, id);
        }
        self.list = self.device_list(self.main);
        self.control(self.main,w!("STATIC"),t("No connected devices.\r\nOn Android NearLink, tap Prepare to connect, then add the device."),WINDOW_STYLE(SS_CENTER),305);
        self.theme.window(self.main);
        send(
            GetDlgItem(Some(self.main), 300)?,
            WM_SETFONT,
            WPARAM(self.heading.0 as usize),
            LPARAM(1),
        );
        self.info = self.control(self.main, w!("STATIC"), "", WINDOW_STYLE::default(), 303);
        self.control(
            self.main,
            w!("STATIC"),
            if self.preview {
                t("Preview · Sample devices, no BLE reception")
            } else {
                t("NearLink keeps receiving from the tray when you close this window.")
            },
            WINDOW_STYLE::default(),
            304,
        );
        self.fit_window(self.main, 720, 760);
        self.layout();
        self.refresh();
        let _ = PostMessageW(Some(self.host), REDRAW, WPARAM(0), LPARAM(0));
        SetTimer(Some(self.main), 1, 10_000, None);
        let _ = ShowWindow(self.main, SW_SHOW);
        let _ = SetForegroundWindow(self.main);
        let _ = SetFocus(Some(GetDlgItem(Some(self.main), ADD as i32)?));
        Ok(())
    }

    pub(super) unsafe fn show_quick(&mut self) -> windows::core::Result<()> {
        if self.quick.is_invalid() {
            if self.font.is_invalid() {
                self.update_font();
            }
            self.quick = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
                CLASS,
                if self.preview {
                    pw("NearLink · Preview")
                } else {
                    w!("NearLink")
                },
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                self.s(430),
                self.s(520),
                Some(self.host),
                None,
                Some(self.instance),
                None,
            )?;
            SetWindowLongPtrW(self.quick, GWLP_USERDATA, self.callback as isize);
            self.dpi = GetDpiForWindow(self.quick);
            self.update_font();
            self.resize_rows();
            self.quick_list = self.device_list(self.quick);
            self.control(self.quick,w!("STATIC"),t("No connected devices.\r\nOn Android NearLink, tap Prepare to connect, then add the device."),WINDOW_STYLE(SS_CENTER),305);
            self.button(self.quick, t("&Add device"), ADD);
            self.button(self.quick, t("&Open details"), OPEN_MAIN);
        }
        self.theme.window(self.quick);
        let count = self.model.lock().unwrap().peers.len().clamp(1, 6) as i32;
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        let width = self.s(430).min(work.right - work.left);
        let height = self.s(count * ROW_HEIGHT + 80).min(work.bottom - work.top);
        let x = (point.x - width / 2).clamp(work.left, (work.right - width).max(work.left));
        let y = (point.y - height).clamp(work.top, (work.bottom - height).max(work.top));
        let _ = SetWindowPos(
            self.quick,
            Some(HWND_TOPMOST),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE,
        );
        self.layout();
        self.refresh();
        let _ = PostMessageW(Some(self.host), REDRAW, WPARAM(0), LPARAM(0));
        SetTimer(Some(self.quick), 1, 10_000, None);
        // App is borrowed here, so any paint during ShowWindow takes the default (light) path.
        // Keep the window cloaked until the REDRAW handler repaints it with the app theme.
        theme::cloak(self.quick, true);
        let _ = ShowWindow(self.quick, SW_SHOW);
        let _ = SetForegroundWindow(self.quick);
        let _ = SetFocus(Some(self.quick_list));
        Ok(())
    }

    pub(super) unsafe fn device_menu(&mut self) {
        if self.selected().is_none() {
            return;
        }
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        for (id, label) in [
            (RETRY, t("&Reconnect")),
            (STOP, t("&Stop receiving")),
            (ALIAS, t("&Nickname")),
            (FORGET, t("Re&move from list")),
        ] {
            let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(wide(label).as_ptr()));
        }
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        // A keyboard context menu belongs next to the focused list row.
        if GetFocus() == self.list {
            let mut rect = RECT::default();
            let _ = GetWindowRect(self.list, &mut rect);
            point = POINT {
                x: rect.left + self.s(32),
                y: rect.top + self.s(32),
            };
        }
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            Some(0),
            self.main,
            None,
        )
        .0 as usize;
        let _ = DestroyMenu(menu);
        self.command(self.main, id, 0);
    }

    pub(super) unsafe fn selected(&self) -> Option<u64> {
        if self.main.is_invalid() {
            return None;
        }
        let row = send(
            self.list,
            LVM_GETNEXTITEM,
            WPARAM(usize::MAX),
            LPARAM(LVNI_SELECTED as isize),
        )
        .0;
        if row < 0 {
            None
        } else {
            self.rows.get(row as usize).copied()
        }
    }

    pub(super) unsafe fn selection(&self) {
        let model = self.model.lock().unwrap();
        let peer = self
            .selected()
            .and_then(|address| model.peers.get(&address));
        for id in [RETRY, STOP, ALIAS, FORGET, ACTIONS] {
            let enabled = peer.is_some_and(|p| id != STOP || p.state != State::Stopped);
            enable_if_changed(
                GetDlgItem(Some(self.main), id as i32).unwrap_or_default(),
                enabled,
            );
        }
        let detail = peer.map(|peer| {
            if peer.stale() { t("This value hasn't been updated for over 15 minutes. If the battery doesn't change, the received time can get old.").into() }
            else if peer.confirmed_unchanged() { t("The battery hasn't changed, so the received time is old, but a recent connection check succeeded and this is the current value.").into() }
            else if !peer.detail.is_empty() { peer.detail.clone() }
            else if peer.state != State::Connected && peer.updated.is_some() { t("This is the last level received and may differ from the current value.").into() }
            else { t("The value updates automatically when the battery changes. The last received time is based on battery data reception.").into() }
        }).unwrap_or_else(|| if model.message.is_empty() { t("Select a device to see its connection status.").into() } else { model.message.clone() });
        set_text_if_changed(self.info, &detail);
    }

    pub(super) unsafe fn refresh(&mut self) {
        let learned = {
            let mut model = self.model.lock().unwrap();
            if model.dirty {
                model.dirty = false;
                Some(model.settings.clone())
            } else {
                None
            }
        };
        if let Some(settings) = learned
            && let Err(error) = self.persist(&settings)
        {
            self.model.lock().unwrap().message = error;
        }
        self.update_tray_icon();
        for (parent, list) in [(self.main, self.list), (self.quick, self.quick_list)] {
            if parent.is_invalid() {
                continue;
            }
            let selected = send(
                list,
                LVM_GETNEXTITEM,
                WPARAM(usize::MAX),
                LPARAM(LVNI_SELECTED as isize),
            )
            .0;
            let address = if selected >= 0 {
                self.rows.get(selected as usize).copied()
            } else {
                None
            };
            let top = send(list, LVM_GETTOPINDEX, WPARAM(0), LPARAM(0)).0;
            SetWindowLongPtrW(parent, GWLP_USERDATA, 0);
            let model = self.model.lock().unwrap();
            let next: Vec<_> = model.peers.keys().copied().collect();
            let rebuild = send(list, LVM_GETITEMCOUNT, WPARAM(0), LPARAM(0)).0 as usize
                != next.len()
                || self.rows != next;
            if rebuild {
                send(list, WM_SETREDRAW, WPARAM(0), LPARAM(0));
                send(list, LVM_DELETEALLITEMS, WPARAM(0), LPARAM(0));
            }
            let count = send(list, LVM_GETITEMCOUNT, WPARAM(0), LPARAM(0)).0 as usize;
            for (row, peer) in model.peers.values().enumerate() {
                let mut label = wide(&peer.accessible_text());
                if !rebuild {
                    let mut current = vec![0; label.len() + 1];
                    let mut item = LVITEMW {
                        pszText: windows::core::PWSTR(current.as_mut_ptr()),
                        cchTextMax: current.len() as i32,
                        ..Default::default()
                    };
                    let length = send(
                        list,
                        LVM_GETITEMTEXTW,
                        WPARAM(row),
                        LPARAM(&mut item as *mut _ as isize),
                    )
                    .0 as usize;
                    if current[..length] == label[..label.len() - 1] {
                        continue;
                    }
                }
                let item = LVITEMW {
                    mask: LVIF_TEXT,
                    iItem: row as i32,
                    pszText: windows::core::PWSTR(label.as_mut_ptr()),
                    ..Default::default()
                };
                send(
                    list,
                    if row >= count {
                        LVM_INSERTITEMW
                    } else {
                        LVM_SETITEMTEXTW
                    },
                    WPARAM(if row >= count { 0 } else { row }),
                    LPARAM(&item as *const _ as isize),
                );
                if rebuild && address == Some(peer.saved.address) {
                    let item = LVITEMW {
                        stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
                        state: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
                        ..Default::default()
                    };
                    send(
                        list,
                        LVM_SETITEMSTATE,
                        WPARAM(row),
                        LPARAM(&item as *const _ as isize),
                    );
                }
            }
            // Keep the same top row while refreshing the accessible strings.
            if rebuild && top >= 0 && (top as usize) < next.len() {
                send(list, LVM_ENSUREVISIBLE, WPARAM(top as usize), LPARAM(0));
            }
            if rebuild {
                send(list, WM_SETREDRAW, WPARAM(1), LPARAM(0));
                let _ = InvalidateRect(Some(list), None, false);
            }
            // Apply visibility after WM_SETREDRAW(TRUE), which adds WS_VISIBLE.
            let _ = ShowWindow(list, if next.is_empty() { SW_HIDE } else { SW_SHOWNA });
            if let Ok(empty) = GetDlgItem(Some(parent), 305) {
                let _ = ShowWindow(empty, if next.is_empty() { SW_SHOWNA } else { SW_HIDE });
            }
            drop(model);
            SetWindowLongPtrW(parent, GWLP_USERDATA, self.callback as isize);
        }
        self.rows = self.model.lock().unwrap().peers.keys().copied().collect();
        if !self.main.is_invalid() {
            self.selection();
        }
        self.refresh_dialog();
    }

    pub(super) unsafe fn command(&mut self, hwnd: HWND, id: usize, notification: u16) {
        if hwnd == self.quick && id == 2 {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = KillTimer(Some(hwnd), 1);
            return;
        }
        if self
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.hwnd == hwnd)
        {
            match id {
                CANCEL | 2 => self.close_dialog(),
                SEARCH => {
                    if !self.preview {
                        self.engine.scan();
                    }
                }
                BT_SETTINGS => {
                    ShellExecuteW(
                        Some(hwnd),
                        w!("open"),
                        w!("ms-settings:bluetooth"),
                        None,
                        None,
                        SW_SHOWNORMAL,
                    );
                }
                CONNECT | 1 if matches!(self.dialog.as_ref().map(|d| &d.kind), Some(Kind::Add)) => {
                    self.connect_selected()
                }
                SAVE | 1 => self.save_dialog(),
                LIST if notification as u32 == LBN_SELCHANGE => self.refresh_dialog(),
                CHECK_NOW => self.start_update_check(true),
                _ => {}
            }
            return;
        }
        match id {
            ADD => {
                let _ = self.show_main();
                self.open_dialog(Kind::Add);
            }
            SETTINGS => {
                let _ = self.show_main();
                self.open_dialog(Kind::Settings);
            }
            OPEN_MAIN => {
                let _ = self.show_main();
                self.open_dialog(Kind::Settings);
            }
            QUIT => PostQuitMessage(0),
            ACTIONS => self.device_menu(),
            RETRY => self.set_enabled(true),
            STOP => self.set_enabled(false),
            ALIAS => {
                if let Some(address) = self.selected() {
                    self.open_dialog(Kind::Alias(address));
                }
            }
            FORGET => self.forget(),
            _ => {}
        }
    }

    pub(super) unsafe fn forget(&mut self) {
        let Some(address) = self.selected() else {
            return;
        };
        let mut settings = self.model.lock().unwrap().settings.clone();
        let label = settings
            .peers
            .iter()
            .find(|peer| peer.address == address)
            .map(|peer| peer.label().to_string())
            .unwrap_or_default();
        let message = tf(
            "Remove {0} from this PC's list?\nWindows pairing is kept. To also stop Android from sending, stop the connection in the Android app.",
            &[&label],
        );
        if MessageBoxW(
            Some(self.main),
            PCWSTR(wide(&message).as_ptr()),
            pw("Remove device"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
        settings.peers.retain(|peer| peer.address != address);
        if settings.tray_peer == Some(address) {
            settings.tray_peer = None;
        }
        if let Err(error) = self.persist(&settings) {
            fatal(&error);
            return;
        }
        self.engine.stop(address);
        {
            let mut model = self.model.lock().unwrap();
            model.settings = settings;
            model.peers.remove(&address);
        }
        self.refresh();
    }

    pub(super) unsafe fn set_enabled(&mut self, enabled: bool) {
        let Some(address) = self.selected() else {
            return;
        };
        let mut settings = self.model.lock().unwrap().settings.clone();
        if let Some(peer) = settings.peers.iter_mut().find(|p| p.address == address) {
            peer.enabled = enabled;
        }
        if let Err(error) = self.persist(&settings) {
            fatal(&error);
            return;
        }
        {
            let mut model = self.model.lock().unwrap();
            model.settings = settings;
            if let Some(peer) = model.peers.get_mut(&address) {
                peer.saved.enabled = enabled;
            }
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
