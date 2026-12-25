//! Only the optional model is downloaded. No recording, audio samples,
//! transcript or project metadata leave this machine.
use super::{
    Result,
    job::{Job, Progress},
    media,
    mix::Mixer,
    speech, subtitles,
    workspace::{Finished, Workspace},
};
use crate::library;
use std::path::{Path, PathBuf};

// Published by the model maintainer at
// https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-small.bin
const SMALL_SHA256: &str = "1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b";

fn download(directory: &Path, progress: &Progress) -> Result<PathBuf> {
    let path = directory.join("ggml-small.bin");
    std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    ensure_real(directory)?;
    if path.try_exists().map_err(|e| e.to_string())? {
        check_download(&path, progress)?;
        return Ok(path);
    }
    recordbyme::http::verified(
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        &path,
        SMALL_SHA256,
        512_000_000,
        |size| {
            progress.update(
                "Downloading Whisper Small",
                (size as f32 / 488_000_000.).min(0.99),
            )
        },
    )?;
    Ok(path)
}
pub fn managed() -> Option<PathBuf> {
    library::local().map(|p| p.join("whisper/ggml-small.bin"))
}
fn ensure_real(path: &Path) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
    let meta = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err("The download location is a shortcut or junction.".into());
    }
    Ok(())
}
fn check_download(path: &Path, progress: &Progress) -> Result<()> {
    progress.update("Checking downloaded model", 0.1)?;
    ensure_real(path.parent().ok_or("Missing cache folder.")?)?;
    ensure_real(path)?;
    if !path.is_file()
        || recordbyme::bundle::checksum(path).map_err(|e| e.to_string())? != SMALL_SHA256
    {
        return Err("The file at the download location has changed and will be left alone.".into());
    }
    progress.check()
}
fn remove_download(directory: &Path, progress: &Progress) -> Result<PathBuf> {
    // Derive the filename here instead of accepting an imported model path.
    let path = directory.join("ggml-small.bin");
    check_download(&path, progress)?;
    std::fs::remove_file(&path).map_err(|e| e.to_string())?;
    Ok(path)
}
pub fn model(selected: Option<&Path>) -> Option<PathBuf> {
    selected
        .map(Path::to_owned)
        .into_iter()
        .chain(managed())
        .chain(library::legacy().map(|p| p.join("whisper/ggml-small.bin")))
        .find(|p| {
            media::local_path(&p.to_string_lossy(), Path::new("")).is_ok()
                && media::extension_is(p, &["bin"])
                && p.is_file()
        })
}
impl Workspace {
    pub fn remove_model(&mut self) -> Result<()> {
        let root = library::local()
            .ok_or("Local app storage unavailable.")?
            .join("whisper");
        self.busy = Some(Job::start("Checking downloaded model", move |p| {
            remove_download(&root, p).map(Finished::ModelRemoved)
        }));
        Ok(())
    }
    pub fn download_model(&mut self) -> Result<()> {
        let root = library::local()
            .ok_or("Local app storage unavailable.")?
            .join("whisper");
        self.busy = Some(Job::start(
            "Connecting to the model host",
            move |progress| download(&root, progress).map(Finished::Model),
        ));
        Ok(())
    }
    pub fn transcribe(&mut self) -> Result<()> {
        let model = model(self.settings.model.as_deref())
            .ok_or("Choose or download a Whisper speech model first.")?;
        let session = self.session.as_ref().ok_or("Open a recording first.")?;
        let edit = session.history.current.clone();
        let source = session.doc.source.clone();
        let map = session.map.clone();
        let language = edit.auto_caption_settings.language.clone();
        if language.is_empty()
            || language.len() > 24
            || !language
                .chars()
                .all(|c| c.is_ascii_alphabetic() || c == '-')
        {
            return Err("Choose a valid transcription language.".into());
        }
        self.busy = Some(Job::start("Preparing speech", move |p| {
            let mix = Mixer::new(&source, &edit, 0.)?;
            if !mix.has_audio() {
                return Err("There is no audible track to transcribe.".into());
            }
            let cues = speech::transcribe(mix, &model, &language, map.duration, p)?;
            p.update("Timing captions", 0.95)?;
            let cues = subtitles::align(cues, &map);
            if cues.is_empty() {
                return Err("No speech was detected in this recording.".into());
            }
            Ok(Finished::Captions(cues))
        }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managed_speech_cache_never_overwrites_or_removes_an_unrecognized_model() {
        let work = tempfile::tempdir().unwrap();
        let file = work.path().join("ggml-small.bin");
        let other = work.path().join("other.bin");
        std::fs::write(&file, b"other model").unwrap();
        std::fs::write(&other, b"chosen model").unwrap();
        let p = Progress::default();
        assert!(download(work.path(), &p).is_err());
        assert!(remove_download(work.path(), &p).is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"other model");
        assert_eq!(model(Some(&other)).as_ref(), Some(&other));
        assert_eq!(model(None), None);
        assert!(other.exists());
    }
    #[test]
    #[ignore = "downloads a verified Whisper Small model into a temporary directory, transcribes silence locally, and removes only the test download"]
    fn downloaded_model_loads_in_rust() {
        let work = tempfile::tempdir().unwrap();
        let dir = work.path();
        let p = Progress::default();
        let path = download(dir, &p).unwrap();
        assert_eq!(model(Some(&path)).as_ref(), Some(&path));
        let cues = speech::tests::local_test(&path, &[0.; 32_000], "en", &p).unwrap();
        assert!(cues.is_empty());
        let cancelled = Progress::default();
        cancelled.cancel();
        assert!(remove_download(dir, &cancelled).is_err() && path.exists());
        assert_eq!(remove_download(dir, &p).unwrap(), path);
        assert!(!path.exists());
    }
}
