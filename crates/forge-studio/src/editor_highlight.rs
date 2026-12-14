//! Zero-dependency Auto (`.at`) syntax highlighter implementing `iced::advanced::text::Highlighter`.

use iced_wgpu::core::text::highlighter;
use iced_wgpu::core::{Color, Font};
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

pub fn at_highlight_format(token: &AtTokenKind, _theme: &iced::Theme) -> highlighter::Format<Font> {
    let color = match token {
        AtTokenKind::Keyword => Some(Color::from_rgb(0.56, 0.72, 1.0)),
        AtTokenKind::SceneDecl => Some(Color::from_rgb(0.38, 0.90, 0.84)),
        AtTokenKind::TypeName => Some(Color::from_rgb(0.95, 0.78, 0.42)),
        AtTokenKind::StringLit => Some(Color::from_rgb(0.66, 0.90, 0.56)),
        AtTokenKind::Number => Some(Color::from_rgb(0.98, 0.65, 0.48)),
        AtTokenKind::FieldRef => Some(Color::from_rgb(0.86, 0.66, 0.98)),
        AtTokenKind::Comment => Some(Color::from_rgb(0.54, 0.60, 0.70)),
        AtTokenKind::Plain => None,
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
