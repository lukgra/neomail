//! Colour themes: built-in presets plus per-colour overrides from `config.toml`.

use std::str::FromStr;

use anyhow::{Context, Result, bail};
use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

/// The `[theme]` table in `config.toml`. Every colour is optional and overrides the preset.
///
/// Colours are `#rrggbb`, a 0-255 palette index, or an ANSI name such as `blue` or `lightcyan`.
/// `bg`, `selection_bg` and `selection_fg` also accept `none`.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeConfig {
    /// Preset name, see `PRESETS`. Defaults to `default` (plain terminal colours).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Background of the whole UI; `none` keeps the terminal's own (e.g. transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    /// Normal text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Hints, quotes and link numbers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_dim: Option<String>,
    /// Unread counts and links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border_focused: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_bg: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_fg: Option<String>,
    /// Code and preformatted text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Image placeholders in message bodies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

impl ThemeConfig {
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.bg.is_none()
            && self.text.is_none()
            && self.text_dim.is_none()
            && self.accent.is_none()
            && self.border.is_none()
            && self.border_focused.is_none()
            && self.selection_bg.is_none()
            && self.selection_fg.is_none()
            && self.code.is_none()
            && self.image.is_none()
    }
}

#[derive(Debug, Clone)]
pub struct Theme {
    /// `None` leaves the terminal background untouched.
    pub bg: Option<Color>,
    pub text: Color,
    pub text_dim: Color,
    pub accent: Color,
    pub border: Color,
    pub border_focused: Color,
    /// `None` falls back to reverse video.
    pub selection_bg: Option<Color>,
    pub selection_fg: Option<Color>,
    pub code: Color,
    pub image: Color,
    truecolor: bool,
}

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Palette for a preset: (bg, text, dim, border, focused border, selection, accent, code, image).
struct Palette(u32, u32, u32, u32, u32, u32, u32, u32, u32);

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
    std::iter::once("default").chain(PRESETS.iter().map(|(n, _)| *n))
}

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

fn preset(name: &str) -> Result<Theme> {
    let key = name.trim().to_lowercase().replace([' ', '_'], "-");
    let key = match key.as_str() {
        "default" => return Ok(default_theme()),
        "catppuccin" => "catppuccin-mocha",
        "catppuccin-frappé" => "catppuccin-frappe",
        "tokyonight" => "tokyo-night",
        k => k,
    };
    let Some((_, p)) = PRESETS.iter().find(|(n, _)| *n == key) else {
        let all: Vec<_> = preset_names().collect();
        bail!("unknown theme '{name}'; available: {}", all.join(", "));
    };
    Ok(Theme {
        bg: Some(rgb(p.0)),
        text: rgb(p.1),
        text_dim: rgb(p.2),
        accent: rgb(p.6),
        border: rgb(p.3),
        border_focused: rgb(p.4),
        selection_bg: Some(rgb(p.5)),
        selection_fg: None,
        code: rgb(p.7),
        image: rgb(p.8),
        truecolor: true,
    })
}

fn parse_color(field: &str, value: &str) -> Result<Color> {
    Color::from_str(value.trim()).map_err(|_| {
        anyhow::anyhow!(
            "theme.{field}: '{value}' is not a colour (use #rrggbb, 0-255, or a name like 'blue')"
        )
    })
}

/// Like `parse_color`, but `none` means "not set".
fn parse_optional(field: &str, value: &str) -> Result<Option<Color>> {
    match value.trim().to_lowercase().as_str() {
        "none" | "transparent" | "" => Ok(None),
        _ => parse_color(field, value).map(Some),
    }
}

fn supports_truecolor() -> bool {
    std::env::var("COLORTERM").is_ok_and(|v| v == "truecolor" || v == "24bit")
}

/// Nearest xterm-256 palette entry (6x6x6 cube or grayscale ramp).
fn to_indexed(r: u8, g: u8, b: u8) -> u8 {
    let cube = |v: u8| -> u8 {
        if v < 48 {
            0
        } else if v < 115 {
            1
        } else {
            (v - 35) / 40
        }
    };
    let level = |c: u8| -> i32 { if c == 0 { 0 } else { 55 + 40 * i32::from(c) } };
    let (cr, cg, cb) = (cube(r), cube(g), cube(b));
    let dist = |a: (i32, i32, i32)| -> i32 {
        let (dr, dg, db) = (a.0 - i32::from(r), a.1 - i32::from(g), a.2 - i32::from(b));
        dr * dr + dg * dg + db * db
    };
    let cube_dist = dist((level(cr), level(cg), level(cb)));

    let avg = (u32::from(r) + u32::from(g) + u32::from(b)) / 3;
    let gray_i = (avg.saturating_sub(3) / 10).min(23) as u8;
    let gv = 8 + 10 * i32::from(gray_i);
    if dist((gv, gv, gv)) < cube_dist {
        232 + gray_i
    } else {
        16 + 36 * cr + 6 * cg + cb
    }
}

impl Theme {
    pub fn from_config(cfg: &ThemeConfig) -> Result<Self> {
        let mut t = preset(cfg.name.as_deref().unwrap_or("default"))
            .context("invalid [theme] in config")?;

        let set = |field: &str, v: &Option<String>, slot: &mut Color| -> Result<()> {
            if let Some(v) = v {
                *slot = parse_color(field, v)?;
            }
            Ok(())
        };
        set("text", &cfg.text, &mut t.text)?;
        set("text_dim", &cfg.text_dim, &mut t.text_dim)?;
        set("accent", &cfg.accent, &mut t.accent)?;
        set("border", &cfg.border, &mut t.border)?;
        set("border_focused", &cfg.border_focused, &mut t.border_focused)?;
        set("code", &cfg.code, &mut t.code)?;
        set("image", &cfg.image, &mut t.image)?;
        if let Some(v) = &cfg.bg {
            t.bg = parse_optional("bg", v)?;
        }
        if let Some(v) = &cfg.selection_bg {
            t.selection_bg = parse_optional("selection_bg", v)?;
        }
        if let Some(v) = &cfg.selection_fg {
            t.selection_fg = parse_optional("selection_fg", v)?;
        }

        t.truecolor = supports_truecolor();
        Ok(t)
    }

    /// Converts RGB colours to the 256-colour palette on terminals without truecolor.
    pub fn adapt(&self, c: Color) -> Color {
        match c {
            Color::Rgb(r, g, b) if !self.truecolor => Color::Indexed(to_indexed(r, g, b)),
            c => c,
        }
    }

    /// Whether the UI background is light, so email text colours can be filtered accordingly.
    pub fn is_light(&self) -> bool {
        match self.bg {
            Some(Color::Rgb(r, g, b)) => crate::ui::body::luminance(r, g, b) > 140.0,
            Some(Color::White | Color::Gray | Color::LightYellow) => true,
            _ => false,
        }
    }

    /// Base style painted over the whole screen.
    pub fn base(&self) -> Style {
        let mut s = Style::default().fg(self.adapt(self.text));
        if let Some(bg) = self.bg {
            s = s.bg(self.adapt(bg));
        }
        s
    }

    pub fn dim(&self) -> Style {
        Style::default().fg(self.adapt(self.text_dim))
    }

    pub fn accent(&self) -> Style {
        Style::default().fg(self.adapt(self.accent))
    }

    pub fn code(&self) -> Style {
        Style::default().fg(self.adapt(self.code))
    }

    pub fn image(&self) -> Style {
        Style::default().fg(self.adapt(self.image))
    }

    pub fn border_style(&self, focused: bool) -> Style {
        let c = if focused {
            self.border_focused
        } else {
            self.border
        };
        Style::default().fg(self.adapt(c))
    }

    pub fn selection(&self) -> Style {
        if self.selection_bg.is_none() && self.selection_fg.is_none() {
            return Style::default().add_modifier(Modifier::REVERSED);
        }
        let mut s = Style::default();
        if let Some(bg) = self.selection_bg {
            s = s.bg(self.adapt(bg));
        }
        if let Some(fg) = self.selection_fg {
            s = s.fg(self.adapt(fg));
        }
        s
    }

    /// (border, highlight) styles for a pane, depending on whether it has focus.
    pub fn pane_styles(&self, focused: bool) -> (Style, Style) {
        let highlight = if focused {
            self.selection()
        } else {
            Style::default().add_modifier(Modifier::UNDERLINED)
        };
        (self.border_style(focused), highlight)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_presets_resolve() {
        for name in preset_names() {
            let cfg = ThemeConfig {
                name: Some(name.into()),
                ..Default::default()
            };
            Theme::from_config(&cfg).unwrap();
        }
    }

    #[test]
    fn overrides_apply_and_bad_values_fail() {
        let cfg = ThemeConfig {
            name: Some("Catppuccin".into()),
            accent: Some("#ff0000".into()),
            bg: Some("none".into()),
            ..Default::default()
        };
        let t = Theme::from_config(&cfg).unwrap();
        assert_eq!(t.accent, Color::Rgb(255, 0, 0));
        assert_eq!(t.bg, None);

        let bad = ThemeConfig {
            accent: Some("not-a-colour".into()),
            ..Default::default()
        };
        assert!(Theme::from_config(&bad).is_err());
        let bad = ThemeConfig {
            name: Some("nope".into()),
            ..Default::default()
        };
        assert!(Theme::from_config(&bad).is_err());
    }

    #[test]
    fn indexed_fallback() {
        assert_eq!(to_indexed(0, 0, 0), 16);
        assert_eq!(to_indexed(255, 255, 255), 231);
        assert_eq!(to_indexed(255, 0, 0), 196);
    }

    #[test]
    fn latte_is_light() {
        let cfg = ThemeConfig {
            name: Some("catppuccin-latte".into()),
            ..Default::default()
        };
        assert!(Theme::from_config(&cfg).unwrap().is_light());
    }
}
