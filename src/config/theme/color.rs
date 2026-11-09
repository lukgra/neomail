//! Colour parsing and terminal capability fallbacks.

use std::str::FromStr;

use anyhow::Result;
use ratatui::style::Color;

/// Perceived brightness of an RGB colour, 0.0 (black) to 255.0 (white).
pub fn luminance(red: u8, green: u8, blue: u8) -> f32 {
    0.2126 * red as f32 + 0.7152 * green as f32 + 0.0722 * blue as f32
}

pub(super) fn parse_color(field: &str, value: &str) -> Result<Color> {
    Color::from_str(value.trim()).map_err(|_| {
        anyhow::anyhow!(
            "theme.{field}: '{value}' is not a colour (use #rrggbb, 0-255, or a name like 'blue')"
        )
    })
}

/// Like `parse_color`, but `none` means "not set".
pub(super) fn parse_optional(field: &str, value: &str) -> Result<Option<Color>> {
    match value.trim().to_lowercase().as_str() {
        "none" | "transparent" | "" => Ok(None),
        _ => parse_color(field, value).map(Some),
    }
}

pub(super) fn supports_truecolor() -> bool {
    std::env::var("COLORTERM").is_ok_and(|term| term == "truecolor" || term == "24bit")
}

/// Nearest xterm-256 palette entry (6x6x6 cube or grayscale ramp).
pub(super) fn to_indexed(red: u8, green: u8, blue: u8) -> u8 {
    let cube = |channel: u8| -> u8 {
        if channel < 48 {
            0
        } else if channel < 115 {
            1
        } else {
            (channel - 35) / 40
        }
    };
    let level = |step: u8| -> i32 {
        if step == 0 {
            0
        } else {
            55 + 40 * i32::from(step)
        }
    };
    let (cube_red, cube_green, cube_blue) = (cube(red), cube(green), cube(blue));
    let dist = |candidate: (i32, i32, i32)| -> i32 {
        let (delta_red, delta_green, delta_blue) = (
            candidate.0 - i32::from(red),
            candidate.1 - i32::from(green),
            candidate.2 - i32::from(blue),
        );
        delta_red * delta_red + delta_green * delta_green + delta_blue * delta_blue
    };
    let cube_dist = dist((level(cube_red), level(cube_green), level(cube_blue)));

    let avg = (u32::from(red) + u32::from(green) + u32::from(blue)) / 3;
    let gray_index = (avg.saturating_sub(3) / 10).min(23) as u8;
    let gray_level = 8 + 10 * i32::from(gray_index);
    if dist((gray_level, gray_level, gray_level)) < cube_dist {
        232 + gray_index
    } else {
        16 + 36 * cube_red + 6 * cube_green + cube_blue
    }
}
