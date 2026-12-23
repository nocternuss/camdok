//! What is on screen behind the glass launcher, blurred once as it opens. The
//! blur Windows offers comes out black on some machines and cannot be told
//! from here; this one is the same everywhere. It is small, never leaves
//! memory and is dropped as the launcher closes.

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};

/// Screen pixels to each side of a kept one.
const SHRINK: usize = 8;
/// In kept pixels. Three passes of an average come close to a true blur.
const REACH: usize = 2;
const PASSES: usize = 3;

pub struct Behind {
    pub width: usize,
    pub height: usize,
    /// Rows of opaque blue, green, red and alpha.
    pub pixels: Vec<u8>,
}

impl Behind {
    /// `None` if Windows does not give the pixels, or there are too few.
    pub fn new(area: RECT) -> Option<Self> {
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let (wide, tall) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
        if wide < SHRINK || tall < SHRINK {
            return None;
        }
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
        // `bits` holds `wide * tall` 32-bit pixels while the bitmap lives.
        unsafe {
            let screen = GetDC(None);
            if screen.is_invalid() {
                return None;
            }
            let memory = CreateCompatibleDC(Some(screen));
            let mut bits = std::ptr::null_mut();
            let behind = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .ok()
                .and_then(|bitmap| {
                    let before = SelectObject(memory, bitmap.into());
                    let (x, y) = (area.left, area.top);
                    let copied =
                        BitBlt(memory, 0, 0, width, height, Some(screen), x, y, SRCCOPY).is_ok();
                    let behind = (copied && !bits.is_null()).then(|| {
                        let pixels = std::slice::from_raw_parts(bits.cast::<u8>(), wide * tall * 4);
                        Self::shrunk(pixels, wide, tall)
                    });
                    SelectObject(memory, before);
                    let _ = DeleteObject(bitmap.into());
                    behind
                });
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            behind
        }
    }

    fn shrunk(pixels: &[u8], wide: usize, tall: usize) -> Self {
        let (width, height) = (wide / SHRINK, tall / SHRINK);
        let mut small = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let mut sums = [0_u32; 3];
                for row in 0..SHRINK {
                    let from = ((y * SHRINK + row) * wide + x * SHRINK) * 4;
                    for pixel in pixels[from..from + SHRINK * 4].chunks_exact(4) {
                        for (sum, value) in sums.iter_mut().zip(pixel) {
                            *sum += u32::from(*value);
                        }
                    }
                }
                small.extend(sums.map(|sum| (sum / (SHRINK * SHRINK) as u32) as u8));
                small.push(255);
            }
        }
        for _ in 0..PASSES {
            small = averaged(&small, width, height, 1, width);
            small = averaged(&small, height, width, width, 1);
        }
        Self {
            width,
            height,
            pixels: small,
        }
    }
}

/// Each pixel averaged with those before and after it along a line of `len`,
/// `step` pixels apart; the lines are `apart` pixels from each other.
fn averaged(pixels: &[u8], len: usize, lines: usize, step: usize, apart: usize) -> Vec<u8> {
    let mut out = pixels.to_vec();
    for line in 0..lines {
        for at in 0..len {
            for channel in 0..3 {
                let sum: usize = (0..=2 * REACH)
                    .map(|near| (at + near).saturating_sub(REACH).min(len - 1))
                    .map(|near| pixels[(line * apart + near * step) * 4 + channel] as usize)
                    .sum();
                out[(line * apart + at * step) * 4 + channel] = (sum / (2 * REACH + 1)) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blur_keeps_plain_colours_and_softens_edges() {
        let (wide, tall) = (160, 80);
        let plain = [10, 200, 90, 0].repeat(wide * tall);
        let blurred = Behind::shrunk(&plain, wide, tall);
        assert_eq!((blurred.width, blurred.height), (20, 10));
        assert!(blurred.pixels.chunks_exact(4).all(|p| p == [10, 200, 90, 255]));

        let halves: Vec<u8> = (0..wide * tall)
            .flat_map(|i| [if i % wide < wide / 2 { 0 } else { 240 }; 4])
            .collect();
        let row = Behind::shrunk(&halves, wide, tall);
        let blue = |x: usize| row.pixels[(5 * 20 + x) * 4];
        assert_eq!((blue(0), blue(19)), (0, 240));
        assert!((1..20).all(|x| blue(x) >= blue(x - 1)));
        assert!(blue(9) > 40 && blue(10) < 200, "no hard edge left");
    }
}
