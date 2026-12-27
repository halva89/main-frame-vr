use std::sync::atomic::{AtomicU64, Ordering};

use crate::animation::{AnimatedMesh, Keyframe};
use crate::math::Vec3;
use crate::render::mesh::Mesh;
use crate::types::Color;

use super::{finite, numbers, parse_color, Cursor, Parser, SceneError, SceneObject, SourceLine};

static ANIM_COUNTER: AtomicU64 = AtomicU64::new(0);

pub(super) fn parse_animated(
    parser: &mut Parser<'_>,
    opening: &SourceLine,
    cursor: &mut Cursor<'_>,
    temperature: f32,
) -> Result<SceneObject, SceneError> {
    let (_, argument) = opening.directive();
    let explicit_block = argument.ends_with('{');
    let argument = argument.trim_end_matches('{').trim();
    let (shape, options) = argument
        .split_once(char::is_whitespace)
        .unwrap_or((argument, ""));
    let geometry = match (shape, options.trim()) {
        ("mesh", path) => parser.obj(opening, path)?,
        ("sphere", "") => Mesh::sphere(0.5, 16),
        ("sphere", count) => Mesh::sphere(0.5, super::static_objects::segments(opening, count)?),
        ("cube", "") => Mesh::cube(1.0),
        ("square", "") => Mesh::square(0.0, 0.0, 1.0),
        ("circle", "") => Mesh::circle(0.0, 0.0, 0.5, 16),
        ("triangle" | "", "") => Mesh::triangle((-0.5, -0.5), (0.5, -0.5), (0.0, 0.5)),
        _ => {
            return Err(
                opening.error("expected animate triangle, square, circle, cube, sphere or mesh")
            )
        }
    };
    let mut keyframes = Vec::new();
    while let Some(line) = cursor
        .peek()
        .filter(|line| line.directive().0 == "keyframe")
    {
        cursor.next();
        let [time] = numbers(line, line.directive().1, "expected keyframe time")?;
        let frame = parse_keyframe(cursor, time)?;
        let last_time = keyframes
            .last()
            .map_or(0.0, |previous: &Keyframe| previous.time);
        if time < last_time {
            return Err(line.error("keyframe times must be nonnegative and ordered"));
        }
        keyframes.push(frame);
    }
    let duration = keyframes
        .last()
        .ok_or_else(|| opening.error("expected at least one keyframe"))?
        .time;
    if cursor.peek().is_some_and(|line| line.text == "}") {
        cursor.next();
    } else if explicit_block {
        return Err(opening.error("missing '}' after animation"));
    }
    let mesh = AnimatedMesh {
        name: format!(
            "anim_{}_{}",
            if shape.is_empty() { "triangle" } else { shape },
            ANIM_COUNTER.fetch_add(1, Ordering::Relaxed)
        ),
        keyframes,
        duration,
        vertices: geometry.vertices,
        indices: geometry.indices,
        normals: geometry.normals,
    };
    Ok(SceneObject::Animated(mesh, temperature))
}

fn parse_keyframe(cursor: &mut Cursor<'_>, time: f32) -> Result<Keyframe, SceneError> {
    let mut position = None;
    let mut color = None;
    while let Some(line) = cursor.peek() {
        let (name, value) = line.directive();
        match name {
            "position" | "pos" if position.is_none() => {
                position = Some(keyframe_position(line, value)?)
            }
            "color" if color.is_none() => color = Some(parse_color(line, value)?),
            _ if finite(line, name).is_ok() && position.is_none() => {
                position = Some(keyframe_position(line, &line.text)?)
            }
            _ if finite(line, name).is_ok() && color.is_none() => {
                color = Some(parse_color(line, &line.text)?)
            }
            _ => break,
        }
        cursor.next();
    }
    Ok(Keyframe::new(
        time,
        position.unwrap_or(Vec3::zero()),
        color.unwrap_or(Color::white()),
    ))
}

fn keyframe_position(line: &SourceLine, values: &str) -> Result<Vec3, SceneError> {
    if values.split_whitespace().count() == 2 {
        let [x, y] = numbers(line, values, "expected keyframe x y [z]")?;
        Ok(Vec3::new(x, y, 0.0))
    } else {
        let [x, y, z] = numbers(line, values, "expected keyframe x y [z]")?;
        Ok(Vec3::new(x, y, z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(s: &str) -> SceneObject {
        super::super::parse_scene_text(s).unwrap().1.remove(0)
    }

    #[test]
    fn test_parse_with_keywords() {
        let obj = parse_str(
            "animate circle\n\
             keyframe 0.0\n\
             pos 0.0 0.0 0.0\n\
             color 1.0 0.0 0.0\n\
             keyframe 2.0\n\
             pos 0.8 0.8 0.0\n\
             color 0.0 1.0 0.0\n\
             keyframe 4.0\n\
             pos 0.0 0.0 0.0\n\
             color 0.0 0.0 1.0",
        );
        let SceneObject::Animated(anim, _) = obj else {
            panic!("expected animated")
        };
        assert_eq!(anim.keyframes.len(), 3);
        assert_eq!(anim.keyframes[0].time, 0.0);
        assert_eq!(anim.keyframes[0].position, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(anim.keyframes[1].position, Vec3::new(0.8, 0.8, 0.0));
        assert_eq!(anim.keyframes[2].color, Color::new(0.0, 0.0, 1.0));
        assert_eq!(anim.duration, 4.0);
        assert_eq!(anim.vertices.len(), 3 * (16 + 2));
    }

    #[test]
    fn test_parse_raw_numbers_2d() {
        let obj = parse_str(
            "animate square\n\
             keyframe 0.0\n\
             0.0 0.0 0.0\n\
             1.0 0.0 0.0\n\
             keyframe 1.0\n\
             1.0 1.0 0.0\n\
             0.0 1.0 0.0",
        );
        let SceneObject::Animated(anim, _) = obj else {
            panic!("expected animated")
        };
        assert_eq!(anim.keyframes.len(), 2);
        assert_eq!(anim.keyframes[0].position, Vec3::new(0.0, 0.0, 0.0));
        assert_eq!(anim.keyframes[1].position, Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(anim.keyframes[0].color, Color::new(1.0, 0.0, 0.0));
        assert_eq!(anim.keyframes[1].color, Color::new(0.0, 1.0, 0.0));
        assert!(
            anim.name.starts_with("anim_square_"),
            "name should start with anim_square_, got: {}",
            anim.name
        );
    }

    #[test]
    fn test_unique_names() {
        let obj1 = parse_str("animate circle\nkeyframe 0.0\npos 0 0 0\ncolor 1 1 1");
        let obj2 = parse_str("animate circle\nkeyframe 0.0\npos 0 0 0\ncolor 1 1 1");
        let SceneObject::Animated(a1, _) = obj1 else {
            panic!()
        };
        let SceneObject::Animated(a2, _) = obj2 else {
            panic!()
        };
        assert_ne!(
            a1.name, a2.name,
            "two animations of same shape must have unique names"
        );
    }

    #[test]
    fn test_parse_color_optional() {
        let obj = parse_str("animate triangle\nkeyframe 0.0\npos 1.0 2.0 0.0");
        let SceneObject::Animated(anim, _) = obj else {
            panic!()
        };
        assert_eq!(anim.keyframes[0].position, Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(anim.keyframes[0].color, Color::white());
    }

    #[test]
    fn test_animate_cube_is_3d() {
        let obj = parse_str(
            "animate cube\n\
             keyframe 0.0\n\
             pos 0 0 0\n\
             color 1 0 0\n\
             keyframe 1.0\n\
             pos 1 0 0\n\
             color 0 1 0",
        );
        let SceneObject::Animated(anim, _) = obj else {
            panic!()
        };
        // Mesh::cube builds 24 vertices (4 per face) * 3 coords = 72 floats
        assert_eq!(
            anim.vertices.len(),
            72,
            "cube should have 24 vertices x 3 coords"
        );
        assert_eq!(
            anim.indices.len(),
            36,
            "cube should have 36 indices (6 faces x 2 tris x 3 idx)"
        );
        assert_eq!(
            anim.normals.len(),
            72,
            "cube should carry per-vertex normals"
        );
    }

    #[test]
    fn test_animate_sphere_is_3d() {
        let obj = parse_str(
            "animate sphere\n\
             keyframe 0.0\n\
             pos 0 0 0\n\
             color 1 1 1",
        );
        let SceneObject::Animated(anim, _) = obj else {
            panic!()
        };
        // Sphere with segments=16, rings=8 has (8+1)*(16+1) vertices
        let expected_verts = (8 + 1) * (16 + 1) * 3;
        assert_eq!(
            anim.vertices.len(),
            expected_verts,
            "sphere should have proper 3D vertices"
        );
    }

    #[test]
    fn test_animate_triangle_default_2d() {
        let obj = parse_str(
            "animate\n\
             keyframe 0.0\n\
             pos 0 0 0\n\
             color 1 1 1",
        );
        let SceneObject::Animated(anim, _) = obj else {
            panic!()
        };
        // Default fallback is a 2D triangle: 3 vertices x 3 coords
        assert_eq!(
            anim.vertices.len(),
            9,
            "omitting the shape creates a 2D triangle"
        );
    }

    #[test]
    fn test_stops_before_next_static_object() {
        let scene = "animate cube\nkeyframe 0\npos 0 0 0\ncolor 1 1 1\ncube\n1\n1 0 0";
        let (_, objects) = super::super::parse_scene_text(scene).unwrap();
        assert!(matches!(
            objects.as_slice(),
            [SceneObject::Animated(..), SceneObject::Static(..)]
        ));
    }
}
