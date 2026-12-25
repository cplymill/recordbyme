//! Assemble dependency notices from the actual locked Windows build.
use serde_json::Value;
use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
fn license_files(dir: &Path, fonts: bool) -> io::Result<Vec<PathBuf>> {
    let mut found = vec![];
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let matches = if fonts {
            name.ends_with(".txt")
        } else {
            ["license", "licence", "copying", "notice", "copyright"]
                .iter()
                .any(|stem| name.starts_with(stem))
        };
        if matches && entry.file_type()?.is_file() {
            found.push(entry.path())
        }
    }
    found.sort();
    Ok(found)
}
pub fn write(root: &Path, out: &Path) -> io::Result<()> {
    let meta = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "metadata",
            "--format-version=1",
            "--filter-platform=x86_64-pc-windows-msvc",
            "--locked",
            "--offline",
        ])
        .stderr(Stdio::inherit())
        .output()?;
    if !meta.status.success() {
        return Err(io::Error::other(
            "Could not read the locked Windows dependency list.",
        ));
    }
    let data: Value = serde_json::from_slice(&meta.stdout)?;
    let packages = data["packages"]
        .as_array()
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut blocks = vec![String::from(
        "RES Producer for Windows\nThird-party components and notices",
    )];
    for (file, origin) in [
        (
            "OpenAI-Whisper",
            "Whisper language and word alignment model metadata\nhttps://github.com/openai/whisper",
        ),
        (
            "YuNet",
            "YuNet face detection model\nhttps://github.com/opencv/opencv_zoo/tree/eb9f4f2d4b79b58e5513b5d25d5f0243a8357bf4/models/face_detection_yunet",
        ),
        ("RML", "Rust Media Libraries"),
    ] {
        let text = fs::read_to_string(super::source::input_path(
            root,
            &format!("studio/assets/{file}-LICENSE.txt"),
        )?)?;
        blocks.push(format!("{origin}\n{text}"));
    }
    let mut seen = BTreeSet::new();
    for pkg in packages.iter().filter(|p| !p["source"].is_null()) {
        let value = |key: &str| pkg[key].as_str().unwrap_or_default();
        let name = value("name");
        let folder = Path::new(value("manifest_path"))
            .parent()
            .ok_or(io::ErrorKind::InvalidData)?;
        blocks.push(format!(
            "{} {} | {} | {}",
            name,
            value("version"),
            value("license"),
            value("repository")
        ));
        let mut files = license_files(folder, false)?;
        if name == "epaint_default_fonts" && folder.join("fonts").is_dir() {
            files.extend(license_files(&folder.join("fonts"), true)?)
        }
        for file in files {
            let bytes = fs::read(file)?;
            let text = String::from_utf8_lossy(&bytes).trim().to_owned();
            if seen.insert(text.clone()) {
                blocks.push(text)
            }
        }
    }
    fs::write(out, blocks.join("\n\n"))
}
