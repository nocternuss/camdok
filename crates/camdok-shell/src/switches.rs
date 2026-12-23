//! The switches of the notch's controls tab: night light, do not disturb and
//! the brightness of the screen. Windows has no public call for the first
//! two, so what is found is checked strictly and `None` means "leave it to
//! Settings".

use std::{
    ffi::c_void,
    time::{SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        Devices::Display::{
            DISPLAY_BRIGHTNESS, DestroyPhysicalMonitors, GetMonitorBrightness,
            GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
            IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS, IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
            PHYSICAL_MONITOR, SetMonitorBrightness,
        },
        Foundation::{CloseHandle, HANDLE, POINT},
        Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint},
        Storage::FileSystem::{
            CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_GENERIC_READ, FILE_GENERIC_WRITE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::{
            Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
            IO::DeviceIoControl,
            Registry::{
                HKEY_CURRENT_USER, REG_BINARY, RRF_RT_REG_BINARY, RegGetValueW, RegSetKeyValueW,
            },
        },
    },
    core::{GUID, HSTRING, PCWSTR, w},
};

/* ---------------------------------------------------------- Night light */

const NIGHT_KEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);
/// Start of the record, up to the time it was last changed.
const NIGHT_HEAD: [u8; 10] = [0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06];
const NIGHT_TIME: std::ops::Range<usize> = 10..15;
/// Between the time and the length of the inner record.
const NIGHT_MIDDLE: [u8; 3] = [0x2A, 0x2B, 0x0E];
const NIGHT_LENGTH: usize = 18;
/// Start of the inner record; while on, `NIGHT_ON` follows it.
const NIGHT_INNER: [u8; 4] = [0x43, 0x42, 0x01, 0x00];
const NIGHT_ON: [u8; 2] = [0x10, 0x00];
const NIGHT_BODY: usize = 23;

fn night_state(data: &[u8]) -> Option<bool> {
    let known = data.len() > NIGHT_BODY + 2
        && data.starts_with(&NIGHT_HEAD)
        && data[15..18] == NIGHT_MIDDLE
        && data[19..23] == NIGHT_INNER;
    if !known {
        return None;
    }
    let on = data[NIGHT_BODY..].starts_with(&NIGHT_ON);
    // The outer record tells the length of the inner one, in both states.
    let length = usize::from(data[NIGHT_LENGTH]);
    (NIGHT_LENGTH + 1 + length <= data.len()).then_some(on)
}

/// `data` with the night light `on`, stamped `now` (seconds since 1970).
fn night_changed(data: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
    let was = night_state(data)?;
    let mut next = data.to_vec();
    if was != on {
        if on {
            next.splice(NIGHT_BODY..NIGHT_BODY, NIGHT_ON);
            next[NIGHT_LENGTH] = next[NIGHT_LENGTH].checked_add(2)?;
        } else {
            next.drain(NIGHT_BODY..NIGHT_BODY + 2);
            next[NIGHT_LENGTH] = next[NIGHT_LENGTH].checked_sub(2)?;
        }
    }
    // Seven bits a byte, lowest first. Windows ignores an older record.
    let old = data[NIGHT_TIME]
        .iter()
        .rev()
        .fold(0u64, |time, byte| time << 7 | u64::from(byte & 0x7F));
    let mut time = now.max(old + 1);
    for (at, byte) in next[NIGHT_TIME].iter_mut().enumerate() {
        let more = if at < 4 { 0x80 } else { 0 };
        *byte = (time & 0x7F) as u8 | more;
        time >>= 7;
    }
    Some(next)
}

fn night_record() -> Option<Vec<u8>> {
    let mut buffer = [0u8; 512];
    let mut size = buffer.len() as u32;
    // SAFETY: A bounded read into our own buffer.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            NIGHT_KEY,
            w!("Data"),
            RRF_RT_REG_BINARY,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    Some(buffer[..size as usize].to_vec())
}

#[must_use]
pub fn night_light() -> Option<bool> {
    night_state(&night_record()?)
}

pub fn set_night_light(on: bool) -> bool {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_secs());
    let Some(next) = night_record().and_then(|data| night_changed(&data, on, now)) else {
        return false;
    };
    // SAFETY: The slice outlives the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            NIGHT_KEY,
            w!("Data"),
            REG_BINARY.0,
            Some(next.as_ptr().cast()),
            next.len() as u32,
        )
    }
    .is_ok()
}

/* ------------------------------------------------------- Do not disturb */

#[allow(non_snake_case)]
mod quiet {
    use windows::core::{HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, PWSTR};
    use windows_core::interface;

    #[interface("6bff4732-81ec-4ffb-ae67-b6c1bc29631f")]
    pub(super) unsafe trait IQuietHoursSettings: IUnknown {
        unsafe fn GetUserSelectedProfile(&self, profile: *mut PWSTR) -> HRESULT;
        unsafe fn SetUserSelectedProfile(&self, profile: PCWSTR) -> HRESULT;
    }

    /// # Safety
    /// COM must be ready on this thread.
    pub(super) unsafe fn selected(settings: &IQuietHoursSettings) -> Option<PWSTR> {
        let mut profile = PWSTR::null();
        // SAFETY: Writes one string, which the caller frees.
        unsafe { settings.GetUserSelectedProfile(&mut profile) }
            .is_ok()
            .then_some(profile)
            .filter(|profile| !profile.is_null())
    }

    /// # Safety
    /// `profile` must be a NUL-terminated string that outlives the call.
    pub(super) unsafe fn select(settings: &IQuietHoursSettings, profile: PCWSTR) -> bool {
        // SAFETY: Upheld by the caller.
        unsafe { settings.SetUserSelectedProfile(profile) }.is_ok()
    }
}

const QUIET_HOURS: GUID = GUID::from_u128(0xf53321fa_34f8_4b7f_b9a3_361877cb94cf);
const EVERYTHING: &str = "Microsoft.QuietHoursProfile.Unrestricted";
const PRIORITY: &str = "Microsoft.QuietHoursProfile.PriorityOnly";

fn quiet_hours() -> Option<quiet::IQuietHoursSettings> {
    // SAFETY: COM is ready on the caller's thread.
    unsafe { CoCreateInstance(&QUIET_HOURS, None, CLSCTX_ALL) }.ok()
}

/// Whether notifications are held back. Needs a thread with COM.
#[must_use]
pub fn do_not_disturb() -> Option<bool> {
    let settings = quiet_hours()?;
    // SAFETY: The string is copied, then freed as COM asks.
    unsafe {
        let profile = quiet::selected(&settings)?;
        let name = profile.to_string().ok();
        CoTaskMemFree(Some(profile.0.cast()));
        name.map(|name| name != EVERYTHING)
    }
}

pub fn set_do_not_disturb(on: bool) -> bool {
    let profile = HSTRING::from(if on { PRIORITY } else { EVERYTHING });
    // SAFETY: `profile` outlives the call.
    quiet_hours()
        .is_some_and(|settings| unsafe { quiet::select(&settings, PCWSTR(profile.as_ptr())) })
}

/* ----------------------------------------------------------- Brightness */

/// The primary screen's own brightness: over the cable for a monitor, through
/// the driver for a laptop's panel. A monitor answers in tens of
/// milliseconds, so never on the UI thread.
pub struct Backlight {
    way: Way,
}

enum Way {
    Monitor {
        monitors: Vec<PHYSICAL_MONITOR>,
        least: u32,
        most: u32,
    },
    Panel(HANDLE),
}

impl Backlight {
    #[must_use]
    pub fn open() -> Option<Self> {
        Self::monitor().or_else(Self::panel)
    }

    fn monitor() -> Option<Self> {
        // SAFETY: Handles from Windows, closed in `Drop`.
        unsafe {
            let screen = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let mut count = 0;
            GetNumberOfPhysicalMonitorsFromHMONITOR(screen, &mut count).ok()?;
            if count == 0 {
                return None;
            }
            let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
            GetPhysicalMonitorsFromHMONITOR(screen, &mut monitors).ok()?;
            let mut light = Self {
                way: Way::Monitor {
                    monitors,
                    least: 0,
                    most: 100,
                },
            };
            let (from, _, to) = light.levels()?;
            if let Way::Monitor { least, most, .. } = &mut light.way {
                (*least, *most) = (from, to);
            }
            Some(light)
        }
    }

    /// (lowest, now, highest) of a monitor, in its own units.
    fn levels(&self) -> Option<(u32, u32, u32)> {
        let Way::Monitor { monitors, .. } = &self.way else {
            return None;
        };
        let handle = monitors.first()?.hPhysicalMonitor;
        let (mut least, mut now, mut most) = (0, 0, 0);
        // SAFETY: Writes three numbers; the handle is ours.
        let read = unsafe { GetMonitorBrightness(handle, &mut least, &mut now, &mut most) };
        (read != 0 && most > least).then_some((least, now, most))
    }

    fn panel() -> Option<Self> {
        // SAFETY: The handle is closed in `Drop`.
        let handle = unsafe {
            CreateFileW(
                w!(r"\\.\LCD"),
                (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .ok()?;
        let light = Self {
            way: Way::Panel(handle),
        };
        light.percent().is_some().then_some(light)
    }

    #[must_use]
    pub fn percent(&self) -> Option<u8> {
        match &self.way {
            Way::Monitor { .. } => {
                let (least, now, most) = self.levels()?;
                Some(((now.saturating_sub(least) * 100 + (most - least) / 2) / (most - least)) as u8)
            }
            Way::Panel(handle) => {
                let mut read = DISPLAY_BRIGHTNESS::default();
                let mut size = 0;
                // SAFETY: The driver writes at most this structure.
                unsafe {
                    DeviceIoControl(
                        *handle,
                        IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS,
                        None,
                        0,
                        Some((&raw mut read).cast::<c_void>()),
                        size_of::<DISPLAY_BRIGHTNESS>() as u32,
                        Some(&mut size),
                        None,
                    )
                }
                .ok()?;
                // Policy 1 is mains power, 2 the battery.
                let now = if read.ucDisplayPolicy == 2 {
                    read.ucDCBrightness
                } else {
                    read.ucACBrightness
                };
                Some(now.min(100))
            }
        }
    }

    pub fn set(&self, percent: u8) -> bool {
        let percent = percent.min(100);
        match &self.way {
            Way::Monitor {
                monitors,
                least,
                most,
            } => {
                let value = least + ((most - least) * u32::from(percent) + 50) / 100;
                // SAFETY: Our own monitor handle.
                monitors.first().is_some_and(|monitor| unsafe {
                    SetMonitorBrightness(monitor.hPhysicalMonitor, value) != 0
                })
            }
            Way::Panel(handle) => {
                let wanted = DISPLAY_BRIGHTNESS {
                    ucDisplayPolicy: 3,
                    ucACBrightness: percent,
                    ucDCBrightness: percent,
                };
                // SAFETY: The driver only reads this structure.
                unsafe {
                    DeviceIoControl(
                        *handle,
                        IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS,
                        Some((&raw const wanted).cast::<c_void>()),
                        size_of::<DISPLAY_BRIGHTNESS>() as u32,
                        None,
                        0,
                        None,
                        None,
                    )
                }
                .is_ok()
            }
        }
    }
}

impl Drop for Backlight {
    fn drop(&mut self) {
        // SAFETY: Each handle is released once.
        unsafe {
            match &self.way {
                Way::Monitor { monitors, .. } => {
                    let _ = DestroyPhysicalMonitors(monitors);
                }
                Way::Panel(handle) => {
                    let _ = CloseHandle(*handle);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFF: [u8; 41] = [
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x98, 0xF0, 0x8F, 0xD9, 0x06,
        0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0x83, 0xEF,
        0xC0, 0xC4, 0xEC, 0xC6, 0xE3, 0xEE, 0x01, 0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn night_light_goes_on_and_back_off() {
        assert_eq!(night_state(&OFF), Some(false));
        let on = night_changed(&OFF, true, 0).unwrap();
        assert_eq!(night_state(&on), Some(true));
        assert_eq!(on.len(), OFF.len() + 2);
        assert_eq!(on[18], 0x15);
        assert_eq!(on[19..27], [0x43, 0x42, 0x01, 0x00, 0x10, 0x00, 0xD0, 0x0A]);
        // One second newer than the record it replaces.
        assert_eq!(on[10..15], [0x99, 0xF0, 0x8F, 0xD9, 0x06]);
        let off = night_changed(&on, false, 0).unwrap();
        assert_eq!(off[15..], OFF[15..]);
        assert_eq!(off[10], 0x9A);
    }

    #[test]
    fn an_unknown_night_light_record_is_left_alone() {
        assert_eq!(night_state(&[]), None);
        assert_eq!(night_state(&OFF[..20]), None);
        let mut other = OFF;
        other[16] = 0;
        assert_eq!(night_state(&other), None);
        assert!(night_changed(&other, true, 0).is_none());
    }
}
