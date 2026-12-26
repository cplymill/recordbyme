//! Build a minimal standalone Cargo workspace. Copy only the native sources
//! and the data they use. No working tree, caches, account state or toolchains.
use recordbyme::bundle::VERSION;
use std::{
    env, fs, io,
    os::windows::fs::MetadataExt,
    path::Path,
    process::{Command, Stdio},
};

const INPUTS: &[&str] = &[
    ".cargo/config.toml",
    "Cargo.toml",
    "Cargo.lock",
    "LICENSE.md",
    "studio/Cargo.toml",
    "studio/build.rs",
    "studio/README.md",
    "studio/tests/data/desktop-1.6.json",
    "studio/tests/data/alpha444.mov",
    "studio/tests/data/audio-first.mkv",
    "studio/tests/data/camera-audio.mts",
    "studio/tests/data/surround.mkv",
    "studio/tests/data/surround.opus",
    "studio/tests/data/main10.mp4",
    "studio/tests/data/multi-frame.webm",
    "studio/tests/data/preskip.opus",
    "studio/tests/data/reordered-10bit.mp4",
    "studio/tests/data/rgb-lossless.mkv",
    "studio/tests/data/trailing-audio.webm",
    "studio/tests/data/delayed.mov",
    "studio/tests/data/fractional.mkv",
    "studio/tests/data/original.mov",
    "studio/tests/data/portrait.mp4",
    "studio/tests/data/priming.mkv",
    "studio/tests/data/offset.webm",
    "studio/tests/data/short.mp4",
    "studio/tests/data/silent.mp4",
    "studio/tests/data/transparent.mkv",
    "studio/assets/labels.txt",
    "studio/assets/yunet.onnx",
    "studio/assets/RML-LICENSE.txt",
    "studio/assets/OpenAI-Whisper-LICENSE.txt",
    "studio/assets/YuNet-LICENSE.txt",
    "studio/assets/RES-Producer.ico",
    "studio/assets/RES-Producer-128.png",
    "studio/assets/RES-Producer.svg",
    "studio/assets/ARTWORK.md",
    "docs/lexicon.md",
    "docs/rust-migration.md",
    "docs/studio.md",
    "docs/avatar-v1.md",
    "docs/media/Miso.rbm.png",
    "docs/media/native-avatars.png",
    "docs/media/native-avatar-creator.png",
    "docs/media/native-live-face.png",
    "docs/media/native-avatar-position.png",
    "docs/media/native-avatar-background.png",
    "docs/RES-Producer-Avatar-Guide.pdf",
    "docs/using-record-by-me.md",
    "docs/media/native-editor.png",
    "docs/media/native-append.png",
    "docs/media/native-close-gap.png",
    "docs/media/native-lexicon.png",
    "docs/media/native-studio.png",
    "docs/media/native-quick.png",
    "docs/media/native-prompter.png",
    "docs/media/native-script.png",
    "docs/media/windows-clip-audio.png",
    "docs/media/windows-scene-settings.png",
];

fn copy_tree(source: &Path, dest: &Path, extensions: &[&str]) -> io::Result<usize> {
    let mut count = 0;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let metadata = fs::symlink_metadata(entry.path())?;
        if metadata.file_attributes() & 0x400 != 0 {
            continue;
        }
        let kind = metadata.file_type();
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        let path = entry.path();
        let output = dest.join(name);
        if kind.is_dir() {
            count += copy_tree(&path, &output, extensions)?;
        } else if kind.is_file()
            && path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| extensions.contains(&ext))
        {
            fs::create_dir_all(dest)?;
            fs::copy(path, output)?;
            count += 1;
        }
    }
    Ok(count)
}

pub(crate) fn input_path(root: &Path, name: &str) -> io::Result<std::path::PathBuf> {
    let mut path = root.to_path_buf();
    for component in Path::new(name) {
        path.push(component);
        if fs::symlink_metadata(&path)?.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other(format!(
                "Expected a regular source path. {name}"
            )));
        }
    }
    Ok(path)
}
fn stage(root: &Path, dest: &Path) -> io::Result<usize> {
    let mut count = 0;
    for name in INPUTS {
        let input = input_path(root, name)?;
        if !fs::symlink_metadata(&input)?.is_file() {
            return Err(io::Error::other("Invalid source input."));
        }
        let path = dest.join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(input, path)?;
        count += 1;
    }
    for &(_, name) in recordbyme::wallpapers::COLLECTION {
        let file = format!("studio/assets/wallpapers/{name}");
        let path = dest.join(&file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(input_path(root, &file)?, path)?;
        count += 1;
    }
    for (dir, extensions) in [
        ("studio/src", &["rs"][..]),
        ("studio/examples", &["rs"][..]),
    ] {
        let found = copy_tree(&input_path(root, dir)?, &dest.join(dir), extensions)?;
        if found == 0 {
            return Err(io::Error::other(format!("Missing source files in {dir}.")));
        }
        count += found;
    }
    fs::write(
        dest.join("README.md"),
        concat!(
            "# RES Producer for Windows x64\n\n",
            "**Record. Edit. Stream.** RES Producer for Windows is a complete Rust rewrite. ",
            "The app and installer contain no Recordly application code, artwork or language files.\n\n",
            "Record a local MP4 while streaming to YouTube and Twitch, switch to a custom break ",
            "clip, or use an animated avatar. Quick Record keeps tracks separate for editing.\n\n",
            "![Studio with Orbit over a sample display](docs/media/native-studio.png)\n\n",
            "- [Build and test](studio/README.md)\n",
            "- [Record and edit](docs/using-record-by-me.md)\n",
            "- [Read a script](docs/using-record-by-me.md#read-from-the-built-in-teleprompter)\n",
            "- [Stream to YouTube and Twitch](docs/studio.md)\n",
            "- [Create and share avatars](docs/avatar-v1.md)\n",
            "- [Implementation and compatibility](docs/rust-migration.md)\n",
            "- [Edit the interface lexicon](docs/lexicon.md)\n",
            "- [Artwork and compatibility](studio/assets/ARTWORK.md)\n",
            "- [License and attribution](LICENSE.md)\n\n",
            "## Repository history\n\n",
            "The repository began as a fork of Recordly © 2026 webadderall and contributors, ",
            "based on OpenScreen © 2025 Siddharth Vaddem. Older projects can still be opened. ",
            "Modified December 25, 2026. ",
            "Distributed under AGPL-3.0-only, without warranty.\n",
        ),
    )?;
    Ok(count + 1)
}

pub fn archive(root: &Path) -> io::Result<()> {
    let dir = root.join("release/native-source");
    fs::create_dir_all(&dir)?;
    let workspace = tempfile::tempdir_in(&dir)?;
    let count = stage(root, workspace.path())?;
    let target = dir.join(format!("RESProducer-{VERSION}-source.zip"));
    let output = tempfile::NamedTempFile::new_in(&dir)?;
    let win = env::var_os("WINDIR").ok_or_else(|| io::Error::other("Windows tools missing."))?;
    let status = Command::new(Path::new(&win).join("System32/tar.exe"))
        .current_dir(workspace.path())
        .args(["--format=zip", "-cf", "-", "."])
        .stdin(Stdio::null())
        .stdout(Stdio::from(output.as_file().try_clone()?))
        .status()?;
    if !status.success() || output.as_file().metadata()?.len() == 0 {
        return Err(io::Error::other("Could not archive native sources."));
    }
    output.as_file().sync_all()?;
    output.persist(&target).map_err(|e| e.error)?;
    println!(
        "Archived {count} source and resource files at {}",
        target.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standalone_source_has_no_legacy_or_generated_code() {
        let sample = tempfile::tempdir().unwrap();
        let base = sample.path();
        for example in [
            "src/main.rs",
            "src/lib.rs",
            "src/old.ts",
            "src/target/extra.rs",
            "src/.codegraph/meta.rs",
            "src/node_modules/unused.rs",
            "src/cache.bin",
        ] {
            let path = base.join(example);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, []).unwrap();
        }
        assert_eq!(
            copy_tree(&base.join("src"), &base.join("out"), &["rs"]).unwrap(),
            2
        );
        let dest = base.join("snapshot");
        let root = recordbyme::workspace_root();
        if env::var_os("CARGO_MANIFEST_DIR").is_some() {
            // Cargo runs unit tests with the package directory as their cwd.
            assert_eq!(root.join("studio"), env::current_dir().unwrap());
        }
        stage(&root, &dest).unwrap();
        for required in [
            ".cargo/config.toml",
            "Cargo.lock",
            "README.md",
            "studio/README.md",
            "docs/using-record-by-me.md",
            "docs/media/native-studio.png",
            "docs/media/native-prompter.png",
            "docs/media/native-script.png",
            "docs/media/native-editor.png",
            "docs/media/native-append.png",
            "docs/media/native-close-gap.png",
            "docs/media/native-lexicon.png",
            "docs/avatar-v1.md",
            "docs/media/Miso.rbm.png",
            "studio/src/art/forest.rs",
            "studio/src/avatar_sheet.rs",
            "studio/src/live_face.rs",
            "studio/src/avatar_dialog/background.rs",
            "docs/media/native-live-face.png",
            "docs/media/native-avatar-position.png",
            "docs/media/native-avatar-background.png",
            "docs/RES-Producer-Avatar-Guide.pdf",
            "studio/src/main.rs",
            "studio/src/edit/mod.rs",
            "studio/src/bin/setup.rs",
            "studio/src/bin/package.rs",
            "studio/src/bin/runtime/source.rs",
            "studio/examples/wallpapers.rs",
            "studio/assets/labels.txt",
            "studio/assets/RES-Producer.ico",
            "studio/assets/wallpapers/soundings.png",
            "studio/assets/wallpapers/northern-current.mp4",
            "docs/lexicon.md",
        ] {
            assert!(dest.join(required).is_file(), "{required}");
        }
        for absent in [
            "electron",
            "package.json",
            "node_modules",
            "target",
            ".tmp",
            ".codegraph",
            "tools",
            "src/components",
            "src/i18n",
            "src/assets/cursors",
            "public/wallpapers",
            ".git",
        ] {
            assert!(!dest.join(absent).exists(), "{absent}");
        }
    }
}
