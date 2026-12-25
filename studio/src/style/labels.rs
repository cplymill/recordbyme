//! Interface labels only. A process owns one immutable snapshot so a control
//! can borrow its caption while the user edits the file in another program.
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    path::Path,
    sync::OnceLock,
};

pub const LANGUAGES: [(&str, &str); 10] = [
    ("en", "English"),
    ("es", "Español"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("ko", "한국어"),
    ("pt-BR", "Português (Brasil)"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
];
const NATIVE: &str = include_str!("../../assets/labels.txt");
thread_local! {static ACTIVE: Cell<usize> = const {Cell::new(0)};}

#[derive(Default)]
struct Language {
    code: String,
    name: String,
    words: HashMap<String, String>,
}

struct Catalog {
    keys: HashSet<String>,
    languages: Vec<Language>,
    warning: Option<String>,
}

fn key(label: &str) -> String {
    label.trim().to_ascii_lowercase()
}

impl Catalog {
    fn new() -> Self {
        let mut languages: Vec<_> = LANGUAGES
            .iter()
            .map(|&(code, name)| Language {
                code: code.into(),
                name: name.into(),
                ..Language::default()
            })
            .collect();
        // English uses the caller's exact capitalization and punctuation
        // unless a personal entry replaces it. Keep valid keys separate.
        let mut keys = HashSet::new();
        for line in NATIVE.lines().skip(1) {
            let mut terms = line.split('|');
            let label = key(terms.next().unwrap());
            for (language, term) in languages.iter_mut().skip(1).zip(terms) {
                language.words.insert(label.clone(), term.to_owned());
            }
            keys.insert(label);
        }
        Self {
            keys,
            languages,
            warning: None,
        }
    }

    fn load(path: Option<&Path>) -> Self {
        let mut data = Self::new();
        if let Some(path) = path {
            match lexicon::read(path) {
                Ok(Some(text)) => {
                    data.apply(&text);
                }
                Ok(None) => {}
                Err(e) => data.warning = Some(e),
            }
        }
        data
    }

    fn section(&mut self, title: &str) -> Option<usize> {
        let (code, name) = title.split_once('|').unwrap_or((title, ""));
        let code = code.trim();
        if let Some(index) = self
            .languages
            .iter()
            .position(|lang| lang.code.eq_ignore_ascii_case(code))
        {
            return Some(index);
        }
        let name = name.trim();
        if !(2..=24).contains(&code.len())
            || !code
                .split('-')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
            || self.languages.len() >= 64
            || !valid_text(name, 40)
            || self
                .languages
                .iter()
                .any(|v| v.name.eq_ignore_ascii_case(name))
        {
            return None;
        }
        self.languages.push(Language {
            code: code.into(),
            name: name.into(),
            ..Language::default()
        });
        Some(self.languages.len() - 1)
    }

    // A broken heading must never redirect later entries to the previous
    // language. An unknown key cannot rename a file or a user's scene.
    fn apply(&mut self, text: &str) -> usize {
        let mut section = None;
        let mut changed = 0;
        let mut bad = Vec::new();
        for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                section = line
                    .strip_prefix('[')
                    .and_then(|v| v.strip_suffix(']'))
                    .and_then(|v| self.section(v));
                if section.is_none() {
                    bad.push(i + 1)
                }
                continue;
            }
            let (Some(language), Some((original, value))) = (section, line.split_once('=')) else {
                bad.push(i + 1);
                continue;
            };
            let k = key(original);
            let value = value.trim();
            if !self.keys.contains(&k) || (!value.is_empty() && !valid_text(value, 256)) {
                bad.push(i + 1);
                continue;
            }
            if !value.is_empty() {
                self.languages[language].words.insert(k, value.to_string());
                changed += 1;
            }
        }
        if let Some(first) = bad.first() {
            self.warning = Some(format!(
                "Lexicon.txt — {} invalid line(s). First error on line {first}.",
                bad.len()
            ));
        }
        changed
    }
    fn translate<'a>(&'a self, index: usize, label: &'a str) -> &'a str {
        let Some(lang) = self.languages.get(index) else {
            return label;
        };
        if lang.words.is_empty() {
            return label;
        }
        let k = key(label);
        lang.words
            .get(&k)
            .or_else(|| {
                lang.words
                    .get(k.trim_end_matches('…').trim_end_matches("..."))
            })
            .map_or(label, String::as_str)
    }
}

fn valid_text(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= limit
        && !value.chars().any(|ch| {
            ch.is_control() || matches!(ch,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
}

fn catalog() -> &'static Catalog {
    static ALL: OnceLock<Catalog> = OnceLock::new();
    ALL.get_or_init(|| {
        #[cfg(all(feature = "screenshots", not(test)))]
        if let Some(file) = std::env::var_os("STUDIO_TEST_LEXICON") {
            return Catalog::load(Some(Path::new(&file)));
        }
        Catalog::load(lexicon::path().as_deref())
    })
}

pub(super) fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    catalog()
        .languages
        .iter()
        .map(|l| (l.code.as_str(), l.name.as_str()))
}
pub(crate) fn set_language(index: usize) {
    ACTIVE.set(if index < catalog().languages.len() {
        index
    } else {
        0
    });
}
pub fn tr(label: &str) -> &str {
    if label.is_empty() {
        return label;
    }
    catalog().translate(ACTIVE.get(), label)
}

mod lexicon;
pub(super) use lexicon::controls;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_bundled_languages_have_valid_data_and_fallback() {
        assert_eq!(
            NATIVE.lines().next().unwrap(),
            LANGUAGES.map(|(key, _)| key).join("|")
        );
        let mut seen = std::collections::HashSet::new();
        for l in NATIVE.lines().skip(1) {
            let words: Vec<_> = l.split('|').collect();
            assert_eq!(words.len(), LANGUAGES.len(), "{l}");
            assert!(seen.insert(words[0].to_ascii_lowercase()), "duplicate {l}");
            assert!(words.iter().all(|s| !s.trim().is_empty()), "{l}");
            // The first column holds the English label AND the lookup key.
            for (i, term) in words.iter().enumerate() {
                assert_eq!(
                    catalog().translate(i, words[0]),
                    *term,
                    "{}",
                    LANGUAGES[i].0
                );
            }
        }
        for i in 0..LANGUAGES.len() {
            set_language(i);
            assert_eq!(
                tr("Theme"),
                [
                    "Theme", "Tema", "Thème", "Design", "Tema", "Thema", "테마", "Tema", "主题",
                    "主題"
                ][i]
            );
            assert_eq!(tr("a name from my folder.mp4"), "a name from my folder.mp4");
            if i > 0 {
                assert!(
                    catalog().languages[i].words.len() > 200,
                    "{}",
                    LANGUAGES[i].0
                );
                assert_ne!(tr("Save"), "Save", "{}", LANGUAGES[i].0);
                assert_ne!(tr("Light"), "Light", "{}", LANGUAGES[i].0);
                assert_ne!(tr("Change folder…"), "Change folder…", "{}", LANGUAGES[i].0);
            }
        }
        set_language(LANGUAGES.len());
        assert_eq!(tr("Save"), "Save");
    }

    #[test]
    fn startup_keeps_the_original_wording_until_a_valid_override() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("Lexicon.txt");
        for entry in [
            None,
            Some(&b""[..]),
            Some(&b"[broken"[..]),
            Some(&[0xff][..]),
        ] {
            if let Some(bytes) = entry {
                std::fs::write(&path, bytes).unwrap();
            }
            let c = Catalog::load(Some(&path));
            assert_eq!(c.warning.is_some(), entry.is_some_and(|b| !b.is_empty()));
            assert_eq!(c.translate(0, "Saving…"), "Saving…");
            assert_eq!(c.translate(0, "STARTING"), "STARTING");
            assert_eq!(c.translate(1, "Save"), "Guardar");
            assert_eq!(c.languages.len(), LANGUAGES.len());
        }
        std::fs::write(
            &path,
            "[en]\nSaving = Storing…\n[sv | Svenska]\nSave = Spara\n",
        )
        .unwrap();
        let c = Catalog::load(Some(&path));
        assert!(c.warning.is_none());
        assert_eq!(c.translate(0, "Saving…"), "Storing…");
        assert_eq!(c.translate(0, "SAVING"), "Storing…");
        assert_eq!(c.translate(0, "Change folder…"), "Change folder…");
        assert_eq!(c.translate(10, "Save"), "Spara");
        assert_eq!(c.translate(10, "SAVING"), "SAVING");
    }

    #[test]
    fn personal_words_are_local_to_their_language_and_do_not_affect_the_fallback() {
        let mut c = Catalog::new();
        assert_eq!(c.apply("\u{feff}# RES\r\n[en]\r\nSave = Keep take\r\n[es]\nSave = Guardar toma\nOpen =\n[sv | Svenska]\nSave=Spara\nRecord = Spela in = nu"),4);
        assert!(c.warning.is_none());
        assert_eq!(c.translate(0, "Save"), "Keep take");
        assert_eq!(c.translate(1, "Save"), "Guardar toma");
        assert_eq!(c.translate(1, "Open"), "Abrir");
        assert_eq!(c.translate(10, "Save"), "Spara");
        assert_eq!(c.translate(10, "Record"), "Spela in = nu");
        assert_eq!(c.translate(10, "Open"), "Open");
        assert_eq!(c.languages[10].name, "Svenska");
        assert_eq!(c.translate(0, "Save.mp4"), "Save.mp4");
    }
    #[test]
    fn bad_sections_and_values_cannot_change_other_controls() {
        let mut c = Catalog::new();
        c.apply("Save=Oops\n[en]\nSave=OK\n[bad header]\nSave=Wrong\n[es]\nx.mp4=Not a file\nSave=Guar\u{202e}dar\n[en]\nOpen=Ready");
        assert!(c.warning.unwrap_or_default().contains("line 1"));
        assert_eq!(c.languages[0].words["save"], "OK");
        assert_eq!(c.languages[0].words["open"], "Ready");
        assert_eq!(c.languages[1].words["save"], "Guardar");
        assert!(!c.languages[1].words.contains_key("x.mp4"));
        assert_eq!(c.languages.len(), LANGUAGES.len());
    }
}
