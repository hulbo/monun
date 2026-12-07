//! Builds the app's Java (`java/`, the input methods' text, `src/text_input.rs`) into
//! `$OUT_DIR/classes.dex`, which the library embeds and loads as it starts: cargo-apk packs no
//! Java of its own. Only for an Android target, with the SDK's `android.jar` (a platform),
//! `d8` (build tools) and the JDK the build already needs (`ANDROID_HOME`, `JAVA_HOME`, as
//! `scripts/android.ps1` sets them). Other targets build nothing here.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The oldest Android the app runs on (`min_sdk_version` in Cargo.toml).
const MIN_API: &str = "26";

fn main() -> Result<(), String> {
    println!("cargo:rerun-if-changed=java");
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT", "JAVA_HOME"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("android") {
        return Ok(());
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").map_err(|e| format!("OUT_DIR: {e}"))?);
    let sdk = ["ANDROID_HOME", "ANDROID_SDK_ROOT"]
        .iter()
        .find_map(|var| std::env::var_os(var).map(PathBuf::from).filter(|p| p.join("platforms").is_dir()))
        .ok_or("the Android SDK: set ANDROID_HOME (scripts/android.ps1 does)")?;
    let android_jar = newest(&sdk.join("platforms"), |dir| Some(dir.join("android.jar")))
        .ok_or("no platform in the Android SDK (platforms/android-*/android.jar)")?;
    let d8 = newest(&sdk.join("build-tools"), |dir| Some(dir.join("lib").join("d8.jar")))
        .ok_or("no build tools in the Android SDK (build-tools/*/lib/d8.jar)")?;
    let jdk_bin = |tool: &str| match std::env::var_os("JAVA_HOME") {
        Some(home) => PathBuf::from(home).join("bin").join(tool),
        None => PathBuf::from(tool),
    };

    let sources = files(Path::new("java"), "java");
    let classes = out.join("classes");
    let _ = std::fs::remove_dir_all(&classes);
    std::fs::create_dir_all(&classes).map_err(|e| format!("{}: {e}", classes.display()))?;
    run(Command::new(jdk_bin("javac"))
        .args(["-source", "8", "-target", "8", "-Xlint:-options", "-encoding", "UTF-8", "-bootclasspath"])
        .arg(&android_jar)
        .arg("-d")
        .arg(&classes)
        .args(&sources))?;
    run(Command::new(jdk_bin("java"))
        .arg("-cp")
        .arg(&d8)
        .args(["com.android.tools.r8.D8", "--release", "--min-api", MIN_API, "--lib"])
        .arg(&android_jar)
        .arg("--output")
        .arg(&out)
        .args(files(&classes, "class")))?;
    Ok(())
}

/// The newest of `dir`'s versions (`android-34`, `35.0.0`) whose `file` exists.
fn newest(dir: &Path, file: impl Fn(&Path) -> Option<PathBuf>) -> Option<PathBuf> {
    let version = |name: &str| -> Vec<u32> { name.trim_start_matches("android-").split(['.', '-']).map(|part| part.parse().unwrap_or(0)).collect() };
    let mut found: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = file(&entry.path())?;
            path.is_file().then(|| (version(&entry.file_name().to_string_lossy()), path))
        })
        .collect();
    found.sort();
    found.pop().map(|(_, path)| path)
}

/// Every file under `dir` with the extension `ext`, in order.
fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else { return found };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(files(&path, ext));
        } else if path.extension().is_some_and(|e| e == ext) {
            found.push(path);
        }
    }
    found.sort();
    found
}

fn run(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command.status().map_err(|e| format!("{program}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{program} failed ({status})")) }
}
