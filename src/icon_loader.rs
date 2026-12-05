use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;

#[derive(Clone)]
pub struct DecodedIcon {
    pub width: u32,
    pub height: u32,
    pub bgra_premultiplied: Vec<u8>,
}

/// 16-color cyberpunk/retro palette in (R, G, B)
const RETRO_PALETTE: [(u8, u8, u8); 16] = [
    (0x10, 0x06, 0x18), // void dark purple
    (0x2E, 0x10, 0x65), // deep indigo
    (0x5E, 0x00, 0x7A), // synth purple
    (0xA8, 0x55, 0xF7), // electric violet
    (0xFF, 0x00, 0xFF), // neon magenta
    (0xFF, 0x38, 0xB8), // hot pink
    (0xFF, 0x77, 0xC8), // pastel pink
    (0x00, 0xF0, 0xFF), // neon cyan
    (0x02, 0x84, 0xC7), // arcade blue
    (0x34, 0xD3, 0x99), // cyber mint
    (0xFA, 0xCC, 0x15), // retro yellow
    (0xFB, 0x92, 0x3C), // amber orange
    (0xEF, 0x44, 0x44), // arcade red
    (0x94, 0xA3, 0xB8), // cool slate
    (0xE2, 0xE8, 0xF0), // silver
    (0xFF, 0xFF, 0xFF), // crisp white
];

const BAYER_2X2: [[i16; 2]; 2] = [[-18, 6], [18, -6]];

fn nearest_retro_color(r: i16, g: i16, b: i16) -> (u8, u8, u8) {
    let mut best = RETRO_PALETTE[0];
    let mut best_dist = i32::MAX;
    for &(pr, pg, pb) in &RETRO_PALETTE {
        let dr = (r - pr as i16) as i32;
        let dg = (g - pg as i16) as i32;
        let db = (b - pb as i16) as i32;
        let dist = dr * dr * 2 + dg * dg * 3 + db * db;
        if dist < best_dist {
            best_dist = dist;
            best = (pr, pg, pb);
        }
    }
    best
}

pub fn apply_retro_style(src: &DecodedIcon, grid_size: u32) -> DecodedIcon {
    let grid = grid_size.clamp(8, 48);
    let mut out = vec![0u8; (grid * grid * 4) as usize];

    for gy in 0..grid {
        let y0 = (gy * src.height) / grid;
        let y1 = (((gy + 1) * src.height) / grid).max(y0 + 1).min(src.height);

        for gx in 0..grid {
            let x0 = (gx * src.width) / grid;
            let x1 = (((gx + 1) * src.width) / grid).max(x0 + 1).min(src.width);

            let mut sum_r = 0u32;
            let mut sum_g = 0u32;
            let mut sum_b = 0u32;
            let mut sum_a = 0u32;
            let mut count = 0u32;
            let mut opaque_count = 0u32;

            for sy in y0..y1 {
                for sx in x0..x1 {
                    let idx = ((sy * src.width + sx) * 4) as usize;
                    let b = src.bgra_premultiplied[idx] as u32;
                    let g = src.bgra_premultiplied[idx + 1] as u32;
                    let r = src.bgra_premultiplied[idx + 2] as u32;
                    let a = src.bgra_premultiplied[idx + 3] as u32;
                    sum_a += a;
                    count += 1;
                    if a >= 32 {
                        // Un-premultiply for accurate color averaging
                        sum_r += (r * 255 / a).min(255);
                        sum_g += (g * 255 / a).min(255);
                        sum_b += (b * 255 / a).min(255);
                        opaque_count += 1;
                    }
                }
            }

            let out_idx = ((gy * grid + gx) * 4) as usize;
            let avg_a = if count > 0 { sum_a / count } else { 0 };
            if avg_a < 96 || opaque_count == 0 {
                // Crisp alpha cutout
                out[out_idx] = 0;
                out[out_idx + 1] = 0;
                out[out_idx + 2] = 0;
                out[out_idx + 3] = 0;
            } else {
                let dither = BAYER_2X2[(gy & 1) as usize][(gx & 1) as usize];
                let r = ((sum_r / opaque_count) as i16 + dither).clamp(0, 255);
                let g = ((sum_g / opaque_count) as i16 + dither).clamp(0, 255);
                let b = ((sum_b / opaque_count) as i16 + dither).clamp(0, 255);
                let (pr, pg, pb) = nearest_retro_color(r, g, b);
                out[out_idx] = pb;
                out[out_idx + 1] = pg;
                out[out_idx + 2] = pr;
                out[out_idx + 3] = 255;
            }
        }
    }

    DecodedIcon {
        width: grid,
        height: grid,
        bgra_premultiplied: out,
    }
}

pub struct IconCache {
    wic_factory: IWICImagingFactory,
    cache: HashMap<PathBuf, DecodedIcon>,
}

impl IconCache {
    pub fn new() -> Result<Self, windows::core::Error> {
        unsafe {
            let wic_factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            Ok(Self {
                wic_factory,
                cache: HashMap::new(),
            })
        }
    }

    pub fn get_or_load(&mut self, path: &Path, retro: bool, pixel_grid: u32) -> Option<&DecodedIcon> {
        if !self.cache.contains_key(path) {
            if let Some(decoded) = self.load_icon_from_shell(path) {
                let final_icon = if retro {
                    apply_retro_style(&decoded, pixel_grid)
                } else {
                    decoded
                };
                self.cache.insert(path.to_path_buf(), final_icon);
            }
        }
        self.cache.get(path)
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }

    fn load_icon_from_shell(&self, path: &Path) -> Option<DecodedIcon> {
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut shfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR(wide.as_ptr()),
                Default::default(),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );

            if res == 0 || shfi.hIcon.is_invalid() {
                return None;
            }

            let hicon = shfi.hIcon;
            let result = self.hicon_to_bgra(hicon);
            let _ = DestroyIcon(hicon);
            result
        }
    }

    unsafe fn hicon_to_bgra(
        &self,
        hicon: windows::Win32::UI::WindowsAndMessaging::HICON,
    ) -> Option<DecodedIcon> {
        let wic_bmp = self.wic_factory.CreateBitmapFromHICON(hicon).ok()?;
        let mut w = 0u32;
        let mut h = 0u32;
        wic_bmp.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }

        let converter = self.wic_factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &wic_bmp,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = w * 4;
        let mut buf = vec![0u8; (stride * h) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut buf).ok()?;

        Some(DecodedIcon {
            width: w,
            height: h,
            bgra_premultiplied: buf,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_retro_style_dimensions_and_cutout() {
        // 32x32 icon with top-left transparent and bottom-right solid magenta-ish
        let mut buf = vec![0u8; 32 * 32 * 4];
        for y in 16..32 {
            for x in 16..32 {
                let idx = (y * 32 + x) * 4;
                buf[idx] = 240;     // B
                buf[idx + 1] = 10;  // G
                buf[idx + 2] = 250; // R
                buf[idx + 3] = 255; // A
            }
        }
        let src = DecodedIcon {
            width: 32,
            height: 32,
            bgra_premultiplied: buf,
        };
        let retro = apply_retro_style(&src, 16);
        assert_eq!(retro.width, 16);
        assert_eq!(retro.height, 16);
        // Top-left pixel should be transparent
        assert_eq!(retro.bgra_premultiplied[3], 0);
        // Bottom-right pixel should be opaque and quantized to neon magenta (255, 0, 255)
        let br = (15 * 16 + 15) * 4;
        assert_eq!(retro.bgra_premultiplied[br + 3], 255);
        assert_eq!(retro.bgra_premultiplied[br + 2], 255); // R
        assert_eq!(retro.bgra_premultiplied[br + 1], 0);   // G
        assert_eq!(retro.bgra_premultiplied[br], 255);     // B
    }
}
