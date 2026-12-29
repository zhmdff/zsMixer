use anyhow::{Context, Result};
use std::path::Path;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const RUN_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const VALUE: PCWSTR = w!("zsMixer");

pub fn command_line(exe: &Path) -> String {
    format!("\"{}\" --background", exe.display())
}

pub fn is_enabled() -> bool {
    // SAFETY: constant, NUL-terminated names; no output buffers.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            RRF_RT_REG_SZ,
            None,
            None,
            None,
        )
    }
    .is_ok()
}

pub fn set(enabled: bool) -> Result<()> {
    if !enabled {
        // SAFETY: constant, NUL-terminated names.
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE) };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        return result.ok().context("remove startup entry");
    }
    let exe = std::env::current_exe().context("locate zsMixer executable")?;
    let data: Vec<u16> = command_line(&exe).encode_utf16().chain([0]).collect();
    // SAFETY: `data` is NUL-terminated and the byte length matches it.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE,
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    }
    .ok()
    .context("add startup entry")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_value_quotes_path_and_starts_hidden() {
        assert_eq!(
            command_line(Path::new(r"C:\A B\zsMixer.exe")),
            r#""C:\A B\zsMixer.exe" --background"#
        );
    }
}
