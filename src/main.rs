use main_frame_vr::{core::engine::Engine, scene_parser, vr};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    env_logger::init();
    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    if first.as_deref().is_some_and(|arg| arg == "--xr-info") {
        if args.next().is_some() {
            eprintln!("Usage: main_frame_vr --xr-info");
            return ExitCode::from(2);
        }
        return match vr::probe() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("OpenXR: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if first.as_deref().is_some_and(|arg| arg == "--xr") {
        let Some(path) = args.next() else {
            eprintln!("Usage: main_frame_vr --xr SCENE.mff [--frames N]");
            return ExitCode::from(2);
        };
        let max_frames = match args.next() {
            None => None,
            Some(flag) if flag == "--frames" => match args.next().and_then(|value| value.to_str().and_then(|text| text.parse::<u64>().ok())) {
                Some(count) if count > 0 => Some(count),
                _ => {
                    eprintln!("Usage: main_frame_vr --xr SCENE.mff [--frames N]");
                    return ExitCode::from(2);
                }
            },
            _ => {
                eprintln!("Usage: main_frame_vr --xr SCENE.mff [--frames N]");
                return ExitCode::from(2);
            }
        };
        if args.next().is_some() {
            eprintln!("Usage: main_frame_vr --xr SCENE.mff [--frames N]");
            return ExitCode::from(2);
        }
        return match vr::run_scene(Path::new(&path), max_frames) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("OpenXR: {error}");
                ExitCode::FAILURE
            }
        };
    }
    if first
        .as_deref()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!("Usage: main_frame_vr [SCENE.mff]\n       main_frame_vr --check SCENE.mff\n       main_frame_vr --xr-info\n       main_frame_vr --xr SCENE.mff [--frames N]");
        return ExitCode::SUCCESS;
    }
    let check = first.as_deref().is_some_and(|arg| arg == "--check");
    let path = if check { args.next() } else { first };
    if args.next().is_some() || (check && path.is_none()) {
        eprintln!("Usage: main_frame_vr [SCENE.mff]\n       main_frame_vr --check SCENE.mff\n       main_frame_vr --xr-info\n       main_frame_vr --xr SCENE.mff [--frames N]");
        return ExitCode::from(2);
    }
    let path = path.map_or_else(default_scene, PathBuf::from);
    let result = if check {
        scene_parser::check_scene(&path).map(|(settings, objects)| {
            println!(
                "{}: valid MFF ({} objects, {} binds)",
                path.display(),
                objects.len(),
                settings.binds.len()
            );
        })
    } else {
        Engine::run_from(path)
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn default_scene() -> PathBuf {
    let relative = Path::new("assets/main.mff");
    if relative.is_file() {
        return relative.to_path_buf();
    }
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(|dir| dir.join(relative)))
        .unwrap_or_else(|| relative.to_path_buf())
}
