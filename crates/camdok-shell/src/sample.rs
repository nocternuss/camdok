//! The colours of what is on screen, read from a few pixels.

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};

/// The most frequent colour of the row of screen pixels starting at `x`, `y`.
/// `None` if Windows does not give the pixels (locked session, for one).
#[must_use]
pub fn row_color(x: i32, y: i32, width: i32) -> Option<[u8; 3]> {
    read(x, y, width, 1, |pixels| dominant(pixels).map(|(color, _)| color))
}

/// The background of each row of a block of the screen, top to bottom, as if
/// nothing stood on it. `None` as in `row_color`.
#[must_use]
pub fn row_backgrounds(x: i32, y: i32, width: i32, height: i32) -> Option<Vec<[u8; 3]>> {
    read(x, y, width, height, |pixels| backgrounds(pixels, width as usize))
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

/// A row keeps a colour of its own where a line crosses it or where the bar has
/// ended, above or below. Between rows of the bar's colour, whatever is wider
/// than a line is an icon.
fn backgrounds(pixels: &[u32], width: usize) -> Option<Vec<[u8; 3]>> {
    const LINE: usize = 2;
    let (bar, _) = dominant(pixels)?;
    let alike = |a: [u8; 3], b: [u8; 3]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 12);
    let mut rows: Vec<[u8; 3]> = pixels
        .chunks_exact(width)
        .map(|row| match dominant(row) {
            Some((color, share)) if share >= 0.8 => color,
            _ => bar,
        })
        .collect();
    let mut from = 0;
    while from < rows.len() {
        let other = !alike(rows[from], bar);
        let run = rows[from..]
            .iter()
            .take_while(|row| !alike(**row, bar) == other)
            .count();
        let inside = from > 0 && from + run < rows.len();
        if other && inside && run > LINE {
            rows[from..from + run].fill(bar);
        }
        from += run;
    }
    Some(rows)
}

/// The average of the largest group of alike pixels (`0x00RRGGBB`) and its
/// share of them all: text and icons on a title bar do not shift the colour of
/// its background.
fn dominant(pixels: &[u32]) -> Option<([u8; 3], f32)> {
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
        .map(|(_, (count, sums))| {
            let share = count as f32 / pixels.len() as f32;
            (sums.map(|sum| (sum / count) as u8), share)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_background_wins_over_what_is_drawn_on_it() {
        let mut row = vec![0x0020_2124; 90];
        row.extend([0x00FF_FFFF; 10]);
        assert_eq!(dominant(&row).map(|(color, _)| color), Some([0x20, 0x21, 0x24]));
        assert_eq!(dominant(&[]).map(|(color, _)| color), None);
    }

    #[test]
    fn content_turns_dark_only_over_light_colours() {
        assert!(is_light([255, 255, 255]));
        assert!(!is_light([32, 33, 36]));
        assert!(!is_light([0, 90, 200]));
    }

    #[test]
    fn a_bar_goes_on_under_icons_but_ends_where_it_ends() {
        let (bar, line, page, icon) = (0x20_20_21, 0x60_60_60, 0xff_ff_ff, 0xc0_30_20);
        let mut pixels = Vec::new();
        for row in 0..30 {
            let color = match row {
                8..16 => icon,
                24 => line,
                25.. => page,
                _ => bar,
            };
            pixels.extend([color; 24]);
        }
        let rows = backgrounds(&pixels, 24).unwrap_or_default();
        assert_eq!(rows.len(), 30);
        assert!(rows[..24].iter().all(|row| *row == [0x20, 0x20, 0x21]));
        assert_eq!((rows[24], rows[29]), ([0x60; 3], [0xff; 3]));
    }
}
