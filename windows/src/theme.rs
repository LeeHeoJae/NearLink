//! Fluent-inspired palette from the Windows theme, contrast and text size settings.
#![allow(unsafe_op_in_unsafe_fn)]
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::Registry::*,
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, w},
};

pub fn preview() -> bool {
    std::env::args().any(|a| a == "--preview")
}
fn argument(key: &str) -> Option<String> {
    let args: Vec<_> = std::env::args().collect();
    args.iter()
        .position(|a| a == key)
        .and_then(|i| args.get(i + 1))
        .cloned()
}
unsafe fn dword(path: windows::core::PCWSTR, key: windows::core::PCWSTR) -> Option<u32> {
    let mut value = 0u32;
    let mut size = 4;
    RegGetValueW(
        HKEY_CURRENT_USER,
        path,
        key,
        RRF_RT_REG_DWORD,
        None,
        Some((&mut value as *mut u32).cast()),
        Some(&mut size),
    )
    .ok()
    .ok()
    .map(|_| value)
}
pub unsafe fn text_scale() -> u32 {
    if preview()
        && let Some(value) = argument("--preview-text-scale").and_then(|s| s.parse::<u32>().ok())
    {
        return value.clamp(100, 225);
    }
    dword(
        w!("Software\\Microsoft\\Accessibility"),
        w!("TextScaleFactor"),
    )
    .unwrap_or(100)
    .clamp(100, 225)
}
pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

/// The taskbar follows Windows mode, independently of the app's light/dark mode.
pub unsafe fn tray_color(theme: &Theme) -> COLORREF {
    if theme.contrast {
        return theme.text;
    }
    let dark = if preview() && argument("--preview-theme").is_some() {
        theme.dark
    } else {
        dword(
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
        ) != Some(1)
    };
    if dark {
        rgb(238, 238, 238)
    } else {
        rgb(38, 38, 38)
    }
}

pub struct Theme {
    pub dark: bool,
    pub contrast: bool,
    pub background: COLORREF,
    pub surface: COLORREF,
    pub text: COLORREF,
    pub secondary: COLORREF,
    pub accent: COLORREF,
    pub on_accent: COLORREF,
    pub selected: COLORREF,
    pub on_selected: COLORREF,
    pub border: COLORREF,
    /// Caution text for lost connections and old values; always paired with words.
    pub warning: COLORREF,
}
impl Theme {
    pub unsafe fn load() -> Self {
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let _ = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let forced = if preview() {
            argument("--preview-theme")
        } else {
            None
        };
        let contrast =
            (hc.dwFlags & HCF_HIGHCONTRASTON).0 != 0 || forced.as_deref() == Some("contrast");
        let dark = match forced.as_deref() {
            Some("dark" | "contrast") => true,
            Some("light") => false,
            _ => {
                dword(
                    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                    w!("AppsUseLightTheme"),
                ) == Some(0)
            }
        };
        let (
            background,
            surface,
            text,
            secondary,
            accent,
            on_accent,
            selected,
            on_selected,
            border,
            warning,
        ) = if contrast {
            // Follow the actual contrast palette. A forced preview uses a deterministic test palette.
            if forced.as_deref() == Some("contrast") && (hc.dwFlags & HCF_HIGHCONTRASTON).0 == 0 {
                (
                    rgb(0, 0, 0),
                    rgb(0, 0, 0),
                    rgb(255, 255, 255),
                    rgb(255, 255, 255),
                    rgb(255, 255, 0),
                    rgb(0, 0, 0),
                    rgb(255, 255, 0),
                    rgb(0, 0, 0),
                    rgb(255, 255, 255),
                    rgb(255, 255, 255),
                )
            } else {
                (
                    COLORREF(GetSysColor(COLOR_WINDOW)),
                    COLORREF(GetSysColor(COLOR_WINDOW)),
                    COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                    COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                    COLORREF(GetSysColor(COLOR_HIGHLIGHT)),
                    COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)),
                    COLORREF(GetSysColor(COLOR_HIGHLIGHT)),
                    COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)),
                    COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                    COLORREF(GetSysColor(COLOR_WINDOWTEXT)),
                )
            }
        } else if dark {
            (
                rgb(32, 32, 32),
                rgb(39, 39, 39),
                rgb(243, 243, 246),
                rgb(188, 188, 198),
                rgb(155, 191, 255),
                rgb(0, 47, 119),
                rgb(24, 52, 92),
                rgb(243, 243, 246),
                rgb(65, 65, 69),
                rgb(252, 225, 0),
            )
        } else {
            (
                rgb(243, 243, 246),
                rgb(255, 255, 255),
                rgb(23, 23, 27),
                rgb(89, 89, 97),
                rgb(21, 89, 206),
                rgb(255, 255, 255),
                rgb(232, 240, 255),
                rgb(23, 23, 27),
                rgb(224, 224, 230),
                rgb(157, 93, 0),
            )
        };
        Self {
            dark,
            contrast,
            background,
            surface,
            text,
            secondary,
            accent,
            on_accent,
            selected,
            on_selected,
            border,
            warning,
        }
    }
    pub unsafe fn window(&self, hwnd: HWND) {
        let dark = BOOL::from(self.dark && !self.contrast);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        );
        let corner = if self.contrast {
            DWMWCP_DONOTROUND
        } else {
            DWMWCP_ROUND
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&corner as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

/// Windows 11 ships Segoe Fluent Icons; MDL2 Assets has the same code points on Windows 10.
pub unsafe fn icon_font() -> &'static str {
    const FLUENT: &str = "Segoe Fluent Icons";
    let font = CreateFontW(
        -24,
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        DEFAULT_PITCH.0 as u32,
        w!("Segoe Fluent Icons"),
    );
    // GDI substitutes another face when the requested one is missing.
    let dc = GetDC(None);
    let old = SelectObject(dc, font.into());
    let mut name = [0u16; 64];
    let length = GetTextFaceW(dc, Some(&mut name)).max(1) as usize;
    SelectObject(dc, old);
    ReleaseDC(None, dc);
    let _ = DeleteObject(font.into());
    if String::from_utf16_lossy(&name[..length - 1]) == FLUENT {
        FLUENT
    } else {
        "Segoe MDL2 Assets"
    }
}
