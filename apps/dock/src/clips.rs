//! The last few texts copied, for the notch's clipboard tab.
//!
//! They stay in memory only and are gone once Camdok closes or the tab is
//! turned off. Whatever a password manager marks as private is never read.

use std::{cell::RefCell, sync::Arc};

use windows::{
    Win32::{
        Foundation::HWND,
        System::DataExchange::{
            AddClipboardFormatListener, IsClipboardFormatAvailable, RegisterClipboardFormatW,
            RemoveClipboardFormatListener,
        },
    },
    core::w,
};

/// As many as the tab has room for.
pub const KEPT: usize = 6;
/// Longer texts are not worth the memory.
const LONGEST: usize = 20_000;

thread_local! {
    static CLIPS: RefCell<Vec<Arc<str>>> = const { RefCell::new(Vec::new()) };
    static WATCHING: RefCell<bool> = const { RefCell::new(false) };
}

/// Starts or stops listening. Stopping forgets everything.
pub fn watch(window: HWND, on: bool) {
    if WATCHING.replace(on) == on {
        return;
    }
    // SAFETY: `window` is the dock's own window.
    let result = unsafe {
        if on {
            AddClipboardFormatListener(window)
        } else {
            clear();
            RemoveClipboardFormatListener(window)
        }
    };
    if let Err(error) = result {
        camdok_shell::log::line(&format!("pano: {error}"));
    }
}

/// Something was copied. True when the list changed.
pub fn changed(window: HWND) -> bool {
    if !WATCHING.with_borrow(|on| *on) || is_private() {
        return false;
    }
    camdok_search::clipboard_text(window)
        .is_some_and(|text| CLIPS.with_borrow_mut(|clips| add(clips, &text)))
}

#[must_use]
pub fn all() -> Vec<Arc<str>> {
    CLIPS.with_borrow(Clone::clone)
}

/// Puts entry `index` back on the clipboard.
pub fn copy(window: HWND, index: usize) {
    if let Some(text) = CLIPS.with_borrow(|clips| clips.get(index).cloned()) {
        camdok_search::set_clipboard(window, &text);
    }
}

pub fn clear() {
    CLIPS.take();
}

/// Newest first, no duplicates.
fn add(clips: &mut Vec<Arc<str>>, text: &str) -> bool {
    if text.trim().is_empty() || text.len() > LONGEST || clips.first().is_some_and(|c| **c == *text)
    {
        return false;
    }
    clips.retain(|clip| **clip != *text);
    clips.insert(0, text.into());
    clips.truncate(KEPT);
    true
}

/// Password managers and private browser windows mark what they copy.
fn is_private() -> bool {
    [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("Clipboard Viewer Ignore"),
    ]
    .into_iter()
    .any(|name| {
        // SAFETY: Registering a known name returns its id; both only read.
        unsafe {
            let format = RegisterClipboardFormatW(name);
            format != 0 && IsClipboardFormatAvailable(format).is_ok()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_newest_first_without_repeats_and_never_pile_up() {
        let mut clips = Vec::new();
        assert!(add(&mut clips, "one"));
        assert!(add(&mut clips, "two"));
        assert!(!add(&mut clips, "two"));
        assert!(add(&mut clips, "one"));
        assert_eq!(clips.len(), 2);
        assert_eq!(&*clips[0], "one");
        assert!(!add(&mut clips, "  \n"));
        assert!(!add(&mut clips, &"x".repeat(LONGEST + 1)));
        for number in 0..20 {
            add(&mut clips, &number.to_string());
        }
        assert_eq!(clips.len(), KEPT);
        assert_eq!(&*clips[0], "19");
    }
}
