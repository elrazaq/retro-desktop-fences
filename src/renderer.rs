use crate::config::{parse_hex_color, resolve_icon_color_scheme, FenceConfig, ThemeConfig};
use crate::desktop_items::DesktopItem;
use crate::icon_loader::IconCache;
use std::collections::HashMap;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

pub const GRID_PADDING: i32 = 10;

#[derive(Clone)]
pub struct D2DRenderer {
    d2d_factory: ID2D1Factory,
    dwrite_factory: IDWriteFactory,
}

pub struct FenceRenderTarget {
    target: Option<ID2D1HwndRenderTarget>,
    bitmaps: HashMap<PathBuf, ID2D1Bitmap>,
    header_format: IDWriteTextFormat,
    item_format: IDWriteTextFormat,
}

impl FenceRenderTarget {
    pub fn clear_bitmaps(&mut self) {
        self.bitmaps.clear();
    }
}

impl D2DRenderer {
    pub fn new() -> Result<Self, windows::core::Error> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                d2d_factory,
                dwrite_factory,
            })
        }
    }

    pub fn factories(&self) -> (&ID2D1Factory, &IDWriteFactory) {
        (&self.d2d_factory, &self.dwrite_factory)
    }

    pub fn create_fence_target(&self, theme: &ThemeConfig) -> Result<FenceRenderTarget, windows::core::Error> {
        let font_wide: Vec<u16> = theme
            .font_family
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let header_format = self.dwrite_factory.CreateTextFormat(
                PCWSTR(font_wide.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STRETCH_NORMAL,
                theme.header_font_size,
                w!("en-us"),
            )?;
            let _ = header_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            let _ = header_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);

            let item_format = self.dwrite_factory.CreateTextFormat(
                PCWSTR(font_wide.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STRETCH_NORMAL,
                theme.item_font_size,
                w!("en-us"),
            )?;
            let _ = item_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = item_format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let _ = item_format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);

            if let Ok(ellipsis) = self.dwrite_factory.CreateEllipsisTrimmingSign(&item_format) {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = item_format.SetTrimming(&trimming, &ellipsis);
            }

            Ok(FenceRenderTarget {
                target: None,
                bitmaps: HashMap::new(),
                header_format,
                item_format,
            })
        }
    }

    pub fn resize_target(&self, rt: &mut FenceRenderTarget, hwnd: HWND) {
        if let Some(target) = &rt.target {
            unsafe {
                let mut rect = RECT::default();
                if GetClientRect(hwnd, &mut rect).is_ok() {
                    let size = D2D_SIZE_U {
                        width: (rect.right - rect.left).max(1) as u32,
                        height: (rect.bottom - rect.top).max(1) as u32,
                    };
                    let _ = target.Resize(&size);
                }
            }
        }
    }

    pub fn paint_fence(
        &self,
        hwnd: HWND,
        rt: &mut FenceRenderTarget,
        fence: &FenceConfig,
        items: &[&DesktopItem],
        theme: &ThemeConfig,
        icon_cache: &mut IconCache,
        hovered_idx: Option<usize>,
        selected_idx: Option<usize>,
        scroll_y: i32,
    ) {
        unsafe {
            let mut rect = RECT::default();
            if GetClientRect(hwnd, &mut rect).is_err() {
                return;
            }
            let width = (rect.right - rect.left).max(1) as f32;
            let height = (rect.bottom - rect.top).max(1) as f32;

            if rt.target.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_IGNORE,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: Default::default(),
                };
                let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U {
                        width: width as u32,
                        height: height as u32,
                    },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                };
                match self.d2d_factory.CreateHwndRenderTarget(&props, &hwnd_props) {
                    Ok(t) => rt.target = Some(t),
                    Err(_) => return,
                }
            }

            let Some(target) = rt.target.as_ref() else {
                return;
            };

            let bg_color = parse_hex_color(&theme.background_color);
            let border_color = parse_hex_color(&theme.border_color);
            let header_bg_color = parse_hex_color(&theme.header_bg_color);
            let header_text_color = parse_hex_color(&theme.header_text_color);
            let item_text_color = parse_hex_color(&theme.item_text_color);
            let hover_color = parse_hex_color(&theme.hover_bg_color);
            let selection_color = parse_hex_color(&theme.selection_bg_color);

            target.BeginDraw();
            target.Clear(Some(&bg_color));

            // 1. Header Bar
            let header_h = theme.header_height as f32;
            if let Ok(header_brush) = target.CreateSolidColorBrush(&header_bg_color, None) {
                let header_rect = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: width,
                    bottom: header_h,
                };
                target.FillRectangle(&header_rect, &header_brush);
            }

            if let Ok(header_text_brush) = target.CreateSolidColorBrush(&header_text_color, None) {
                let title_str = format!("{} ({})", fence.title, items.len());
                let title_wide: Vec<u16> = title_str.encode_utf16().collect();
                let title_rect = D2D_RECT_F {
                    left: 8.0,
                    top: 0.0,
                    right: (width - 32.0).max(10.0),
                    bottom: header_h,
                };
                target.DrawText(
                    &title_wide,
                    &rt.header_format,
                    &title_rect,
                    &header_text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );

                // Collapse/Expand button [-]/[+]
                let toggle_str = if fence.collapsed { "[+]" } else { "[-]" };
                let toggle_wide: Vec<u16> = toggle_str.encode_utf16().collect();
                let _ = rt.header_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
                let toggle_rect = D2D_RECT_F {
                    left: (width - 36.0).max(0.0),
                    top: 0.0,
                    right: (width - 8.0).max(0.0),
                    bottom: header_h,
                };
                target.DrawText(
                    &toggle_wide,
                    &rt.header_format,
                    &toggle_rect,
                    &header_text_brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    Default::default(),
                );
                let _ = rt.header_format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
            }

            // 2. Grid Items
            if !fence.collapsed && height > header_h {
                let content_rect = D2D_RECT_F {
                    left: 1.0,
                    top: header_h,
                    right: (width - 1.0).max(1.0),
                    bottom: (height - 1.0).max(header_h),
                };
                target.PushAxisAlignedClip(
                    &content_rect,
                    windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_ALIASED,
                );

                let cols = ((width as i32 - 2 * GRID_PADDING) / theme.cell_width).max(1);
                let icon_sz = theme.icon_size as f32;

                let text_brush = target.CreateSolidColorBrush(&item_text_color, None).ok();
                let hover_brush = target.CreateSolidColorBrush(&hover_color, None).ok();
                let select_brush = target.CreateSolidColorBrush(&selection_color, None).ok();

                for (idx, item) in items.iter().enumerate() {
                    let col = (idx as i32) % cols;
                    let row = (idx as i32) / cols;
                    let cell_x = (GRID_PADDING + col * theme.cell_width) as f32;
                    let cell_y = (theme.header_height + GRID_PADDING + row * theme.cell_height - scroll_y) as f32;
                    let cell_w = theme.cell_width as f32;
                    let cell_h = theme.cell_height as f32;

                    if cell_y + cell_h < header_h || cell_y > height {
                        continue;
                    }

                    let cell_rect = D2D_RECT_F {
                        left: cell_x + 2.0,
                        top: cell_y + 2.0,
                        right: cell_x + cell_w - 2.0,
                        bottom: cell_y + cell_h - 2.0,
                    };

                    if selected_idx == Some(idx) {
                        if let Some(b) = &select_brush {
                            target.FillRectangle(&cell_rect, b);
                        }
                    } else if hovered_idx == Some(idx) {
                        if let Some(b) = &hover_brush {
                            target.FillRectangle(&cell_rect, b);
                        }
                    }

                    // Ensure ID2D1Bitmap exists for this item
                    if !rt.bitmaps.contains_key(&item.full_path) {
                        let color_scheme = resolve_icon_color_scheme(theme, fence);
                        if let Some(decoded) = icon_cache.get_or_load(
                            &item.full_path,
                            theme.retro_icons,
                            theme.retro_pixel_grid,
                            theme.hide_shortcut_overlay,
                            color_scheme,
                        ) {
                            let bmp_props = D2D1_BITMAP_PROPERTIES {
                                pixelFormat: D2D1_PIXEL_FORMAT {
                                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                    alphaMode: windows::Win32::Graphics::Direct2D::Common::D2D1_ALPHA_MODE_PREMULTIPLIED,
                                },
                                dpiX: 96.0,
                                dpiY: 96.0,
                            };
                            if let Ok(bmp) = target.CreateBitmap(
                                D2D_SIZE_U {
                                    width: decoded.width,
                                    height: decoded.height,
                                },
                                Some(decoded.bgra_premultiplied.as_ptr() as *const _),
                                decoded.width * 4,
                                &bmp_props,
                            ) {
                                rt.bitmaps.insert(item.full_path.clone(), bmp);
                            }
                        }
                    }

                    if let Some(bmp) = rt.bitmaps.get(&item.full_path) {
                        let icon_x = cell_x + (cell_w - icon_sz) * 0.5;
                        let icon_y = cell_y + 6.0;
                        let icon_rect = D2D_RECT_F {
                            left: icon_x,
                            top: icon_y,
                            right: icon_x + icon_sz,
                            bottom: icon_y + icon_sz,
                        };
                        let interp = if theme.retro_icons {
                            D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                        } else {
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                        };
                        target.DrawBitmap(
                            bmp,
                            Some(&icon_rect),
                            1.0,
                            interp,
                            None,
                        );
                    }

                    if let Some(tb) = &text_brush {
                        let label_wide: Vec<u16> = item.display_name.encode_utf16().collect();
                        let label_rect = D2D_RECT_F {
                            left: cell_x + 4.0,
                            top: cell_y + 8.0 + icon_sz,
                            right: cell_x + cell_w - 4.0,
                            bottom: cell_y + cell_h - 4.0,
                        };
                        target.DrawText(
                            &label_wide,
                            &rt.item_format,
                            &label_rect,
                            tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            Default::default(),
                        );
                    }
                }

                target.PopAxisAlignedClip();
            }

            // 3. Outer Retro Border
            if let Ok(border_brush) = target.CreateSolidColorBrush(&border_color, None) {
                let half = theme.border_width * 0.5;
                let border_rect = D2D_RECT_F {
                    left: half,
                    top: half,
                    right: (width - half).max(half),
                    bottom: (height - half).max(half),
                };
                target.DrawRectangle(&border_rect, &border_brush, theme.border_width, None);

                // Divider line under header
                if !fence.collapsed {
                    target.DrawLine(
                        windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: 0.0, y: header_h },
                        windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F { x: width, y: header_h },
                        &border_brush,
                        1.0,
                        None,
                    );
                }
            }

            if target.EndDraw(None, None).is_err() {
                rt.target = None;
                rt.bitmaps.clear();
            }
        }
    }
}
