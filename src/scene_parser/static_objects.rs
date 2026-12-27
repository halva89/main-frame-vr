use super::{finite, numbers, parse_color, Cursor, Parser, SceneError, SourceLine};
use crate::render::mesh::Mesh;

pub(super) fn segments(line: &SourceLine, value: &str) -> Result<u32, SceneError> {
    value
        .parse::<u32>()
        .ok()
        .filter(|count| (3..=1024).contains(count))
        .ok_or_else(|| line.error("expected an integer segment count between 3 and 1024"))
}

fn positive(line: &SourceLine, value: f32, name: &str) -> Result<f32, SceneError> {
    if value > 0.0 {
        Ok(value)
    } else {
        Err(line.error(format!("{name} must be positive")))
    }
}

pub(super) fn parse_mesh(
    parser: &mut Parser<'_>,
    line: &SourceLine,
    cursor: &mut Cursor<'_>,
) -> Result<Mesh, SceneError> {
    let (shape, argument) = line.directive();
    if shape != "mesh" && !argument.is_empty() {
        return Err(line.error(format!("expected '{shape}' on its own line")));
    }
    let mut mesh = match shape {
        "cube" => {
            let size = cursor.require(line, "cube size")?;
            // Older thermal scenes include a numeric triplet on the size line.
            let value = if size.text.split_whitespace().count() == 3 {
                numbers::<3>(size, &size.text, "expected cube size")?[0]
            } else {
                finite(size, &size.text)?
            };
            Mesh::cube(positive(size, value, "cube size")?)
        }
        "sphere" => {
            let radius = cursor.require(line, "sphere radius")?;
            let radius = positive(radius, finite(radius, &radius.text)?, "sphere radius")?;
            let count = cursor.require(line, "sphere segment count")?;
            Mesh::sphere(radius, segments(count, &count.text)?)
        }
        "mesh" => {
            if argument.is_empty() {
                let path = cursor.require(line, "OBJ path")?;
                parser.obj(path, &path.text)?
            } else {
                parser.obj(line, argument)?
            }
        }
        "triangle" => {
            let mut vertex = || {
                let value = cursor.require(line, "triangle vertex")?;
                let [x, y] = numbers(value, &value.text, "expected vertex x y")?;
                Ok((x, y))
            };
            Mesh::triangle(vertex()?, vertex()?, vertex()?)
        }
        "square" => {
            let values = cursor.require(line, "square x y size")?;
            let [x, y, size] = numbers(values, &values.text, "expected square x y size")?;
            Mesh::square(x, y, positive(values, size, "square size")?)
        }
        "circle" => {
            let values = cursor.require(line, "circle x y radius segments")?;
            let fields: Vec<_> = values.text.split_whitespace().collect();
            let &[x, y, radius, count] = fields.as_slice() else {
                return Err(values.error("expected circle x y radius segments"));
            };
            Mesh::circle(
                finite(values, x)?,
                finite(values, y)?,
                positive(values, finite(values, radius)?, "circle radius")?,
                segments(values, count)?,
            )
        }
        _ => return Err(line.error(format!("unknown shape '{shape}'"))),
    };
    if matches!(shape, "triangle" | "square" | "circle") {
        let color = cursor.require(line, "RGB color")?;
        mesh.color = parse_color(color, &color.text)?;
    } else if let Some(color) = cursor
        .peek()
        .filter(|line| line.directive().0.parse::<f32>().is_ok())
    {
        mesh.color = parse_color(color, &color.text)?;
        cursor.next();
    }
    Ok(mesh)
}
