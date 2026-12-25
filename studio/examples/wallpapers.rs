//! Offline, deterministic artwork for RES Producer. Render to a new directory
//! with cargo run --release --example wallpapers -- <new-directory>.
//! These compositions are sampled directly at the output resolution.
#[allow(dead_code)]
#[path = "../src/input.rs"]
mod input;
use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
use rayon::prelude::*;
use recordbyme::{
    foundation::encode::{Codec, Quality},
    mp4::Writer,
    stream::Stream,
};
use std::{
    error::Error,
    f32::consts::{PI, TAU},
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

type Rgb = [f32; 3];
type Palette = [Rgb; 5];
const PRINTS: [(&str, [u32; 5]); 32] = [
    // Silk
    (
        "mint-current",
        [0x07152c, 0x163561, 0x0c8b96, 0x5ef3c5, 0xc0fff1],
    ),
    (
        "ultraviolet",
        [0x170b38, 0x4c1f9f, 0x8739d8, 0xf287f7, 0xfdeaff],
    ),
    (
        "apricot-silk",
        [0x79193e, 0xc33847, 0xe87754, 0xffc191, 0xffefe0],
    ),
    (
        "dusk-pool",
        [0x090f27, 0x142158, 0x2076e2, 0x90baff, 0xe5f2ff],
    ),
    // Glass
    (
        "sugar-glass",
        [0xa593e4, 0xf1cae2, 0xffdec0, 0xfff3da, 0xfffefe],
    ),
    (
        "crystal-cove",
        [0x092041, 0x165070, 0x42c6c4, 0xa5edcf, 0xffedc0],
    ),
    (
        "pink-noise",
        [0x3e0d45, 0x8c164a, 0xf53f69, 0xff9078, 0xffdec4],
    ),
    (
        "frostline",
        [0x436eef, 0x6d96ed, 0x98d7f7, 0xbafaf3, 0xf3fcfd],
    ),
    // Highlands
    (
        "first-light",
        [0x283652, 0x55568e, 0xf49575, 0xffda92, 0xfff5dd],
    ),
    (
        "blue-hour",
        [0x080e2a, 0x182971, 0x384f9c, 0xdb94bc, 0xffdbb8],
    ),
    (
        "hazy-walk",
        [0x224349, 0x427f78, 0x8db59e, 0xf7dfbb, 0xfffcf2],
    ),
    (
        "citrine",
        [0x531838, 0xa74b45, 0xe68b39, 0xffc531, 0xffffb0],
    ),
    // Studio surfaces
    (
        "clean-slate",
        [0x0a111e, 0x132337, 0x2b4559, 0x5f969e, 0xc4ecf7],
    ),
    ("linen", [0x9f897e, 0xd8c7b2, 0xeae3d4, 0xfff4da, 0xfffcf9]),
    (
        "monsoon",
        [0x08203b, 0x0c3d54, 0x276674, 0x30cdbb, 0xffeebe],
    ),
    (
        "punch-card",
        [0x20124e, 0x342079, 0x443994, 0x9896fc, 0xf8eaff],
    ),
    // Waveforms
    (
        "circuit",
        [0x010f14, 0x053036, 0x087a72, 0x25d5ab, 0x97ffe3],
    ),
    (
        "copper-wire",
        [0x220e1a, 0x57192b, 0xaf5638, 0xffac65, 0xffedc4],
    ),
    (
        "signal-path",
        [0x120e35, 0x27155c, 0x5328b6, 0xdc82fa, 0xa1f4ff],
    ),
    (
        "graphite",
        [0x0b0b0e, 0x1a1a1d, 0x35363a, 0x606473, 0xd4d9df],
    ),
    // Folded paper
    (
        "coral-cut",
        [0x541d50, 0x952149, 0xe54555, 0xff815a, 0xffdaa5],
    ),
    (
        "pistachio",
        [0x143c53, 0x276659, 0x6db598, 0xc5e79c, 0xfff5bf],
    ),
    (
        "sea-foam",
        [0x11334e, 0x166777, 0x1eaaa8, 0x6cddd4, 0xe4fef7],
    ),
    (
        "electric-blue",
        [0x071549, 0x182c95, 0x265ceb, 0x39aaf7, 0xc7e6ff],
    ),
    // Solar
    (
        "sun-dial",
        [0x221c40, 0x6e365f, 0xd26455, 0xffab5b, 0xffec9a],
    ),
    (
        "oil-ink",
        [0x030713, 0x0f1c36, 0x364572, 0xb184fb, 0x72fff6],
    ),
    (
        "heatwave",
        [0x730c30, 0xd42040, 0xf85739, 0xffa317, 0xfff2b4],
    ),
    ("garden", [0x0c3638, 0x135f56, 0x2b8982, 0xe4cb6d, 0xfff5b8]),
    // Atmospheres
    ("helix", [0x240654, 0x5d21d4, 0xc135b8, 0xff5c77, 0xffc469]),
    (
        "lilac-echo",
        [0x7169d2, 0xa998fb, 0xc0bfff, 0xf8cee3, 0xfff0da],
    ),
    (
        "blueprint",
        [0x051b48, 0x0b349c, 0x1757ce, 0x33a3ec, 0x58e0f0],
    ),
    (
        "champagne",
        [0x935453, 0xdf9477, 0xf7c18a, 0xffe2ac, 0xfef7e6],
    ),
];

fn rgb(i: u32) -> Rgb {
    [(i >> 16) as f32, ((i >> 8) & 255) as f32, (i & 255) as f32]
}
fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn ramp(p: Palette, t: f32) -> Rgb {
    let x = t.clamp(0., 1.) * 4.;
    let i = (x as usize).min(3);
    mix(p[i], p[i + 1], x - i as f32)
}
fn fall(t: f32) -> f32 {
    1. / (1. + t * t)
}
fn edge(t: f32) -> f32 {
    (t * 800. + 0.5).clamp(0., 1.)
}
fn dot(x: f32) -> f32 {
    (x - x.round()).abs()
}
fn noise(mut n: u32) -> f32 {
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    n = (n ^ (n >> 15)).wrapping_mul(0x846ca68b);
    (n ^ (n >> 16)) as f32 / u32::MAX as f32 - 0.5
}

fn paint(index: usize, p: Palette, u: f32, v: f32) -> Rgb {
    let variation = index % 4;
    let (x, y) = match variation {
        1 => (1. - u, v),
        2 => (u, 1. - v),
        3 => (1. - u, 1. - v),
        _ => (u, v),
    };
    let n = variation as f32;
    match index / 4 {
        0 => {
            let mut c = mix(p[1], p[0], 0.15 + y * 0.77);
            for layer in 0..4 {
                let k = layer as f32;
                let y0 = 0.55
                    + (x * 4.2 + n * 0.43 + k * 0.68).sin() * (0.28 + k * 0.026)
                    + 0.19 * (x * 5.3 + k * 0.2).cos()
                    - 0.16
                    + k * 0.08;
                let d = y - y0;
                let shade = fall(d * 6.) * (0.38 + 0.22 * (x * 5. + k).sin())
                    + 0.20 * fall(d * 39.)
                    + 0.11 * fall(d * 210.);
                c = mix(c, ramp(p, 0.035 + shade + 0.12 * (1. - x)), edge(d));
            }
            c
        }
        1 => {
            let rib = 34. + n * 7.;
            let k = x * 1.77 + 0.24 * y + n * 0.22;
            let a = (k * rib).fract();
            let xx = x + 0.055 * (a - 0.5) + 0.016 * (a * PI).sin();
            let b = (xx - 0.07).hypot((y - 0.89) * 0.68);
            let d = (xx - 0.98).hypot((y - 0.12) * 0.61);
            let base = 0.11
                + 0.65 * fall(3.1 * b)
                + 0.56 * fall(3.7 * d)
                + 0.14 * (xx * 3.1 - y * 6.).cos();
            let c = ramp(p, base + 0.22 * fall(15. * (b - 0.36 - n * 0.03)));
            let c = mix(c, p[0], 0.21 * (1. - a).powi(3));
            mix(
                c,
                p[4],
                (0.10 + 0.18 * base) * a.powi(5) + 0.15 * fall((a - 0.91) * 25.),
            )
        }
        2 => {
            let h = 0.27 + n * 0.038;
            let r = ((x - 0.19 - n * 0.04) * 1.778).hypot(v - h);
            let mut c = ramp(p, 0.32 + 0.70 * v + 0.12 * fall(3.4 * r));
            c = mix(c, p[4], edge(0.066 - r) + 0.26 * fall(r * 6.));
            for plane in 0..7 {
                let k = plane as f32;
                let el = 0.47 + k * 0.094 - 0.10 * (x * 6. + 2.1 * k + n).cos()
                    + 0.049 * (x * 11. + k * 1.32 + n * 2.).sin()
                    + 0.023 * (x * 23. + k).cos()
                    + 0.004 * (x * 78. + k * 23.).sin();
                let d = v - el;
                c = mix(c, ramp(p, 0.61 - 0.102 * k + 0.18 * d), edge(d));
            }
            c
        }
        3 => {
            let r = (x * 1.44 - 0.24).hypot(y - 0.85);
            let c = ramp(p, 0.11 + 0.39 * fall(1.6 * r) + 0.095 * y);
            let a = x * 1.778 * 31.;
            let b = y * 31.;
            let motif = match variation {
                0 => fall((dot(a).hypot(dot(b))) * 50.),
                1 => fall(dot(a * 3.) * 9.) + fall(dot(b * 3.) * 9.),
                2 => fall(dot(a + b * 0.45) * 44.) * fall((y - x) * 1.8),
                _ => edge(0.073 - dot(a + 0.5 * b.floor()).hypot(dot(b))),
            };
            mix(c, p[4], 0.215 * motif)
        }
        4 => {
            let a = x * 4.5 + n * 0.86;
            let center = 0.5 + 0.24 * a.sin() + 0.13 * (9. * x + n * 0.36).cos();
            let width = 0.05 + 0.52 * (2.2 * x + n * 0.7).cos().powi(2);
            let t = (y - center) / width;
            let c = mix(p[0], p[1], 0.2 + 0.76 * fall(t * 1.2));
            let line = fall(dot(t * 31.) * 10.) * (1. - t.abs()).clamp(0., 1.).sqrt();
            let tint = mix(p[2], p[4], (x * 5. + t * 3. + n).sin() * 0.5 + 0.5);
            mix(c, tint, line * 0.73 + 0.32 * fall(t * 11.))
        }
        5 => {
            let mut c = ramp(p, 0.63 + 0.37 * x - 0.18 * y);
            for i in 0..6 {
                let k = i as f32;
                let d = (x - 0.62 + n * 0.073) * 1.25
                    + (y - 0.43) * (0.39 - 0.30 * k)
                    + 0.09 * (x * PI + k / 2.).sin()
                    - 0.44
                    + k * 0.19;
                c = mix(c, p[0], 0.26 * fall(24. * d));
                let fold = 0.86 - k * 0.147 + 0.16 * d + 0.09 * fall(d * 19.);
                c = mix(c, ramp(p, fold), edge(d));
            }
            c
        }
        6 => {
            let r = ((x - 0.16 - 0.057 * n) * 1.778).hypot(y - 0.69 + n * 0.08);
            let mut c = mix(p[0], p[1], x * 0.49 + y * 0.40);
            for i in 0..6 {
                let k = i as f32;
                let d = r - (0.76 + 0.03 * n - 0.11 * k);
                let c2 = ramp(
                    p,
                    0.88 - 0.133 * k - 0.27 * y + 0.18 * x + 0.085 * fall(90. * d),
                );
                c = mix(c, c2, edge(-d));
            }
            mix(c, p[4], edge(0.078 - ((x - 0.82) * 1.778).hypot(y - 0.28)))
        }
        _ => {
            let a = 4. * x + (4.4 * y + 0.45 * n).sin();
            let b = 3.6 * y - (3.4 * x - 0.44 * n).cos();
            ramp(
                p,
                0.50 + 0.235 * (a + b + n).cos()
                    + 0.145 * (a - 1.2 * b).sin()
                    + 0.13 * (b * 1.46 + n).cos(),
            )
        }
    }
}

fn stills(dir: &Path) -> Result<(), Box<dyn Error>> {
    let (w, h) = (2560, 1440);
    let mut pixels = vec![0u8; w * h * 3];
    for (i, (name, colors)) in PRINTS.into_iter().enumerate() {
        let p = colors.map(rgb);
        pixels
            .par_chunks_exact_mut(w * 3)
            .enumerate()
            .for_each(|(row, buf)| {
                let v = (row as f32 + 0.5) / h as f32;
                for (col, out) in buf.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                    let u = (col as f32 + 0.5) / w as f32;
                    let c = paint(i, p, u, v);
                    let g = noise((row * w + col) as u32) * 3.5;
                    out.copy_from_slice(&c.map(|ch| (ch + g + 0.5) as u8));
                }
            });
        let path = dir.join(format!("{name}.jpg"));
        JpegEncoder::new_with_quality(File::create_new(path)?, 93).encode(
            &pixels,
            w as u32,
            h as u32,
            ExtendedColorType::Rgb8,
        )?;
    }
    Ok(())
}

// Both phase terms have integral periods, so the last frame leads back
// into the first with no repeated frame, audio track or crossfade.
fn film(dir: &Path) -> io::Result<()> {
    let q = Quality::new(1920, 1080, 24, 4600);
    let frames = q.fps as u64 * 8;
    let mut stream = Stream::new(Codec::Cpu, q, None)?;
    let mut out = Writer::export(
        File::create_new(dir.join("northern-current.mp4"))?,
        q,
        false,
        frames,
    )?;
    let (w, h) = (q.width as usize, q.height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    let mut nv12 = Vec::new();
    let p = PRINTS[0].1.map(rgb);
    for frame in 0..frames {
        let phase = TAU * frame as f32 / frames as f32;
        let fields: Vec<_> = (0..w)
            .map(|x| {
                let t = x as f32 / w as f32;
                let ridge = 0.5
                    + 0.26 * (t * 5.7 + 0.34 * phase.sin()).cos()
                    + 0.12 * (t * 8.2 + phase).sin();
                let wave = 0.49 - 0.26 * (t * 5.3 + 0.23 * phase.cos()).sin()
                    + 0.06 * (t * 12. - phase).cos();
                (ridge, wave, 0.5 + 0.46 * (5.3 * t - phase).sin())
            })
            .collect();
        rgba.par_chunks_exact_mut(w * 4)
            .enumerate()
            .for_each(|(row, buf)| {
                let v = row as f32 / h as f32;
                for (col, (pixel, &(a, b, c))) in buf
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(&fields)
                    .enumerate()
                {
                    let d = v - a;
                    let e = v - b;
                    let veil = fall(d * 5.) * (0.23 + 0.26 * c) + 0.17 * fall(d * 39.);
                    let light = fall(e * 8.) * (0.33 - 0.26 * c) + 0.095 * fall(e * 41.);
                    let shade = 0.03 + 0.06 * v + veil + light;
                    let grain = noise((row * w + col) as u32) * 1.5;
                    let [r, g, b] = ramp(p, shade).map(|z| (z + 0.5 + grain) as u8);
                    pixel.copy_from_slice(&[r, g, b, 255]);
                }
            });
        input::convert(q.width, q.height, true, &rgba, &mut nv12)?;
        for tag in stream.frame(&nv12, &[])? {
            out.push(&tag)?;
        }
    }
    for tag in stream.finish()? {
        out.push(&tag)?;
    }
    out.finish()
}

fn main() -> Result<(), Box<dyn Error>> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("Specify a new output directory.")?,
    );
    fs::create_dir(&dir)?;
    stills(&dir)?;
    film(&dir)?;
    Ok(())
}
