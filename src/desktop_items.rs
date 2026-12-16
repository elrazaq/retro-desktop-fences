use crate::config::AppConfig;
use std::collections::HashSet;
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED,
    FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME,
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_PublicDesktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const RECYCLE_BIN_URI: &str = "shell:RecycleBinFolder";

#[derive(Debug, Clone)]
pub struct DesktopItem {
    pub display_name: String,
    pub file_name: String,
    pub full_path: PathBuf,
    pub extension: String,
    pub is_dir: bool,
}

pub fn get_desktop_directories() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    unsafe {
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) {
            if let Ok(s) = pwstr.to_string() {
                dirs.push(PathBuf::from(s));
            }
            CoTaskMemFree(Some(pwstr.0 as *const _));
        }
        if let Ok(pwstr) = SHGetKnownFolderPath(&FOLDERID_PublicDesktop, KF_FLAG_DEFAULT, None) {
            if let Ok(s) = pwstr.to_string() {
                let p = PathBuf::from(s);
                if !dirs.contains(&p) {
                    dirs.push(p);
                }
            }
            CoTaskMemFree(Some(pwstr.0 as *const _));
        }
    }
    if dirs.is_empty() {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            dirs.push(PathBuf::from(profile).join("Desktop"));
        }
    }
    dirs
}

pub fn clean_display_name(file_name: &str, is_dir: bool) -> String {
    if is_dir {
        return file_name.to_string();
    }
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".lnk") || lower.ends_with(".url") {
        let len = file_name.len();
        if len > 4 {
            return file_name[..len - 4].to_string();
        }
    }
    file_name.to_string()
}

pub fn scan_desktop_items() -> Vec<DesktopItem> {
    let mut items = Vec::new();
    let mut seen_names = HashSet::new();

    for dir in get_desktop_directories() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(file_name_os) = path.file_name() else {
                continue;
            };
            let file_name = file_name_os.to_string_lossy().to_string();

            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }

            if let Ok(meta) = entry.metadata() {
                let attrs = meta.file_attributes();
                if (attrs & FILE_ATTRIBUTE_HIDDEN.0) != 0 || (attrs & FILE_ATTRIBUTE_SYSTEM.0) != 0 {
                    continue;
                }
                let is_dir = meta.is_dir();
                let key = file_name.to_ascii_lowercase();
                if !seen_names.insert(key) {
                    continue;
                }
                let extension = if is_dir {
                    String::new()
                } else {
                    path.extension()
                        .map(|e| format!(".{}", e.to_string_lossy().to_ascii_lowercase()))
                        .unwrap_or_default()
                };
                let display_name = clean_display_name(&file_name, is_dir);
                items.push(DesktopItem {
                    display_name,
                    file_name,
                    full_path: path,
                    extension,
                    is_dir,
                });
            }
        }
    }

    items.sort_by(|a, b| {
        a.display_name
            .to_ascii_lowercase()
            .cmp(&b.display_name.to_ascii_lowercase())
    });
    items.insert(
        0,
        DesktopItem {
            display_name: "Recycle Bin".to_string(),
            file_name: "Recycle Bin".to_string(),
            full_path: PathBuf::from(RECYCLE_BIN_URI),
            extension: String::new(),
            is_dir: true,
        },
    );
    items
}

pub fn assign_fence<'a>(item: &DesktopItem, config: &'a AppConfig) -> &'a str {
    let file_key = item.file_name.to_ascii_lowercase();
    if let Some(pinned_id) = config.pinned_items.get(&file_key) {
        if config.fences.iter().any(|f| &f.id == pinned_id) {
            return pinned_id.as_str();
        }
    }

    let name_lower = item.display_name.to_ascii_lowercase();
    let file_lower = item.file_name.to_ascii_lowercase();

    for fence in &config.fences {
        if fence.rules.is_default {
            continue;
        }
        if !item.extension.is_empty()
            && fence
                .rules
                .extensions
                .iter()
                .any(|ext| ext.eq_ignore_ascii_case(&item.extension))
        {
            return &fence.id;
        }
        if fence.rules.keywords.iter().any(|kw| {
            let kw_l = kw.to_ascii_lowercase();
            name_lower.contains(&kw_l) || file_lower.contains(&kw_l)
        }) {
            return &fence.id;
        }
    }

    if let Some(default_fence) = config.fences.iter().find(|f| f.rules.is_default) {
        return &default_fence.id;
    }

    config
        .fences
        .last()
        .map(|f| f.id.as_str())
        .unwrap_or("others")
}

/// Spawns lightweight watcher threads for each desktop directory.
pub fn start_desktop_watchers(notify_hwnd: HWND, msg_id: u32) {
    let hwnd_val = notify_hwnd.0 as usize;
    for dir in get_desktop_directories() {
        std::thread::spawn(move || {
            watch_directory_loop(&dir, HWND(hwnd_val as *mut _), msg_id);
        });
    }
}

fn watch_directory_loop(dir: &Path, notify_hwnd: HWND, msg_id: u32) {
    let wide: Vec<u16> = dir
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let handle = match CreateFileW(
            windows::core::PCWSTR(wide.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        ) {
            Ok(h) => h,
            Err(_) => return,
        };

        let mut buffer = [0u8; 4096];
        let mut bytes_returned = 0u32;

        loop {
            let ok = ReadDirectoryChangesW(
                handle,
                buffer.as_mut_ptr() as *mut _,
                buffer.len() as u32,
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME,
                Some(&mut bytes_returned),
                None,
                None,
            );

            if ok.is_err() || bytes_returned == 0 {
                std::thread::sleep(std::time::Duration::from_secs(2));
                continue;
            }

            let info = &*(buffer.as_ptr() as *const FILE_NOTIFY_INFORMATION);
            match info.Action {
                FILE_ACTION_ADDED
                | FILE_ACTION_REMOVED
                | FILE_ACTION_MODIFIED
                | FILE_ACTION_RENAMED_OLD_NAME
                | FILE_ACTION_RENAMED_NEW_NAME => {
                    let _ = PostMessageW(notify_hwnd, msg_id, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_display_name() {
        assert_eq!(clean_display_name("Steam.lnk", false), "Steam");
        assert_eq!(clean_display_name("Dota 2.url", false), "Dota 2");
        assert_eq!(clean_display_name("notes.txt", false), "notes.txt");
        assert_eq!(clean_display_name("MyFolder.lnk", true), "MyFolder.lnk");
    }

    #[test]
    fn test_assign_fence_rules() {
        let mut cfg = AppConfig::default();
        let steam = DesktopItem {
            display_name: "Steam".to_string(),
            file_name: "Steam.lnk".to_string(),
            full_path: PathBuf::from("C:\\Desktop\\Steam.lnk"),
            extension: ".lnk".to_string(),
            is_dir: false,
        };
        assert_eq!(assign_fence(&steam, &cfg), "games");

        let postman = DesktopItem {
            display_name: "Postman".to_string(),
            file_name: "Postman.lnk".to_string(),
            full_path: PathBuf::from("C:\\Desktop\\Postman.lnk"),
            extension: ".lnk".to_string(),
            is_dir: false,
        };
        assert_eq!(assign_fence(&postman, &cfg), "dev");

        let random = DesktopItem {
            display_name: "khanza.txt".to_string(),
            file_name: "khanza.txt".to_string(),
            full_path: PathBuf::from("C:\\Desktop\\khanza.txt"),
            extension: ".txt".to_string(),
            is_dir: false,
        };
        assert_eq!(assign_fence(&random, &cfg), "others");

        // Pinned override
        cfg.pinned_items
            .insert("khanza.txt".to_string(), "apps".to_string());
        assert_eq!(assign_fence(&random, &cfg), "apps");
    }
}
