//! Explicit font imports. Never fetch a URL from a project or execute a
//! stylesheet. A pasted Google Fonts link supplies just a family name.
use super::{Progress, Result, media, model::Edit};
use ab_glyph::FontArc;
use recordbyme::http;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use url::Url;

const LIMIT: u64 = 32 * 1024 * 1024;

#[derive(Clone)]
pub enum Target {
    Captions,
    Annotation(String),
}
impl Target {
    pub fn apply(&self, edit: &mut Edit, family: String) -> Result<()> {
        let name = match self {
            Self::Captions => &mut edit.auto_caption_settings.font_family,
            Self::Annotation(id) => {
                &mut edit
                    .annotation_regions
                    .iter_mut()
                    .find(|n| n.span.id == *id && n.kind == "text")
                    .ok_or("Select a text annotation.")?
                    .style
                    .font_family
            }
        };
        *name = family;
        Ok(())
    }
}
pub fn family(input: &str) -> Result<String> {
    let invalid = "Enter a font family or a Google Fonts link.";
    let input = input.trim();
    if input.len() > 2048 {
        return Err(invalid.into());
    }
    let value = if let Some(start) = input.find("https://") {
        let link = input[start..]
            .split(['\'', '"', ')', ' ', '\t', '\r', '\n'])
            .next()
            .ok_or(invalid)?;
        let url = Url::parse(link).map_err(|_| invalid)?;
        if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
            return Err(invalid.into());
        }
        match (url.domain(), url.path()) {
            (Some("fonts.googleapis.com"), "/css2" | "/css") => url
                .query_pairs()
                .find(|(key, _)| key == "family")
                .map(|(_, name)| name.split([':', '|']).next().unwrap_or_default().to_owned())
                .ok_or(invalid)?,
            (Some("fonts.google.com"), path) => path
                .strip_prefix("/specimen/")
                .ok_or(invalid)?
                .replace('+', " "),
            _ => return Err(invalid.into()),
        }
    } else {
        input.to_owned()
    };
    let name = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty()
        || name.len() > 96
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'-')
    {
        return Err(invalid.into());
    }
    Ok(name)
}

fn font_url(sheet: &str) -> Result<Url> {
    for block in sheet.split("url(").skip(1) {
        let Some((link, _)) = block.split_once(')') else {
            continue;
        };
        let Ok(url) = Url::parse(link.trim().trim_matches(['\'', '"'])) else {
            continue;
        };
        if url.scheme() == "https"
            && url.domain() == Some("fonts.gstatic.com")
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.path().starts_with("/s/")
            && url.path().ends_with(".ttf")
            && url.query().is_none()
            && url.fragment().is_none()
        {
            return Ok(url);
        }
    }
    Err("No TrueType font was available. Choose a local font file instead.".into())
}

fn managed(root: &Path, family: &str) -> PathBuf {
    let digest = Sha256::digest(family.to_ascii_lowercase().as_bytes());
    root.join("Fonts").join(format!("google-{digest:x}.ttf"))
}
pub fn local_font(path: &Path) -> Result<FontArc> {
    let data = media::read_small(path, LIMIT)?;
    FontArc::try_from_vec(data).map_err(|_| "Choose a valid TrueType or OpenType font.".into())
}

pub fn cached(family: &str) -> Option<FontArc> {
    let first = family.split(',').next()?.trim().trim_matches(['\'', '"']);
    let path = managed(&crate::library::local()?, first);
    path.is_file().then(|| local_font(&path).ok()).flatten()
}

pub fn download(root: &Path, name: &str, progress: &Progress) -> Result<()> {
    let name = family(name)?;
    let path = managed(root, &name);
    progress.update("Finding font", 0.1)?;
    if path.is_file() {
        return local_font(&path).map(drop);
    }
    let mut query = Url::parse("https://fonts.googleapis.com/css2").unwrap();
    query.query_pairs_mut().append_pair("family", &name);
    let mut css = Vec::new();
    http::get(query.as_str(), 256 * 1024, |chunk| {
        progress.check()?;
        css.extend_from_slice(chunk);
        Ok(())
    })?;
    let url = font_url(std::str::from_utf8(&css).map_err(|_| "Invalid font response.")?)?;
    progress.update("Downloading font", 0.4)?;
    let dir = path.parent().ok_or("No font directory.")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut output = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    http::get(url.as_str(), LIMIT, |block| {
        progress.check()?;
        output.write_all(block).map_err(|e| e.to_string())
    })?;
    output.as_file().sync_all().map_err(|e| e.to_string())?;
    progress.update("Checking font", 0.9)?;
    local_font(output.path())?;
    progress.check()?;
    match output.persist_noclobber(&path) {
        Ok(_) => Ok(()),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
            local_font(&path).map(drop)
        }
        Err(e) => Err(e.error.to_string()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_family_or_google_links_analyzes_only_the_font_name() {
        for request in [
            "Crimson   Pro",
            "https://fonts.google.com/specimen/Crimson+Pro",
            "@import url('https://fonts.googleapis.com/css2?family=Crimson+Pro:wght@400;700&display=swap');",
            "https://fonts.googleapis.com/css?family=Crimson%20Pro|Other",
        ] {
            assert_eq!(family(request).unwrap(), "Crimson Pro");
        }
        for invalid in [
            "",
            "../not-a-font",
            "https://example.org/css2?family=Crimson+Pro",
            "https://fonts.googleapis.com/css2?family=..%2Fa",
            "https://fonts.google.com@other.invalid/specimen/Roboto",
        ] {
            assert!(family(invalid).is_err());
        }
        assert!(font_url("url(https://fonts.gstatic.com.example.org/s/a.ttf)").is_err());
        assert!(font_url("url(file:///C:/users/a.ttf)").is_err());
        assert!(font_url("url(https://fonts.gstatic.com/s/a.woff2)").is_err());
        assert!(font_url("url('https://fonts.gstatic.com/s/example/a.ttf')").is_ok());
    }
    #[test]
    fn cancellation_and_invalid_font_data_never_replace_any_file() {
        let tmp = tempfile::tempdir().unwrap();
        let path = managed(tmp.path(), "Test");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"keep").unwrap();
        assert!(download(tmp.path(), "Test", &Progress::default()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"keep");
        let stop = Progress::default();
        stop.cancel();
        assert!(download(tmp.path(), "Other", &stop).is_err());
        assert!(!managed(tmp.path(), "Other").exists());
    }
    #[test]
    #[ignore = "explicit network check using an isolated temporary font library"]
    fn google_font_can_be_loaded_offline_after_import() {
        let temp = tempfile::tempdir().unwrap();
        let name = "Crimson Pro";
        download(temp.path(), name, &Progress::default()).unwrap();
        let path = managed(temp.path(), name);
        let first = fs::metadata(&path).unwrap().modified().unwrap();
        let font = local_font(&path).unwrap();
        use ab_glyph::Font;
        assert!(font.glyph_id('C').0 > 0);
        download(temp.path(), name, &Progress::default()).unwrap();
        assert_eq!(first, fs::metadata(path).unwrap().modified().unwrap());
    }
}
