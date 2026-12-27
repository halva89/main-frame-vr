use rand::Rng;
use std::fs;
use std::path::{Path, PathBuf};

use super::source::{track, Dependencies, SceneError, SourceLine};

#[derive(Clone, Copy)]
pub(super) enum Evaluation {
    Sample,
    Check,
}

pub(super) fn expand(
    lines: Vec<SourceLine>,
    stack: &mut Vec<PathBuf>,
    random_enabled: &mut bool,
    dependencies: &mut Dependencies,
    mode: Evaluation,
) -> Result<Vec<SourceLine>, SceneError> {
    let mut output = Vec::new();
    let mut in_bind = false;
    for mut line in lines {
        if in_bind || line.text == "bind" {
            in_bind = line.text != ".bind";
            output.push(line);
            continue;
        }
        if let ("use", argument) = line.directive() {
            let target = super::path_argument(argument).map_err(|error| line.error(error))?;
            if target == "random.lib" {
                check_random_manifest(dependencies).map_err(|error| line.error(error))?;
                *random_enabled = true;
            } else if target.ends_with(".mff") {
                let path = line.directory().join(target);
                track(dependencies, &path);
                let canonical = path.canonicalize().map_err(|error| {
                    line.error(format!("cannot import {}: {error}", path.display()))
                })?;
                if stack.len() >= 16 || stack.contains(&canonical) {
                    return Err(line.error(format!(
                        "recursive or too deep MFF import: {}",
                        path.display()
                    )));
                }
                let text = fs::read_to_string(&path).map_err(|error| {
                    line.error(format!("cannot import {}: {error}", path.display()))
                })?;
                stack.push(canonical);
                let imported = expand(
                    SourceLine::from_text(&path, &text),
                    stack,
                    random_enabled,
                    dependencies,
                    mode,
                )?;
                stack.pop();
                output.extend(imported);
            } else {
                return Err(line.error(format!("unknown addon or library: {target}")));
            }
        } else if !line.text.is_empty() {
            // Validate every nested choice before sampling a value for the scene.
            let checked = evaluate_line(&line.text, *random_enabled, Evaluation::Check, 0)
                .map_err(|error| line.error(error))?;
            line.text = match mode {
                Evaluation::Check => checked,
                Evaluation::Sample if checked == line.text => checked,
                Evaluation::Sample => evaluate_line(&line.text, *random_enabled, mode, 0)
                    .map_err(|error| line.error(error))?,
            };
            output.push(line);
        }
    }
    Ok(output)
}

fn check_random_manifest(dependencies: &mut Dependencies) -> Result<(), String> {
    let exe = std::env::current_exe().ok();
    let bundled = exe
        .as_deref()
        .and_then(Path::parent)
        .map(|dir| dir.join("addons/random.lib"));
    let local = PathBuf::from("addons/random.lib");
    for path in bundled.iter().chain(std::iter::once(&local)) {
        if track(dependencies, path).is_none() {
            continue;
        }
        let manifest =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        let directives: Vec<&str> = manifest
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
        if directives == ["addon random", "functions randnum choice"] {
            return Ok(());
        }
        return Err(format!("invalid random addon manifest: {}", path.display()));
    }
    Err("random.lib not found in addons/ next to executable or in working directory".to_string())
}

fn evaluate_line(
    line: &str,
    random_enabled: bool,
    mode: Evaluation,
    depth: usize,
) -> Result<String, String> {
    if depth >= 32 {
        return Err("random expressions are nested too deeply".to_string());
    }
    let mut result = line.to_string();
    for _ in 0..64 {
        let next = [
            ("randnum", find_call(&result, "randnum(")),
            ("choice", find_call(&result, "choice(")),
        ]
        .into_iter()
        .filter_map(|(name, start)| start.map(|start| (name, start)))
        .min_by_key(|(_, start)| *start);
        let Some((name, start)) = next else {
            return Ok(result);
        };
        if !random_enabled {
            return Err(format!("{name} requires `use random.lib`: {line}"));
        }
        let open = start + name.len();
        let close =
            closing_paren(&result, open).ok_or_else(|| format!("unclosed {name} call: {line}"))?;
        let args = split_args(&result[open + 1..close])?;
        let value = match name {
            "randnum" => {
                if args.len() != 2 {
                    return Err(format!("randnum needs exactly two numbers: {line}"));
                }
                let min = evaluate_line(args[0].trim(), true, mode, depth + 1)?;
                let max = evaluate_line(args[1].trim(), true, mode, depth + 1)?;
                if let (Ok(min), Ok(max)) = (min.parse::<i64>(), max.parse::<i64>()) {
                    if min > max {
                        return Err(format!("randnum minimum exceeds maximum: {line}"));
                    }
                    match mode {
                        Evaluation::Sample => rand::rng().random_range(min..=max).to_string(),
                        Evaluation::Check => min.to_string(),
                    }
                } else {
                    let min = min
                        .parse::<f64>()
                        .map_err(|_| format!("invalid randnum minimum: {line}"))?;
                    let max = max
                        .parse::<f64>()
                        .map_err(|_| format!("invalid randnum maximum: {line}"))?;
                    if !min.is_finite() || !max.is_finite() || min > max || !(max - min).is_finite()
                    {
                        return Err(format!("invalid randnum range: {line}"));
                    }
                    match mode {
                        Evaluation::Sample => rand::rng().random_range(min..=max).to_string(),
                        Evaluation::Check => min.to_string(),
                    }
                }
            }
            "choice" => {
                if args.is_empty() || args.iter().any(|arg| arg.trim().is_empty()) {
                    return Err(format!("choice needs one or more values: {line}"));
                }
                match mode {
                    Evaluation::Sample => {
                        let index = rand::rng().random_range(0..args.len());
                        evaluate_line(args[index].trim(), true, mode, depth + 1)?
                    }
                    Evaluation::Check => {
                        let first = evaluate_line(args[0].trim(), true, mode, depth + 1)?;
                        for arg in &args[1..] {
                            evaluate_line(arg.trim(), true, mode, depth + 1)?;
                        }
                        first
                    }
                }
            }
            _ => unreachable!(),
        };
        result.replace_range(start..=close, &value);
    }
    Err(format!("too many random expressions: {line}"))
}

fn find_call(input: &str, call: &str) -> Option<usize> {
    let mut quoted = false;
    for (offset, ch) in input.char_indices() {
        if ch == '"' {
            quoted = !quoted;
        }
        if !quoted
            && input[offset..].starts_with(call)
            && !input[..offset].ends_with(|ch: char| ch.is_ascii_alphanumeric() || ch == '_')
        {
            return Some(offset);
        }
    }
    None
}

fn closing_paren(input: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut quoted = false;
    for (offset, ch) in input[open..].char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

fn split_args(input: &str) -> Result<Vec<&str>, String> {
    if input.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut args = Vec::new();
    let mut depth = 0;
    let mut quoted = false;
    let mut start = 0;
    for (index, ch) in input.char_indices() {
        match ch {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                args.push(&input[start..index]);
                start = index + 1;
            }
            _ => {}
        }
        if depth < 0 {
            return Err(format!("invalid choice/randnum arguments: {input}"));
        }
    }
    if quoted || depth != 0 {
        return Err(format!("invalid choice/randnum arguments: {input}"));
    }
    args.push(&input[start..]);
    Ok(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_functions_require_import_and_keep_ranges() {
        let evaluate = |text, enabled| evaluate_line(text, enabled, Evaluation::Sample, 0);
        assert!(evaluate("pos randnum(5, 10) 0 0", false).is_err());
        for _ in 0..100 {
            let line =
                evaluate("pos randnum(5, 10) choice(-2, 2) randnum(0.5, 1.5)", true).unwrap();
            let values: Vec<f64> = line
                .split_whitespace()
                .skip(1)
                .map(|part| part.parse().unwrap())
                .collect();
            assert!((5.0..=10.0).contains(&values[0]));
            assert!(values[1] == -2.0 || values[1] == 2.0);
            assert!((0.5..=1.5).contains(&values[2]));
        }
    }
}
