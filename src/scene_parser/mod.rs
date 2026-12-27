mod addons;
pub mod animated_objects;
pub mod bind;
pub mod mesh_loader;
pub mod scene_settings;
mod source;
mod static_objects;

pub use bind::Bind;
pub use scene_settings::{AaType, RenderMode, SceneSettings};
pub use source::SceneError;
pub(crate) use source::{Dependencies, FileStamp};

use crate::animation::AnimatedMesh;
use crate::math::Vec3;
use crate::physics::PhysicsProps;
use crate::render::mesh::{Mesh, TextureMode};
use crate::types::Color;
use addons::Evaluation;
use bind::{BindAction, BindCommand};
use source::{track, SourceLine};
use std::collections::{hash_map::Entry, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub enum SceneObject {
    Static(Mesh, Vec3, Vec3, Vec3, Option<PhysicsProps>, f32),
    Animated(AnimatedMesh, f32),
}

pub fn load_scene(path: impl AsRef<Path>) -> Result<(SceneSettings, Vec<SceneObject>), SceneError> {
    load_scene_tracked(path.as_ref(), &mut Dependencies::new(), Evaluation::Sample)
}

pub fn check_scene(
    path: impl AsRef<Path>,
) -> Result<(SceneSettings, Vec<SceneObject>), SceneError> {
    load_scene_tracked(path.as_ref(), &mut Dependencies::new(), Evaluation::Check)
}

pub(crate) fn load_scene_with_dependencies(
    path: &Path,
    dependencies: &mut Dependencies,
) -> Result<(SceneSettings, Vec<SceneObject>), SceneError> {
    load_scene_tracked(path, dependencies, Evaluation::Sample)
}

fn load_scene_tracked(
    path: &Path,
    dependencies: &mut Dependencies,
    mode: Evaluation,
) -> Result<(SceneSettings, Vec<SceneObject>), SceneError> {
    track(dependencies, path);
    let content = fs::read_to_string(path).map_err(|error| SceneError {
        path: path.to_path_buf(),
        line: None,
        message: error.to_string(),
    })?;
    parse_source(path, &content, dependencies, mode)
}

pub fn parse_scene_text(content: &str) -> Result<(SceneSettings, Vec<SceneObject>), SceneError> {
    parse_source(
        Path::new("<scene>"),
        content,
        &mut Dependencies::new(),
        Evaluation::Sample,
    )
}

fn parse_source(
    path: &Path,
    content: &str,
    dependencies: &mut Dependencies,
    mode: Evaluation,
) -> Result<(SceneSettings, Vec<SceneObject>), SceneError> {
    let mut random_enabled = false;
    let mut stack = path.canonicalize().into_iter().collect();
    let lines = addons::expand(
        SourceLine::from_text(path, content),
        &mut stack,
        &mut random_enabled,
        dependencies,
        mode,
    )?;
    let mut parser = Parser::new(dependencies);
    let mut settings = SceneSettings {
        random_enabled,
        ..SceneSettings::default()
    };
    let program = parser.parse(&lines, &mut settings, false)?;
    for bind in &settings.binds {
        parser.bind(bind, random_enabled, Evaluation::Check)?;
    }
    let objects = program
        .into_iter()
        .filter_map(|action| match action {
            BindAction::Object(object) => Some(object),
            BindAction::Command(_) => None,
        })
        .collect();
    Ok((settings, objects))
}

pub(crate) fn evaluate_bind(
    bind: &Bind,
    random_enabled: bool,
    dependencies: &mut Dependencies,
) -> Result<Vec<BindAction>, SceneError> {
    Parser::new(dependencies).bind(bind, random_enabled, Evaluation::Sample)
}

struct Parser<'a> {
    dependencies: &'a mut Dependencies,
    decoded_textures: HashMap<PathBuf, Arc<image::RgbaImage>>,
}

impl<'a> Parser<'a> {
    fn new(dependencies: &'a mut Dependencies) -> Self {
        Self {
            dependencies,
            decoded_textures: HashMap::new(),
        }
    }

    fn bind(
        &mut self,
        bind: &Bind,
        mut random_enabled: bool,
        mode: Evaluation,
    ) -> Result<Vec<BindAction>, SceneError> {
        let mut stack = bind.path.canonicalize().into_iter().collect();
        let lines = addons::expand(
            bind.lines.clone(),
            &mut stack,
            &mut random_enabled,
            self.dependencies,
            mode,
        )?;
        self.parse(&lines, &mut SceneSettings::default(), true)
    }

    fn parse(
        &mut self,
        lines: &[SourceLine],
        settings: &mut SceneSettings,
        inside_bind: bool,
    ) -> Result<Vec<BindAction>, SceneError> {
        let mut cursor = Cursor { lines, index: 0 };
        let mut program = Vec::new();
        let mut modifiers = Modifiers::default();
        while let Some(line) = cursor.next() {
            let (name, rest) = line.directive();
            if inside_bind {
                if let Some(command) = BindCommand::parse(line)? {
                    modifiers.finish()?;
                    program.push(BindAction::Command(command));
                    continue;
                }
            }
            match name {
                "bind" if !inside_bind => {
                    modifiers.finish()?;
                    settings.binds.push(Bind::parse(line, &mut cursor)?);
                }
                "position" | "pos" => {
                    let [x, y, z] = numbers(line, rest, "expected three coordinates")?;
                    modifiers.position = Vec3::new(x, y, z);
                    modifiers.start.get_or_insert(line);
                }
                "rotation" | "scale" => {
                    let [x, y, z] = numbers(line, rest, "expected three values")?;
                    if name == "rotation" {
                        modifiers.rotation = Vec3::new(x, y, z);
                    } else {
                        modifiers.scale = Vec3::new(x, y, z);
                    }
                    modifiers.start.get_or_insert(line);
                }
                "physics:" | "physics" => {
                    modifiers.physics = Some(parse_physics(line)?);
                    modifiers.start.get_or_insert(line);
                }
                "temp" => {
                    let [temperature] = numbers(line, rest, "expected a temperature")?;
                    modifiers.temperature = temperature;
                    modifiers.start.get_or_insert(line);
                }
                "animate" => {
                    let object = animated_objects::parse_animated(
                        self,
                        line,
                        &mut cursor,
                        modifiers.temperature,
                    )?;
                    program.push(BindAction::Object(object));
                    modifiers = Modifiers::default();
                }
                "cube" | "sphere" | "mesh" | "triangle" | "square" | "circle" => {
                    let mut mesh = static_objects::parse_mesh(self, line, &mut cursor)?;
                    if let Some(texture) =
                        cursor.peek().filter(|line| line.directive().0 == "texture")
                    {
                        let (path, mode, pixels) = self.texture(texture, true)?;
                        mesh.texture = Some(path);
                        mesh.texture_pixels = Some(pixels);
                        mesh.texture_mode = mode;
                        cursor.next();
                    }
                    let current = std::mem::take(&mut modifiers);
                    program.push(BindAction::Object(SceneObject::Static(
                        mesh,
                        current.position,
                        current.rotation,
                        current.scale,
                        current.physics,
                        current.temperature,
                    )));
                }
                "texture" if !inside_bind => {
                    modifiers.finish()?;
                    settings.texture = Some(self.texture(line, false)?.0);
                }
                _ if !inside_bind && scene_settings::apply(settings, line)? => {
                    modifiers.finish()?;
                }
                _ => {
                    return Err(
                        line.error(format!("unknown directive or unexpected value '{name}'"))
                    )
                }
            }
        }
        modifiers.finish()?;
        Ok(program)
    }

    fn asset(&mut self, line: &SourceLine, name: &str) -> Result<PathBuf, SceneError> {
        let relative = Path::new(name);
        let scene = line.directory().join(relative);
        let exe = std::env::current_exe().ok();
        let bundled = exe
            .as_deref()
            .and_then(Path::parent)
            .map(|path| path.join(relative));
        for path in std::iter::once(scene.as_path())
            .chain(bundled.as_deref())
            .chain(std::iter::once(relative))
        {
            if track(self.dependencies, path).is_some() {
                return std::path::absolute(path).map_err(|error| line.error(error.to_string()));
            }
        }
        Err(line.error(format!("asset not found: {}", scene.display())))
    }

    fn obj(&mut self, line: &SourceLine, argument: &str) -> Result<Mesh, SceneError> {
        let name = path_argument(argument).map_err(|error| line.error(error))?;
        let path = self.asset(line, name)?;
        mesh_loader::read_obj(&path)
            .map(|loaded| loaded.mesh)
            .map_err(|error| line.error(format!("{}: {error}", path.display())))
    }

    fn texture(
        &mut self,
        line: &SourceLine,
        allow_mode: bool,
    ) -> Result<(String, TextureMode, Arc<image::RgbaImage>), SceneError> {
        let (_, rest) = line.directive();
        let (name, flag) = if allow_mode {
            split_path(rest).map_err(|error| line.error(error))?
        } else {
            (path_argument(rest).map_err(|error| line.error(error))?, "")
        };
        let mode = match flag {
            "" | "expand" => TextureMode::Expand,
            "fill" => TextureMode::Fill,
            _ => return Err(line.error("expected texture mode 'expand' or 'fill'")),
        };
        let path = self.asset(line, name)?;
        let pixels = match self.decoded_textures.entry(path.clone()) {
            Entry::Occupied(entry) => Arc::clone(entry.get()),
            Entry::Vacant(entry) => {
                let pixels = image::open(&path)
                    .map_err(|error| line.error(format!("{}: {error}", path.display())))?
                    .into_rgba8();
                Arc::clone(entry.insert(Arc::new(pixels)))
            }
        };
        Ok((path.to_string_lossy().into_owned(), mode, pixels))
    }
}

struct Cursor<'a> {
    lines: &'a [SourceLine],
    index: usize,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<&'a SourceLine> {
        self.lines.get(self.index)
    }

    fn next(&mut self) -> Option<&'a SourceLine> {
        let line = self.peek()?;
        self.index += 1;
        Some(line)
    }

    fn require(
        &mut self,
        opening: &SourceLine,
        expected: &str,
    ) -> Result<&'a SourceLine, SceneError> {
        self.next()
            .ok_or_else(|| opening.error(format!("expected {expected} on the next line")))
    }
}

struct Modifiers<'a> {
    start: Option<&'a SourceLine>,
    position: Vec3,
    rotation: Vec3,
    scale: Vec3,
    physics: Option<PhysicsProps>,
    temperature: f32,
}

impl Default for Modifiers<'_> {
    fn default() -> Self {
        Self {
            start: None,
            position: Vec3::zero(),
            rotation: Vec3::zero(),
            scale: Vec3::one(),
            physics: None,
            temperature: 0.0,
        }
    }
}

impl Modifiers<'_> {
    fn finish(&self) -> Result<(), SceneError> {
        match self.start {
            Some(line) => Err(line.error("object properties must be followed by an object")),
            None => Ok(()),
        }
    }
}

fn parse_physics(line: &SourceLine) -> Result<PhysicsProps, SceneError> {
    let (_, values) = line
        .text
        .split_once(':')
        .ok_or_else(|| line.error("expected 'physics: m=..., f=..., p=...'"))?;
    let mut props = PhysicsProps::default();
    for property in values.split(',') {
        let (key, value) = property
            .split_once('=')
            .ok_or_else(|| line.error("expected a physics property in the form name=value"))?;
        let value = finite(line, value.trim().trim_end_matches('g').trim())?;
        match key.trim() {
            "m" | "mass" => props.mass = value,
            "f" | "restitution" | "elasticity" if value >= 0.0 => props.restitution = value,
            "p" | "density" if value >= 0.0 => props.density = value,
            "f" | "restitution" | "elasticity" => {
                return Err(line.error("restitution must be nonnegative"))
            }
            "p" | "density" => return Err(line.error("density must be nonnegative")),
            _ => return Err(line.error(format!("unknown physics property '{key}'"))),
        }
    }
    Ok(props)
}

fn finite(line: &SourceLine, value: &str) -> Result<f32, SceneError> {
    value
        .parse::<f32>()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(|| line.error(format!("expected a finite number, found '{value}'")))
}

fn numbers<const N: usize>(
    line: &SourceLine,
    values: &str,
    expected: &str,
) -> Result<[f32; N], SceneError> {
    let mut result = [0.0; N];
    let mut values = values.split_whitespace();
    for value in &mut result {
        *value = finite(line, values.next().ok_or_else(|| line.error(expected))?)?;
    }
    if values.next().is_some() {
        return Err(line.error(expected));
    }
    Ok(result)
}

fn parse_color(line: &SourceLine, values: &str) -> Result<Color, SceneError> {
    let [red, green, blue] = numbers(line, values, "expected RGB color")?;
    Ok(Color::new(red, green, blue))
}

fn path_argument(value: &str) -> Result<&str, &'static str> {
    let (path, remainder) = split_path(value)?;
    if remainder.is_empty() {
        Ok(path)
    } else {
        Err("quote paths containing spaces")
    }
}

fn split_path(value: &str) -> Result<(&str, &str), &'static str> {
    let (path, remainder) = if let Some(value) = value.strip_prefix('"') {
        value.split_once('"').ok_or("unclosed quoted path")?
    } else {
        value.split_once(char::is_whitespace).unwrap_or((value, ""))
    };
    if path.is_empty() {
        return Err("expected a file path");
    }
    Ok((path, remainder.trim()))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bind_body_is_deferred_and_following_scene_is_parsed() {
        let source = "window 640 480\nbind\nkey F2\nwireframe toggle\nposition 2 0 0\ncube\n1\n1 0 0\n.bind\nsphere\n0.5\n8\n0 1 0\n";
        let (settings, objects) = parse_scene_text(source).unwrap();
        assert_eq!((settings.width, settings.height), (640, 480));
        assert_eq!(settings.binds.len(), 1);
        assert_eq!(settings.binds[0].key, winit::keyboard::KeyCode::F2);
        assert_eq!(objects.len(), 1);
        assert!(matches!(objects[0], SceneObject::Static(_, _, _, _, _, _)));
    }

    #[test]
    fn static_obj_and_temperature_survive_settings_parse() {
        let scene =
            std::env::temp_dir().join(format!("main_frame_parser_{}.mff", std::process::id()));
        let obj = format!("{}/assets/cube.obj", env!("CARGO_MANIFEST_DIR"));
        fs::write(
            &scene,
            format!("window 640 480\ntemp 42\nmesh \"{}\"\n0.1 0.2 0.3\n", obj),
        )
        .unwrap();
        let (settings, objects) = load_scene(&scene).unwrap();
        fs::remove_file(scene).unwrap();
        assert_eq!((settings.width, settings.height), (640, 480));
        assert_eq!(objects.len(), 1);
        let SceneObject::Static(mesh, _, _, _, _, temp) = &objects[0] else {
            panic!("expected static mesh")
        };
        assert!(!mesh.indices.is_empty());
        assert_eq!(*temp, 42.0);
        assert_eq!(mesh.color, Color::new(0.1, 0.2, 0.3));
    }

    #[test]
    fn thermal_demo_keeps_each_temperature() {
        let scene = format!("{}/assets/thermal.mff", env!("CARGO_MANIFEST_DIR"));
        let (settings, objects) = load_scene(&scene).unwrap();
        assert!(settings.thermal);
        let temps: Vec<f32> = objects
            .iter()
            .filter_map(|obj| match obj {
                SceneObject::Static(_, _, _, _, _, temp) => Some(*temp),
                _ => None,
            })
            .collect();
        assert_eq!(
            temps,
            vec![0.0, -30.0, 0.0, 40.0, 300.0, 800.0, 2000.0, 15.0, 60.0, 1200.0, 3500.0]
        );
    }

    #[test]
    fn main_scene_combines_render_physics_animation_and_binds() {
        let scene = format!("{}/assets/main.mff", env!("CARGO_MANIFEST_DIR"));
        let (settings, objects) = load_scene(&scene).unwrap();
        assert!(
            objects.len() >= 20,
            "main scene has only {} objects",
            objects.len()
        );
        assert_eq!(settings.binds.len(), 6);
        assert!(settings.random_enabled);
        assert!(settings
            .binds
            .iter()
            .any(|bind| bind.key == winit::keyboard::KeyCode::Space));
        let spawn = settings
            .binds
            .iter()
            .find(|bind| bind.key == winit::keyboard::KeyCode::Space)
            .unwrap();
        assert!(spawn
            .body
            .contains("position randnum(-9, 9) 6 randnum(-7, 7)"));
        assert!(settings
            .binds
            .iter()
            .any(|bind| bind.key == winit::keyboard::KeyCode::F6));
        assert!(objects
            .iter()
            .any(|object| matches!(object, SceneObject::Animated(_, _))));
        assert!(objects.iter().any(|object| matches!(object, SceneObject::Static(mesh, _, _, _, _, _) if mesh.texture.is_some())));
        assert!(objects
            .iter()
            .any(|object| matches!(object, SceneObject::Static(_, _, _, _, Some(_), _))));
        assert!(
            mesh_loader::load_obj(&format!("{}/assets/cube.obj", env!("CARGO_MANIFEST_DIR")))
                .is_some()
        );
    }

    #[test]
    fn random_demo_imports_fragment_and_keeps_bind_deferred() {
        let scene = format!("{}/assets/random_demo.mff", env!("CARGO_MANIFEST_DIR"));
        let (settings, objects) = load_scene(&scene).unwrap();
        assert!(settings.random_enabled);
        assert_eq!(objects.len(), 2);
        assert_eq!(settings.binds.len(), 1);
        assert!(settings.binds[0].body.contains("randnum("));
        let SceneObject::Static(_, position, _, _, _, _) = &objects[1] else {
            panic!("expected sphere")
        };
        assert!((-4.0..=4.0).contains(&position.x));
        assert!(position.z == -2.0 || position.z == 2.0);
    }
}
