//! Camdok settings: a separate process that exists only while its window is
//! open. It edits the configuration file and tells the dock to reload it.
//!
//! With `--update` it opens no window: the dock starts it that way once a
//! day, while the user is away, to install a newer version if there is one.
//! It exits as soon as it knows there is none.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod diagnostics;
mod navigation;
mod search;
mod updater;
mod usage;
mod wallpapers;
mod weather;
mod weather_cities;
mod weather_locality;

use std::{
    env, io,
    path::PathBuf,
    process::Command,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use camdok_config::Config;
use camdok_shell::{autostart, dock_link, launcher};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindowBuilder};

/// The dock is installed next to this app.
fn dock_exe() -> io::Result<PathBuf> {
    Ok(env::current_exe()?.with_file_name("camdok.exe"))
}

#[tauri::command]
fn get_config() -> Config {
    camdok_config::load(&camdok_config::default_path())
        .ok()
        .flatten()
        .unwrap_or_default()
}

/// Writes a front-end failure to `camdok.log`, so problems the window
/// recovers from quietly still leave a trace for bug reports. Input is
/// trimmed and kept to one line: the log must not grow from a runaway caller.
#[tauri::command]
fn log_frontend_error(context: String, message: String) {
    let one_line = |text: &str, limit: usize| -> String {
        text.chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(limit)
            .collect()
    };
    camdok_shell::log::line(&format!(
        "settings: {}: {}",
        one_line(&context, 80),
        one_line(&message, 400)
    ));
}

/// The defaults live in `camdok-config`; the window asks for them to reset.
#[tauri::command]
fn default_config() -> Config {
    Config::default()
}

#[tauri::command]
async fn set_config(
    patch: serde_json::Map<String, serde_json::Value>,
    preview_mascot: Option<bool>,
) -> Result<Config, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let preview_mascot =
            preview_mascot.unwrap_or(false) && patch.contains_key("mascotCharacter");
        let config = camdok_config::update_preferences(&camdok_config::default_path(), patch)
            .map_err(|error| {
                camdok_shell::log::line(&format!("guardar ajustes: {error}"));
                error.to_string()
            })?;
        dock_link::notify_config_changed_with_preview(preview_mascot);
        Ok(config)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Read-only animation preference for the Settings view. Windows remains
/// the source of truth; the dock owns status-item preference notifications.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WindowsPreferences {
    animations: bool,
    displays: Vec<DisplayChoice>,
}

#[derive(Serialize)]
struct DisplayChoice {
    id: String,
    name: String,
    width: i32,
    height: i32,
    primary: bool,
}

#[tauri::command]
async fn windows_preferences() -> Result<WindowsPreferences, String> {
    tauri::async_runtime::spawn_blocking(|| WindowsPreferences {
        animations: camdok_shell::system::animations_enabled(),
        displays: camdok_shell::system::displays::connected()
            .into_iter()
            .map(|display| DisplayChoice {
                id: display.id,
                name: display.name,
                width: display.monitor.screen.right - display.monitor.screen.left,
                height: display.monitor.screen.bottom - display.monitor.screen.top,
                primary: display.primary,
            })
            .collect(),
    })
    .await
    .map_err(|error| error.to_string())
}

/// The page of Windows Settings with that switch: "Animation effects" on
/// Windows 11, "Show animations in Windows" on Windows 10.
#[tauri::command]
fn open_animation_settings() -> Result<(), String> {
    let page = if camdok_shell::system::is_windows_11() {
        "ms-settings:easeofaccess-visualeffects"
    } else {
        "ms-settings:easeofaccess-display"
    };
    launcher::open(page).map_err(|error| error.to_string())
}

/// Asks for the folder the dock shows as a menu, opened at `current`;
/// `None` if the user cancels. The dialog runs on its own thread, so the
/// window keeps drawing behind it.
#[tauri::command]
async fn pick_folder(
    window: tauri::WebviewWindow,
    current: Option<String>,
) -> Result<Option<String>, String> {
    let owner = window
        .hwnd()
        .map(|hwnd| hwnd.0 as isize)
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        camdok_shell::folder::pick(owner, current.as_deref())
    })
    .await
    .map_err(|error| error.to_string())
}

/// An app, shortcut or file for the menu bar clock to open. `apps` and `all`
/// name the dialog's file types in the language Settings shows.
#[tauri::command]
async fn pick_clock_target(
    window: tauri::WebviewWindow,
    current: Option<String>,
    apps: String,
    all: String,
) -> Result<Option<String>, String> {
    let owner = window
        .hwnd()
        .map(|hwnd| hwnd.0 as isize)
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        camdok_shell::folder::pick_file(owner, current.as_deref(), &apps, &all)
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
async fn get_autostart() -> Result<bool, String> {
    let dock = dock_exe().map_err(|error| error.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        Ok(
            autostart::enabled_for(&dock.to_string_lossy()).unwrap_or_else(|error| {
                camdok_shell::log::line(&format!(
                    "no se pudo consultar el inicio automático: {error}"
                ));
                // The cached choice still lets Settings open if the scheduler
                // service is unavailable. An explicit change reports its error.
                autostart::is_enabled()
            }),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn set_autostart(enabled: bool) -> Result<(), String> {
    let dock = dock_exe().map_err(|error| error.to_string())?;
    let target = enabled.then(|| dock.to_string_lossy().into_owned());
    tauri::async_runtime::spawn_blocking(move || {
        autostart::set(target.as_deref()).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The update found by the last check, kept until the user installs or skips it.
#[derive(Default)]
struct PendingUpdate(Mutex<PendingState>);

#[derive(Default)]
struct PendingState {
    update: Option<updater::ReleaseUpdate>,
    standalone: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingUpdateView {
    update: updater::ReleaseUpdate,
    standalone: bool,
}

#[tauri::command]
fn pending_update(pending: State<'_, PendingUpdate>) -> Option<PendingUpdateView> {
    let guard = pending.0.lock().ok()?;
    let update = guard.update.clone()?;
    Some(PendingUpdateView {
        update,
        standalone: guard.standalone,
    })
}

/// Asks GitHub Releases (`nocternuss/camdok`) for a newer version; returns it,
/// if any. Only runs while Settings or `--update` is active.
#[tauri::command]
async fn check_update(
    pending: State<'_, PendingUpdate>,
) -> Result<Option<updater::ReleaseUpdate>, String> {
    if !camdok_shell::updates::ENABLED {
        return Ok(None);
    }
    let found = tauri::async_runtime::spawn_blocking(updater::fetch_latest)
        .await
        .map_err(|error| error.to_string())??;
    let mut guard = pending.0.lock().map_err(|error| error.to_string())?;
    guard.update = found.clone();
    Ok(found)
}

#[tauri::command]
fn skip_update(version: String, pending: State<'_, PendingUpdate>) {
    camdok_shell::updates::skip_version(&version);
    if let Ok(mut guard) = pending.0.lock() {
        guard.update = None;
    }
}

#[tauri::command]
fn open_release_notes(url: String) -> Result<(), String> {
    if !updater::is_release_page(&url) {
        return Err("URL not allowed".into());
    }
    launcher::open(&url).map_err(|error| error.to_string())
}

/// Launches the NSIS uninstaller installed alongside this executable. The
/// uninstaller stops the dock, restores the Windows taskbar and removes Camdok.
#[tauri::command]
fn uninstall_camdok() -> Result<(), String> {
    let uninstaller = env::current_exe()
        .map_err(|error| error.to_string())?
        .with_file_name("uninstall.exe");
    if !uninstaller.is_file() {
        return Err("uninstall.exe not found".into());
    }
    Command::new(uninstaller)
        .spawn()
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// A fixed destination: this command cannot launch arbitrary frontend input.
#[tauri::command]
async fn open_repository() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(|| {
        launcher::open("https://github.com/nocternuss/camdok")
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// A small data URI, never a path or screenshot of the user's desktop.
#[tauri::command]
async fn wallpaper_preview(window: tauri::WebviewWindow) -> Option<String> {
    let hwnd = window.hwnd().ok()?.0 as isize;
    tauri::async_runtime::spawn_blocking(move || {
        data_uri(camdok_shell::imagery::wallpaper_preview(hwnd)?)
    })
    .await
    .ok()
    .flatten()
}

/// A picture as a data URI, which the window may show.
fn data_uri(image: camdok_shell::icons::IconImage) -> Option<String> {
    use base64::Engine;
    let mut rgba = image.bgra;
    for pixel in rgba.as_chunks_mut::<4>().0 {
        // The pixels are premultiplied; PNG keeps straight color and alpha.
        let alpha = u32::from(pixel[3]);
        pixel.swap(0, 2);
        for value in &mut pixel[..3] {
            *value = (u32::from(*value) * 255)
                .checked_div(alpha)
                .unwrap_or(0)
                .min(255) as u8;
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().ok()?.write_image_data(&rgba).ok()?;
    }
    Some(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

/// Asks for a picture for the menu bar's icon and keeps a copy of it, whose
/// path it returns; `None` if the user cancels. A picture that breaks the
/// rules shown beside the button is refused with its `Problem` code.
#[tauri::command]
async fn pick_menu_icon(
    window: tauri::WebviewWindow,
    current: Option<String>,
    images: String,
) -> Result<Option<String>, String> {
    let owner = window
        .hwnd()
        .map(|hwnd| hwnd.0 as isize)
        .unwrap_or_default();
    tauri::async_runtime::spawn_blocking(move || {
        let Some(picked) = camdok_shell::folder::pick_image(owner, &images) else {
            return Ok(None);
        };
        camdok_shell::menu_icon::import(
            std::path::Path::new(&picked),
            current.as_deref().map(std::path::Path::new),
        )
        .map(|copy| Some(copy.to_string_lossy().into_owned()))
        .map_err(|problem| problem.code().to_owned())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// The chosen picture, to show in the window.
#[tauri::command]
async fn menu_icon_preview(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        data_uri(camdok_shell::menu_icon::load(std::path::Path::new(&path), 64).ok()?)
    })
    .await
    .ok()
    .flatten()
}

/// Downloads `Camdok-kurulum.exe` from GitHub Releases with live progress
/// events, verifies SHA-256, and launches silent `/S /UPDATE`.
#[tauri::command]
async fn install_update(
    app: tauri::AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<(), String> {
    let update = pending
        .0
        .lock()
        .map_err(|error| error.to_string())?
        .update
        .clone()
        .ok_or("No pending update")?;
    tauri::async_runtime::spawn_blocking(move || updater::download_and_install(&app, &update))
        .await
        .map_err(|error| error.to_string())?
}

/// The argument the dock starts this app with for a background update check.
const UPDATE_ARG: &str = "--update";

/// Checks GitHub Releases in the background without opening a window. If a
/// newer version is found (and not skipped), opens a sleek compact glass update
/// prompt asking the user if they want to update; otherwise exits immediately.
async fn update_in_background(app: AppHandle) {
    let config = get_config();
    let allowed = camdok_shell::updates::ENABLED && config.check_updates;
    let found = if allowed {
        tauri::async_runtime::spawn_blocking(updater::fetch_latest)
            .await
            .ok()
            .and_then(|res| res.ok())
            .flatten()
    } else {
        None
    };

    let window_opened = || app.get_webview_window("main").is_some();
    if let Some(info) = found {
        let skipped = camdok_shell::updates::skipped_version();
        if skipped.as_deref() != Some(info.version.as_str()) {
            let standalone = !window_opened();
            if let Ok(mut guard) = app.state::<PendingUpdate>().0.lock() {
                guard.update = Some(info.clone());
                guard.standalone = standalone;
            }
            if standalone {
                show_update_window(&app);
            } else {
                let _ = app.emit(
                    "update-available",
                    PendingUpdateView {
                        update: info,
                        standalone: false,
                    },
                );
            }
            return;
        }
    }
    if !window_opened() {
        app.exit(0);
    }
}

/// Opens a compact, centered, borderless acrylic glass window exclusively for
/// the update prompt and download progress view.
fn show_update_window(app: &AppHandle) {
    if OPENING.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    } else if let Some(config) = app.config().app.windows.first() {
        match WebviewWindowBuilder::from_config(app, config).and_then(|builder| {
            builder
                .title("Camdok Update")
                .inner_size(480.0, 430.0)
                .min_inner_size(440.0, 380.0)
                .resizable(false)
                .maximizable(false)
                .center()
                .visible(false)
                .build()
        }) {
            Ok(window) => {
                let _ = window.show();
                let _ = window.set_focus();
            }
            Err(error) => eprintln!("camdok-settings: update window: {error}"),
        }
    }
    OPENING.store(false, Ordering::Release);
}

/// Set while the window is being built. Building runs a message loop of its
/// own, so a second click can arrive halfway; starting another build inside
/// the first froze the whole program with no window on screen.
static OPENING: AtomicBool = AtomicBool::new(false);

/// Opens the Settings window, or brings it forward if it is open.
fn show_window(app: &AppHandle, point: Option<(i32, i32)>) {
    if OPENING.swap(true, Ordering::AcqRel) {
        return;
    }
    build_or_show(app, point);
    OPENING.store(false, Ordering::Release);
}

fn build_or_show(app: &AppHandle, point: Option<(i32, i32)>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let Some(config) = app.config().app.windows.first() else {
        return;
    };
    match WebviewWindowBuilder::from_config(app, config)
        .and_then(|window| window.visible(false).build())
    {
        Ok(window) => {
            search::install_shortcut_capture(&window);
            if let Some((x, y)) = point
                && let Some(monitor) =
                    camdok_shell::system::monitor_at(windows::Win32::Foundation::POINT { x, y })
            {
                // Move while hidden; querying again accommodates a DPI change.
                for _ in 0..2 {
                    if let Ok(size) = window.outer_size() {
                        let width = monitor.work_right - monitor.work_left;
                        let height = monitor.work_bottom - monitor.work_top;
                        let x = monitor.work_left + ((width - size.width as i32) / 2).max(0);
                        let y = monitor.work_top + ((height - size.height as i32) / 2).max(0);
                        if let Err(error) = window.set_position(tauri::PhysicalPosition::new(x, y))
                        {
                            camdok_shell::log::line(&format!("settings: colocar ventana: {error}"));
                            break;
                        }
                    }
                }
            }
            let _ = window.show();
            let _ = window.set_focus();
        }
        Err(error) => eprintln!("camdok-settings: {error}"),
    }
}

/// Closes an earlier copy that stopped responding. Every later start would
/// hand over to it and show nothing.
fn close_frozen_copy() {
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::Threading::{
                OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
                WaitForSingleObject,
            },
            UI::WindowsAndMessaging::{
                FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
                WM_NULL,
            },
        },
        core::w,
    };
    // SAFETY: Looks up our own hidden window, whose class only this app
    // registers, and ends its process only if it ignores a message.
    unsafe {
        let Ok(window) = FindWindowW(w!("app.camdok.settings-sic"), None) else {
            return;
        };
        let answered = SendMessageTimeoutW(
            window,
            WM_NULL,
            Default::default(),
            Default::default(),
            SMTO_ABORTIFHUNG,
            4000,
            None,
        );
        if answered.0 != 0 {
            return;
        }
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        if let Ok(process) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id) {
            camdok_shell::log::line("settings: closing a copy that stopped responding");
            let _ = TerminateProcess(process, 1);
            WaitForSingleObject(process, 2000);
            let _ = CloseHandle(process);
        }
    }
}

fn main() {
    if env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        // Trim unnecessary Chromium background features in Settings WebView2 to
        // reduce memory footprint while the Settings window is open.
        // SAFETY: Called once at process entry before any threads are spawned.
        unsafe {
            env::set_var(
                "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,Translate \
                 --disable-background-networking --disable-component-update \
                 --disable-extensions --disable-sync --no-first-run --renderer-process-limit=1",
            );
        }
    }
    camdok_config::migrate_legacy_folder();
    close_frozen_copy();
    let background = env::args().any(|arg| arg == UPDATE_ARG);
    // The Start menu entry opens this app: it also brings back a dock the user quit.
    if !background
        && !dock_link::is_running()
        && let Err(error) = dock_exe().and_then(|dock| Command::new(dock).spawn())
    {
        eprintln!("camdok-settings: no se pudo abrir el dock: {error}");
    }
    let result = tauri::Builder::default()
        // First, so a second launch exits before doing anything else.
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            let section = search::section_from(args.iter().cloned());
            // The open window checks for updates itself; a background update
            // started meanwhile has nothing to do.
            if !args.iter().any(|arg| arg == UPDATE_ARG) {
                let was_standalone = app
                    .state::<PendingUpdate>()
                    .0
                    .lock()
                    .map(|mut guard| std::mem::replace(&mut guard.standalone, false))
                    .unwrap_or(false);
                if was_standalone && let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_resizable(true);
                    let _ = window.set_maximizable(true);
                    let _ = window.set_min_size(Some(tauri::LogicalSize::new(680.0, 480.0)));
                    let _ = window.set_size(tauri::LogicalSize::new(897.0, 644.0));
                    let _ = window.center();
                    let _ = app.emit("show-settings", ());
                }
                let weather = args.iter().any(|arg| arg == navigation::WEATHER_ARG);
                if weather {
                    app.state::<navigation::Navigation>().request_weather();
                }
                show_window(app, navigation::display_point(&args));
                // A window just opened reads the section for itself.
                if let Some(section) = section {
                    let _ = app.emit("show-section", section);
                }
                if weather {
                    let _ = app.emit(navigation::EVENT, ());
                }
            }
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(PendingUpdate::default())
        .manage(navigation::Navigation::new(
            env::args().any(|arg| arg == navigation::WEATHER_ARG),
        ))
        .manage(weather::LocationRequest::default())
        .manage(weather_cities::CitySearch::default())
        .setup(move |app| {
            if background {
                tauri::async_runtime::spawn(update_in_background(app.handle().clone()));
            } else {
                show_window(
                    app.handle(),
                    navigation::display_point(&env::args().collect::<Vec<_>>()),
                );
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_config,
            log_frontend_error,
            navigation::settings_target,
            default_config,
            set_config,
            get_autostart,
            set_autostart,
            windows_preferences,
            open_animation_settings,
            pick_folder,
            pick_clock_target,
            pick_menu_icon,
            menu_icon_preview,
            check_update,
            pending_update,
            install_update,
            skip_update,
            open_release_notes,
            uninstall_camdok,
            open_repository,
            diagnostics::diagnostics,
            usage::dock_usage,
            diagnostics::import_settings,
            weather::locate_weather,
            weather_cities::search_weather_cities,
            weather::cancel_weather_location,
            weather::open_weather_location_settings,
            weather::open_weather_attribution,
            wallpaper_preview,
            wallpapers::wallpaper_selection,
            wallpapers::apply_wallpaper,
            wallpapers::list_video_wallpapers,
            wallpapers::add_video_wallpaper,
            wallpapers::remove_video_wallpaper,
            search::search_status,
            search::suspend_search_hotkey,
            search::rebuild_search_index,
            search::clear_search_history,
            search::initial_section,
            wallpapers::slideshow::wallpaper_slideshow,
            wallpapers::slideshow::set_wallpaper_slideshow
        ])
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("camdok-settings: {error}");
    }
}
