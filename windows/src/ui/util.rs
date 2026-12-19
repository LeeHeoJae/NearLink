//! Small helpers shared by the window modules.
use super::*;

pub(super) fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(super) fn copy_wide<const N: usize>(target: &mut [u16; N], value: &str) {
    target.fill(0);
    let mut offset = 0;
    for ch in value.chars() {
        let mut buf = [0u16; 2];
        let units = ch.encode_utf16(&mut buf);
        if offset + units.len() >= N {
            break;
        }
        target[offset..offset + units.len()].copy_from_slice(units);
        offset += units.len();
    }
}

pub(super) fn color(value: COLORREF) -> slint::Color {
    let [r, g, b, _] = value.0.to_le_bytes();
    slint::Color::from_rgb_u8(r, g, b)
}

/// Opens a URL or settings page with its registered app.
pub(super) fn open_uri(uri: &str) {
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide(uri).as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

/// Byte position of the `&` that marks a label's access key, and the key itself.
fn access_key(label: &str) -> Option<(usize, char)> {
    let at = label.find('&')?;
    let key = label[at + 1..].chars().next()?;
    Some((at, key))
}

/// Splits "&Add device" or "기기 추가(&A)" around its access key.
pub(super) fn caption(label: &str) -> (String, String, String) {
    let Some((at, key)) = access_key(label) else {
        return (label.into(), String::new(), String::new());
    };
    // The parts are separate texts, where an ordinary space at the edge would collapse.
    let edge = |part: &str| {
        let start = part.len() - part.trim_start_matches(' ').len();
        let end = part.trim_end_matches(' ').len().max(start);
        let spaces = |count| "\u{a0}".repeat(count);
        format!(
            "{}{}{}",
            spaces(start),
            &part[start..end],
            spaces(part.len() - end)
        )
    };
    let after = at + 1 + key.len_utf8();
    (edge(&label[..at]), key.into(), edge(&label[after..]))
}

/// The label without its marker; Korean labels also drop the whole "(&A)".
pub(super) fn plain(label: &str) -> String {
    match access_key(label) {
        Some((_, key)) => label.replace(&format!("(&{key})"), "").replacen('&', "", 1),
        None => label.into(),
    }
}

pub(super) fn is_access_key(label: &str, typed: &str) -> bool {
    let mut typed = typed.chars();
    let (Some(typed), None) = (typed.next(), typed.next()) else {
        return false;
    };
    access_key(label).is_some_and(|(_, key)| key.eq_ignore_ascii_case(&typed))
}

/// The app icon for title bars, the taskbar and Alt+Tab: a battery in NearLink blue.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captions_split_around_the_access_key() {
        let parts = |label| {
            let (before, key, after) = caption(label);
            [before, key, after]
        };
        assert_eq!(parts("&Add device"), ["", "A", "dd device"]);
        assert_eq!(parts("Check &now"), ["Check\u{a0}", "n", "ow"]);
        assert_eq!(parts("기기 추가(&A)"), ["기기 추가(", "A", ")"]);
        assert_eq!(parts("Cancel"), ["Cancel", "", ""]);
        assert_eq!(parts(""), ["", "", ""]);
    }

    #[test]
    fn plain_labels_have_no_marker() {
        assert_eq!(plain("Re&move from list"), "Remove from list");
        assert_eq!(plain("기기 추가(&A)"), "기기 추가");
        assert_eq!(plain("Cancel"), "Cancel");
    }

    #[test]
    fn access_keys_ignore_case_and_need_a_single_character() {
        assert!(is_access_key("&Add device", "a"));
        assert!(is_access_key("기기 추가(&A)", "A"));
        assert!(!is_access_key("&Add device", "b"));
        assert!(!is_access_key("&Add device", ""));
        assert!(!is_access_key("Cancel", "c"));
    }

    #[test]
    fn colors_keep_their_channels() {
        assert_eq!(
            color(theme::rgb(21, 89, 206)),
            slint::Color::from_rgb_u8(21, 89, 206)
        );
    }
}
