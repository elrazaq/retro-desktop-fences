use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeConfig {
    pub background_color: String,
    pub border_color: String,
    pub header_bg_color: String,
    pub header_text_color: String,
    pub item_text_color: String,
    pub hover_bg_color: String,
    pub selection_bg_color: String,
    pub font_family: String,
    pub header_font_size: f32,
    pub item_font_size: f32,
    pub icon_size: i32,
    pub cell_width: i32,
    pub cell_height: i32,
    pub border_width: f32,
    pub header_height: i32,
    pub retro_icons: bool,
    pub retro_pixel_grid: u32,
    pub hide_shortcut_overlay: bool,
    pub icon_color_scheme: String,
    pub menu_theme: String,
    pub menu_bg_color: String,
    pub menu_text_color: String,
    pub menu_hover_color: String,
    pub menu_border_color: String,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            background_color: "#100618D8".to_string(),
            border_color: "#FF00FF".to_string(),
            header_bg_color: "#5E007A".to_string(),
            header_text_color: "#FFFFFF".to_string(),
            item_text_color: "#F3E8FF".to_string(),
            hover_bg_color: "#FF00FF38".to_string(),
            selection_bg_color: "#FF00FF60".to_string(),
            font_family: "Consolas".to_string(),
            header_font_size: 12.0,
            item_font_size: 11.0,
            icon_size: 36,
            cell_width: 86,
            cell_height: 82,
            border_width: 1.5,
            header_height: 24,
            retro_icons: true,
            retro_pixel_grid: 18,
            hide_shortcut_overlay: true,
            icon_color_scheme: String::new(),
            menu_theme: "auto".to_string(),
            menu_bg_color: String::new(),
            menu_text_color: String::new(),
            menu_hover_color: String::new(),
            menu_border_color: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleConfig {
    pub extensions: Vec<String>,
    pub keywords: Vec<String>,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FenceConfig {
    pub id: String,
    pub title: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub icon_color_scheme: Option<String>,
    #[serde(default)]
    pub rules: RuleConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub theme: ThemeConfig,
    pub fences: Vec<FenceConfig>,
    /// Manual overrides: lowercase file_name -> fence_id
    pub pinned_items: HashMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            theme: ThemeConfig::default(),
            fences: vec![
                FenceConfig {
                    id: "games".to_string(),
                    title: "GAMES".to_string(),
                    x: 16,
                    y: 16,
                    width: 360,
                    height: 270,
                    collapsed: false,
                    icon_color_scheme: None,
                    rules: RuleConfig {
                        extensions: vec![".url".to_string()],
                        keywords: vec![
                            "steam",
                            "dota",
                            "monster hunter",
                            "roblox",
                            "coral island",
                            "stronghold",
                            "red dead",
                            "sword of convallaria",
                            "hunterpie",
                            "wand",
                        ]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                        is_default: false,
                    },
                },
                FenceConfig {
                    id: "dev".to_string(),
                    title: "DEV & TOOLS".to_string(),
                    x: 16,
                    y: 298,
                    width: 360,
                    height: 240,
                    collapsed: false,
                    icon_color_scheme: None,
                    rules: RuleConfig {
                        extensions: vec![".bat", ".cmd", ".ps1", ".py", ".rs"]
                            .into_iter()
                            .map(String::from)
                            .collect(),
                        keywords: vec![
                            "netbeans",
                            "blockbench",
                            "postman",
                            "antigravity",
                            "tibco",
                            "photoshop",
                            "obs",
                            "metaeditor",
                            "metatrader",
                            "iedt",
                            "viewer",
                            "remote",
                            "smrs",
                        ]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                        is_default: false,
                    },
                },
                FenceConfig {
                    id: "apps".to_string(),
                    title: "APPS & WEB".to_string(),
                    x: 16,
                    y: 550,
                    width: 360,
                    height: 210,
                    collapsed: false,
                    icon_color_scheme: None,
                    rules: RuleConfig {
                        extensions: vec![],
                        keywords: vec![
                            "chrome",
                            "firefox",
                            "edge",
                            "zoom",
                            "anydesk",
                            "nextcloud",
                            "wallpaper engine",
                            "aimp",
                            "mpc-hc",
                            "nvidia",
                            "word",
                            "excel",
                            "powerpoint",
                        ]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                        is_default: false,
                    },
                },
                FenceConfig {
                    id: "others".to_string(),
                    title: "FILES & OTHERS".to_string(),
                    x: 16,
                    y: 772,
                    width: 360,
                    height: 180,
                    collapsed: false,
                    icon_color_scheme: None,
                    rules: RuleConfig {
                        extensions: vec![],
                        keywords: vec![],
                        is_default: true,
                    },
                },
            ],
            pinned_items: HashMap::new(),
        }
    }
}

pub fn config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("config.toml");
        }
    }
    PathBuf::from("config.toml")
}

pub fn load_or_create_default() -> AppConfig {
    let path = config_path();
    if let Ok(content) = fs::read_to_string(&path) {
        if let Ok(cfg) = toml::from_str::<AppConfig>(&content) {
            if !cfg.fences.is_empty() {
                return cfg;
            }
        }
    }
    let default_cfg = AppConfig::default();
    let _ = save_config(&default_cfg);
    default_cfg
}

pub fn save_config(cfg: &AppConfig) -> Result<(), String> {
    let path = config_path();
    let serialized = toml::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(path, serialized).map_err(|e| e.to_string())
}

/// Parses `#RRGGBB` or `#RRGGBBAA` into `(R, G, B)` bytes, returning `None` for off/default/invalid.
pub fn parse_hex_rgb(value: &str) -> Option<(u8, u8, u8)> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("off")
        || trimmed.eq_ignore_ascii_case("default")
        || trimmed.eq_ignore_ascii_case("none")
    {
        return None;
    }
    let s = trimmed.trim_start_matches('#');
    if s.len() != 6 && s.len() != 8 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Resolves the effective icon color scheme for a fence: category override wins over global theme.
pub fn resolve_icon_color_scheme(theme: &ThemeConfig, fence: &FenceConfig) -> Option<(u8, u8, u8)> {
    if let Some(cat) = fence.icon_color_scheme.as_deref() {
        let trimmed = cat.trim();
        if !trimmed.is_empty() {
            return parse_hex_rgb(trimmed);
        }
    }
    parse_hex_rgb(&theme.icon_color_scheme)
}

/// Returns `true` if Windows Apps dark mode is active (`AppsUseLightTheme == 0`).
pub fn is_windows_dark_mode() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }
        let mut val: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            w!("AppsUseLightTheme"),
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            val == 0
        } else {
            true
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ResolvedMenuColors {
    pub bg: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub muted_text: D2D1_COLOR_F,
    pub hover: D2D1_COLOR_F,
    pub border: D2D1_COLOR_F,
    pub separator: D2D1_COLOR_F,
    pub danger_hover: D2D1_COLOR_F,
}

pub fn resolve_menu_colors(theme: &ThemeConfig) -> ResolvedMenuColors {
    let mode = theme.menu_theme.trim().to_ascii_lowercase();
    let use_dark = match mode.as_str() {
        "dark" => true,
        "light" => false,
        _ => is_windows_dark_mode(),
    };

    let (def_bg, def_text, def_muted, def_hover, def_border, def_sep) = if use_dark {
        (
            "#181224F2",
            "#F3E8FF",
            "#A78BFA",
            "#5E007ACC",
            "#A855F7",
            "#FFFFFF22",
        )
    } else {
        (
            "#F8FAFCF5",
            "#0F172A",
            "#64748B",
            "#E2E8F0FF",
            "#CBD5E1",
            "#0F172A1A",
        )
    };

    let pick = |custom: &str, fallback: &str| -> D2D1_COLOR_F {
        let t = custom.trim();
        if t.is_empty() {
            parse_hex_color(fallback)
        } else {
            parse_hex_color(t)
        }
    };

    ResolvedMenuColors {
        bg: pick(&theme.menu_bg_color, def_bg),
        text: pick(&theme.menu_text_color, def_text),
        muted_text: parse_hex_color(def_muted),
        hover: pick(&theme.menu_hover_color, def_hover),
        border: pick(&theme.menu_border_color, def_border),
        separator: parse_hex_color(def_sep),
        danger_hover: parse_hex_color("#EF444440"),
    }
}

/// Parses `#RRGGBB` or `#RRGGBBAA` into Direct2D `D2D1_COLOR_F`.
pub fn parse_hex_color(hex: &str) -> D2D1_COLOR_F {
    let s = hex.trim().trim_start_matches('#');
    let parse_byte = |idx: usize| -> f32 {
        u8::from_str_radix(&s[idx..idx + 2], 16)
            .map(|v| v as f32 / 255.0)
            .unwrap_or(1.0)
    };

    if s.len() == 6 {
        D2D1_COLOR_F {
            r: parse_byte(0),
            g: parse_byte(2),
            b: parse_byte(4),
            a: 1.0,
        }
    } else if s.len() == 8 {
        D2D1_COLOR_F {
            r: parse_byte(0),
            g: parse_byte(2),
            b: parse_byte(4),
            a: parse_byte(6),
        }
    } else {
        D2D1_COLOR_F {
            r: 1.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_hex_color() {
        let c = parse_hex_color("#FF00FF");
        assert!((c.r - 1.0).abs() < 0.01);
        assert!(c.g.abs() < 0.01);
        assert!((c.b - 1.0).abs() < 0.01);
        assert!((c.a - 1.0).abs() < 0.01);

        let c_alpha = parse_hex_color("#10061880");
        assert!((c_alpha.a - (128.0 / 255.0)).abs() < 0.01);
    }

    #[test]
    fn test_config_roundtrip() {
        let cfg = AppConfig::default();
        let toml_str = toml::to_string_pretty(&cfg).unwrap();
        let parsed: AppConfig = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.fences.len(), cfg.fences.len());
        assert_eq!(parsed.fences[0].id, "games");
    }

    #[test]
    fn test_resolve_icon_color_scheme() {
        let mut theme = ThemeConfig::default();
        let mut fence = AppConfig::default().fences.remove(0);

        assert_eq!(resolve_icon_color_scheme(&theme, &fence), None);

        theme.icon_color_scheme = "#00F0FF".to_string();
        assert_eq!(resolve_icon_color_scheme(&theme, &fence), Some((0, 240, 255)));

        // Category override to a different color
        fence.icon_color_scheme = Some("#FF00FF".to_string());
        assert_eq!(resolve_icon_color_scheme(&theme, &fence), Some((255, 0, 255)));

        // Category override to off/default disables global scheme for this fence
        fence.icon_color_scheme = Some("off".to_string());
        assert_eq!(resolve_icon_color_scheme(&theme, &fence), None);
    }
}
