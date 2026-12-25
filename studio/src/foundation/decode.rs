//! A single selected track on a local file. The calling worker owns the
//! reader, its codec, and its COM apartment for the duration of playback.
use super::{Reader, encode::media_type};
use std::path::Path;
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::StructuredStorage::PROPVARIANT},
    core::{Error, GUID, Result},
};

pub struct Track {
    pub format: IMFMediaType,
    index: u32,
    reader: Reader,
    ended: bool,
}
impl Track {
    fn select(path: &Path, kind: GUID, number: usize) -> Result<Self> {
        Self::from_reader(Reader::file(path)?, kind, number)
    }
    fn from_reader(reader: Reader, kind: GUID, number: usize) -> Result<Self> {
        let mut found = 0;
        // SAFETY: enumerate native streams of this local reader, then disable
        // the unused streams so they cannot accumulate decoded samples.
        unsafe {
            for index in 0..256 {
                let format = reader.source.GetNativeMediaType(index, 0)?;
                if format.GetGUID(&MF_MT_MAJOR_TYPE)? != kind {
                    continue;
                }
                if found == number {
                    reader
                        .source
                        .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
                    reader.source.SetStreamSelection(index, true)?;
                    return Ok(Self {
                        format,
                        index,
                        reader,
                        ended: false,
                    });
                }
                found += 1;
            }
        }
        Err(Error::from(MF_E_INVALIDSTREAMNUMBER))
    }

    pub fn compressed_video(path: &Path) -> Result<Self> {
        Self::select(path, MFMediaType_Video, 0)
    }

    /// Earliest presentation timestamp of the primary transport streams.
    /// Both tracks must use this clock, even when opened on separate workers.
    pub fn transport_origin_ms(path: &Path) -> Option<f64> {
        [MFMediaType_Video, MFMediaType_Audio]
            .into_iter()
            .filter_map(|kind| {
                Self::select(path, kind, 0)
                    .ok()?
                    .read()
                    .ok()?
                    .map(|(pts, _)| pts)
            })
            .min()
            .map(|t: i64| t as f64 / 10_000.)
    }

    pub fn video(path: &Path) -> Result<Self> {
        Self::compressed_video(path)?.decode_video()
    }
    pub fn accelerated(path: &Path) -> Result<Self> {
        Self::from_reader(Reader::open(path, true)?, MFMediaType_Video, 0)?.decode_video()
    }
    fn decode_video(mut self) -> Result<Self> {
        self.request(&[
            MFVideoFormat_NV12,
            MFVideoFormat_P010,
            MFVideoFormat_YUY2,
            MFVideoFormat_I420,
            MFVideoFormat_RGB32,
        ])?;
        Ok(self)
    }
    pub fn compressed_audio(path: &Path, number: usize) -> Result<Self> {
        Self::select(path, MFMediaType_Audio, number)
    }
    pub fn audio(path: &Path, number: usize) -> Result<Self> {
        Self::compressed_audio(path, number)?.decode_audio()
    }
    pub fn decode_audio(mut self) -> Result<Self> {
        self.request(&[MFAudioFormat_Float, MFAudioFormat_PCM])?;
        Ok(self)
    }
    fn request(&mut self, formats: &[GUID]) -> Result<()> {
        let mut last = Error::from(MF_E_INVALIDMEDIATYPE);
        for format in formats {
            let ty = media_type(&unsafe { self.format.GetGUID(&MF_MT_MAJOR_TYPE)? }, format)?;
            // SAFETY: let the decoder negotiate its actual dimensions,
            // channels and stride, then read back the negotiated type.
            unsafe {
                match self
                    .reader
                    .source
                    .SetCurrentMediaType(self.index, None, &ty)
                {
                    Ok(()) => {
                        self.format = self.reader.source.GetCurrentMediaType(self.index)?;
                        return Ok(());
                    }
                    Err(e) => last = e,
                }
            }
        }
        Err(last)
    }
    pub fn seek(&mut self, ms: f64) -> Result<()> {
        self.ended = false;
        let time = PROPVARIANT::from((ms.max(0.) * 10_000.).round() as i64);
        // GUID_NULL selects the presentation clock in 100 ns ticks.
        unsafe {
            self.reader
                .source
                .SetCurrentPosition(&GUID::zeroed(), &time)
        }
    }
    pub fn read(&mut self) -> Result<Option<(i64, IMFSample)>> {
        if self.ended {
            return Ok(None);
        }
        for _ in 0..512 {
            let (mut flags, mut pts, mut sample) = (0, 0, None);
            // SAFETY: the synchronous source reader writes into initialized
            // stack slots. COM keeps each returned buffer alive independently.
            unsafe {
                self.reader.source.ReadSample(
                    self.index,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut pts),
                    Some(&mut sample),
                )?;
                if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                    return Err(Error::from(MF_E_INVALID_FILE_FORMAT));
                }
                if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                    self.format = self.reader.source.GetCurrentMediaType(self.index)?;
                }
                self.ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
                if let Some(value) = sample {
                    return Ok(Some((pts, value)));
                }
                if self.ended {
                    return Ok(None);
                }
            }
        }
        Err(Error::from(MF_E_INVALID_FILE_FORMAT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Direct3D video decoder and 1.5 second fixtures"]
    fn hardware_decode() {
        use windows::core::Interface;
        let dir = std::path::PathBuf::from(std::env::var_os("RBM_FORMAT_FIXTURES").unwrap());
        let mut h264_surfaces = 0;
        for name in [
            "mpeg.mp4",
            "hevc.mp4",
            "phone.mov",
            "vp.webm",
            "vp9-10.webm",
            "av1.mp4",
            "av1.webm",
            "windows.wmv",
            "dv.avi",
            "transport.ts",
            "frag.mp4",
        ] {
            let mut rgba = vec![];
            let mut converter = super::super::pixels::Converter::default();
            let mut surfaces = 0;
            let mut n = 0;
            let result = (|| -> std::result::Result<(), String> {
                let mut track = Track::accelerated(&dir.join(name)).map_err(|e| e.to_string())?;
                while let Some((_, s)) = track.read().map_err(|e| e.to_string())? {
                    let is_device = unsafe {
                        s.GetBufferByIndex(0)
                            .and_then(|b| b.cast::<IMFDXGIBuffer>())
                            .is_ok()
                    };
                    surfaces += usize::from(is_device);
                    converter.rgba(&track.format, &s, None, &mut rgba)?;
                    if !rgba
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .any(|[r, _, b, _]| r.abs_diff(*b) > 50)
                    {
                        return Err("Blank video".into());
                    }
                    n += 1;
                }
                Ok(())
            })();
            eprintln!("{name} {surfaces} DXGI surfaces, {n} decoded {result:?}");
            if result.is_ok() {
                assert_eq!(n, 36, "{name} ended early");
            }
            if name == "mpeg.mp4" {
                h264_surfaces = surfaces;
            }
        }
        assert_eq!(h264_surfaces, 36);
    }
    #[test]
    #[ignore = "examines compressed samples in the local format fixtures"]
    fn compressed_codecs() {
        let path = std::path::PathBuf::from(std::env::var_os("RBM_FORMAT_FIXTURES").unwrap());
        for e in std::fs::read_dir(path).unwrap().flatten() {
            let p = e.path();
            let result = (|| -> Result<_> {
                let mut track = Track::compressed_video(&p)?;
                let fmt = unsafe { track.format.GetGUID(&MF_MT_SUBTYPE)? }.data1;
                let fmt = String::from_utf8_lossy(&fmt.to_le_bytes()).to_string();
                let n = unsafe { track.format.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) }
                    .unwrap_or(0)
                    .min(128 * 1024);
                let mut head = vec![0; n as usize];
                if n > 0 {
                    unsafe {
                        track
                            .format
                            .GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut head, None)?;
                    }
                }
                let mut info = format!("{fmt} hdr {n} {:02x?}", &head[..head.len().min(10)]);
                for i in 0..6 {
                    let Some((time, s)) = track.read()? else {
                        break;
                    };
                    if i == 0 {
                        let bytes = super::super::bytes(&s)?;
                        info.push_str(&format!(
                            " first {} {:02x?}",
                            bytes.len(),
                            &bytes[..bytes.len().min(12)]
                        ));
                    }
                    info.push_str(&format!(" {}", time / 10000));
                }
                Ok(info)
            })();
            eprintln!(
                "{} {}",
                e.file_name().to_string_lossy(),
                result.unwrap_or_else(|e| format!("{:08X}", e.code().0))
            );
        }
    }
    #[test]
    #[ignore = "reads synthetic format fixtures, reporting installed Windows codecs"]
    fn windows_codecs() {
        let path = std::path::PathBuf::from(std::env::var_os("RBM_FORMAT_FIXTURES").unwrap());
        for e in std::fs::read_dir(path).unwrap().flatten() {
            let p = e.path();
            let mut log = String::new();
            for video in [true, false] {
                let result = (|| -> Result<_> {
                    let mut track = if video {
                        Track::video(&p)?
                    } else {
                        Track::audio(&p, 0)?
                    };
                    let mut n = 0;
                    let mut len = 0;
                    let mut first = None;
                    let mut last = 0;
                    while let Some((time, s)) = track.read()? {
                        first.get_or_insert(time / 10_000);
                        if n == 0 && video {
                            use windows::core::Interface;
                            unsafe {
                                let size = track.format.GetUINT64(&MF_MT_FRAME_SIZE)?;
                                let stride =
                                    track.format.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0);
                                let buf = s.GetBufferByIndex(0)?;
                                let c = buf
                                    .cast::<IMF2DBuffer>()
                                    .and_then(|b| b.GetContiguousLength())
                                    .unwrap_or(0);
                                eprintln!(
                                    "{} x {} stride {stride} contiguous {c} actual {} max {}",
                                    size >> 32,
                                    size as u32,
                                    buf.GetCurrentLength()?,
                                    buf.GetMaxLength()?
                                );
                            }
                        }
                        last = time / 10_000;
                        len += unsafe { s.GetTotalLength()? } as u64;
                        n += 1;
                        if n > 500 {
                            break;
                        }
                    }
                    let ty = &track.format;
                    let fmt = unsafe { ty.GetGUID(&MF_MT_SUBTYPE) }?.data1;
                    let kind = if video {
                        String::from_utf8_lossy(&fmt.to_le_bytes()).to_string()
                    } else {
                        format!(
                            "{fmt}x{}x{}",
                            unsafe { ty.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? },
                            unsafe { ty.GetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE)? }
                        )
                    };
                    Ok(format!(
                        "{kind} {n} {len}B {}..{last}",
                        first.unwrap_or_default()
                    ))
                })();
                log.push_str(&format!(
                    " | {}",
                    result.unwrap_or_else(|e| format!("{:08X}", e.code().0))
                ));
            }
            eprintln!("{}{log}", e.file_name().to_string_lossy());
        }
    }
}
