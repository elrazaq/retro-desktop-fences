<div align="center">

# Retro Desktop Fences

**A lightweight, retro/cyberpunk desktop icon organizer for Windows 11 — built in pure Rust, Win32 API, and Direct2D.**

[![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D4?style=flat-square&logo=windows)](https://github.com/elrazaq/retro-desktop-fences/releases)
[![Written in Rust](https://img.shields.io/badge/rust-pure%20Win32%20%2B%20Direct2D-DEA584?style=flat-square&logo=rust)](Cargo.toml)
[![Release](https://img.shields.io/badge/release-v0.1.2-FF00FF?style=flat-square)](https://github.com/elrazaq/retro-desktop-fences/releases/tag/v0.1.2)
[![License: MIT](https://img.shields.io/badge/license-MIT-34D399?style=flat-square)](LICENSE)

![Retro Desktop Fences Preview](assets/preview.png)

</div>

---

## Showcase

| Per-Category Icon Color Schemes | Custom Themed Context Menu |
| :---: | :---: |
| ![Per-Category Icon Color Schemes](assets/preview-fences-colors.png) | ![Custom Themed Context Menu](assets/preview-context-menu.png) |

| Category Color Picker | System Tray Controls |
| :---: | :---: |
| ![Category Color Picker](assets/preview-category-color.png) | ![System Tray Controls](assets/preview-tray-menu.png) |

---

## Features

- **Zero-Bloat Native Speed (~660 KB Binary):** Pure Win32 + Direct2D (`windows` crate) with no Electron, no WebView2, and minimal RAM/CPU overhead.
- **Retro Pixel-Art & Uniform Icon Color Schemes:**
  - Converts standard Windows icons on the fly into crisp pixel-art using nearest-neighbor scaling, Bayer 2x2 dithering, and a 16-color cyberpunk palette.
  - Recolor icons uniformly across all fences or **per category** (`Neon Cyan`, `Neon Magenta`, `Cyber Mint`, `Retro Amber`, `Monochrome White`, or any `#RRGGBB` hex in `config.toml`), or revert any group to default colors.
- **Clean Icons (No Shortcut Arrows):** Resolves `.lnk` (`IShellLinkW` + `ExtractIconExW`) and `.url` (`IconFile`) targets directly to omit the Windows shortcut arrow overlay (`hide_shortcut_overlay = true`, toggleable anytime).
- **Custom Direct2D Context Menu:** Auto-adapts to **Windows Dark / Light Mode** (`AppsUseLightTheme`) or custom hex palettes (`menu_theme`, `menu_bg_color`, `menu_text_color`, `menu_hover_color`, `menu_border_color`).
- **Recycle Bin & Safe Shortcut Deletion:**
  - Keeps **Recycle Bin** accessible inside fences with live full/empty icon status and a one-click **Empty Recycle Bin** action.
  - Press `Delete` on any selected item (or right-click -> **Delete Shortcut**) to move the desktop shortcut/file to Recycle Bin via `SHFileOperationW` (`FOF_ALLOWUNDO`) without uninstalling the underlying app.
- **Strictly Desktop-Layer Z-Order:** Pinned at `HWND_BOTTOM` and owned by the desktop host (`Progman` / `WorkerW`), staying right above your wallpaper and immune to **Show Desktop (`Win+D`)**.
- **Sleep & Explorer-Restart Resilient:** Recovers tray icon and hidden native desktop state automatically via `TaskbarCreated`, `WM_POWERBROADCAST`, and a 5-second watchdog.
- **Real-Time Desktop Sync & Single-Instance:** Watches `%USERPROFILE%\Desktop` and `C:\Users\Public\Desktop` via `ReadDirectoryChangesW`, supports **Start with Windows**, and restores native desktop icons cleanly on exit.

---

## Quick Start

### Option 1: Download Release
1. Download `desktop-fences.exe` from the [Releases](https://github.com/elrazaq/retro-desktop-fences/releases) page.
2. Run `desktop-fences.exe` — a default `config.toml` is created next to the executable on first launch.

### Option 2: Build from Source

**Prerequisites**
- Rust toolchain (`x86_64-pc-windows-gnu` or `x86_64-pc-windows-msvc`)
- `windres` (included with MinGW/WinLibs) for embedding `assets/icon.ico`

```powershell
# Run unit tests
cargo test

# Build optimized release binary
cargo build --release
```

The compiled executable will be at `target/release/desktop-fences.exe`.

---

## Controls & Usage

- **Open Item:** Double-click any icon (or right-click -> **Open**).
- **Delete Shortcut:** Select an icon and press `Delete`, or right-click -> **Delete Shortcut (Del)** (moves to Recycle Bin).
- **Organize:** Right-click -> **Move to Group** to pin an item to a specific fence.
- **Customize Layout:** Drag a fence header to move, drag borders to resize, click `[-]` / `[+]` to collapse, and scroll with the mouse wheel. Changes save automatically to `config.toml`.
- **System Tray Menu:**
  - **Hide / Show Fences**
  - **Retro Icons: ON / OFF**
  - **Hide Shortcut Arrow: ON / OFF**
  - **Icon Color Scheme** (global preset picker)
  - **Show / Hide Windows Native Icons**
  - **Start with Windows: ON / OFF**
  - **Open config.toml** / **Reload Config & Desktop** / **Restart App**
  - **Exit (Restore Icons)**

---

## Configuration (`config.toml`)

See [config.example.toml](config.example.toml) for a full template:

```toml
[theme]
background_color = "#100618D8"
border_color = "#FF00FF"
header_bg_color = "#5E007A"
font_family = "Consolas"
icon_size = 36
retro_icons = true
retro_pixel_grid = 18
hide_shortcut_overlay = true
icon_color_scheme = ""          # "" / "off" / "default", or "#RRGGBB"
menu_theme = "auto"             # "auto" (Windows theme), "dark", "light", or "custom"

[[fences]]
id = "games"
title = "GAMES"
x = 16
y = 16
width = 360
height = 270
icon_color_scheme = "#00F0FF"   # Optional per-category override ("#RRGGBB" or "off")

[fences.rules]
extensions = [".url"]
keywords = ["steam", "dota", "monster hunter"]
```

---

## License

[MIT](LICENSE)
