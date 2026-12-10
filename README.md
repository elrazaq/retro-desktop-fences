<div align="center">

# Retro Desktop Fences

**A lightweight, retro/cyberpunk desktop icon organizer for Windows 11 — written in pure Rust, Win32 API, and Direct2D.**

![Retro Desktop Fences Preview](assets/preview.png)

</div>

---

## Why Retro Desktop Fences?

- **Zero Bloat, Native Speed (~660 KB Binary):** Built directly on Win32 + Direct2D (`windows` crate) with no Electron, no WebView2, and minimal RAM/CPU overhead.
- **Automatic Retro Pixel-Art Icons:** Converts standard Windows shortcuts (`.lnk`, `.url`, `.exe`, folders) on the fly into crisp pixel-art icons using nearest-neighbor scaling, Bayer 2x2 dithering, and a 16-color cyberpunk palette (toggleable anytime from the System Tray).
- **Strictly Desktop-Layer Z-Order:** Pinned at `HWND_BOTTOM` and owned by the desktop host (`Progman` / `WorkerW`), so fences stay right above your wallpaper, never cover Explorer or other apps, and remain immune to **Show Desktop (`Win+D`)**.
- **Sleep & Explorer-Restart Resilient:** Listens for `TaskbarCreated` and `WM_POWERBROADCAST` plus a 5-second watchdog so your tray icon and hidden native desktop icons automatically recover after long sleep or `explorer.exe` restarts.
- **Real-Time Desktop Sync:** Watches `%USERPROFILE%\Desktop` and `C:\Users\Public\Desktop` via `ReadDirectoryChangesW` — files stay in their original folders and native desktop icons are safely restored on exit.
- **Smart Grouping + Manual Control:** Auto-sorts shortcuts by extension or keyword in `config.toml`, or move any item manually via right-click -> **Move to Group**.
- **Single-Instance & Auto-Start:** Guarded by a named Win32 mutex to prevent duplicate launches, with one-click **Start with Windows** (`HKCU\...\Run`) in the System Tray.

---

## Building from Source

### Prerequisites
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

## Usage

1. Run `desktop-fences.exe`.
2. A default `config.toml` is generated next to the executable on first launch (see [config.example.toml](config.example.toml)).
3. **Interactions:**
   - **Double-click** an item to open/launch it.
   - **Right-click** an item for **Open**, **Open File Location**, **Move to Group**, or **Refresh Desktop**.
   - **Drag** a fence header to move it; **drag** borders to resize; click `[-]` / `[+]` to collapse; **scroll** with the mouse wheel. Layout changes save automatically.
   - **System Tray** right-click menu:
     - **Hide / Show Fences**
     - **Retro Icons: ON / OFF**
     - **Show / Hide Windows Native Icons**
     - **Start with Windows: ON / OFF**
     - **Open config.toml** / **Reload Config & Desktop**
     - **Exit (Restore Icons)**

---

## Configuration

Customize colors, fonts, pixel grid, and category rules in `config.toml`:

```toml
[theme]
background_color = "#100618D8"
border_color = "#FF00FF"
header_bg_color = "#5E007A"
font_family = "Consolas"
icon_size = 36
retro_icons = true
retro_pixel_grid = 18

[[fences]]
id = "games"
title = "GAMES"
x = 16
y = 16
width = 360
height = 270

[fences.rules]
extensions = [".url"]
keywords = ["steam", "dota", "monster hunter"]
```

## License

MIT
