//! Direct packet access for Matroska and WebM, including lossless alpha video.
use super::{Picture, Result, error, software::Codec};
use crate::foundation::pixels::pixel_bytes;
use matroska_demuxer::{Frame, MatroskaFile, TrackType};
use oxideav_ffv1 as ffv;
use std::{fs::File, io::BufReader, path::Path};

pub(super) enum Lossless {
    Session(Box<ffv::Ffv1DecodeSession>),
    Legacy {
        params: Option<Box<(ffv::Ffv1ConfigurationRecord, ffv::QuantizationTableSet)>>,
        carry: Option<Box<ffv::Ffv1FrameCarry>>,
    },
}

pub(super) struct Reader {
    source: MatroskaFile<BufReader<File>>,
    packet: Frame,
    track: u64,
    tick: f64,
}
impl Reader {
    pub(super) fn open(path: &Path) -> Result<(Self, Codec)> {
        let source =
            MatroskaFile::open(BufReader::new(File::open(path).map_err(error)?)).map_err(error)?;
        let t = source
            .tracks()
            .iter()
            .find(|t| t.track_type() == TrackType::Video)
            .ok_or("No video stream.")?;
        let video = t.video().ok_or("Missing video size.")?;
        let size = [
            u32::try_from(video.pixel_width().get()).map_err(error)?,
            u32::try_from(video.pixel_height().get()).map_err(error)?,
        ];
        pixel_bytes(size)?;
        let track = t.track_number().get();
        let tick = source.info().timestamp_scale().get() as f64 / 100.;
        let extra = t.codec_private().unwrap_or_default();
        let codec = match t.codec_id() {
            "V_VP8" => Codec::Eight(Box::new(vp8_decoder::Decoder::new())),
            "V_VP9" => Codec::vp9(),
            "V_AV1" => Codec::av1(),
            "V_MPEG4/ISO/AVC" => Codec::avc(extra)?,
            "V_MPEGH/ISO/HEVC" => Codec::hevc(extra)?,
            "V_PRORES" => Codec::ProRes,
            "V_FFV1" => lossless(extra, size)?,
            "V_MS/VFW/FOURCC" if extra.get(16..20) == Some(b"FFV1") => {
                lossless(extra.get(40..).ok_or("Incomplete FFV1 header.")?, size)?
            }
            _ => return Err(format!("No decoder available for {}.", t.codec_id())),
        };
        Ok((
            Self {
                source,
                packet: Frame::default(),
                track,
                tick,
            },
            codec,
        ))
    }

    pub(super) fn read(&mut self) -> Result<Option<(i64, Vec<u8>)>> {
        while self.source.next_frame(&mut self.packet).map_err(error)? {
            let p = &mut self.packet;
            if p.track == self.track {
                // Negative timestamps are reserved for decode-only blocks.
                let pts = if p.is_invisible {
                    i64::MIN
                } else {
                    (p.timestamp as f64 * self.tick).round() as i64
                };
                return Ok(Some((pts, std::mem::take(&mut p.data))));
            }
        }
        Ok(None)
    }
}

impl Lossless {
    pub(super) fn decode(&mut self, size: [u32; 2], data: &[u8]) -> Result<Picture> {
        match self {
            Self::Session(d) => {
                let f = d.decode_next_frame(data).map_err(error)?;
                ffv1(f, d.configuration_record())
            }
            Self::Legacy { params, carry } => {
                let dims = ffv::FramePixelDimensions::new(size[0], size[1]).map_err(error)?;
                let mut state = carry.take().map(|c| *c);
                let f = match ffv::parse_v0v1_frame_prologue(data) {
                    Ok(prologue) => {
                        *params = Some(Box::new((prologue.record, prologue.quant_table_set)));
                        ffv::decode_frame_v0v1_with_carry(data, dims, &mut state)
                    }
                    Err(ffv::Error::NonKeyframeHasNoInFrameParameters) => {
                        let previous = params.as_ref().ok_or("FFV1 is missing a key frame.")?;
                        ffv::decode_frame_v0v1_inter_with_carry(
                            data,
                            &previous.0,
                            &previous.1,
                            dims,
                            &mut state,
                        )
                    }
                    Err(e) => return Err(error(e)),
                }
                .map_err(error)?;
                *carry = state.map(Box::new);
                ffv1(f, &params.as_ref().unwrap().0)
            }
        }
    }
}
fn lossless(extra: &[u8], size: [u32; 2]) -> Result<Codec> {
    if extra.is_empty() {
        return Ok(Codec::Ffv1(
            size,
            Lossless::Legacy {
                params: None,
                carry: None,
            },
        ));
    }
    let p = ffv::parse_quantization_table_sets(extra).map_err(error)?;
    let ec = p.record.ec == Some(1);
    let dims = ffv::FramePixelDimensions::new(size[0], size[1]).map_err(error)?;
    let d = ffv::Ffv1DecodeSession::new(p.record, p.quant_table_sets, dims, ec);
    Ok(Codec::Ffv1(size, Lossless::Session(Box::new(d))))
}

fn ffv1(f: ffv::DecodedFrame, p: &ffv::Ffv1ConfigurationRecord) -> Result<Picture> {
    let size = [f.width, f.height];
    pixel_bytes(size)?;
    let rgb = p.colorspace_type == ffv::ColorspaceType::Rgb;
    let shift = p.bits_per_raw_sample.clamp(8, 16) - 8;
    let mut data = f
        .planes
        .into_iter()
        .map(|plane| oxideav_core::VideoPlane {
            stride: plane.width as usize,
            data: plane
                .samples
                .into_iter()
                .map(|v| (v >> shift) as u8)
                .collect(),
        })
        .collect::<Vec<_>>();
    let expected = if rgb || p.chroma_planes { 3 } else { 1 };
    if data.len() != expected + usize::from(p.extra_plane) {
        return Err("Invalid FFV1 plane count.".into());
    }
    if rgb {
        data[..3].rotate_left(1)
    }
    super::planes::Planes {
        size,
        sub: if rgb {
            [0, 0]
        } else {
            [p.log2_h_chroma_subsample, p.log2_v_chroma_subsample]
        },
        full: rgb || !p.chroma_planes,
        matrix: if rgb { 0 } else { 6 },
        data,
    }
    .picture()
}
