//! Keep the center of the camera clear, including for long project titles.
//! The underlying status string is also used by reports and remains unchanged.
use agp::host::iced_surface::SurfaceElement;
use iced::widget::{column, container, text};
use iced::{Background, Border, Color};

pub(super) fn badge<'a, Message: 'a>(summary: &'a str) -> SurfaceElement<'a, Message> {
    let mut lines = column![].spacing(4);
    let (state, objective) = summary.rsplit_once(" | ").unwrap_or((summary, ""));
    let stats = if let Some((title, values)) = state.split_once(" | ") {
        lines = lines.push(text(title).size(13).color(Color::from_rgb(0.80, 0.79, 1.)));
        values
    } else {
        state
    };
    lines = lines.push(
        text(stats.replace(" | ", "   ·   "))
            .size(14)
            .color(Color::WHITE),
    );
    if !objective.is_empty() {
        lines = lines.push(
            text(objective)
                .size(12)
                .color(Color::from_rgb(0.86, 0.87, 0.93)),
        );
    }
    container(lines)
        .max_width(340)
        .padding([10, 14])
        .style(|_| container::Style {
            background: Some(Background::Color(Color::from_rgba(0.06, 0.065, 0.10, 0.90))),
            border: Border::default()
                .width(1)
                .rounded(10)
                .color(Color::from_rgba(0.76, 0.72, 1., 0.48)),
            ..Default::default()
        })
        .into()
}
