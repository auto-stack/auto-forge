//! AutoUI Design Tokens & Style DSL adapter for AutoForge Studio.
//!
//! Consumes `auto_ui_compiler::design_tokens` (`registry`, `theme_package`, `theme_tree`)
//! and `auto_ui_compiler::style` (`Style`, `StyleClass`, `Color`) as the single source of truth
//! for semantic colors, component button/panel/input styles, syntax-highlight adaptation,
//! and product `.at` `style:` attribute rendering.

use auto_ui_compiler::design_tokens::registry::{self, TokenName};
use auto_ui_compiler::design_tokens::theme_package::{
    verify_theme_package, ThemePackageExpectation,
};
use auto_ui_compiler::design_tokens::theme_tree::{
    collect_named_themes, compose_mode, resolve_rgb as resolve_tree_rgb, Tree,
};
use auto_ui_compiler::style::{Color as StyleColor, SizeValue, Style, StyleClass};
use iced::widget::{button, container, text_editor, text_input};
use iced::{Alignment, Background, Border, Color, Padding};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const OFFICIAL_THEMES_AT: &str = include_str!("../../../../auto-ui/packages/themes/themes.at");

pub const STUDIO_THEME_FAMILIES: &[&str] = &["stella", "Auto", "Solarized", "scaffold", "zinc"];
pub const STUDIO_THEME_MODES: &[&str] = &["dark", "light", "system"];

/// Supported AutoUI theme families in Studio & Product UIs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeFamily {
    Stella,
    Auto,
    Solarized,
    Scaffold,
    Zinc,
}

impl ThemeFamily {
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "solarized" => Self::Solarized,
            "scaffold" => Self::Scaffold,
            "zinc" => Self::Zinc,
            _ => Self::Stella,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stella => "stella",
            Self::Auto => "Auto",
            Self::Solarized => "Solarized",
            Self::Scaffold => "scaffold",
            Self::Zinc => "zinc",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Stella => Self::Auto,
            Self::Auto => Self::Solarized,
            Self::Solarized => Self::Scaffold,
            Self::Scaffold => Self::Zinc,
            Self::Zinc => Self::Stella,
        }
    }
}

/// Supported theme appearance modes matching AutoUI `theme_policy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    System,
}

impl ThemeMode {
    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "light" => Self::Light,
            "system" => Self::System,
            _ => Self::Dark,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    pub fn next_toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light | Self::System => Self::Dark,
        }
    }

    pub fn is_dark(self) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => detect_system_dark_mode(),
        }
    }
}

fn detect_system_dark_mode() -> bool {
    if let Ok(override_val) = std::env::var("AUTOFORGE_SYSTEM_THEME") {
        return !override_val.eq_ignore_ascii_case("light");
    }
    #[cfg(target_os = "windows")]
    {
        // Default to dark if registry query unavailable so headless tests stay deterministic.
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        true
    }
}

fn official_package_trees(
) -> &'static BTreeMap<String, auto_ui_compiler::design_tokens::theme_tree::ThemeTree> {
    static TREES: OnceLock<
        BTreeMap<String, auto_ui_compiler::design_tokens::theme_tree::ThemeTree>,
    > = OnceLock::new();
    TREES.get_or_init(|| {
        let expect = ThemePackageExpectation {
            owner: "auto-ui",
            package: "themes",
            version: "0.2.0",
            schema: 1,
        };
        let manifest_pkg =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../auto-ui/packages/themes");
        if manifest_pkg.is_dir() {
            if let Ok(verified) = verify_theme_package(&manifest_pkg, &expect) {
                return verified.trees;
            }
        }
        collect_named_themes(Path::new("themes.at"), OFFICIAL_THEMES_AT).unwrap_or_default()
    })
}

fn srgb_channel_to_linear(c: u8) -> f32 {
    let u = c as f32 / 255.0;
    if u <= 0.04045 {
        u / 12.92
    } else {
        ((u + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_channel_to_srgb_u8(c: f32) -> u8 {
    let u = if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (u.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn srgb_rgb8(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(
        srgb_channel_to_linear(r),
        srgb_channel_to_linear(g),
        srgb_channel_to_linear(b),
    )
}

pub fn iced_to_srgb8(c: Color) -> (u8, u8, u8) {
    (
        linear_channel_to_srgb_u8(c.r),
        linear_channel_to_srgb_u8(c.g),
        linear_channel_to_srgb_u8(c.b),
    )
}

fn rgb_to_iced((r, g, b): (u8, u8, u8)) -> Color {
    srgb_rgb8(r, g, b)
}

pub fn relative_luminance(c: Color) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

pub fn contrast_fg_on(bg: Color) -> Color {
    if relative_luminance(bg) > 0.25 {
        srgb_rgb8(24, 24, 27)
    } else {
        srgb_rgb8(248, 250, 252)
    }
}

fn mix_color(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

fn with_alpha(c: Color, alpha: f32) -> Color {
    Color::from_rgba(c.r, c.g, c.b, alpha.clamp(0.0, 1.0))
}

/// Resolved semantic colors from AutoUI Design Tokens for a `(family, mode)` pair.
#[derive(Clone, Debug)]
pub struct ResolvedThemeTokens {
    pub family: ThemeFamily,
    pub mode: ThemeMode,
    pub is_dark: bool,
    pub background: Color,
    pub foreground: Color,
    pub card: Color,
    pub card_foreground: Color,
    pub popover: Color,
    pub popover_foreground: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub secondary: Color,
    pub secondary_foreground: Color,
    pub muted: Color,
    pub muted_foreground: Color,
    pub accent: Color,
    pub accent_foreground: Color,
    pub destructive: Color,
    pub destructive_foreground: Color,
    pub border: Color,
    pub input: Color,
    pub ring: Color,
    pub success: Color,
    pub warning: Color,
    pub info: Color,
    pub error: Color,
}

impl ResolvedThemeTokens {
    pub fn resolve(family_name: &str, mode_name: &str) -> Self {
        let family = ThemeFamily::from_name(family_name);
        let mode = ThemeMode::from_name(mode_name);
        let is_dark = mode.is_dark();

        let composed_tree: Option<Tree> = match family {
            ThemeFamily::Auto | ThemeFamily::Solarized => official_package_trees()
                .get(family.as_str())
                .and_then(|t| compose_mode(t, is_dark).ok()),
            ThemeFamily::Stella | ThemeFamily::Scaffold | ThemeFamily::Zinc => None,
        };

        let builtin_spec = match family {
            ThemeFamily::Stella => registry::builtin("stella"),
            ThemeFamily::Scaffold => registry::builtin("scaffold"),
            ThemeFamily::Zinc => registry::builtin("zinc"),
            ThemeFamily::Auto | ThemeFamily::Solarized => registry::builtin("scaffold"),
        }
        .expect("builtin AutoUI theme must exist");

        let pick = |tok: TokenName, fallback: (u8, u8, u8)| -> Color {
            let rgb = composed_tree
                .as_ref()
                .and_then(|tree| resolve_tree_rgb(tree, tok))
                .or_else(|| registry::resolve_rgb(builtin_spec, tok, is_dark))
                .unwrap_or(fallback);
            rgb_to_iced(rgb)
        };

        let background = pick(
            TokenName::Background,
            if is_dark {
                (20, 26, 41)
            } else {
                (245, 241, 232)
            },
        );
        let foreground = pick(
            TokenName::Foreground,
            if is_dark {
                (248, 250, 252)
            } else {
                (24, 24, 27)
            },
        );
        let card = pick(
            TokenName::Card,
            if is_dark {
                (28, 35, 53)
            } else {
                (255, 255, 255)
            },
        );
        let card_foreground = pick(
            TokenName::CardForeground,
            if is_dark {
                (248, 250, 252)
            } else {
                (24, 24, 27)
            },
        );
        let popover = pick(
            TokenName::Popover,
            if is_dark {
                (28, 35, 53)
            } else {
                (255, 255, 255)
            },
        );
        let popover_foreground = pick(
            TokenName::PopoverForeground,
            if is_dark {
                (248, 250, 252)
            } else {
                (24, 24, 27)
            },
        );
        let primary = pick(TokenName::Primary, (99, 102, 241));
        let primary_foreground = pick(TokenName::PrimaryForeground, (255, 255, 255));
        let secondary = pick(
            TokenName::Secondary,
            if is_dark {
                (40, 48, 70)
            } else {
                (244, 244, 245)
            },
        );
        let secondary_foreground = pick(
            TokenName::SecondaryForeground,
            if is_dark {
                (248, 250, 252)
            } else {
                (24, 24, 27)
            },
        );
        let muted = pick(
            TokenName::Muted,
            if is_dark {
                (34, 42, 62)
            } else {
                (244, 244, 245)
            },
        );
        let muted_foreground = pick(
            TokenName::MutedForeground,
            if is_dark {
                (161, 161, 170)
            } else {
                (113, 113, 122)
            },
        );
        let accent = pick(
            TokenName::Accent,
            if is_dark {
                (48, 58, 84)
            } else {
                (244, 244, 245)
            },
        );
        let accent_foreground = pick(
            TokenName::AccentForeground,
            if is_dark {
                (248, 250, 252)
            } else {
                (24, 24, 27)
            },
        );
        let destructive = pick(TokenName::Destructive, (220, 38, 38));
        let destructive_foreground = pick(TokenName::DestructiveForeground, (250, 250, 250));
        let border = pick(
            TokenName::Border,
            if is_dark {
                (56, 68, 96)
            } else {
                (228, 228, 231)
            },
        );
        let input = pick(
            TokenName::Input,
            if is_dark {
                (56, 68, 96)
            } else {
                (228, 228, 231)
            },
        );
        let ring = pick(TokenName::Ring, (99, 102, 241));
        let success = pick(TokenName::Success, (34, 197, 94));
        let warning = pick(TokenName::Warning, (234, 179, 8));
        let info = pick(TokenName::Info, (59, 130, 246));
        let error = pick(TokenName::Error, (239, 68, 68));

        Self {
            family,
            mode,
            is_dark,
            background,
            foreground,
            card,
            card_foreground,
            popover,
            popover_foreground,
            primary,
            primary_foreground,
            secondary,
            secondary_foreground,
            muted,
            muted_foreground,
            accent,
            accent_foreground,
            destructive,
            destructive_foreground,
            border,
            input,
            ring,
            success,
            warning,
            info,
            error,
        }
    }

    /// Only the host's default skin gets the Forge palette. A project that
    /// requests Stella must still receive the exact AutoUI theme it declared.
    pub fn studio(family: &str, mode: &str) -> Self {
        let mut t = Self::resolve(family, mode);
        if t.family != ThemeFamily::Stella {
            return t;
        }
        let pair = |dark: u32, light: u32| {
            let rgb = if t.is_dark { dark } else { light };
            srgb_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
        };
        t.background = pair(0x14151b, 0xf5f5fa);
        t.foreground = pair(0xf6f6fc, 0x1b1b28);
        t.card = pair(0x22232d, 0xffffff);
        t.card_foreground = t.foreground;
        t.popover = t.card;
        t.popover_foreground = t.foreground;
        t.primary = pair(0xafa6ff, 0x5942bf);
        t.primary_foreground = pair(0x16132b, 0xffffff);
        t.secondary = pair(0x2b2c37, 0xf3f3f9);
        t.secondary_foreground = t.foreground;
        t.muted = pair(0x333441, 0xe9e9f3);
        t.muted_foreground = pair(0xb5b6cb, 0x5a5a73);
        t.accent = pair(0x474461, 0xded9fd);
        t.accent_foreground = t.foreground;
        t.border = pair(0x454654, 0xd3d3e2);
        t.input = pair(0x606171, 0xa2a3b5);
        t.ring = pair(0xb6a6ff, 0x6143d5);
        t.error = pair(0xff949f, 0xaa1d39);
        t.success = pair(0x69e6b7, 0x006c4a);
        t.info = pair(0xa7c8ff, 0x2c50a5);
        t
    }

    pub fn studio_default() -> Self {
        Self::studio("stella", "dark")
    }

    pub fn product_default(theme_hint: Option<&str>, mode_hint: Option<&str>) -> Self {
        match theme_hint.map(str::trim).filter(|s| !s.is_empty()) {
            Some(hint) => {
                let lower = hint.to_ascii_lowercase();
                if matches!(
                    lower.as_str(),
                    "stella" | "auto" | "solarized" | "scaffold" | "zinc"
                ) {
                    Self::resolve(hint, mode_hint.unwrap_or("light"))
                } else {
                    Self::resolve("scaffold", mode_hint.unwrap_or("light"))
                }
            }
            None => Self::resolve("scaffold", mode_hint.unwrap_or("light")),
        }
    }

    pub fn iced_theme(&self) -> iced::Theme {
        let palette = iced::theme::Palette {
            background: self.background,
            text: self.foreground,
            primary: self.primary,
            success: self.success,
            warning: self.warning,
            danger: self.destructive,
        };
        iced::Theme::Custom(Arc::new(iced::theme::Custom::new(
            format!("AutoUI-{}-{}", self.family.as_str(), self.mode.as_str()),
            palette,
        )))
    }

    pub fn panel_bg(&self) -> Color {
        with_alpha(self.card, 0.96)
    }

    pub fn toolbar_bg(&self) -> Color {
        mix_color(self.card, self.background, 0.12)
    }

    pub fn code_bg(&self) -> Color {
        if self.is_dark {
            mix_color(self.background, Color::BLACK, 0.28)
        } else {
            mix_color(self.card, self.muted, 0.35)
        }
    }

    fn elevated(&self, bg: Color, fg: Color, radius: f32) -> container::Style {
        container::Style {
            background: Some(Background::Color(bg)),
            text_color: Some(fg),
            border: Border {
                color: self.border,
                width: 1.0,
                radius: radius.into(),
            },
            shadow: iced::Shadow {
                color: with_alpha(Color::BLACK, if self.is_dark { 0.34 } else { 0.17 }),
                offset: iced::Vector::new(0., 5.),
                blur_radius: 16.,
            },
            ..Default::default()
        }
    }

    pub fn surface_toolbar(&self) -> container::Style {
        self.elevated(self.toolbar_bg(), self.foreground, 12.)
    }

    pub fn surface_panel(&self) -> container::Style {
        self.elevated(self.card, self.card_foreground, 14.)
    }

    pub fn surface_card(&self) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.card)),
            text_color: Some(self.card_foreground),
            border: Border {
                color: self.border,
                width: 1.2,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn surface_popover(&self) -> container::Style {
        self.elevated(self.popover, self.popover_foreground, 14.)
    }

    pub(crate) fn quiet_button(&self, status: button::Status) -> button::Style {
        button::Style {
            background: match status {
                button::Status::Hovered => Some(self.muted.into()),
                button::Status::Pressed => Some(self.accent.into()),
                _ => None,
            },
            text_color: self.foreground,
            border: Border::default().rounded(7),
            ..Default::default()
        }
    }

    pub fn surface_muted_banner(&self, tone: Color) -> container::Style {
        let bg = mix_color(self.card, tone, if self.is_dark { 0.24 } else { 0.14 });
        container::Style {
            background: Some(Background::Color(bg)),
            text_color: Some(self.foreground),
            border: Border {
                color: tone,
                width: 1.4,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn surface_code_frame(&self) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.code_bg())),
            text_color: Some(self.foreground),
            border: Border {
                color: self.border,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn surface_badge(&self) -> container::Style {
        container::Style {
            background: Some(Background::Color(self.muted)),
            text_color: Some(self.muted_foreground),
            border: Border {
                color: self.border,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn button_primary_style(&self, status: button::Status) -> button::Style {
        let base = self.primary;
        let bg = match status {
            button::Status::Hovered => mix_color(base, self.primary_foreground, 0.12),
            button::Status::Pressed => mix_color(base, Color::BLACK, 0.15),
            button::Status::Active | button::Status::Disabled => base,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: self.primary_foreground,
            border: Border {
                color: mix_color(self.primary, self.ring, 0.5),
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn button_secondary_style(&self, status: button::Status) -> button::Style {
        let base = self.secondary;
        let bg = match status {
            button::Status::Hovered => mix_color(base, self.accent, 0.5),
            button::Status::Pressed => mix_color(base, self.background, 0.25),
            button::Status::Active | button::Status::Disabled => base,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: self.secondary_foreground,
            border: Border {
                color: self.border,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn button_destructive_style(&self, status: button::Status) -> button::Style {
        let base = self.destructive;
        let bg = match status {
            button::Status::Hovered => mix_color(base, Color::WHITE, 0.12),
            button::Status::Pressed => mix_color(base, Color::BLACK, 0.15),
            button::Status::Active | button::Status::Disabled => base,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: self.destructive_foreground,
            border: Border {
                color: self.error,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn button_tab_style(&self, active: bool, status: button::Status) -> button::Style {
        if active {
            self.button_primary_style(status)
        } else {
            self.button_secondary_style(status)
        }
    }

    pub fn text_input_style(&self, status: text_input::Status) -> text_input::Style {
        let focused = matches!(status, text_input::Status::Focused { .. });
        let bg = if focused {
            mix_color(self.card, self.background, 0.35)
        } else {
            self.code_bg()
        };
        text_input::Style {
            background: Background::Color(bg),
            border: Border {
                color: if focused { self.ring } else { self.input },
                width: if focused { 1.4 } else { 1.0 },
                radius: 6.0.into(),
            },
            icon: self.muted_foreground,
            placeholder: self.muted_foreground,
            value: self.foreground,
            selection: with_alpha(self.primary, 0.35),
        }
    }

    pub fn text_editor_style(&self, status: text_editor::Status) -> text_editor::Style {
        let focused = matches!(status, text_editor::Status::Focused { .. });
        text_editor::Style {
            background: Background::Color(self.code_bg()),
            border: Border {
                color: if focused { self.ring } else { self.border },
                width: if focused { 1.4 } else { 1.0 },
                radius: 6.0.into(),
            },
            placeholder: self.muted_foreground,
            value: self.foreground,
            selection: with_alpha(self.primary, 0.35),
        }
    }

    /// Resolve an AutoUI `style::Color` against this theme's Design Tokens.
    pub fn resolve_style_color(&self, color: &StyleColor) -> Color {
        match color {
            StyleColor::Primary => self.primary,
            StyleColor::Secondary => self.secondary,
            StyleColor::Background => self.background,
            StyleColor::Surface => self.card,
            StyleColor::Popover => self.popover,
            StyleColor::PopoverForeground => self.popover_foreground,
            StyleColor::Muted => self.muted,
            StyleColor::Error => self.error,
            StyleColor::Destructive => self.destructive,
            StyleColor::Warning => self.warning,
            StyleColor::Success => self.success,
            StyleColor::Info => self.info,
            StyleColor::OnPrimary => self.primary_foreground,
            StyleColor::OnSecondary => self.secondary_foreground,
            StyleColor::Accent => self.accent,
            StyleColor::OnAccent => self.accent_foreground,
            StyleColor::OnBackground => self.foreground,
            StyleColor::OnSurface => self.card_foreground,
            StyleColor::OnDestructive => self.destructive_foreground,
            StyleColor::Border => self.border,
            StyleColor::Rgba { r, g, b, a } => Color::from_rgba(
                srgb_channel_to_linear(*r),
                srgb_channel_to_linear(*g),
                srgb_channel_to_linear(*b),
                *a as f32 / 255.0,
            ),
            other => {
                let (r, g, b) = other.to_rgb8();
                srgb_rgb8(r, g, b)
            }
        }
    }
}

/// Box + text styling parsed from an AutoUI `style: "..."` string using `auto-ui-compiler`.
#[derive(Clone, Debug, Default)]
pub struct AutoUiBoxStyle {
    pub bg: Option<Color>,
    pub text_color: Option<Color>,
    pub border_color: Option<Color>,
    pub border_width: Option<f32>,
    pub radius: Option<f32>,
    pub padding: Option<Padding>,
    pub gap: Option<f32>,
    pub text_size: Option<f32>,
    pub fill_width: bool,
    pub fill_height: bool,
    pub align_center: bool,
}

impl AutoUiBoxStyle {
    pub fn from_class_str(raw: Option<&str>, tokens: &ResolvedThemeTokens) -> Self {
        let Some(raw) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::default();
        };
        let Ok(parsed) = Style::parse(raw) else {
            return Self::default();
        };
        let mut out = Self::default();
        let mut pad_all: Option<f32> = None;
        let mut pad_x: Option<f32> = None;
        let mut pad_y: Option<f32> = None;
        let mut pad_t: Option<f32> = None;
        let mut pad_r: Option<f32> = None;
        let mut pad_b: Option<f32> = None;
        let mut pad_l: Option<f32> = None;

        for cls in &parsed.classes {
            match cls {
                StyleClass::BackgroundColor(c) => out.bg = Some(tokens.resolve_style_color(c)),
                StyleClass::TextColor(c) => out.text_color = Some(tokens.resolve_style_color(c)),
                StyleClass::BorderColor(c) => {
                    out.border_color = Some(tokens.resolve_style_color(c));
                    if out.border_width.is_none() {
                        out.border_width = Some(1.0);
                    }
                }
                StyleClass::Border => {
                    out.border_width = Some(out.border_width.unwrap_or(1.0));
                    if out.border_color.is_none() {
                        out.border_color = Some(tokens.border);
                    }
                }
                StyleClass::BorderWidth(w) => out.border_width = Some(*w),
                StyleClass::Rounded => out.radius = Some(4.0),
                StyleClass::RoundedSm => out.radius = Some(2.0),
                StyleClass::RoundedMd => out.radius = Some(6.0),
                StyleClass::RoundedLg => out.radius = Some(8.0),
                StyleClass::RoundedXl => out.radius = Some(12.0),
                StyleClass::Rounded2Xl => out.radius = Some(16.0),
                StyleClass::Rounded3Xl => out.radius = Some(24.0),
                StyleClass::RoundedFull => out.radius = Some(9999.0),
                StyleClass::RoundedNone => out.radius = Some(0.0),
                StyleClass::Padding(sz) => pad_all = Some(sz.to_pixels_f32()),
                StyleClass::PaddingX(sz) => pad_x = Some(sz.to_pixels_f32()),
                StyleClass::PaddingY(sz) => pad_y = Some(sz.to_pixels_f32()),
                StyleClass::PaddingTop(sz) => pad_t = Some(sz.to_pixels_f32()),
                StyleClass::PaddingRight(sz) => pad_r = Some(sz.to_pixels_f32()),
                StyleClass::PaddingBottom(sz) => pad_b = Some(sz.to_pixels_f32()),
                StyleClass::PaddingLeft(sz) => pad_l = Some(sz.to_pixels_f32()),
                StyleClass::Gap(sz) => out.gap = Some(sz.to_pixels_f32()),
                StyleClass::TextXs => out.text_size = Some(12.0),
                StyleClass::TextSm => out.text_size = Some(14.0),
                StyleClass::TextBase => out.text_size = Some(16.0),
                StyleClass::TextLg => out.text_size = Some(18.0),
                StyleClass::TextXl => out.text_size = Some(20.0),
                StyleClass::Text2Xl => out.text_size = Some(24.0),
                StyleClass::Text3Xl => out.text_size = Some(30.0),
                StyleClass::Width(SizeValue::Full) => out.fill_width = true,
                StyleClass::Height(SizeValue::Full) => out.fill_height = true,
                StyleClass::ItemsCenter | StyleClass::JustifyCenter => out.align_center = true,
                _ => {}
            }
        }

        if pad_all.is_some()
            || pad_x.is_some()
            || pad_y.is_some()
            || pad_t.is_some()
            || pad_r.is_some()
            || pad_b.is_some()
            || pad_l.is_some()
        {
            let base = pad_all.unwrap_or(0.0);
            out.padding = Some(Padding {
                top: pad_t.or(pad_y).unwrap_or(base),
                right: pad_r.or(pad_x).unwrap_or(base),
                bottom: pad_b.or(pad_y).unwrap_or(base),
                left: pad_l.or(pad_x).unwrap_or(base),
            });
        }
        out
    }

    pub fn has_box_chrome(&self) -> bool {
        self.bg.is_some()
            || self.border_color.is_some()
            || self.border_width.is_some()
            || self.radius.is_some()
            || self.padding.is_some()
            || self.text_color.is_some()
    }

    pub fn align_opt(&self) -> Option<Alignment> {
        self.align_center.then_some(Alignment::Center)
    }

    pub fn to_container_style(&self) -> container::Style {
        container::Style {
            background: self.bg.map(Background::Color),
            text_color: self.text_color,
            border: Border {
                color: self.border_color.unwrap_or(Color::TRANSPARENT),
                width: self.border_width.unwrap_or(0.0),
                radius: self.radius.unwrap_or(0.0).into(),
            },
            ..Default::default()
        }
    }
}
