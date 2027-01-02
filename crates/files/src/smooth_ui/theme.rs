//! Live Smooth Desktop theme, glass mode, wallpaper screens, font, and motion loader.
use smooth_compose::{Backdrop, Bitmap};
use super::popup::{MenuBackdrop, MenuWall};
use smooth_motion::{Motion, Speed, Style as MotionStyle};
use smooth_shapes::color::{rgb, Color, Palette};
use std::rc::Rc;
use winrust_common::home;
use smooth_platform::{util, wallpaper};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassMode {
    Live,
    Wallpaper,
    Solid,
}

#[derive(Clone)]
pub struct WallScreen {
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub bitmap: Rc<Bitmap>,
}

#[derive(Clone)]
pub struct SmoothTheme {
    pub palette: Palette,
    pub mode: GlassMode,
    pub font: String,
    pub locale: String,
    pub motion: Motion,
    pub shadow_strength: f32,
    pub square: bool,
}

impl SmoothTheme {
    pub fn load() -> Self {
        winrust_common::style::reload();
        let look = smooth_core::config::Config::load(&util::data_dir().join("config.toml")).look;
        let (dark, accent, tint, mode, lang) = match home::look() {
            Some(l) => {
                let [r, g, b, _] = l.accent.to_le_bytes().map(u32::from);
                let accent = rgb((r << 16) | (g << 8) | b);
                (!l.light, accent, l.tint.clamp(0.3, 0.95), if !l.clear { GlassMode::Solid } else if look.glass == smooth_core::config::Glass::Wallpaper { GlassMode::Wallpaper } else { GlassMode::Live }, l.lang)
            }
            None => {
                let p = winrust_common::style::pal();
                let [r, g, b, _] = p.accent.to_le_bytes().map(u32::from);
                let light = winrust_common::style::style().light();
                (!light, rgb((r << 16) | (g << 8) | b), 0.72, GlassMode::Solid, winrust_common::lang())
            }
        };
        let palette = Palette::new(dark, accent, tint);
        let font = look.font;
        let locale = match lang {
            winrust_common::Lang::En => "en-US",
            winrust_common::Lang::Ru => "ru-RU",
            winrust_common::Lang::Ja => "ja-JP",
            winrust_common::Lang::Pt => "pt-BR",
            winrust_common::Lang::Zh => "zh-CN",
            winrust_common::Lang::ZhTw => "zh-TW",
            winrust_common::Lang::Cs => "cs-CZ",
            winrust_common::Lang::Es => "es-ES",
            winrust_common::Lang::De => "de-DE",
            winrust_common::Lang::Fr => "fr-FR",
            winrust_common::Lang::Tr => "tr-TR",
            winrust_common::Lang::Ko => "ko-KR",
            winrust_common::Lang::Uk => "uk-UA",
            winrust_common::Lang::Ar => "ar-SA",
            winrust_common::Lang::Pl => "pl-PL",
        }
        .to_string();
        let motion = Motion {
            style: match look.style {
                smooth_core::config::MotionStyle::Calm => MotionStyle::Calm,
                _ => MotionStyle::Springy,
            },
            speed: match look.speed {
                smooth_core::config::MotionSpeed::Normal => Speed::Normal,
                smooth_core::config::MotionSpeed::Relaxed => Speed::Relaxed,
                smooth_core::config::MotionSpeed::Snappy => Speed::Snappy,
            },
            reduced: !util::system_look().animations,
        };
        let shadow_strength = if dark { 1.0 } else { 0.55 };
        Self { palette, mode, font, locale, motion, shadow_strength, square: home::look().is_some_and(|l| l.square) }
    }

    pub fn menu_backdrop(&self, walls: &[WallScreen]) -> MenuBackdrop {
        match self.mode {
            GlassMode::Live => MenuBackdrop::Live,
            GlassMode::Wallpaper if !walls.is_empty() => MenuBackdrop::Wallpaper(
                walls
                    .iter()
                    .map(|w| MenuWall { at: w.at, size: w.size, bitmap: w.bitmap.clone() })
                    .collect(),
            ),
            GlassMode::Wallpaper | GlassMode::Solid => MenuBackdrop::Solid,
        }
    }

    /// Accent color for subtle selection fills that never turn opaque/muddy.
    pub fn selection_bg(&self, hot: bool) -> Color {
        if self.palette.dark {
            self.palette.accent.alpha(if hot { 0.28 } else { 0.22 })
        } else {
            self.palette.accent.alpha(if hot { 0.18 } else { 0.13 })
        }
    }

    /// Subtle translucent pill surface matching Smooth Desktop cards.
    pub fn surface_pill(&self, focused: bool) -> Color {
        if focused { self.palette.raised } else { self.palette.well }
    }

    /// Fall back to solid when Windows reports no screens.
    pub fn effective_mode(&self, has_walls: bool) -> GlassMode {
        if self.mode == GlassMode::Wallpaper && !has_walls {
            GlassMode::Solid
        } else {
            self.mode
        }
    }

    pub fn backdrop_for(&self, wall_brush: Option<windows::UI::Composition::CompositionBrush>) -> Backdrop {
        match (self.mode, wall_brush) {
            (GlassMode::Live, _) => Backdrop::Live,
            (GlassMode::Wallpaper, Some(b)) => Backdrop::Wallpaper(b),
            _ => Backdrop::Solid,
        }
    }
}

/// The trial shell does not write wallpaper files. Use the bar's per-monitor crop and blur directly.
#[derive(Default)]
pub struct WallCache {
    screens: Vec<WallScreen>,
}

impl WallCache {
    pub fn refresh(&mut self, mode: GlassMode) {
        if mode != GlassMode::Wallpaper {
            self.screens.clear();
        } else if self.screens.is_empty() {
            self.screens = util::monitors().into_iter().map(|m| {
                let p = wallpaper::blurred(m.x, m.y, m.w, m.h);
                WallScreen { at: (m.x, m.y), size: (m.w, m.h), bitmap: Bitmap::new(p.w, p.h, p.bgra) }
            }).collect();
        }
    }

    pub fn screens(&self) -> &[WallScreen] {
        &self.screens
    }

    /// Finds the screen containing `(x, y)` (or the first screen).
    pub fn for_point(&self, x: i32, y: i32) -> Option<&WallScreen> {
        self.screens
            .iter()
            .find(|s| x >= s.at.0 && y >= s.at.1 && x < s.at.0 + s.size.0 && y < s.at.1 + s.size.1)
            .or_else(|| self.screens.first())
    }
}

/// Shared color helper to convert WinRust COLORREF (`0x00BBGGRR`) to `smooth_shapes::color::Color`.
pub fn color_from_colorref(c: u32) -> Color {
    let [r, g, b, _] = c.to_le_bytes().map(u32::from);
    rgb((r << 16) | (g << 8) | b)
}
