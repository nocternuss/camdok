//! The programs that keep an icon by the clock and are running now, for the
//! dock's list of running apps. One process snapshot each time it is asked
//! for; nothing is watched in between.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use windows::Win32::{
    Foundation::CloseHandle,
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    },
};

use crate::{end_task::window_pid, tracker};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// What the dock knows the app by, to pin it or open it.
    pub id: String,
    pub image: String,
    pub pids: Vec<u32>,
}

/// Windows' own programs are left out: ending them only breaks the desktop.
fn belongs_to_windows(image: &str, windows: &str) -> bool {
    let folder = format!("{}\\", windows.trim_end_matches('\\').to_lowercase());
    image.to_lowercase().starts_with(&folder)
}

/// Gathers `processes` (id and image) by program, leaving out `skipped`
/// images. The order they were found in stays.
fn grouped(
    processes: impl IntoIterator<Item = (u32, String)>,
    skipped: &HashSet<String>,
) -> Vec<(String, Vec<u32>)> {
    let mut found: Vec<(String, Vec<u32>)> = Vec::new();
    for (pid, image) in processes {
        if skipped.contains(&image.to_lowercase()) {
            continue;
        }
        match found
            .iter_mut()
            .find(|(known, _)| known.eq_ignore_ascii_case(&image))
        {
            Some((_, pids)) => pids.push(pid),
            None => found.push((image, vec![pid])),
        }
    }
    found
}

/// Which of `programs` run now, other than those that own one of `windows`:
/// the caller lists these with their windows already.
#[must_use]
pub fn running(programs: &[PathBuf], windows: &[isize]) -> Vec<Program> {
    let wanted: HashSet<String> = programs
        .iter()
        .map(|path| path.to_string_lossy().to_lowercase())
        .collect();
    let names: HashSet<String> = programs
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().to_lowercase()))
        .collect();
    let mut skipped: HashSet<String> = windows
        .iter()
        .filter_map(|&window| tracker::process_image(window_pid(window)))
        .map(|image| image.to_lowercase())
        .collect();
    if let Ok(own) = std::env::current_exe() {
        skipped.insert(own.to_string_lossy().to_lowercase());
    }
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let processes = named(&names).into_iter().filter_map(|pid| {
        let image = tracker::process_image(pid)?;
        (wanted.contains(&image.to_lowercase()) && !belongs_to_windows(&image, &system))
            .then_some((pid, image))
    });
    grouped(processes, &skipped)
        .into_iter()
        .map(|(image, pids)| Program {
            id: tracker::process_app_id(pids[0]).unwrap_or_else(|| tracker::normalize_id(&image)),
            image,
            pids,
        })
        .collect()
}

/// The processes whose file is called one of `names`, in lower case. Only
/// these are worth opening to read the rest of their path.
fn named(names: &HashSet<String>) -> Vec<u32> {
    let mut found = Vec::new();
    // SAFETY: The snapshot is closed below; `entry` has its size set.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            if names.contains(&name) {
                found.push(entry.th32ProcessID);
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    found
}

/// The file's own name, for an app with no better one.
#[must_use]
pub fn file_name(image: &str) -> String {
    Path::new(image)
        .file_stem()
        .map_or_else(|| image.to_owned(), |name| name.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_programs_are_listed_once_with_every_process() {
        let processes = [
            (10, r"C:\Apps\Discord.exe".to_owned()),
            (11, r"c:\apps\discord.exe".to_owned()),
            (12, r"C:\Apps\Vpn.exe".to_owned()),
            (13, r"C:\Apps\Open.exe".to_owned()),
        ];
        let skipped = HashSet::from([r"c:\apps\open.exe".to_owned()]);
        assert_eq!(
            grouped(processes, &skipped),
            [
                (r"C:\Apps\Discord.exe".to_owned(), vec![10, 11]),
                (r"C:\Apps\Vpn.exe".to_owned(), vec![12]),
            ]
        );
    }

    #[test]
    fn background_list_leaves_windows_own_programs_out() {
        assert!(belongs_to_windows(r"C:\WINDOWS\System32\a.exe", r"C:\Windows"));
        assert!(!belongs_to_windows(r"C:\WindowsApps\a.exe", r"C:\Windows"));
    }

    #[test]
    fn background_list_finds_a_running_program_and_nothing_else() {
        let own = std::env::current_exe().unwrap();
        // This very program is always left out of its own list.
        assert!(running(&[own, PathBuf::from(r"C:\none\none.exe")], &[]).is_empty());
        assert_eq!(file_name(r"C:\Apps\Vpn.exe"), "Vpn");
    }
}
