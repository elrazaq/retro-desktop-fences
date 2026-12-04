# Retro Desktop Fences

A lightweight Windows 11 desktop icon organizer written in **Rust**, **Win32 API**, and **Direct2D** (~660 KB release binary).

It hides the cluttered native Windows desktop icons (`SysListView32`) while running and groups your shortcuts and files into clean, draggable, retro/cyberpunk-styled containers (**Fences**) that sit at the bottom of the window Z-order on your desktop.

## Features

- **Ultra-Lightweight Native UI:** Built with pure Win32 + Direct2D (`windows` crate) — no Electron, no WebView2, minimal memory footprint.
- **Always-On Desktop Layer:** Fences stay pinned at `HWND_BOTTOM` behind normal application windows, so they never get in the way of your workflow and never disappear on right-click.
- **Real-Time Desktop Sync:** Scans both `%USERPROFILE%\Desktop` and `C:\Users\Public\Desktop` and watches for file additions, deletions, and renames via `ReadDirectoryChangesW`.
- **Rule-Based Auto-Grouping + Manual Pinning:** Automatically categorizes icons by extension or keyword via `config.toml` (`GAMES`, `DEV & TOOLS`, `APPS & WEB`, `FILES & OTHERS`), or move any item manually via right-click -> **Move to Group**.
- **Draggable, Resizable & Collapsible:** Drag the title bar to reposition, drag edges to resize, click `[-]` / `[+]` to collapse, or scroll with the mouse wheel. Layout changes are saved automatically.
- **Safe Native Icon Restoration:** Automatically restores Windows' native desktop icons when you exit from the System Tray (or on unexpected panic).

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

## Usage

1. Run `desktop-fences.exe`.
2. A default `config.toml` is created next to the executable on first launch (see [config.example.toml](config.example.toml) for reference).
3. **Interactions:**
   - **Double-click** an item to open/launch it.
   - **Right-click** an item for **Open**, **Open File Location**, **Move to Group**, or **Refresh Desktop**.
   - **Drag** a fence header to move it; **drag** borders to resize it.
   - **System Tray** icon right-click menu: **Hide/Show Fences**, **Show/Hide Windows Native Icons**, **Open config.toml**, **Reload Config & Desktop**, and **Exit (Restore Icons)**.

## Configuration

Edit `config.toml` to customize colors, fonts, icon size, grid cell dimensions, and category rules:

```toml
[theme]
background_color = "#100618D8"
border_color = "#FF00FF"
header_bg_color = "#5E007A"
font_family = "Consolas"
icon_size = 36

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
