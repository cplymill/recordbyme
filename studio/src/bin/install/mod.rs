//! Per-user installation. No elevation, shell scripts, or changes to
//! settings, source footage, older desktop editions, or stream credentials.
mod association;
mod shell;
use recordbyme::bundle::{self, APP, Inventory, RECEIPT, REMOVE};
pub use shell::Paths;
use std::{
    collections::BTreeSet,
    env, fs, io,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION},
    Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT,
};

#[derive(Default)]
pub struct Progress {
    pub value: AtomicU32,
    pub cancel: AtomicBool,
}
impl Progress {
    fn step(&self, at: u32) -> io::Result<()> {
        self.value.store(at, Ordering::Release);
        if self.cancel.load(Ordering::Acquire) {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok(())
        }
    }
}
fn regular(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(io::Error::other(
            "A shortcut or junction was found in the installation.",
        ));
    }
    Ok(metadata)
}
fn verify_listing(root: &Path) -> io::Result<Inventory> {
    regular(root)?;
    regular(&root.join(RECEIPT))?;
    let inv = Inventory::installed(root)?;
    for e in &inv.files {
        // Validate from the root out. Even querying a deeper component
        // before its parent could follow an unexpected junction.
        let mut path = root.to_path_buf();
        let mut components = Path::new(&e.name).components().peekable();
        while let Some(part) = components.next() {
            path.push(part);
            if components.peek().is_none() {
                break;
            }
            match regular(&path) {
                Ok(meta) if meta.is_dir() => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(io::Error::other("Invalid application subfolder.")),
            }
        }
        match regular(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Ok(meta)
                if meta.is_file()
                    && meta.len() == e.size
                    && bundle::checksum(&path)? == e.digest => {}
            _ => {
                return Err(io::Error::other(format!(
                    "The installed file {} has changed. Move it out of the app folder before continuing.",
                    e.name
                )));
            }
        }
    }
    Ok(inv)
}
fn idle(root: &Path, removing: bool) -> io::Result<()> {
    // Windows can retain a share on a freshly started image briefly after it
    // exits. Retry only lock errors, with one deadline for the entire check.
    let deadline = Instant::now() + Duration::from_secs(2);
    // During an upgrade, the preceding installer may still own helper processes.
    for name in [APP, REMOVE].into_iter().chain(
        bundle::PREVIEW_1
            .iter()
            .copied()
            .filter(|name| name.ends_with(".exe")),
    ) {
        if removing && name == REMOVE {
            continue;
        }
        let path = root.join(name);
        loop {
            match regular(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                Err(e) => return Err(e),
                Ok(_) => {}
            }
            match fs::OpenOptions::new().read(true).share_mode(0).open(&path) {
                Ok(_) => break,
                Err(e)
                    if e.raw_os_error().is_some_and(|n| {
                        n == ERROR_SHARING_VIOLATION.0 as i32 || n == ERROR_LOCK_VIOLATION.0 as i32
                    }) =>
                {
                    if Instant::now() >= deadline {
                        return Err(io::Error::other(format!(
                            "{name} is still in use. Close RES Producer and its editor before continuing. {e}"
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(75));
                }
                Err(e) => {
                    return Err(io::Error::other(format!(
                        "Could not open {name} for the installation check. {e}"
                    )));
                }
            }
        }
    }
    Ok(())
}
fn remove_listed(root: &Path, list: &Inventory, keep_uninstaller: bool) -> io::Result<()> {
    let mut dirs = BTreeSet::new();
    for entry in &list.files {
        if keep_uninstaller && entry.name == REMOVE {
            continue;
        }
        let file = root.join(&entry.name);
        match fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        for dir in file.ancestors().skip(1).take_while(|p| *p != root) {
            dirs.insert(dir.to_path_buf());
        }
    }
    for dir in dirs.into_iter().rev() {
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}
fn install_folder(stage: tempfile::TempDir, root: &Path) -> io::Result<Option<PathBuf>> {
    let previous = if root.try_exists()? {
        let listed = verify_listing(root)?;
        idle(root, false)?;
        let shelter = tempfile::Builder::new()
            .prefix(".recordbyme-old-")
            .tempdir_in(root.parent().unwrap())?;
        let old = shelter.path().join("previous");
        fs::rename(root, &old)?;
        // The backup belongs to the user. An automatic temporary-directory
        // cleanup must never recursively delete it if a later step fails.
        let shelter = shelter.keep();
        Some((shelter, old, listed))
    } else {
        None
    };
    if let Err(error) = fs::rename(stage.path(), root) {
        if let Some((shelter, old, _)) = &previous {
            if fs::rename(old, root).is_err() {
                return Err(io::Error::other(format!(
                    "The previous installation is safe in {}. {error}",
                    old.display()
                )));
            }
            let _ = fs::remove_dir(shelter);
        }
        return Err(error);
    }
    if let Some((shelter, old, listed)) = previous {
        if remove_listed(&old, &listed, false).is_err()
            || fs::remove_file(old.join(RECEIPT)).is_err()
            || fs::remove_dir(&old).is_err()
        {
            return Ok(Some(old));
        }
        let _ = fs::remove_dir(shelter);
    }
    Ok(None)
}

pub fn previous_install(root: &Path) -> io::Result<Option<PathBuf>> {
    let legacy = root.with_file_name(bundle::LEGACY_BASE);
    if legacy.try_exists()? && regular(&legacy)?.is_dir() && legacy.join(RECEIPT).try_exists()? {
        return Ok(Some(legacy));
    }
    Ok(None)
}

// Keep the first installation usable until the new files and their shell
// entries are in place. A failed registration can be retried from Setup.
fn deploy(
    stage: tempfile::TempDir,
    root: &Path,
    register: impl FnOnce(Option<&Path>) -> io::Result<()>,
) -> io::Result<String> {
    let previous = previous_install(root)?;
    if let Some(legacy) = &previous {
        verify_listing(legacy)?;
        idle(legacy, false)?;
    }
    let backup = install_folder(stage, root)?;
    let mut messages = Vec::new();
    if let Some(path) = backup {
        messages.push(format!(
            "Extra files from your earlier installation are in {}.",
            path.display()
        ));
    }
    if let Err(e) = register(previous.as_deref()) {
        messages.push(format!(
            "Installed in {}. Windows couldn’t finish registering the app or its shortcuts. Run setup again to retry. {e}", root.display()
        ));
    } else {
        messages.push("Find RES Producer in your Start menu.".into());
        if let Some(legacy) = previous {
            match retire(&legacy) {
                Ok(true) => messages.push(format!("Your other files stayed in {}.", legacy.display())),
                Ok(false) => {}
                Err(e) => messages.push(format!("The new app is ready. Close any older windows and run setup again to finish cleaning up {}. {e}",legacy.display())),
            }
        }
    }
    Ok(messages.join("\n"))
}

// Re-check the old files after registration. Never recursively delete a
// program folder, which may also contain projects or other personal files.
fn retire(root: &Path) -> io::Result<bool> {
    let list = verify_listing(root)?;
    idle(root, false)?;
    remove_listed(root, &list, false)?;
    fs::remove_file(root.join(RECEIPT))?;
    if fs::read_dir(root)?.next().is_some() {
        return Ok(true);
    }
    fs::remove_dir(root)?;
    Ok(false)
}

pub fn verify(path: &Path) -> io::Result<()> {
    // Exercise the actual file transactions without touching the profile's
    // Programs folder, Start menu, desktop, registry or live uninstaller.
    let work = tempfile::tempdir()?;
    let root = work.path().join(bundle::BASE);
    let legacy = work.path().join(bundle::LEGACY_BASE);
    // Reproduce a previous native installation, move it to the renamed
    // directory, then exercise another upgrade at the new location.
    for pass in 0..3 {
        let staging = tempfile::tempdir_in(work.path())?;
        bundle::unpack(path, &staging, |_| Ok(()))?;
        if pass == 0 {
            install_folder(staging, &legacy)?;
            continue;
        }
        let mut registered = false;
        let status = deploy(staging, &root, |prior| {
            if prior != (pass == 1).then_some(legacy.as_path()) {
                return Err(io::Error::other("Unexpected migration source."));
            }
            shell::verify_links(&work, prior)?;
            registered = true;
            Ok(())
        })?;
        if !registered || legacy.try_exists()? || !root.join(APP).is_file() {
            return Err(io::Error::other(format!("Test upgrade failed. {status}")));
        }
    }
    bundle::verify_program(&root.join(APP), 120)?;
    let list = verify_listing(&root)?;
    idle(&root, false).map_err(|e| io::Error::other(format!("Test removal failed. {e}")))?;
    remove_listed(&root, &list, false)?;
    fs::remove_file(root.join(RECEIPT))?;
    fs::remove_dir(root)?;
    work.close()
}

pub fn install(paths: &Paths, desktop: bool, progress: &Progress) -> io::Result<String> {
    let parent = paths.root.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".recordbyme-stage-")
        .tempdir_in(parent)?;
    bundle::unpack(&env::current_exe()?, &stage, |n| {
        progress.step((n * 850.) as u32)
    })?;
    progress.step(880)?;
    deploy(stage, &paths.root, |previous| {
        progress.value.store(950, Ordering::Release);
        shell::register(paths, desktop, previous)
    })
}

pub fn uninstall(paths: &Paths, progress: &Progress) -> io::Result<String> {
    let root = &paths.root;
    if env::current_exe()?.canonicalize()? != root.join(REMOVE).canonicalize()? {
        return Err(io::Error::other(
            "Use the uninstaller in the installed app folder.",
        ));
    }
    progress.step(80)?;
    let list = verify_listing(root)?;
    idle(root, true)?;
    // A shortcut may have started setup with the app folder as its working
    // directory. Release that directory handle before removing the folder.
    env::set_current_dir(root.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    progress.step(880)?;
    remove_listed(root, &list, true)?;
    shell::unregister(paths)?;
    progress.value.store(980, Ordering::Release);
    self_replace::self_delete_outside_path(root)?;
    fs::remove_file(root.join(RECEIPT))?;
    let _ = fs::remove_dir(root);
    Ok("Your recordings, projects and preferences are still on this PC.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn stage(parent: &Path, value: &str) -> tempfile::TempDir {
        let staging = tempfile::tempdir_in(parent).unwrap();
        let mut files = vec![];
        for name in bundle::REQUIRED
            .iter()
            .copied()
            .chain(["resources/wallpapers/test.jpg"])
        {
            let path = staging.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, value).unwrap();
            files.push(bundle::Entry {
                name: name.into(),
                size: value.len() as u64,
                digest: bundle::checksum(&path).unwrap(),
            });
        }
        let inv = Inventory {
            version: bundle::VERSION.into(),
            files,
        };
        fs::write(
            staging.path().join(RECEIPT),
            serde_json::to_vec(&inv).unwrap(),
        )
        .unwrap();
        staging
    }
    #[test]
    fn renamed_upgrade_keeps_media_and_registers_before_retiring_the_previous_app() {
        let work = tempfile::tempdir().unwrap();
        let old = work.path().join(bundle::LEGACY_BASE);
        let new = work.path().join(bundle::BASE);
        install_folder(stage(work.path(), "v1"), &old).unwrap();
        fs::write(old.join("personal.mp4"), b"keep").unwrap();
        let report = deploy(stage(work.path(), "v2"), &new, |from| {
            assert_eq!(from, Some(old.as_path()));
            assert!(old.join(APP).is_file() && new.join(APP).is_file());
            Ok(())
        })
        .unwrap();
        assert!(report.contains("other files"));
        assert_eq!(fs::read(old.join("personal.mp4")).unwrap(), b"keep");
        assert!(!old.join(APP).exists() && !old.join(RECEIPT).exists());
        assert_eq!(fs::read(new.join(APP)).unwrap(), b"v2");
        deploy(stage(work.path(), "v3"), &new, |from| {
            assert!(from.is_none());
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(new.join(APP)).unwrap(), b"v3");
    }

    #[test]
    fn a_registration_failure_retains_both_apps_and_a_retry_finishes_migration() {
        let work = tempfile::tempdir().unwrap();
        let old = work.path().join(bundle::LEGACY_BASE);
        let new = work.path().join(bundle::BASE);
        install_folder(stage(work.path(), "v1"), &old).unwrap();
        let report = deploy(stage(work.path(), "v2"), &new, |_| {
            Err(io::Error::other("busy menu"))
        })
        .unwrap();
        assert!(report.contains("busy menu"));
        verify_listing(&old).unwrap();
        verify_listing(&new).unwrap();
        deploy(stage(work.path(), "v2"), &new, |from| {
            assert_eq!(from, Some(old.as_path()));
            Ok(())
        })
        .unwrap();
        assert!(!old.exists());
        verify_listing(&new).unwrap();
    }

    #[test]
    fn upgrade_rejects_a_conflicting_target_or_modified_source() {
        let work = tempfile::tempdir().unwrap();
        let old = work.path().join(bundle::LEGACY_BASE);
        let new = work.path().join(bundle::BASE);
        install_folder(stage(work.path(), "v1"), &old).unwrap();
        fs::create_dir(&new).unwrap();
        fs::write(new.join("private.txt"), b"keep").unwrap();
        assert!(deploy(stage(work.path(), "v2"), &new, |_| panic!()).is_err());
        assert_eq!(fs::read(new.join("private.txt")).unwrap(), b"keep");
        verify_listing(&old).unwrap();
        fs::rename(&new, work.path().join("other")).unwrap();
        fs::write(old.join(APP), b"changed").unwrap();
        assert!(deploy(stage(work.path(), "v2"), &new, |_| panic!()).is_err());
        assert_eq!(fs::read(old.join(APP)).unwrap(), b"changed");
        assert!(!new.exists());
    }

    #[test]
    fn upgrade_removes_only_verified_preview_one_helpers() {
        let work = tempfile::tempdir().unwrap();
        let root = work.path().join("preview");
        install_folder(stage(work.path(), "original"), &root).unwrap();
        let mut receipt = Inventory::installed(&root).unwrap();
        receipt.version = "2.0.0-preview.1".into();
        for &name in bundle::PREVIEW_1 {
            let path = root.join(name);
            fs::write(&path, b"old").unwrap();
            receipt.files.push(bundle::Entry {
                name: name.into(),
                size: 3,
                digest: bundle::checksum(&path).unwrap(),
            });
        }
        fs::write(root.join(RECEIPT), serde_json::to_vec(&receipt).unwrap()).unwrap();
        verify_listing(&root).unwrap();
        fs::write(root.join(bundle::PREVIEW_1[0]), b"changed").unwrap();
        assert!(install_folder(stage(work.path(), "replacement"), &root).is_err());
        fs::write(root.join(bundle::PREVIEW_1[0]), b"old").unwrap();
        assert!(
            install_folder(stage(work.path(), "replacement"), &root)
                .unwrap()
                .is_none()
        );
        let installed = verify_listing(&root).unwrap();
        assert_eq!(installed.version, bundle::VERSION);
        assert!(bundle::PREVIEW_1.iter().all(|f| !root.join(f).exists()));
    }

    #[test]
    fn upgrades_only_replace_owned_files_and_never_erase_extra_files() {
        let work = tempfile::tempdir().unwrap();
        let root = work.path().join("test app");
        install_folder(stage(work.path(), "v1"), &root).unwrap();
        fs::write(root.join("project.resproj"), b"keep").unwrap();
        let old = install_folder(stage(work.path(), "v2"), &root)
            .unwrap()
            .unwrap();
        assert_eq!(fs::read(old.join("project.resproj")).unwrap(), b"keep");
        assert_eq!(fs::read(root.join(APP)).unwrap(), b"v2");
        let inv = verify_listing(&root).unwrap();
        fs::write(root.join("other.mp4"), b"keep").unwrap();
        remove_listed(&root, &inv, true).unwrap();
        assert_eq!(fs::read(root.join("other.mp4")).unwrap(), b"keep");
        assert!(root.join(REMOVE).exists());
        assert!(!root.join(APP).exists());
    }
    #[test]
    fn refuse_an_unrelated_directory_or_changed_files() {
        let work = tempfile::tempdir().unwrap();
        let root = work.path().join("test app");
        fs::create_dir(&root).unwrap();
        assert!(install_folder(stage(work.path(), "v1"), &root).is_err());
        assert!(root.read_dir().unwrap().next().is_none());
        fs::remove_dir(&root).unwrap();
        install_folder(stage(work.path(), "v1"), &root).unwrap();
        fs::write(root.join(APP), "changed").unwrap();
        assert!(install_folder(stage(work.path(), "v2"), &root).is_err());
        assert_eq!(fs::read(root.join(APP)).unwrap(), b"changed");
    }
    #[test]
    fn active_application_prevents_upgrade_and_removal() {
        let work = tempfile::tempdir().unwrap();
        let root = work.path().join("app");
        install_folder(stage(work.path(), "v1"), &root).unwrap();
        let lock = fs::File::open(root.join(APP)).unwrap();
        assert!(idle(&root, true).is_err());
        assert!(install_folder(stage(work.path(), "v2"), &root).is_err());
        assert_eq!(fs::read(root.join(APP)).unwrap(), b"v1");
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(125));
            drop(lock);
        });
        idle(&root, false).unwrap();
        release.join().unwrap();
        assert!(
            install_folder(stage(work.path(), "v2"), &root)
                .unwrap()
                .is_none()
        );
        assert_eq!(fs::read(root.join(APP)).unwrap(), b"v2");
    }
}
