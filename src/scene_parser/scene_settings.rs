use super::bind::Bind;
use crate::types::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RenderMode {
    Light,
    Heavy,
}

impl Default for RenderMode {
    fn default() -> Self {
        Self::Light
    }
}

// Антиалиасинг. None — без сглаживания, Msaa2/Msaa4 — мультисэмплинг,
// Fxaa — пост-обработка (дёшево, работает на всём кадре).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AaType {
    None,
    Msaa2,
    Msaa4,
    Fxaa,
}

impl Default for AaType {
    fn default() -> Self {
        Self::None
    }
}

impl AaType {
    pub fn sample_count(&self) -> u32 {
        match self {
            AaType::Msaa2 => 2,
            AaType::Msaa4 => 4,
            _ => 1,
        }
    }
}

pub struct SceneSettings {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub render_mode: RenderMode,
    pub aa_type: AaType,
    pub camera_enabled: bool,
    pub camera_pos: (f32, f32, f32),
    pub camera_target: (f32, f32, f32),
    pub decorated: bool,
    pub resizable: bool,
    pub wireframe: bool,
    pub texture: Option<String>,
    pub background: Color,
    pub thermal: bool,
    pub binds: Vec<Bind>,
    pub random_enabled: bool,
}

impl Default for SceneSettings {
    fn default() -> Self {
        Self {
            title: "main.frame".to_string(),
            width: 800,
            height: 600,
            render_mode: RenderMode::Light,
            aa_type: AaType::None,
            camera_enabled: true,
            camera_pos: (0.0, 0.0, 5.0),
            camera_target: (0.0, 0.0, 0.0),
            decorated: true,
            resizable: true,
            wireframe: false,
            texture: None,
            background: Color::new(0.63, 0.91, 1.0),
            thermal: false,
            binds: Vec::new(),
            random_enabled: false,
        }
    }
}

pub(super) fn apply(
    settings: &mut SceneSettings,
    line: &super::SourceLine,
) -> Result<bool, super::SceneError> {
    let (name, value) = line.directive();
    match name {
        "window" => {
            let dimensions: Vec<_> = value.split_whitespace().collect();
            let &[width, height] = dimensions.as_slice() else {
                return Err(line.error("expected window WIDTH HEIGHT"));
            };
            let dimension = |value: &str| {
                value
                    .parse::<u32>()
                    .ok()
                    .filter(|size| *size > 0)
                    .ok_or_else(|| line.error("window dimensions must be positive integers"))
            };
            (settings.width, settings.height) = (dimension(width)?, dimension(height)?);
        }
        "title" => settings.title = value.trim_matches('"').to_owned(),
        "aa-type" | "aa_type" => {
            settings.aa_type = match value.to_ascii_lowercase().as_str() {
                "none" | "off" | "0" => AaType::None,
                "msaa2" | "2x" => AaType::Msaa2,
                "msaa4" | "4x" | "msaa4w" => AaType::Msaa4,
                "fxaa" => AaType::Fxaa,
                _ => return Err(line.error("expected AA type none, msaa2, msaa4 or fxaa")),
            }
        }
        "render_mode" => {
            settings.render_mode = match value.to_ascii_lowercase().as_str() {
                "light" => RenderMode::Light,
                "heavy" => RenderMode::Heavy,
                _ => return Err(line.error("expected render mode light or heavy")),
            }
        }
        "camera_pos" | "camera_target" | "camera_look" => {
            let [x, y, z] = super::numbers(line, value, "expected three camera coordinates")?;
            if name == "camera_pos" {
                settings.camera_pos = (x, y, z);
            } else {
                settings.camera_target = (x, y, z);
            }
        }
        "camera" => settings.camera_enabled = boolean(line, value)?,
        "thermal" => settings.thermal = boolean(line, value)?,
        "decorated" => settings.decorated = boolean(line, value)?,
        "resizable" => settings.resizable = boolean(line, value)?,
        "wireframe" => settings.wireframe = boolean(line, value)?,
        "bg" | "background" => settings.background = super::parse_color(line, value)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn boolean(line: &super::SourceLine, value: &str) -> Result<bool, super::SceneError> {
    match value {
        "true" | "on" | "1" => Ok(true),
        "false" | "off" | "0" => Ok(false),
        _ => Err(line.error("expected on or off")),
    }
}
