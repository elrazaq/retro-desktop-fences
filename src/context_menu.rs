use crate::config::{resolve_menu_colors, ResolvedMenuColors, ThemeConfig};
use crate::renderer::D2DRenderer;
use std::cell::RefCell;
use std::sync::Once;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Factory, ID2D1HwndRenderTarget, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextFormat, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, PtInRect, ScreenToClient, ValidateRect,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetCursorPos, GetMessageW, GetWindowRect, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW, MSG, SW_SHOW, SW_SHOWNOACTIVATE,
    WM_ACTIVATEAPP, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

const MENU_CLASS_NAME: PCWSTR = w!("RetroFencesContextMenuClass");
const MENU_WIDTH: i32 = 224;
const ROW_HEIGHT: i32 = 30;
const HEADER_HEIGHT: i32 = 24;
const SEP_HEIGHT: i32 = 9;
const PAD_Y: i32 = 6;
const PAD_X: f32 = 12.0;

static REGISTER_CLASS: Once = Once::new();

#[derive(Clone)]
pub enum MenuEntry {
    Header(String),
    Separator,
    Item {
        id: usize,
        label: String,
        checked: bool,
        danger: bool,
        children: Vec<MenuEntry>,
    },
}

struct PopupInstance {
    hwnd: HWND,
    entries: Vec<MenuEntry>,
    rects: Vec<(i32, i32)>,
    hovered: Option<usize>,
    target: Option<ID2D1HwndRenderTarget>,
}

struct MenuSession {
    colors: ResolvedMenuColors,
    text_format: IDWriteTextFormat,
    header_format: IDWriteTextFormat,
    d2d_factory: ID2D1Factory,
    main: PopupInstance,
    sub: Option<PopupInstance>,
    open_parent_idx: Option<usize>,
    result: Option<usize>,
    done: bool,
}

thread_local! {
    static ACTIVE_MENU: RefCell<Option<MenuSession>> = const { RefCell::new(None) };
}

fn ensure_menu_class() {
    REGISTER_CLASS.call_once(|| unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(menu_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: MENU_CLASS_NAME,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

fn compute_layout(entries: &[MenuEntry]) -> (Vec<(i32, i32)>, i32) {
    let mut y = PAD_Y;
    let mut rects = Vec::with_capacity(entries.len());
    for entry in entries {
        let h = match entry {
            MenuEntry::Header(_) => HEADER_HEIGHT,
            MenuEntry::Separator => SEP_HEIGHT,
            MenuEntry::Item { .. } => ROW_HEIGHT,
        };
        rects.push((y, y + h));
        y += h;
    }
    (rects, y + PAD_Y)
}

fn clamp_to_monitor(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut info).as_bool() {
            let wa = info.rcWork;
            let cx = if x + w > wa.right {
                (x - w).max(wa.left)
            } else {
                x.max(wa.left)
            };
            let cy = if y + h > wa.bottom {
                (wa.bottom - h).max(wa.top)
            } else {
                y.max(wa.top)
            };
            return (cx, cy);
        }
    }
    (x, y)
}

fn create_popup(
    owner_hwnd: HWND,
    entries: Vec<MenuEntry>,
    x: i32,
    y: i32,
    activate: bool,
) -> Option<PopupInstance> {
    let (rects, height) = compute_layout(&entries);
    let (px, py) = clamp_to_monitor(x, y, MENU_WIDTH, height);
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let ex_style = if activate {
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST
        } else {
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE
        };
        let hwnd = CreateWindowExW(
            ex_style,
            MENU_CLASS_NAME,
            w!(""),
            WS_POPUP,
            px,
            py,
            MENU_WIDTH,
            height,
            owner_hwnd,
            None,
            hinstance,
            None,
        )
        .ok()?;
        let _ = ShowWindow(hwnd, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
        if activate {
            let _ = SetForegroundWindow(hwnd);
        }
        Some(PopupInstance {
            hwnd,
            entries,
            rects,
            hovered: None,
            target: None,
        })
    }
}

fn hit_test(popup: &PopupInstance, my: i32) -> Option<usize> {
    for (idx, ((y0, y1), entry)) in popup.rects.iter().zip(popup.entries.iter()).enumerate() {
        if my >= *y0 && my < *y1 {
            if matches!(entry, MenuEntry::Item { .. }) {
                return Some(idx);
            }
            return None;
        }
    }
    None
}

fn paint_popup(
    popup: &mut PopupInstance,
    d2d: &ID2D1Factory,
    colors: &ResolvedMenuColors,
    text_fmt: &IDWriteTextFormat,
    header_fmt: &IDWriteTextFormat,
) {
    unsafe {
        let mut cr = RECT::default();
        if GetClientRect(popup.hwnd, &mut cr).is_err() {
            return;
        }
        let width = (cr.right - cr.left).max(1) as f32;
        let height = (cr.bottom - cr.top).max(1) as f32;

        if popup.target.is_none() {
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
                hwnd: popup.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: width as u32,
                    height: height as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            if let Ok(t) = d2d.CreateHwndRenderTarget(&props, &hwnd_props) {
                popup.target = Some(t);
            } else {
                return;
            }
        }

        let Some(target) = popup.target.as_ref() else {
            return;
        };

        target.BeginDraw();
        target.Clear(Some(&colors.bg));

        let text_brush = target.CreateSolidColorBrush(&colors.text, None).ok();
        let muted_brush = target.CreateSolidColorBrush(&colors.muted_text, None).ok();
        let hover_brush = target.CreateSolidColorBrush(&colors.hover, None).ok();
        let danger_brush = target.CreateSolidColorBrush(&colors.danger_hover, None).ok();
        let sep_brush = target.CreateSolidColorBrush(&colors.separator, None).ok();
        let border_brush = target.CreateSolidColorBrush(&colors.border, None).ok();

        for (idx, ((y0, y1), entry)) in popup.rects.iter().zip(popup.entries.iter()).enumerate() {
            let top = *y0 as f32;
            let bottom = *y1 as f32;
            match entry {
                MenuEntry::Header(title) => {
                    if let Some(mb) = &muted_brush {
                        let wide: Vec<u16> = title.to_ascii_uppercase().encode_utf16().collect();
                        let rect = D2D_RECT_F {
                            left: PAD_X,
                            top,
                            right: width - PAD_X,
                            bottom,
                        };
                        target.DrawText(
                            &wide,
                            header_fmt,
                            &rect,
                            mb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            Default::default(),
                        );
                    }
                }
                MenuEntry::Separator => {
                    if let Some(sb) = &sep_brush {
                        let mid = (top + bottom) * 0.5;
                        target.DrawLine(
                            D2D_POINT_2F { x: 8.0, y: mid },
                            D2D_POINT_2F {
                                x: width - 8.0,
                                y: mid,
                            },
                            sb,
                            1.0,
                            None,
                        );
                    }
                }
                MenuEntry::Item {
                    label,
                    checked,
                    danger,
                    children,
                    ..
                } => {
                    if popup.hovered == Some(idx) {
                        let b = if *danger {
                            danger_brush.as_ref().or(hover_brush.as_ref())
                        } else {
                            hover_brush.as_ref()
                        };
                        if let Some(hb) = b {
                            let hrect = D2D_RECT_F {
                                left: 4.0,
                                top: top + 1.0,
                                right: width - 4.0,
                                bottom: bottom - 1.0,
                            };
                            target.FillRectangle(&hrect, hb);
                        }
                    }

                    if let Some(tb) = &text_brush {
                        let prefix = if *checked { "✓ " } else { "  " };
                        let text = format!("{}{}", prefix, label);
                        let wide: Vec<u16> = text.encode_utf16().collect();
                        let rect = D2D_RECT_F {
                            left: PAD_X,
                            top,
                            right: width - (if children.is_empty() { PAD_X } else { 24.0 }),
                            bottom,
                        };
                        target.DrawText(
                            &wide,
                            text_fmt,
                            &rect,
                            tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            Default::default(),
                        );

                        if !children.is_empty() {
                            let arrow: Vec<u16> = "›".encode_utf16().collect();
                            let _ = text_fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
                            let arect = D2D_RECT_F {
                                left: width - 24.0,
                                top,
                                right: width - PAD_X,
                                bottom,
                            };
                            target.DrawText(
                                &arrow,
                                text_fmt,
                                &arect,
                                tb,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                Default::default(),
                            );
                            let _ = text_fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                        }
                    }
                }
            }
        }

        if let Some(bb) = &border_brush {
            let brect = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: width - 0.5,
                bottom: height - 0.5,
            };
            target.DrawRectangle(&brect, bb, 1.0, None);
        }

        if target.EndDraw(None, None).is_err() {
            popup.target = None;
        }
    }
}

unsafe extern "system" fn menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    if msg == WM_PAINT {
        ACTIVE_MENU.with(|cell| {
            if let Some(sess) = cell.borrow_mut().as_mut() {
                if sess.main.hwnd == hwnd {
                    paint_popup(
                        &mut sess.main,
                        &sess.d2d_factory,
                        &sess.colors,
                        &sess.text_format,
                        &sess.header_format,
                    );
                } else if let Some(sub) = sess.sub.as_mut() {
                    if sub.hwnd == hwnd {
                        paint_popup(
                            sub,
                            &sess.d2d_factory,
                            &sess.colors,
                            &sess.text_format,
                            &sess.header_format,
                        );
                    }
                }
            }
        });
        let _ = ValidateRect(hwnd, None);
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn show_custom_menu(
    owner_hwnd: HWND,
    renderer: &D2DRenderer,
    theme: &ThemeConfig,
    pt: POINT,
    entries: Vec<MenuEntry>,
) -> Option<usize> {
    // Prevent nested/stacked menus when right-clicking repeatedly
    let already_open = ACTIVE_MENU.with(|cell| cell.borrow().is_some());
    if already_open {
        return None;
    }

    ensure_menu_class();

    let (d2d_factory, dwrite_factory) = renderer.factories();
    let font_wide: Vec<u16> = theme
        .font_family
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let (text_format, header_format) = unsafe {
        let tf = dwrite_factory
            .CreateTextFormat(
                PCWSTR(font_wide.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STRETCH_NORMAL,
                12.0,
                w!("en-us"),
            )
            .ok()?;
        let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);

        let hf = dwrite_factory
            .CreateTextFormat(
                PCWSTR(font_wide.as_ptr()),
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                windows::Win32::Graphics::DirectWrite::DWRITE_FONT_STRETCH_NORMAL,
                10.0,
                w!("en-us"),
            )
            .ok()?;
        let _ = hf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = hf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = hf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        (tf, hf)
    };

    let main_popup = create_popup(owner_hwnd, entries, pt.x, pt.y, true)?;
    let colors = resolve_menu_colors(theme);

    ACTIVE_MENU.with(|cell| {
        *cell.borrow_mut() = Some(MenuSession {
            colors,
            text_format,
            header_format,
            d2d_factory: d2d_factory.clone(),
            main: main_popup,
            sub: None,
            open_parent_idx: None,
            result: None,
            done: false,
        });
    });

    unsafe {
        let mut msg = MSG::default();
        loop {
            let is_done =
                ACTIVE_MENU.with(|cell| cell.borrow().as_ref().map(|s| s.done).unwrap_or(true));
            if is_done {
                break;
            }
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            match msg.message {
                WM_MOUSEMOVE => {
                    let mut cur = POINT::default();
                    let _ = GetCursorPos(&mut cur);
                    ACTIVE_MENU.with(|cell| {
                        if let Some(sess) = cell.borrow_mut().as_mut() {
                            let mut main_rect = RECT::default();
                            let _ = GetWindowRect(sess.main.hwnd, &mut main_rect);
                            let in_main = PtInRect(&main_rect, cur).as_bool();

                            let in_sub = sess
                                .sub
                                .as_ref()
                                .map(|sub| {
                                    let mut r = RECT::default();
                                    let _ = GetWindowRect(sub.hwnd, &mut r);
                                    PtInRect(&r, cur).as_bool()
                                })
                                .unwrap_or(false);

                            if in_sub {
                                if let Some(sub) = sess.sub.as_mut() {
                                    let mut client_pt = cur;
                                    let _ = ScreenToClient(sub.hwnd, &mut client_pt);
                                    let next = hit_test(sub, client_pt.y);
                                    if sub.hovered != next {
                                        sub.hovered = next;
                                        let _ = InvalidateRect(sub.hwnd, None, false);
                                    }
                                }
                            } else if in_main {
                                let mut client_pt = cur;
                                let _ = ScreenToClient(sess.main.hwnd, &mut client_pt);
                                let next = hit_test(&sess.main, client_pt.y);
                                if sess.main.hovered != next {
                                    sess.main.hovered = next;
                                    let _ = InvalidateRect(sess.main.hwnd, None, false);
                                }
                                if let Some(idx) = next {
                                    let children = match &sess.main.entries[idx] {
                                        MenuEntry::Item { children, .. } => children.clone(),
                                        _ => Vec::new(),
                                    };
                                    if !children.is_empty() {
                                        if sess.open_parent_idx != Some(idx) {
                                            if let Some(old_sub) = sess.sub.take() {
                                                let _ = DestroyWindow(old_sub.hwnd);
                                            }
                                            let (y0, _) = sess.main.rects[idx];
                                            let sub_x = main_rect.right - 2;
                                            let sub_y = main_rect.top + y0 - PAD_Y;
                                            sess.sub =
                                                create_popup(owner_hwnd, children, sub_x, sub_y, false);
                                            sess.open_parent_idx = Some(idx);
                                        }
                                    } else if let Some(old_sub) = sess.sub.take() {
                                        let _ = DestroyWindow(old_sub.hwnd);
                                        sess.open_parent_idx = None;
                                    }
                                }
                            } else if let Some(sub) = sess.sub.as_mut() {
                                if sub.hovered.is_some() {
                                    sub.hovered = None;
                                    let _ = InvalidateRect(sub.hwnd, None, false);
                                }
                            }
                        }
                    });
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                    let mut cur = POINT::default();
                    let _ = GetCursorPos(&mut cur);
                    ACTIVE_MENU.with(|cell| {
                        if let Some(sess) = cell.borrow_mut().as_mut() {
                            let mut main_rect = RECT::default();
                            let _ = GetWindowRect(sess.main.hwnd, &mut main_rect);
                            if let Some(sub) = sess.sub.as_ref() {
                                let mut sub_rect = RECT::default();
                                let _ = GetWindowRect(sub.hwnd, &mut sub_rect);
                                if PtInRect(&sub_rect, cur).as_bool() {
                                    let mut cp = cur;
                                    let _ = ScreenToClient(sub.hwnd, &mut cp);
                                    if let Some(idx) = hit_test(sub, cp.y) {
                                        if let MenuEntry::Item { id, children, .. } =
                                            &sub.entries[idx]
                                        {
                                            if children.is_empty() {
                                                sess.result = Some(*id);
                                            }
                                        }
                                    }
                                    sess.done = true;
                                    return;
                                }
                            }
                            if PtInRect(&main_rect, cur).as_bool() {
                                let mut cp = cur;
                                let _ = ScreenToClient(sess.main.hwnd, &mut cp);
                                if let Some(idx) = hit_test(&sess.main, cp.y) {
                                    if let MenuEntry::Item { id, children, .. } =
                                        &sess.main.entries[idx]
                                    {
                                        if children.is_empty() {
                                            sess.result = Some(*id);
                                            sess.done = true;
                                        }
                                    }
                                } else {
                                    sess.done = true;
                                }
                                return;
                            }
                            sess.done = true;
                        }
                    });
                    continue;
                }
                WM_RBUTTONUP => {
                    // Swallow trailing right-button up so closing the menu never spawns another
                    continue;
                }
                WM_KEYDOWN if msg.wParam.0 == VK_ESCAPE.0 as usize => {
                    ACTIVE_MENU.with(|cell| {
                        if let Some(sess) = cell.borrow_mut().as_mut() {
                            sess.done = true;
                        }
                    });
                    continue;
                }
                WM_ACTIVATEAPP if msg.wParam.0 == 0 => {
                    ACTIVE_MENU.with(|cell| {
                        if let Some(sess) = cell.borrow_mut().as_mut() {
                            sess.done = true;
                        }
                    });
                }
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }

        ACTIVE_MENU.with(|cell| {
            if let Some(sess) = cell.borrow_mut().take() {
                if let Some(sub) = sess.sub {
                    let _ = DestroyWindow(sub.hwnd);
                }
                let _ = DestroyWindow(sess.main.hwnd);
                sess.result
            } else {
                None
            }
        })
    }
}
