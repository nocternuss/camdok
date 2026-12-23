<p align="center">
  <img src="assets/brand/camdok-1024.png" width="112" alt="Camdok logo">
</p>

<h1 align="center">Camdok</h1>

<p align="center">
  A black glass dock, menu bar and notch for Windows 11.<br>
  <a href="#türkçe">Türkçe açıklama aşağıda</a>
</p>

Camdok replaces the Windows taskbar with a glass dock at the bottom and a slim bar at the top. The black notch in the middle shows what is playing, and opens into a panel when you rest the pointer on it.

It is written in Rust and draws with the Windows compositor. There is no browser engine running in the background: the control panel is a separate program that only uses memory while its window is open.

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
- See-through glass panel with every app, search and categories. Also comes as a full grid or a watch-like honeycomb
- White light runs along the edges as it opens, and another follows the pointer along the top and sides of the screen. A wave of it runs around the screen when a song starts or stops. Colour, brightness and reach are yours to set

**Windows**
- Optional red, yellow and green buttons on the window in front, over that app's own live title bar. Green goes full screen, right-click on it maximizes
- Light, dark, frosted, clear, liquid glass and plain black themes, for the dock and the top bar separately

**Control panel**
- Overview page with Camdok's live memory use and a switch that turns off everything running in the background
- Size, spacing, position, theme, clock, notch, previews, search and more
- 13 languages. The newest options are only translated into Turkish and English so far

## Install

1. Download `Camdok-kurulum.exe` from [Releases](https://github.com/nocternuss/camdok/releases).
2. Run it. No administrator rights needed.
3. Open **Camdok** from the Start menu to get the control panel.

The installer is not code-signed yet, so Windows SmartScreen may warn you about an unknown publisher. If you would rather not trust a binary, build it yourself with the steps below.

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

---

## Türkçe

Camdok, Windows görev çubuğunun yerine altta cam bir çubuk, üstte ince siyah bir çubuk koyar. Ortadaki siyah çentik çalan şarkıyı gösterir; üzerine gelince sekmeli bir panele dönüşür.

**Neler var?**
- Çentikte müzik, yapay zekâ kullanımı, siteler, bildirimler, dosya rafı, pano, araçlar, kontroller, kısayollar ve ses sekmeleri
- Üzerine gelince büyüyen simgeler, öndeki uygulamanın altında çizgi
- Sürükleyerek sıralanan simgeler, simsiyah tema, öndeki pencerede kırmızı, sarı ve yeşil düğmeler (yeşil tam ekran yapar)
- Arkası görünen cam uygulama menüsü, açılırken kenarlarda dolaşan ışık ve ekranın üst ve yan kenarlarında fareyi izleyen, şarkı başlayıp durunca dalgalanan ışık
- Müzik panelinde uygulamanın kendi ses ayarı ve yükselticisi, kontroller sekmesinde tüm bilgisayar için ses yükseltici: %150, %200, %300
- Rengi ve biçimi değişen, tıklayınca takvim ve geri sayım açan saat, yenilenmiş sağ tık menüsü, pencere küçültme animasyonu
- Canlı RAM kullanımını gösteren ve arka plan işlerini tek düğmeyle kapatan yönetim paneli

**Kurulum:** [Releases](https://github.com/nocternuss/camdok/releases) sayfasından `Camdok-kurulum.exe` dosyasını indirip çalıştır. Yönetim paneli için Başlat menüsünden **Camdok**'u aç. Kurulum dosyası henüz imzalı değil, bu yüzden Windows "bilinmeyen yayıncı" uyarısı gösterebilir.

**Oyun oynuyorsan:** Hile korumalı oyunlardan önce cin efektini kapat, çünkü bu efekt diğer programlara küçük bir DLL yükler.

Camdok, [Muelle](https://github.com/crafter-station/Muelle) 0.1.48 üzerine kuruludur ve MIT lisanslıdır.
