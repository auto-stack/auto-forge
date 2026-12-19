//! Shared drawing for projects carrying the TorchKeep tileset. All scenery is
//! anchored to the current tilemap and the authored shapes, never to a screen.
use iced::{widget::canvas::Frame, Point, Rectangle, Size};
use iced_wgpu::core::image::{FilterMethod, Handle, Image};
use std::collections::BTreeMap;

const TILE: &str = "assets/torchkeep/paving0.png";
const LANTERN: &str = "assets/torchkeep/lantern.png";
const CYPRESS: &str = "assets/torchkeep/cypress.png";
const JACARANDA: &str = "assets/torchkeep/jacaranda.png";
// Linear-light values for the deep blue sRGB background #0d1428.
pub const NIGHT: iced::Color = iced::Color::from_rgb(0.00402, 0.007, 0.02122);
pub const IDLE: &str = "@torchkeep/idle-south";
type Sprites = BTreeMap<String, Handle>;
type Surface = Frame<iced_wgpu::Renderer>;

pub fn zoom(width: f32, height: f32) -> f32 {
    (width / 344.).min(height / 272.).max(0.1)
}

pub fn has_tileset<T>(assets: &BTreeMap<String, T>) -> bool {
    ["assets/atlas.png", CYPRESS, JACARANDA]
        .iter()
        .all(|key| assets.contains_key(*key))
        && PAVING.iter().any(|key| assets.contains_key(*key))
}

pub fn cache_idle(sprites: &mut Sprites) {
    if !has_tileset(sprites) {
        return;
    }
    // Repair only the in-memory handles. Never overwrite a user's assets.
    for choices in [WALL, PAVING] {
        let fallback = choices
            .iter()
            .find_map(|key| sprites.get(*key))
            .cloned()
            .unwrap_or_else(|| Handle::from_rgba(1, 1, vec![91, 92, 135, 255]));
        for key in choices {
            if !sprites.contains_key(key) {
                sprites.insert(key.into(), fallback.clone());
            }
        }
    }
    if !sprites.contains_key(LANTERN) {
        sprites.insert(
            LANTERN.into(),
            Handle::from_rgba(1, 1, vec![255, 190, 73, 255]),
        );
    }
    if let Some(Handle::Rgba {
        width: 128,
        height: 64,
        pixels,
        ..
    }) = sprites.get("assets/atlas.png")
    {
        let bytes: Vec<u8> = pixels
            .as_chunks::<{ 128 * 4 }>()
            .0
            .iter()
            .take(32)
            .flat_map(|row| row[..32 * 4].iter().copied())
            .collect();
        sprites.insert(IDLE.into(), Handle::from_rgba(32, 32, bytes));
    }
}

/// Spread each light's contribution over the radius. The old three hard
/// discs could wash out the character when the viewport zooms to fit.
pub fn soft_light(frame: &mut Surface, center: Point, radius: f32, rgb: [f32; 3], intensity: f32) {
    let strength = intensity.clamp(0., 2.) * 0.025;
    if strength == 0. {
        return;
    }
    let [r, g, b] = rgb.map(|v| v.clamp(0., 1.));
    for step in (1..=16).rev() {
        let radius_fraction = step as f32 / 17.;
        frame.fill(
            &iced::widget::canvas::Path::circle(center, radius * radius_fraction),
            iced::Color::from_rgba(r, g, b, strength * (1. - radius_fraction).powi(2)),
        );
    }
}

pub fn blit(frame: &mut Surface, pos: Rectangle, handle: &Handle) {
    frame.draw_image(
        pos,
        Image::from(handle)
            .filter_method(FilterMethod::Nearest)
            .snap(true),
    );
}

fn centered(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
    Rectangle::new(Point::new(x - w * 0.5, y - h * 0.5), Size::new(w, h))
}

fn stamp(frame: &mut Surface, sprites: &Sprites, key: &str, rect: Rectangle) -> bool {
    if let Some(handle) = sprites.get(key) {
        blit(frame, rect, handle);
        return true;
    }
    false
}

const WALL: [&str; 4] = [
    "assets/torchkeep/stone0.png",
    "assets/torchkeep/stone1.png",
    "assets/torchkeep/stone2.png",
    "assets/torchkeep/stone3.png",
];
const PAVING: [&str; 4] = [
    TILE,
    "assets/torchkeep/paving1.png",
    "assets/torchkeep/paving2.png",
    "assets/torchkeep/paving3.png",
];

pub fn tile(
    frame: &mut Surface,
    sprites: &Sprites,
    id: u32,
    cell: [i32; 2],
    rect: Rectangle,
) -> bool {
    let choices = match id {
        0 => PAVING,
        4 => WALL,
        _ => return false,
    };
    let index = (cell[0] as u32).wrapping_mul(31) ^ (cell[1] as u32).wrapping_mul(13);
    stamp(
        frame,
        sprites,
        choices[(index ^ (index >> 2)) as usize % 4],
        rect,
    )
}

// Iced groups vector paths below all images. Use the same image batch for
// palette colors and tile diagnostics to preserve map layer order. The set
// of swatches is bounded by the tile palette, independent of map size.
pub fn swatch(frame: &mut Surface, rect: Rectangle, color: iced::Color) {
    thread_local! {
        static PALETTE: std::cell::RefCell<BTreeMap<[u8; 4], Handle>> =
            const { std::cell::RefCell::new(BTreeMap::new()) };
    }
    let rgba = color.into_rgba8();
    PALETTE.with_borrow_mut(|palette| {
        let handle = palette
            .entry(rgba)
            .or_insert_with(|| Handle::from_rgba(1, 1, rgba.to_vec()));
        blit(frame, rect, handle);
    });
}

pub fn annotate(frame: &mut Surface, rect: Rectangle, solid: bool, mask: bool) {
    if solid {
        let tint = iced::Color::from_rgba(0.95, 0.72, 0.30, 0.82);
        for x in [rect.x, rect.x + rect.width - 2.] {
            swatch(
                frame,
                Rectangle {
                    x,
                    width: 2.,
                    ..rect
                },
                tint,
            );
        }
        for y in [rect.y, rect.y + rect.height - 2.] {
            swatch(
                frame,
                Rectangle {
                    y,
                    height: 2.,
                    ..rect
                },
                tint,
            );
        }
    }
    if mask {
        let c = rect.center();
        let size = (rect.width * 0.14).clamp(2., 5.);
        swatch(frame, centered(c.x, c.y, size, size), iced::Color::WHITE);
    }
}

pub fn ground(frame: &mut Surface, sprites: &Sprites, rect: Rectangle) {
    let scale = rect.width.min(rect.height);
    for (x, y, size, purple) in [
        (-0.08, 0.29, 0.48, false),
        (-0.02, 0.56, 0.47, false),
        (1.05, 0.24, 0.56, false),
        (1.10, 0.56, 0.38, false),
        (0.08, 0.93, 0.35, false),
        (0.93, 0.93, 0.4, false),
        (-0.13, 0.08, 0.68, true),
        (1.23, 0.86, 0.37, true),
    ] {
        let d = scale * size;
        let key = if purple { JACARANDA } else { CYPRESS };
        stamp(
            frame,
            sprites,
            key,
            centered(rect.x + rect.width * x, rect.y + rect.height * y, d, d),
        );
    }
    for i in 0..46 {
        let x = rect.x + ((i * 769 % 283) as f32 / 160.0 - 0.38) * rect.width;
        let y = rect.y + ((i * 313 % 151) as f32 / 151.0) * rect.height;
        let d = scale * if i % 3 == 0 { 0.048 } else { 0.023 };
        stamp(
            frame,
            sprites,
            "assets/torchkeep/halo.png",
            centered(x, y, d, d),
        );
    }
}

pub fn wall(frame: &mut Surface, sprites: &Sprites, rect: Rectangle) {
    let n = (rect.width.max(rect.height) / rect.width.min(rect.height))
        .round()
        .clamp(1., 64.) as usize;
    let (cols, rows) = if rect.width > rect.height {
        (n, 1)
    } else {
        (1, n)
    };
    let size = Size::new(rect.width / cols as f32, rect.height / rows as f32);
    for row in 0..rows {
        for col in 0..cols {
            let pos = Point::new(
                rect.x + size.width * col as f32,
                rect.y + size.height * row as f32,
            );
            stamp(
                frame,
                sprites,
                WALL[(row + col) % 4],
                Rectangle::new(pos, size),
            );
        }
    }
}

pub fn lantern(frame: &mut Surface, sprites: &Sprites, rect: Rectangle) {
    let center = rect.center();
    let size = rect.width.max(rect.height);
    stamp(
        frame,
        sprites,
        "assets/torchkeep/halo.png",
        centered(center.x, center.y, size * 4.2, size * 4.2),
    );
    stamp(frame, sprites, LANTERN, rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_only_samples_the_first_cell_of_a_starter_atlas() {
        let mut atlas = vec![0u8; 128 * 64 * 4];
        for row in atlas.as_chunks_mut::<{ 128 * 4 }>().0.iter_mut().take(32) {
            row[..32 * 4].fill(251);
        }
        let mut sprites = Sprites::new();
        sprites.insert("assets/atlas.png".into(), Handle::from_rgba(128, 64, atlas));
        cache_idle(&mut sprites);
        assert!(!sprites.contains_key(IDLE));
        sprites.insert(TILE.into(), Handle::from_rgba(1, 1, vec![0; 4]));
        cache_idle(&mut sprites);
        assert!(!sprites.contains_key(IDLE));
        for key in [CYPRESS, JACARANDA] {
            sprites.insert(key.into(), Handle::from_rgba(1, 1, vec![0; 4]));
        }
        cache_idle(&mut sprites);
        assert!(sprites.contains_key(LANTERN));
        assert!(WALL.iter().all(|key| sprites.contains_key(*key)));
        let Handle::Rgba {
            pixels,
            width,
            height,
            ..
        } = &sprites[IDLE]
        else {
            panic!("missing decoded idle pose");
        };
        assert_eq!((*width, *height), (32, 32));
        assert_eq!(pixels.len(), 32 * 32 * 4);
        assert!(pixels.iter().all(|&value| value == 251));
    }
}
