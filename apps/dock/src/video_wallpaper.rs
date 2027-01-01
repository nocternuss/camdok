//! Hardware-accelerated native video wallpaper rendered behind desktop icons
//! via Windows' built-in WinRT `MediaPlayer` + `Windows.UI.Composition`.
//!
//! Zero external video libraries, 0 MB RAM while inactive, and automatically
//! paused whenever a fullscreen app/game or the lock screen is active.

use std::{cell::RefCell, path::Path, sync::Once};

use anyhow::{Context, Result};
use windows::{
    Foundation::{IClosable, Size, Uri},
    Media::{
        Core::MediaSource,
        Playback::{MediaPlayer, MediaPlayerSurface},
    },
    UI::Composition::{
        CompositionStretch, Compositor, Desktop::DesktopWindowTarget, SpriteVisual, Visual,
    },
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::InvalidateRect,
        System::{
            LibraryLoader::GetModuleHandleW,
            WinRT::Composition::ICompositorDesktopInterop,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, FindWindowExW,
            FindWindowW, GWL_STYLE, GetClientRect, HWND_TOP, RegisterClassW, SMTO_NORMAL,
            SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetParent,
            SetWindowLongPtrW, SetWindowPos, WNDCLASSW, WS_CHILD, WS_CLIPSIBLINGS,
            WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
            WS_POPUP, WS_VISIBLE,
        },
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, w},
};
use windows_numerics::Vector2;

const CLASS: PCWSTR = w!("CamdokVideoWallpaper");

struct DesktopHost {
    parent: HWND,
    insert_after: HWND,
}

struct ActiveVideo {
    path: String,
    host: DesktopHost,
    window: HWND,
    target: DesktopWindowTarget,
    visual: SpriteVisual,
    surface: MediaPlayerSurface,
    player: MediaPlayer,
    paused: bool,
}

thread_local! {
    static VIDEO: RefCell<Option<ActiveVideo>> = const { RefCell::new(None) };
}

/// Starts, replaces, or stops the live video wallpaper. Does nothing (and uses
/// zero memory) when `path` is `None` or empty.
pub fn sync(compositor: &Compositor, path: Option<&str>) {
    let wanted = path
        .map(str::trim)
        .filter(|p| !p.is_empty() && Path::new(p).is_file());
    VIDEO.with_borrow_mut(|slot| {
        if let Some(active) = slot.as_ref()
            && Some(active.path.as_str()) == wanted
        {
            return;
        }
        *slot = None;
        let Some(video_path) = wanted else {
            camdok_shell::power::trim_memory();
            return;
        };
        match ActiveVideo::start(compositor, video_path) {
            Ok(active) => *slot = Some(active),
            Err(error) => {
                camdok_shell::log::line(&format!("video duvar kâğıdı: {error:#}"));
            }
        }
    });
}

/// Auto-pauses playback during fullscreen apps/games or lock screen to keep
/// CPU/GPU usage at 0%.
pub fn set_paused(paused: bool) {
    VIDEO.with_borrow_mut(|slot| {
        if let Some(active) = slot.as_mut()
            && active.paused != paused
        {
            active.paused = paused;
            if paused {
                let _ = active.player.Pause();
                camdok_shell::power::trim_memory();
            } else {
                let _ = active.player.Play();
            }
        }
    });
}

/// Resizes the video surface after monitor geometry changes.
pub fn resize() {
    VIDEO.with_borrow(|slot| {
        if let Some(active) = slot.as_ref() {
            let _ = active.fit_host();
        }
    });
}

/// Releases the player and restores the static desktop surface on exit.
pub fn stop() {
    VIDEO.with_borrow_mut(|slot| {
        *slot = None;
    });
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Standard Win32 default handling for our own desktop child window.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Finds the desktop host behind desktop icons on both Windows 10 / 11 23H2
/// (separate `WorkerW` sibling) and Windows 11 24H2+ (raised desktop where
/// `SHELLDLL_DefView` and `WorkerW` are direct children of `Progman`).
fn find_desktop_host() -> Option<DesktopHost> {
    // SAFETY: Standard Win32 window queries against Progman/WorkerW.
    unsafe {
        let progman = FindWindowW(w!("Progman"), None).ok()?;
        let _ = SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0x0D),
            LPARAM(1),
            SMTO_NORMAL,
            1000,
            None,
        );

        struct Search {
            worker: HWND,
        }
        unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
            // SAFETY: `lparam` points to our local `Search` on the stack.
            unsafe {
                if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None).is_ok()
                    && let Ok(worker) = FindWindowExW(None, Some(hwnd), w!("WorkerW"), None)
                {
                    let state = &mut *(lparam.0 as *mut Search);
                    state.worker = worker;
                    return BOOL(0);
                }
            }
            BOOL(1)
        }

        let mut search = Search {
            worker: HWND::default(),
        };
        let _ = EnumWindows(Some(enum_proc), LPARAM((&raw mut search) as isize));
        if !search.worker.0.is_null() {
            // Classic Windows 10 & Windows 11 21H2–23H2: `worker` is a dedicated
            // top-level WorkerW sitting directly behind the WorkerW holding icons.
            return Some(DesktopHost {
                parent: search.worker,
                insert_after: HWND_TOP,
            });
        }

        // Windows 11 24H2+ raised desktop: `SHELLDLL_DefView` and the wallpaper
        // `WorkerW` are both direct children of `Progman`. Inserting directly
        // after `defview` puts our video behind desktop icons and ABOVE the
        // static wallpaper surface.
        if let Ok(defview) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None) {
            return Some(DesktopHost {
                parent: progman,
                insert_after: defview,
            });
        }
        if let Ok(worker) = FindWindowExW(Some(progman), None, w!("WorkerW"), None) {
            return Some(DesktopHost {
                parent: worker,
                insert_after: HWND_TOP,
            });
        }
        Some(DesktopHost {
            parent: progman,
            insert_after: HWND_TOP,
        })
    }
}

fn file_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let mut uri = String::with_capacity(stripped.len() + 16);
    uri.push_str("file:///");
    for byte in stripped.bytes() {
        match byte {
            b'\\' => uri.push('/'),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' => {
                uri.push(byte as char);
            }
            other => {
                use std::fmt::Write as _;
                let _ = write!(uri, "%{other:02X}");
            }
        }
    }
    uri
}

impl ActiveVideo {
    fn start(compositor: &Compositor, path: &str) -> Result<Self> {
        static REGISTER: Once = Once::new();
        let host = find_desktop_host().context("desktop WorkerW bulunamadı")?;
        let mut rect = RECT::default();
        // SAFETY: Queries the live desktop host client dimensions.
        unsafe {
            GetClientRect(host.parent, &mut rect).context("desktop boyutu okunamadı")?;
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);

        // Create as a top-level WS_POPUP window first: `CreateDesktopWindowTarget`
        // requires a top-level HWND and rejects `WS_CHILD` windows with E_INVALIDARG.
        // We reparent it into `host.parent` right after attaching the composition target.
        // SAFETY: Registers a lightweight window class owned by this thread.
        let window = unsafe {
            let module = GetModuleHandleW(None)?;
            REGISTER.call_once(|| {
                RegisterClassW(&WNDCLASSW {
                    lpfnWndProc: Some(wndproc),
                    hInstance: module.into(),
                    lpszClassName: CLASS,
                    ..Default::default()
                });
            });
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT,
                CLASS,
                w!("CamdokVideo"),
                WS_POPUP | WS_CLIPSIBLINGS,
                0,
                0,
                width,
                height,
                None,
                None,
                Some(module.into()),
                None,
            )
            .context("video duvar kâğıdı penceresi oluşturulamadı")?
        };

        let build = || -> Result<(DesktopWindowTarget, SpriteVisual, MediaPlayerSurface, MediaPlayer)> {
            let player = MediaPlayer::new().context("MediaPlayer oluşturulamadı")?;
            if let Ok(manager) = player.CommandManager() {
                let _ = manager.SetIsEnabled(false);
            }
            let _ = player.SetIsMuted(true);
            let _ = player.SetIsLoopingEnabled(true);
            let _ = player.SetAutoPlay(true);
            let _ = player.SetSurfaceSize(Size {
                Width: width as f32,
                Height: height as f32,
            });

            let surface = player
                .GetSurface(compositor)
                .context("video yüzeyi alınamadı")?;
            let comp_surface = surface
                .CompositionSurface()
                .context("kompozisyon yüzeyi alınamadı")?;
            let brush = compositor.CreateSurfaceBrushWithSurface(&comp_surface)?;
            brush.SetStretch(CompositionStretch::UniformToFill)?;
            let visual = compositor.CreateSpriteVisual()?;
            visual.SetBrush(&brush)?;
            visual.SetSize(Vector2::new(width as f32, height as f32))?;

            // SAFETY: `window` is a live top-level HWND, destroyed after `target` closes in `Drop`.
            let target = unsafe {
                compositor
                    .cast::<ICompositorDesktopInterop>()?
                    .CreateDesktopWindowTarget(window, false)?
            };
            target.SetRoot(&visual)?;

            // Reparent behind desktop icons after the WinRT target is bound.
            // SAFETY: `window` is owned by this thread and `host.parent` is Progman/WorkerW.
            unsafe {
                let _ = SetWindowLongPtrW(
                    window,
                    GWL_STYLE,
                    (WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS).0 as isize,
                );
                let _ = SetParent(window, Some(host.parent));
                let _ = SetWindowPos(
                    window,
                    Some(host.insert_after),
                    0,
                    0,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                );
            }

            let uri = Uri::CreateUri(&HSTRING::from(file_uri(Path::new(path))))?;
            let source = MediaSource::CreateFromUri(&uri)?;
            player.SetSource(&source)?;
            let _ = player.Play();
            Ok((target, visual, surface, player))
        };

        let (target, visual, surface, player) = match build() {
            Ok(parts) => parts,
            Err(error) => {
                // SAFETY: Clean up the window on initialization failure.
                unsafe {
                    let _ = DestroyWindow(window);
                    let _ = InvalidateRect(Some(host.parent), None, true);
                }
                return Err(error);
            }
        };

        Ok(Self {
            path: path.to_owned(),
            host,
            window,
            target,
            visual,
            surface,
            player,
            paused: false,
        })
    }

    fn fit_host(&self) -> Result<()> {
        let mut rect = RECT::default();
        // SAFETY: Queries the live desktop host client dimensions.
        unsafe {
            GetClientRect(self.host.parent, &mut rect)?;
        }
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);
        // SAFETY: Resizes our own child window.
        unsafe {
            let _ = SetWindowPos(
                self.window,
                Some(self.host.insert_after),
                0,
                0,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        let _ = self.player.SetSurfaceSize(Size {
            Width: width as f32,
            Height: height as f32,
        });
        self.visual
            .SetSize(Vector2::new(width as f32, height as f32))?;
        Ok(())
    }
}

impl Drop for ActiveVideo {
    fn drop(&mut self) {
        let _ = self.player.Pause();
        let _ = self.player.SetSource(None::<&windows::Media::Playback::IMediaPlaybackSource>);
        if let Ok(closable) = self.surface.cast::<IClosable>() {
            let _ = closable.Close();
        }
        if let Ok(closable) = self.player.cast::<IClosable>() {
            let _ = closable.Close();
        }
        let _ = self.target.SetRoot(None::<&Visual>);
        if let Ok(closable) = self.target.cast::<IClosable>() {
            let _ = closable.Close();
        }
        // SAFETY: Destroys our own child window and repaints the desktop behind it.
        unsafe {
            let _ = DestroyWindow(self.window);
            let _ = InvalidateRect(Some(self.host.parent), None, true);
        }
    }
}
