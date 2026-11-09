//! Colour themes: built-in presets plus per-colour overrides from `config.toml`.

mod color;
mod presets;

use anyhow::{Context, Result};
use ratatui::style::{Color, Modifier, Style};
use serde::Deserialize;

pub use color::luminance;

use color::{parse_color, parse_optional, supports_truecolor, to_indexed};
use presets::preset;

/// The `[theme]` table in `config.toml`. Every colour is optional and overrides the preset.
///
/// Colours are `#rrggbb`, a 0-255 palette index, or an ANSI name such as `blue` or `lightcyan`.
/// `bg`, `selection_bg` and `selection_fg` also accept `none`.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeConfig {
    /// Preset name, see `PRESETS`. Defaults to `default` (plain terminal colours).
    #[serde(default)]
    pub name: Option<String>,
    /// Background of the whole UI; `none` keeps the terminal's own (e.g. transparent).
    #[serde(default)]
    pub bg: Option<String>,
    /// Normal text.
    #[serde(default)]
    pub text: Option<String>,
    /// Hints, quotes and link numbers.
    #[serde(default)]
    pub text_dim: Option<String>,
    /// Unread counts and links.
    #[serde(default)]
    pub accent: Option<String>,
    #[serde(default)]
    pub border: Option<String>,
    #[serde(default)]
    pub border_focused: Option<String>,
    #[serde(default)]
    pub selection_bg: Option<String>,
    #[serde(default)]
    pub selection_fg: Option<String>,
    /// Code and preformatted text.
    #[serde(default)]
    pub code: Option<String>,
    /// Image placeholders in message bodies.
    #[serde(default)]
    pub image: Option<String>,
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
    pub(super) truecolor: bool,
}

impl Theme {
    pub fn from_config(cfg: &ThemeConfig) -> Result<Self> {
        let mut theme = preset(cfg.name.as_deref().unwrap_or("default"))
            .context("invalid [theme] in config")?;

        let set = |field: &str, value: &Option<String>, slot: &mut Color| -> Result<()> {
            if let Some(value) = value {
                *slot = parse_color(field, value)?;
            }
            Ok(())
        };
        set("text", &cfg.text, &mut theme.text)?;
        set("text_dim", &cfg.text_dim, &mut theme.text_dim)?;
        set("accent", &cfg.accent, &mut theme.accent)?;
        set("border", &cfg.border, &mut theme.border)?;
        set(
            "border_focused",
            &cfg.border_focused,
            &mut theme.border_focused,
        )?;
        set("code", &cfg.code, &mut theme.code)?;
        set("image", &cfg.image, &mut theme.image)?;
        if let Some(value) = &cfg.bg {
            theme.bg = parse_optional("bg", value)?;
        }
        if let Some(value) = &cfg.selection_bg {
            theme.selection_bg = parse_optional("selection_bg", value)?;
        }
        if let Some(value) = &cfg.selection_fg {
            theme.selection_fg = parse_optional("selection_fg", value)?;
        }

        theme.truecolor = supports_truecolor();
        Ok(theme)
    }

    /// Converts RGB colours to the 256-colour palette on terminals without truecolor.
    pub fn adapt(&self, color: Color) -> Color {
        match color {
            Color::Rgb(red, green, blue) if !self.truecolor => {
                Color::Indexed(to_indexed(red, green, blue))
            }
            color => color,
        }
    }

    /// Whether the UI background is light, so email text colours can be filtered accordingly.
    pub fn is_light(&self) -> bool {
        match self.bg {
            Some(Color::Rgb(red, green, blue)) => luminance(red, green, blue) > 140.0,
            Some(Color::White | Color::Gray | Color::LightYellow) => true,
            _ => false,
        }
    }

    /// Base style painted over the whole screen.
    pub fn base(&self) -> Style {
        let mut style = Style::default().fg(self.adapt(self.text));
        if let Some(bg) = self.bg {
            style = style.bg(self.adapt(bg));
        }
        style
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
        let color = if focused {
            self.border_focused
        } else {
            self.border
        };
        Style::default().fg(self.adapt(color))
    }

    pub fn selection(&self) -> Style {
        if self.selection_bg.is_none() && self.selection_fg.is_none() {
            return Style::default().add_modifier(Modifier::REVERSED);
        }
        let mut style = Style::default();
        if let Some(bg) = self.selection_bg {
            style = style.bg(self.adapt(bg));
        }
        if let Some(fg) = self.selection_fg {
            style = style.fg(self.adapt(fg));
        }
        style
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
    use super::presets::preset_names;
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
        let theme = Theme::from_config(&cfg).unwrap();
        assert_eq!(theme.accent, Color::Rgb(255, 0, 0));
        assert_eq!(theme.bg, None);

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
