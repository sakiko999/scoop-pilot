//! GPUI provides logical window bounds and rasterizes them at the display DPI.
//! Only text and the space it needs follow the separate accessibility setting.
use gpui::{App, Pixels, Rems, Window, px, rems};

const BASE: f32 = 16.;

/// Express a design font size or line height relative to the window's root em.
pub(crate) fn text_px(size: f32) -> Rems {
    rems(size / BASE)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TextScale(f32);

impl Default for TextScale {
    fn default() -> Self {
        Self::new(1.)
    }
}

impl TextScale {
    pub fn new(factor: f64) -> Self {
        if factor.is_finite() {
            Self(factor.clamp(1., 2.25) as f32)
        } else {
            Self::default()
        }
    }

    pub fn apply(self, cx: &mut App) {
        gpui_component::Theme::update(cx, |theme| {
            theme.font_size = px(self.scaled(BASE));
            theme.mono_font_size = px(self.scaled(13.));
        });
    }

    pub fn scaled(self, size: f32) -> f32 {
        size * self.0
    }

    /// How much text fits in an existing logical space at the new font size.
    pub fn capacity(self, available: f32) -> f32 {
        available / self.0
    }

    /// Grow the text portion of a control while keeping its padding and icons fixed.
    pub fn extent(self, original: f32, text: f32) -> Pixels {
        px((original + text * (self.0 - 1.)).ceil())
    }

    pub fn control(self, height: f32) -> Pixels {
        self.extent(height, 21.)
    }
}

/// One shared calculation for the navigation rail and the content beside it.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    pub width: f32,
    pub height: f32,
    pub rail: f32,
    pub labels: bool,
    pub content: f32,
    pub scale: TextScale,
}

impl Layout {
    fn new(width: f32, height: f32, scale: TextScale, zh: bool) -> Self {
        let labels = height >= 400. + scale.scaled(160.) && scale.capacity(width) >= 655.;
        let rail = if labels {
            f32::from(scale.extent(78., if zh { 38. } else { 60. }))
        } else {
            56.
        };
        Self {
            width,
            height,
            rail,
            labels,
            content: (width - rail - 1.).max(0.),
            scale,
        }
    }

    /// Reserve enough vertical space for a package even when selecting a batch.
    pub fn short(self) -> bool {
        self.height < 280. + self.scale.scaled(120.)
    }

    pub fn has_status_bar(self) -> bool {
        !self.short() && self.height >= f32::from(self.scale.control(440.))
    }

    pub fn title_height(self) -> Pixels {
        self.scale.control(if self.short() { 45. } else { 56. })
    }

    pub fn capacity(self) -> f32 {
        self.scale.capacity(self.content)
    }
}

impl crate::Pilot {
    pub(crate) fn layout(&self, window: &Window) -> Layout {
        let size = window.viewport_size();
        Layout::new(
            size.width.into(),
            size.height.into(),
            self.text_scale,
            self.zh(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessible_text_uses_one_absolute_factor_and_fixed_padding() {
        for (value, base, height) in [
            (1., 16., 32.),
            (1.25, 20., 38.),
            (1.5, 24., 43.),
            (2., 32., 53.),
            (2.25, 36., 59.),
        ] {
            let scale = TextScale::new(value);
            assert_eq!(scale.scaled(BASE), base);
            assert_eq!(text_px(14.).to_pixels(px(base)), px(14. * value as f32));
            assert_eq!(scale.control(32.), px(height));
            assert_eq!(scale.capacity(scale.scaled(276.)), 276.);
        }
    }

    #[test]
    fn bad_platform_readings_do_not_invalidate_layout() {
        for value in [0., -1., f64::NAN, f64::INFINITY] {
            assert_eq!(TextScale::new(value), TextScale::default());
        }
        assert_eq!(TextScale::new(100.), TextScale::new(2.25));
    }

    #[test]
    fn narrow_windows_keep_space_for_content_at_any_scale() {
        for zh in [false, true] {
            for size in [1., 1.25, 1.5, 1.75, 2., 2.25] {
                let scale = TextScale::new(size);
                let small = Layout::new(640., 400., scale, zh);
                assert!(!small.labels);
                assert!(small.capacity() >= 250.);
                assert!(small.title_height() > scale.control(35.));
                let rows = small.height
                    - f32::from(small.title_height())
                    - f32::from(scale.control(60.))
                    - f32::from(scale.control(35.));
                assert!(rows >= f32::from(scale.extent(32., 19.) + scale.extent(59., 43.)));
                let normal = Layout::new(1920., 1080., scale, zh);
                assert!(normal.labels);
                assert_eq!(normal.rail + normal.content + 1., normal.width);
            }
        }
    }
}
