//! Local file handling shared by the application and Windows installer.
use serde_json::Value;
use std::{
    ffi::OsString,
    fs, io,
    io::{Read, Write},
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf, Prefix},
};
use windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    },
    core::GUID,
};

type Result<T> = std::result::Result<T, String>;

pub fn known(id: &GUID) -> io::Result<PathBuf> {
    // SAFETY: Windows allocates a terminated string. Copy and free it once.
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(io::Error::other)?;
        let out = PathBuf::from(OsString::from_wide(p.as_wide()));
        CoTaskMemFree(Some(p.0.cast()));
        if !out.is_absolute() {
            return Err(io::Error::other("The Windows profile folder is missing."));
        }
        Ok(out)
    }
}

pub fn local() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    root.is_absolute().then(|| root.join("Record By Me/Native"))
}
pub fn legacy() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("APPDATA")?);
    root.is_absolute().then(|| root.join("Record By Me"))
}

pub fn local_path(name: &str, base: &Path) -> Result<PathBuf> {
    let name = name.trim();
    let path = if name
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
    {
        url::Url::parse(name)
            .ok()
            .filter(|u| u.host().is_none())
            .and_then(|u| u.to_file_path().ok())
            .ok_or("Choose a file on a local drive.")?
    } else {
        let p = Path::new(name);
        if name.is_empty() || name.contains('\0') || p.has_root() && !p.is_absolute() {
            return Err("Invalid media location.".into());
        }
        base.join(p)
    };
    if !path.is_absolute()
        || !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        || path
            .components()
            .any(|c| matches!(c,Component::Normal(n) if n.to_string_lossy().contains(':')))
    {
        return Err("Only files on local drives are supported.".into());
    }
    Ok(path)
}

pub fn read_small(file: &Path, limit: u64) -> Result<Vec<u8>> {
    let input =
        fs::File::open(file).map_err(|e| format!("Could not open {}. {e}", file.display()))?;
    let mut bytes = Vec::new();
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} is too large to load.", file.display()));
    }
    Ok(bytes)
}

pub fn save_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("Choose a destination folder.")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temp.write_all(bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    temp.persist(path)
        .map_err(|e| format!("Could not save {}. {}", path.display(), e.error))?;
    Ok(())
}
pub fn read_json(path: &Path) -> Result<Value> {
    read_json_with_limit(path, 64 * 1024 * 1024)
}

pub(crate) fn read_json_with_limit(path: &Path, limit: u64) -> Result<Value> {
    let bytes = read_small(path, limit)?;
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
        .map_err(|e| format!("Invalid JSON in {}. {e}", path.display()))
}
