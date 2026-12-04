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

    pub fn get_or_load(&mut self, path: &Path) -> Option<&DecodedIcon> {
        if !self.cache.contains_key(path) {
            if let Some(decoded) = self.load_icon_from_shell(path) {
                self.cache.insert(path.to_path_buf(), decoded);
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
