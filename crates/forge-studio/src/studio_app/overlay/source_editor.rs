//! Source text and diagnostic line numbers share wrapping, input and viewport metrics.
use super::*;
use iced::widget::{column, responsive};
use iced::{Font, Pixels, Size};
use iced_wgpu::core::text::{highlighter::PlainText, Editor as _, LineHeight, Wrapping};
use iced_wgpu::graphics::text::Editor;
use std::cell::RefCell;

const HEIGHT: f32 = 180.;
const GUTTER: f32 = 42.;
const GAP: f32 = 4.;
const PAD: f32 = 5.;
const FONT_SIZE: Pixels = Pixels(13.);
const LINE_HEIGHT: LineHeight = LineHeight::Absolute(Pixels(17.));
const WRAP: Wrapping = Wrapping::WordOrGlyph;

/// Iced's Content exposes the cursor but not the visible layout runs.
/// Mirror the same actions in Iced's layout engine, never in a second input
/// widget. Only the active source file needs a layout, and only visible
/// logical line starts need gutter widgets.
pub struct SourceEditorContent(
    pub text_editor::Content<iced_wgpu::Renderer>,
    RefCell<Editor>,
);

impl SourceEditorContent {
    pub fn with_text(value: &str) -> Self {
        Self(
            text_editor::Content::with_text(value),
            RefCell::new(Editor::with_text(value)),
        )
    }

    /// Reset the old selection and scroll even on a repeated jump to the same line.
    pub(crate) fn at_line(value: &str, line: usize) -> Self {
        let mut source = Self::with_text(value);
        let cursor = text_editor::Cursor {
            position: text_editor::Position {
                line: line
                    .saturating_sub(1)
                    .min(source.0.line_count().saturating_sub(1)),
                column: 0,
            },
            selection: None,
        };
        source.0.move_to(cursor);
        source.1.get_mut().move_to(cursor);
        source
    }

    pub(super) fn perform(&mut self, action: text_editor::Action) {
        self.1.get_mut().perform(action.clone());
        self.0.perform(action);
    }

    fn visible_lines(&self, size: Size) -> Vec<(usize, f32)> {
        let mut layout = self.1.borrow_mut();
        layout.update(
            size,
            Font::MONOSPACE,
            FONT_SIZE,
            LINE_HEIGHT,
            WRAP,
            &mut PlainText,
        );
        let buffer = layout.buffer();
        let scroll = buffer.scroll();
        let mut previous =
            (scroll.vertical >= LINE_HEIGHT.to_absolute(FONT_SIZE).0).then_some(scroll.line);
        buffer
            .layout_runs()
            .filter_map(|run| {
                let first = previous.replace(run.line_i) != Some(run.line_i);
                first.then_some((run.line_i + 1, run.line_top))
            })
            .collect()
    }
}

impl Default for SourceEditorContent {
    fn default() -> Self {
        Self::with_text("")
    }
}

impl Clone for SourceEditorContent {
    fn clone(&self) -> Self {
        Self::with_text(&self.0.text())
    }
}

impl std::fmt::Debug for SourceEditorContent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("SourceEditorContent")
            .field(&self.0.text().len())
            .finish()
    }
}

impl StudioOverlayUi {
    pub(super) fn source_input(
        &self,
        tokens: &ResolvedThemeTokens,
    ) -> SurfaceElement<'_, StudioOverlayMsg> {
        let tokens = tokens.clone();
        responsive(move |size| {
            let viewport = Size::new(
                (size.width - GUTTER - GAP - 2. * PAD).max(1.),
                size.height - 2. * PAD,
            );
            let mut numbers = column![].spacing(0);
            let mut bottom = 0.;
            for (ln, top) in self.source_editor.visible_lines(viewport) {
                if top > bottom {
                    numbers = numbers.push(Space::new().height(top - bottom));
                }
                let diagnostic = self.workbench.diagnostics.iter().any(|d| {
                    Some(d.rel_path.as_str()) == self.workbench.editor_rel_path.as_deref()
                        && d.line == ln
                });
                let (marker, color) = if diagnostic {
                    ("!", tokens.error)
                } else if self.workbench.editor_focus_line == Some(ln) {
                    (">", tokens.warning)
                } else {
                    (" ", tokens.muted_foreground)
                };
                let number = text(format!("{marker}{ln:>4}"))
                    .size(11)
                    .wrapping(Wrapping::None)
                    .font(Font::MONOSPACE)
                    .line_height(LINE_HEIGHT)
                    .color(color);
                numbers = numbers.push(container(number).id(Id::from(format!("source-line-{ln}"))));
                bottom = top + LINE_HEIGHT.to_absolute(FONT_SIZE).0;
            }
            let style = tokens.clone();
            row![
                container(numbers)
                    .id(Id::from("source-line-gutter"))
                    .width(GUTTER)
                    .height(Length::Fill)
                    .padding([PAD, 0.]),
                container(
                    text_editor(&self.source_editor.0)
                        .id(Id::from("source-editor-focus"))
                        .font(Font::MONOSPACE)
                        .size(FONT_SIZE)
                        .line_height(LINE_HEIGHT)
                        .padding(PAD)
                        .wrapping(WRAP)
                        .highlight_with::<AtSyntaxHighlighter>((), at_highlight_format)
                        .on_action(StudioOverlayMsg::SourceEditorAction)
                        .style(move |_, status| style.text_editor_style(status))
                        .height(Length::Fill),
                )
                .id(Id::from("source-editor-input"))
                .width(Length::Fill),
            ]
            .spacing(GAP)
            .into()
        })
        .height(HEIGHT)
        .into()
    }
}
