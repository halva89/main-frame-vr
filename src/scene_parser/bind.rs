use std::path::Path;
use std::sync::Arc;
use winit::keyboard::KeyCode;

use super::{parse_color, Cursor, SceneError, SceneObject, SourceLine};
use crate::types::Color;

#[derive(Debug, Clone)]
pub struct Bind {
    pub key: KeyCode,
    pub body: String,
    pub(super) path: Arc<Path>,
    pub(super) lines: Vec<SourceLine>,
}

impl Bind {
    pub(super) fn parse(opening: &SourceLine, cursor: &mut Cursor<'_>) -> Result<Self, SceneError> {
        while cursor.peek().is_some_and(|line| line.text.is_empty()) {
            cursor.next();
        }
        let key_line = cursor.require(opening, "bind key")?;
        let (directive, value) = key_line.directive();
        let key = parse_key(value)
            .filter(|_| directive == "key")
            .ok_or_else(|| {
                key_line.error("expected 'key' followed by a supported uppercase key name")
            })?;
        let mut lines = Vec::new();
        loop {
            let line = cursor
                .next()
                .filter(|line| line.path == opening.path)
                .ok_or_else(|| opening.error("missing '.bind'"))?;
            match line.text.as_str() {
                ".bind" => break,
                "" => {}
                "bind" => return Err(line.error("nested bind or missing '.bind'")),
                _ => lines.push(line.clone()),
            }
        }
        if lines.is_empty() {
            return Err(opening.error("empty bind"));
        }
        let body = lines
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        Ok(Self {
            key,
            body,
            path: opening.path.clone(),
            lines,
        })
    }
}

pub(crate) enum BindValue {
    On,
    Off,
    Toggle,
}

impl BindValue {
    pub fn apply(self, current: bool) -> bool {
        match self {
            Self::On => true,
            Self::Off => false,
            Self::Toggle => !current,
        }
    }
}

pub(crate) enum BindCommand {
    Wireframe(BindValue),
    Thermal(BindValue),
    Camera(BindValue),
    Background(Color),
}

impl BindCommand {
    pub(super) fn parse(line: &SourceLine) -> Result<Option<Self>, SceneError> {
        let (name, value) = line.directive();
        if matches!(name, "wireframe" | "thermal" | "camera") {
            let value = match value {
                "on" | "true" | "1" => BindValue::On,
                "off" | "false" | "0" => BindValue::Off,
                "toggle" => BindValue::Toggle,
                _ => return Err(line.error(format!("expected '{name} on|off|toggle'"))),
            };
            return Ok(Some(match name {
                "wireframe" => Self::Wireframe(value),
                "thermal" => Self::Thermal(value),
                _ => Self::Camera(value),
            }));
        }
        if matches!(name, "background" | "bg") {
            return Ok(Some(Self::Background(parse_color(line, value)?)));
        }
        Ok(None)
    }
}

pub(crate) enum BindAction {
    Command(BindCommand),
    Object(SceneObject),
}

pub fn parse_key(name: &str) -> Option<KeyCode> {
    if name != name.to_ascii_uppercase() {
        return None;
    }
    Some(match name {
        "A" => KeyCode::KeyA,
        "B" => KeyCode::KeyB,
        "C" => KeyCode::KeyC,
        "D" => KeyCode::KeyD,
        "E" => KeyCode::KeyE,
        "F" => KeyCode::KeyF,
        "G" => KeyCode::KeyG,
        "H" => KeyCode::KeyH,
        "I" => KeyCode::KeyI,
        "J" => KeyCode::KeyJ,
        "K" => KeyCode::KeyK,
        "L" => KeyCode::KeyL,
        "M" => KeyCode::KeyM,
        "N" => KeyCode::KeyN,
        "O" => KeyCode::KeyO,
        "P" => KeyCode::KeyP,
        "Q" => KeyCode::KeyQ,
        "R" => KeyCode::KeyR,
        "S" => KeyCode::KeyS,
        "T" => KeyCode::KeyT,
        "U" => KeyCode::KeyU,
        "V" => KeyCode::KeyV,
        "W" => KeyCode::KeyW,
        "X" => KeyCode::KeyX,
        "Y" => KeyCode::KeyY,
        "Z" => KeyCode::KeyZ,
        "0" => KeyCode::Digit0,
        "1" => KeyCode::Digit1,
        "2" => KeyCode::Digit2,
        "3" => KeyCode::Digit3,
        "4" => KeyCode::Digit4,
        "5" => KeyCode::Digit5,
        "6" => KeyCode::Digit6,
        "7" => KeyCode::Digit7,
        "8" => KeyCode::Digit8,
        "9" => KeyCode::Digit9,
        "F1" => KeyCode::F1,
        "F2" => KeyCode::F2,
        "F3" => KeyCode::F3,
        "F4" => KeyCode::F4,
        "F5" => KeyCode::F5,
        "F6" => KeyCode::F6,
        "F7" => KeyCode::F7,
        "F8" => KeyCode::F8,
        "F9" => KeyCode::F9,
        "F10" => KeyCode::F10,
        "F11" => KeyCode::F11,
        "F12" => KeyCode::F12,
        "SPACE" => KeyCode::Space,
        "ENTER" => KeyCode::Enter,
        "ESCAPE" | "ESC" => KeyCode::Escape,
        "TAB" => KeyCode::Tab,
        "BACKSPACE" => KeyCode::Backspace,
        "ARROWUP" | "UP" => KeyCode::ArrowUp,
        "ARROWDOWN" | "DOWN" => KeyCode::ArrowDown,
        "ARROWLEFT" | "LEFT" => KeyCode::ArrowLeft,
        "ARROWRIGHT" | "RIGHT" => KeyCode::ArrowRight,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_uppercase_key_and_body() {
        let text = "bind\nkey F2\nwireframe toggle\ncube\n1\n1 0 0\n.bind\nsphere";
        let lines = SourceLine::from_text(Path::new("test.mff"), text);
        let mut cursor = Cursor {
            lines: &lines,
            index: 1,
        };
        let bind = Bind::parse(&lines[0], &mut cursor).unwrap();
        assert_eq!(bind.key, KeyCode::F2);
        assert_eq!(bind.body, "wireframe toggle\ncube\n1\n1 0 0");
        assert_eq!(cursor.index, 7);
        assert_eq!(parse_key("f2"), None);
    }
}
