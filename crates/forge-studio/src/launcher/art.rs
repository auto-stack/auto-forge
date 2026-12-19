//! Vector artwork for the launcher, retained across redraws by the Iced widget tree.
use super::LauncherMsg;
use crate::theme::srgb_rgb8;
use agp::host::iced_surface::SurfaceElement;
use forge_app::PrototypeKind;
use iced::widget::canvas::{self, gradient, Canvas, LineCap, LineJoin, Path, Stroke};
use iced::{mouse, Color, Length, Point, Rectangle, Size, Vector};
use std::cell::Cell;

type Frame = canvas::Frame<iced_wgpu::Renderer>;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Icon {
    Logo,
    Check,
    Dot,
}

#[derive(Clone, Copy, PartialEq)]
enum Art {
    Grid(Color),
    Icon(Icon, Color),
    Card(PrototypeKind, Option<(Color, Color)>),
}

impl Icon {
    pub(super) fn draw(self, size: f32, ink: Color) -> SurfaceElement<'static, LauncherMsg> {
        Canvas::new(Art::Icon(self, ink))
            .width(size)
            .height(size)
            .into()
    }
}

pub(super) fn grid(ink: Color) -> SurfaceElement<'static, LauncherMsg> {
    Canvas::new(Art::Grid(ink))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

pub(super) fn illustration(
    kind: PrototypeKind,
    selected: Option<(Color, Color)>,
) -> SurfaceElement<'static, LauncherMsg> {
    Canvas::new(Art::Card(kind, selected))
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

impl canvas::Program<LauncherMsg, iced::Theme, iced_wgpu::Renderer> for Art {
    type State = (Cell<Option<Self>>, canvas::Cache<iced_wgpu::Renderer>);

    fn draw(
        &self,
        (previous, cache): &Self::State,
        renderer: &iced_wgpu::Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<canvas::Geometry<iced_wgpu::Renderer>> {
        if previous.replace(Some(*self)) != Some(*self) {
            cache.clear();
        }
        let size = bounds.size();
        vec![cache.draw(renderer, size, |frame| match *self {
            Self::Grid(color) => dots(frame, size, color),
            Self::Icon(symbol, ink) => {
                let scale = size.width / 24.;
                frame.scale(scale);
                icon(frame, symbol, ink, (2. * scale).max(1.3));
            }
            Self::Card(kind, badge) => {
                let s = (size.width / 312.).min(size.height / 248.);
                frame.with_save(|f| {
                    f.translate(Vector::new(size.width / 2., size.height * 0.41));
                    f.scale(s);
                    match kind {
                        PrototypeKind::App => windows(f),
                        PrototypeKind::Game2D => island(f),
                        PrototypeKind::Game3D => cube(f),
                    }
                });
                if let Some((bg, ink)) = badge {
                    let r = (15. * s).max(7.);
                    let center = Point::new(size.width - r * 1.82, r * 1.82);
                    frame.fill(&Path::circle(center, r), bg);
                    frame.translate(Vector::new(center.x - r * 0.72, center.y - r * 0.72));
                    frame.scale(r * 1.44 / 24.);
                    icon(frame, Icon::Check, ink, (r * 0.18).max(1.45));
                }
            }
        })]
    }
}

fn dots(f: &mut Frame, size: Size, ink: Color) {
    let step = (size.width / 45.).clamp(24., 36.).round();
    let mut y = step;
    while y < size.height {
        let mut x = (size.width * 0.5) % step;
        while x < size.width {
            let dx = x / size.width - 0.5;
            let dy = y / size.height - 0.5;
            let strength = (1. - 2.65 * (dx * dx + dy * dy)).max(0.);
            if strength > 0.035 {
                f.fill_rectangle(
                    Point::new(x.round() - 1., y - 1.),
                    Size::new(2., 2.),
                    ink.scale_alpha(strength * strength * 0.18),
                );
            }
            x += step;
        }
        y += step;
    }
}

fn rgb(code: u32) -> Color {
    srgb_rgb8((code >> 16) as u8, (code >> 8) as u8, code as u8)
}

fn wash(start: [f32; 2], end: [f32; 2], a: u32, b: u32) -> gradient::Linear {
    gradient::Linear::new(start.into(), end.into())
        .add_stop(0., rgb(a))
        .add_stop(1., rgb(b))
}

fn outline(points: &[[f32; 2]], closed: bool) -> Path {
    Path::new(|p| {
        p.move_to(points[0].into());
        for &point in &points[1..] {
            p.line_to(point.into());
        }
        if closed {
            p.close();
        }
    })
}

fn stroke(ink: Color, width: f32) -> Stroke<'static> {
    Stroke::default()
        .with_width(width)
        .with_color(ink)
        .with_line_cap(LineCap::Round)
        .with_line_join(LineJoin::Round)
}

fn icon(f: &mut Frame, symbol: Icon, ink: Color, width: f32) {
    let pen = stroke(ink, width);
    match symbol {
        Icon::Logo => {
            for (p, from, to) in [
                (
                    [[0., 12.], [7., 3.], [14., 3.], [7., 12.]],
                    0xc9baff,
                    0x977ded,
                ),
                (
                    [[9., 7.], [14., 1.], [24., 1.], [19., 7.]],
                    0xb196ff,
                    0xd3bfff,
                ),
                (
                    [[0., 23.], [8., 13.], [15., 13.], [7., 23.]],
                    0x9174ed,
                    0xc2afff,
                ),
                (
                    [[9., 18.], [13., 13.], [21., 13.], [17., 18.]],
                    0x7862c3,
                    0xbdabff,
                ),
            ] {
                f.fill(&outline(&p, true), wash(p[1], p[3], from, to));
            }
        }
        Icon::Check => f.stroke(&outline(&[[5., 12.], [10., 17.], [19., 7.]], false), pen),
        Icon::Dot => f.fill(&Path::circle(Point::new(12., 12.), 11.), ink),
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    Path::rounded_rectangle(Point::new(x, y), Size::new(w, h), r.into())
}

fn windows(f: &mut Frame) {
    for (x, y, w, h, behind) in [
        (-38., -56., 116., 91., true),
        (-76., -28., 134., 88., false),
    ] {
        for spread in (2..=15).rev() {
            let d = spread as f32;
            f.fill(
                &rounded(x - d, y + 6. - d, w + d * 2., h + d * 2., 11. + d),
                Color::BLACK.scale_alpha(0.019),
            );
        }
        let body = rounded(x, y, w, h, 11.);
        let (a, b, c, d) = if behind {
            (0x7762bb, 0x504291, 0x8b72d5, 0x5a479c)
        } else {
            (0xac95f7, 0x8167d1, 0xc8baff, 0x846bd2)
        };
        f.fill(&body, wash([x, y], [x + w, y + h], a, b));
        f.fill(
            &rounded(x, y, w, 35., 11.),
            wash([x, y], [x + 8., y + 26.], c, d),
        );
        f.fill_rectangle(
            Point::new(x, y + 23.),
            Size::new(w, 15.),
            wash(
                [x, y + 23.],
                [x, y + 38.],
                0x63509f,
                if behind { 0x6954a9 } else { 0x9e85e8 },
            ),
        );
        f.stroke(&body, stroke(Color::WHITE.scale_alpha(0.36), 1.1));
        f.stroke(
            &Path::line([x + 1., y + 23.].into(), [x + w - 1., y + 23.].into()),
            stroke(Color::WHITE.scale_alpha(0.3), 0.85),
        );
        for i in 0..3 {
            let center = Point::new(x + 13. + 12. * i as f32, y + 12.);
            f.fill(
                &Path::circle(center + Vector::new(0., 1.5), 4.5),
                rgb(0x4e357e).scale_alpha(0.48),
            );
            f.fill(
                &Path::circle(center, 4.15),
                if behind { rgb(0xc4b3f8) } else { rgb(0xf8f6ff) },
            );
        }
    }
    for (x, y, w, h) in [
        (-62., 7., 38., 39.),
        (-14., 8., 57., 8.),
        (-14., 24., 41., 8.),
    ] {
        f.fill(
            &rounded(x + 1., y + 2., w, h, 4.),
            rgb(0x553ca2).scale_alpha(0.58),
        );
        let p = rounded(x, y, w, h, 4.);
        f.fill(&p, wash([x, y], [x + w * 0.7, y + h], 0xe2d7ff, 0xb8a6f5));
        f.stroke(&p, stroke(Color::WHITE.scale_alpha(0.35), 0.85));
    }
}

fn cube(f: &mut Frame) {
    let a = [0., -71.];
    let b = [64., -37.];
    let c = [0., -3.];
    let d = [-64., -37.];
    let e = [-64., 35.];
    let g = [0., 69.];
    let h = [64., 35.];
    f.fill(
        &outline(&[d, c, g, e], true),
        wash(d, g, 0xe76260, 0xff8976),
    );
    f.fill(
        &outline(&[c, b, h, g], true),
        wash(b, g, 0xc85254, 0x943d49),
    );
    f.fill(
        &outline(&[a, b, c, d], true),
        wash(a, c, 0xfc8976, 0xffb19b),
    );
    f.stroke(
        &outline(&[d, c, b], false),
        stroke(rgb(0xffd4be).scale_alpha(0.8), 1.1),
    );
    f.stroke(
        &outline(&[c, g], false),
        stroke(rgb(0xffc6b3).scale_alpha(0.62), 1.),
    );
}

fn island(f: &mut Frame) {
    // Isometric grid, with staggered grass edges over the earth blocks.
    let world = |i: f32, j: f32| [(i - j) * 7.8, -43. + (i + j) * 3.1];
    for right in [false, true] {
        let side = |i: f32, j: f32| {
            let [x, y] = if right { world(8., i) } else { world(i, 8.) };
            [x, y + j * 8.0]
        };
        let dirt = if right {
            [0x774036, 0x8d5445, 0x80483e, 0x904e42, 0x663834]
        } else {
            [0xb16b50, 0xbb7759, 0x9e5843, 0x96503f, 0xb8684d]
        };
        let grass = if right {
            [0x338455, 0x47af66, 0x429c57, 0x65c758]
        } else {
            [0x58b862, 0x76d565, 0x7ce66c, 0x8fea6e]
        };
        let depths = if right {
            [3, 2, 2, 3, 2, 1, 2, 3]
        } else {
            [3, 2, 3, 1, 2, 3, 2, 3]
        };
        for row in 0..8 {
            for (col, depth) in depths.into_iter().enumerate() {
                let n = (col * 17 + row * 31 + row * col * 23 + row * row * 3) % 37;
                let color = if row == 0 {
                    grass[2 + n % 2]
                } else if row < depth {
                    grass[n % 3]
                } else {
                    dirt[n % 5]
                };
                let (x, y) = (col as f32, row as f32);
                f.fill(
                    &outline(
                        &[
                            side(x, y),
                            side(x + 1.02, y),
                            side(x + 1.02, y + 1.02),
                            side(x, y + 1.02),
                        ],
                        true,
                    ),
                    rgb(color),
                );
            }
        }
    }
    let top = outline(
        &[world(0., 0.), world(8., 0.), world(8., 8.), world(0., 8.)],
        true,
    );
    f.fill(&top, wash([0., -43.], [0., 7.], 0x8adc61, 0xbcf581));
    for i in 0..8 {
        for j in 0..8 {
            let k = (i * 5 + j * 17 + i * j * 3) % 13;
            let (x, y) = (i as f32, j as f32);
            let color = if k < 4 {
                rgb(0x59bf57).scale_alpha(0.38)
            } else {
                Color::WHITE.scale_alpha(0.105)
            };
            if !(4..=9).contains(&k) {
                f.fill(
                    &outline(
                        &[
                            world(x, y),
                            world(x + 1., y),
                            world(x + 1., y + 1.),
                            world(x, y + 1.),
                        ],
                        true,
                    ),
                    color,
                );
            }
        }
    }
    for (x, y, s) in [(-25., -17., 0.84_f32), (26., -21., 1_f32)] {
        f.with_save(|f| {
            f.translate(Vector::new(x, y));
            f.scale(s);
            f.fill(
                &outline(&[[-12., 1.], [-3., -3.], [8., 1.], [0., 4.]], true),
                rgb(0x489551).scale_alpha(0.55),
            );
            f.fill_rectangle(
                [-2., -30.].into(),
                Size::new(4., 31.),
                wash([-2., -30.], [2., 1.], 0x71d761, 0x2f9755),
            );
            for dir in [-1., 1.] {
                let leaf = [
                    (0., -31.),
                    (4., -31.),
                    (4., -36.),
                    (8., -36.),
                    (8., -40.),
                    (16., -40.),
                    (16., -32.),
                    (13., -32.),
                    (13., -28.),
                    (9., -28.),
                    (9., -25.),
                    (2., -25.),
                    (2., -22.),
                    (0., -22.),
                ];
                f.fill(
                    &outline(&leaf.map(|(x, y)| [x * dir, y]), true),
                    wash([0., -40.], [0., -22.], 0x9aeb79, 0x42ab60),
                );
            }
        });
    }
}
