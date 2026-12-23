//! The colour of what is on screen, read from one row of pixels.

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};

/// The most frequent colour of the row of screen pixels starting at `x`, `y`.
/// `None` if Windows does not give the pixels (locked session, for one).
#[must_use]
pub fn row_color(x: i32, y: i32, width: i32) -> Option<[u8; 3]> {
    read(x, y, width, 1, dominant)
}

/// The column of a block of the screen with nothing drawn on it, counted from
/// `x`; of several, the one furthest right. The inner `None` means that every
/// column has something on it, the outer one is as in `row_color`. With it come
/// the rows, from `y`, where its colour changes.
#[must_use]
pub fn empty_column(x: i32, y: i32, width: i32, height: i32) -> Option<Option<(i32, Vec<i32>)>> {
    let wide = usize::try_from(width).ok()?;
    read(x, y, width, height, |pixels| {
        Some(plain_column(pixels, wide).map(|(column, rows)| {
            let rows = rows.into_iter().map(|row| row as i32).collect();
            (column as i32, rows)
        }))
    })
}

/// A title bar may end in a line and the page may start above the buttons'
/// lower edge, but an icon or a letter changes colour more often than that.
fn plain_column(pixels: &[u32], width: usize) -> Option<(usize, Vec<usize>)> {
    const CHANGES: usize = 3;
    let differs = |a: u32, b: u32| {
        let (a, b) = (a.to_le_bytes(), b.to_le_bytes());
        (0..3).any(|part| a[part].abs_diff(b[part]) > 12)
    };
    let changes = |column: usize| {
        let rows = pixels.len() / width;
        (1..rows)
            .filter(|row| {
                differs(
                    pixels[(row - 1) * width + column],
                    pixels[row * width + column],
                )
            })
            .collect::<Vec<_>>()
    };
    (0..width)
        .rev()
        .map(|column| (changes(column), column))
        .min_by_key(|(changes, _)| changes.len())
        .filter(|(changes, _)| changes.len() <= CHANGES)
        .map(|(changes, column)| (column, changes))
}

fn read<T>(
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    look: impl FnOnce(&[u32]) -> Option<T>,
) -> Option<T> {
    let wide = usize::try_from(width).ok().filter(|len| *len > 0)?;
    let len = wide * usize::try_from(height).ok().filter(|len| *len > 0)?;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: the first row is the top one.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: Every handle created here is released before returning, and
    // `bits` holds `len` 32-bit pixels while the bitmap lives.
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return None;
        }
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .ok()
            .and_then(|bitmap| {
                let previous = SelectObject(memory, bitmap.into());
                let copied = BitBlt(memory, 0, 0, width, height, Some(screen), x, y, SRCCOPY).is_ok();
                let color = (copied && !bits.is_null())
                    .then(|| look(std::slice::from_raw_parts(bits.cast::<u32>(), len)))
                    .flatten();
                SelectObject(memory, previous);
                let _ = DeleteObject(bitmap.into());
                color
            });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        color
    }
}

/// Whether dark content reads better than light content over `color`.
#[must_use]
pub fn is_light([r, g, b]: [u8; 3]) -> bool {
    299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) > 150_000
}

/// The average of the largest group of alike pixels (`0x00RRGGBB`): text and
/// icons on a title bar do not shift the colour of its background.
fn dominant(pixels: &[u32]) -> Option<[u8; 3]> {
    let mut groups = std::collections::HashMap::<u32, (u32, [u32; 3])>::new();
    for pixel in pixels {
        let [b, g, r, _] = pixel.to_le_bytes();
        let group = groups.entry(pixel & 0x00F0_F0F0).or_default();
        group.0 += 1;
        for (sum, value) in group.1.iter_mut().zip([r, g, b]) {
            *sum += u32::from(value);
        }
    }
    groups
        .into_iter()
        .max_by_key(|(key, (count, _))| (*count, *key))
        .map(|(_, (count, sums))| sums.map(|sum| (sum / count) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_background_wins_over_what_is_drawn_on_it() {
        let mut row = vec![0x0020_2124; 90];
        row.extend([0x00FF_FFFF; 10]);
        assert_eq!(dominant(&row), Some([0x20, 0x21, 0x24]));
        assert_eq!(dominant(&[]), None);
    }

    #[test]
    fn content_turns_dark_only_over_light_colours() {
        assert!(is_light([255, 255, 255]));
        assert!(!is_light([32, 33, 36]));
        assert!(!is_light([0, 90, 200]));
    }

    #[test]
    fn the_empty_column_is_beside_the_icons_not_on_them() {
        const WIDE: usize = 6;
        let mut pixels = vec![0x0020_2021; WIDE * 30];
        for row in 0..30 {
            for column in 0..WIDE {
                // A line under the bar, then the page.
                if row >= 26 {
                    pixels[row * WIDE + column] = if row == 26 { 0x0060_6060 } else { 0 };
                } else if column != 3 && row % 4 == 0 {
                    pixels[row * WIDE + column] = 0x00FF_FFFF;
                }
            }
        }
        assert_eq!(plain_column(&pixels, WIDE), Some((3, vec![26, 27])));
        assert_eq!(plain_column(&[0x0020_2021; 60], WIDE), Some((5, vec![])));
        let busy: Vec<u32> = (0..60).map(|at| if at / WIDE % 2 == 0 { 0 } else { 0xFFFFFF }).collect();
        assert_eq!(plain_column(&busy, WIDE), None);
    }
}
