//! When Camdok last looked for an update. Kept in `HKCU\Software\Camdok`
//! (which the uninstaller removes), so it looks once a day however often the
//! computer is restarted or the dock relaunched.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::{
    Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_QWORD,
        RRF_RT_REG_QWORD, RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW,
    },
    core::{PCWSTR, w},
};

const CAMDOK_KEY: PCWSTR = w!(r"Software\Camdok");
const LAST_CHECK: PCWSTR = w!("LastUpdateCheck");
const SKIPPED_VERSION: PCWSTR = w!("SkippedUpdateVersion");

/// Checks GitHub Releases (`nocternuss/camdok`) for newer signed/verified
/// installers and offers a one-click in-app update dialog.
pub const ENABLED: bool = true;

/// How long until the next look is due, `every` after the last one: zero if
/// it is due now, or if Camdok never looked.
#[must_use]
pub fn due_in(every: Duration) -> Duration {
    let Some(last) = last_check() else {
        return Duration::ZERO;
    };
    let now = now_seconds();
    // A clock set back past the last look would postpone it for that long.
    if last > now {
        return Duration::ZERO;
    }
    every.saturating_sub(Duration::from_secs(now - last))
}

/// Records that Camdok looked for an update now.
pub fn mark_checked() {
    let value = now_seconds().to_le_bytes();
    let mut key = HKEY::default();
    // SAFETY: The key is closed before returning; `value` lives through the call.
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            CAMDOK_KEY,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .is_err()
        {
            return;
        }
        let _ = RegSetValueExW(key, LAST_CHECK, None, REG_QWORD, Some(&value));
        let _ = RegCloseKey(key);
    }
}

fn last_check() -> Option<u64> {
    let mut value = 0u64;
    let mut size = size_of::<u64>() as u32;
    // SAFETY: `value` and `size` describe a valid 8-byte buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            CAMDOK_KEY,
            LAST_CHECK,
            RRF_RT_REG_QWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut size),
        )
    }
    .is_ok()
    .then_some(value)
}

/// Returns the version the user chose to skip, if any.
#[must_use]
pub fn skipped_version() -> Option<String> {
    use windows::Win32::System::Registry::RRF_RT_REG_SZ;
    let mut size = 0u32;
    // SAFETY: Querying required byte length with a null output buffer.
    unsafe {
        if RegGetValueW(
            HKEY_CURRENT_USER,
            CAMDOK_KEY,
            SKIPPED_VERSION,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
        .is_err()
            || size < 2
            || size > 256
        {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        if RegGetValueW(
            HKEY_CURRENT_USER,
            CAMDOK_KEY,
            SKIPPED_VERSION,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .is_err()
        {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let text = String::from_utf16_lossy(&buf[..end]).trim().to_owned();
        (!text.is_empty()).then_some(text)
    }
}

/// Remembers a version the user explicitly chose to skip so background prompts
/// stay quiet until a newer version ships.
pub fn skip_version(version: &str) {
    use windows::Win32::System::Registry::REG_SZ;
    let trimmed = version.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return;
    }
    let wide: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes =
        // SAFETY: Reinterprets a valid `Vec<u16>` as its exact byte slice.
        unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    let mut key = HKEY::default();
    // SAFETY: Key is closed before returning; `bytes` lives through the call.
    unsafe {
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            CAMDOK_KEY,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .is_err()
        {
            return;
        }
        let _ = RegSetValueExW(key, SKIPPED_VERSION, None, REG_SZ, Some(bytes));
        let _ = RegCloseKey(key);
    }
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
