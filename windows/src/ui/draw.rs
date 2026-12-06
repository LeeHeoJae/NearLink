use super::*;

impl App {
    pub(super) unsafe fn draw_list(&self, draw: &mut NMLVCUSTOMDRAW) -> LRESULT {
        if draw.nmcd.dwDrawStage == CDDS_PREPAINT {
            return LRESULT(CDRF_NOTIFYITEMDRAW as isize);
        }
        if draw.nmcd.dwDrawStage != CDDS_ITEMPREPAINT {
            return LRESULT(CDRF_DODEFAULT as isize);
        }
        let model = self.model.lock().unwrap();
        let Some(peer) = model.peers.values().nth(draw.nmcd.dwItemSpec) else {
            return LRESULT(0);
        };
        let native_state = send(
            draw.nmcd.hdr.hwndFrom,
            LVM_GETITEMSTATE,
            WPARAM(draw.nmcd.dwItemSpec),
            LPARAM((LVIS_SELECTED.0 | LVIS_FOCUSED.0) as isize),
        )
        .0 as u32;
        let selected = native_state & LVIS_SELECTED.0 != 0;
        let dc = draw.nmcd.hdc;
        let mut row = RECT {
            left: LVIR_BOUNDS as i32,
            ..Default::default()
        };
        send(
            draw.nmcd.hdr.hwndFrom,
            LVM_GETITEMRECT,
            WPARAM(draw.nmcd.dwItemSpec),
            LPARAM(&mut row as *mut RECT as isize),
        );
        if row.right <= row.left || row.bottom <= row.top {
            return LRESULT(CDRF_SKIPDEFAULT as isize);
        }
        let saved_dc = SaveDC(dc);
        IntersectClipRect(dc, row.left, row.top, row.right, row.bottom);
        row.left += self.s(2);
        row.right -= self.s(2);
        row.top += self.s(3);
        row.bottom -= self.s(3);
        let background = if selected {
            self.theme.selected
        } else {
            self.theme.surface
        };
        let radius = if self.theme.contrast { 0 } else { self.s(8) };
        theme::round(dc, &row, background, None, radius);
        let foreground = if selected {
            self.theme.on_selected
        } else {
            self.theme.text
        };
        let secondary = if selected && self.theme.contrast {
            foreground
        } else {
            self.theme.secondary
        };
        let accent = if selected && self.theme.contrast {
            foreground
        } else {
            self.theme.accent
        };
        let area = |x, y, w, h| RECT {
            left: row.left + self.s(x),
            top: row.top + self.s(y),
            right: row.left + self.s(x + w),
            bottom: row.top + self.s(y + h),
        };
        let width = (row.right - row.left) * 9600 / (self.dpi * self.text_scale) as i32;
        // Windows Settings device-card order: glyph, name over status, reading on the right.
        let contrast_selected = selected && self.theme.contrast;
        let reading = if contrast_selected {
            foreground
        } else if peer.muted() {
            secondary
        } else {
            accent
        };
        let status = if contrast_selected {
            foreground
        } else if peer.needs_attention() {
            self.theme.warning
        } else {
            secondary
        };
        let right = 104;
        let text_width = (width - 56 - right - 24).max(40);
        theme::text(
            dc,
            self.icon_font,
            reading,
            &peer.battery_glyph().to_string(),
            area(12, 15, 32, 32),
            DT_SINGLELINE | DT_CENTER | DT_VCENTER,
        );
        theme::text(
            dc,
            self.name_font,
            foreground,
            peer.saved.label(),
            area(56, 10, text_width, 22),
            DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        theme::text(
            dc,
            self.font,
            status,
            &peer.row_status(),
            // Without a charging badge the status may run under the reading column.
            area(
                56,
                33,
                if peer.charge_badge().is_empty() {
                    (width - 56 - 16).max(40)
                } else {
                    text_width
                },
                21,
            ),
            DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let known = peer.level.is_some();
        theme::text(
            dc,
            if known { self.battery_font } else { self.font },
            reading,
            &peer.battery_text(),
            area(width - right - 16, if known { 5 } else { 10 }, right, 28),
            DT_SINGLELINE | DT_RIGHT | if known { DT_TOP } else { DT_VCENTER },
        );
        theme::text(
            dc,
            self.caption_font,
            if contrast_selected { foreground } else { secondary },
            peer.charge_badge(),
            area(width - right - 16, 35, right, 18),
            DT_SINGLELINE | DT_RIGHT | DT_END_ELLIPSIS,
        );
        if selected || self.theme.contrast {
            let edge = if selected { accent } else { self.theme.border };
            let hollow = CreatePen(PS_SOLID, 1, edge);
            let old = SelectObject(dc, hollow.into());
            let brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
            if radius > 0 {
                let _ = RoundRect(dc, row.left, row.top, row.right, row.bottom, radius * 2, radius * 2);
            } else {
                let _ = Rectangle(dc, row.left, row.top, row.right, row.bottom);
            }
            SelectObject(dc, brush);
            SelectObject(dc, old);
            let _ = DeleteObject(hollow.into());
        }
        if native_state & LVIS_FOCUSED.0 != 0 && GetFocus() == draw.nmcd.hdr.hwndFrom {
            let mut focus = row;
            let _ = InflateRect(&mut focus, -self.s(2), -self.s(2));
            let _ = DrawFocusRect(dc, &focus);
        }
        let _ = RestoreDC(dc, saved_dc);
        LRESULT(CDRF_SKIPDEFAULT as isize)
    }

    pub(super) unsafe fn draw_button(&self, draw: &mut NMCUSTOMDRAW) -> LRESULT {
        if draw.dwDrawStage != CDDS_PREPAINT {
            return LRESULT(CDRF_DODEFAULT as isize);
        }
        let hwnd = draw.hdr.hwndFrom;
        let id = GetDlgCtrlID(hwnd) as usize;
        let primary = id == ADD || id == CONNECT || id == SAVE;
        let disabled = !IsWindowEnabled(hwnd).as_bool();
        let hot = (draw.uItemState & (CDIS_HOT | CDIS_SELECTED)).0 != 0;
        let dc = draw.hdc;
        let background = if primary && !disabled {
            self.theme.accent
        } else if hot {
            self.theme.selected
        } else {
            self.theme.surface
        };
        let color = if disabled {
            self.theme.secondary
        } else if primary {
            self.theme.on_accent
        } else if hot && self.theme.contrast {
            self.theme.on_selected
        } else {
            self.theme.text
        };
        let checkbox = [ALERTS, FULL, STARTUP].contains(&id);
        let mut rect = draw.rc;
        if checkbox {
            theme::fill(dc, &rect, self.theme.background);
            let box_rect = RECT {
                right: rect.left + self.s(18),
                bottom: rect.top + self.s(18),
                ..rect
            };
            let radius = if self.theme.contrast { 0 } else { self.s(4) };
            theme::round(
                dc,
                &box_rect,
                if checked(hwnd) {
                    self.theme.accent
                } else {
                    self.theme.surface
                },
                Some(if checked(hwnd) {
                    self.theme.accent
                } else {
                    self.theme.secondary
                }),
                radius,
            );
            if checked(hwnd) {
                // Draw a check with the same GDI stroke in every theme.
                let pen = CreatePen(PS_SOLID, self.s(2), self.theme.on_accent);
                let old = SelectObject(dc, pen.into());
                let _ = MoveToEx(dc, rect.left + self.s(4), rect.top + self.s(9), None);
                let _ = LineTo(dc, rect.left + self.s(8), rect.top + self.s(13));
                let _ = LineTo(dc, rect.left + self.s(15), rect.top + self.s(5));
                SelectObject(dc, old);
                let _ = DeleteObject(pen.into());
            }
            rect.left += self.s(26);
        } else {
            theme::fill(dc, &rect, self.theme.background);
            let radius = if self.theme.contrast { 0 } else { self.s(4) };
            let border = (!primary || disabled).then_some(self.theme.border);
            theme::round(dc, &rect, background, border, radius);
        }
        // Let DrawText render the native mnemonic underline (including Alt navigation).
        let mut label = wide(&control_text(hwnd));
        label.pop();
        let old = SelectObject(dc, self.font.into());
        SetTextColor(dc, color);
        SetBkMode(dc, TRANSPARENT);
        DrawTextW(
            dc,
            &mut label,
            &mut rect,
            DT_SINGLELINE | DT_VCENTER | if checkbox { DT_LEFT } else { DT_CENTER },
        );
        SelectObject(dc, old);
        if (draw.uItemState & CDIS_FOCUS).0 != 0 {
            let mut focus = draw.rc;
            let _ = InflateRect(&mut focus, -self.s(3), -self.s(3));
            SetTextColor(dc, color);
            let _ = DrawFocusRect(dc, &focus);
        }
        LRESULT(CDRF_SKIPDEFAULT as isize)
    }
}
