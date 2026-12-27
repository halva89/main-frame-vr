use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Debug)]
pub struct SceneError {
    pub path: PathBuf,
    pub line: Option<usize>,
    pub message: String,
}

impl fmt::Display for SceneError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}", self.path.display())?;
        if let Some(line) = self.line {
            write!(out, ":{line}")?;
        }
        write!(out, ": {}", self.message)
    }
}

impl std::error::Error for SceneError {}

#[derive(Clone, Debug)]
pub(crate) struct SourceLine {
    pub path: Arc<Path>,
    pub number: usize,
    pub text: String,
}

impl SourceLine {
    pub fn from_text(path: &Path, text: &str) -> Vec<Self> {
        let path: Arc<Path> = Arc::from(path);
        text.lines()
            .enumerate()
            .map(|(index, text)| Self {
                path: path.clone(),
                number: index + 1,
                text: without_comment(text).trim().to_owned(),
            })
            .collect()
    }

    pub fn error(&self, message: impl Into<String>) -> SceneError {
        SceneError {
            path: self.path.to_path_buf(),
            line: Some(self.number),
            message: message.into(),
        }
    }

    pub fn directive(&self) -> (&str, &str) {
        self.text
            .split_once(char::is_whitespace)
            .map_or((self.text.as_str(), ""), |(name, rest)| (name, rest.trim()))
    }

    pub fn directory(&self) -> &Path {
        self.path.parent().unwrap_or_else(|| Path::new("."))
    }
}

fn without_comment(text: &str) -> &str {
    let mut quoted = false;
    for (index, ch) in text.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '#' if !quoted => return &text[..index],
            _ => {}
        }
    }
    text
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FileStamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl FileStamp {
    pub fn read(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        Some(Self {
            modified: metadata.modified().ok(),
            len: metadata.len(),
        })
    }
}

pub(crate) type Dependencies = BTreeMap<PathBuf, Option<FileStamp>>;

pub(crate) fn track(dependencies: &mut Dependencies, path: &Path) -> Option<FileStamp> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    dependencies
        .entry(path.clone())
        .or_insert_with(|| FileStamp::read(&path))
        .clone()
}
