//! Stage each take in its own folder on the destination volume. A process
//! exit releases the lock even if no Rust destructors get to run. Recovery
//! never follows a path read from disk and never removes a user's footage.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};

const PREFIX: &str = ".recordbyme-take-";
const LOCK: &str = "recording.lock";
const DONE: &str = "restored";
pub const SCREEN: &str = "screen.mp4";
pub const CAMERA: &str = "camera.mp4";
pub const SOUND: [&str; 2] = ["system.wav", "mic.wav"];
pub const CURSOR: &str = "cursor.jsonl";

fn regular(path: &Path, directory: bool) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| {
        m.file_attributes() & 0x400 == 0 && if directory { m.is_dir() } else { m.is_file() }
    })
}

pub struct Take {
    pub dir: PathBuf,
    lock: Option<File>,
    pub audio: [bool; 2],
    pub camera: bool,
    recording: bool,
}

impl Take {
    pub fn begin(root: &Path, audio: [bool; 2], camera: bool) -> io::Result<Self> {
        let stamp = crate::recording::file_name();
        let stamp = stamp.trim_start_matches("Studio-").trim_end_matches(".mp4");
        let folder = Builder::new()
            .prefix(&format!("{PREFIX}{stamp}-"))
            .rand_bytes(12)
            .tempdir_in(root)?;
        let mut lock = OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(folder.path().join(LOCK))?;
        lock.write_all(b"RBM1")?;
        lock.write_all(&[audio[0] as u8, audio[1] as u8, camera as u8])?;
        lock.sync_all()?;
        Ok(Self {
            dir: folder.keep(),
            lock: Some(lock),
            audio,
            camera,
            recording: true,
        })
    }

    /// A take creates each named file once. A duplicate must fail without truncating it.
    pub fn file(&self, name: &str) -> io::Result<NamedTempFile> {
        Builder::new()
            .prefix(name)
            .rand_bytes(0)
            .tempfile_in(&self.dir)
    }

    fn stamp(dir: &Path) -> Option<&str> {
        let (stamp, id) = dir
            .file_name()?
            .to_str()?
            .strip_prefix(PREFIX)?
            .rsplit_once('-')?;
        if id.len() != 12 || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return None;
        }
        (stamp.len() == 21
            && stamp.bytes().enumerate().all(|(i, c)| {
                if matches!(i, 4 | 7 | 10 | 17) {
                    c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            }))
        .then_some(stamp)
    }
    pub fn library(root: &Path) -> Vec<(PathBuf, String)> {
        recordbyme::recordings::library_roots(root)
            .flat_map(|dir| Self::discover(&dir))
            .filter_map(|dir| {
                let t = Self::stamp(&dir)?;
                let bytes = dir.join(SCREEN).metadata().ok()?.len();
                let detail = format!(
                    "{}  {}:{}:{}  ·  {:.1} MB",
                    &t[..10],
                    &t[11..13],
                    &t[13..15],
                    &t[15..17],
                    bytes as f64 / 1_000_000.
                );
                Some((dir, detail))
            })
            .collect()
    }
    pub fn discover(root: &Path) -> Vec<PathBuf> {
        let mut entries: Vec<_> = fs::read_dir(root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(PREFIX))
            .filter_map(|e| {
                Self::open(root, &e.path())
                    .ok()
                    .map(|t| (e.metadata().and_then(|m| m.modified()).ok(), t.dir.clone()))
            })
            .collect();
        entries.sort_unstable_by(|a, b| b.cmp(a));
        entries.into_iter().map(|(_, p)| p).collect()
    }

    pub fn open(root: &Path, dir: &Path) -> io::Result<Self> {
        let invalid = || io::Error::other("This interrupted recording is no longer available.");
        if dir.parent() != Some(root)
            || Self::stamp(dir).is_none()
            || !regular(dir, true)
            || !regular(&dir.join(LOCK), false)
            || dir.join(DONE).try_exists()?
        {
            return Err(invalid());
        }
        let mut lock = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(dir.join(LOCK))?;
        let mut tag = [0u8; 7];
        lock.read_exact(&mut tag)?;
        if lock.metadata()?.len() != 7
            || &tag[..4] != b"RBM1"
            || tag[4..].iter().any(|&b| b > 1)
            || !regular(&dir.join(SCREEN), false)
            || dir.join(SCREEN).metadata()?.len() == 0
        {
            return Err(invalid());
        }
        Ok(Self {
            dir: dir.into(),
            lock: Some(lock),
            audio: [tag[4] == 1, tag[5] == 1],
            camera: tag[6] == 1,
            recording: false,
        })
    }

    /// Keep the handle alive while decoding to exclude concurrent writers.
    pub fn read(&self, name: &str) -> io::Result<File> {
        let path = self.dir.join(name);
        if !regular(&path, false) {
            return Err(io::Error::other("A recording file is missing."));
        }
        OpenOptions::new().read(true).share_mode(1).open(path)
    }
    pub fn mark_restored(&self) -> io::Result<()> {
        File::create_new(self.dir.join(DONE))?.sync_all()
    }
}

impl Drop for Take {
    fn drop(&mut self) {
        if self.recording && matches!(self.dir.join(SCREEN).try_exists(), Ok(false)) {
            drop(self.lock.take());
            let _ = fs::remove_file(self.dir.join(LOCK));
            // A failed sidecar might still be here. Remove only empty folders.
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_unlocked_takes_in_the_selected_directory_are_offered() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let take = Take::begin(root.path(), [true, false], true).unwrap();
        let p = take.dir.clone();
        assert_eq!(take.file(SCREEN).unwrap().path(), p.join(SCREEN));
        fs::write(p.join(SCREEN), b"fragment").unwrap();
        assert!(Take::discover(root.path()).is_empty());
        drop(take);
        assert!(Take::open(other.path(), &p).is_err());
        assert_eq!(Take::discover(root.path()), vec![p.clone()]);
        assert!(Take::library(root.path())[0].1.contains("MB"));
        let recovered = Take::open(root.path(), &p).unwrap();
        assert!(Take::discover(root.path()).is_empty());
        recovered.mark_restored().unwrap();
        drop(recovered);
        assert!(Take::discover(root.path()).is_empty());
        assert_eq!(fs::read(p.join(SCREEN)).unwrap(), b"fragment");
    }
    #[test]
    fn never_clears_unrelated_files_or_treats_invalid_locks_as_recordings() {
        let root = tempfile::tempdir().unwrap();
        let take = Take::begin(root.path(), [false; 2], false).unwrap();
        let p = take.dir.clone();
        fs::write(p.join("mine"), b"data").unwrap();
        drop(take);
        assert_eq!(fs::read(p.join("mine")).unwrap(), b"data");
        fs::write(p.join(LOCK), b"RBM1\x00\x02\x01").unwrap();
        fs::write(p.join(SCREEN), b"fragment").unwrap();
        assert!(Take::discover(root.path()).is_empty());
    }
}
