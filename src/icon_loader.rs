use crate::desktop_items::RECYCLE_BIN_URI;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::{Interface, PCWSTR};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::UI::Shell::{
    ExtractIconExW, FOLDERID_RecycleBinFolder, IShellLinkW, SHGetFileInfoW,
    SHGetKnownFolderIDList, ShellLink, KF_FLAG_DEFAULT, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_LINKOVERLAY, SHGFI_PIDL, SLGP_RAWPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, HICON};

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

/// Applies a uniform monochrome/duotone tint to an icon while preserving alpha and internal contrast.
pub fn apply_color_scheme(src: &DecodedIcon, target_rgb: (u8, u8, u8)) -> DecodedIcon {
    let mut out = vec![0u8; src.bgra_premultiplied.len()];
    let (tr, tg, tb) = (target_rgb.0 as f32, target_rgb.1 as f32, target_rgb.2 as f32);

    for chunk in out.chunks_exact_mut(4).zip(src.bgra_premultiplied.chunks_exact(4)) {
        let (dst, src_px) = chunk;
        let a = src_px[3];
        if a == 0 {
            continue;
        }
        let af = a as f32 / 255.0;
        let b = (src_px[0] as f32 / af).min(255.0);
        let g = (src_px[1] as f32 / af).min(255.0);
        let r = (src_px[2] as f32 / af).min(255.0);
        let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;

        let (nr, ng, nb) = if lum <= 0.85 {
            let scale = 0.25 + 0.75 * (lum / 0.85);
            (tr * scale, tg * scale, tb * scale)
        } else {
            let hi = ((lum - 0.85) / 0.15) * 0.35;
            (
                tr + (255.0 - tr) * hi,
                tg + (255.0 - tg) * hi,
                tb + (255.0 - tb) * hi,
            )
        };

        // Re-premultiply by alpha for 32bppPBGRA
        dst[0] = (nb * af).round().clamp(0.0, 255.0) as u8;
        dst[1] = (ng * af).round().clamp(0.0, 255.0) as u8;
        dst[2] = (nr * af).round().clamp(0.0, 255.0) as u8;
        dst[3] = a;
    }

    DecodedIcon {
        width: src.width,
        height: src.height,
        bgra_premultiplied: out,
    }
}

pub struct IconCache {
    wic_factory: IWICImagingFactory,
    cache: HashMap<(PathBuf, Option<(u8, u8, u8)>), DecodedIcon>,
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

    pub fn get_or_load(
        &mut self,
        path: &Path,
        retro: bool,
        pixel_grid: u32,
        hide_shortcut_overlay: bool,
        color_scheme: Option<(u8, u8, u8)>,
    ) -> Option<&DecodedIcon> {
        let key = (path.to_path_buf(), color_scheme);
        if !self.cache.contains_key(&key) {
            if let Some(decoded) = self.load_icon_from_shell(path, hide_shortcut_overlay) {
                let styled = if retro {
                    apply_retro_style(&decoded, pixel_grid)
                } else {
                    decoded
                };
                let final_icon = match color_scheme {
                    Some(rgb) => apply_color_scheme(&styled, rgb),
                    None => styled,
                };
                self.cache.insert(key.clone(), final_icon);
            }
        }
        self.cache.get(&key)
    }

    pub fn clear(&mut self) {
        self.cache.clear();
    }

    fn load_icon_from_shell(&self, path: &Path, hide_shortcut_overlay: bool) -> Option<DecodedIcon> {
        if path == Path::new(RECYCLE_BIN_URI) {
            return self.load_recycle_bin_icon();
        }

        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();

        if hide_shortcut_overlay {
            if ext == "lnk" {
                if let Some(icon) = self.load_lnk_icon_without_overlay(path) {
                    return Some(icon);
                }
            } else if ext == "url" {
                if let Some(icon) = self.load_url_icon_without_overlay(path) {
                    return Some(icon);
                }
            }
        }

        let is_shortcut = ext == "lnk" || ext == "url";
        let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
        if !hide_shortcut_overlay && is_shortcut {
            flags |= SHGFI_LINKOVERLAY;
        }
        self.load_shgetfileinfo_icon(path, flags)
    }

    fn load_recycle_bin_icon(&self) -> Option<DecodedIcon> {
        unsafe {
            let pidl =
                SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT.0 as u32, None)
                    .ok()?;
            let mut shfi = SHFILEINFOW::default();
            let res = SHGetFileInfoW(
                PCWSTR(pidl as *const u16),
                Default::default(),
                Some(&mut shfi),
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
            );
            CoTaskMemFree(Some(pidl as *const _));

            if res == 0 || shfi.hIcon.is_invalid() {
                return None;
            }
            let hicon = shfi.hIcon;
            let result = self.hicon_to_bgra(hicon);
            let _ = DestroyIcon(hicon);
            result
        }
    }

    fn load_shgetfileinfo_icon(
        &self,
        path: &Path,
        flags: windows::Win32::UI::Shell::SHGFI_FLAGS,
    ) -> Option<DecodedIcon> {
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
                flags,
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

    fn extract_icon_from_file(&self, icon_path: &str, icon_index: i32) -> Option<DecodedIcon> {
        let expanded = expand_env_vars(icon_path.trim().trim_matches('"'));
        if expanded.is_empty() {
            return None;
        }
        let wide: Vec<u16> = expanded.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut large = HICON::default();
            let count = ExtractIconExW(PCWSTR(wide.as_ptr()), icon_index, Some(&mut large), None, 1);
            if count > 0 && !large.is_invalid() {
                let result = self.hicon_to_bgra(large);
                let _ = DestroyIcon(large);
                return result;
            }
        }
        self.load_shgetfileinfo_icon(Path::new(&expanded), SHGFI_ICON | SHGFI_LARGEICON)
    }

    fn load_lnk_icon_without_overlay(&self, path: &Path) -> Option<DecodedIcon> {
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let persist: IPersistFile = link.cast().ok()?;
            persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

            let mut icon_buf = [0u16; 1024];
            let mut icon_idx = 0i32;
            if link.GetIconLocation(&mut icon_buf, &mut icon_idx).is_ok() {
                let icon_path = utf16_buf_to_string(&icon_buf);
                if !icon_path.is_empty() {
                    if let Some(decoded) = self.extract_icon_from_file(&icon_path, icon_idx) {
                        return Some(decoded);
                    }
                }
            }

            let mut target_buf = [0u16; 1024];
            if link
                .GetPath(&mut target_buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .is_ok()
            {
                let target_path = utf16_buf_to_string(&target_buf);
                if !target_path.is_empty() {
                    let expanded = expand_env_vars(&target_path);
                    if let Some(decoded) =
                        self.load_shgetfileinfo_icon(Path::new(&expanded), SHGFI_ICON | SHGFI_LARGEICON)
                    {
                        return Some(decoded);
                    }
                }
            }
        }
        None
    }

    fn load_url_icon_without_overlay(&self, path: &Path) -> Option<DecodedIcon> {
        let content = fs::read_to_string(path).ok()?;
        let mut icon_file: Option<String> = None;
        let mut icon_index: i32 = 0;
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                if k.trim().eq_ignore_ascii_case("IconFile") {
                    icon_file = Some(v.trim().to_string());
                } else if k.trim().eq_ignore_ascii_case("IconIndex") {
                    icon_index = v.trim().parse::<i32>().unwrap_or(0);
                }
            }
        }
        let file = icon_file?;
        self.extract_icon_from_file(&file, icon_index)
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

fn utf16_buf_to_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn expand_env_vars(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if let Ok(val) = std::env::var(var_name) {
                out.push_str(&val);
            } else {
                out.push('%');
                out.push_str(var_name);
                out.push('%');
            }
            rest = &after[end + 1..];
        } else {
            out.push('%');
            rest = after;
            break;
        }
    }
    out.push_str(rest);
    out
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

    #[test]
    fn test_apply_color_scheme_tints_and_preserves_alpha() {
        let mut buf = vec![0u8; 2 * 2 * 4];
        // Pixel 0: transparent; Pixel 1: bright white opaque
        buf[4] = 255;
        buf[5] = 255;
        buf[6] = 255;
        buf[7] = 255;
        let src = DecodedIcon {
            width: 2,
            height: 2,
            bgra_premultiplied: buf,
        };
        let tinted = apply_color_scheme(&src, (0, 240, 255));
        assert_eq!(tinted.bgra_premultiplied[3], 0);
        assert_eq!(tinted.bgra_premultiplied[7], 255);
        // Cyan tint: blue and green high, red lower than blue/green
        assert!(tinted.bgra_premultiplied[4] > tinted.bgra_premultiplied[6]);
        assert!(tinted.bgra_premultiplied[5] > tinted.bgra_premultiplied[6]);
    }
}
