//! Compile and verify the Windows distribution on a Rust toolchain.
use recordbyme::bundle::{self, APP, REMOVE, VERSION};
use runtime::source::input_path;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};
mod runtime;

type Files = BTreeMap<String, PathBuf>;
fn compile(root: &Path) -> io::Result<Files> {
    let out = Command::new(env!("CARGO"))
        .current_dir(root)
        .args([
            "build",
            "--locked",
            "--offline",
            "--release",
            "--bin",
            "recordbyme",
            "--bin",
            "setup",
            "--message-format=json-render-diagnostics",
        ])
        .stderr(Stdio::inherit())
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(
            "The native release could not be compiled.",
        ));
    }
    let mut files = Files::new();
    for line in out
        .stdout
        .split(|&n| n == b'\n')
        .filter(|line| !line.is_empty())
    {
        let event: Value = serde_json::from_slice(line)?;
        let Some(path) = event["executable"].as_str() else {
            continue;
        };
        let key = match event["target"]["name"].as_str() {
            Some("recordbyme") => APP,
            Some("setup") => REMOVE,
            _ => continue,
        };
        if event["features"]
            .as_array()
            .is_some_and(|features| features.iter().any(|v| v == "screenshots"))
        {
            return Err(io::Error::other("Diagnostic builds cannot be packaged."));
        }
        files.insert(key.to_owned(), path.into());
    }
    if !files.contains_key(REMOVE) || !files.contains_key(APP) {
        return Err(io::Error::other(
            "Cargo did not return the native binaries.",
        ));
    }
    Ok(files)
}
fn package(root: &Path) -> io::Result<()> {
    let mut files = compile(root)?;
    fs::create_dir_all(root.join(".tmp"))?;
    files.insert("LICENSE.md".into(), input_path(root, "LICENSE.md")?);
    let workspace = tempfile::tempdir_in(root.join(".tmp"))?;
    let notices = workspace.path().join("Third-party notices.txt");
    runtime::notices::write(root, &notices)?;
    files.insert("Third-party notices.txt".into(), notices);
    for &(_, file) in recordbyme::wallpapers::COLLECTION {
        let source = input_path(root, &format!("studio/assets/wallpapers/{file}"))?;
        files.insert(format!("resources/wallpapers/{file}"), source);
    }
    let release = root.join("release").join(format!("native-{VERSION}"));
    fs::create_dir_all(&release)?;
    let path = release.join(format!("RESProducer-{VERSION}-windows-x64.exe"));
    let mut staging = tempfile::Builder::new()
        .prefix(".building-")
        .suffix(".exe")
        .tempfile_in(&release)?;
    println!(
        "Packing {} files into the native Windows installer",
        files.len()
    );
    bundle::pack(&files[REMOVE], &files, staging.as_file_mut())?;
    let setup = staging.into_temp_path();
    println!(
        "Testing installation, upgrade, shortcuts, editing, export and removal in a temporary folder"
    );
    bundle::verify_program(&setup, 300).map_err(|e| {
        io::Error::other(format!(
            "Setup failed its check. The previous installer has been preserved. {e}"
        ))
    })?;
    setup.persist(&path).map_err(|e| e.error)?;
    println!(
        "Verified setup, upgrade, runtime, project round trip, MP4, captions, GIF, shortcuts and file removal."
    );
    println!("{}\nSHA-256 {}", path.display(), bundle::checksum(&path)?);
    Ok(())
}
fn run() -> Result<(), String> {
    // A directly invoked package.exe must never publish into the checkout
    // it was compiled in when its caller is working in another directory.
    let root = match env::var_os("CARGO_MANIFEST_DIR") {
        Some(_) => recordbyme::workspace_root(),
        None => {
            let mut cwd = env::current_dir().map_err(|e| e.to_string())?;
            if cwd.ends_with("studio") && cwd.join("src/bin/package.rs").is_file() {
                cwd.pop();
            }
            cwd
        }
    };
    if !root.join("studio/src/bin/package.rs").is_file() || !root.join("Cargo.toml").is_file() {
        return Err("Run the packaging command in the RES Producer workspace.".into());
    }
    let command = env::args().nth(1).unwrap_or_default();
    if !cfg!(all(target_arch = "x86_64", target_os = "windows")) {
        return Err("Build on Windows x64.".into());
    }
    if command == "source" {
        return runtime::source::archive(&root).map_err(|e| e.to_string());
    }
    if command != "windows" {
        return Err("Use cargo run --locked --release --bin package -- windows or source".into());
    }
    package(&root).map_err(|e| e.to_string())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Packaging failed. {e}");
            ExitCode::FAILURE
        }
    }
}
