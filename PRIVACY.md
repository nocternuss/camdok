# Privacy

Camdok has no analytics, no telemetry and no account. Settings and caches stay on your PC, in `%APPDATA%\Camdok` and `%LOCALAPPDATA%\Camdok`.

Two notch tabs show things from your PC. Notifications reads the latest entries of the Windows notification list while the tab is open. Clipboard keeps the last six texts you copied in memory, skips anything a password manager marks as private, and forgets it all when Camdok closes. Neither is saved or sent anywhere, and both are off until you turn them on.

It only goes online for these features, and each one can be turned off in the panel:

| Feature | Connects to | What is sent |
| --- | --- | --- |
| AI usage | The provider you are signed in to (Claude, Codex, ...) | The sign-in the provider's own app saved on this PC |
| Weather | Open-Meteo, MET Norway as a backup, BigDataCloud for city names | Approximate coordinates or the city you typed |
| Wallpapers | GitHub | Only the image you pick is downloaded |

| Updates | GitHub Releases (`nocternuss/camdok`) | Only checks the latest release version and downloads the installer when you confirm |

Like any website, these services can see your IP address. Automatic update checks can be turned off in **Settings → System**.
