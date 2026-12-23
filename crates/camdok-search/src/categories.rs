//! What kind of app each one is, for the launcher's chips. Windows does not
//! say, so it is guessed from the name; an app no word fits has no kind and is
//! still listed among all of them.

use crate::launchpad::is_tool;
use crate::search::Entry;

/// In the order of the chips and of `Strings::categories`.
pub const UTILITIES: usize = 0;
const SOCIAL: usize = 1;
const PRODUCTIVITY: usize = 2;
const ENTERTAINMENT: usize = 3;
const CREATIVITY: usize = 4;
const DEVELOPER: usize = 5;
const GAMES: usize = 6;
pub const COUNT: usize = 7;

/// The first that fits wins: "Roblox Studio" makes games, "Roblox" is one.
const WORDS: [(usize, &[&str]); COUNT] = [
    (
        DEVELOPER,
        &[
            "roblox studio", "visual studio", "android studio", "github", "git", "python", "idle",
            "node", "powershell", "terminal", "docker", "unity", "unreal", "cursor", "jetbrains",
            "intellij", "pycharm", "webstorm", "rider", "wsl", "ubuntu", "sublime", "notepad++",
            "postman", "cmd", "java", "claude", "windsurf", "zed", "sdk",
        ],
    ),
    (
        GAMES,
        &[
            "steam", "epic games", "riot", "valorant", "league of legends", "minecraft", "roblox",
            "xbox", "game", "games", "gog", "battle.net", "ubisoft", "ea app", "origin", "fivem",
            "genshin", "fortnite", "rockstar", "oyun", "solitaire", "faceit", "curseforge",
            "prism launcher", "tlauncher", "lunar client", "badlion",
        ],
    ),
    (
        SOCIAL,
        &[
            "discord", "whatsapp", "telegram", "instagram", "messenger", "facebook", "twitter",
            "x", "signal", "skype", "teams", "slack", "zoom", "snapchat", "tiktok", "reddit",
            "phone link", "telefon bağlantısı", "guilded", "teamspeak",
        ],
    ),
    (
        CREATIVITY,
        &[
            "photoshop", "illustrator", "premiere", "after effects", "lightroom", "blender",
            "figma", "canva", "paint", "gimp", "krita", "inkscape", "davinci", "capcut", "obs",
            "audacity", "fl studio", "ableton", "clipchamp", "photos", "fotoğraflar", "affinity",
            "wallpaper engine", "aseprite", "medal",
        ],
    ),
    (
        ENTERTAINMENT,
        &[
            "spotify", "youtube", "netflix", "vlc", "prime video", "disney", "twitch", "music",
            "media player", "medya oynatıcı", "deezer", "plex", "stremio", "movies", "filmler",
            "itunes", "müzik", "muzik", "mpv", "kick",
        ],
    ),
    (
        PRODUCTIVITY,
        &[
            "word", "excel", "powerpoint", "outlook", "onenote", "office", "notion", "obsidian",
            "todo", "to do", "calendar", "takvim", "mail", "posta", "acrobat", "pdf", "drive",
            "onedrive", "dropbox", "evernote", "trello", "libreoffice", "chrome", "edge", "firefox",
            "brave", "opera", "notepad", "not defteri", "sticky notes", "yapışkan notlar",
            "copilot", "chatgpt",
        ],
    ),
    (
        UTILITIES,
        &[
            "settings", "ayarlar", "calculator", "hesap makinesi", "clock", "saat", "explorer",
            "gezgini", "snipping", "ekran alıntısı", "store", "winrar", "7-zip", "camera",
            "kamera", "maps", "weather", "hava durumu", "task manager", "görev yöneticisi",
            "nvidia", "amd", "logitech", "razer", "security", "güvenliği", "recorder", "kaydedici",
            "everything", "camdok", "anydesk", "teamviewer", "vpn", "antivirus", "malwarebytes",
            "quick assist", "hızlı yardım", "magnifier", "büyüteç", "narrator",
        ],
    ),
];

pub fn of(app: &Entry) -> Option<usize> {
    let target = app.target.to_lowercase();
    if target.contains("steam://") || target.contains("steamapps") {
        return Some(GAMES);
    }
    let file = target.rsplit('\\').next().unwrap_or_default();
    let name = app.name.to_lowercase();
    let whole = |text: &str, word: &str| {
        text.match_indices(word).any(|(at, _)| {
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            edge(text[..at].chars().next_back()) && edge(text[at + word.len()..].chars().next())
        })
    };
    WORDS
        .iter()
        .find(|(_, words)| words.iter().any(|word| whole(&name, word)))
        .or_else(|| {
            // Ids are full of short codes, which mean nothing.
            WORDS.iter().find(|(_, words)| {
                words
                    .iter()
                    .any(|word| word.len() > 3 && whole(file, word))
            })
        })
        .map(|&(kind, _)| kind)
        .or_else(|| is_tool(&app.target).then_some(UTILITIES))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::Kind;

    #[test]
    fn known_apps_fall_where_people_look_for_them() {
        let kind = |name: &str, id: &str| {
            of(&Entry::new(Kind::App, name, format!("shell:AppsFolder\\{id}")))
        };
        assert_eq!(kind("Discord", "com.squirrel.Discord.Discord"), Some(SOCIAL));
        assert_eq!(kind("Roblox Player", "x"), Some(GAMES));
        assert_eq!(kind("Roblox Studio", "x"), Some(DEVELOPER));
        assert_eq!(kind("Portal", "steam://rungameid/400"), Some(GAMES));
        assert_eq!(kind("Digital Editions", "abc"), None, "no \"git\" in it");
        assert_eq!(kind("Müzik", "Microsoft.ZuneMusic!App"), Some(ENTERTAINMENT));
    }
}
