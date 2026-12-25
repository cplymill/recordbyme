//! Per-user Start menu links and the Windows Installed apps entry.
use recordbyme::bundle::{APP, BASE, LEGACY_BASE, RECEIPT, REMOVE, VERSION};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr,
};
use windows::{
    Win32::{
        Foundation::ERROR_FILE_NOT_FOUND,
        System::{Com::*, Registry::*},
        UI::Shell::*,
    },
    core::{GUID, HSTRING, Interface, w},
};

#[derive(Clone)]
pub struct Paths {
    pub root: PathBuf,
    menu: PathBuf,
    desktop: Option<PathBuf>,
}
fn known(id: &GUID) -> io::Result<PathBuf> {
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
// Keep the old directory on upgrades, including pinned shortcuts and the
// existing uninstaller path. A fresh installation uses the new name.
fn install_root(programs: &Path) -> io::Result<PathBuf> {
    let new = programs.join(BASE);
    // Prefer an actual installation over an empty or unrelated folder.
    for dir in [&new, &programs.join(LEGACY_BASE)] {
        if dir.try_exists()? && super::regular(dir)?.is_dir() && dir.join(RECEIPT).try_exists()? {
            return Ok(dir.to_path_buf());
        }
    }
    Ok(new)
}

impl Paths {
    pub fn current() -> io::Result<Self> {
        Ok(Self {
            root: install_root(&known(&FOLDERID_LocalAppData)?.join("Programs"))?,
            menu: known(&FOLDERID_Programs)?.join(BASE),
            desktop: known(&FOLDERID_Desktop)
                .ok()
                .map(|d| d.join("RES Producer.lnk")),
        })
    }
    pub fn has_desktop(&self) -> bool {
        self.desktop.is_some()
    }
}
const KEY: windows::core::PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\RecordByMe.Native");
fn registry(root: &Path) -> io::Result<()> {
    // SAFETY: HKCU only. The strings and byte buffers remain alive for each
    // registry call, and the acquired key is closed on success and on error.
    unsafe {
        let mut key = HKEY::default();
        RegCreateKeyW(HKEY_CURRENT_USER, KEY, &mut key)
            .ok()
            .map_err(io::Error::other)?;
        let result = (|| -> windows::core::Result<()> {
            let mut uninstall = OsString::from("\"");
            uninstall.push(root.join(REMOVE));
            uninstall.push("\"");
            for (name, value) in [
                ("DisplayName", OsString::from(BASE)),
                ("DisplayVersion", OsString::from(VERSION)),
                ("DisplayIcon", root.join(APP).into_os_string()),
                ("InstallLocation", root.as_os_str().to_owned()),
                ("UninstallString", uninstall),
            ] {
                let data: Vec<u8> = value
                    .encode_wide()
                    .chain([0])
                    .flat_map(u16::to_le_bytes)
                    .collect();
                RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(&data)).ok()?;
            }
            for field in [w!("NoModify"), w!("NoRepair")] {
                RegSetValueExW(key, field, None, REG_DWORD, Some(&1u32.to_le_bytes())).ok()?;
            }
            Ok(())
        })();
        let _ = RegCloseKey(key);
        result.map_err(io::Error::other)
    }
}

enum Link<'a> {
    Check,
    Write(&'a str),
    Remove,
}

// True means we own this shortcut and carried out the requested action.
// A name collision must never cost a user a shortcut to a different program.
fn shortcut(file: &Path, app: &Path, action: Link<'_>) -> io::Result<bool> {
    let exists = match super::regular(file) {
        Ok(meta) if meta.is_file() => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Ok(_) | Err(_) => return Ok(false),
    };
    if !exists && !matches!(action, Link::Write(_)) {
        return Ok(false);
    }
    // SAFETY: shell objects stay on the thread's initialized COM apartment.
    unsafe {
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(io::Error::other)?;
        let persist: IPersistFile = link.cast().map_err(io::Error::other)?;
        let path = HSTRING::from(file.as_os_str());
        if exists {
            if persist.Load(&path, STGM_READ).is_err() {
                return Ok(false);
            }
            let mut target = [0u16; 32768];
            link.GetPath(&mut target, ptr::null_mut(), 0)
                .map_err(io::Error::other)?;
            let len = target.iter().position(|c| *c == 0).unwrap_or(target.len());
            let actual = OsString::from_wide(&target[..len]);
            if !actual.eq_ignore_ascii_case(app.as_os_str()) {
                return Ok(false);
            }
        }
        match action {
            Link::Check => {}
            Link::Remove => {
                drop(persist);
                drop(link);
                fs::remove_file(file)?;
            }
            Link::Write(args) => {
                link.SetPath(&HSTRING::from(app.as_os_str()))
                    .map_err(io::Error::other)?;
                link.SetArguments(&HSTRING::from(args))
                    .map_err(io::Error::other)?;
                link.SetWorkingDirectory(&HSTRING::from(
                    app.parent().ok_or(io::ErrorKind::InvalidInput)?.as_os_str(),
                ))
                .map_err(io::Error::other)?;
                link.SetIconLocation(&HSTRING::from(app.as_os_str()), 0)
                    .map_err(io::Error::other)?;
                persist.Save(&path, true).map_err(io::Error::other)?;
            }
        }
    }
    Ok(true)
}

fn links(paths: &Paths, install: bool, desktop: bool) -> io::Result<()> {
    if install {
        fs::create_dir_all(&paths.menu)?;
    }
    if paths.menu.try_exists()? {
        super::regular(&paths.menu)?;
    }
    let app = paths.root.join(APP);
    // SAFETY: this worker owns its COM apartment. The closure ensures
    // uninitialization after all ShellLink objects have been dropped.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(io::Error::other)?;
        let result = (|| -> io::Result<()> {
            let upgrade = paths
                .root
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(LEGACY_BASE));
            let old_menu = paths.menu.with_file_name(LEGACY_BASE);
            let migrate = upgrade && old_menu.try_exists()? && super::regular(&old_menu)?.is_dir();
            for (name, previous, args) in [
                (BASE, "Record By Me", "--studio"),
                ("Quick Record", "Quick Record", "--quick"),
                ("Video Editor", "Video Editor", "--edit"),
            ] {
                let action = if install {
                    Link::Write(args)
                } else {
                    Link::Remove
                };
                let ok = shortcut(&paths.menu.join(format!("{name}.lnk")), &app, action)?;
                if migrate && (ok || !install) {
                    shortcut(
                        &old_menu.join(format!("{previous}.lnk")),
                        &app,
                        Link::Remove,
                    )?;
                }
            }
            if migrate {
                let _ = fs::remove_dir(&old_menu);
            }
            if let Some(file) = &paths.desktop {
                let old = file.with_file_name("Record By Me Native.lnk");
                let replace = upgrade && shortcut(&old, &app, Link::Check)?;
                if !install || desktop || replace {
                    let action = if install {
                        Link::Write("--studio")
                    } else {
                        Link::Remove
                    };
                    let ok = shortcut(file, &app, action)?;
                    if replace && (ok || !install) {
                        shortcut(&old, &app, Link::Remove)?;
                    }
                }
            }
            Ok(())
        })();
        CoUninitialize();
        result
    }
}
pub(super) fn verify_links(work: &tempfile::TempDir) -> io::Result<()> {
    let desktop = work.path().join("Desktop.lnk");
    let paths = Paths {
        root: work.path().join(BASE),
        menu: work.path().join("Menu"),
        desktop: Some(desktop.clone()),
    };
    links(&paths, true, true)?;
    if !desktop.is_file() || fs::read_dir(&paths.menu)?.count() != 3 {
        return Err(io::Error::other(
            "Setup could not create all test shortcuts.",
        ));
    }
    links(&paths, false, false)?;
    if desktop.try_exists()? {
        return Err(io::Error::other("A test shortcut was left behind."));
    }
    fs::remove_dir(paths.menu)
}

pub fn register(paths: &Paths, desktop: bool) -> io::Result<()> {
    registry(&paths.root)?;
    links(paths, true, desktop)
}
pub fn unregister(paths: &Paths) -> io::Result<()> {
    links(paths, false, false)?;
    let _ = fs::remove_dir(&paths.menu);
    // SAFETY: remove only our fixed per-user uninstall entry.
    let result = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, KEY) };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    result.ok().map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_install_and_upgrade_keep_the_right_directory_and_shortcuts() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let old = base.join(LEGACY_BASE);
        assert_eq!(install_root(base).unwrap(), base.join(BASE));
        fs::create_dir(&old).unwrap();
        assert_eq!(install_root(base).unwrap(), base.join(BASE));
        fs::write(old.join(RECEIPT), b"test").unwrap();
        fs::write(old.join(APP), b"test").unwrap();
        assert_eq!(install_root(base).unwrap(), old);
        fs::create_dir(base.join(BASE)).unwrap();
        assert_eq!(install_root(base).unwrap(), old);
        fs::write(base.join(BASE).join(RECEIPT), b"test").unwrap();
        assert_eq!(install_root(base).unwrap(), base.join(BASE));
        let programs = base.join("menu");
        let desktop = base.join("desktop");
        fs::create_dir_all(programs.join(LEGACY_BASE)).unwrap();
        fs::create_dir(&desktop).unwrap();
        let paths = Paths {
            root: old.clone(),
            menu: programs.join(BASE),
            desktop: Some(desktop.join("RES Producer.lnk")),
        };
        let old_desktop = desktop.join("Record By Me Native.lnk");
        let first = programs.join(LEGACY_BASE).join("Record By Me.lnk");
        let other = programs.join(LEGACY_BASE).join("Video Editor.lnk");
        // SAFETY: these shell calls stay on the test thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            shortcut(&old_desktop, &old.join(APP), Link::Write("--studio")).unwrap();
            shortcut(&first, &old.join(APP), Link::Write("--studio")).unwrap();
            shortcut(&other, &base.join("another.exe"), Link::Write("")).unwrap();
            CoUninitialize();
        }
        links(&paths, true, false).unwrap();
        assert!(paths.menu.join("RES Producer.lnk").is_file());
        assert!(paths.desktop.as_ref().unwrap().is_file());
        assert!(!old_desktop.exists() && !first.exists());
        links(&paths, false, false).unwrap();
        assert!(other.is_file());
        assert!(!paths.desktop.as_ref().unwrap().exists());
    }
    #[test]
    fn create_and_remove_only_shortcuts_to_our_executable_in_a_scratch_folder() {
        let work = tempfile::tempdir().unwrap();
        let root = work.path().join("App");
        fs::create_dir(&root).unwrap();
        fs::write(root.join(APP), b"placeholder").unwrap();
        let paths = Paths {
            root,
            menu: work.path().join("Menu"),
            desktop: Some(work.path().join("Desktop.lnk")),
        };
        links(&paths, true, true).unwrap();
        assert_eq!(paths.menu.read_dir().unwrap().count(), 3);
        let desktop = paths.desktop.as_ref().unwrap();
        assert!(desktop.is_file());
        let other = Paths {
            root: work.path().join("Another app"),
            menu: paths.menu.clone(),
            desktop: paths.desktop.clone(),
        };
        links(&other, false, false).unwrap();
        assert!(desktop.is_file());
        // Production unregistration follows removal of the application.
        fs::remove_file(paths.root.join(APP)).unwrap();
        links(&paths, false, false).unwrap();
        assert_eq!(paths.menu.read_dir().unwrap().count(), 0);
        assert!(!desktop.exists());
    }
}
