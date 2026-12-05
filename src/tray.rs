use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadIconW, MF_SEPARATOR, MF_STRING,
    SetForegroundWindow, TrackPopupMenu, IDI_APPLICATION, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD,
};

pub const TRAY_ICON_ID: u32 = 1;

pub const TRAY_CMD_TOGGLE_PAUSE: usize = 3001;
pub const TRAY_CMD_TOGGLE_NATIVE: usize = 3002;
pub const TRAY_CMD_OPEN_CONFIG: usize = 3003;
pub const TRAY_CMD_RELOAD: usize = 3004;
pub const TRAY_CMD_EXIT: usize = 3005;
pub const TRAY_CMD_TOGGLE_RETRO: usize = 3006;

pub fn add_tray_icon(hwnd: HWND, callback_msg: u32) {
    unsafe {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ICON_ID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = callback_msg;
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        nid.hIcon = LoadIconW(hinstance, PCWSTR(1 as *const u16))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();

        let tip: Vec<u16> = "Retro Desktop Fences"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let copy_len = tip.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);

        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
}

pub fn remove_tray_icon(hwnd: HWND) {
    unsafe {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_ICON_ID;
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

pub fn show_tray_menu(
    hwnd: HWND,
    paused: bool,
    native_visible: bool,
    retro_icons: bool,
) -> usize {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };

        let pause_label = if paused {
            w!("Show Fences")
        } else {
            w!("Hide Fences")
        };
        let native_label = if native_visible {
            w!("Hide Windows Native Icons")
        } else {
            w!("Show Windows Native Icons")
        };
        let retro_label = if retro_icons {
            w!("Retro Icons: ON")
        } else {
            w!("Retro Icons: OFF")
        };

        let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_TOGGLE_PAUSE, pause_label);
        let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_TOGGLE_RETRO, retro_label);
        let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_TOGGLE_NATIVE, native_label);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_OPEN_CONFIG, w!("Open config.toml"));
        let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_RELOAD, w!("Reload Config & Desktop"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_EXIT, w!("Exit (Restore Icons)"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        cmd.0 as usize
    }
}
