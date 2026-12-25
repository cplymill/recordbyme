//! CPU H.264, including crops below the minimum size of Windows' encoder.
//! No B pictures, so every call returns one complete access unit in order.
use crate::foundation::encode::{Preset, Quality};
use oxideav_h264::encoder::{
    rate_control::RateControlConfig,
    session::{EncoderSession, SessionConfig},
};

/// The Rust session picks a level from the picture area alone. Account for
/// macroblocks per second, maximum side, and the bitrate budget as well.
/// The supported subset of ITU-T H.264 Annex A, Tables A-1 and A-2, uses
/// Main-profile limits conservatively for High-profile exports too.
pub(super) fn level(q: Quality) -> u8 {
    let (x, y) = (q.width.div_ceil(16), q.height.div_ceil(16));
    let area = x * y;
    let required = area.max(x.max(y).pow(2).div_ceil(8));
    let rate = area * q.fps;
    // level_idc, MaxFS, MaxMBPS, MaxBR (kbps)
    for (id, size, speed, kbps) in [
        (13, 396, 11_880, 768),
        (20, 396, 11_880, 2_000),
        (21, 792, 19_800, 4_000),
        (22, 1_620, 20_250, 4_000),
        (30, 1_620, 40_500, 10_000),
        (31, 3_600, 108_000, 14_000),
        (32, 5_120, 216_000, 20_000),
        (40, 8_192, 245_760, 20_000),
        (41, 8_192, 245_760, 50_000),
        (42, 8_704, 522_240, 50_000),
        (50, 22_080, 589_824, 135_000),
        (51, 36_864, 983_040, 240_000),
        (52, 36_864, 2_073_600, 240_000),
        (60, 139_264, 4_177_920, 240_000),
        (61, 139_264, 8_355_840, 480_000),
    ] {
        if required <= size && rate <= speed && q.kbps <= kbps {
            return id;
        }
    }
    62
}

#[test]
fn level_includes_frame_rate_and_portrait_dimensions() {
    assert_eq!(Quality::PRESETS.map(level), [31, 32, 40, 42]);
    assert_eq!(level(Quality::new(1080, 1920, 120, 36_000)), 51);
    assert_eq!(level(Quality::new(3840, 2160, 60, 56_000)), 52);
    assert_eq!(level(Quality::new(7680, 4320, 60, 120_000)), 61);
}

pub(super) struct Encoder {
    session: EncoderSession,
    chroma: Vec<u8>,
}

impl Encoder {
    /// The caller validates the dimensions, bitrate and cadence before opening.
    pub(super) fn new(q: Quality, preset: Preset) -> Box<Self> {
        let mut config = match preset {
            Preset::Live => SessionConfig::rate_controlled(
                q.width,
                q.height,
                RateControlConfig::cbr(q.kbps * 1000, q.fps, 1),
            )
            .with_effort(0),
            Preset::Fast => SessionConfig::constant_quality(q.width, q.height, 23.).with_effort(0),
            Preset::Balanced => SessionConfig::constant_quality(q.width, q.height, 19.),
            Preset::Quality => SessionConfig::constant_quality(q.width, q.height, 16.)
                .with_effort(2)
                .with_transform_8x8(true),
        };
        config.cabac = true;
        config.gop_length = 2 * q.fps;
        let mut session = EncoderSession::new(config);
        let pixels = q.width as usize * q.height as usize;
        if pixels >= 640 * 360 {
            session.set_threads(std::thread::available_parallelism().map_or(1, |n| n.get().min(8)));
        }
        Box::new(Self {
            session,
            chroma: vec![0; pixels / 2],
        })
    }

    pub(super) fn encode(&mut self, nv12: &[u8]) -> Vec<u8> {
        // Luma is identical in NV12 and planar 4:2:0. Reuse one allocation
        // to separate the interleaved chroma samples without a color conversion.
        let (y, uv) = nv12.split_at(self.chroma.len() * 2);
        let (u, v) = self.chroma.split_at_mut(uv.len() / 2);
        for (i, &[a, b]) in uv.as_chunks::<2>().0.iter().enumerate() {
            u[i] = a;
            v[i] = b;
        }
        self.session.encode_frame(y, u, v).annex_b
    }
}
