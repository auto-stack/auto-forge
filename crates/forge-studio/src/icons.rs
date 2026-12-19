//! Resolution-independent line icons. No system symbol font or external files.
use agp::host::iced_surface::SurfaceElement;
use iced::widget::canvas::{self, Canvas, Frame, Geometry, LineCap, LineJoin, Path, Stroke};
use iced::{mouse, Color, Point, Rectangle};

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Home,
    Plus,
    Pencil,
    Play,
    Undo,
    Redo,
    Tools,
    Spark,
    Layers,
    Export,
    Settings,
    Move,
    Close,
    Folder,
    Arrow,
    Code,
    Check,
    Monitor,
    Sun,
    Moon,
    Link,
}
pub(crate) fn icon<Message: 'static>(
    glyph: Icon,
    size: f32,
    ink: Color,
) -> SurfaceElement<'static, Message> {
    Canvas::new(Symbol(glyph, ink))
        .width(size)
        .height(size)
        .into()
}
struct Symbol(Icon, Color);

impl<Message> canvas::Program<Message, iced::Theme, iced_wgpu::Renderer> for Symbol {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &iced_wgpu::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry<iced_wgpu::Renderer>> {
        use Icon::*;
        let mut frame = Frame::new(renderer, bounds.size());
        let scale = bounds.width.min(bounds.height) / 24.;
        let point = |x: f32, y: f32| Point::new(x * scale, y * scale);
        let path = Path::new(|p| {
            // Each pair uses the same optical grid, including open and closed contours.
            let lines: &[&[(u8, u8)]] = match self.0 {
                Home => &[&[
                    (3, 10),
                    (12, 3),
                    (21, 10),
                    (21, 21),
                    (15, 21),
                    (15, 14),
                    (9, 14),
                    (9, 21),
                    (3, 21),
                    (3, 10),
                ]],
                Plus => &[&[(12, 3), (12, 21)], &[(3, 12), (21, 12)]],
                Pencil => &[
                    &[(3, 21), (4, 16), (17, 3), (21, 7), (8, 20), (3, 21)],
                    &[(14, 6), (18, 10)],
                ],
                Play => &[&[(6, 3), (21, 12), (6, 21), (6, 3)]],
                Undo => &[
                    &[(8, 4), (3, 9), (8, 14)],
                    &[
                        (3, 9),
                        (16, 9),
                        (20, 11),
                        (21, 14),
                        (20, 17),
                        (16, 19),
                        (11, 19),
                    ],
                ],
                Redo => &[
                    &[(16, 4), (21, 9), (16, 14)],
                    &[
                        (21, 9),
                        (8, 9),
                        (4, 11),
                        (3, 14),
                        (4, 17),
                        (8, 19),
                        (13, 19),
                    ],
                ],
                Tools => &[&[
                    (21, 6),
                    (17, 10),
                    (14, 10),
                    (14, 7),
                    (18, 3),
                    (13, 3),
                    (10, 6),
                    (10, 11),
                    (3, 18),
                    (3, 20),
                    (5, 22),
                    (7, 22),
                    (14, 15),
                    (18, 15),
                    (21, 12),
                    (21, 6),
                ]],
                Spark => &[
                    &[
                        (11, 3),
                        (13, 9),
                        (19, 12),
                        (13, 14),
                        (11, 21),
                        (8, 14),
                        (2, 12),
                        (8, 9),
                        (11, 3),
                    ],
                    &[(20, 2), (20, 7)],
                    &[(18, 5), (22, 5)],
                ],
                Layers => &[
                    &[(2, 8), (12, 3), (22, 8), (12, 13), (2, 8)],
                    &[(2, 12), (12, 17), (22, 12)],
                    &[(2, 16), (12, 21), (22, 16)],
                ],
                Export => &[
                    &[(3, 12), (3, 21), (21, 21), (21, 12)],
                    &[(12, 15), (12, 2)],
                    &[(6, 8), (12, 2), (18, 8)],
                ],
                Settings => &[&[
                    (10, 2),
                    (14, 2),
                    (15, 5),
                    (18, 6),
                    (20, 6),
                    (22, 10),
                    (19, 12),
                    (22, 14),
                    (20, 18),
                    (17, 18),
                    (15, 19),
                    (14, 22),
                    (10, 22),
                    (9, 19),
                    (7, 18),
                    (4, 18),
                    (2, 14),
                    (5, 12),
                    (2, 10),
                    (4, 6),
                    (7, 6),
                    (9, 5),
                    (10, 2),
                ]],
                Move => &[
                    &[(12, 2), (12, 22)],
                    &[(2, 12), (22, 12)],
                    &[(9, 5), (12, 2), (15, 5)],
                    &[(9, 19), (12, 22), (15, 19)],
                    &[(5, 9), (2, 12), (5, 15)],
                    &[(19, 9), (22, 12), (19, 15)],
                ],
                Close => &[&[(5, 5), (19, 19)], &[(5, 19), (19, 5)]],
                Folder => &[&[(2, 5), (9, 5), (11, 8), (22, 8), (22, 20), (2, 20), (2, 5)]],
                Arrow => &[&[(3, 12), (21, 12)], &[(14, 5), (21, 12), (14, 19)]],
                Code => &[&[(8, 6), (2, 12), (8, 18)], &[(16, 6), (22, 12), (16, 18)]],
                Check => &[&[(4, 12), (10, 18), (20, 6)]],
                Monitor => &[
                    &[(2, 4), (22, 4), (22, 17), (2, 17), (2, 4)],
                    &[(12, 17), (12, 21)],
                    &[(8, 21), (16, 21)],
                ],
                Sun => &[
                    &[(12, 1), (12, 4)],
                    &[(12, 20), (12, 23)],
                    &[(1, 12), (4, 12)],
                    &[(20, 12), (23, 12)],
                    &[(4, 4), (6, 6)],
                    &[(18, 18), (20, 20)],
                    &[(4, 20), (6, 18)],
                    &[(18, 6), (20, 4)],
                ],
                Moon => &[&[
                    (10, 2),
                    (9, 8),
                    (11, 13),
                    (16, 16),
                    (22, 16),
                    (18, 21),
                    (12, 22),
                    (6, 20),
                    (2, 14),
                    (3, 8),
                    (6, 4),
                    (10, 2),
                ]],
                Link => &[
                    &[(8, 12), (5, 12), (2, 10), (2, 6), (5, 3), (10, 3), (13, 6)],
                    &[
                        (16, 12),
                        (19, 12),
                        (22, 15),
                        (22, 18),
                        (19, 21),
                        (14, 21),
                        (11, 18),
                    ],
                    &[(8, 8), (16, 16)],
                ],
            };
            for line in lines {
                for (i, &(x, y)) in line.iter().enumerate() {
                    let pt = point(x.into(), y.into());
                    if i == 0 {
                        p.move_to(pt)
                    } else {
                        p.line_to(pt)
                    }
                }
            }
            if let Settings | Sun = self.0 {
                p.circle(
                    point(12., 12.),
                    scale * if matches!(self.0, Sun) { 4.5 } else { 3. },
                );
            }
        });
        frame.stroke(
            &path,
            Stroke::default()
                .with_width((1.8 * scale).max(1.2))
                .with_color(self.1)
                .with_line_join(LineJoin::Round)
                .with_line_cap(LineCap::Round),
        );
        vec![frame.into_geometry()]
    }
}
