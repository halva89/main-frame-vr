use std::path::Path;

use crate::math::Vec3;
use crate::render::mesh::{Mesh, TextureMode};
use crate::types::Color;

pub struct LoadedMesh {
    pub mesh: Mesh,
    pub position: Vec3,
    pub rotation: Vec3,
    pub scale: Vec3,
}

pub fn load_obj(path: &str) -> Option<LoadedMesh> {
    read_obj(Path::new(path)).ok()
}

pub(super) fn read_obj(path: &Path) -> Result<LoadedMesh, String> {
    let content = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut positions = Vec::new();
    let mut texcoords = Vec::new();
    let mut indices = Vec::new();
    let mut corners = Vec::new();

    for (number, raw) in content.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or_default();
        let mut fields = line.split_whitespace();
        let error = |message| format!("OBJ line {}: {message}", number + 1);
        match fields.next() {
            Some("v") => {
                positions.push(obj_values::<3>(fields).ok_or_else(|| error("invalid vertex"))?)
            }
            Some("vt") => texcoords
                .push(obj_values::<2>(fields).ok_or_else(|| error("invalid texture coordinate"))?),
            Some("f") => {
                let mut face = Vec::new();
                for field in fields {
                    let mut parts = field.split('/');
                    let vertex = obj_index(parts.next().unwrap_or_default(), positions.len())
                        .ok_or_else(|| error("invalid vertex index"))?;
                    let uv = match parts.next() {
                        Some(value) if !value.is_empty() => Some(
                            obj_index(value, texcoords.len())
                                .ok_or_else(|| error("invalid texture coordinate index"))?,
                        ),
                        _ => None,
                    };
                    face.push((vertex, uv));
                }
                if face.len() < 3 {
                    return Err(error("face needs at least three vertices"));
                }
                for edge in face[1..].windows(2) {
                    for (vertex, uv) in [face[0], edge[0], edge[1]] {
                        indices.push(vertex as u32);
                        corners.push((vertex, uv));
                    }
                }
            }
            _ => {}
        }
    }

    if indices.is_empty() {
        return Err("OBJ contains no faces".to_owned());
    }
    let has_uv = corners.iter().any(|(_, uv)| uv.is_some());
    let mut uvs = Vec::new();
    if has_uv {
        // Mesh stores one UV per vertex, so average the UVs at shared vertices.
        uvs.resize(positions.len() * 2, 0.0);
        let mut counts = vec![0; positions.len()];
        for (vertex, uv) in corners {
            if let Some(uv) = uv {
                uvs[vertex * 2] += texcoords[uv][0];
                uvs[vertex * 2 + 1] += texcoords[uv][1];
                counts[vertex] += 1;
            }
        }
        for (pair, count) in uvs.chunks_exact_mut(2).zip(counts) {
            if count > 0 {
                pair[0] /= count as f32;
                pair[1] /= count as f32;
            }
        }
    }
    let vertex_count = positions.len() as u32;
    let vertices: Vec<f32> = positions.into_iter().flatten().collect();
    let normals = Mesh::compute_smooth_normals(&vertices, &indices);
    let mesh = Mesh {
        vertices,
        normals,
        uvs,
        vertex_count,
        index_count: indices.len() as u32,
        indices,
        has_uv,
        color: Color::new(0.7, 0.7, 0.7),
        texture: None,
        texture_pixels: None,
        texture_mode: TextureMode::Expand,
        sphere_radius: None,
    };
    Ok(LoadedMesh {
        mesh,
        position: Vec3::zero(),
        rotation: Vec3::zero(),
        scale: Vec3::one(),
    })
}

fn obj_values<'a, const N: usize>(mut fields: impl Iterator<Item = &'a str>) -> Option<[f32; N]> {
    let mut values = [0.0_f32; N];
    for value in &mut values {
        *value = fields.next()?.parse().ok()?;
        if !value.is_finite() {
            return None;
        }
    }
    Some(values)
}

fn obj_index(field: &str, len: usize) -> Option<usize> {
    let index = field.parse::<isize>().ok()?;
    let offset = match index {
        ..=-1 => len.checked_sub(index.unsigned_abs())?,
        1.. => index as usize - 1,
        0 => return None,
    };
    (offset < len).then_some(offset)
}
