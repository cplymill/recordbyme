//! The personal lexicon is data, never an executable, URL or shell command.
use super::{Catalog, NATIVE, catalog, tr};
use crate::library;
use eframe::egui::{Id, Ui};
use std::{
    fs,
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
};

pub(super) fn path() -> Option<PathBuf> {
    library::local().map(|dir| dir.join("Lexicon.txt"))
}
const LIMIT: u64 = 2 * 1024 * 1024;

pub(super) fn read(file: &Path) -> Result<Option<String>, String> {
    // Validate the opened handle itself. A replacement link must not be followed.
    let mut options = fs::OpenOptions::new();
    options
        .read(true)
        .custom_flags(windows::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT.0);
    let input = match options.open(file) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let meta = input.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err("Lexicon.txt must be a regular text file.".into());
    }
    let mut bytes = Vec::new();
    input
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Lexicon.txt must be no larger than 2 MiB.".into());
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| "Save Lexicon.txt as UTF-8.".into())
}

fn template(code: &str, name: &str) -> String {
    let mut text = format!(
        "# RES Producer — personal lexicon (UTF-8)\r\n\
        # Edit the words after the equals sign. Blank entries keep the standard wording.\r\n\
        # For example, Save = Save take\r\n\
        # Add sections for other languages at the end, for example\r\n\
        # [es]\r\n# Save = Guardar toma\r\n\
        # [sv | Svenska]\r\n# Save = Spara\r\n\
        # Use Check file in Settings, then close and reopen RES Producer.\r\n\r\n\
        [{code} | {name}]\r\n"
    );
    // Comments make the file searchable in the language the user sees.
    // Never prefill translations as overrides, so future updates still apply.
    let column = NATIVE
        .lines()
        .next()
        .and_then(|header| {
            header
                .split('|')
                .position(|id| id.eq_ignore_ascii_case(code))
        })
        .unwrap_or(0);
    let mut rows: Vec<_> = NATIVE
        .lines()
        .skip(1)
        .filter_map(|line| {
            let (key, _) = line.split_once('|')?;
            let hint = line.split('|').nth(column).filter(|s| *s != key);
            Some((key, hint))
        })
        .collect();
    rows.sort_by_cached_key(|(key, _)| key.to_ascii_lowercase());
    for (word, hint) in rows {
        if let Some(term) = hint {
            text.push_str("# ");
            text.push_str(term);
            text.push_str("\r\n");
        }
        text.push_str(word);
        text.push_str(" = \r\n");
    }
    text
}

fn prepare(file: &Path, code: &str, name: &str) -> Result<(), String> {
    fs::create_dir_all(file.parent().ok_or("Missing settings folder.")?)
        .map_err(|e| e.to_string())?;
    match fs::File::create_new(file) {
        Ok(mut out) => out
            .write_all(template(code, name).as_bytes())
            .map_err(|e| e.to_string()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let m = fs::symlink_metadata(file).map_err(|e| e.to_string())?;
            if m.is_file() && m.file_attributes() & 0x400 == 0 {
                Ok(())
            } else {
                Err("Check the location of Lexicon.txt.".into())
            }
        }
        Err(e) => Err(e.to_string()),
    }
}

fn edit(file: &Path, lang: &super::Language) -> Result<(), String> {
    prepare(file, &lang.code, &lang.name)?;
    let win = std::env::var_os("WINDIR").ok_or("Windows folder unavailable.")?;
    if Command::new(PathBuf::from(win).join("System32/notepad.exe"))
        .arg(file)
        .spawn()
        .is_err()
    {
        library::reveal(file)?;
    }
    Ok(())
}

fn check(file: &Path) -> Result<String, String> {
    let text = read(file)?.ok_or("Use Edit lexicon to create Lexicon.txt.")?;
    let mut data = Catalog::new();
    let count = data.apply(&text);
    if let Some(error) = data.warning {
        return Err(error);
    }
    Ok(format!("Lexicon.txt ✓   {} · {count}", tr("Entries")))
}

pub(crate) fn controls(ui: &mut Ui, index: usize) {
    let id = Id::new(("res-lexicon-status", index));
    let mut result = ui.data(|d| d.get_temp::<Result<String, String>>(id));
    ui.horizontal_wrapped(|ui| {
        let file = path();
        if ui.small_button(tr("Edit lexicon")).clicked()
            && let Some(p) = &file
            && let Some(lang) = catalog().languages.get(index)
        {
            result = Some(edit(p, lang).map(|()| p.display().to_string()));
        }
        if ui.small_button(tr("Check file")).clicked()
            && let Some(p) = &file
        {
            result = Some(check(p));
        }
        ui.weak(tr("Reopen the app to apply edits."));
    });
    if let Some(msg) = result {
        match &msg {
            Ok(text) => {
                ui.weak(text);
            }
            Err(e) => {
                ui.colored_label(crate::style::colors(ui).red, e);
            }
        }
        ui.data_mut(|d| d.insert_temp(id, msg));
    } else if let Some(error) = &catalog().warning {
        ui.colored_label(crate::style::colors(ui).red, error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_template_is_searchable_in_the_selected_language_without_pinning_old_words() {
        for (i, &(code, name)) in super::super::LANGUAGES.iter().enumerate() {
            let mut data = Catalog::new();
            let text = template(code, name);
            let save = data.translate(i, "Save");
            if i > 0 {
                assert!(
                    text.contains(&format!("\r\n# {save}\r\nSave = \r\n")),
                    "{code}"
                );
            }
            assert_eq!(data.apply(&text), 0);
            assert!(data.warning.is_none(), "{code}");
            assert_eq!(
                data.apply(&text.replace("\r\nSave = \r\n", "\r\nSave = Test\r\n")),
                1
            );
            assert_eq!(data.translate(i, "Save"), "Test");
        }
        let mut data = Catalog::new();
        assert_eq!(data.apply(&template("sv", "Svenska")), 0);
        assert!(data.warning.is_none());
        assert_eq!(data.translate(10, "Save"), "Save");
    }
    #[test]
    fn template_roundtrips_and_existing_edits_are_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Lexicon.txt");
        assert!(read(&file).unwrap().is_none());
        prepare(&file, "en", "English").unwrap();
        let generated = read(&file).unwrap().unwrap();
        assert!(generated.contains("\r\nSave = \r\n"));
        assert_eq!(
            generated.lines().filter(|s| s.ends_with(" = ")).count(),
            NATIVE.lines().count() - 1
        );
        assert!(check(&file).unwrap().ends_with("· 0"));
        let personal = "[en]\nSave = Store take";
        fs::write(&file, personal).unwrap();
        prepare(&file, "es", "Español").unwrap();
        assert_eq!(read(&file).unwrap().unwrap(), personal);
        assert!(check(&file).unwrap().ends_with("· 1"));
        fs::write(&file, "[en]\r\nSave = Keep\r\nNoSuchButton = Remove").unwrap();
        assert!(check(&file).unwrap_err().contains("line 3"));
        assert_eq!(Catalog::load(Some(&file)).translate(0, "Save"), "Keep");
        fs::write(&file, [0xff, 0xfe]).unwrap();
        assert!(check(&file).is_err());
        fs::write(&file, vec![b'a'; LIMIT as usize + 1]).unwrap();
        assert!(read(&file).is_err());
    }
}
