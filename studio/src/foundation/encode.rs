//! H.264 / AAC transforms. Enumerate installed encoders through Windows,
//! identifying GPU vendors independently of the localized adapter name.
use super::{Runtime, attribute as text};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Com::CoTaskMemFree},
    core::{GUID, Result},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Codec {
    Nvidia,
    Intel,
    Amd,
    #[default]
    Cpu,
}

impl Codec {
    pub fn name(self) -> &'static str {
        match self {
            Self::Nvidia => "NVENC",
            Self::Intel => "Quick Sync",
            Self::Amd => "AMD AMF",
            Self::Cpu => "Software H.264",
        }
    }
}

fn enumerate(
    category: GUID,
    flags: MFT_ENUM_FLAG,
    major: GUID,
    output: GUID,
) -> Result<Vec<IMFActivate>> {
    let info = MFT_REGISTER_TYPE_INFO {
        guidMajorType: major,
        guidSubtype: output,
    };
    let mut ptr = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: MFTEnumEx returns count owned interface references in a
    // CoTaskMemAlloc array. Move each reference exactly once before freeing it.
    unsafe {
        MFTEnumEx(category, flags, None, Some(&info), &mut ptr, &mut count)?;
        if ptr.is_null() {
            return Ok(vec![]);
        }
        let slice = std::slice::from_raw_parts_mut(ptr, count as usize);
        let list = slice.iter_mut().filter_map(Option::take).collect();
        CoTaskMemFree(Some(ptr.cast()));
        Ok(list)
    }
}
fn candidates(hardware: bool) -> Result<Vec<(Codec, IMFActivate)>> {
    let flags = if hardware {
        MFT_ENUM_FLAG_HARDWARE
    } else {
        MFT_ENUM_FLAG_SYNCMFT
    };
    let items = enumerate(
        MFT_CATEGORY_VIDEO_ENCODER,
        flags,
        MFMediaType_Video,
        MFVideoFormat_H264,
    )?;
    let mut out = vec![];
    for a in items {
        let name = text(&a, &MFT_FRIENDLY_NAME_Attribute);
        let vendor = text(&a, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute);
        #[cfg(test)]
        eprintln!("H.264 encoder {name} {vendor}");
        let desc = format!("{vendor} {name}").to_uppercase();
        let codec = if !hardware {
            Codec::Cpu
        } else if desc.contains("NVIDIA") || desc.contains("10DE") {
            Codec::Nvidia
        } else if desc.contains("INTEL") || desc.contains("8086") {
            Codec::Intel
        } else if desc.contains("AMD") || desc.contains("1002") {
            Codec::Amd
        } else {
            continue;
        };
        out.push((codec, a));
    }
    Ok(out)
}

use super::Transform;
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        System::Variant::VARIANT,
    },
    core::{Error, Interface},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quality {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
}

impl Quality {
    pub const PRESETS: [Self; 4] = [
        Self::new(1280, 720, 30, 3000),
        Self::new(1280, 720, 60, 4500),
        Self::new(1920, 1080, 30, 5000),
        Self::new(1920, 1080, 60, 6000),
    ];

    pub const fn new(width: u32, height: u32, fps: u32, kbps: u32) -> Self {
        Self {
            width,
            height,
            fps,
            kbps,
        }
    }

    pub(crate) fn validate(self) -> Result<()> {
        if self.width == 0
            || self.height == 0
            || self.width > 16384
            || self.height > 16384
            || self.width as u64 * self.height as u64 > super::pixels::MAX_PIXELS
            || self.width % 2 + self.height % 2 != 0
            || !(1..=240).contains(&self.fps)
            || !(1..=500000).contains(&self.kbps)
        {
            return Err(Error::new(E_INVALIDARG, "Invalid video format."));
        }
        Ok(())
    }

    pub fn label(self) -> String {
        format!("{}p  ·  {} fps", self.height, self.fps)
    }
}

pub fn pair(a: u32, b: u32) -> u64 {
    (u64::from(a) << 32) | u64::from(b)
}

pub fn media_type(major: &GUID, format: &GUID) -> Result<IMFMediaType> {
    // SAFETY: caller supplies the major type and subtype GUIDs.
    unsafe {
        let ty = MFCreateMediaType()?;
        ty.SetGUID(&MF_MT_MAJOR_TYPE, major)?;
        ty.SetGUID(&MF_MT_SUBTYPE, format)?;
        Ok(ty)
    }
}
fn config(ty: &IMFMediaType, attrs: &[(GUID, u32)]) -> Result<()> {
    for (key, value) in attrs {
        unsafe { ty.SetUINT32(key, *value)? }
    }
    Ok(())
}
fn video_type(q: Quality, output: bool) -> Result<IMFMediaType> {
    let fmt = if output {
        MFVideoFormat_H264
    } else {
        MFVideoFormat_NV12
    };
    let ty = media_type(&MFMediaType_Video, &fmt)?;
    // SAFETY: packed size and rate have unsigned high/low 32-bit components.
    unsafe {
        ty.SetUINT64(&MF_MT_FRAME_SIZE, pair(q.width, q.height))?;
        ty.SetUINT64(&MF_MT_FRAME_RATE, pair(q.fps, 1))?;
        ty.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    }
    config(
        &ty,
        &[
            (MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32),
            (MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32),
            (MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32),
            (MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32),
            (MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32),
        ],
    )?;
    if output {
        config(
            &ty,
            &[
                (MF_MT_AVG_BITRATE, q.kbps * 1000),
                (MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32),
                (MF_MT_MAX_KEYFRAME_SPACING, q.fps * 2),
            ],
        )?;
    } else {
        config(
            &ty,
            &[
                (MF_MT_DEFAULT_STRIDE, q.width),
                (MF_MT_ALL_SAMPLES_INDEPENDENT, 1),
                (MF_MT_FIXED_SIZE_SAMPLES, 1),
                (MF_MT_SAMPLE_SIZE, q.width * q.height * 3 / 2),
            ],
        )?;
    }
    Ok(ty)
}

fn set(api: &ICodecAPI, key: &GUID, value: impl Into<VARIANT>) {
    // Some display drivers expose fewer optional controls. Mandatory codec,
    // resolution, pixel format and bitrate are negotiated on the media types.
    let value = value.into();
    let _ = unsafe { api.SetValue(key, &value) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Live,
    Fast,
    Balanced,
    Quality,
}
pub fn h264(codec: Codec, q: Quality, preset: Preset) -> Result<Transform> {
    q.validate()?;
    let runtime = Runtime::start()?;
    let activation = candidates(codec != Codec::Cpu)?
        .into_iter()
        .find(|(id, _)| *id == codec)
        .ok_or_else(|| Error::new(E_FAIL, format!("{} is unavailable.", codec.name())))?
        .1;
    let mut t = Transform::open(activation, runtime)?;
    let api = t.inner.cast::<ICodecAPI>().ok();
    if let Some(api) = &api {
        set(api, &CODECAPI_AVEncCommonMeanBitRate, q.kbps * 1000);
        set(api, &CODECAPI_AVEncCommonBufferSize, q.kbps * 250);
        let (quality, speed) = match preset {
            Preset::Live => (0u32, if codec == Codec::Cpu { 30u32 } else { 50 }),
            Preset::Fast => (60, 20),
            Preset::Balanced => (76, 55),
            Preset::Quality => (90, 90),
        };
        let mode = if preset == Preset::Live {
            eAVEncCommonRateControlMode_CBR
        } else {
            eAVEncCommonRateControlMode_Quality
        };
        set(api, &CODECAPI_AVEncCommonRateControlMode, mode.0 as u32);
        if quality > 0 {
            set(api, &CODECAPI_AVEncCommonQuality, quality)
        }
        set(api, &CODECAPI_AVEncCommonQualityVsSpeed, speed);
        set(api, &CODECAPI_AVLowLatencyMode, true);
        set(api, &CODECAPI_AVEncCommonLowLatency, true);
        set(api, &CODECAPI_AVEncMPVDefaultBPictureCount, 0u32);
        set(api, &CODECAPI_AVEncMPVGOPSize, q.fps * 2);
    }
    let output = video_type(q, true)?;
    let input = video_type(q, false)?;
    // SAFETY: Microsoft's AVC encoder requires output to be configured first.
    unsafe {
        t.inner.SetOutputType(0, &output, 0)?;
        t.inner.SetInputType(0, &input, 0)?;
    }
    t.start()?;
    Ok(t)
}

pub fn aac(kbps: u32) -> Result<Transform> {
    if !matches!(kbps, 96 | 128 | 160 | 192) {
        return Err(Error::new(E_INVALIDARG, "Unsupported AAC bitrate."));
    }
    let runtime = Runtime::start()?;
    let activation = enumerate(
        MFT_CATEGORY_AUDIO_ENCODER,
        MFT_ENUM_FLAG_SYNCMFT,
        MFMediaType_Audio,
        MFAudioFormat_AAC,
    )?
    .into_iter()
    .next()
    .ok_or_else(|| Error::new(E_FAIL, "Windows AAC encoder unavailable."))?;
    let mut t = Transform::open(activation, runtime)?;
    let input = media_type(&MFMediaType_Audio, &MFAudioFormat_PCM)?;
    let output = media_type(&MFMediaType_Audio, &MFAudioFormat_AAC)?;
    for ty in [&input, &output] {
        config(
            ty,
            &[
                (MF_MT_AUDIO_NUM_CHANNELS, 2),
                (MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000),
                (MF_MT_AUDIO_BITS_PER_SAMPLE, 16),
            ],
        )?;
    }
    config(
        &input,
        &[
            (MF_MT_AUDIO_BLOCK_ALIGNMENT, 4),
            (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 192_000),
            (MF_MT_ALL_SAMPLES_INDEPENDENT, 1),
        ],
    )?;
    config(
        &output,
        &[
            (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, kbps * 125),
            (MF_MT_AAC_PAYLOAD_TYPE, 0),
            (MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29),
        ],
    )?;
    // SAFETY: raw AAC-LC access units, no ADTS. Both containers supply
    // their own AudioSpecificConfig for the stereo 48 kHz format.
    unsafe {
        t.inner.SetInputType(0, &input, 0)?;
        t.inner.SetOutputType(0, &output, 0)?;
    }
    t.start()?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "inspects Windows encoder registrations"]
    fn installed_encoders() -> Result<()> {
        let _runtime = Runtime::start()?;
        let _ = candidates(true)?;
        assert!(!candidates(false)?.is_empty());
        let audio = enumerate(
            MFT_CATEGORY_AUDIO_ENCODER,
            MFT_ENUM_FLAG_SYNCMFT,
            MFMediaType_Audio,
            MFAudioFormat_AAC,
        )?;
        for a in &audio {
            eprintln!("AAC encoder {}", text(a, &MFT_FRIENDLY_NAME_Attribute));
        }
        assert!(!audio.is_empty());
        Ok(())
    }

    #[test]
    fn aac_encodes_both_target_rates() -> Result<()> {
        for kbps in [128, 192] {
            let mut a = aac(kbps)?;
            let mut packets = vec![];
            for i in 0..12 {
                let t = |n: i64| n * 10_000_000 * 1024 / 48000;
                let mut pcm = [0u8; 4096];
                if i == 4 {
                    pcm[1] = 96;
                }
                packets.extend(a.submit(&pcm, t(i), t(i + 1) - t(i))?);
            }
            packets.extend(a.finish()?);
            eprintln!(
                "AAC {kbps} frames {}, first {:?} last {:?}",
                packets.len(),
                packets.first().map(|p| (p.pts, p.duration, p.data.len())),
                packets.last().map(|p| p.pts)
            );
            assert!(packets.len() >= 12);
            assert!(packets.iter().all(|p| !p.data.is_empty()));
            use symphonia::core::{
                codecs::audio::{AudioCodecParameters, well_known::CODEC_ID_AAC},
                packet::Packet,
                units::{Duration, Timestamp},
            };
            let mut params = AudioCodecParameters::new();
            params
                .for_codec(CODEC_ID_AAC)
                .with_sample_rate(48000)
                .with_extra_data(Box::new([0x11, 0x90]));
            let mut decode = symphonia::default::get_codecs()
                .make_audio_decoder(&params, &Default::default())
                .unwrap();
            let mut decoded = vec![];
            for (i, packet) in packets.into_iter().enumerate() {
                let pkt = Packet::new(
                    1,
                    Timestamp::new(i as i64 * 1024),
                    Duration::new(1024),
                    packet.data,
                );
                let audio = decode.decode(&pkt).unwrap();
                let mut samples = vec![0f32; audio.samples_interleaved()];
                audio.copy_to_slice_interleaved(&mut samples);
                decoded.extend(samples.into_iter().step_by(2));
            }
            let marker = decoded
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
                .unwrap();
            eprintln!(
                "AAC marker at {} (delay {}), level {}",
                marker.0,
                marker.0 as i32 - 4096,
                marker.1
            );
            assert!(marker.1.abs() > 0.1);
            assert_eq!(marker.0, 4096, "AAC must not shift the recording clock");
        }
        Ok(())
    }
    fn encode_frames(codec: Codec, q: Quality, count: u32) -> Result<()> {
        let start = std::time::Instant::now();
        let mut enc = h264(codec, q, Preset::Live)?;
        let n = (q.width * q.height) as usize;
        let mut pixels = vec![128; n * 3 / 2];
        let mut packets = vec![];
        let mut delay = None;
        for i in 0..count {
            pixels[..n].fill((16 + i % 200) as u8);
            let time = |j: u32| i64::from(j) * 10_000_000 / i64::from(q.fps);
            packets.extend(enc.submit(&pixels, time(i), time(i + 1) - time(i))?);
            if !packets.is_empty() {
                delay.get_or_insert(i);
            }
        }
        packets.extend(enc.finish()?);
        eprintln!(
            "{codec:?} {q:?}: {} packets in {:?}, first output at input {delay:?}",
            packets.len(),
            start.elapsed()
        );
        assert_eq!(packets.len(), count as usize);
        let p = &packets[0];
        eprintln!(
            "first {:?}, last {}, sync {:?}",
            (p.pts, p.duration, &p.data[..p.data.len().min(12)]),
            packets.last().unwrap().pts,
            packets
                .iter()
                .enumerate()
                .filter_map(|(i, p)| p.sync.then_some(i))
                .collect::<Vec<_>>()
        );
        assert!(packets.windows(2).all(|w| w[0].pts < w[1].pts));
        Ok(())
    }
    #[test]
    fn software_h264() -> Result<()> {
        encode_frames(Codec::Cpu, Quality::new(160, 90, 30, 500), 65)
    }
    #[test]
    #[ignore = "checks actual hardware acceleration at 1080p60"]
    fn hardware_h264() -> Result<()> {
        let _runtime = Runtime::start()?;
        let devices = candidates(true)?;
        assert!(!devices.is_empty(), "No supported hardware video encoder");
        for (codec, _) in devices {
            encode_frames(codec, Quality::PRESETS[3], 130)?;
        }
        Ok(())
    }
    #[test]
    #[ignore = "reports native H.264 capabilities across capture and editor sizes"]
    fn encoder_sizes() -> Result<()> {
        let _runtime = Runtime::start()?;
        let codecs = candidates(true)?
            .into_iter()
            .map(|(c, _)| c)
            .chain([Codec::Cpu]);
        for codec in codecs {
            for (w, h, fps) in [
                (2, 2, 30),
                (40, 18, 30),
                (96, 54, 30),
                (720, 1280, 30),
                (1080, 1920, 60),
                (1920, 1080, 120),
                (2560, 1440, 60),
                (3840, 2160, 60),
                (4096, 2304, 60),
                (2304, 4096, 60),
                (5120, 1440, 30),
                (7680, 4320, 30),
            ] {
                let kbps =
                    (u64::from(w) * u64::from(h) * u64::from(fps) / 6800).clamp(1200, 56000) as u32;
                if let Err(e) = encode_frames(codec, Quality::new(w, h, fps, kbps), 3) {
                    eprintln!("{codec:?} cannot encode {w}x{h} {fps} fps {e}");
                }
            }
        }
        Ok(())
    }
}
