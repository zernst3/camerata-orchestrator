//! Small mesh builders. Everything is geometry made in code.

use three_d::*;

const TAU: f32 = std::f32::consts::TAU;

/// The side of a cylinder around the z axis, from -depth/2 to +depth/2, smooth normals.
pub fn tube(radius: f32, depth: f32, segs: u32) -> CpuMesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices: Vec<u16> = Vec::new();
    for ring in 0..2 {
        let z = if ring == 0 { -depth / 2.0 } else { depth / 2.0 };
        for j in 0..=segs {
            let a = TAU * j as f32 / segs as f32;
            positions.push(vec3(a.cos() * radius, a.sin() * radius, z));
            normals.push(vec3(a.cos(), a.sin(), 0.0));
        }
    }
    let row = segs + 1;
    for j in 0..segs {
        let (a, b, c, d) = (j, j + 1, row + j, row + j + 1);
        indices.extend([a, b, d, a, d, c].map(|v| v as u16));
    }
    CpuMesh {
        positions: Positions::F32(positions),
        normals: Some(normals),
        indices: Indices::U16(indices),
        ..Default::default()
    }
}

/// A flat disc facing +z at height z, with uvs spanning the full texture.
pub fn face_disc(radius: f32, z: f32, segs: u32) -> CpuMesh {
    let mut positions = vec![vec3(0.0, 0.0, z)];
    let mut uvs = vec![vec2(0.5, 0.5)];
    for j in 0..segs {
        let a = TAU * j as f32 / segs as f32;
        positions.push(vec3(a.cos() * radius, a.sin() * radius, z));
        uvs.push(vec2(0.5 + 0.5 * a.cos(), 0.5 - 0.5 * a.sin()));
    }
    let mut indices: Vec<u16> = Vec::new();
    for j in 0..segs {
        indices.extend([0, 1 + j, 1 + (j + 1) % segs].map(|v| v as u16));
    }
    let n = positions.len();
    CpuMesh {
        positions: Positions::F32(positions),
        normals: Some(vec![vec3(0.0, 0.0, 1.0); n]),
        uvs: Some(uvs),
        indices: Indices::U16(indices),
        ..Default::default()
    }
}

/// An open cone with its apex at the origin, opening toward -y, with outward normals.
pub fn open_cone(radius: f32, height: f32, segs: u32) -> CpuMesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices: Vec<u16> = Vec::new();
    let slant = (radius * radius + height * height).sqrt();
    for ring in 0..2 {
        for j in 0..=segs {
            let a = TAU * j as f32 / segs as f32;
            let (c, s) = (a.cos(), a.sin());
            let r = if ring == 0 { 0.0 } else { radius };
            let y = if ring == 0 { 0.0 } else { -height };
            positions.push(vec3(c * r, y, s * r));
            normals.push(vec3(c * height / slant, radius / slant, s * height / slant));
        }
    }
    let row = segs + 1;
    for j in 0..segs {
        let (a, b, c, d) = (j, j + 1, row + j, row + j + 1);
        indices.extend([a, c, d, a, d, b].map(|v| v as u16));
    }
    CpuMesh {
        positions: Positions::F32(positions),
        normals: Some(normals),
        indices: Indices::U16(indices),
        ..Default::default()
    }
}
