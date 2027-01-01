<p align="center">
  <img src="assets/brand/camdok-1024.png" width="112" alt="Camdok logo">
</p>

<h1 align="center">Camdok</h1>

<p align="center">
  A lightweight black glass dock, notch, launcher, and video wallpaper for Windows 11.
</p>

Camdok replaces the Windows taskbar with a black glass dock at the bottom and a slim bar at the top. The notch in the middle displays what is playing and expands into a tabbed panel when you hover over it.

Written in Rust and rendered natively with the Windows compositor, Camdok uses around **32 MB of RAM** in the background (dock, guard, and search worker combined). There is no browser engine running in the background: the control panel is a separate process that frees all its memory the moment you close its window.

![Launcher](docs/launcher.png)

![Dock](docs/dock.png)

| Notch | Control panel |
| --- | --- |
| ![Notch](docs/notch.png) | ![Control panel](docs/panel.png) |

## Features

**Notch**
- Song and AI usage at a glance, right in the bar
- Opens into tabs: music, AI usage, sites, notifications, file shelf, clipboard, tools, controls, shortcuts and sound. Each one can be hidden
- The slider beside the song sets the player's own volume, and its booster makes only that app 150, 200 or 300% as loud
- A second booster in the controls tab does the same for the whole computer: it turns the speakers up first and only makes the rest digitally, with a limiter that keeps the shape of the sound
- Notifications can be cleared from the notch
- Stays reachable over borderless full screen games

**Dock**
- Icons grow under the pointer, the focused app gets a line and other open apps a dot
- Clock tile in glass, black or white, with 12/24 hours, date and seconds. A click opens a panel with a calendar and a countdown
- Right-click menu with the app's own tasks, new window, run as administrator, pin, minimize, close and end task
- Drag icons to put them in the order you like
- Genie animation when windows are minimized

**Launcher**
- See-through black panel with every app, search and categories. Also comes as a full grid or a watch-like honeycomb
- White light runs along the edges as it opens, and another follows the pointer along the top and sides of the screen. A wave of it runs around the screen when a song starts or stops. Colour, brightness and reach are yours to set

**Windows**
- Optional red, yellow and green buttons on the window in front, over that app's own live title bar. Green goes full screen, right-click on it maximizes
- Light, dark, frosted, clear, liquid glass and plain black themes, for the dock and the top bar separately

**Wallpapers & Video Library**
- Built-in static wallpaper gallery with optional automatic rotation
- Local **Video Wallpaper Library** (`MP4`, `WebM`, `MOV`, `MKV`, `WMV`, `M4V`) powered by Windows 11's native hardware-accelerated `MediaPlayer` + `Windows.UI.Composition`
- Uses **0 MB RAM** while inactive and automatically pauses during fullscreen apps, games, or the lock screen

**Control panel**
- Clean, streamlined layout: essential controls up top and fine-grained options neatly tucked inside collapsible **Advanced settings**
- Overview page with live memory usage, **Light mode** switch, and an on-demand Search toggle
- Size, spacing, position, theme, clock, notch, previews, wallpapers, search, and more
- 13 languages supported

## Install

1. Download **`Camdok-v1-win-x64-portable.zip`** (recommended — no installer stub) or **`Camdok-v1-win-x64-setup.zip`** from [Releases](https://github.com/nocternuss/camdok/releases/latest).
2. Unzip it and run `camdok.exe` (portable) or `Camdok-kurulum.exe` (installer, no administrator rights needed).
3. Open **Camdok** from the Start menu (or `camdok-settings.exe`) to open the control panel.

> **Windows SmartScreen note:** Camdok is an open-source build without a paid code-signing certificate, so browsers or Windows SmartScreen may warn about an unknown publisher. Verify the download against `SHA256.txt` on the release page, or build it yourself with the steps below.

Uninstalling brings the Windows taskbar back. If you ever need it back in a hurry, run `camdok.exe --quit`.

## Good to know

- The genie animation loads a small DLL into other programs. Turn it off before playing games with anti-cheat.
- Camdok hides its bars while an app is full screen. The notch can stay reachable in games (a setting), but not over exclusive full screen.
- The volume booster delays sound by about 40 ms, and boosts a browser as a whole, not a single tab.
- It has no telemetry. What goes online, and how to turn it off, is in [PRIVACY.md](PRIVACY.md).

## Build

You need [Rust](https://rustup.rs) with the MSVC tools, Node.js 24 and pnpm 11.

```powershell
cd apps/settings
pnpm install
pnpm build
cd ../..
cargo build --release -p camdok -p camdok-hook -p camdok-settings
```

The programs end up in `target/release`. The [workflow](.github/workflows/derle.yml) also shows how the installer is made.

| Folder | What is in it |
| --- | --- |
| `apps/dock` | Dock, top bar and notch |
| `apps/settings` | Control panel (Tauri + React) and installer |
| `crates` | Configuration, layout, Windows integration, search, weather |
| `araclar` | Script that draws the logo and wallpapers |

## Credits

Camdok is a fork of [Muelle](https://github.com/crafter-station/Muelle) 0.1.48 by its contributors. Most of the code comes from there: the dock, the top bar, the genie effect and the settings app. Camdok adds the tabbed notch, the volume booster, the glass launcher, the lights, the new right-click menu, the active app line, the clock options, the overview page and its own look.

Released under the [MIT License](LICENSE). Camdok is not affiliated with Muelle, Microsoft, Apple or Anthropic.

## Code Signing

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).
