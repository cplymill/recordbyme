//! The installer and all three app entry points must agree on where to
//! save. Merely opening or cancelling Setup never commits a preference.
use crate::{bundle::BASE, storage};
use std::{
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::UI::{Input::KeyboardAndMouse::GetActiveWindow, Shell::FOLDERID_Videos},
    core::w,
};

// Paths are persisted in JSON. Reject unpaired UTF-16 surrogates instead
// of creating a different folder with Unicode replacement characters.
fn local_folder(path: &Path) -> Result<PathBuf, String> {
    storage::local_path(
        path.to_str()
            .ok_or("Choose a folder with a valid Unicode name.")?,
        Path::new(""),
    )
}

fn videos() -> Result<PathBuf, String> {
    if let Ok(path) = storage::known(&FOLDERID_Videos)
        && let Ok(local) = local_folder(&path)
    {
        return Ok(local);
    }
    let home = PathBuf::from(std::env::var_os("USERPROFILE").ok_or("No Windows profile.")?);
    local_folder(&home.join("Videos"))
}

#[derive(Clone)]
pub struct Folder {
    pub path: PathBuf,
    default: PathBuf,
    settings: Option<PathBuf>,
    changed: bool,
}

impl Folder {
    #[cfg(feature = "screenshots")]
    pub fn sample() -> Self {
        Self::read(PathBuf::from("Videos"), None, None)
    }

    pub fn current() -> Result<Self, String> {
        Ok(Self::read(videos()?, storage::local(), storage::legacy()))
    }

    fn read(videos: PathBuf, native: Option<PathBuf>, legacy: Option<PathBuf>) -> Self {
        let default = videos.join(BASE);
        let settings = native.map(|p| p.join("directory.json"));
        let earlier = legacy.map(|p| p.join("recordings-settings.json"));
        let path = [settings.as_ref(), earlier.as_ref()]
            .into_iter()
            .flatten()
            .find_map(|file| {
                let saved = storage::read_json_with_limit(file, 256 * 1024).ok()?;
                let path =
                    storage::local_path(saved["recordingsDir"].as_str()?, Path::new("")).ok()?;
                path.is_dir().then_some(path)
            })
            .unwrap_or_else(|| default.clone());
        Self {
            path,
            default,
            settings,
            changed: false,
        }
    }

    pub fn is_default(&self) -> bool {
        self.path == self.default
    }

    pub fn reset(&mut self) {
        self.path.clone_from(&self.default);
        self.changed = true;
    }

    pub fn choose(&mut self) -> Result<bool, String> {
        let Some(path) = folder(&self.path)? else {
            return Ok(false);
        };
        self.select(&path)?;
        Ok(true)
    }

    fn select(&mut self, path: &Path) -> Result<(), String> {
        let path = local_folder(path)?;
        tempfile::NamedTempFile::new_in(&path).map_err(|_| "Choose a folder you can write to.")?;
        self.path = path;
        self.changed = true;
        Ok(())
    }

    pub fn apply(&self) -> Result<(), String> {
        if self.is_default() {
            fs::create_dir_all(&self.path)
                .map_err(|e| format!("Could not create {}. {e}", self.path.display()))?;
        } else if !self.path.is_dir() {
            return Err("The selected recordings folder is no longer available.".into());
        }
        if self.changed {
            let file = self
                .settings
                .as_ref()
                .ok_or("Could not locate the settings folder.")?;
            fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
            let data = serde_json::to_vec_pretty(&serde_json::json!({"recordingsDir": self.path}))
                .map_err(|e| e.to_string())?;
            storage::save_bytes(file, &data)?;
        }
        Ok(())
    }
}

/// Preserve access to existing projects and recoverable takes without
/// choosing the old folder as a destination or moving linked media.
pub fn library_roots(dir: &Path) -> impl Iterator<Item = PathBuf> {
    let previous = if dir.ends_with(BASE) && videos().is_ok_and(|v| dir == v.join(BASE)) {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .filter(|home| home.is_absolute())
            .map(|home| home.join("Videos").join("Record By Me"))
            .filter(|old| {
                use std::os::windows::fs::MetadataExt;
                use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
                fs::symlink_metadata(old).is_ok_and(|m| {
                    m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
                })
            })
    } else {
        None
    };
    std::iter::once(dir.to_owned()).chain(previous)
}

fn folder(current: &Path) -> Result<Option<PathBuf>, &'static str> {
    use windows::Win32::{System::Com::*, UI::Shell::*};
    // SAFETY: the dialog is used synchronously on the UI thread. Every
    // successful COM initialization has a matching uninitialize and the
    // shell's returned name is copied before freeing its allocation.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| "Could not open the Windows folder picker.")?;
        let choice = (|| -> windows::core::Result<Option<PathBuf>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                dialog.GetOptions()? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_DONTADDTORECENT,
            )?;
            dialog.SetTitle(w!("Choose the recordings folder"))?;
            // Open at the actual destination, or its parent on first install.
            if let Some(start) = current.ancestors().find(|p| p.is_dir())
                && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                    &windows::core::HSTRING::from(start.as_os_str()),
                    None,
                )
            {
                let _ = dialog.SetFolder(&item);
            }
            if let Err(e) = dialog.Show(Some(GetActiveWindow())) {
                if e.code().0 == 0x800704C7u32 as i32 {
                    return Ok(None);
                }
                return Err(e);
            }
            let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0.cast()));
            Ok(Some(path))
        })();
        CoUninitialize();
        choice.map_err(|_| "Could not select this folder.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(root: &Path) -> Folder {
        Folder::read(
            root.join("Videos"),
            Some(root.join("Native")),
            Some(root.join("Legacy")),
        )
    }

    #[test]
    fn existing_videos_stay_put_and_a_fresh_or_upgraded_app_uses_the_new_name() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let old = root.join("Videos/Record By Me");
        let new = root.join("Videos/RES Producer");
        assert_eq!(read(root).path, new);
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("original.mp4"), b"preserve").unwrap();
        let output = read(root);
        assert_eq!(output.path, new);
        assert!(!new.exists());
        output.apply().unwrap();
        assert!(new.is_dir());
        assert!(!root.join("Native/directory.json").exists());
        assert_eq!(fs::read(old.join("original.mp4")).unwrap(), b"preserve");
        assert_eq!(read(root).path, new);
    }

    #[test]
    fn setup_only_commits_a_choice_on_apply_and_respects_existing_preferences() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let old = root.join("Videos/Record By Me");
        let custom = root.join("Custom recordings");
        fs::create_dir_all(&old).unwrap();
        fs::create_dir(&custom).unwrap();
        fs::create_dir(root.join("Legacy")).unwrap();
        let earlier = root.join("Legacy/recordings-settings.json");
        let value = serde_json::json!({"recordingsDir": old}).to_string();
        fs::write(&earlier, &value).unwrap();
        let mut draft = read(root);
        assert_eq!(draft.path, old);
        draft.select(&custom).unwrap();
        assert_eq!(read(root).path, old);
        draft.apply().unwrap();
        assert_eq!(read(root).path, custom);
        assert!(!draft.default.exists());
        draft.reset();
        assert_eq!(read(root).path, custom);
        draft.apply().unwrap();
        assert!(read(root).is_default());
        assert!(draft.path.is_dir());
        assert_eq!(fs::read_to_string(earlier).unwrap(), value);
    }

    #[test]
    fn keeps_unicode_names_and_rejects_lossy_or_oversized_settings() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut draft = read(root);
        let custom = root.join("Vidéos – 録画");
        fs::create_dir(&custom).unwrap();
        draft.select(&custom).unwrap();
        draft.apply().unwrap();
        assert_eq!(read(root).path, custom);
        let invalid = root.join(OsString::from_wide(&[0xd800]));
        assert!(local_folder(&invalid).is_err());
        let file = root.join("Native/directory.json");
        let mut saved = fs::read(&file).unwrap();
        saved.resize(256 * 1024 + 1, b' ');
        fs::write(file, saved).unwrap();
        assert!(read(root).is_default());
    }

    #[test]
    fn never_fall_back_to_the_old_folder_on_conflicts_or_bad_settings() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("Videos/Record By Me")).unwrap();
        let file = root.join("Videos/RES Producer");
        fs::write(&file, b"unrelated").unwrap();
        fs::create_dir(root.join("Native")).unwrap();
        assert!(read(root).select(&file).is_err());
        for invalid in [
            "relative",
            r"\\server\share",
            r"\\?\UNC\server\share",
            "file://server/share",
            "missing",
            "https://example.org/",
        ] {
            fs::write(
                root.join("Native/directory.json"),
                serde_json::json!({"recordingsDir":invalid}).to_string(),
            )
            .unwrap();
            let mut draft = read(root);
            assert!(draft.is_default());
            assert!(draft.apply().is_err());
            assert!(draft.select(Path::new(invalid)).is_err());
            assert_eq!(fs::read(&file).unwrap(), b"unrelated");
        }
    }
}
