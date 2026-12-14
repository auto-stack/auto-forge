//! Self-contained AutoUI Design Tokens & Style DSL renderer for `forge-player`.
//!
//! Zero dependencies on `forge-*` authoring/agent/studio crates.

use auto_ui_compiler::design_tokens::registry::{self, TokenName};
use auto_ui_compiler::design_tokens::theme_package::{
    verify_theme_package, ThemePackageExpectation,
};
use auto_ui_compiler::design_tokens::theme_tree::{
    collect_named_themes, compose_mode, resolve_rgb as resolve_tree_rgb, ThemeTree, Tree,
};
use auto_ui_compiler::style::{Color as StyleColor, SizeValue, Style, StyleClass};
use iced::widget::{button, container, text_input};
use iced::{Alignment, Background, Border, Color, Padding};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const OFFICIAL_THEMES_AT: &str = include_str!("../../../../auto-ui/packages/themes/themes.at");

fn official_trees() -> &'static BTreeMap<String, ThemeTree> {
    static TREES: OnceLock<BTreeMap<String, ThemeTree>> = OnceLock::new();
    TREES.get_or_init(|| {
        let expect = ThemePackageExpectation {
            owner: "auto-ui",
            package: "themes",
            version: "0.2.0",
            schema: 1,
        };
        let pkg =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../auto-ui/packages/themes");
        if pkg.is_dir() {
            if let Ok(verified) = verify_theme_package(&pkg, &expect) {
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

fn srgb_rgb8(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgb(
        srgb_channel_to_linear(r),
        srgb_channel_to_linear(g),
        srgb_channel_to_linear(b),
    )
}

pub fn contrast_fg_on(bg: Color) -> Color {
    let lum = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
    if lum > 0.25 {
        srgb_rgb8(24, 24, 27)
    } else {
        srgb_rgb8(248, 250, 252)
    }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::from_rgba(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}

#[derive(Clone, Debug)]
pub struct PlayerThemeTokens {
    pub family_name: String,
    pub mode_name: String,
    pub is_dark: bool,
    pub background: Color,
    pub foreground: Color,
    pub card: Color,
    pub card_foreground: Color,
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

impl PlayerThemeTokens {
    pub fn resolve(family: &str, mode: &str) -> Self {
        let is_dark = mode.trim().eq_ignore_ascii_case("dark");
        let fam_lower = family.trim().to_ascii_lowercase();
        let canonical = match fam_lower.as_str() {
            "auto" => "Auto",
            "solarized" => "Solarized",
            "stella" => "stella",
            "zinc" => "zinc",
            _ => "scaffold",
        };
        let composed: Option<Tree> = match canonical {
            "Auto" | "Solarized" => official_trees()
                .get(canonical)
                .and_then(|t| compose_mode(t, is_dark).ok()),
            _ => None,
        };
        let spec = registry::builtin(match canonical {
            "stella" => "stella",
            "zinc" => "zinc",
            _ => "scaffold",
        })
        .expect("builtin theme exists");

        let pick = |tok: TokenName, fallback: (u8, u8, u8)| -> Color {
            let (r, g, b) = composed
                .as_ref()
                .and_then(|t| resolve_tree_rgb(t, tok))
                .or_else(|| registry::resolve_rgb(spec, tok, is_dark))
                .unwrap_or(fallback);
            srgb_rgb8(r, g, b)
        };

        Self {
            family_name: canonical.to_string(),
            mode_name: if is_dark { "dark" } else { "light" }.to_string(),
            is_dark,
            background: pick(
                TokenName::Background,
                if is_dark { (9, 9, 11) } else { (255, 255, 255) },
            ),
            foreground: pick(
                TokenName::Foreground,
                if is_dark { (250, 250, 250) } else { (9, 9, 11) },
            ),
            card: pick(
                TokenName::Card,
                if is_dark {
                    (24, 24, 27)
                } else {
                    (255, 255, 255)
                },
            ),
            card_foreground: pick(
                TokenName::CardForeground,
                if is_dark { (250, 250, 250) } else { (9, 9, 11) },
            ),
            primary: pick(TokenName::Primary, (99, 102, 241)),
            primary_foreground: pick(TokenName::PrimaryForeground, (255, 255, 255)),
            secondary: pick(
                TokenName::Secondary,
                if is_dark {
                    (39, 39, 42)
                } else {
                    (244, 244, 245)
                },
            ),
            secondary_foreground: pick(
                TokenName::SecondaryForeground,
                if is_dark {
                    (250, 250, 250)
                } else {
                    (24, 24, 27)
                },
            ),
            muted: pick(
                TokenName::Muted,
                if is_dark {
                    (39, 39, 42)
                } else {
                    (244, 244, 245)
                },
            ),
            muted_foreground: pick(
                TokenName::MutedForeground,
                if is_dark {
                    (161, 161, 170)
                } else {
                    (113, 113, 122)
                },
            ),
            accent: pick(
                TokenName::Accent,
                if is_dark {
                    (39, 39, 42)
                } else {
                    (244, 244, 245)
                },
            ),
            accent_foreground: pick(
                TokenName::AccentForeground,
                if is_dark {
                    (250, 250, 250)
                } else {
                    (24, 24, 27)
                },
            ),
            destructive: pick(TokenName::Destructive, (220, 38, 38)),
            destructive_foreground: pick(TokenName::DestructiveForeground, (250, 250, 250)),
            border: pick(
                TokenName::Border,
                if is_dark {
                    (39, 39, 42)
                } else {
                    (228, 228, 231)
                },
            ),
            input: pick(
                TokenName::Input,
                if is_dark {
                    (39, 39, 42)
                } else {
                    (228, 228, 231)
                },
            ),
            ring: pick(TokenName::Ring, (99, 102, 241)),
            success: pick(TokenName::Success, (34, 197, 94)),
            warning: pick(TokenName::Warning, (234, 179, 8)),
            info: pick(TokenName::Info, (59, 130, 246)),
            error: pick(TokenName::Error, (239, 68, 68)),
        }
    }

    pub fn iced_theme(&self) -> iced::Theme {
        iced::Theme::Custom(Arc::new(iced::theme::Custom::new(
            format!("AutoUI-Player-{}-{}", self.family_name, self.mode_name),
            iced::theme::Palette {
                background: self.background,
                text: self.foreground,
                primary: self.primary,
                success: self.success,
                warning: self.warning,
                danger: self.destructive,
            },
        )))
    }

    pub fn surface_card(&self) -> iced::widget::container::Style {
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

    pub fn button_primary_style(&self, status: button::Status) -> button::Style {
        let base = self.primary;
        let bg = match status {
            button::Status::Hovered => mix(base, self.primary_foreground, 0.12),
            button::Status::Pressed => mix(base, Color::BLACK, 0.15),
            button::Status::Disabled => Color::from_rgba(base.r, base.g, base.b, 0.45),
            button::Status::Active => base,
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: self.primary_foreground,
            border: Border {
                color: self.ring,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }

    pub fn text_input_style(&self, status: text_input::Status) -> text_input::Style {
        let focused = matches!(status, text_input::Status::Focused { .. });
        let bg = if self.is_dark {
            mix(self.card, Color::BLACK, 0.25)
        } else {
            self.card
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
            selection: Color::from_rgba(self.primary.r, self.primary.g, self.primary.b, 0.35),
        }
    }

    pub fn resolve_style_color(&self, c: &StyleColor) -> Color {
        match c {
            StyleColor::Primary => self.primary,
            StyleColor::Secondary => self.secondary,
            StyleColor::Background => self.background,
            StyleColor::Surface => self.card,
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

#[derive(Clone, Debug, Default)]
pub struct PlayerBoxStyle {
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

impl PlayerBoxStyle {
    pub fn from_class_str(raw: Option<&str>, tokens: &PlayerThemeTokens) -> Self {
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
