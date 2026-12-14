//! Zero-dependency Auto (`.at`) syntax highlighter implementing `iced::advanced::text::Highlighter`.

use iced_wgpu::core::text::highlighter;
use iced_wgpu::core::Font;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtTokenKind {
    Keyword,
    SceneDecl,
    TypeName,
    StringLit,
    Number,
    FieldRef,
    Comment,
    Plain,
}

const KEYWORDS: &[&str] = &[
    "node", "widget", "model", "msg", "on", "view", "use", "fn", "pub", "let", "var", "if", "else",
    "return", "true", "false", "for", "in", "match",
];

const SCENE_DECLS: &[&str] = &[
    "view-2d",
    "view-3d",
    "shape2d",
    "primitive3d",
    "camera3d",
    "directionalLight",
    "pointLight",
    "spotLight",
    "hemisphereLight",
    "sky3d",
    "fog3d",
    "postfx3d",
    "instancedMesh",
    "mesh3d",
    "col",
    "row",
    "text",
    "button",
    "input",
];

const TYPES: &[&str] = &[
    "int", "float", "bool", "str", "i32", "i64", "f32", "f64", "Mat4", "Vec3", "Vec2", "Sweep2D",
    "Cast2D", "Image2D",
];

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

pub fn tokenize_at_line(line: &str) -> Vec<(Range<usize>, AtTokenKind)> {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;

    while i < len {
        // Line comment `// ...`
        if bytes[i] == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            out.push((i..len, AtTokenKind::Comment));
            break;
        }
        // Quoted string `"..."` or backtick template `` `...` ``
        if bytes[i] == b'"' || bytes[i] == b'`' {
            let quote = bytes[i];
            let start = i;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if bytes[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push((start..i, AtTokenKind::StringLit));
            continue;
        }
        // Field reference `.ident`
        if bytes[i] == b'.'
            && i + 1 < len
            && (bytes[i + 1].is_ascii_alphabetic() || bytes[i + 1] == b'_')
        {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push((start..i, AtTokenKind::FieldRef));
            continue;
        }
        // Number literal
        if bytes[i].is_ascii_digit()
            || (bytes[i] == b'-' && i + 1 < len && bytes[i + 1].is_ascii_digit())
        {
            let start = i;
            i += 1;
            while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            out.push((start..i, AtTokenKind::Number));
            continue;
        }
        // Identifier / keyword / scene declaration (allows `view-2d`, `view-3d`)
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            i += 1;
            while i < len && is_ident_char(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let kind = if SCENE_DECLS.contains(&word) {
                AtTokenKind::SceneDecl
            } else if KEYWORDS.contains(&word) {
                AtTokenKind::Keyword
            } else if TYPES.contains(&word) {
                AtTokenKind::TypeName
            } else {
                AtTokenKind::Plain
            };
            if kind != AtTokenKind::Plain {
                out.push((start..i, kind));
            }
            continue;
        }
        i += 1;
    }

    out
}

pub fn at_highlight_format(token: &AtTokenKind, theme: &iced::Theme) -> highlighter::Format<Font> {
    let bg = theme.palette().background;
    let is_dark = crate::theme::relative_luminance(bg) <= 0.25;
    let color = match (is_dark, token) {
        (true, AtTokenKind::Keyword) => Some(crate::theme::srgb_rgb8(125, 179, 255)),
        (true, AtTokenKind::SceneDecl) => Some(crate::theme::srgb_rgb8(94, 234, 212)),
        (true, AtTokenKind::TypeName) => Some(crate::theme::srgb_rgb8(251, 191, 36)),
        (true, AtTokenKind::StringLit) => Some(crate::theme::srgb_rgb8(134, 239, 172)),
        (true, AtTokenKind::Number) => Some(crate::theme::srgb_rgb8(253, 186, 116)),
        (true, AtTokenKind::FieldRef) => Some(crate::theme::srgb_rgb8(216, 180, 254)),
        (true, AtTokenKind::Comment) => Some(crate::theme::srgb_rgb8(148, 163, 184)),
        (false, AtTokenKind::Keyword) => Some(crate::theme::srgb_rgb8(29, 78, 216)),
        (false, AtTokenKind::SceneDecl) => Some(crate::theme::srgb_rgb8(15, 118, 110)),
        (false, AtTokenKind::TypeName) => Some(crate::theme::srgb_rgb8(180, 83, 9)),
        (false, AtTokenKind::StringLit) => Some(crate::theme::srgb_rgb8(21, 128, 61)),
        (false, AtTokenKind::Number) => Some(crate::theme::srgb_rgb8(194, 65, 12)),
        (false, AtTokenKind::FieldRef) => Some(crate::theme::srgb_rgb8(126, 34, 206)),
        (false, AtTokenKind::Comment) => Some(crate::theme::srgb_rgb8(100, 116, 139)),
        (_, AtTokenKind::Plain) => None,
    };
    highlighter::Format { color, font: None }
}

#[derive(Debug, Default)]
pub struct AtSyntaxHighlighter {
    current_line: usize,
}

impl highlighter::Highlighter for AtSyntaxHighlighter {
    type Settings = ();
    type Highlight = AtTokenKind;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, AtTokenKind)>;

    fn new(_settings: &Self::Settings) -> Self {
        Self { current_line: 0 }
    }

    fn update(&mut self, _new_settings: &Self::Settings) {}

    fn change_line(&mut self, line: usize) {
        self.current_line = line;
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        self.current_line += 1;
        tokenize_at_line(line).into_iter()
    }

    fn current_line(&self) -> usize {
        self.current_line
    }
}
