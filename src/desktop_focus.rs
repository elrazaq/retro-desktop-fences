use std::sync::atomic::{AtomicUsize, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetForegroundWindow,
    GetWindowThreadProcessId, IsChild, IsWindowVisible, PostMessageW, ShowWindowAsync,
    EVENT_SYSTEM_FOREGROUND, SW_HIDE, SW_SHOW, WINEVENT_OUTOFCONTEXT,
};

static HOOK_NOTIFY_HWND: AtomicUsize = AtomicUsize::new(0);
static HOOK_MSG_ID: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopHandles {
    pub host_hwnd: HWND,
    pub def_view_hwnd: HWND,
    pub list_view_hwnd: HWND,
}

unsafe extern "system" fn enum_workerw_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let def_view = FindWindowExW(hwnd, HWND::default(), w!("SHELLDLL_DefView"), None)
        .unwrap_or_default();
    if !def_view.0.is_null() {
        let out = &mut *(lparam.0 as *mut DesktopHandles);
        out.host_hwnd = hwnd;
        out.def_view_hwnd = def_view;
        out.list_view_hwnd =
            FindWindowExW(def_view, HWND::default(), w!("SysListView32"), None)
                .unwrap_or_default();
        return BOOL(0);
    }
    BOOL(1)
}

pub fn find_desktop_handles() -> DesktopHandles {
    unsafe {
        let mut handles = DesktopHandles::default();
        let progman = FindWindowW(w!("Progman"), None).unwrap_or_default();
        if !progman.0.is_null() {
            let def_view = FindWindowExW(progman, HWND::default(), w!("SHELLDLL_DefView"), None)
                .unwrap_or_default();
            if !def_view.0.is_null() {
                handles.host_hwnd = progman;
                handles.def_view_hwnd = def_view;
                handles.list_view_hwnd =
                    FindWindowExW(def_view, HWND::default(), w!("SysListView32"), None)
                        .unwrap_or_default();
                return handles;
            }
        }

        let _ = EnumWindows(
            Some(enum_workerw_proc),
            LPARAM(&mut handles as *mut DesktopHandles as isize),
        );
        handles
    }
}

pub fn is_native_desktop_icons_visible() -> bool {
    let handles = find_desktop_handles();
    if handles.list_view_hwnd.0.is_null() {
        return false;
    }
    unsafe { IsWindowVisible(handles.list_view_hwnd).as_bool() }
}

pub fn set_native_desktop_icons_visible(visible: bool) {
    let handles = find_desktop_handles();
    if !handles.list_view_hwnd.0.is_null() {
        unsafe {
            let _ = ShowWindowAsync(
                handles.list_view_hwnd,
                if visible { SW_SHOW } else { SW_HIDE },
            );
        }
    }
}

pub fn is_desktop_or_own_window(hwnd: HWND, fence_hwnds: &[HWND]) -> bool {
    if hwnd.0.is_null() {
        return false;
    }

    if fence_hwnds.iter().any(|&f| f == hwnd) {
        return true;
    }

    unsafe {
        // Check if foreground window belongs to our own process (e.g. context menu / tray menu)
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return true;
        }

        let handles = find_desktop_handles();
        if hwnd == handles.host_hwnd
            || hwnd == handles.def_view_hwnd
            || hwnd == handles.list_view_hwnd
        {
            return true;
        }

        if !handles.host_hwnd.0.is_null() && IsChild(handles.host_hwnd, hwnd).as_bool() {
            return true;
        }

        // Fallback: check if class name is Progman or WorkerW (e.g. Win11 24H2 desktop click)
        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if class_name == "Progman" {
                return true;
            }
        }
    }

    false
}

pub fn is_desktop_currently_focused(fence_hwnds: &[HWND]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        is_desktop_or_own_window(fg, fence_hwnds)
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    let notify = HOOK_NOTIFY_HWND.load(Ordering::Relaxed);
    let msg = HOOK_MSG_ID.load(Ordering::Relaxed) as u32;
    if notify != 0 && msg != 0 {
        let _ = PostMessageW(
            HWND(notify as *mut _),
            msg,
            WPARAM(hwnd.0 as usize),
            LPARAM(0),
        );
    }
}

pub struct FocusHook {
    handle: HWINEVENTHOOK,
}

impl FocusHook {
    pub fn install(notify_hwnd: HWND, msg_id: u32) -> Option<Self> {
        HOOK_NOTIFY_HWND.store(notify_hwnd.0 as usize, Ordering::Relaxed);
        HOOK_MSG_ID.store(msg_id as usize, Ordering::Relaxed);

        unsafe {
            let hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            if hook.is_invalid() {
                None
            } else {
                Some(Self { handle: hook })
            }
        }
    }
}

impl Drop for FocusHook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.handle);
        }
    }
}
