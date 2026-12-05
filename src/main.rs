#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod desktop_focus;
mod desktop_items;
mod fence_window;
mod icon_loader;
mod renderer;
mod tray;

use crate::config::{config_path, load_or_create_default, save_config};
use crate::desktop_focus::set_native_desktop_icons_visible;
use crate::desktop_items::{scan_desktop_items, start_desktop_watchers};
use crate::fence_window::{
    clear_all_bitmaps, create_fence_windows, invalidate_all_fences, register_fence_class,
    set_hwnds_visible, AppRuntime, RUNTIME,
};
use crate::icon_loader::IconCache;
use crate::renderer::D2DRenderer;
use crate::tray::{
    add_tray_icon, remove_tray_icon, show_tray_menu, TRAY_CMD_EXIT, TRAY_CMD_OPEN_CONFIG,
    TRAY_CMD_RELOAD, TRAY_CMD_TOGGLE_NATIVE, TRAY_CMD_TOGGLE_PAUSE, TRAY_CMD_TOGGLE_RETRO,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostQuitMessage,
    RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, SW_SHOWNORMAL, WM_APP, WM_DESTROY,
    WM_RBUTTONUP, WNDCLASSW,
};

const WM_APP_ITEMS_UPDATED: u32 = WM_APP + 2;
const WM_APP_TRAY: u32 = WM_APP + 3;

static HIDDEN_BY_USER: AtomicBool = AtomicBool::new(false);
static NATIVE_VISIBLE: AtomicBool = AtomicBool::new(false);

fn apply_fence_visibility() {
    let should_show = !HIDDEN_BY_USER.load(Ordering::Relaxed);
    let hwnds: Vec<HWND> = RUNTIME.with(|cell| {
        if let Some(rt) = cell.borrow_mut().as_mut() {
            rt.visible = should_show;
            rt.fences.values().map(|f| f.hwnd).collect()
        } else {
            Vec::new()
        }
    });
    set_hwnds_visible(&hwnds, should_show);
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_ITEMS_UPDATED => {
            RUNTIME.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    rt.items = scan_desktop_items();
                    rt.icon_cache.clear();
                    clear_all_bitmaps(rt);
                    invalidate_all_fences(rt);
                }
            });
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP {
                let paused = HIDDEN_BY_USER.load(Ordering::Relaxed);
                let native_vis = NATIVE_VISIBLE.load(Ordering::Relaxed);
                let retro_icons = RUNTIME.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .map(|r| r.config.theme.retro_icons)
                        .unwrap_or(true)
                });
                let cmd = show_tray_menu(hwnd, paused, native_vis, retro_icons);
                match cmd {
                    TRAY_CMD_TOGGLE_PAUSE => {
                        HIDDEN_BY_USER.store(!paused, Ordering::Relaxed);
                        apply_fence_visibility();
                    }
                    TRAY_CMD_TOGGLE_RETRO => {
                        RUNTIME.with(|cell| {
                            if let Some(rt) = cell.borrow_mut().as_mut() {
                                rt.config.theme.retro_icons = !rt.config.theme.retro_icons;
                                let _ = save_config(&rt.config);
                                rt.icon_cache.clear();
                                clear_all_bitmaps(rt);
                                invalidate_all_fences(rt);
                            }
                        });
                    }
                    TRAY_CMD_TOGGLE_NATIVE => {
                        let next = !native_vis;
                        NATIVE_VISIBLE.store(next, Ordering::Relaxed);
                        set_native_desktop_icons_visible(next);
                    }
                    TRAY_CMD_OPEN_CONFIG => {
                        let path = config_path();
                        let wide: Vec<u16> = path
                            .to_string_lossy()
                            .encode_utf16()
                            .chain(std::iter::once(0))
                            .collect();
                        ShellExecuteW(
                            hwnd,
                            w!("open"),
                            PCWSTR(wide.as_ptr()),
                            None,
                            None,
                            SW_SHOWNORMAL,
                        );
                    }
                    TRAY_CMD_RELOAD => {
                        RUNTIME.with(|cell| {
                            if let Some(rt) = cell.borrow_mut().as_mut() {
                                rt.config = load_or_create_default();
                                rt.items = scan_desktop_items();
                                rt.icon_cache.clear();
                                create_fence_windows(rt);
                            }
                        });
                        apply_fence_visibility();
                    }
                    TRAY_CMD_EXIT => {
                        set_native_desktop_icons_visible(true);
                        remove_tray_icon(hwnd);
                        PostQuitMessage(0);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            set_native_desktop_icons_visible(true);
            remove_tray_icon(hwnd);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    // Always restore native desktop icons if anything panics
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        set_native_desktop_icons_visible(true);
        prev_hook(info);
    }));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let config = load_or_create_default();
    let items = scan_desktop_items();
    let renderer = D2DRenderer::new().expect("Failed to initialize Direct2D");
    let icon_cache = IconCache::new().expect("Failed to initialize WIC IconCache");

    register_fence_class().expect("Failed to register fence window class");

    let controller_hwnd = unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(controller_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: w!("RetroFencesControllerClass"),
            ..Default::default()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            Default::default(),
            w!("RetroFencesControllerClass"),
            w!("RetroFencesController"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            None,
            hinstance,
            None,
        )
        .expect("Failed to create controller window")
    };

    RUNTIME.with(|cell| {
        let mut runtime = AppRuntime {
            config,
            items,
            renderer,
            icon_cache,
            fences: HashMap::new(),
            visible: false,
            controller_hwnd,
            msg_refresh: WM_APP_ITEMS_UPDATED,
        };
        create_fence_windows(&mut runtime);
        *cell.borrow_mut() = Some(runtime);
    });

    // Hide native Windows desktop icons while our tool runs
    set_native_desktop_icons_visible(false);
    NATIVE_VISIBLE.store(false, Ordering::Relaxed);

    add_tray_icon(controller_hwnd, WM_APP_TRAY);
    start_desktop_watchers(controller_hwnd, WM_APP_ITEMS_UPDATED);

    // Show fences immediately on desktop (bottom Z-order)
    apply_fence_visibility();

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        CoUninitialize();
    }
}
