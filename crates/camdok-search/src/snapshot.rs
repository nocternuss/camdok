//! The list of apps and Start's pins as they were last time. Windows takes a
//! moment to list them, and the launcher should not open empty meanwhile.

use std::path::PathBuf;

use crate::search::{Entry, Kind};

pub struct Snapshot {
    path: PathBuf,
    written: String,
}

impl Snapshot {
    pub fn load(path: PathBuf) -> (Self, Vec<Entry>, Option<Vec<String>>) {
        // Nothing saved yet, or unreadable: the apps just come a bit later.
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        let mut apps = Vec::new();
        let mut pins = Vec::new();
        for line in written.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["app", name, target] => apps.push(Entry::new(Kind::App, name, target)),
                ["pin", target] => pins.push(target.to_string()),
                _ => {}
            }
        }
        let pins = (!pins.is_empty()).then_some(pins);
        (Self { path, written }, apps, pins)
    }

    /// `true` if this is not what was saved already.
    pub fn save(&mut self, entries: &[Entry], pins: Option<&[String]>) -> bool {
        let plain = |text: &str| !text.contains(['\t', '\n', '\r']);
        let mut text = String::new();
        for app in entries.iter().filter(|entry| entry.kind == Kind::App) {
            if plain(&app.name) && plain(&app.target) {
                text.push_str(&format!("app\t{}\t{}\n", app.name, app.target));
            }
        }
        for pin in pins.unwrap_or_default().iter().filter(|pin| plain(pin)) {
            text.push_str(&format!("pin\t{pin}\n"));
        }
        if text == self.written {
            return false;
        }
        // Failing only makes the next opening slower.
        let _ = std::fs::write(&self.path, &text);
        self.written = text;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_saved_comes_back_and_is_written_once() {
        let path = std::env::temp_dir().join(format!("camdok-apps-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (mut saved, apps, pins) = Snapshot::load(path.clone());
        assert!(apps.is_empty() && pins.is_none());
        let apps = [Entry::new(Kind::App, "Not Defteri", "shell:AppsFolder\\n")];
        let pins = ["a".to_string()];
        assert!(saved.save(&apps, Some(&pins)));
        assert!(!saved.save(&apps, Some(&pins)));
        let (_, again, kept) = Snapshot::load(path.clone());
        assert_eq!(again[0].name, "Not Defteri");
        assert_eq!(kept.as_deref(), Some(&pins[..]));
        let _ = std::fs::remove_file(path);
    }
}
