//! A Windows setup executable followed by a gzip stream of the application
//! files, a small JSON inventory, and a fixed-size footer. Extraction only
//! accepts known product files into a fresh empty directory. SHA-256 detects
//! damaged downloads. Publisher authenticity requires Authenticode signing.
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub const APP: &str = "recordbyme.exe";
pub const REMOVE: &str = "Uninstall.exe";
pub const RECEIPT: &str = "RecordByMe.files.json";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BASE: &str = "RES Producer";
pub const LEGACY_BASE: &str = "Record By Me Native";
// Only a previously installed preview 1 can own these files. Never allow a
// new archive to reintroduce tools retired since then.
pub const PREVIEW_1: &[&str] = &[
    "ffmpeg.exe",
    "ffprobe.exe",
    "FFmpeg-LICENSE.txt",
    "whisper-cli.exe",
    "whisper.dll",
    "ggml-base.dll",
    "ggml-cpu.dll",
    "ggml.dll",
    "SDL2.dll",
    "msvcp140.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "vcomp140.dll",
];
pub const REQUIRED: &[&str] = &[APP, REMOVE, "LICENSE.md", "Third-party notices.txt"];
const MAGIC: &[u8; 8] = b"RBMEXE01";
const FOOTER: u64 = 8 + 8 + 32 + 8;
const MAX_MANIFEST: u64 = 1024 * 1024;
const MAX_TOTAL: u64 = 600 * 1024 * 1024;

#[derive(Debug, Serialize, Deserialize)]
pub struct Inventory {
    pub version: String,
    pub files: Vec<Entry>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub digest: String,
}
fn invalid(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, text.to_owned())
}

fn asset_name(s: &str) -> bool {
    if s.len() > 128
        || s.starts_with('.')
        || s.ends_with('.')
        || !s
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
    {
        return false;
    }
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    !(matches!(stem.as_str(), "NUL" | "PRN" | "CON" | "AUX")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()))
}
pub fn allowed(name: &str) -> bool {
    allowed_for(name, &[])
}
fn allowed_for(name: &str, runtime: &[&str]) -> bool {
    if REQUIRED.contains(&name) || runtime.contains(&name) {
        return true;
    }
    let mut parts = name.split('/');
    match (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) {
        (Some("resources"), Some("wallpapers"), Some(file), None, None) => {
            asset_name(file)
                && [".jpg", ".jpeg", ".png", ".webp", ".mp4"]
                    .iter()
                    .any(|ext| file.ends_with(ext))
        }
        (
            Some("resources"),
            Some("cursors"),
            Some("custom" | "macos" | "tahoe" | "windows11"),
            Some(file),
            None,
        ) => asset_name(file) && file.ends_with(".svg"),
        _ => false,
    }
}
impl Inventory {
    pub fn validate(&self) -> io::Result<u64> {
        self.validate_for(&[])
    }
    fn validate_for(&self, runtime: &[&str]) -> io::Result<u64> {
        if self.version.is_empty() || self.version.len() > 64 || self.files.len() > 4096 {
            return Err(invalid("Invalid product inventory."));
        }
        let mut seen = BTreeSet::new();
        let mut total = 0u64;
        for f in &self.files {
            if !allowed_for(&f.name, runtime)
                || !seen.insert(f.name.to_ascii_lowercase())
                || f.size == 0
                || f.size > MAX_TOTAL - total
                || f.digest.len() != 64
                || !f.digest.bytes().all(|c| c.is_ascii_hexdigit())
            {
                return Err(invalid(&format!("Invalid product entry for {}", f.name)));
            }
            total += f.size;
        }
        if REQUIRED
            .iter()
            .chain(runtime)
            .any(|name| !seen.contains(&name.to_ascii_lowercase()))
        {
            return Err(invalid("The application is incomplete."));
        }
        Ok(total)
    }
    pub fn installed(root: &Path) -> io::Result<Self> {
        let file = File::open(root.join(RECEIPT))?;
        if file.metadata()?.len() > MAX_MANIFEST {
            return Err(invalid("Invalid installation inventory."));
        }
        let listed: Self = serde_json::from_reader(BufReader::new(file.take(MAX_MANIFEST)))?;
        if listed.version == "2.0.0-preview.1" {
            listed.validate_for(PREVIEW_1)?;
        } else {
            listed.validate()?;
        }
        Ok(listed)
    }
}
pub fn checksum(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    Ok(stream(&mut file, &mut io::sink(), |_| Ok(()))?.1)
}
/// Both setup and the installed program provide a noninteractive self-test.
/// Keep diagnostics off the pipes so a verbose child cannot block the wait.
pub fn verify_program(path: &Path, seconds: u64) -> io::Result<()> {
    let mut log = tempfile::tempfile()?;
    let mut child = Command::new(path)
        .current_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)
        .arg("--verify")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.try_clone()?)
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                log.rewind()?;
                let mut data = vec![];
                log.take(8192).read_to_end(&mut data)?;
                return Err(io::Error::other(format!(
                    "Verification failed ({status}). {}",
                    String::from_utf8_lossy(&data).trim()
                )));
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(60)),
            outcome => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(outcome.err().unwrap_or_else(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "Verification timed out.")
                }));
            }
        }
    }
}
fn stream(
    from: &mut impl Read,
    to: &mut impl Write,
    mut progress: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<(u64, String)> {
    let mut sha = Sha256::new();
    let mut count = 0;
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n])?;
        sha.update(&buf[..n]);
        count += n as u64;
        progress(count)?;
    }
    Ok((count, format!("{:x}", sha.finalize())))
}

/// Append to a temporary file. The build publishes it after a full round trip.
pub fn pack(stub: &Path, files: &BTreeMap<String, PathBuf>, out: &mut File) -> io::Result<()> {
    let mut setup = File::open(stub)?;
    let offset = io::copy(&mut setup, out)?;
    let mut zip = GzEncoder::new(BufWriter::new(out), Compression::new(6));
    let mut list = Inventory {
        version: VERSION.to_owned(),
        files: vec![],
    };
    for (name, path) in files {
        if !allowed(name) {
            return Err(invalid(&format!("Unexpected application file {name}")));
        }
        let mut input = File::open(path)?;
        let expected = input.metadata()?.len();
        let (size, digest) = stream(&mut input, &mut zip, |_| Ok(()))?;
        if size != expected {
            return Err(invalid(&format!("File changed while packaging {name}")));
        }
        list.files.push(Entry {
            name: name.clone(),
            size,
            digest,
        });
    }
    list.validate()?;
    let mut out = zip.finish()?;
    let bytes = serde_json::to_vec(&list)?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err(invalid("Product inventory too large."));
    }
    out.write_all(&bytes)?;
    out.write_all(&offset.to_le_bytes())?;
    out.write_all(&(bytes.len() as u64).to_le_bytes())?;
    out.write_all(&Sha256::digest(&bytes))?;
    out.write_all(MAGIC)?;
    out.flush()?;
    out.get_ref().sync_all()
}

fn inventory(input: &mut File) -> io::Result<(Inventory, u64, Vec<u8>)> {
    let length = input.metadata()?.len();
    if length < FOOTER {
        return Err(invalid("Installer is incomplete."));
    }
    input.seek(SeekFrom::End(-(FOOTER as i64)))?;
    let mut footer = [0u8; FOOTER as usize];
    input.read_exact(&mut footer)?;
    let offset = u64::from_le_bytes(footer[..8].try_into().unwrap());
    let size = u64::from_le_bytes(footer[8..16].try_into().unwrap());
    if &footer[48..] != MAGIC
        || !(2..=MAX_MANIFEST).contains(&size)
        || size >= length - FOOTER
        || offset == 0
        || offset >= length - FOOTER - size
    {
        return Err(invalid(
            "This installer is incomplete. Get a fresh copy of RES Producer.",
        ));
    }
    let end = length - FOOTER - size;
    input.seek(SeekFrom::Start(end))?;
    let mut bytes = vec![0; size as usize];
    input.read_exact(&mut bytes)?;
    if Sha256::digest(&bytes)[..] != footer[16..48] {
        return Err(invalid("Damaged product inventory."));
    }
    let listed: Inventory = serde_json::from_slice(&bytes)?;
    if listed.version != VERSION {
        return Err(invalid("The application and installer versions differ."));
    }
    input.seek(SeekFrom::Start(offset))?;
    Ok((listed, end - offset, bytes))
}

pub fn unpack(
    file: &Path,
    empty: &tempfile::TempDir,
    mut on_progress: impl FnMut(f32) -> io::Result<()>,
) -> io::Result<Inventory> {
    let mut input = File::open(file)?;
    let (listed, length, receipt) = inventory(&mut input)?;
    let total = listed.validate()?;
    let root = empty.path();
    if root.read_dir()?.next().is_some() {
        return Err(invalid("Expected an empty staging directory."));
    }
    let mut zip = GzDecoder::new(BufReader::new(input.take(length)));
    let mut done = 0u64;
    for entry in &listed.files {
        let path = root.join(&entry.name);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut out = File::create_new(&path)?;
        let (size, digest) = stream(&mut zip.by_ref().take(entry.size), &mut out, |inc| {
            on_progress((done + inc) as f32 / total as f32)
        })?;
        out.sync_all()?;
        if size != entry.size || digest != entry.digest {
            return Err(invalid(&format!("Could not verify {}.", entry.name)));
        }
        done += size;
    }
    if zip.read(&mut [0; 1])? != 0 {
        return Err(invalid("Unexpected data in application archive."));
    }
    let mut marker = File::create_new(root.join(RECEIPT))?;
    marker.write_all(&receipt)?;
    marker.sync_all()?;
    Ok(listed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_files_in_the_application_tree_are_accepted() {
        for name in [
            "../recordbyme.exe",
            "resources/wallpapers/../../../other.jpg",
            "resources/cursors/custom/con.svg",
            "resources/cursors/custom/card.svg:note",
            "resources/wallpapers/device.jpg.exe",
            "resources/wallpapers/C:\\test.jpg",
            "resources/wallpapers/COM1.jpg",
            "hidden.exe",
            "resources/wallpapers/.jpg",
            "resources/cursors/custom/a/b.svg",
        ] {
            assert!(!allowed(name), "{name}");
        }
        assert!(allowed("resources/cursors/windows11/arrow__12-3.svg"));
        assert!(allowed("resources/wallpapers/blue-1.jpeg"));
    }
    #[test]
    fn legacy_receipts_are_accepted_only_for_previous_installs() {
        let root = tempfile::tempdir().unwrap();
        let mut old = Inventory {
            version: "2.0.0-preview.1".into(),
            files: REQUIRED
                .iter()
                .chain(PREVIEW_1)
                .map(|s| Entry {
                    name: (*s).to_string(),
                    size: 1,
                    digest: "0".repeat(64),
                })
                .collect(),
        };
        let save = |inv: &Inventory| {
            fs::write(root.path().join(RECEIPT), serde_json::to_vec(inv).unwrap()).unwrap()
        };
        save(&old);
        assert!(Inventory::installed(root.path()).is_ok());
        assert!(old.validate().is_err());
        old.version = VERSION.to_string();
        save(&old);
        assert!(Inventory::installed(root.path()).is_err());
        for name in PREVIEW_1 {
            assert!(!allowed(name), "{name}")
        }
    }
    #[test]
    fn archive_round_trip_cancellation_and_tampering() {
        let stub = tempfile::NamedTempFile::new().unwrap();
        fs::write(stub.path(), b"mock executable").unwrap();
        let files = REQUIRED
            .iter()
            .map(|&name| (name.to_owned(), stub.path().to_owned()))
            .collect();
        let mut installer = tempfile::NamedTempFile::new().unwrap();
        pack(stub.path(), &files, installer.as_file_mut()).unwrap();
        let work = tempfile::tempdir().unwrap();
        let list = unpack(installer.path(), &work, |_| Ok(())).unwrap();
        assert_eq!(list.files.len(), files.len());
        assert!(Inventory::installed(work.path()).is_ok());
        assert!(unpack(installer.path(), &work, |_| Ok(())).is_err());
        let cancelled = tempfile::tempdir().unwrap();
        assert!(
            unpack(installer.path(), &cancelled, |_| Err(
                io::ErrorKind::Interrupted.into()
            ))
            .is_err()
        );
        assert!(!cancelled.path().join(RECEIPT).exists());
        let mut data = fs::read(installer.path()).unwrap();
        data[26] ^= 0xff;
        fs::write(installer.path(), &data).unwrap();
        assert!(unpack(installer.path(), &tempfile::tempdir().unwrap(), |_| Ok(())).is_err());
        data.pop();
        fs::write(installer.path(), &data).unwrap();
        assert!(unpack(installer.path(), &tempfile::tempdir().unwrap(), |_| Ok(())).is_err());
    }
}
