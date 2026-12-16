use crate::config::{save_config, AppConfig, FenceConfig};
use crate::context_menu::{show_custom_menu, MenuEntry};
use crate::desktop_focus::find_desktop_handles;
use crate::desktop_items::{assign_fence, DesktopItem, RECYCLE_BIN_URI};
use crate::icon_loader::IconCache;
use crate::renderer::{D2DRenderer, FenceRenderTarget, GRID_PADDING};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient, ValidateRect};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DELETE,
};
use windows::Win32::UI::Shell::{
    SHEmptyRecycleBinW, SHFileOperationW, ShellExecuteW, FOF_ALLOWUNDO, FO_DELETE, SHFILEOPSTRUCTW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, GetWindowRect,
    LoadCursorW, PostMessageW, RegisterClassW,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, GWLP_HWNDPARENT, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
    HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND_BOTTOM, IDC_ARROW,
    LWA_ALPHA, MA_ACTIVATE, MA_NOACTIVATE, SC_MINIMIZE,
    SIZE_MINIMIZED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WINDOWPOS,
    WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SIZE,
    WM_SYSCOMMAND,
    WM_WINDOWPOSCHANGING, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP,
};

const FENCE_CLASS_NAME: PCWSTR = w!("RetroDesktopFenceClass");
const RESIZE_MARGIN: i32 = 6;
const WM_MOUSELEAVE: u32 = 0x02A3;

pub static FENCES_VISIBLE: AtomicBool = AtomicBool::new(true);

const CMD_OPEN: usize = 1001;
const CMD_OPEN_LOC: usize = 1002;
const CMD_REFRESH: usize = 1003;
const CMD_EMPTY_RECYCLE_BIN: usize = 1004;
const CMD_DELETE_SHORTCUT: usize = 1005;
const CMD_CAT_COLOR_GLOBAL: usize = 1010;
const CMD_CAT_COLOR_OFF: usize = 1011;
const CMD_CAT_COLOR_CYAN: usize = 1012;
const CMD_CAT_COLOR_MAGENTA: usize = 1013;
const CMD_CAT_COLOR_MINT: usize = 1014;
const CMD_CAT_COLOR_AMBER: usize = 1015;
const CMD_CAT_COLOR_WHITE: usize = 1016;
const CMD_MOVE_BASE: usize = 2000;

pub struct FenceWindowState {
    pub hwnd: HWND,
    pub fence_id: String,
    pub rt: FenceRenderTarget,
    pub hovered_idx: Option<usize>,
    pub selected_idx: Option<usize>,
    pub scroll_y: i32,
    pub tracking_mouse: bool,
}

pub struct AppRuntime {
    pub config: AppConfig,
    pub items: Vec<DesktopItem>,
    pub renderer: D2DRenderer,
    pub icon_cache: IconCache,
    pub fences: HashMap<isize, FenceWindowState>,
    pub visible: bool,
    pub controller_hwnd: HWND,
    pub msg_refresh: u32,
}

thread_local! {
    pub static RUNTIME: RefCell<Option<AppRuntime>> = const { RefCell::new(None) };
}

pub fn register_fence_class() -> Result<(), windows::core::Error> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(fence_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: FENCE_CLASS_NAME,
            ..Default::default()
        };
        RegisterClassW(&wc);
        Ok(())
    }
}

pub fn create_fence_windows(runtime: &mut AppRuntime) {
    // Destroy old windows if reloading
    for (_, fw) in runtime.fences.drain() {
        unsafe {
            let _ = DestroyWindow(fw.hwnd);
        }
    }

    let hinstance = unsafe { GetModuleHandleW(None).unwrap_or_default() };
    let desktop_handles = find_desktop_handles();
    let owner_hwnd = desktop_handles.host_hwnd;

    for fence in &runtime.config.fences {
        let h = if fence.collapsed {
            runtime.config.theme.header_height
        } else {
            fence.height
        };
        let title_wide: Vec<u16> = fence
            .title
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                FENCE_CLASS_NAME,
                PCWSTR(title_wide.as_ptr()),
                WS_POPUP,
                fence.x,
                fence.y,
                fence.width,
                h,
                owner_hwnd,
                None,
                hinstance,
                None,
            ) else {
                continue;
            };

            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 235, LWA_ALPHA);

            if let Ok(rt) = runtime.renderer.create_fence_target(&runtime.config.theme) {
                runtime.fences.insert(
                    hwnd.0 as isize,
                    FenceWindowState {
                        hwnd,
                        fence_id: fence.id.clone(),
                        rt,
                        hovered_idx: None,
                        selected_idx: None,
                        scroll_y: 0,
                        tracking_mouse: false,
                    },
                );
            }
        }
    }
}

pub fn set_hwnds_visible(hwnds: &[HWND], visible: bool) {
    FENCES_VISIBLE.store(visible, Ordering::Relaxed);
    for &hwnd in hwnds {
        unsafe {
            if visible {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = InvalidateRect(hwnd, None, false);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

pub fn reattach_fences_to_desktop_host(hwnds: &[HWND]) {
    let host = find_desktop_handles().host_hwnd;
    if host.0.is_null() {
        return;
    }
    for &hwnd in hwnds {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, host.0 as isize);
            if FENCES_VISIBLE.load(Ordering::Relaxed) {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_BOTTOM,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
}

pub fn invalidate_all_fences(runtime: &AppRuntime) {
    for fw in runtime.fences.values() {
        unsafe {
            let _ = InvalidateRect(fw.hwnd, None, false);
        }
    }
}

pub fn clear_all_bitmaps(runtime: &mut AppRuntime) {
    for fw in runtime.fences.values_mut() {
        fw.rt.clear_bitmaps();
    }
}

fn items_for_fence<'a>(
    fence_id: &str,
    items: &'a [DesktopItem],
    config: &AppConfig,
) -> Vec<&'a DesktopItem> {
    items
        .iter()
        .filter(|item| assign_fence(item, config) == fence_id)
        .collect()
}

fn hit_test_item(
    rt: &AppRuntime,
    fence: &FenceConfig,
    width: i32,
    mx: i32,
    my: i32,
    scroll_y: i32,
    item_count: usize,
) -> Option<usize> {
    if fence.collapsed || my < rt.config.theme.header_height {
        return None;
    }
    let theme = &rt.config.theme;
    let cols = ((width - 2 * GRID_PADDING) / theme.cell_width).max(1);
    let rel_x = mx - GRID_PADDING;
    let rel_y = my - theme.header_height - GRID_PADDING + scroll_y;
    if rel_x < 0 || rel_y < 0 {
        return None;
    }
    let col = rel_x / theme.cell_width;
    let row = rel_y / theme.cell_height;
    if col >= cols {
        return None;
    }
    let idx = (row * cols + col) as usize;
    if idx < item_count {
        Some(idx)
    } else {
        None
    }
}

fn launch_item(hwnd: HWND, item: &DesktopItem) {
    let path_wide: Vec<u16> = item
        .full_path
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        ShellExecuteW(
            hwnd,
            w!("open"),
            PCWSTR(path_wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn open_item_location(hwnd: HWND, item: &DesktopItem) {
    let args = format!("/select,\"{}\"", item.full_path.to_string_lossy());
    let args_wide: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        ShellExecuteW(
            hwnd,
            w!("open"),
            w!("explorer.exe"),
            PCWSTR(args_wide.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
    }
}

fn delete_desktop_item(hwnd: HWND, item: &DesktopItem, ctrl_hwnd: HWND, msg_refresh: u32) {
    if item.full_path == Path::new(RECYCLE_BIN_URI) {
        return;
    }
    // Double-null-terminated path required by SHFILEOPSTRUCTW::pFrom
    let mut from_wide: Vec<u16> = item
        .full_path
        .to_string_lossy()
        .encode_utf16()
        .chain([0u16, 0u16])
        .collect();
    let mut op = SHFILEOPSTRUCTW {
        hwnd,
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from_wide.as_mut_ptr()),
        pTo: PCWSTR::null(),
        fFlags: FOF_ALLOWUNDO.0 as u16,
        ..Default::default()
    };
    unsafe {
        if SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() {
            let _ = PostMessageW(ctrl_hwnd, msg_refresh, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn fence_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => {
            let mouse_msg = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if mouse_msg == WM_RBUTTONDOWN {
                LRESULT(MA_NOACTIVATE as isize)
            } else {
                LRESULT(MA_ACTIVATE as isize)
            }
        }
        WM_SYSCOMMAND => {
            if (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_WINDOWPOSCHANGING => {
            let wp = &mut *(lparam.0 as *mut WINDOWPOS);
            wp.hwndInsertAfter = HWND_BOTTOM;
            if FENCES_VISIBLE.load(Ordering::Relaxed) && (wp.flags.0 & SWP_HIDEWINDOW.0) != 0 {
                wp.flags.0 &= !SWP_HIDEWINDOW.0;
            }
            LRESULT(0)
        }
        WM_PAINT => {
            RUNTIME.with(|cell| {
                let mut borrow = cell.borrow_mut();
                if let Some(rt) = borrow.as_mut() {
                    let key = hwnd.0 as isize;
                    if let Some(mut fw) = rt.fences.remove(&key) {
                        if let Some(fence_cfg) =
                            rt.config.fences.iter().find(|f| f.id == fw.fence_id)
                        {
                            let fence_items =
                                items_for_fence(&fw.fence_id, &rt.items, &rt.config);
                            rt.renderer.paint_fence(
                                hwnd,
                                &mut fw.rt,
                                fence_cfg,
                                &fence_items,
                                &rt.config.theme,
                                &mut rt.icon_cache,
                                fw.hovered_idx,
                                fw.selected_idx,
                                fw.scroll_y,
                            );
                        }
                        rt.fences.insert(key, fw);
                    }
                }
            });
            let _ = ValidateRect(hwnd, None);
            LRESULT(0)
        }
        WM_SIZE => {
            if wparam.0 == SIZE_MINIMIZED as usize {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                return LRESULT(0);
            }
            RUNTIME.with(|cell| {
                let mut borrow = cell.borrow_mut();
                if let Some(rt) = borrow.as_mut() {
                    let key = hwnd.0 as isize;
                    if let Some(mut fw) = rt.fences.remove(&key) {
                        rt.renderer.resize_target(&mut fw.rt, hwnd);
                        rt.fences.insert(key, fw);
                    }
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() {
                let left = x < wr.left + RESIZE_MARGIN;
                let right = x >= wr.right - RESIZE_MARGIN;
                let top = y < wr.top + RESIZE_MARGIN;
                let bottom = y >= wr.bottom - RESIZE_MARGIN;

                if top && left {
                    return LRESULT(HTTOPLEFT as isize);
                }
                if top && right {
                    return LRESULT(HTTOPRIGHT as isize);
                }
                if bottom && left {
                    return LRESULT(HTBOTTOMLEFT as isize);
                }
                if bottom && right {
                    return LRESULT(HTBOTTOMRIGHT as isize);
                }
                if left {
                    return LRESULT(HTLEFT as isize);
                }
                if right {
                    return LRESULT(HTRIGHT as isize);
                }
                if top {
                    return LRESULT(HTTOP as isize);
                }
                if bottom {
                    return LRESULT(HTBOTTOM as isize);
                }

                let mut pt = POINT { x, y };
                let _ = ScreenToClient(hwnd, &mut pt);
                let header_h = RUNTIME.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .map(|r| r.config.theme.header_height)
                        .unwrap_or(24)
                });
                let width = wr.right - wr.left;
                if pt.y < header_h {
                    if pt.x >= width - 36 {
                        return LRESULT(HTCLIENT as isize);
                    }
                    return LRESULT(HTCAPTION as isize);
                }
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_EXITSIZEMOVE => {
            let mut wr = RECT::default();
            if GetWindowRect(hwnd, &mut wr).is_ok() {
                RUNTIME.with(|cell| {
                    let mut borrow = cell.borrow_mut();
                    if let Some(rt) = borrow.as_mut() {
                        if let Some(fw) = rt.fences.get(&(hwnd.0 as isize)) {
                            if let Some(fcfg) =
                                rt.config.fences.iter_mut().find(|f| f.id == fw.fence_id)
                            {
                                fcfg.x = wr.left;
                                fcfg.y = wr.top;
                                fcfg.width = (wr.right - wr.left).max(140);
                                if !fcfg.collapsed {
                                    fcfg.height = (wr.bottom - wr.top).max(80);
                                }
                            }
                            let _ = save_config(&rt.config);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let mx = (lparam.0 & 0xFFFF) as i16 as i32;
            let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let width = cr.right - cr.left;

            let need_repaint = RUNTIME.with(|cell| {
                let mut borrow = cell.borrow_mut();
                let Some(rt) = borrow.as_mut() else {
                    return false;
                };
                let key = hwnd.0 as isize;
                let Some(fw) = rt.fences.get(&key) else {
                    return false;
                };
                if !fw.tracking_mouse {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                let fence_id = fw.fence_id.clone();
                let scroll_y = fw.scroll_y;
                let old_hover = fw.hovered_idx;
                let new_hover = rt
                    .config
                    .fences
                    .iter()
                    .find(|f| f.id == fence_id)
                    .and_then(|fcfg| {
                        let count = items_for_fence(&fence_id, &rt.items, &rt.config).len();
                        hit_test_item(rt, fcfg, width, mx, my, scroll_y, count)
                    });
                if let Some(fw_mut) = rt.fences.get_mut(&key) {
                    fw_mut.tracking_mouse = true;
                    fw_mut.hovered_idx = new_hover;
                }
                old_hover != new_hover
            });
            if need_repaint {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            RUNTIME.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    if let Some(fw) = rt.fences.get_mut(&(hwnd.0 as isize)) {
                        fw.tracking_mouse = false;
                        fw.hovered_idx = None;
                    }
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let width = cr.right - cr.left;
            let height = cr.bottom - cr.top;

            RUNTIME.with(|cell| {
                let mut borrow = cell.borrow_mut();
                let Some(rt) = borrow.as_mut() else {
                    return;
                };
                let key = hwnd.0 as isize;
                let Some(fw) = rt.fences.get(&key) else {
                    return;
                };
                let fence_id = fw.fence_id.clone();
                let count = items_for_fence(&fence_id, &rt.items, &rt.config).len() as i32;
                let cols = ((width - 2 * GRID_PADDING) / rt.config.theme.cell_width).max(1);
                let rows = (count + cols - 1) / cols;
                let content_h = rows * rt.config.theme.cell_height + GRID_PADDING * 2;
                let visible_h = (height - rt.config.theme.header_height).max(0);
                let max_scroll = (content_h - visible_h).max(0);

                if let Some(fw_mut) = rt.fences.get_mut(&key) {
                    let step = if delta > 0 { -36 } else { 36 };
                    fw_mut.scroll_y = (fw_mut.scroll_y + step).clamp(0, max_scroll);
                }
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mx = (lparam.0 & 0xFFFF) as i16 as i32;
            let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let width = cr.right - cr.left;

            let mut toggled_collapse: Option<(i32, i32)> = None;
            RUNTIME.with(|cell| {
                let mut borrow = cell.borrow_mut();
                let Some(rt) = borrow.as_mut() else {
                    return;
                };
                let key = hwnd.0 as isize;
                let Some(fw) = rt.fences.get(&key) else {
                    return;
                };
                let fence_id = fw.fence_id.clone();
                let scroll_y = fw.scroll_y;

                if my < rt.config.theme.header_height && mx >= width - 36 {
                    let header_h = rt.config.theme.header_height;
                    if let Some(fcfg) =
                        rt.config.fences.iter_mut().find(|f| f.id == fence_id)
                    {
                        fcfg.collapsed = !fcfg.collapsed;
                        let new_h = if fcfg.collapsed {
                            header_h
                        } else {
                            fcfg.height
                        };
                        toggled_collapse = Some((fcfg.width, new_h));
                    }
                    let _ = save_config(&rt.config);
                } else if let Some(fcfg) =
                    rt.config.fences.iter().find(|f| f.id == fence_id)
                {
                    let count = items_for_fence(&fence_id, &rt.items, &rt.config).len();
                    let hit = hit_test_item(rt, fcfg, width, mx, my, scroll_y, count);
                    if let Some(fw_mut) = rt.fences.get_mut(&key) {
                        fw_mut.selected_idx = hit;
                    }
                }
            });

            if let Some((w, h)) = toggled_collapse {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    w,
                    h,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            let _ = SetFocus(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_DELETE.0 as usize {
                let target: Option<(DesktopItem, HWND, u32)> = RUNTIME.with(|cell| {
                    let borrow = cell.borrow();
                    let rt = borrow.as_ref()?;
                    let fw = rt.fences.get(&(hwnd.0 as isize))?;
                    let idx = fw.selected_idx?;
                    let fence_items = items_for_fence(&fw.fence_id, &rt.items, &rt.config);
                    let item = (*fence_items.get(idx)?).clone();
                    Some((item, rt.controller_hwnd, rt.msg_refresh))
                });
                if let Some((item, ctrl_hwnd, msg_refresh)) = target {
                    delete_desktop_item(hwnd, &item, ctrl_hwnd, msg_refresh);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let mx = (lparam.0 & 0xFFFF) as i16 as i32;
            let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let width = cr.right - cr.left;

            let item_to_launch: Option<DesktopItem> = RUNTIME.with(|cell| {
                let borrow = cell.borrow();
                let rt = borrow.as_ref()?;
                let fw = rt.fences.get(&(hwnd.0 as isize))?;
                let fcfg = rt.config.fences.iter().find(|f| f.id == fw.fence_id)?;
                let fence_items = items_for_fence(&fw.fence_id, &rt.items, &rt.config);
                let idx = hit_test_item(rt, fcfg, width, mx, my, fw.scroll_y, fence_items.len())?;
                Some(fence_items[idx].clone())
            });

            if let Some(item) = item_to_launch {
                launch_item(hwnd, &item);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let mx = (lparam.0 & 0xFFFF) as i16 as i32;
            let my = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let width = cr.right - cr.left;

            let context_data: Option<(
                String,
                String,
                Option<String>,
                Option<DesktopItem>,
                Vec<(String, String)>,
                HWND,
                u32,
            )> = RUNTIME.with(|cell| {
                let borrow = cell.borrow();
                let rt = borrow.as_ref()?;
                let fw = rt.fences.get(&(hwnd.0 as isize))?;
                let fcfg = rt.config.fences.iter().find(|f| f.id == fw.fence_id)?;
                let fence_items = items_for_fence(&fw.fence_id, &rt.items, &rt.config);
                let clicked_item =
                    hit_test_item(rt, fcfg, width, mx, my, fw.scroll_y, fence_items.len())
                        .map(|idx| fence_items[idx].clone());
                let groups: Vec<(String, String)> = rt
                    .config
                    .fences
                    .iter()
                    .map(|f| (f.id.clone(), f.title.clone()))
                    .collect();
                Some((
                    fcfg.id.clone(),
                    fcfg.title.clone(),
                    fcfg.icon_color_scheme.clone(),
                    clicked_item,
                    groups,
                    rt.controller_hwnd,
                    rt.msg_refresh,
                ))
            });

            if let Some((fence_id, fence_title, cat_color, item_opt, groups, ctrl_hwnd, msg_refresh)) =
                context_data
            {
                let mut entries: Vec<MenuEntry> = Vec::new();
                if let Some(ref item) = item_opt {
                    let is_recycle = item.full_path == Path::new(RECYCLE_BIN_URI);
                    entries.push(MenuEntry::Header(item.display_name.clone()));
                    entries.push(MenuEntry::Item {
                        id: CMD_OPEN,
                        label: "Open".to_string(),
                        checked: false,
                        danger: false,
                        children: Vec::new(),
                    });
                    if is_recycle {
                        entries.push(MenuEntry::Item {
                            id: CMD_EMPTY_RECYCLE_BIN,
                            label: "Empty Recycle Bin".to_string(),
                            checked: false,
                            danger: true,
                            children: Vec::new(),
                        });
                    } else {
                        entries.push(MenuEntry::Item {
                            id: CMD_OPEN_LOC,
                            label: "Open File Location".to_string(),
                            checked: false,
                            danger: false,
                            children: Vec::new(),
                        });
                        entries.push(MenuEntry::Item {
                            id: CMD_DELETE_SHORTCUT,
                            label: "Delete Shortcut (Del)".to_string(),
                            checked: false,
                            danger: true,
                            children: Vec::new(),
                        });
                    }
                    let move_children: Vec<MenuEntry> = groups
                        .iter()
                        .enumerate()
                        .map(|(i, (_gid, gtitle))| MenuEntry::Item {
                            id: CMD_MOVE_BASE + i,
                            label: gtitle.clone(),
                            checked: false,
                            danger: false,
                            children: Vec::new(),
                        })
                        .collect();
                    entries.push(MenuEntry::Item {
                        id: 0,
                        label: "Move to Group".to_string(),
                        checked: false,
                        danger: false,
                        children: move_children,
                    });
                    entries.push(MenuEntry::Separator);
                } else {
                    entries.push(MenuEntry::Header(fence_title));
                }

                let cur = cat_color.as_deref().unwrap_or("").trim();
                let color_children = vec![
                    MenuEntry::Item {
                        id: CMD_CAT_COLOR_GLOBAL,
                        label: "Follow Global".to_string(),
                        checked: cur.is_empty(),
                        danger: false,
                        children: Vec::new(),
                    },
                    MenuEntry::Item {
                        id: CMD_CAT_COLOR_OFF,
                        label: "Default (Off)".to_string(),
                        checked: cur.eq_ignore_ascii_case("off")
                            || cur.eq_ignore_ascii_case("default")
                            || cur.eq_ignore_ascii_case("none"),
                        danger: false,
                        children: Vec::new(),
                    },
                    MenuEntry::Item {
                        id: CMD_CAT_COLOR_CYAN,
                        label: "Neon Cyan (#00F0FF)".to_string(),
                        checked: cur.eq_ignore_ascii_case("#00F0FF"),
                        danger: false,
                        children: Vec::new(),
                    },
                    MenuEntry::Item {
                        id: CMD_CAT_COLOR_MAGENTA,
                        label: "Neon Magenta (#FF00FF)".to_string(),
                        checked: cur.eq_ignore_ascii_case("#FF00FF"),
                        danger: false,
                        children: Vec::new(),
                    },
                    MenuEntry::Item {
                        id: CMD_CAT_COLOR_MINT,
                        label: "Cyber Mint (#34D399)".to_string(),
                        checked: cur.eq_ignore_ascii_case("#34D399"),
                        danger: false,
                        children: Vec::new(),
                    },
                    MenuEntry::Item {
                        id: CMD_CAT_COLOR_AMBER,
                        label: "Retro Amber (#FB923C)".to_string(),
                        checked: cur.eq_ignore_ascii_case("#FB923C"),
                        danger: false,
                        children: Vec::new(),
                    },
                    MenuEntry::Item {
                        id: CMD_CAT_COLOR_WHITE,
                        label: "Monochrome White (#FFFFFF)".to_string(),
                        checked: cur.eq_ignore_ascii_case("#FFFFFF"),
                        danger: false,
                        children: Vec::new(),
                    },
                ];
                entries.push(MenuEntry::Item {
                    id: 0,
                    label: "Category Icon Color".to_string(),
                    checked: false,
                    danger: false,
                    children: color_children,
                });
                entries.push(MenuEntry::Item {
                    id: CMD_REFRESH,
                    label: "Refresh Desktop".to_string(),
                    checked: false,
                    danger: false,
                    children: Vec::new(),
                });

                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let menu_ctx = RUNTIME.with(|cell| {
                    let borrow = cell.borrow();
                    let rt = borrow.as_ref()?;
                    Some((rt.renderer.clone(), rt.config.theme.clone()))
                });
                let selected_cmd = menu_ctx.and_then(|(renderer, theme)| {
                    show_custom_menu(ctrl_hwnd, &renderer, &theme, pt, entries)
                });

                if let Some(cmd_id) = selected_cmd {
                    if cmd_id == CMD_OPEN {
                        if let Some(item) = item_opt {
                            launch_item(hwnd, &item);
                        }
                    } else if cmd_id == CMD_OPEN_LOC {
                        if let Some(item) = item_opt {
                            open_item_location(hwnd, &item);
                        }
                    } else if cmd_id == CMD_DELETE_SHORTCUT {
                        if let Some(item) = item_opt {
                            delete_desktop_item(hwnd, &item, ctrl_hwnd, msg_refresh);
                        }
                    } else if cmd_id == CMD_EMPTY_RECYCLE_BIN {
                        let _ = SHEmptyRecycleBinW(hwnd, None, 0);
                        RUNTIME.with(|cell| {
                            if let Some(rt) = cell.borrow_mut().as_mut() {
                                rt.icon_cache.clear();
                                clear_all_bitmaps(rt);
                                invalidate_all_fences(rt);
                            }
                        });
                    } else if cmd_id == CMD_REFRESH {
                        let _ = PostMessageW(ctrl_hwnd, msg_refresh, WPARAM(0), LPARAM(0));
                    } else if (CMD_CAT_COLOR_GLOBAL..=CMD_CAT_COLOR_WHITE).contains(&cmd_id) {
                        let next_cat_color = match cmd_id {
                            CMD_CAT_COLOR_GLOBAL => None,
                            CMD_CAT_COLOR_OFF => Some("off".to_string()),
                            CMD_CAT_COLOR_CYAN => Some("#00F0FF".to_string()),
                            CMD_CAT_COLOR_MAGENTA => Some("#FF00FF".to_string()),
                            CMD_CAT_COLOR_MINT => Some("#34D399".to_string()),
                            CMD_CAT_COLOR_AMBER => Some("#FB923C".to_string()),
                            CMD_CAT_COLOR_WHITE => Some("#FFFFFF".to_string()),
                            _ => None,
                        };
                        RUNTIME.with(|cell| {
                            if let Some(rt) = cell.borrow_mut().as_mut() {
                                if let Some(f) =
                                    rt.config.fences.iter_mut().find(|f| f.id == fence_id)
                                {
                                    f.icon_color_scheme = next_cat_color;
                                }
                                let _ = save_config(&rt.config);
                                rt.icon_cache.clear();
                                clear_all_bitmaps(rt);
                                invalidate_all_fences(rt);
                            }
                        });
                    } else if cmd_id >= CMD_MOVE_BASE && cmd_id < CMD_MOVE_BASE + groups.len() {
                        if let Some(item) = item_opt {
                            let target_id = groups[cmd_id - CMD_MOVE_BASE].0.clone();
                            RUNTIME.with(|cell| {
                                if let Some(rt) = cell.borrow_mut().as_mut() {
                                    rt.config.pinned_items.insert(
                                        item.file_name.to_ascii_lowercase(),
                                        target_id,
                                    );
                                    let _ = save_config(&rt.config);
                                    invalidate_all_fences(rt);
                                }
                            });
                        }
                    }
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
