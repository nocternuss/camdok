//! Memory use for the overview page.

use serde::Serialize;
use windows::Win32::{
    Foundation::CloseHandle,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

#[derive(Default, Serialize)]
pub struct DockUsage {
    processes: u32,
    bytes: u64,
}

#[tauri::command]
pub async fn dock_usage() -> Result<DockUsage, String> {
    tauri::async_runtime::spawn_blocking(|| measure("camdok.exe"))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

fn measure(name: &str) -> windows::core::Result<DockUsage> {
    let mut usage = DockUsage::default();
    // SAFETY: The snapshot is closed below and `entry` has its size set.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry).is_ok();
        while found {
            let end = entry.szExeFile.iter().position(|&unit| unit == 0);
            let exe = String::from_utf16_lossy(&entry.szExeFile[..end.unwrap_or(0)]);
            if exe.eq_ignore_ascii_case(name) {
                usage.processes += 1;
                usage.bytes += private_bytes(entry.th32ProcessID).unwrap_or(0);
            }
            found = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    Ok(usage)
}

fn private_bytes(pid: u32) -> windows::core::Result<u64> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // SAFETY: the EX struct starts with the plain one and `size` tells them apart.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let read = GetProcessMemoryInfo(
            process,
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            size,
        );
        let _ = CloseHandle(process);
        read?;
    }
    Ok(counters.PrivateUsage as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_process_is_measured_and_an_unknown_one_is_not() -> Result<(), Box<dyn std::error::Error>>
    {
        let exe = std::env::current_exe()?;
        let name = exe.file_name().ok_or("no name")?.to_string_lossy();
        let own = measure(&name)?;
        assert!(own.processes >= 1 && own.bytes > 0);
        let none = measure("no-such-program.exe")?;
        assert_eq!((none.processes, none.bytes), (0, 0));
        Ok(())
    }
}
