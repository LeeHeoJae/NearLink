use super::*;
use super::startup::{set_startup, startup_enabled};
use crate::config::{MAX_LOW_THRESHOLD, MIN_LOW_THRESHOLD};

/// Discovery rows say when a device is already on this PC's list, so it is not added twice.
fn discovered_label(model: &Model, peer: &crate::model::Discovered) -> String {
    match model.peers.get(&peer.address) {
        Some(saved) if saved.saved.enabled => tf("{0} · Already added", &[&peer.name]),
        Some(_) => tf("{0} · Added, receiving stopped", &[&peer.name]),
        None => peer.name.clone(),
    }
}

impl App {
    pub(super) unsafe fn close_dialog(&mut self) {
        if let Some(dialog) = self.dialog.take() {
            self.engine.cancel_scan();
            self.model.lock().unwrap().scanning = false;
            let _ = EnableWindow(self.main, true);
            let _ = DestroyWindow(dialog.hwnd);
            let _ = SetForegroundWindow(self.main);
        }
    }

    pub(super) unsafe fn open_dialog(&mut self, kind: Kind) {
        if let Some(dialog) = &self.dialog {
            let _ = SetForegroundWindow(dialog.hwnd);
            return;
        }
        if self.font.is_invalid() {
            self.update_font();
        }
        let title = match kind {
            Kind::Add => t("Add device"),
            Kind::Alias(_) => t("Device nickname"),
            Kind::Settings => t("Settings"),
        };
        let height = match kind {
            Kind::Add => 450,
            Kind::Settings => 390,
            Kind::Alias(_) => 300,
        };
        let hwnd = match CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
            CLASS,
            PCWSTR(wide(title).as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            self.s(600),
            self.s(height),
            Some(self.main),
            None,
            Some(self.instance),
            None,
        ) {
            Ok(hwnd) => hwnd,
            Err(error) => {
                fatal(&error.to_string());
                return;
            }
        };
        let info = self.control(hwnd, w!("STATIC"), "", WINDOW_STYLE::default(), 300);
        let mut list = HWND::default();
        let mut input = HWND::default();
        match kind {
            Kind::Add => {
                self.place(info, 20, 18, 545, 52);
                let _ = SetWindowTextW(
                    info,
                    pw("On Android NearLink, tap Prepare to connect.\r\nSelect the discovered device and connect to start pairing."),
                );
                list = self.control(
                    hwnd,
                    w!("LISTBOX"),
                    "",
                    WS_BORDER
                        | WS_VSCROLL
                        | WS_TABSTOP
                        | WINDOW_STYLE(LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32),
                    LIST,
                );
                self.place(list, 20, 82, 545, 190);
                self.place(self.button(hwnd, t("&Rescan"), SEARCH), 20, 288, 122, 34);
                self.place(
                    self.button(hwnd, t("&Bluetooth settings"), BT_SETTINGS),
                    150,
                    288,
                    162,
                    34,
                );
                self.place(
                    self.button(hwnd, t("&Connect selected device"), CONNECT),
                    320,
                    288,
                    245,
                    34,
                );
                let status =
                    self.control(hwnd, w!("STATIC"), t("Searching…"), WINDOW_STYLE::default(), 301);
                self.place(status, 20, 335, 545, 65);
            }
            Kind::Alias(address) => {
                self.place(info, 20, 20, 545, 50);
                let _ = SetWindowTextW(
                    info,
                    pw("&Nickname\r\nLeave it empty to use the Bluetooth device name."),
                );
                input = self.control(
                    hwnd,
                    w!("EDIT"),
                    "",
                    WS_BORDER | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                    INPUT,
                );
                send(input, EM_SETLIMITTEXT, WPARAM(48), LPARAM(0));
                if let Some(peer) = self.model.lock().unwrap().peers.get(&address) {
                    let _ = SetWindowTextW(input, PCWSTR(wide(&peer.saved.alias).as_ptr()));
                }
                self.place(input, 20, 82, 545, 32);
                self.place(self.button(hwnd, t("&Save"), SAVE), 350, 172, 100, 34);
                self.place(self.button(hwnd, t("Cancel"), CANCEL), 465, 172, 100, 34);
            }
            Kind::Settings => {
                self.place(info, 20, 16, 545, 24);
                let _ = SetWindowTextW(info, pw("Notifications and startup"));
                let model = self.model.lock().unwrap();
                let settings = &model.settings;
                let alerts = self.control(
                    hwnd,
                    w!("BUTTON"),
                    t("&Low battery alert"),
                    WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                    ALERTS,
                );
                self.place(alerts, 20, 54, 205, 28);
                set_checked(alerts, settings.notifications);
                // Screen readers name an edit box after the static text just before it; the
                // checkbox beside it is not one, so a hidden label gives the box its name.
                let name = self.control(hwnd, w!("STATIC"), t("Low battery threshold (%)"), WINDOW_STYLE::default(), 305);
                let _ = ShowWindow(name, SW_HIDE);
                input = self.control(
                    hwnd,
                    w!("EDIT"),
                    &settings.low_threshold.to_string(),
                    WS_BORDER | WS_TABSTOP | WINDOW_STYLE(ES_NUMBER as u32),
                    INPUT,
                );
                self.place(input, 230, 54, 50, 28);
                let unit = self.control(
                    hwnd,
                    w!("STATIC"),
                    t("% or below · Not while charging"),
                    WINDOW_STYLE::default(),
                    301,
                );
                self.place(unit, 288, 58, 277, 26);
                let full = self.control(
                    hwnd,
                    w!("BUTTON"),
                    t("Notify when &fully charged (100%)"),
                    WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                    FULL,
                );
                self.place(full, 20, 94, 400, 28);
                set_checked(full, settings.full_notifications);
                let startup = self.control(
                    hwnd,
                    w!("BUTTON"),
                    t("Start in the tray when I sign in to &Windows"),
                    WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                    STARTUP,
                );
                self.place(startup, 20, 134, 510, 28);
                set_checked(startup, startup_enabled());
                let updates = self.control(
                    hwnd,
                    w!("BUTTON"),
                    t("Check for &updates automatically"),
                    WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                    UPDATES,
                );
                self.place(updates, 20, 174, 380, 28);
                set_checked(updates, settings.check_updates);
                self.place(self.button(hwnd, t("Check &now"), CHECK_NOW), 410, 171, 155, 34);
                // The label precedes the drop-down so its mnemonic focuses the drop-down.
                let label =
                    self.control(hwnd, w!("STATIC"), t("&Tray icon"), WINDOW_STYLE::default(), 302);
                self.place(label, 20, 222, 150, 24);
                let tray = self.control(
                    hwnd,
                    w!("COMBOBOX"),
                    "",
                    WS_TABSTOP | WS_VSCROLL | WINDOW_STYLE(CBS_DROPDOWNLIST as u32),
                    TRAY_ICON,
                );
                self.place(tray, 180, 218, 385, 200);
                if self.theme.dark && !self.theme.contrast {
                    let _ = SetWindowTheme(tray, w!("DarkMode_CFD"), None);
                }
                let mut choices = vec![
                    (t("Battery outline (default)").to_string(), TRAY_OUTLINE),
                    (t("Show lowest battery level").to_string(), TRAY_LOWEST),
                ];
                for (address, peer) in &model.peers {
                    let label = tf("Show {0} level as number", &[&peer.saved.label()]);
                    choices.push((label, *address as isize));
                }
                let current = match settings.tray_peer {
                    Some(address) => address as isize,
                    None if settings.tray_lowest => TRAY_LOWEST,
                    None => TRAY_OUTLINE,
                };
                let mut selected = 0;
                for (index, (label, data)) in choices.iter().enumerate() {
                    send(tray, CB_ADDSTRING, WPARAM(0), LPARAM(wide(label).as_ptr() as isize));
                    send(tray, CB_SETITEMDATA, WPARAM(index), LPARAM(*data));
                    if *data == current {
                        selected = index;
                    }
                }
                send(tray, CB_SETCURSEL, WPARAM(selected), LPARAM(0));
                self.place(self.button(hwnd, t("&Save"), SAVE), 350, 292, 100, 34);
                self.place(self.button(hwnd, t("Cancel"), CANCEL), 465, 292, 100, 34);
            }
        }
        let scan = matches!(kind, Kind::Add);
        self.dialog = Some(Dialog {
            hwnd,
            kind,
            list,
            input,
        });
        self.layout_dialog();
        self.theme.window(hwnd);
        let _ = EnableWindow(self.main, false);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, self.callback as isize);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        if !input.is_invalid() {
            let _ = SetFocus(Some(input));
        } else if !list.is_invalid() {
            let _ = SetFocus(Some(list));
        }
        if scan && !self.preview {
            self.engine.scan();
        }
        self.refresh_dialog();
        let _ = PostMessageW(Some(self.host), REDRAW, WPARAM(0), LPARAM(0));
    }

    pub(super) unsafe fn refresh_dialog(&self) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        if !matches!(dialog.kind, Kind::Add) {
            return;
        }
        let model = self.model.lock().unwrap();
        let selected = send(dialog.list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        let count = send(dialog.list, LB_GETCOUNT, WPARAM(0), LPARAM(0)).0;
        let changed = count != model.discovered.len() as isize
            || model.discovered.iter().enumerate().any(|(row, peer)| {
                let length = send(dialog.list, LB_GETTEXTLEN, WPARAM(row), LPARAM(0)).0;
                if length < 0 {
                    return true;
                }
                let mut text = vec![0; length as usize + 1];
                send(
                    dialog.list,
                    LB_GETTEXT,
                    WPARAM(row),
                    LPARAM(text.as_mut_ptr() as isize),
                );
                text != wide(&discovered_label(&model, peer))
            });
        if changed {
            send(dialog.list, WM_SETREDRAW, WPARAM(0), LPARAM(0));
            send(dialog.list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
            for peer in &model.discovered {
                send(
                    dialog.list,
                    LB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(wide(&discovered_label(&model, peer)).as_ptr() as isize),
                );
            }
            if selected >= 0 {
                send(
                    dialog.list,
                    LB_SETCURSEL,
                    WPARAM(selected as usize),
                    LPARAM(0),
                );
            }
            send(dialog.list, WM_SETREDRAW, WPARAM(1), LPARAM(0));
            let _ = InvalidateRect(Some(dialog.list), None, true);
        }
        enable_if_changed(
            GetDlgItem(Some(dialog.hwnd), SEARCH as i32).unwrap_or_default(),
            !model.scanning,
        );
        enable_if_changed(
            GetDlgItem(Some(dialog.hwnd), CONNECT as i32).unwrap_or_default(),
            selected >= 0 && (selected as usize) < model.discovered.len(),
        );
        let status = if model.scanning {
            tf(
                "Looking for devices… {0} found · The search ends in 15 seconds.",
                &[&model.discovered.len()],
            )
        } else if !model.message.is_empty() {
            model.message.clone()
        } else {
            tn(
                "Found {0} device. Select a device to connect.",
                "Found {0} devices. Select a device to connect.",
                model.discovered.len(),
            )
        };
        set_text_if_changed(
            GetDlgItem(Some(dialog.hwnd), 301).unwrap_or_default(),
            &status,
        );
    }

    pub(super) unsafe fn connect_selected(&mut self) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        let index = send(dialog.list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
        if index < 0 {
            return;
        }
        let candidate = self
            .model
            .lock()
            .unwrap()
            .discovered
            .get(index as usize)
            .cloned();
        let Some(candidate) = candidate else {
            return;
        };
        // Only this thread adds peers, so the limit checked here still holds in the change below.
        let full = {
            let peers = &self.model.lock().unwrap().settings.peers;
            peers.len() >= 16 && !peers.iter().any(|peer| peer.address == candidate.address)
        };
        if full {
            warn(
                dialog.hwnd,
                t("You can add up to 16 devices. Remove an unused device first."),
            );
            return;
        }
        if let Err(error) = self.change_settings(|settings| {
            if !settings
                .peers
                .iter()
                .any(|peer| peer.address == candidate.address)
            {
                settings.peers.push(SavedPeer::new(
                    candidate.address,
                    candidate.name.clone(),
                    candidate.random_address,
                ));
            }
            if let Some(peer) = settings
                .peers
                .iter_mut()
                .find(|p| p.address == candidate.address)
            {
                peer.enabled = true;
            }
        }) {
            fatal(&error);
            return;
        }
        {
            let mut model = self.model.lock().unwrap();
            let saved = model
                .settings
                .peers
                .iter()
                .find(|p| p.address == candidate.address)
                .unwrap()
                .clone();
            model
                .peers
                .entry(candidate.address)
                .and_modify(|p| p.saved = saved.clone())
                .or_insert_with(|| Peer::new(saved));
        }
        self.close_dialog();
        self.engine.start(candidate.address, true);
        self.refresh();
    }

    pub(super) unsafe fn save_dialog(&mut self) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        // Read every control first; the change itself runs under the model lock.
        let change: Box<dyn FnOnce(&mut config::Settings)> = match dialog.kind {
            Kind::Alias(address) => {
                let alias = control_text(dialog.input)
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect::<String>();
                Box::new(move |settings| {
                    if let Some(peer) = settings
                        .peers
                        .iter_mut()
                        .find(|peer| peer.address == address)
                    {
                        peer.alias = alias;
                    }
                })
            }
            Kind::Settings => {
                let threshold = control_text(dialog.input).trim().parse::<u8>();
                let Ok(threshold @ MIN_LOW_THRESHOLD..=MAX_LOW_THRESHOLD) = threshold else {
                    warn(dialog.hwnd, t("Enter a number from 5 to 50 for the low battery threshold."));
                    let _ = SetFocus(Some(dialog.input));
                    return;
                };
                let notifications =
                    checked(GetDlgItem(Some(dialog.hwnd), ALERTS as i32).unwrap_or_default());
                let full_notifications =
                    checked(GetDlgItem(Some(dialog.hwnd), FULL as i32).unwrap_or_default());
                let check_updates =
                    checked(GetDlgItem(Some(dialog.hwnd), UPDATES as i32).unwrap_or_default());
                let tray = GetDlgItem(Some(dialog.hwnd), TRAY_ICON as i32).unwrap_or_default();
                let index = send(tray, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                let tray_choice = (index >= 0)
                    .then(|| send(tray, CB_GETITEMDATA, WPARAM(index as usize), LPARAM(0)).0);
                let startup =
                    checked(GetDlgItem(Some(dialog.hwnd), STARTUP as i32).unwrap_or_default());
                if !self.preview
                    && startup != startup_enabled()
                    && let Err(error) = set_startup(startup)
                {
                    fatal(&error);
                    return;
                }
                Box::new(move |settings| {
                    settings.notifications = notifications;
                    settings.full_notifications = full_notifications;
                    settings.low_threshold = threshold;
                    settings.check_updates = check_updates;
                    if let Some(data) = tray_choice {
                        settings.tray_lowest = data == TRAY_LOWEST;
                        settings.tray_peer = (data > 0).then_some(data as u64);
                    }
                })
            }
            Kind::Add => return,
        };
        if let Err(error) = self.change_settings(change) {
            fatal(&error);
            return;
        }
        self.close_dialog();
        self.refresh();
    }
}
