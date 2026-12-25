//! A reproducible visual check of the full animated library. This only runs
//! on request and uses generated pose/volume values, never capture devices.
use super::{
    letters::Fonts,
    model::{Annotation, TextStyle},
    motion::Rect,
    paint,
};
use crate::{
    art::{Design, LIBRARY},
    avatar::into_pixels,
    encoder::Quality,
    rehearsal,
    tracking::Pose,
};
use tiny_skia::Pixmap;

const PER_PAGE: usize = 4;
const PAGE_FRAMES: u64 = 120;

fn center(slot: usize) -> f32 {
    294. + 444. * slot as f32
}

fn stage(page: usize) -> Pixmap {
    let mut canvas = Pixmap::new(1920, 1080).unwrap();
    for (i, pixel) in canvas
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let (x, y) = ((i % 1920) as f32, (i / 1920) as f32);
        let glow = (1. - ((y - 482.) / 510.).powi(2)).max(0.).powi(3);
        let spot = glow * (0.80 + 0.20 * ((x - center(0)) * std::f32::consts::TAU / 444.).cos());
        let hue = x / 1920.;
        let light = if i % 1920 % 40 < 2 && i / 1920 % 40 < 2 {
            12. * glow
        } else {
            0.
        };
        *pixel = [
            (12. + (5. + 31. * hue) * spot + light) as u8,
            (16. + (56. - 32. * hue) * spot + light) as u8,
            (26. + (57. + 15. * hue) * spot + light) as u8,
            255,
        ];
    }
    let logo = crate::avatar_sheet::read_pose(
        &recordbyme::workspace_root().join("studio/assets/RES-Producer-128.png"),
    )
    .expect("load the application icon for the avatar preview");
    paint::image(
        &mut canvas,
        logo.as_ref().as_ref(),
        Rect::new(90., 66., 74., 74.),
    );
    let mut fonts = Fonts::default();
    let mut title = |name: &str, x: f32, y: f32, font_size: f32, color: &str| {
        let note = Annotation {
            content: name.to_owned(),
            style: TextStyle {
                font_size,
                color: color.into(),
                ..Default::default()
            },
            ..Default::default()
        };
        fonts.annotation(&mut canvas, &note, Rect::new(x - 215., y - 50., 430., 100.));
    };
    title("RES Producer", 345., 102., 48., "#f3f6ff");
    title("Avatar library", 960., 102., 52., "#f3f6ff");
    let first = page * PER_PAGE;
    title(
        &format!(
            "{:02} – {:02}    /    {}",
            first + 1,
            (first + PER_PAGE).min(LIBRARY.len()),
            LIBRARY.len()
        ),
        1695.,
        102.,
        39.,
        "#66eed2",
    );
    for (slot, character) in LIBRARY[first..].iter().take(PER_PAGE).enumerate() {
        title(character.name, center(slot), 766., 59., "#f5f7ff");
    }
    title(
        "Studio   /   Sources   /   Avatar",
        960.,
        914.,
        32.,
        "#abbdd6",
    );
    let page_count = LIBRARY.len().div_ceil(PER_PAGE);
    for i in 0..page_count {
        let c = if i == page { "#57edc7" } else { "#304059" };
        paint::panel(
            &mut canvas,
            Rect::new(
                965. - 55. * page_count as f32 + 110. * i as f32,
                982.,
                100.,
                8.,
            ),
            4.,
            paint::color(c),
        );
    }
    canvas
}

#[test]
#[ignore = "set STUDIO_SAMPLE_DIR to a new directory for a silent gallery MP4"]
fn export_avatar_reel() {
    let dir = rehearsal::sample_dir();
    let path = dir.join("RES Producer - Avatar library.mp4");
    let pages: Vec<_> = (0..LIBRARY.len().div_ceil(PER_PAGE)).map(stage).collect();
    let frames = PAGE_FRAMES * pages.len() as u64;
    rehearsal::render_clip(
        &path,
        Quality::new(1920, 1080, 30, 8000),
        frames,
        |frame| {
            let page = (frame / PAGE_FRAMES) as usize;
            let t = (frame % PAGE_FRAMES) as f32 / 30.;
            let mut canvas = pages[page].clone();
            for (slot, character) in LIBRARY[page * PER_PAGE..].iter().take(PER_PAGE).enumerate() {
                let index = page * PER_PAGE + slot;
                let time = t + slot as f32 * 0.62 + 0.24;
                let phase = time + index as f32 * 1.3;
                let pose = Pose {
                    x: 0.30 * (phase * 1.8).sin(),
                    y: 0.38 * (phase * 2.1).cos(),
                    yaw: 0.80 * (phase * 1.8).sin(),
                    pitch: 0.54 * (phase * 2.1).cos(),
                    roll: 0.17 * (phase * 2.45).sin(),
                    zoom: 0.10 * (phase * 1.46).cos(),
                };
                let voice = (phase * 2.3).sin().max(0.) * (phase * 10.).sin().abs();
                let character = Design::Character(character).render(pose, time, voice);
                paint::image(
                    &mut canvas,
                    character.as_ref(),
                    Rect::new(center(slot) - 222., 249., 444., 444.),
                );
            }
            into_pixels(canvas).bgra
        },
        &[],
    );
    let info = super::media::Info::probe(&path).unwrap();
    assert_eq!((info.width, info.height, info.audio_count), (1920, 1080, 0));
    let mut video = crate::foundation::decode::Track::video(&path).unwrap();
    let mut count = 0;
    while video.read().unwrap().is_some() {
        count += 1;
    }
    assert_eq!(count, frames);
}

/// Exercise the same artwork reader, animation, compositor and output path as
/// Studio. The optional APNG preserves the avatar's alpha before composition.
#[test]
#[ignore = "set STUDIO_SAMPLE_AVATAR and STUDIO_SAMPLE_DIR for a local preview"]
fn export_custom_avatar_preview() {
    use crate::{
        art::{BREATH_RATE, SIZE},
        avatar_sheet::Picture,
        scene::{Compositor, Placement, Program, Scene},
    };
    use std::f32::consts::TAU;
    const FRAMES: u32 = 117;
    let dir = rehearsal::sample_dir();
    let source = std::env::var_os("STUDIO_SAMPLE_AVATAR").expect("choose a local avatar");
    let design = Design::Picture(Picture::load(source.as_ref()).unwrap().into());
    let program = Program {
        scene: Scene::Together,
        avatar: true,
        placement: Placement {
            x: 0.05,
            y: 0.99,
            size: 0.75,
        },
        ..Default::default()
    };
    program.screen.set(crate::fixture::backdrop());
    let mut mixer = Compositor::default();
    let mut tmp = tempfile::NamedTempFile::new_in(&dir).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(tmp.as_file_mut()), SIZE, SIZE);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_animated(FRAMES, 0).unwrap();
    enc.set_frame_delay(1, 30).unwrap();
    let mut out = enc.write_header().unwrap();
    let path = dir.join("Scene.mp4");
    rehearsal::render_clip(
        &path,
        Quality::new(1280, 720, 30, 5000),
        u64::from(FRAMES),
        |index| {
            let frame = index as f32;
            let t = TAU * frame / FRAMES as f32;
            let pulse = |at: f32, w: f32| (-((frame - at) / w).powi(2)).exp();
            let tilt = 0.7 * (1.45 * t.sin()).tanh();
            let nod = pulse(36., 4.4) - 0.6 * pulse(43., 5.) + 0.7 * pulse(73., 3.6)
                - 0.4 * pulse(80., 4.5);
            let pose = Pose {
                x: 0.35 * tilt,
                y: 0.21 * nod,
                yaw: tilt,
                pitch: 0.28 * nod + 0.1 * (2. * t).sin(),
                roll: 0.086 * (2. * t).sin() - 0.053 * tilt,
                zoom: 0.022 * (1. - t.cos()),
            };
            let speech = 0.57 * pulse(13., 3.3)
                + 0.89 * pulse(21., 3.5)
                + 0.51 * pulse(30., 2.6)
                + 0.78 * pulse(39., 4.)
                + 0.9 * pulse(61., 3.6)
                + 0.46 * pulse(68., 2.5)
                + 0.81 * pulse(76., 3.5)
                + 0.49 * pulse(89., 2.5)
                + 0.68 * pulse(98., 3.8);
            // Loop one complete breath with the turn. Starting on the second
            // breath puts a blink between speech beats, away from the seam.
            let seconds = (TAU + t) / BREATH_RATE;
            let layer = design.render(pose, seconds, speech);
            let rgba: Vec<_> = layer
                .pixels()
                .iter()
                .flat_map(|p| {
                    let clear = p.demultiply();
                    [clear.red(), clear.green(), clear.blue(), clear.alpha()]
                })
                .collect();
            out.write_image_data(&rgba).unwrap();
            program.camera.set(into_pixels(layer));
            let scene = mixer.render(&program, 1280, 720).unwrap();
            if index == 13 {
                let mut rgba = scene.bgra.clone();
                for pixel in rgba.as_chunks_mut::<4>().0 {
                    pixel.swap(0, 2);
                }
                let mut still = tempfile::NamedTempFile::new_in(&dir).unwrap();
                image::write_buffer_with_format(
                    &mut still,
                    &rgba,
                    1280,
                    720,
                    image::ExtendedColorType::Rgba8,
                    image::ImageFormat::Png,
                )
                .unwrap();
                still.persist_noclobber(dir.join("Scene.png")).unwrap();
            }
            scene.bgra.clone()
        },
        &[],
    );
    out.finish().unwrap();
    tmp.persist_noclobber(dir.join("Transparent.apng")).unwrap();
    let mut video = crate::foundation::decode::Track::video(&path).unwrap();
    let mut count = 0;
    while video.read().unwrap().is_some() {
        count += 1;
    }
    assert_eq!(count, FRAMES);
}

/// Compare the illustration's neutral pose to the same pose with the three
/// synthetic samples in place. No webcam or personal artwork is read.
#[test]
#[ignore = "set STUDIO_SAMPLE_DIR to inspect Live face placement across the library"]
fn export_live_face_comparison() {
    use crate::{avatar_sheet::Picture, live_face::Features};
    let dir = rehearsal::sample_dir();
    let features = Features::demo(0.);
    let mut canvas = Pixmap::new(1500, 1640).unwrap();
    canvas.fill(tiny_skia::Color::from_rgba8(17, 27, 45, 255));
    for (index, item) in LIBRARY.iter().enumerate() {
        let builtin = Design::Character(item);
        let custom = Design::Picture(Picture::template(item).into());
        let frames = [
            builtin.render_live(Pose::default(), 0., item.layout, &features),
            custom.render_live(Pose::default(), 0., item.layout, &features),
        ];
        for (j, pix) in frames.iter().enumerate() {
            let left = (index % 5) as f32 * 300.;
            let top = (index / 5) as f32 * 410. + j as f32 * 204.;
            let width = if j == 0 { 207. } else { 264. };
            paint::image(
                &mut canvas,
                pix.as_ref(),
                Rect::new(
                    left + 150. - width * 0.5,
                    top + 103. - width * 0.5,
                    width,
                    width,
                ),
            );
        }
    }
    let mut out = tempfile::NamedTempFile::new_in(&dir).unwrap();
    image::write_buffer_with_format(
        &mut out,
        canvas.data(),
        canvas.width(),
        canvas.height(),
        image::ExtendedColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .unwrap();
    out.persist_noclobber(dir.join("Live-face.png")).unwrap();
}
