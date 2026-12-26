//! The 26-letter drum dial, drawn per pixel in code. No image files, no fonts.

use crate::colors::{rgb, Colors, Rgb};
use crate::motion::LETTERS;
use three_d::*;

/// A 5x7 bitmap for each letter A to Z. Each row is 5 bits, top row first.
const GLYPHS: [[u8; 7]; 26] = [
    [
        0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
    ], // A
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
    ], // B
    [
        0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
    ], // C
    [
        0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
    ], // D
    [
        0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
    ], // E
    [
        0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
    ], // F
    [
        0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
    ], // G
    [
        0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
    ], // H
    [
        0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
    ], // I
    [
        0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100,
    ], // J
    [
        0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
    ], // K
    [
        0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
    ], // L
    [
        0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
    ], // M
    [
        0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
    ], // N
    [
        0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
    ], // O
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
    ], // P
    [
        0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
    ], // Q
    [
        0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
    ], // R
    [
        0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
    ], // S
    [
        0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
    ], // T
    [
        0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
    ], // U
    [
        0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
    ], // V
    [
        0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
    ], // W
    [
        0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
    ], // X
    [
        0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
    ], // Y
    [
        0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
    ], // Z
];

const TAU: f32 = std::f32::consts::TAU;
const SECTOR: f32 = TAU / LETTERS as f32;

/// The dial as it looks on screen, in sRGB values. Radii are in dial units
/// (the 256 px canvas has the rim at 128 px, so 122 px is 0.953).
fn sample(x: f32, y: f32, colors: &Colors) -> Rgb {
    let shade = |accepted: u32| colors.face_shade(accepted);
    let r = (x * x + y * y).sqrt();
    if r > 0.953 {
        return shade(0x16294f);
    }
    // Index mark: one orange block at the top of the dial, 96 to 122 px out.
    if x.abs() < 0.0313 && y > 0.75 && y < 0.953 {
        return rgb(0xffb15c);
    }
    // Hub, then the inner disc with its bright edge.
    if r < 0.125 {
        return shade(0xc8dcf5);
    }
    if r < 0.547 {
        return if r > 0.523 {
            shade(0x6f9be0)
        } else {
            shade(0x21407a)
        };
    }
    let theta = x.atan2(y).rem_euclid(TAU);
    let k = (theta / SECTOR).round() as usize % LETTERS as usize;
    let phi = theta - k as f32 * SECTOR;
    let u = r * phi.sin();
    let s = r * phi.cos();
    // Tick mark at each letter, 106 to 120 px out and 4 px wide.
    if u.abs() < 0.0156 && s > 0.828 && s < 0.9375 {
        return shade(0x9cc6ff);
    }
    // Letter: about 16 px tall and 12 px wide, centred 92 px out.
    let (half_w, top, cell_w, cell_h) = (0.05, 0.79, 0.02, 0.0179);
    if u.abs() < half_w && s < top && s > top - 7.0 * cell_h {
        let col = (((u + half_w) / cell_w) as usize).min(4);
        let row = (((top - s) / cell_h) as usize).min(6);
        if GLYPHS[k][row] >> (4 - col) & 1 == 1 {
            return shade(0xcfe2ff);
        }
    }
    shade(0x0a1428)
}

/// Builds the dial as an RGBA texture. 2x2 supersampling keeps the glyphs clean.
pub fn dial_texture(size: u32, colors: &Colors) -> CpuTexture {
    let mut data: Vec<[f16; 4]> = Vec::with_capacity((size * size) as usize);
    let half = size as f32 / 2.0;
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 3];
            for sy in 0..2 {
                for sx in 0..2 {
                    let x = (px as f32 + 0.25 + 0.5 * sx as f32) / half - 1.0;
                    let y = 1.0 - (py as f32 + 0.25 + 0.5 * sy as f32) / half;
                    let c = sample(x, y, colors);
                    for i in 0..3 {
                        acc[i] += c[i] / 4.0;
                    }
                }
            }
            // The colours above are sRGB and the shader wants the decoded
            // values. three-d has no sRGB texture upload, so decode here and keep half floats.
            let lin = |c: f32| {
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            data.push([
                f16::from_f32(lin(acc[0])),
                f16::from_f32(lin(acc[1])),
                f16::from_f32(lin(acc[2])),
                f16::from_f32(1.0),
            ]);
        }
    }
    CpuTexture {
        name: "dial".to_string(),
        data: TextureData::RgbaF16(data),
        width: size,
        height: size,
        min_filter: Interpolation::Linear,
        mag_filter: Interpolation::Linear,
        mipmap: Some(Mipmap::default()),
        wrap_s: Wrapping::ClampToEdge,
        wrap_t: Wrapping::ClampToEdge,
    }
}
