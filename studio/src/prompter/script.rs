//! Plain text only. A draft belongs to this recording window and is never
//! written to a project, preferences or disk without an explicit Save as.
use super::layout::Layout;
use crate::picker::{self, Media};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

pub(super) const LIMIT: usize = 50_000;
pub(super) const TOO_LONG: &str = "The script limit is 50,000 characters.";
const MAX_BYTES: usize = LIMIT * 4 + 3;
const NO_TEXT: &str = "No clipboard text available.";
const INVALID: &str = "Choose a UTF-8 text file.";
const WRITE_ERROR: &str = "Could not save the script.";

#[derive(Default)]
pub(super) struct Script {
    pub text: String,
    pub words: usize,
    pub layout: Layout,
    pub dirty: bool,
    pub replacement: Option<String>,
    pub note: Option<&'static str>,
}

impl Script {
    pub fn changed(&mut self, dirty: bool) {
        self.words = self.layout.reset(&self.text);
        self.dirty = dirty;
        self.note =
            (self.text.len() >= LIMIT && self.text.chars().count() >= LIMIT).then_some(TOO_LONG);
    }

    pub fn accept_paste(&mut self, text: &mut String) -> bool {
        if let Err(message) = normalize(text) {
            self.note = Some(message);
            return false;
        }
        !text.is_empty()
    }

    pub fn open(&mut self) -> Result<(), &'static str> {
        if let Some(path) = picker::choose(Media::Script)? {
            self.replacement = Some(load(&path)?);
        }
        Ok(())
    }

    pub fn save(&mut self) -> Result<(), &'static str> {
        if let Some(path) = picker::save(Path::new("Script.txt"))? {
            save(&path, &self.text)?;
            self.dirty = false;
            self.note = Some("Script saved");
        }
        Ok(())
    }
}

// eframe handles RequestPaste on the root renderer, but not in the
// immediate child viewport. Read only when the user clicks Paste.
pub(super) fn clipboard() -> Result<String, &'static str> {
    use clipboard_win::{Clipboard, formats, raw};
    let _open = Clipboard::new_attempts(3).map_err(|_| NO_TEXT)?;
    // Check the UTF-16 allocation under the same clipboard lock before
    // converting. Allow surrogate pairs, CRLF, BOM, NUL and allocator padding.
    if raw::size(formats::CF_UNICODETEXT).ok_or(NO_TEXT)?.get() > 4 * LIMIT + 64 {
        return Err(TOO_LONG);
    }
    let text: String = clipboard_win::get(formats::Unicode).map_err(|_| NO_TEXT)?;
    if text.is_empty() {
        return Err(NO_TEXT);
    }
    Ok(text)
}

// Bound both files and pastes before normalizing or laying out text.
fn normalize(text: &mut String) -> Result<(), &'static str> {
    if text.len() > MAX_BYTES {
        return Err(TOO_LONG);
    }
    if text.contains('\0') {
        return Err(INVALID);
    }
    let bom = text.len() - text.trim_start_matches('\u{feff}').len();
    if bom > 0 {
        text.drain(..bom);
    }
    if text.contains('\r') {
        *text = text.replace("\r\n", "\n").replace('\r', "\n");
    }
    if text.len() > LIMIT && text.chars().count() > LIMIT {
        return Err(TOO_LONG);
    }
    Ok(())
}

fn load(path: &Path) -> Result<String, &'static str> {
    let file = File::open(path).map_err(|_| "Could not open the script.")?;
    // Bound the read itself, even if the file grows or has no reported size.
    let mut bytes = vec![];
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| INVALID)?;
    if bytes.len() > MAX_BYTES {
        return Err(TOO_LONG);
    }
    let mut text = String::from_utf8(bytes).map_err(|_| INVALID)?;
    normalize(&mut text)?;
    if text.trim().is_empty() {
        return Err("The script is empty.");
    }
    Ok(text)
}

fn save(path: &Path, text: &str) -> Result<(), &'static str> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
    {
        return Err("Save the script as a .txt file.");
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or(WRITE_ERROR)?)
        .map_err(|_| WRITE_ERROR)?;
    temp.write_all(text.as_bytes()).map_err(|_| WRITE_ERROR)?;
    temp.as_file().sync_all().map_err(|_| WRITE_ERROR)?;
    temp.persist(path).map_err(|_| WRITE_ERROR)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn accepts_utf8_bom_and_windows_newlines_without_damaging_originals() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("原稿.txt");
        let input = "\u{feff}Ça va?\r\n你好\r\n\nFirst take\rLast line";
        fs::write(&path, input).unwrap();
        let script = load(&path).unwrap();
        assert_eq!(script, "Ça va?\n你好\n\nFirst take\nLast line");
        let copy = dir.path().join("copy.TXT");
        save(&copy, &script).unwrap();
        assert_eq!(load(&copy).unwrap(), script);
        save(&copy, "Revised").unwrap();
        assert_eq!(load(&copy).unwrap(), "Revised");
        assert_eq!(fs::read_to_string(&path).unwrap(), input);
        let wrong = dir.path().join("keep.mp4");
        fs::write(&wrong, b"untouched").unwrap();
        assert!(save(&wrong, "replacement").is_err());
        assert_eq!(fs::read(&wrong).unwrap(), b"untouched");
    }

    #[test]
    fn bad_files_and_oversized_input_are_rejected_instead_of_truncated() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("input.txt");
        for bad in [b"\xFF\xFE".as_slice(), b"a\0b", b"\xEF\xBB\xBF \r\n "] {
            fs::write(&p, bad).unwrap();
            assert!(load(&p).is_err());
        }
        fs::write(&p, "🌲".repeat(LIMIT)).unwrap();
        assert_eq!(load(&p).unwrap().chars().count(), LIMIT);
        for too_big in ["a".repeat(LIMIT + 1), "🌲".repeat(LIMIT + 1)] {
            fs::write(&p, too_big).unwrap();
            assert_eq!(load(&p).unwrap_err(), TOO_LONG);
        }
    }
}
