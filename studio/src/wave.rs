//! Incremental stereo WAV output for microphone takes and quick-recording
//! sidecars. Reserve a ds64 chunk so a long session can become RF64 in place.
use std::{
    fs::File,
    io::{self, Seek, SeekFrom, Write},
    path::Path,
};
use tempfile::NamedTempFile;

pub struct Writer {
    file: NamedTempFile,
    data: u64,
    bits: u16,
}
fn header(out: &mut impl Write, bytes: u64, bits: u16) -> io::Result<()> {
    let frame_bytes = 2 * (bits / 8);
    let total = bytes + 72;
    let large = total > u32::MAX as u64;
    let length = |n: u64| if large { u32::MAX } else { n as u32 };
    out.write_all(if large { b"RF64" } else { b"RIFF" })?;
    out.write_all(&length(total).to_le_bytes())?;
    out.write_all(b"WAVE")?;
    out.write_all(if large { b"ds64" } else { b"JUNK" })?;
    out.write_all(&28u32.to_le_bytes())?;
    for n in [total, bytes, bytes / u64::from(frame_bytes)] {
        out.write_all(&n.to_le_bytes())?
    }
    out.write_all(&0u32.to_le_bytes())?;
    out.write_all(b"fmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&48_000u32.to_le_bytes())?;
    out.write_all(&(48_000 * u32::from(frame_bytes)).to_le_bytes())?;
    out.write_all(&frame_bytes.to_le_bytes())?;
    out.write_all(&bits.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&length(bytes).to_le_bytes())
}
impl Writer {
    pub fn new(directory: &Path) -> io::Result<Self> {
        let file = tempfile::Builder::new()
            .prefix(".voice-")
            .suffix(".wav")
            .tempfile_in(directory)?;
        Self::start(file)
    }
    pub fn start(file: NamedTempFile) -> io::Result<Self> {
        Self::pcm(file, 16)
    }
    pub fn joined(directory: &Path) -> io::Result<Self> {
        let file = tempfile::Builder::new()
            .prefix("Joined-")
            .suffix(".wav")
            .tempfile_in(directory)?;
        Self::pcm(file, 24)
    }
    fn pcm(mut file: NamedTempFile, bits: u16) -> io::Result<Self> {
        header(&mut file, 0, bits)?;
        Ok(Self {
            file,
            data: 0,
            bits,
        })
    }
    pub fn frames(&self) -> u64 {
        self.data / u64::from(self.bits / 4)
    }
    pub fn append(&mut self, pcm: &[u8]) -> io::Result<()> {
        if !pcm.len().is_multiple_of(usize::from(self.bits / 4)) {
            return Err(io::Error::other("Incomplete PCM frame."));
        }
        self.file.write_all(pcm)?;
        self.data += pcm.len() as u64;
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<NamedTempFile<File>> {
        self.file.as_file().set_len(80 + self.data)?;
        self.file.seek(SeekFrom::Start(0))?;
        header(&mut self.file, self.data, self.bits)?;
        self.file.as_file().sync_all()?;
        Ok(self.file)
    }
}

/// Copy only complete stereo samples. The original placeholder header is
/// deliberately left untouched even if the disk fills up or the user cancels.
pub fn recover(
    mut source: File,
    dir: &Path,
    frames: u64,
    check: impl Fn() -> Result<(), String>,
) -> Result<NamedTempFile, String> {
    use io::Read;
    let mut expected = Vec::new();
    header(&mut expected, 0, 16).map_err(|e| e.to_string())?;
    let mut bytes = [0; 80];
    source.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    if bytes[48..76] != expected[48..76] || &bytes[8..12] != b"WAVE" {
        return Err("Unsupported audio track.".into());
    }
    let available = source
        .metadata()
        .map_err(|e| e.to_string())?
        .len()
        .saturating_sub(80)
        / 4;
    // Allow 100 ms for codec padding. Longer gaps should use the embedded mix.
    if available == 0 || available + 4800 < frames {
        return Err("Incomplete audio track.".into());
    }
    let mut remaining = available.min(frames) * 4;
    let mut output = Writer::new(dir).map_err(|e| e.to_string())?;
    let mut buffer = vec![0; 256 * 1024];
    while remaining > 0 {
        check()?;
        let count = remaining.min(buffer.len() as u64) as usize;
        source
            .read_exact(&mut buffer[..count])
            .and_then(|_| output.append(&buffer[..count]))
            .map_err(|e| e.to_string())?;
        remaining -= count as u64;
    }
    output.finish().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joined_pcm_keeps_24_bit_precision_in_riff_and_rf64() {
        let dir = tempfile::tempdir().unwrap();
        let mut writer = Writer::joined(dir.path()).unwrap();
        assert!(writer.append(&[0; 4]).is_err());
        writer.append(&[0; 18]).unwrap();
        assert_eq!(writer.frames(), 3);
        let file = writer.finish().unwrap();
        let data = std::fs::read(file.path()).unwrap();
        assert_eq!(data.len(), 98);
        assert_eq!(&data[64..68], &288_000u32.to_le_bytes());
        assert_eq!(&data[68..72], &[6, 0, 24, 0]);
        let mut bytes = vec![];
        header(&mut bytes, 6_000_000_000, 24).unwrap();
        assert_eq!(&bytes[36..44], &1_000_000_000u64.to_le_bytes());
    }
    #[test]
    fn large_file_header_is_rf64_and_reports_stereo_sample_count() {
        let mut bytes = vec![];
        header(&mut bytes, 1 << 33, 16).unwrap();
        assert_eq!(bytes.len(), 80);
        assert_eq!(&bytes[..4], b"RF64");
        assert_eq!(&bytes[12..16], b"ds64");
        assert_eq!(
            u64::from_le_bytes(bytes[36..44].try_into().unwrap()),
            1 << 31
        );
        assert_eq!(&bytes[76..80], &[255; 4]);
    }
}
