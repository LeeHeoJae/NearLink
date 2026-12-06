use super::*;

impl App {
    pub(super) unsafe fn work_area(&self, hwnd: HWND) -> RECT {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }

    pub(super) unsafe fn fit_window(&self, hwnd: HWND, width: i32, height: i32) {
        let work = self.work_area(hwnd);
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let width = self.s(width).min(work.right - work.left);
        let height = self.s(height).min(work.bottom - work.top);
        let x = rect
            .left
            .clamp(work.left, (work.right - width).max(work.left));
        let y = rect
            .top
            .clamp(work.top, (work.bottom - height).max(work.top));
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }

    pub(super) fn s(&self, value: i32) -> i32 {
        (value * self.dpi as i32 * self.text_scale as i32 + 4800) / 9600
    }

    pub(super) unsafe fn control(
        &self,
        parent: HWND,
        class: PCWSTR,
        text: &str,
        style: WINDOW_STYLE,
        id: usize,
    ) -> HWND {
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            PCWSTR(wide(text).as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            Some(parent),
            Some(HMENU(id as *mut _)),
            Some(self.instance),
            None,
        )
        .unwrap_or_default();
        send(hwnd, WM_SETFONT, WPARAM(self.font.0 as usize), LPARAM(1));
        hwnd
    }

    pub(super) unsafe fn button(&self, parent: HWND, text: &str, id: usize) -> HWND {
        self.control(
            parent,
            w!("BUTTON"),
            text,
            WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
            id,
        )
    }

    pub(super) unsafe fn place(&self, hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
        let _ = MoveWindow(
            hwnd,
            self.s(x),
            self.s(y),
            self.s(width),
            self.s(height),
            true,
        );
    }

    pub(super) unsafe fn layout(&self) {
        for (hwnd, list, quick) in [
            (self.main, self.list, false),
            (self.quick, self.quick_list, true),
        ] {
            if hwnd.is_invalid() {
                continue;
            }
            let mut bounds = RECT::default();
            let _ = GetClientRect(hwnd, &mut bounds);
            let width = bounds.right * 9600 / (self.dpi * self.text_scale) as i32;
            let height = bounds.bottom * 9600 / (self.dpi * self.text_scale) as i32;
            let item = |id| GetDlgItem(Some(hwnd), id).unwrap_or_default();
            if quick {
                self.place(list, 8, 8, width - 16, (height - 64).max(80));
                self.place(
                    item(305),
                    24,
                    8 + (height - 64).max(80) / 2 - 36,
                    width - 48,
                    72,
                );
                self.place(item(ADD as i32), 12, height - 48, 110, 36);
                self.place(item(OPEN_MAIN as i32), width - 122, height - 48, 110, 36);
            } else {
                let compact = height < 520;
                let menu_actions = compact && height < 400;
                for id in [301, 303, 304] {
                    let _ = ShowWindow(item(id), if compact { SW_HIDE } else { SW_SHOW });
                }
                let _ = ShowWindow(
                    item(ACTIONS as i32),
                    if menu_actions { SW_SHOW } else { SW_HIDE },
                );
                for id in [RETRY, STOP, ALIAS, FORGET] {
                    let _ = ShowWindow(
                        item(id as i32),
                        if menu_actions { SW_HIDE } else { SW_SHOW },
                    );
                }
                if compact {
                    self.place(item(300), 24, 12, width - 48, 34);
                    self.place(item(ADD as i32), 24, 58, 120, 34);
                    self.place(item(SETTINGS as i32), width - 112, 58, 88, 34);
                    let extra = if !menu_actions && width < 610 { 42 } else { 0 };
                    let list_height = (height - 166 - extra).max(64);
                    self.place(list, 16, 106, width - 32, list_height);
                    self.place(item(305), 24, 106 + list_height / 2 - 36, width - 48, 72);
                    let mut x = 24;
                    let mut y = height - 44 - extra;
                    for (id, size) in [(RETRY, 110), (STOP, 110), (ALIAS, 80), (FORGET, 142)] {
                        if x + size > width - 16 {
                            x = 24;
                            y += 42;
                        }
                        self.place(item(id as i32), x, y, size, 34);
                        x += size + 8;
                    }
                    self.place(item(ACTIONS as i32), 24, height - 44, 142, 34);
                    send(
                        list,
                        LVM_SETCOLUMNWIDTH,
                        WPARAM(0),
                        LPARAM(
                            (self.s(width - 32) - GetSystemMetrics(SM_CXVSCROLL) - 4).max(1)
                                as isize,
                        ),
                    );
                    continue;
                }
                self.place(item(300), 24, 20, width - 48, 34);
                self.place(item(301), 24, 62, width - 48, 24);
                self.place(item(ADD as i32), 24, 100, 120, 34);
                self.place(item(SETTINGS as i32), width - 112, 100, 88, 34);
                let wrap = width < 610;
                let extra = if wrap { 42 } else { 0 };
                self.place(list, 16, 150, width - 32, (height - 316 - extra).max(64));
                self.place(
                    item(305),
                    24,
                    150 + (height - 316 - extra).max(64) / 2 - 36,
                    width - 48,
                    72,
                );
                self.place(self.info, 24, height - 156 - extra, width - 48, 52);
                let mut x = 24;
                let mut y = height - 94 - extra;
                for (id, size) in [(RETRY, 110), (STOP, 110), (ALIAS, 80), (FORGET, 142)] {
                    if x + size > width - 16 {
                        x = 24;
                        y += 42;
                    }
                    self.place(item(id as i32), x, y, size, 34);
                    x += size + 8;
                }
                self.place(item(304), 24, height - 44, width - 48, 24);
            }
            send(
                list,
                LVM_SETCOLUMNWIDTH,
                WPARAM(0),
                LPARAM(
                    (self.s(width - if quick { 24 } else { 32 })
                        - GetSystemMetrics(SM_CXVSCROLL)
                        - 4)
                    .max(1) as isize,
                ),
            );
        }
    }

    pub(super) unsafe fn layout_dialog(&self) {
        let Some(dialog) = &self.dialog else {
            return;
        };
        let item = |id| GetDlgItem(Some(dialog.hwnd), id).unwrap_or_default();
        let height = match dialog.kind {
            Kind::Add => 450,
            Kind::Settings => 390,
            Kind::Alias(_) => 270,
        };
        self.fit_window(dialog.hwnd, 600, height);
        match dialog.kind {
            Kind::Add => {
                self.place(item(300), 20, 18, 545, 52);
                self.place(dialog.list, 20, 82, 545, 190);
                self.place(item(SEARCH as i32), 20, 288, 122, 34);
                self.place(item(BT_SETTINGS as i32), 150, 288, 162, 34);
                self.place(item(CONNECT as i32), 320, 288, 245, 34);
                self.place(item(301), 20, 335, 545, 65);
            }
            Kind::Alias(_) => {
                self.place(item(300), 20, 20, 545, 50);
                self.place(dialog.input, 20, 82, 545, 32);
                self.place(item(SAVE as i32), 350, 172, 100, 34);
                self.place(item(CANCEL as i32), 465, 172, 100, 34);
            }
            Kind::Settings => {
                self.place(item(300), 20, 16, 545, 24);
                self.place(item(ALERTS as i32), 20, 54, 205, 28);
                self.place(dialog.input, 230, 54, 50, 28);
                self.place(item(301), 288, 58, 277, 26);
                self.place(item(FULL as i32), 20, 94, 400, 28);
                self.place(item(STARTUP as i32), 20, 134, 510, 28);
                self.place(item(UPDATES as i32), 20, 174, 380, 28);
                self.place(item(CHECK_NOW as i32), 410, 171, 155, 34);
                self.place(item(302), 20, 222, 150, 24);
                self.place(item(TRAY_ICON as i32), 180, 218, 385, 200);
                self.place(item(SAVE as i32), 350, 292, 100, 34);
                self.place(item(CANCEL as i32), 465, 292, 100, 34);
            }
        }
    }

    pub(super) unsafe fn resize_rows(&mut self) {
        let old = self.row_images;
        self.row_images = ImageList_Create(1, self.s(ROW_HEIGHT), ILC_COLOR32, 1, 1);
        for list in [self.list, self.quick_list] {
            if list.is_invalid() {
                continue;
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
        }
        if !old.is_invalid() {
            let _ = ImageList_Destroy(Some(old));
        }
    }
}
