//! 当前用户的开机自启项，启用后才写入注册表。
//! Current-user startup entry; absent until explicitly enabled in Settings.
use std::path::Path;
use windows::{
    Win32::{Foundation::ERROR_FILE_NOT_FOUND, System::Registry::*},
    core::{PCWSTR, w},
};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub const AUTOSTART_ARG: &str = "--autostart";

fn legacy_command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

fn command_for(exe: &Path) -> String {
    format!("\"{}\" {}", exe.display(), AUTOSTART_ARG)
}

fn entry_name(exe: &Path) -> PCWSTR {
    // 预览版与现有安装可并存，各自维护开机自启项。
    // The preview and installed app can coexist with separate startup entries.
    if is_preview_executable(exe) {
        w!("AirPlay Bridge GPUI Preview")
    } else {
        w!("AirPlay Hub")
    }
}

pub fn is_preview_executable(exe: &Path) -> bool {
    exe.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("airplay-bridge-gpui.exe"))
}

fn read_value(exe: &Path) -> Result<Option<String>, String> {
    let name = entry_name(exe);
    let mut bytes = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            name,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok().map_err(|e| e.to_string())?;
    let mut buffer = vec![0u16; (bytes as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN,
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok().map_err(|e| e.to_string())?;
    let units = (bytes as usize) / 2;
    let len = buffer[..units.min(buffer.len())]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(units.min(buffer.len()));
    Ok(Some(String::from_utf16_lossy(&buffer[..len])))
}

pub fn enabled() -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let Some(value) = read_value(&exe)? else {
        return Ok(false);
    };
    // 旧版安装的自启项未带延迟参数；读取时静默补全，保持开关状态不变。
    // Legacy startup entries lack the delay flag; upgrade silently when read so the toggle stays on.
    if value.eq_ignore_ascii_case(&legacy_command(&exe)) {
        let _ = set(true);
    }
    Ok(true)
}

pub fn set(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = entry_name(&exe);
    let mut key = HKEY::default();
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            RUN,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(|e| e.to_string())?;
    }
    let result = (|| {
        if enabled {
            use std::ffi::OsStr;
            use std::os::windows::ffi::OsStrExt;
            let command_text = command_for(&exe);
            let mut command: Vec<u16> = OsStr::new(&command_text).encode_wide().collect();
            command.push(0);
            let bytes: Vec<u8> = command.iter().flat_map(|c| c.to_le_bytes()).collect();
            unsafe { RegSetValueExW(key, name, None, REG_SZ, Some(&bytes)) }
                .ok()
                .map_err(|e| e.to_string())
        } else {
            let status = unsafe { RegDeleteValueW(key, name) };
            if status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                status.ok().map_err(|e| e.to_string())
            }
        }
    })();
    unsafe {
        let _ = RegCloseKey(key);
    }
    result
}

#[cfg(test)]
#[path = "../../test/frontend/desktop/autostart.rs"]
mod tests;
