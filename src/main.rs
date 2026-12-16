#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod context_menu;
mod desktop_focus;
mod desktop_items;
mod fence_window;
mod icon_loader;
mod renderer;
mod tray;

use crate::config::{config_path, load_or_create_default, save_config};
use crate::desktop_focus::{is_native_desktop_icons_visible, set_native_desktop_icons_visible};
use crate::desktop_items::{scan_desktop_items, start_desktop_watchers};
use crate::fence_window::{
    clear_all_bitmaps, create_fence_windows, invalidate_all_fences, reattach_fences_to_desktop_host,
    register_fence_class, set_hwnds_visible, AppRuntime, RUNTIME,
};
use crate::icon_loader::IconCache;
use crate::renderer::D2DRenderer;
use crate::tray::{
    add_tray_icon, is_autostart_enabled, remove_tray_icon, set_autostart_enabled, show_tray_menu,
    TRAY_CMD_COLOR_AMBER, TRAY_CMD_COLOR_CYAN, TRAY_CMD_COLOR_MAGENTA, TRAY_CMD_COLOR_MINT,
    TRAY_CMD_COLOR_OFF, TRAY_CMD_COLOR_WHITE, TRAY_CMD_EXIT, TRAY_CMD_OPEN_CONFIG, TRAY_CMD_RELOAD,
    TRAY_CMD_RESTART, TRAY_CMD_TOGGLE_AUTOSTART, TRAY_CMD_TOGGLE_NATIVE, TRAY_CMD_TOGGLE_PAUSE,
    TRAY_CMD_TOGGLE_RETRO, TRAY_CMD_TOGGLE_SHORTCUT_OVERLAY,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    MessageBoxW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetTimer, ShowWindow,
    TranslateMessage, MB_ICONINFORMATION, MB_OK, MSG, SW_HIDE, SW_SHOWNORMAL, WM_APP, WM_DESTROY,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

const WM_APP_ITEMS_UPDATED: u32 = WM_APP + 2;
const WM_APP_TRAY: u32 = WM_APP + 3;
const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const WATCHDOG_TIMER_ID: usize = 1;

static HIDDEN_BY_USER: AtomicBool = AtomicBool::new(false);
static NATIVE_VISIBLE: AtomicBool = AtomicBool::new(false);
static SHUTTING_DOWN: AtomicBool = AtomicBool::new(false);
static MSG_TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static MUTEX_HANDLE: AtomicUsize = AtomicUsize::new(0);

fn get_fence_hwnds() -> Vec<HWND> {
    RUNTIME.with(|cell| {
        cell.borrow()
            .as_ref()
            .map(|rt| rt.fences.values().map(|f| f.hwnd).collect())
            .unwrap_or_default()
    })
}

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

fn ensure_desktop_state_synced() {
    if SHUTTING_DOWN.load(Ordering::Relaxed) {
        return;
    }
    if !NATIVE_VISIBLE.load(Ordering::Relaxed) && is_native_desktop_icons_visible() {
        set_native_desktop_icons_visible(false);
        let hwnds = get_fence_hwnds();
        reattach_fences_to_desktop_host(&hwnds);
    }
}

fn shutdown_app(hwnd: HWND) {
    if SHUTTING_DOWN.swap(true, Ordering::SeqCst) {
        return;
    }
    unsafe {
        let _ = KillTimer(hwnd, WATCHDOG_TIMER_ID);
    }
    remove_tray_icon(hwnd);
    set_native_desktop_icons_visible(true);
    // Destroy fence windows and release D2D/WIC COM resources before CoUninitialize
    RUNTIME.with(|cell| {
        if let Some(mut rt) = cell.borrow_mut().take() {
            for (_, fw) in rt.fences.drain() {
                unsafe {
                    let _ = ShowWindow(fw.hwnd, SW_HIDE);
                    let _ = DestroyWindow(fw.hwnd);
                }
            }
        }
    });
    unsafe {
        let _ = DestroyWindow(hwnd);
        PostQuitMessage(0);
    }
}

fn refresh_icon_appearance(update: impl FnOnce(&mut AppRuntime)) {
    RUNTIME.with(|cell| {
        if let Some(rt) = cell.borrow_mut().as_mut() {
            update(rt);
            let _ = save_config(&rt.config);
            rt.icon_cache.clear();
            clear_all_bitmaps(rt);
            invalidate_all_fences(rt);
        }
    });
}

unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let taskbar_msg = MSG_TASKBAR_CREATED.load(Ordering::Relaxed);
    if taskbar_msg != 0 && msg == taskbar_msg {
        add_tray_icon(hwnd, WM_APP_TRAY);
        let hwnds = get_fence_hwnds();
        reattach_fences_to_desktop_host(&hwnds);
        if !NATIVE_VISIBLE.load(Ordering::Relaxed) {
            set_native_desktop_icons_visible(false);
        }
        return LRESULT(0);
    }

    match msg {
        WM_POWERBROADCAST => {
            if wparam.0 == PBT_APMRESUMEAUTOMATIC || wparam.0 == PBT_APMRESUMESUSPEND {
                add_tray_icon(hwnd, WM_APP_TRAY);
                let hwnds = get_fence_hwnds();
                reattach_fences_to_desktop_host(&hwnds);
                if !NATIVE_VISIBLE.load(Ordering::Relaxed) {
                    set_native_desktop_icons_visible(false);
                }
            }
            LRESULT(1)
        }
        WM_TIMER => {
            if wparam.0 == WATCHDOG_TIMER_ID {
                ensure_desktop_state_synced();
            }
            LRESULT(0)
        }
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
                let (retro_icons, hide_shortcut, color_scheme) = RUNTIME.with(|cell| {
                    cell.borrow()
                        .as_ref()
                        .map(|r| {
                            (
                                r.config.theme.retro_icons,
                                r.config.theme.hide_shortcut_overlay,
                                r.config.theme.icon_color_scheme.clone(),
                            )
                        })
                        .unwrap_or((true, true, String::new()))
                });
                let autostart = is_autostart_enabled();
                let cmd = show_tray_menu(
                    hwnd,
                    paused,
                    native_vis,
                    retro_icons,
                    hide_shortcut,
                    &color_scheme,
                    autostart,
                );
                match cmd {
                    TRAY_CMD_TOGGLE_PAUSE => {
                        HIDDEN_BY_USER.store(!paused, Ordering::Relaxed);
                        apply_fence_visibility();
                    }
                    TRAY_CMD_TOGGLE_RETRO => {
                        refresh_icon_appearance(|rt| {
                            rt.config.theme.retro_icons = !rt.config.theme.retro_icons;
                        });
                    }
                    TRAY_CMD_TOGGLE_SHORTCUT_OVERLAY => {
                        refresh_icon_appearance(|rt| {
                            rt.config.theme.hide_shortcut_overlay =
                                !rt.config.theme.hide_shortcut_overlay;
                        });
                    }
                    TRAY_CMD_COLOR_OFF
                    | TRAY_CMD_COLOR_CYAN
                    | TRAY_CMD_COLOR_MAGENTA
                    | TRAY_CMD_COLOR_MINT
                    | TRAY_CMD_COLOR_AMBER
                    | TRAY_CMD_COLOR_WHITE => {
                        let next_scheme = match cmd {
                            TRAY_CMD_COLOR_CYAN => "#00F0FF",
                            TRAY_CMD_COLOR_MAGENTA => "#FF00FF",
                            TRAY_CMD_COLOR_MINT => "#34D399",
                            TRAY_CMD_COLOR_AMBER => "#FB923C",
                            TRAY_CMD_COLOR_WHITE => "#FFFFFF",
                            _ => "",
                        };
                        refresh_icon_appearance(|rt| {
                            rt.config.theme.icon_color_scheme = next_scheme.to_string();
                        });
                    }
                    TRAY_CMD_TOGGLE_NATIVE => {
                        let next = !native_vis;
                        NATIVE_VISIBLE.store(next, Ordering::Relaxed);
                        set_native_desktop_icons_visible(next);
                    }
                    TRAY_CMD_TOGGLE_AUTOSTART => {
                        let _ = set_autostart_enabled(!autostart);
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
                                invalidate_all_fences(rt);
                            }
                        });
                        ensure_desktop_state_synced();
                        apply_fence_visibility();
                    }
                    TRAY_CMD_RESTART => {
                        let raw_mutex = MUTEX_HANDLE.swap(0, Ordering::SeqCst);
                        if raw_mutex != 0 {
                            let _ = CloseHandle(HANDLE(raw_mutex as *mut _));
                        }
                        if let Ok(exe) = std::env::current_exe() {
                            let _ = std::process::Command::new(exe).spawn();
                        }
                        shutdown_app(hwnd);
                    }
                    TRAY_CMD_EXIT => {
                        shutdown_app(hwnd);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            shutdown_app(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    // Single-instance check before touching desktop state
    let _mutex_handle = unsafe {
        let handle = CreateMutexW(None, false, w!("Local\\RetroDesktopFencesMutex"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            MessageBoxW(
                None,
                w!("Retro Desktop Fences is already running."),
                w!("Retro Desktop Fences"),
                MB_OK | MB_ICONINFORMATION,
            );
            return;
        }
        if let Ok(h) = handle {
            MUTEX_HANDLE.store(h.0 as usize, Ordering::SeqCst);
        }
        handle
    };

    // Always restore native desktop icons if anything panics
    let prev_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        set_native_desktop_icons_visible(true);
        prev_hook(info);
    }));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let msg_id = RegisterWindowMessageW(w!("TaskbarCreated"));
        MSG_TASKBAR_CREATED.store(msg_id, Ordering::Relaxed);
    }

    let config = load_or_create_default();
    let items = scan_desktop_items();
    let renderer = D2DRenderer::new().expect("Failed to initialize Direct2D");
    let icon_cache = IconCache::new().expect("Failed to initialize WIC IconCache");

    register_fence_class().expect("Failed to register fence window class");

    // Invisible top-level window (not HWND_MESSAGE) so we receive TaskbarCreated & WM_POWERBROADCAST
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
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("RetroFencesControllerClass"),
            w!("RetroFencesController"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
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
    unsafe {
        let _ = SetTimer(controller_hwnd, WATCHDOG_TIMER_ID, 5000, None);
    }

    // Show fences immediately on desktop (bottom Z-order)
    apply_fence_visibility();

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        RUNTIME.with(|cell| {
            *cell.borrow_mut() = None;
        });
        CoUninitialize();
    }
}
