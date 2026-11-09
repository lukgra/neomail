//! Built-in colour presets.

use anyhow::{Result, bail};
use ratatui::style::Color;

use super::Theme;

const PRESETS: &[(&str, Palette)] = &[
    (
        "catppuccin-mocha",
        Palette(
            0x1e1e2e, 0xcdd6f4, 0x6c7086, 0x585b70, 0x89b4fa, 0x45475a, 0xcba6f7, 0xf9e2af,
            0xf5c2e7,
        ),
    ),
    (
        "catppuccin-macchiato",
        Palette(
            0x24273a, 0xcad3f5, 0x6e738d, 0x5b6078, 0x8aadf4, 0x494d64, 0xc6a0f6, 0xeed49f,
            0xf5bde6,
        ),
    ),
    (
        "catppuccin-frappe",
        Palette(
            0x303446, 0xc6d0f5, 0x737994, 0x626880, 0x8caaee, 0x51576d, 0xca9ee6, 0xe5c890,
            0xf4b8e4,
        ),
    ),
    (
        "catppuccin-latte",
        Palette(
            0xeff1f5, 0x4c4f69, 0x9ca0b0, 0xacb0be, 0x1e66f5, 0xbcc0cc, 0x8839ef, 0xdf8e1d,
            0xea76cb,
        ),
    ),
    (
        "nord",
        Palette(
            0x2e3440, 0xd8dee9, 0x616e88, 0x4c566a, 0x88c0d0, 0x434c5e, 0x81a1c1, 0xebcb8b,
            0xb48ead,
        ),
    ),
    (
        "gruvbox",
        Palette(
            0x282828, 0xebdbb2, 0x928374, 0x665c54, 0xfabd2f, 0x504945, 0xfe8019, 0xb8bb26,
            0xd3869b,
        ),
    ),
    (
        "dracula",
        Palette(
            0x282a36, 0xf8f8f2, 0x6272a4, 0x44475a, 0xbd93f9, 0x44475a, 0xff79c6, 0xf1fa8c,
            0xffb86c,
        ),
    ),
    (
        "tokyo-night",
        Palette(
            0x1a1b26, 0xc0caf5, 0x565f89, 0x3b4261, 0x7aa2f7, 0x283457, 0xbb9af7, 0xe0af68,
            0xff9e64,
        ),
    ),
];

pub fn preset_names() -> impl Iterator<Item = &'static str> {
    std::iter::once("default").chain(PRESETS.iter().map(|(name, _)| *name))
}

pub(super) fn preset(name: &str) -> Result<Theme> {
    let key = name.trim().to_lowercase().replace([' ', '_'], "-");
    let key = match key.as_str() {
        "default" => return Ok(default_theme()),
        "catppuccin" => "catppuccin-mocha",
        "catppuccin-frappé" => "catppuccin-frappe",
        "tokyonight" => "tokyo-night",
        other => other,
    };
    let Some((_, palette)) = PRESETS.iter().find(|(preset_name, _)| *preset_name == key) else {
        let all: Vec<_> = preset_names().collect();
        bail!("unknown theme '{name}'; available: {}", all.join(", "));
    };
    Ok(Theme {
        bg: Some(rgb(palette.0)),
        text: rgb(palette.1),
        text_dim: rgb(palette.2),
        accent: rgb(palette.6),
        border: rgb(palette.3),
        border_focused: rgb(palette.4),
        selection_bg: Some(rgb(palette.5)),
        selection_fg: None,
        code: rgb(palette.7),
        image: rgb(palette.8),
        truecolor: true,
    })
}

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Palette for a preset: (bg, text, dim, border, focused border, selection, accent, code, image).
struct Palette(u32, u32, u32, u32, u32, u32, u32, u32, u32);

/// Plain terminal colours: the look neomail had before themes existed.
fn default_theme() -> Theme {
    Theme {
        bg: None,
        text: Color::Reset,
        text_dim: Color::DarkGray,
        accent: Color::Cyan,
        border: Color::Reset,
        border_focused: Color::Cyan,
        selection_bg: None,
        selection_fg: None,
        code: Color::Yellow,
        image: Color::Magenta,
        truecolor: true,
    }
}
