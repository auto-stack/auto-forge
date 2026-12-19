//! Original, editable PNG sprites for the TorchKeep starter room.
//! The tilemap, physics and instance positions remain in the project.
use image::{ImageFormat, Rgba, RgbaImage};
use std::{collections::BTreeMap, io::Cursor, sync::OnceLock};

type Pixel = Rgba<u8>;
const fn rgb(c: u32) -> Pixel {
    Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255])
}

fn dot(img: &mut RgbaImage, x: i32, y: i32, color: Pixel) {
    if let Some(p) = img.get_pixel_mut_checked(x as u32, y as u32) {
        *p = color;
    }
}

fn ellipse(img: &mut RgbaImage, x: i32, y: i32, w: i32, h: i32, color: Pixel) {
    for dy in -h..=h {
        for dx in -w..=w {
            if (dx * h).pow(2) + (dy * w).pow(2) <= (w * h).pow(2) {
                dot(img, x + dx, y + dy, color);
            }
        }
    }
}

fn figure(direction: usize, step: bool) -> RgbaImage {
    // Draw into one cell at a time to keep the cape within its frame.
    let mut img = RgbaImage::new(32, 32);
    ellipse(&mut img, 16, 29, 11, 2, Rgba([10, 19, 33, 130]));
    let hair = [
        "          kk   k      ",
        "        kkbbkkkbk     ",
        "    kkkkbbhhhhhbbkk   ",
        "     kbblhhlllhhhbbk  ",
        "    kbbhhlllhlhhbbbk  ",
        "   kbbbhlhhbhhbbbbbbk ",
        "  kkbbhbbbbbbbhbbnbbk ",
        "   kbnhbbhhnbbbnnnbbk ",
        "   knbnbnbnnnbnnsnnk  ",
        "  kknnnnnnsnnnsfsnnk  ",
        "   knnnsnffnffkfffnk  ",
        "    knffkfffffkfffk   ",
        "     knskfffpffssk    ",
        "      knsffffffsk     ",
        "       kkkkkkkkk      ",
    ];
    let coat = [
        "     kkkgmmmgggkk     ",
        "   kkgmmwwwwmmmmgk    ",
        "  kgmmgggmmmmgggdk    ",
        " kgmgkgdddgggddnbk    ",
        " kgkkgdbbllbbnbbbk    ",
        " kkggdbbblbbbnnbbkk   ",
        "  kgmdnbbbbbbnnkffk   ",
        " kgmmknrrryyyrrksk    ",
        " kgwgknnnnykynnnkk    ",
        " kgmgkbbnnyyynnnk     ",
        "  kgdknbbnknnbbnk     ",
        "   kkknnnkkknnnkk     ",
    ];
    let palette = |c| {
        rgb(match c {
            b'k' => 0x12132a,
            b'n' => 0x24223f,
            b'b' => 0x3d3f71,
            b'h' => 0x666cae,
            b'l' => 0xa2a8e6,
            b's' => 0xdf8366,
            b'f' => 0xffc79b,
            b'p' => 0xffa385,
            b'm' => 0x6cdeb0,
            b'w' => 0xc1ffe0,
            b'g' => 0x2d9b85,
            b'd' => 0x1d5662,
            b'y' => 0xffc15a,
            b'r' => 0x864441,
            _ => 0x12132a,
        })
    };
    let mirror = |x| if direction == 3 { 31 - x } else { x };
    let rise = i32::from(step);
    for (y, line) in hair.iter().chain(&coat).enumerate() {
        for (x, mut c) in line.bytes().enumerate() {
            if c == b' ' {
                continue;
            }
            if direction == 2
                && (8..=13).contains(&y)
                && !line[..x].trim().is_empty()
                && !line[x + 1..].trim().is_empty()
            {
                c = if y < 11 && !x.is_multiple_of(4) {
                    b'b'
                } else {
                    b'n'
                };
            }
            let dx = i32::from(direction % 2 == 1 && y < 15);
            dot(
                &mut img,
                mirror(5 + x as i32 + dx),
                1 + y as i32 - rise,
                palette(c),
            );
        }
    }
    for (side, x) in [11, 18].into_iter().enumerate() {
        let y = 27 - if step && side == 0 { 2 } else { 0 };
        for dy in 0..3 {
            for dx in 0..6 {
                let fill = if dy == 1 && dx > 0 && dx < 5 {
                    b'r'
                } else {
                    b'k'
                };
                dot(&mut img, mirror(x + dx), y + dy, palette(fill));
            }
        }
    }
    img
}

// Index-independent noise keeps each art asset byte-stable when another is edited.
fn hash(x: i32, y: i32, seed: i32) -> u32 {
    let v = ((x * 1297 + y * 104729 + seed * 2903) as u32).wrapping_mul(0x9e37_79b9);
    (v ^ (v >> 16)).wrapping_mul(0x85eb_ca6b) >> 12
}

fn masonry(raised: bool, seed: i32) -> RgbaImage {
    let mut img = RgbaImage::new(32, 32);
    let top = if raised { 18 } else { 32 };
    for y in 0..32 {
        for x in 0..32 {
            let grain = hash(x, y, seed);
            let block = hash(x / 5, y / 4, seed);
            let color = if y >= top {
                match (y, (x + if y >= 25 { 7 } else { 0 }) % 16) {
                    (18 | 24 | 31, _) | (_, 0) => 0x23253d,
                    (19 | 25, _) => 0x626081,
                    (_, 1..=2) => 0x494b6f,
                    _ => [0x3c4366, 0x454967, 0x474d6d, 0x515779][block as usize % 4],
                }
            } else if x == 31 || y == top - 1 || (x == 0 && y == 0) {
                if raised {
                    0x30304b
                } else {
                    0x203b48
                }
            } else if y == 0 || x == 0 || (y == top - 2 && !grain.is_multiple_of(3)) {
                if raised {
                    0x9d9cc5
                } else {
                    0x53777a
                }
            } else if raised {
                [0x6c739b, 0x727da0, 0x7884aa, 0x7d85aa][block as usize % 4]
            } else {
                [0x365f6b, 0x3a656c, 0x3e686f, 0x416c70, 0x37626a]
                    [(block as usize + seed as usize) % 5]
            };
            let mut p = rgb(color);
            let n = (grain % 9) as i16 - 4 + if grain.is_multiple_of(39) { 14 } else { 0 };
            for c in &mut p.0[..3] {
                *c = (*c as i16 + n).clamp(0, 255) as u8;
            }
            dot(&mut img, x, y, p);
        }
    }
    let edge = if seed % 2 == 0 { 0 } else { 31 };
    for i in 0..if raised { 55 } else { 17 } {
        let x = edge + (hash(i, 3, seed) % 21) as i32 - 10;
        let y = (hash(i, 4, seed) % if raised { 17 } else { 10 }) as i32;
        let moss = [0x274b4c, 0x3f6554, 0x5f8156, 0x86a356, 0xb1bf63];
        let tint = (hash(i, 9, seed) % 4) as usize;
        ellipse(&mut img, x, y + 1, 2, 1, rgb(moss[0]));
        ellipse(&mut img, x, y, 2, 1, rgb(moss[tint]));
        dot(&mut img, x, y - 1, rgb(moss[tint + 1]));
    }
    if raised {
        for i in [0, 2, 6] {
            let x = (edge - i).abs();
            for y in 15..(28 - i) {
                dot(&mut img, x, y, rgb(0x315353));
                dot(&mut img, x + (y % 2), y, rgb(0x76904a));
            }
        }
    }
    img
}

fn lamp() -> RgbaImage {
    let mut img = RgbaImage::new(24, 24);
    ellipse(&mut img, 12, 21, 9, 2, Rgba([12, 17, 34, 135]));
    for y in 0..22i32 {
        let width = match y {
            0 => 1,
            1..=3 => 2,
            4..=7 => y - 1,
            8 | 18 => 7,
            9..=17 => 5,
            _ => 3,
        };
        for x in -width..=width {
            let col = if x.abs() == width {
                0x2b1d3a
            } else if matches!(y, 8 | 18 | 20) {
                0x5c3031
            } else if (10..=17).contains(&y) && x.abs() < 4 {
                if x.abs() < 2 {
                    0xffffcd
                } else {
                    0xffc453
                }
            } else if x < 0 {
                0xc47338
            } else {
                0x914441
            };
            dot(&mut img, 12 + x, y, rgb(col));
        }
    }
    img
}

fn glow() -> RgbaImage {
    RgbaImage::from_fn(64, 64, |x, y| {
        let d = (x as f32 - 31.5).hypot(y as f32 - 31.5) / 32.0;
        Rgba([255, 183, 64, (163.0 * (1.0 - d).max(0.0).powi(2)) as u8])
    })
}

fn tree(purple: bool) -> RgbaImage {
    let mut img = RgbaImage::new(80, 80);
    let colors = if purple {
        [0x3d3263, 0x5a4887, 0x8161af, 0xa082d9, 0xc2a4f2, 0xe4bbf8]
    } else {
        [0x132238, 0x15324a, 0x19415a, 0x225369, 0x32687c, 0x548a8a]
    };
    for i in 0..40 {
        let x = 19 + (i as f32 * 0.7) as i32;
        for w in 0..7 {
            dot(
                &mut img,
                x + w,
                79 - i,
                rgb(if w < 5 { 0x292339 } else { 0x583c4d }),
            );
            dot(&mut img, x + w - i / 2, 79 - i, rgb(0x382a44));
        }
    }
    for i in 0..62 {
        let x = 9 + (hash(i, 51, 0) % 62) as i32;
        let y = 9 + (hash(i, 50, 0) % 43) as i32 + (x - 40).abs() / 4;
        if (x - 40).pow(2) + (y - 32).pow(2) * 2 > 1340 {
            continue;
        }
        ellipse(&mut img, x, y, 9, 7, rgb(colors[0]));
        for j in 0..50 {
            let dx = (hash(i, j, 1) % 19) as i32 - 9;
            let dy = (hash(i, j, 2) % 17) as i32 - 8;
            let value = (2 - dy / 4 + (hash(i, j, 3) % 3) as i32 - 1).clamp(0, 5);
            ellipse(
                &mut img,
                x + dx,
                y + dy,
                1 + (j % 2),
                1,
                rgb(colors[value as usize]),
            );
        }
    }
    img
}

/// Share deterministic seed assets across launcher refreshes.
pub fn starter_assets() -> BTreeMap<String, Vec<u8>> {
    static CACHE: OnceLock<BTreeMap<String, Vec<u8>>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let mut out = BTreeMap::new();
            let mut insert = |name: &str, mut img: RgbaImage| {
                // Deepen outlines while keeping the sunlit edges saturated.
                for pixel in img.pixels_mut() {
                    if pixel.0[3] == 255 {
                        for channel in &mut pixel.0[..3] {
                            *channel = (i16::from(*channel) * 116 / 100 - 18).clamp(0, 255) as u8;
                        }
                    }
                }
                let mut bytes = Cursor::new(Vec::new());
                img.write_to(&mut bytes, ImageFormat::Png)
                    .expect("small in-memory PNG");
                out.insert(format!("assets/{name}.png"), bytes.into_inner());
            };
            let mut atlas = RgbaImage::new(128, 64);
            for dir in 0..4 {
                for step in [false, true] {
                    image::imageops::replace(
                        &mut atlas,
                        &figure(dir, step),
                        dir as i64 * 32,
                        i64::from(step) * 32,
                    );
                }
            }
            insert("atlas", atlas);
            insert("torchkeep/lantern", lamp());
            insert("torchkeep/halo", glow());
            insert("torchkeep/jacaranda", tree(true));
            insert("torchkeep/cypress", tree(false));
            for i in 0..4 {
                insert(&format!("torchkeep/paving{i}"), masonry(false, i));
                insert(&format!("torchkeep/stone{i}"), masonry(true, i));
            }
            // One direction per column, resting pose above its walking pose.
            let mut animation = crate::sprite_anim2d::ForgeSpriteAnimDoc {
                actor_name: "hero".into(),
                ..Default::default()
            };
            for (index, direction) in ["south", "east", "north", "west"].into_iter().enumerate() {
                let x = index as u32 * 32;
                if let Some(clip) = animation.clips.get_mut(&format!("idle:{direction}")) {
                    clip.frames = vec![[x, 0, 32, 32]];
                }
                if let Some(clip) = animation.clips.get_mut(&format!("walk:{direction}")) {
                    clip.frames = vec![[x, 0, 32, 32], [x, 32, 32, 32]];
                }
            }
            out.insert(
                crate::sprite_anim2d::DEFAULT_ANIM_REL.into(),
                serde_json::to_vec_pretty(&animation).expect("starter animation"),
            );
            out
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starter_animation_addresses_individual_directional_cells() {
        let assets = starter_assets();
        let anim: crate::sprite_anim2d::ForgeSpriteAnimDoc =
            serde_json::from_slice(&assets[crate::sprite_anim2d::DEFAULT_ANIM_REL]).unwrap();
        let atlas = image::load_from_memory(&assets[&anim.spritesheet_path])
            .unwrap()
            .to_rgba8();
        assert_eq!(atlas.dimensions(), (128, 64));
        for (index, direction) in ["south", "east", "north", "west"].into_iter().enumerate() {
            let frames = &anim.clips[&format!("walk:{direction}")].frames;
            let x = index as u32 * 32;
            assert_eq!(frames, &[[x, 0, 32, 32], [x, 32, 32, 32]]);
            assert_eq!(anim.clips[&format!("idle:{direction}")].frames, frames[..1]);
            let pose = |y| image::imageops::crop_imm(&atlas, x, y, 32, 32).to_image();
            assert_ne!(pose(0), pose(32));
            assert_eq!(pose(0).get_pixel(0, 0).0[3], 0);
        }
    }
}
