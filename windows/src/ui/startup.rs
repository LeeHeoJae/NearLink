//! The per-user Run key that starts NearLink with Windows.
use super::*;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub(super) unsafe fn startup_enabled() -> bool {
    let mut size = 0;
    RegGetValueW(
        HKEY_CURRENT_USER,
        RUN_KEY,
        w!("NearLink"),
        RRF_RT_REG_SZ,
        None,
        None,
        Some(&mut size),
    )
    .is_ok()
        && size > 2
}
pub(super) unsafe fn set_startup(enabled: bool) -> Result<(), String> {
    if !enabled {
        let error = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, w!("NearLink"));
        if error == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        return error.ok().map_err(|e| e.to_string());
    }
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let command = wide(&format!("\"{}\" --hidden", executable.display()));
    let bytes = std::slice::from_raw_parts(command.as_ptr() as *const u8, command.len() * 2);
    RegSetKeyValueW(
        HKEY_CURRENT_USER,
        RUN_KEY,
        w!("NearLink"),
        REG_SZ.0,
        Some(bytes.as_ptr().cast()),
        bytes.len() as u32,
    )
    .ok()
    .map_err(|e| e.to_string())
}
