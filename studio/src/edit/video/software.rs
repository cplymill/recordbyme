//! Rust video decoders for media that cannot be decoded by installed
//! transforms. Native splitters deliver whole access units with presentation
//! timestamps. Matroska needs a direct path for lossless and alpha tracks.
use super::{
    Picture, Result, error, extension_is, matroska,
    planes::{Planes, reduce},
};
use crate::foundation::{
    bytes,
    decode::Track,
    pixels::{i420, pixel_bytes},
};
use oxideav_core::{CodecId, Decoder, Frame, Packet, TimeBase, VideoPlane};
use oxideav_h264::h264_decoder::H264CodecDecoder;
use std::{collections::VecDeque, path::Path};
use windows::Win32::Media::MediaFoundation::*;

enum Source {
    Native(Track),
    Matroska(Box<matroska::Reader>),
}

pub(super) enum Codec {
    Avc(Box<H264CodecDecoder>),
    Hevc(Box<filmcraft_hevc::Decoder>),
    Av1(Box<filmcraft_av1::Decoder>),
    Nine(Box<filmcraft_vp9::Decoder>),
    Eight(Box<vp8_decoder::Decoder>),
    ProRes,
    Ffv1([u32; 2], matroska::Lossless),
}

pub(super) struct Reader {
    source: Source,
    codec: Codec,
    // A packet may emit multiple reordered frames or none. Flush once at EOF.
    ready: VecDeque<(i64, Picture)>,
    ended: bool,
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

impl Codec {
    pub(super) fn avc(extra: &[u8]) -> Result<Self> {
        let mut d = Box::new(H264CodecDecoder::new(CodecId::new("h264")));
        d.set_threads(threads());
        if !extra.is_empty() {
            d.consume_extradata(extra).map_err(error)?;
        }
        Ok(Self::Avc(d))
    }
    pub(super) fn hevc(extra: &[u8]) -> Result<Self> {
        let mut d = Box::new(filmcraft_hevc::Decoder::with_threads(threads()));
        if !extra.is_empty() {
            d.configure_hvcc(extra).map_err(error)?;
        }
        Ok(Self::Hevc(d))
    }
    pub(super) fn av1() -> Self {
        Self::Av1(Box::new(filmcraft_av1::Decoder::with_threads(threads())))
    }
    pub(super) fn vp9() -> Self {
        Self::Nine(Box::new(filmcraft_vp9::Decoder::with_threads(threads())))
    }

    fn for_track(track: &Track) -> Result<Self> {
        // Media Foundation emits Annex B / sequence headers in-band, even
        // when the corresponding MP4 sample entry uses length prefixes.
        let t = unsafe { track.format.GetGUID(&MF_MT_SUBTYPE) }.map_err(error)?;
        if t == MFVideoFormat_H264 || t == MFVideoFormat_H264_ES {
            Self::avc(&[])
        } else if t == MFVideoFormat_HEVC || t == MFVideoFormat_HEVC_ES {
            Self::hevc(&[])
        } else if t == MFVideoFormat_AV1 {
            Ok(Self::av1())
        } else if t == MFVideoFormat_VP90 {
            Ok(Self::vp9())
        } else if t == MFVideoFormat_VP80 {
            Ok(Self::Eight(Box::new(vp8_decoder::Decoder::new())))
        } else if [t.data1.to_be_bytes(), t.data1.to_le_bytes()]
            .iter()
            .any(|f| oxideav_prores::codec_id_for_fourcc(f).is_some())
        {
            Ok(Self::ProRes)
        } else {
            Err("No compatible video codec is installed.".into())
        }
    }
}

impl Reader {
    pub(super) fn open(path: &Path) -> Result<Self> {
        let (source, codec) = if extension_is(path, &["webm", "mkv"]) {
            let (reader, codec) = matroska::Reader::open(path)?;
            (Source::Matroska(Box::new(reader)), codec)
        } else {
            let track = Track::compressed_video(path).map_err(error)?;
            let codec = Codec::for_track(&track)?;
            (Source::Native(track), codec)
        };
        Ok(Self {
            source,
            codec,
            ready: VecDeque::new(),
            ended: false,
        })
    }

    pub(super) fn next(&mut self) -> Result<Option<(f64, Picture)>> {
        loop {
            if let Some((pts, frame)) = self.ready.pop_front() {
                if pts == i64::MIN {
                    continue;
                }
                return Ok(Some((pts as f64 / 10000., frame)));
            }
            if self.ended {
                return Ok(None);
            }
            let packet = match &mut self.source {
                Source::Native(t) => match t.read().map_err(error)? {
                    Some((pts, sample)) => {
                        if unsafe { sample.GetTotalLength() }.map_err(error)? > 256 * 1024 * 1024 {
                            return Err("Oversized video packet.".into());
                        }
                        Some((pts, bytes(&sample).map_err(error)?))
                    }
                    None => None,
                },
                Source::Matroska(m) => m.read()?,
            };
            self.ended = packet.is_none();
            self.decode(packet)?;
        }
    }

    fn decode(&mut self, packet: Option<(i64, Vec<u8>)>) -> Result<()> {
        let out = &mut self.ready;
        match &mut self.codec {
            Codec::Avc(d) => {
                match packet {
                    Some((pts, bytes)) => d.send_packet(
                        &Packet::new(0, TimeBase::new(1, 10_000_000), bytes).with_pts(pts),
                    ),
                    None => d.flush(),
                }
                .map_err(error)?;
                loop {
                    match d.receive_frame() {
                        Ok(Frame::Video(f)) => {
                            let pts = f.pts.ok_or("Missing H.264 timestamp.")?;
                            out.push_back((pts, avc(d, f.planes)?));
                        }
                        Ok(_) => continue,
                        Err(oxideav_core::Error::Eof | oxideav_core::Error::NeedMore) => break,
                        Err(e) => return Err(error(e)),
                    }
                }
            }
            Codec::Hevc(d) => {
                let pictures = match packet {
                    Some((pts, bytes)) => d.decode(&bytes, pts).map_err(error)?,
                    None => d.flush(),
                };
                if let Some(e) = d.take_error() {
                    return Err(error(e));
                }
                for p in pictures {
                    let to_bytes = |plane| match plane {
                        filmcraft_hevc::Plane::U8(b) => Ok(b),
                        filmcraft_hevc::Plane::U16(b) => reduce(b, p.bit_depth),
                    };
                    let data = vec![
                        VideoPlane {
                            stride: p.y_stride,
                            data: to_bytes(p.y)?,
                        },
                        VideoPlane {
                            stride: p.uv_stride,
                            data: to_bytes(p.u)?,
                        },
                        VideoPlane {
                            stride: p.uv_stride,
                            data: to_bytes(p.v)?,
                        },
                    ];
                    out.push_back((
                        p.pts,
                        Planes {
                            size: [p.width, p.height],
                            sub: [1, 1],
                            full: p.color.full_range,
                            matrix: p.color.matrix,
                            data,
                        }
                        .picture()?,
                    ));
                }
            }
            Codec::Nine(d) => {
                let pictures = match packet {
                    Some((pts, bytes)) => d.decode(&bytes, pts).map_err(error)?,
                    None => d.flush(),
                };
                for p in pictures {
                    let to_bytes = |plane| match plane {
                        filmcraft_vp9::Plane::U8(b) => Ok(b),
                        filmcraft_vp9::Plane::U16(b) => reduce(b, p.bit_depth),
                    };
                    let data = vec![
                        VideoPlane {
                            stride: p.y_stride,
                            data: to_bytes(p.y)?,
                        },
                        VideoPlane {
                            stride: p.uv_stride,
                            data: to_bytes(p.u)?,
                        },
                        VideoPlane {
                            stride: p.uv_stride,
                            data: to_bytes(p.v)?,
                        },
                    ];
                    let matrix = match p.color.color_space {
                        2 => 1,
                        5 => 9,
                        7 => 0,
                        0 => 2,
                        _ => 6,
                    };
                    out.push_back((
                        p.pts,
                        Planes {
                            size: [p.width, p.height],
                            sub: [p.subsampling_x as u32, p.subsampling_y as u32],
                            full: p.color.full_range,
                            matrix,
                            data,
                        }
                        .picture()?,
                    ));
                }
            }
            Codec::Av1(d) => {
                let pictures = match packet {
                    Some((pts, bytes)) => d.decode_pts(&bytes, pts),
                    None => d.flush_result(),
                }
                .map_err(error)?;
                for p in pictures {
                    let uv = p.plane_width(1) as usize;
                    let mut data = vec![];
                    for (i, words) in p.planes.into_iter().enumerate() {
                        if i > 0 && p.mono_chrome {
                            break;
                        }
                        data.push(VideoPlane {
                            stride: if i == 0 { p.width as usize } else { uv },
                            data: reduce(words, p.bit_depth.into())?,
                        });
                    }
                    out.push_back((
                        p.pts,
                        Planes {
                            size: [p.width, p.height],
                            sub: [p.subsampling_x.into(), p.subsampling_y.into()],
                            full: p.full_range,
                            matrix: p.matrix_coefficients,
                            data,
                        }
                        .picture()?,
                    ));
                }
            }
            Codec::Eight(d) => {
                if let Some((pts, data)) = packet
                    && let Some(p) = d.decode(&data).map_err(error)?
                {
                    let size = [p.width, p.height];
                    pixel_bytes(size)?;
                    let mut rgba = vec![];
                    i420(&p.to_i420(), size, &mut rgba)?;
                    out.push_back((pts, Picture::Rgba(rgba, size)));
                }
            }
            Codec::Ffv1(size, d) => {
                if let Some((pts, data)) = packet {
                    out.push_back((pts, d.decode(*size, &data)?))
                }
            }
            Codec::ProRes => {
                if let Some((pts, data)) = packet {
                    out.push_back((pts, prores(&data)?))
                }
            }
        }
        Ok(())
    }
}

fn avc(d: &H264CodecDecoder, mut data: Vec<VideoPlane>) -> Result<Picture> {
    let p = d
        .output_params()
        .ok_or("Missing H.264 picture description.")?;
    let size = [p.width.unwrap_or_default(), p.height.unwrap_or_default()];
    pixel_bytes(size)?;
    let (sx, sy) = p
        .pixel_format
        .and_then(|f| f.chroma_subsampling())
        .unwrap_or((0, 0));
    let signal = p.color_signal;
    let sps = d.active_sps().ok_or("Missing sequence parameters.")?;
    for (i, plane) in data.iter_mut().enumerate() {
        let shift = if i == 0 {
            sps.bit_depth_luma_minus8
        } else {
            sps.bit_depth_chroma_minus8
        };
        if shift > 0 {
            let (samples, extra) = plane.data.as_chunks::<2>();
            if shift > 8 || !extra.is_empty() || !plane.stride.is_multiple_of(2) {
                return Err("Invalid H.264 plane.".into());
            }
            plane.data = samples
                .iter()
                .map(|s| (u16::from_le_bytes(*s) >> shift) as u8)
                .collect();
            plane.stride /= 2;
        }
    }
    Planes {
        size,
        sub: [sx, sy],
        full: signal.range.full_range_flag().unwrap_or(false),
        matrix: signal.matrix.code_point(),
        data,
    }
    .picture()
}

fn prores(bytes: &[u8]) -> Result<Picture> {
    use oxideav_prores::{decoder, frame};
    let (header, _) = frame::parse_frame(bytes).map_err(error)?;
    let size = [header.width.into(), header.height.into()];
    pixel_bytes(size)?;
    let sub = if header.chroma_format == frame::ChromaFormat::Y422 {
        [1, 0]
    } else {
        [0, 0]
    };
    let frame = decoder::decode_packet_with_threads(
        bytes,
        None,
        None,
        decoder::OutputRange::Full,
        threads(),
    )
    .map_err(error)?;
    Planes {
        size,
        sub,
        full: false,
        matrix: header.matrix_coefficients,
        data: frame.planes,
    }
    .picture()
}
