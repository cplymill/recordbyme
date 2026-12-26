//! File associations for the current Windows user. Never edit Explorer's UserChoice.
use recordbyme::bundle::APP;
use std::{
    ffi::{OsStr, OsString},
    io,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::Path,
};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        System::Registry::*,
        UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHDeleteEmptyKeyW},
    },
    core::HSTRING,
};

const TYPE: &str = "RESProducer.Project";
const EXT: &str = ".resproj";

fn value(root: HKEY, key: &str, name: &str) -> io::Result<Option<OsString>> {
    let mut data = vec![0u16; 32_768];
    let mut bytes = (data.len() * 2) as u32;
    // SAFETY: the output buffer is aligned for UTF-16 and sized in bytes.
    let status = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_NOEXPAND,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if matches!(status, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(None);
    }
    status.ok().map_err(io::Error::other)?;
    let s = &data[..bytes as usize / 2];
    Ok(Some(OsString::from_wide(s.strip_suffix(&[0]).unwrap_or(s))))
}

fn set(key: &str, name: &str, value: &OsStr) -> io::Result<()> {
    let data: Vec<u16> = value.encode_wide().chain([0]).collect();
    // SAFETY: write one terminated string below the current user's Classes key.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            (data.len() * 2) as u32,
        )
    }
    .ok()
    .map_err(io::Error::other)
}

fn update(base: &str, app: &Path, install: bool, unclaimed: bool) -> io::Result<()> {
    let class = format!(r"{base}\{TYPE}");
    let ext = format!(r"{base}\{EXT}");
    let open_with = format!(r"{ext}\OpenWithProgids");
    let command = format!(r"{class}\shell\open\command");
    let icon = format!(r"{class}\DefaultIcon");
    let mut quoted = OsString::from("\"");
    quoted.push(app);
    quoted.push("\"");
    let mut launch = quoted.clone();
    launch.push(" --edit \"%1\"");
    quoted.push(",0");
    let current = value(HKEY_CURRENT_USER, &command, "")?;
    if current.as_ref().is_some_and(|v| *v != launch) || (!install && current.is_none()) {
        return Ok(());
    }
    let values = [
        (&command, "", launch.as_os_str()),
        (&icon, "", quoted.as_os_str()),
        (&class, "", OsStr::new("RES Producer project")),
        (&open_with, TYPE, OsStr::new("")),
    ];
    if install {
        for (key, name, data) in values {
            set(key, name, data)?;
        }
        if unclaimed {
            set(&ext, "", OsStr::new(TYPE))?;
        }
    } else {
        // Preserve the extension default, custom verbs, and any unrelated handlers.
        for (key, name, expected) in values.into_iter().rev() {
            if value(HKEY_CURRENT_USER, key, name)?.as_deref() == Some(expected) {
                // SAFETY: delete only a matching value inside our own registration.
                unsafe {
                    RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name))
                }
                .ok()
                .map_err(io::Error::other)?;
            }
        }
        for key in [
            open_with,
            icon,
            command,
            format!(r"{class}\shell\open"),
            format!(r"{class}\shell"),
            class,
        ] {
            // SAFETY: Windows leaves nonempty keys untouched.
            let _ = unsafe { SHDeleteEmptyKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)) };
        }
    }
    Ok(())
}

pub(super) fn register(root: &Path, install: bool) -> io::Result<()> {
    let unclaimed = install && matches!(value(HKEY_CLASSES_ROOT, EXT, ""), Ok(None));
    update(r"Software\Classes", &root.join(APP), install, unclaimed)?;
    // SAFETY: shell association changes take no item pointers.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_handler_quotes_paths_and_keeps_another_default() {
        let dir = tempfile::tempdir().unwrap();
        let name = dir.path().file_name().unwrap().to_str().unwrap();
        let base = format!(r"Software\RESProducer.AssociationTest.{name}");
        let ext = format!(r"{base}\{EXT}");
        let command = format!(r"{base}\{TYPE}\shell\open\command");
        let app = Path::new(r"C:\Example Folder\Vídeo\Program.exe");
        // Exercise a unique test namespace outside the real file associations.
        update(&base, app, true, true).unwrap();
        let get = |key: &str| value(HKEY_CURRENT_USER, key, "").unwrap();
        assert_eq!(get(&ext).unwrap(), TYPE);
        assert_eq!(
            get(&command).unwrap(),
            r#""C:\Example Folder\Vídeo\Program.exe" --edit "%1""#
        );
        set(&ext, "", OsStr::new("Other.Application")).unwrap();
        update(&base, app, true, false).unwrap();
        assert_eq!(get(&ext).unwrap(), "Other.Application");
        update(&base, Path::new(r"C:\Another.exe"), false, false).unwrap();
        assert!(get(&command).is_some());
        update(&base, app, false, false).unwrap();
        assert!(get(&command).is_none());
        assert_eq!(get(&ext).unwrap(), "Other.Application");
        update(&base, app, false, false).unwrap();
        for key in [&ext, &base] {
            // SAFETY: only the two remaining test keys under our unique prefix.
            unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)) }
                .ok()
                .unwrap();
        }
    }
}
