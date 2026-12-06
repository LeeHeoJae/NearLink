use super::*;

/// Whether GDI matched the requested face instead of substituting another font.
unsafe fn font_has_face(font: HFONT, face: &str) -> bool {
    let dc = GetDC(None);
    let old = SelectObject(dc, font.into());
    let mut name = [0u16; 64];
    let length = GetTextFaceW(dc, Some(&mut name));
    SelectObject(dc, old);
    ReleaseDC(None, dc);
    length > 0 && String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)]) == face
}

impl App {
    pub(super) unsafe fn appearance(&mut self) {
        self.theme = Theme::load();
        self.update_tray_icon();
        self.text_scale = theme::text_scale();
        self.update_font();
        self.resize_rows();
        for hwnd in [
            self.main,
            self.quick,
            self.dialog.as_ref().map(|d| d.hwnd).unwrap_or_default(),
        ] {
            if hwnd.is_invalid() {
                continue;
            }
            self.theme.window(hwnd);
            let _ = RedrawWindow(
                Some(hwnd),
                None,
                None,
                RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
            );
        }
        // Text-only accessibility scaling needs larger layout, not just larger glyphs.
        if !self.main.is_invalid() {
            let mut rect = RECT::default();
            let _ = GetWindowRect(self.main, &mut rect);
            let _ = SetWindowPos(
                self.main,
                None,
                0,
                0,
                (rect.right - rect.left).max(self.s(620)),
                (rect.bottom - rect.top).max(self.s(520)),
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        self.layout();
        self.layout_dialog();
        let _ = PostMessageW(Some(self.host), REDRAW, WPARAM(0), LPARAM(0));
    }

    pub(super) unsafe fn update_font(&mut self) {
        let old = [
            self.font,
            self.heading,
            self.name_font,
            self.battery_font,
            self.caption_font,
            self.icon_font,
        ];
        let factor = (self.dpi * self.text_scale) as i32;
        let make_face = |size: i32, weight, face: PCWSTR| {
            CreateFontW(
                -(size * factor + 4800) / 9600,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                face,
            )
        };
        let make = |size: i32, weight| make_face(size, weight, w!("Segoe UI"));
        self.font = make(14, FW_NORMAL.0 as i32);
        self.heading = make(24, FW_SEMIBOLD.0 as i32);
        self.name_font = make(14, FW_SEMIBOLD.0 as i32);
        self.battery_font = make(20, FW_SEMIBOLD.0 as i32);
        self.caption_font = make(12, FW_NORMAL.0 as i32);
        // Windows 11 ships Segoe Fluent Icons; MDL2 Assets has the same battery code points.
        self.icon_font = make_face(24, FW_NORMAL.0 as i32, w!("Segoe Fluent Icons"));
        if !font_has_face(self.icon_font, "Segoe Fluent Icons") {
            let _ = DeleteObject(self.icon_font.into());
            self.icon_font = make_face(24, FW_NORMAL.0 as i32, w!("Segoe MDL2 Assets"));
        }
        for parent in [
            self.main,
            self.quick,
            self.dialog.as_ref().map(|d| d.hwnd).unwrap_or_default(),
        ] {
            if parent.is_invalid() {
                continue;
            }
            let mut child = GetWindow(parent, GW_CHILD).unwrap_or_default();
            while !child.is_invalid() {
                send(child, WM_SETFONT, WPARAM(self.font.0 as usize), LPARAM(1));
                child = GetWindow(child, GW_HWNDNEXT).unwrap_or_default();
            }
            if let Ok(title) = GetDlgItem(Some(parent), 300)
                && parent == self.main
            {
                send(
                    title,
                    WM_SETFONT,
                    WPARAM(self.heading.0 as usize),
                    LPARAM(1),
                );
            }
        }
        for font in old {
            if !font.is_invalid() {
                let _ = DeleteObject(font.into());
            }
        }
    }
}

pub(super) unsafe fn battery_icon(instance: HINSTANCE) -> windows::core::Result<HICON> {
    let mut mask = [255u8; 128];
    let mut pixels = [0u8; 32 * 32 * 4];
    for y in 7..25 {
        for x in 4..28 {
            let body = (4..25).contains(&x) && (8..24).contains(&y);
            let terminal = (25..28).contains(&x) && (13..19).contains(&y);
            let hole = (7..22).contains(&x) && (11..21).contains(&y);
            let fill = (7..18).contains(&x) && (11..21).contains(&y);
            if (body && !hole) || terminal || fill {
                let index = (y * 32 + x) * 4;
                pixels[index..index + 4].copy_from_slice(&[173, 91, 24, 255]);
                mask[y * 4 + x / 8] &= !(0x80 >> (x % 8));
            }
        }
    }
    CreateIcon(
        Some(instance),
        32,
        32,
        1,
        32,
        mask.as_ptr(),
        pixels.as_ptr(),
    )
}
