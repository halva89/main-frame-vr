use std::fs;
use std::process::{Command, Output};

fn check(scene: &std::path::Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_main_frame_vr"))
        .arg("--check")
        .arg(scene)
        .output()
        .unwrap()
}

#[test]
fn checks_demo_scenes_without_a_window() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for scene in ["main.mff", "random_demo.mff", "thermal.mff"] {
        let output = check(&root.join("assets").join(scene));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("valid MFF"));
    }
}

#[test]
fn rejects_invalid_imports_resources_and_binds_with_original_line_numbers() {
    let directory = std::env::temp_dir().join(format!("mainframe_cli_{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let root = directory.join("root.mff");
    let fragment = directory.join("fragment.mff");
    fs::write(&root, "use random.lib\nuse fragment.mff\n").unwrap();

    let cases = [
        (
            "# comment\nposition x 1 0\ncube\n1\n",
            ":2:",
            "expected a finite number",
        ),
        ("mesh missing.obj\n", ":1:", "missing.obj"),
        (
            "animate mesh missing.obj\nkeyframe 0\n",
            ":1:",
            "missing.obj",
        ),
        (
            "cube\n1\ntexture \"missing texture.png\"\n",
            ":3:",
            "missing texture.png",
        ),
        (
            "bind\nkey SPACE\npos choice(1, randnum(9, 1)) 0 0\ncube\n1\n.bind\n",
            ":3:",
            "minimum exceeds maximum",
        ),
        ("use root.mff\n", ":1:", "recursive"),
    ];
    for (source, location, message) in cases {
        fs::write(&fragment, source).unwrap();
        let output = check(&root);
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{error}");
        assert!(
            error.contains(&format!("fragment.mff{location}")) && error.contains(message),
            "{error}"
        );
        assert!(!error.contains("panicked"), "{error}");
    }
    fs::remove_dir_all(directory).unwrap();
}
