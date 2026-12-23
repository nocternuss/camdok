//! The app's own title bar, drawn on over its buttons.
//!
//! DWM shows one empty column of the title bar, live, across the whole width of
//! the buttons. So the colour is never ours to guess: a theme, a fade or a
//! gradient shows here in the same frame as in the app.

use anyhow::{Result, ensure};
use windows::{
    Win32::{
        Foundation::{HWND, RECT},
        Graphics::Dwm::{
            DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION,
            DWM_TNP_RECTSOURCE, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
            DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
            DwmUpdateThumbnailProperties,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
            ShowWindow, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_POPUP,
        },
    },
    core::w,
};

/// Width of the column that is shown.
const COLUMN: i32 = 1;

/// Some rows of the plate, and how far right they go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub top: i32,
    pub bottom: i32,
    pub right: i32,
    /// The first of the title bar's rows shown there; it ends at `bottom` too.
    pub from: i32,
}

/// What the plate shows and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub window: isize,
    /// The plate on the screen.
    pub rect: RECT,
    /// The whole window with its unseen borders, and the part that shows.
    pub whole: RECT,
    pub visible: RECT,
    /// The empty column, on the screen.
    pub column: i32,
    pub bands: Vec<Band>,
}

pub struct Plate {
    hwnd: HWND,
    look: Option<Look>,
    live: Vec<isize>,
}

impl Plate {
    pub fn create() -> Result<Self> {
        // SAFETY: A popup of ours on the UI thread, destroyed in Drop.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("Camdok"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            hwnd,
            look: None,
            live: Vec::new(),
        })
    }

    /// Shows `look` right under the window `above`.
    pub fn show(&mut self, look: Look, above: HWND) -> Result<()> {
        if self.look.as_ref() != Some(&look) {
            // Set again only once it worked.
            let before = self.look.take();
            let same_window = before.is_some_and(|before| {
                before.window == look.window && before.bands.len() == look.bands.len()
            });
            if !same_window {
                self.release();
            }
            self.fill(&look)?;
        }
        let rect = look.rect;
        self.look = Some(look);
        // SAFETY: Both windows are ours.
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(above),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        self.look = None;
        self.release();
        // SAFETY: Our own window.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    pub fn shown(&self) -> bool {
        self.look.is_some()
    }

    fn fill(&mut self, look: &Look) -> Result<()> {
        let source = HWND(look.window as *mut _);
        while self.live.len() < look.bands.len() {
            // SAFETY: Released in `release`; a window just closed makes it fail.
            self.live
                .push(unsafe { DwmRegisterThumbnail(self.hwnd, source)? });
        }
        for (&live, band) in self.live.iter().zip(&look.bands) {
            // SAFETY: Registered above.
            let size = unsafe { DwmQueryThumbnailSourceSize(live)? };
            let origin = origin((size.cx, size.cy), look.whole, look.visible);
            ensure!(origin.is_some(), "tamaño inesperado de la miniatura");
            let (x, y) = origin.unwrap_or_default();
            let left = look.column - x;
            let top = look.rect.top - y;
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION
                    | DWM_TNP_RECTSOURCE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT {
                    left: 0,
                    top: band.top,
                    right: band.right,
                    bottom: band.bottom,
                },
                rcSource: RECT {
                    left,
                    top: top + band.from,
                    right: left + COLUMN,
                    bottom: top + band.bottom,
                },
                opacity: 255,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
            };
            // SAFETY: Registered above, and the properties are on the stack.
            unsafe { DwmUpdateThumbnailProperties(live, &properties)? };
        }
        Ok(())
    }

    fn release(&mut self) {
        for live in self.live.drain(..) {
            // SAFETY: Came from DwmRegisterThumbnail and is released once.
            unsafe {
                let _ = DwmUnregisterThumbnail(live);
            }
        }
    }
}

impl Drop for Plate {
    fn drop(&mut self) {
        self.release();
        // SAFETY: Our own window.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Where the thumbnail's first pixel is on the screen. DWM counts the unseen
/// borders of some windows and not of others; the size tells which.
fn origin(size: (i32, i32), whole: RECT, visible: RECT) -> Option<(i32, i32)> {
    [whole, visible]
        .into_iter()
        .find(|rect| (rect.right - rect.left, rect.bottom - rect.top) == size)
        .map(|rect| (rect.left, rect.top))
}

/// The rows of a plate of this size that keep clear of the window's border on
/// the right, `line` wide, and of a round corner of `radius`; 0 for a window
/// with square ones.
pub fn bands(width: i32, height: i32, line: i32, radius: i32) -> Vec<Band> {
    let inset = |row: i32| {
        if row >= radius {
            return line;
        }
        let (radius, up) = (radius as f32, (radius - row) as f32 - 0.5);
        let across = (radius * radius - up * up).max(0.0).sqrt();
        line + (radius - across).ceil() as i32
    };
    let mut bands: Vec<Band> = Vec::new();
    for row in 0..height {
        let right = width - inset(row);
        match bands.last_mut() {
            Some(last) if last.right == right => last.bottom = row + 1,
            _ => bands.push(Band {
                top: row,
                bottom: row + 1,
                right,
                from: row,
            }),
        }
    }
    bands
}

/// The rows of a plate over a maximized window, whose title bar changes colour
/// at `changes`. Its first rows are off the screen, and DWM leaves them out of
/// the thumbnail of plain windows, so each colour is taken from its last row.
pub fn full_bands(width: i32, height: i32, changes: &[i32]) -> Vec<Band> {
    let mut top = 0;
    changes
        .iter()
        .copied()
        .chain([height])
        .map(|bottom| Band {
            top: std::mem::replace(&mut top, bottom),
            bottom,
            right: width,
            from: bottom - 1,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_maximized_window_is_covered_to_the_last_pixel() {
        let band = |top, bottom| Band {
            top,
            bottom,
            right: 138,
            from: bottom - 1,
        };
        assert_eq!(full_bands(138, 30, &[]), [band(0, 30)]);
        assert_eq!(full_bands(138, 30, &[28]), [band(0, 28), band(28, 30)]);
    }

    #[test]
    fn a_round_corner_and_the_border_stay_the_windows_own() {
        let bands = bands(138, 30, 1, 8);
        assert!(bands[0].right < 134);
        assert_eq!(bands.last().map(|band| (band.right, band.bottom)), Some((137, 30)));
        // No row is left out and none goes further right than the one below.
        for pair in bands.windows(2) {
            assert_eq!(pair[0].bottom, pair[1].top);
            assert!(pair[0].right < pair[1].right);
        }
    }

    #[test]
    fn the_thumbnail_starts_where_its_size_says() {
        let rect = |left, top, right, bottom| RECT { left, top, right, bottom };
        let (whole, visible) = (rect(-8, -8, 1928, 1088), rect(0, 0, 1920, 1080));
        assert_eq!(origin((1936, 1096), whole, visible), Some((-8, -8)));
        assert_eq!(origin((1920, 1080), whole, visible), Some((0, 0)));
        assert_eq!(origin((700, 80), whole, visible), None);
    }
}
