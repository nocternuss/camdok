//! Offline previews, on-demand originals. Only an explicit choice changes Windows.

mod cache;
mod catalog;
pub(crate) mod slideshow;

use catalog::entry;

use std::{
    env,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

use windows::{
    Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
            CoUninitialize,
        },
        UI::{
            Shell::{DesktopWallpaper, IDesktopWallpaper},
            WindowsAndMessaging::{
                SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
            },
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

static APPLYING: AtomicBool = AtomicBool::new(false);

struct ApplyGuard;
impl ApplyGuard {
    fn acquire() -> Result<Self, String> {
        APPLYING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| Self)
            .map_err(|_| "A wallpaper change is already in progress".into())
    }
}
impl Drop for ApplyGuard {
    fn drop(&mut self) {
        APPLYING.store(false, Ordering::Release);
    }
}

struct Apartment(bool);
impl Apartment {
    fn new() -> Result<Self, String> {
        let status = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if status.is_err() && status != RPC_E_CHANGED_MODE {
            return Err(status.to_string());
        }
        Ok(Self(status.is_ok()))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

struct Text(PWSTR);
impl Drop for Text {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.0.cast())) };
    }
}

fn with_desktop<T>(
    action: impl FnOnce(&IDesktopWallpaper) -> Result<T, String>,
) -> Result<T, String> {
    let _apartment = Apartment::new()?;
    // The interface is released before its apartment, on this same worker.
    let desktop: IDesktopWallpaper =
        unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
            .map_err(|error| error.to_string())?;
    action(&desktop)
}

fn cache_dir() -> Result<PathBuf, String> {
    env::var_os("LOCALAPPDATA")
        .map(|root| PathBuf::from(root).join("Camdok").join("Wallpapers"))
        .ok_or_else(|| "The local application data folder is unavailable".into())
}

fn selected_path(root: &Path, current: &Path) -> Option<u8> {
    catalog::all()
        .ok()?
        .iter()
        .position(|asset| {
            root.join(&asset.name)
                .to_string_lossy()
                .eq_ignore_ascii_case(&current.to_string_lossy())
        })
        .map(|index| index as u8 + 1)
}

/// Read-only snapshot; an empty/multi-monitor/slideshow result is not a gallery selection.
#[tauri::command]
pub async fn wallpaper_selection() -> Result<Option<u8>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let root = cache_dir()?;
        with_desktop(|desktop| {
            let text = Text(
                unsafe { desktop.GetWallpaper(PCWSTR::null()) }
                    .map_err(|error| error.to_string())?,
            );
            if text.0.is_null() {
                return Ok(None);
            }
            let path = unsafe { text.0.to_string() }.map_err(|error| error.to_string())?;
            Ok(selected_path(&root, Path::new(&path)).or_else(|| {
                slideshow::gallery_dir()
                    .ok()
                    .and_then(|root| selected_path(&root, Path::new(&path)))
            }))
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

fn apply_at(
    id: u8,
    root: &Path,
    fetch: impl FnOnce(&catalog::Wallpaper, &mut std::fs::File) -> Result<(), String>,
    set: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let asset = entry(id)?;
    let path = cache::materialize(asset, root, fetch)?;
    set(&path)
}

/// Only accepts a catalog ID, never a URL, caller-supplied path or executable.
#[tauri::command]
pub async fn apply_wallpaper(id: u8) -> Result<(), String> {
    entry(id)?;
    let guard = ApplyGuard::acquire()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let persistent = slideshow::gallery_dir()?;
        apply_at(
            id,
            &cache_dir()?,
            |asset, output| {
                if cache::copy_cached(asset, &persistent, output)? {
                    return Ok(());
                }
                cache::download(asset, output)
            },
            set_static,
        )?;
        camdok_shell::dock_link::notify_wallpaper_changed();
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

fn set_static(path: &Path) -> Result<(), String> {
    let path = HSTRING::from(path.as_os_str());
    // The gallery applies one image to the entire desktop. Use the
    // persisted system setting and its normal shell notification:
    // SetWallpaper(NULL) can return while DWM still samples the old
    // wallpaper. This runs on a blocking worker, never the UI thread.
    // SAFETY: SPI_SETDESKWALLPAPER reads the live, NUL-terminated path;
    // the Win32 signature uses PVOID but does not modify that string.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(path.as_ptr().cast_mut().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .map_err(|error| error.to_string())
}

const VIDEO_EXTENSIONS: [&str; 6] = ["mp4", "webm", "mov", "mkv", "wmv", "m4v"];
const MAX_VIDEO_BYTES: u64 = 512 * 1024 * 1024;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoWallpaper {
    pub name: String,
    pub path: String,
    pub size_bytes: u64,
}

fn video_library_dir() -> Result<PathBuf, String> {
    Ok(cache_dir()?.join("Videos"))
}

fn is_video_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| VIDEO_EXTENSIONS.iter().any(|ok| ext.eq_ignore_ascii_case(ok)))
}

fn video_entry(path: PathBuf) -> Option<VideoWallpaper> {
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || !is_video_file(&path) {
        return None;
    }
    let name = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "Video".to_owned());
    Some(VideoWallpaper {
        name,
        path: path.to_string_lossy().into_owned(),
        size_bytes: meta.len(),
    })
}

fn unique_library_path(dir: &Path, source: &Path) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "video".to_owned());
    let clean_stem: String = stem
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean_stem = clean_stem.trim().trim_matches('.');
    let clean_stem = if clean_stem.is_empty() { "video" } else { clean_stem };
    let ext = source
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "mp4".to_owned());
    let first = dir.join(format!("{clean_stem}.{ext}"));
    if !first.exists() {
        return first;
    }
    for index in 2..1000 {
        let candidate = dir.join(format!("{clean_stem} ({index}).{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

/// Lists all locally imported video wallpapers in `%LOCALAPPDATA%\Camdok\Wallpapers\Videos`.
#[tauri::command]
pub async fn list_video_wallpapers() -> Result<Vec<VideoWallpaper>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let dir = video_library_dir()?;
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut videos: Vec<VideoWallpaper> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| video_entry(entry.path()))
            .collect();
        videos.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(videos)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Prompts for a local video file and imports a copy into Camdok's video library.
#[tauri::command]
pub async fn add_video_wallpaper(
    window: tauri::WebviewWindow,
    videos: String,
) -> Result<Option<VideoWallpaper>, String> {
    let owner = window
        .hwnd()
        .map(|hwnd| hwnd.0 as isize)
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = camdok_shell::folder::pick_video(owner, &videos) else {
            return Ok(None);
        };
        let source = PathBuf::from(&picked);
        if !is_video_file(&source) {
            return Err("unsupported".into());
        }
        let meta = std::fs::metadata(&source).map_err(|error| error.to_string())?;
        if meta.len() > MAX_VIDEO_BYTES {
            return Err("too_large".into());
        }
        let dir = video_library_dir()?;
        std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
        let dest = unique_library_path(&dir, &source);
        if source.canonicalize().ok() != dest.canonicalize().ok() {
            std::fs::copy(&source, &dest).map_err(|error| error.to_string())?;
        }
        video_entry(dest).map(Some).ok_or_else(|| "import".into())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Removes a video file from Camdok's own video library folder.
#[tauri::command]
pub async fn remove_video_wallpaper(path: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = video_library_dir()?;
        let Ok(root) = dir.canonicalize() else {
            return Ok(());
        };
        let target = PathBuf::from(path);
        let Ok(canonical) = target.canonicalize() else {
            return Ok(());
        };
        if !canonical.starts_with(&root) || !canonical.is_file() {
            return Err("forbidden".into());
        }
        std::fs::remove_file(&canonical).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests;
