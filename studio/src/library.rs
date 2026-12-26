//! Native app storage. Read legacy directory and recent-project choices, and
//! keep all new settings apart from the legacy desktop application's files.
use crate::edit::{
    media,
    project::{read_json, save_bytes},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn local() -> Option<PathBuf> {
    if cfg!(any(test, feature = "screenshots")) {
        return None;
    }
    recordbyme::storage::local()
}
pub fn legacy() -> Option<PathBuf> {
    if cfg!(any(test, feature = "screenshots")) {
        return None;
    }
    recordbyme::storage::legacy()
}
pub fn load<T: serde::de::DeserializeOwned + Default>(file: &str) -> T {
    local()
        .and_then(|r| read_json(&r.join(file)).ok())
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}
pub fn store<T: Serialize>(file: &str, settings: &T) -> Result<(), String> {
    let Some(root) = local() else { return Ok(()) };
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let data = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
    save_bytes(&root.join(file), &data)
}

pub fn display_directory(path: &Path) -> std::borrow::Cow<'_, str> {
    if cfg!(any(test, feature = "screenshots")) {
        "Videos / RES Producer".into()
    } else {
        path.to_string_lossy()
    }
}
pub fn recordings() -> Result<PathBuf, String> {
    if cfg!(any(test, feature = "screenshots")) {
        return Ok(std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("test-recordings"));
    }
    let mut output = recordbyme::recordings::Folder::current()?;
    if let Err(error) = output.apply() {
        // A blocked default (for example, a file with the same name)
        // should not strand users outside Settings or reuse an old folder.
        if !output.choose()? {
            return Err(error);
        }
        output.apply()?;
    }
    Ok(output.path)
}

pub fn choose_folder() -> Result<Option<PathBuf>, String> {
    if cfg!(any(test, feature = "screenshots")) {
        return Ok(None);
    }
    let mut output = recordbyme::recordings::Folder::current()?;
    if !output.choose()? {
        return Ok(None);
    }
    output.apply()?;
    Ok(Some(output.path))
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Recent {
    pub paths: Vec<PathBuf>,
    hidden: Vec<PathBuf>,
}
impl Recent {
    fn read() -> Self {
        let data = local()
            .and_then(|r| read_json(&r.join("recent.json")).ok())
            .or_else(|| legacy().and_then(|r| read_json(&r.join("recent-projects.json")).ok()));
        let mut saved: Self = data
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        let valid = |p: &PathBuf| {
            media::local_path(&p.to_string_lossy(), Path::new("")).is_ok()
                && (media::extension_is(p, media::PROJECT) || media::extension_is(p, media::VIDEO))
        };
        saved.paths.retain(valid);
        saved.hidden.retain(valid);
        saved.hidden.truncate(200);
        saved.paths.truncate(30);
        saved
    }
    fn update(&mut self, path: &Path, hide: bool) {
        self.paths.retain(|p| p != path);
        self.hidden.retain(|p| p != path);
        if hide {
            self.hidden.insert(0, path.into());
            self.hidden.truncate(200);
        } else {
            self.paths.insert(0, path.into());
            self.paths.truncate(30);
        }
    }
    pub fn remember(path: &Path) {
        let mut data = Self::read();
        data.update(path, false);
        let _ = store("recent.json", &data);
    }
    pub fn forget(path: &Path) -> Result<(), String> {
        let mut data = Self::read();
        data.update(path, true);
        store("recent.json", &data)
    }
    pub fn list(dir: &Path) -> Vec<PathBuf> {
        Self::read().entries(recordbyme::recordings::library_roots(dir))
    }
    fn entries(self, roots: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
        let mut saved = self.paths;
        let mut excluded: std::collections::HashSet<_> = self.hidden.into_iter().collect();
        saved.retain(|p| excluded.insert(p.clone()));
        // Keep a bounded set of newest entries regardless of enumeration order.
        let mut files = std::collections::BTreeSet::new();
        for folder in roots
            .into_iter()
            .chain(legacy().map(|r| r.join("recordings")))
            .flat_map(|base| [base.join("Projects"), base])
        {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = entry.path();
                if !media::extension_is(&path, media::VIDEO)
                    && !media::extension_is(&path, media::PROJECT)
                {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if name.starts_with('.')
                    || name.contains("-webcam.")
                    || name.contains(".webcam.")
                    || name.contains(".mic.")
                    || name.contains(".system.")
                {
                    continue;
                }
                if let Ok(meta) = entry.metadata()
                    && meta.is_file()
                    && !excluded.contains(&path)
                {
                    files.insert((meta.modified().ok(), path));
                    if files.len() > 130 {
                        files.pop_first();
                    }
                }
            }
        }
        saved.extend(
            files
                .into_iter()
                .rev()
                .map(|(_, p)| p)
                .take(130usize.saturating_sub(saved.len())),
        );
        saved
    }
}

pub fn reveal(path: &Path) -> Result<(), String> {
    let folder = if path.is_dir() {
        path
    } else {
        path.parent().ok_or("No folder available.")?
    };
    if !folder.is_dir() {
        return Err("The folder is missing.".into());
    }
    let win = PathBuf::from(std::env::var_os("WINDIR").ok_or("Windows folder unavailable.")?);
    let mut cmd = Command::new(win.join("explorer.exe"));
    if path.is_file() {
        cmd.arg("/select,").arg(path);
    } else {
        cmd.arg(folder);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

pub fn start(mode: &str, file: Option<&Path>) -> Result<(), String> {
    if !matches!(mode, "--studio" | "--edit" | "--quick") {
        return Err("Invalid application mode.".into());
    }
    let mut cmd = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    cmd.arg(mode);
    if let Some(path) = file {
        cmd.arg(path);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open RES Producer. {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_legacy_project_subfolder_and_respects_removed_items_until_reopened() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Projects");
        fs::create_dir(&folder).unwrap();
        let old = folder.join("Legacy.openscreen");
        let new = folder.join("Edited.recordly");
        for file in [&old, &new] {
            fs::write(file, []).unwrap();
        }
        let recent: Recent =
            serde_json::from_value(serde_json::json!({"paths":[old,old]})).unwrap();
        assert_eq!(
            recent.entries([root.path().to_owned()]),
            vec![old.clone(), new.clone()]
        );
        let mut recent = Recent::default();
        recent.update(&new, true);
        let mut restored: Recent =
            serde_json::from_value(serde_json::to_value(&recent).unwrap()).unwrap();
        assert_eq!(recent.entries([root.path().to_owned()]), vec![old.clone()]);
        assert!(new.is_file());
        restored.update(&new, false);
        assert_eq!(restored.entries([root.path().to_owned()]), vec![new, old]);
    }
    #[test]
    fn earlier_recordings_and_projects_are_listed_without_moving_media() {
        let temp = tempfile::tempdir().unwrap();
        let new = temp.path().join("RES Producer");
        let old = temp.path().join("Record By Me");
        fs::create_dir(&new).unwrap();
        fs::create_dir_all(old.join("Projects")).unwrap();
        let clip = old.join("Studio.mp4");
        let project = old.join("Projects").join("Edit.recordly");
        let recent = new.join("Quick.mp4");
        for path in [&clip, &project, &recent] {
            fs::write(path, []).unwrap();
        }
        let mut library = Recent::default();
        library.update(&clip, true);
        let paths = library.entries([new.clone(), old]);
        assert_eq!(paths.len(), 2);
        assert!(paths.contains(&project) && paths.contains(&recent));
        assert!(clip.exists() && !new.join("Studio.mp4").exists());
    }

    #[test]
    fn library_does_not_list_companions_or_temporary_files() {
        let root = tempfile::tempdir().unwrap();
        for file in [
            "test.mp4",
            "test-webcam.mp4",
            "test.mic.webm",
            ".unfinished.mp4",
            "a.recordly",
            "notes.txt",
        ] {
            fs::write(root.path().join(file), []).unwrap();
        }
        let items = Recent::list(root.path());
        assert_eq!(items.len(), 2);
        assert!(items.contains(&root.path().join("test.mp4")));
        assert!(items.contains(&root.path().join("a.recordly")));
    }
}
