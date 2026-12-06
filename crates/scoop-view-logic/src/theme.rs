use serde::Deserialize;
use thiserror::Error;

pub const EMBEDDED_THEME_JSON: &str = include_str!("../../../resources/theme.json");

#[derive(Debug, Error)]
pub enum ThemeError {
    #[error("failed to parse theme.json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("invalid color literal: {0}")]
    InvalidColor(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub fn alpha_f32(self) -> f32 {
        self.a as f32 / 255.0
    }

    pub fn parse(input: &str) -> Result<Self, ThemeError> {
        let s = input.trim();
        if let Some(hex) = s.strip_prefix('#') {
            return match hex.len() {
                6 => {
                    let r = u8::from_str_radix(&hex[0..2], 16)
                        .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
                    let g = u8::from_str_radix(&hex[2..4], 16)
                        .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
                    let b = u8::from_str_radix(&hex[4..6], 16)
                        .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
                    Ok(Self::new(r, g, b, 255))
                }
                8 => {
                    let r = u8::from_str_radix(&hex[0..2], 16)
                        .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
                    let g = u8::from_str_radix(&hex[2..4], 16)
                        .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
                    let b = u8::from_str_radix(&hex[4..6], 16)
                        .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
                    let a = u8::from_str_radix(&hex[6..8], 16)
                        .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
                    Ok(Self::new(r, g, b, a))
                }
                _ => Err(ThemeError::InvalidColor(s.to_owned())),
            };
        }

        if let Some(inner) = s.strip_prefix("rgba(").and_then(|v| v.strip_suffix(')')) {
            let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
            if parts.len() != 4 {
                return Err(ThemeError::InvalidColor(s.to_owned()));
            }
            let r: u8 = parts[0]
                .parse()
                .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
            let g: u8 = parts[1]
                .parse()
                .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
            let b: u8 = parts[2]
                .parse()
                .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
            let a_f: f32 = parts[3]
                .parse()
                .map_err(|_| ThemeError::InvalidColor(s.to_owned()))?;
            let a = (a_f.clamp(0.0, 1.0) * 255.0).round() as u8;
            return Ok(Self::new(r, g, b, a));
        }

        Err(ThemeError::InvalidColor(s.to_owned()))
    }
}

/// Blends `fg` over opaque `bg` to produce an equivalent opaque surface color.
/// Prevents translucent stacking dark-bleed on Mica windows (Argus `on_card` technique).
pub fn premultiply_over(fg: ColorRgba, bg: ColorRgba) -> ColorRgba {
    let a = fg.alpha_f32();
    let inv = 1.0 - a;
    let r = (fg.r as f32 * a + bg.r as f32 * inv).round().clamp(0.0, 255.0) as u8;
    let g = (fg.g as f32 * a + bg.g as f32 * inv).round().clamp(0.0, 255.0) as u8;
    let b = (fg.b as f32 * a + bg.b as f32 * inv).round().clamp(0.0, 255.0) as u8;
    ColorRgba::new(r, g, b, 255)
}

/// Computes the residual alpha needed for a bottom 1px Fluent control accent border
/// overlaid on top of a uniform `stroke` border so the combined opacity matches `stroke_strong`.
/// Formula from Argus Guide §7.3: `a_rem = 1 - (1 - a_strong) / (1 - a_stroke)`.
pub fn control_edge_alpha(a_stroke: f32, a_strong: f32) -> f32 {
    if a_strong <= a_stroke || a_stroke >= 1.0 {
        return 0.0;
    }
    (1.0 - (1.0 - a_strong) / (1.0 - a_stroke)).clamp(0.0, 1.0)
}

#[derive(Debug, Deserialize)]
struct RawPalette {
    accent: String,
    on_accent: String,
    danger: String,
    on_danger: String,
    success: String,
    warning: String,
    ink: String,
    ink_2: String,
    ink_3: String,
    window_bg: String,
    layer: String,
    layer_strong: String,
    stroke: String,
    stroke_strong: String,
    control: String,
    control_hover: String,
    control_checked: String,
    hover: String,
    hover_strong: String,
    press: String,
    flyout: String,
    tip: String,
    scrim: String,
    scroll_thumb: String,
    scroll_thumb_hover: String,
    series_download: String,
    series_installed: String,
    series_update: String,
    series_bucket: String,
    series_cache: String,
}

#[derive(Debug, Deserialize)]
struct RawCatalog {
    light: RawPalette,
    dark: RawPalette,
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub accent: ColorRgba,
    pub on_accent: ColorRgba,
    pub danger: ColorRgba,
    pub on_danger: ColorRgba,
    pub success: ColorRgba,
    pub warning: ColorRgba,
    pub ink: ColorRgba,
    pub ink_2: ColorRgba,
    pub ink_3: ColorRgba,
    pub window_bg: ColorRgba,
    pub layer: ColorRgba,
    pub layer_strong: ColorRgba,
    pub stroke: ColorRgba,
    pub stroke_strong: ColorRgba,
    pub control: ColorRgba,
    pub control_hover: ColorRgba,
    pub control_checked: ColorRgba,
    pub hover: ColorRgba,
    pub hover_strong: ColorRgba,
    pub press: ColorRgba,
    pub flyout: ColorRgba,
    pub tip: ColorRgba,
    pub scrim: ColorRgba,
    pub scroll_thumb: ColorRgba,
    pub scroll_thumb_hover: ColorRgba,
    pub series_download: ColorRgba,
    pub series_installed: ColorRgba,
    pub series_update: ColorRgba,
    pub series_bucket: ColorRgba,
    pub series_cache: ColorRgba,
}

impl Palette {
    fn from_raw(raw: &RawPalette) -> Result<Self, ThemeError> {
        Ok(Self {
            accent: ColorRgba::parse(&raw.accent)?,
            on_accent: ColorRgba::parse(&raw.on_accent)?,
            danger: ColorRgba::parse(&raw.danger)?,
            on_danger: ColorRgba::parse(&raw.on_danger)?,
            success: ColorRgba::parse(&raw.success)?,
            warning: ColorRgba::parse(&raw.warning)?,
            ink: ColorRgba::parse(&raw.ink)?,
            ink_2: ColorRgba::parse(&raw.ink_2)?,
            ink_3: ColorRgba::parse(&raw.ink_3)?,
            window_bg: ColorRgba::parse(&raw.window_bg)?,
            layer: ColorRgba::parse(&raw.layer)?,
            layer_strong: ColorRgba::parse(&raw.layer_strong)?,
            stroke: ColorRgba::parse(&raw.stroke)?,
            stroke_strong: ColorRgba::parse(&raw.stroke_strong)?,
            control: ColorRgba::parse(&raw.control)?,
            control_hover: ColorRgba::parse(&raw.control_hover)?,
            control_checked: ColorRgba::parse(&raw.control_checked)?,
            hover: ColorRgba::parse(&raw.hover)?,
            hover_strong: ColorRgba::parse(&raw.hover_strong)?,
            press: ColorRgba::parse(&raw.press)?,
            flyout: ColorRgba::parse(&raw.flyout)?,
            tip: ColorRgba::parse(&raw.tip)?,
            scrim: ColorRgba::parse(&raw.scrim)?,
            scroll_thumb: ColorRgba::parse(&raw.scroll_thumb)?,
            scroll_thumb_hover: ColorRgba::parse(&raw.scroll_thumb_hover)?,
            series_download: ColorRgba::parse(&raw.series_download)?,
            series_installed: ColorRgba::parse(&raw.series_installed)?,
            series_update: ColorRgba::parse(&raw.series_update)?,
            series_bucket: ColorRgba::parse(&raw.series_bucket)?,
            series_cache: ColorRgba::parse(&raw.series_cache)?,
        })
    }

    /// Returns the opaque equivalent of `target` layered on top of `window_bg -> layer`.
    pub fn on_card(&self, target: ColorRgba) -> ColorRgba {
        let card = premultiply_over(self.layer, self.window_bg);
        premultiply_over(target, card)
    }

    /// Bottom edge color for Fluent control 3D depth effect.
    pub fn control_bottom_edge(&self) -> ColorRgba {
        let rem = control_edge_alpha(self.stroke.alpha_f32(), self.stroke_strong.alpha_f32());
        ColorRgba::new(
            self.stroke_strong.r,
            self.stroke_strong.g,
            self.stroke_strong.b,
            (rem * 255.0).round() as u8,
        )
    }
}

#[derive(Debug, Clone)]
pub struct ThemeCatalog {
    pub light: Palette,
    pub dark: Palette,
}

impl ThemeCatalog {
    pub fn load_embedded() -> Result<Self, ThemeError> {
        Self::from_json(EMBEDDED_THEME_JSON)
    }

    pub fn from_json(json: &str) -> Result<Self, ThemeError> {
        let raw: RawCatalog = serde_json::from_str(json)?;
        Ok(Self {
            light: Palette::from_raw(&raw.light)?,
            dark: Palette::from_raw(&raw.dark)?,
        })
    }

    pub fn palette(&self, dark: bool) -> &Palette {
        if dark { &self.dark } else { &self.light }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_theme_parses_cleanly() {
        let catalog = ThemeCatalog::load_embedded().expect("embedded theme.json must parse");
        assert_eq!(catalog.light.accent, ColorRgba::new(0x00, 0x67, 0xC0, 255));
        assert_eq!(catalog.dark.accent, ColorRgba::new(0x4C, 0xC2, 0xFF, 255));
        assert_eq!(catalog.dark.window_bg, ColorRgba::new(0x20, 0x20, 0x20, 255));
    }

    #[test]
    fn control_edge_alpha_matches_fluent_formula() {
        let rem = control_edge_alpha(0.075, 0.14);
        let combined = 1.0 - (1.0 - 0.075) * (1.0 - rem);
        assert!((combined - 0.14).abs() < 1e-5);
    }

    #[test]
    fn on_card_returns_opaque_color() {
        let catalog = ThemeCatalog::load_embedded().unwrap();
        let blended = catalog.dark.on_card(catalog.dark.layer_strong);
        assert_eq!(blended.a, 255);
        assert!(blended.r > catalog.dark.window_bg.r);
    }
}
