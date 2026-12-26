//! Per-user Start menu links and the Windows Installed apps entry.
use recordbyme::bundle::{APP, BASE, LEGACY_BASE, REMOVE, VERSION};
use recordbyme::storage::known;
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
    core::{HSTRING, Interface, w},
};

#[derive(Clone)]
pub struct Paths {
    pub root: PathBuf,
    menu: PathBuf,
    desktop: Option<PathBuf>,
}

impl Paths {
    pub fn current() -> io::Result<Self> {
        Ok(Self {
            root: known(&FOLDERID_LocalAppData)?.join("Programs").join(BASE),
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
    Write(&'a str, Option<&'a Path>),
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
    if !exists && !matches!(action, Link::Write(..)) {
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
            // Only retarget a shortcut pointing to the verified prior installation.
            if !actual.eq_ignore_ascii_case(app.as_os_str())
                && !matches!(action, Link::Write(_, Some(old)) if actual.eq_ignore_ascii_case(old.as_os_str()))
            {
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
            Link::Write(args, _) => {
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

fn links(paths: &Paths, install: bool, desktop: bool, previous: Option<&Path>) -> io::Result<()> {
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
            let prior = previous.map(|root| root.join(APP));
            let old_app = prior.as_deref().unwrap_or(&app);
            let old_menu = paths.menu.with_file_name(LEGACY_BASE);
            let migrate =
                prior.is_some() && old_menu.try_exists()? && super::regular(&old_menu)?.is_dir();
            for (name, previous, args) in [
                (BASE, "Record By Me", "--studio"),
                ("Quick Record", "Quick Record", "--quick"),
                ("Video Editor", "Video Editor", "--edit"),
            ] {
                let action = if install {
                    Link::Write(args, prior.as_deref())
                } else {
                    Link::Remove
                };
                let ok = shortcut(&paths.menu.join(format!("{name}.lnk")), &app, action)?;
                if migrate && ok {
                    shortcut(
                        &old_menu.join(format!("{previous}.lnk")),
                        old_app,
                        Link::Remove,
                    )?;
                }
            }
            if migrate {
                let _ = fs::remove_dir(&old_menu);
            }
            if let Some(file) = &paths.desktop {
                let old = file.with_file_name("Record By Me Native.lnk");
                let replace = prior.is_some() && shortcut(&old, old_app, Link::Check)?;
                // Previews 6–9 already used the new shortcut name with the old target.
                let retarget = prior.is_some() && shortcut(file, old_app, Link::Check)?;
                if !install || desktop || replace || retarget {
                    let action = if install {
                        Link::Write("--studio", prior.as_deref())
                    } else {
                        Link::Remove
                    };
                    let ok = shortcut(file, &app, action)?;
                    if replace && ok {
                        shortcut(&old, old_app, Link::Remove)?;
                    }
                }
            }
            Ok(())
        })();
        CoUninitialize();
        result
    }
}
pub(super) fn verify_links(work: &tempfile::TempDir, previous: Option<&Path>) -> io::Result<()> {
    let desktop = work.path().join("Desktop.lnk");
    let paths = Paths {
        root: work.path().join(BASE),
        menu: work.path().join("Menu"),
        desktop: Some(desktop.clone()),
    };
    if let Some(prior) = previous {
        let old = Paths {
            root: prior.to_owned(),
            ..paths.clone()
        };
        links(&old, true, true, None)?;
    }
    links(&paths, true, previous.is_none(), previous)?;
    if !desktop.is_file() || fs::read_dir(&paths.menu)?.count() != 3 {
        return Err(io::Error::other(
            "Setup could not create all test shortcuts.",
        ));
    }
    links(&paths, false, false, None)?;
    if desktop.try_exists()? {
        return Err(io::Error::other("A test shortcut was left behind."));
    }
    fs::remove_dir(paths.menu)
}

pub fn register(paths: &Paths, desktop: bool, previous: Option<&Path>) -> io::Result<()> {
    registry(&paths.root)?;
    super::association::register(&paths.root, true)?;
    links(paths, true, desktop, previous)
}
pub fn unregister(paths: &Paths) -> io::Result<()> {
    super::association::register(&paths.root, false)?;
    links(paths, false, false, None)?;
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
    fn upgrade_retargets_existing_links_and_preserves_unrelated_shortcuts() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let old = base.join(LEGACY_BASE);
        let new = base.join(BASE);
        for root in [&old, &new] {
            fs::create_dir(root).unwrap();
            fs::write(root.join(APP), b"test").unwrap();
        }
        let programs = base.join("menu");
        let desktop = base.join("desktop");
        fs::create_dir_all(programs.join(LEGACY_BASE)).unwrap();
        fs::create_dir(&desktop).unwrap();
        let paths = Paths {
            root: new.clone(),
            menu: programs.join(BASE),
            desktop: Some(desktop.join("RES Producer.lnk")),
        };
        let old_desktop = desktop.join("Record By Me Native.lnk");
        let first = programs.join(LEGACY_BASE).join("Record By Me.lnk");
        let other = programs.join(LEGACY_BASE).join("Video Editor.lnk");
        // SAFETY: these shell calls stay on the test thread.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            shortcut(&old_desktop, &old.join(APP), Link::Write("--studio", None)).unwrap();
            shortcut(&first, &old.join(APP), Link::Write("--studio", None)).unwrap();
            shortcut(&other, &base.join("another.exe"), Link::Write("", None)).unwrap();
            CoUninitialize();
        }
        let former = Paths {
            root: old.clone(),
            ..paths.clone()
        };
        links(&former, true, true, None).unwrap();
        links(&paths, true, false, Some(&old)).unwrap();
        assert!(paths.menu.join("RES Producer.lnk").is_file());
        // SAFETY: each shortcut is opened and released in this apartment.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            for file in [
                paths.menu.join("RES Producer.lnk"),
                paths.menu.join("Video Editor.lnk"),
                paths.menu.join("Quick Record.lnk"),
                paths.desktop.clone().unwrap(),
            ] {
                assert!(shortcut(&file, &new.join(APP), Link::Check).unwrap());
                assert!(!shortcut(&file, &old.join(APP), Link::Check).unwrap());
            }
            CoUninitialize();
        }
        assert!(paths.desktop.as_ref().unwrap().is_file());
        assert!(!old_desktop.exists() && !first.exists());
        links(&paths, false, false, None).unwrap();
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
        links(&paths, true, true, None).unwrap();
        assert_eq!(paths.menu.read_dir().unwrap().count(), 3);
        let desktop = paths.desktop.as_ref().unwrap();
        assert!(desktop.is_file());
        let other = Paths {
            root: work.path().join("Another app"),
            menu: paths.menu.clone(),
            desktop: paths.desktop.clone(),
        };
        links(&other, false, false, None).unwrap();
        assert!(desktop.is_file());
        // Production unregistration follows removal of the application.
        fs::remove_file(paths.root.join(APP)).unwrap();
        links(&paths, false, false, None).unwrap();
        assert_eq!(paths.menu.read_dir().unwrap().count(), 0);
        assert!(!desktop.exists());
    }
}
