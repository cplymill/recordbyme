//! Opt-in real-time check using the same scene clock, encoder, MP4 writer
//! and source changes as the UI. No device, credential or network access.
use crate::{
    art::Design,
    avatar::into_pixels,
    encoder::Quality,
    engine::Engine,
    fixture::backdrop,
    scene::{Placement, Scene},
    tracking::Pose,
};
use std::{
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

/// Small independent interoperability samples are present only in the
/// source distribution. Tests never need another encoder installed.
pub fn fixture(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name);
    assert!(path.is_file(), "Missing fixture {name}");
    path
}

pub fn check_movie(file: &std::path::Path) {
    let mut video = crate::foundation::decode::Track::video(file).unwrap();
    let mut images = 0;
    while video.read().unwrap().is_some() {
        images += 1;
    }
    assert!(images > 0);
    let mut audio = crate::foundation::decode::Track::audio(file, 0).unwrap();
    let mut decoded = 0;
    while let Some((_, sample)) = audio.read().unwrap() {
        decoded += crate::foundation::bytes(&sample).unwrap().len()
    }
    assert!(decoded > 0);
}

pub fn samples(file: &std::path::Path) -> Vec<[i16; 2]> {
    let mut pcm = crate::edit::sound::Pcm::open(file, 0, 0.).unwrap();
    let mut samples = vec![];
    let mut batch = [[0.; 2]; 960];
    loop {
        let n = pcm.read(&mut batch).unwrap();
        samples.extend(
            batch[..n]
                .iter()
                .map(|p| p.map(|v| (v * 32768.).round() as i16)),
        );
        if n < batch.len() {
            break;
        }
        assert!(samples.len() < 48000 * 60, "Unexpectedly long fixture");
    }
    samples
}

pub(crate) fn render_clip(
    video: &std::path::Path,
    q: Quality,
    frames: u64,
    mut pixels: impl FnMut(u64) -> Vec<u8>,
    pcm: &[u8],
) {
    let audio = !pcm.is_empty();
    let mut stream =
        recordbyme::stream::Stream::new(crate::encoder::Codec::Cpu, q, audio.then_some(128))
            .unwrap();
    let tmp = tempfile::NamedTempFile::new_in(video.parent().unwrap())
        .expect("writable rehearsal directory");
    let mut writer =
        recordbyme::mp4::Writer::export(tmp.as_file().try_clone().unwrap(), q, audio, frames)
            .unwrap();
    let mut nv12 = vec![];
    for i in 0..frames {
        crate::input::convert(q.width, q.height, false, &pixels(i), &mut nv12).unwrap();
        for tag in stream.frame(&nv12, pcm).unwrap() {
            writer.push(&tag).unwrap()
        }
    }
    for tag in stream.finish().unwrap() {
        writer.push(&tag).unwrap()
    }
    writer.finish().unwrap();
    tmp.persist_noclobber(video)
        .expect("rehearsal output must be a new file");
}

pub fn sample_clip(video: &std::path::Path) {
    let mut pcm = vec![0; 2000 * 4];
    // Repeated short calibration markers let the tests distinguish the
    // soundtrack from silence and from the synthetic hot microphone.
    for start in [400, 1350] {
        for pair in &mut pcm.as_chunks_mut::<4>().0[start..start + 56] {
            let sample = 3200i16.to_le_bytes();
            *pair = [sample[0], sample[1], sample[0], sample[1]];
        }
    }
    render_clip(
        video,
        Quality::new(320, 180, 24, 800),
        19,
        |index| {
            let mut frame = [66, 40, 25, 255].repeat(320 * 180);
            for row in frame.as_chunks_mut::<{ 320 * 4 }>().0 {
                let start = index as usize * 14;
                row[start * 4..(start + 42) * 4].copy_from_slice(&[36, 210, 140, 255].repeat(42));
            }
            frame
        },
        &pcm,
    )
}

fn move_character(engine: &mut Engine, t: f32) {
    let transition = ((t - 1.) / 2.8).clamp(0., 1.);
    let smooth = transition * transition * (3. - 2. * transition);
    let pose = Pose {
        x: (t * 1.8).sin(),
        y: (t * 2.).sin() * 0.52,
        roll: (t * 2.2).sin() * 0.18,
        yaw: (t * 2.5).sin() * 0.84,
        pitch: (t * 2.1).cos() * 0.6,
        zoom: (t * 2.).sin() * 0.06,
    };
    let character = if t < 4. || t >= 8. {
        Design::default()
    } else {
        Design::Character(&crate::art::LIBRARY[1])
    };
    let voice = (t * 9.).sin().max(0.) * (t * 1.5).cos().abs();
    engine
        .program
        .camera
        .set(into_pixels(character.render(pose, t, voice)));
    engine.program.placement = Placement {
        x: 0.965 - 0.89 * smooth,
        y: 0.93 - 0.71 * (smooth * std::f32::consts::PI).sin(),
        size: 0.36 + smooth * 0.18,
    };
    let scene = if (5.0..6.65).contains(&t) {
        Scene::Camera
    } else if (6.65..8.0).contains(&t) {
        Scene::Break
    } else {
        Scene::Together
    };
    if engine.program.scene != scene {
        engine.switch(scene);
    }
}

fn finish_rehearsal(engine: &mut Engine) {
    let preset = engine.quality;
    let codec = engine.codec;
    let start = Instant::now();
    let missed = engine.dropped();
    engine.stop_recording();
    while engine.active() && start.elapsed() < Duration::from_secs(24) {
        engine.sync();
        thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !engine.active() && engine.notice.is_none(),
        "{:?}",
        engine.notice
    );
    let path = engine.last.as_ref().unwrap();
    println!(
        "{} {} skipped {} frames. {}",
        preset.label(),
        codec.name(),
        missed,
        path.display()
    );
    check_movie(path);
}

pub(crate) fn sample_dir() -> PathBuf {
    let dir = PathBuf::from(
        std::env::var_os("STUDIO_SAMPLE_DIR").expect("Set STUDIO_SAMPLE_DIR to a writable folder"),
    );
    assert!(
        dir.is_dir(),
        "STUDIO_SAMPLE_DIR must be an existing scratch directory"
    );
    dir
}

#[test]
#[ignore = "set STUDIO_SAMPLE_DIR to save two synthetic MP4s and measure frame skips"]
fn local_full_size_rehearsal() {
    let codec = crate::encoder::detect(Quality::PRESETS[3]);
    for preset in [Quality::PRESETS[0], Quality::PRESETS[3]] {
        let mut engine = Engine::new(sample_dir());
        engine.codec = codec;
        engine.quality = preset;
        engine.program.screen.set(backdrop());
        engine.program.avatar = true;
        move_character(&mut engine, 0.);
        engine.start_recording();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(9) {
            let at = Instant::now();
            move_character(&mut engine, start.elapsed().as_secs_f32());
            engine.sync();
            assert!(engine.notice.is_none(), "{:?}", engine.notice);
            thread::sleep(Duration::from_millis(32).saturating_sub(at.elapsed()));
        }
        finish_rehearsal(&mut engine);
    }
}

#[test]
#[ignore = "run export_sample_scenes first, then use the same STUDIO_SAMPLE_DIR"]
fn full_size_clip_rehearsal() {
    let dir = sample_dir();
    let mut engine = Engine::new(dir.clone());
    engine.codec = crate::encoder::detect(Quality::PRESETS[3]);
    engine.quality = Quality::PRESETS[3];
    engine.program.screen.set(backdrop());
    engine.program.avatar = true;
    let cards = std::sync::Arc::make_mut(&mut engine.program.cards);
    cards.starting.file = Some(dir.join("Starting-soon.mp4"));
    cards.away.file = Some(dir.join("Be-right-back.mp4"));
    engine.switch(Scene::Starting);
    let init = Instant::now();
    while !engine.can_start() {
        assert!(init.elapsed() < Duration::from_secs(10));
        thread::sleep(Duration::from_millis(5));
        engine.sync();
    }
    assert_eq!(engine.program.card_sound(), "Clip audio only");
    engine.start_recording();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(38) {
        let at = Instant::now();
        let t = start.elapsed().as_secs_f32();
        if (6.0..12.5).contains(&t) {
            move_character(&mut engine, t - 6.);
        } else if t >= 12.5 && engine.program.scene != Scene::Break {
            engine.switch(Scene::Break);
        }
        engine.sync();
        assert!(engine.notice.is_none(), "{:?}", engine.notice);
        thread::sleep(Duration::from_millis(24).saturating_sub(at.elapsed()));
    }
    assert_eq!(engine.program.card_sound(), "Clip audio only");
    finish_rehearsal(&mut engine);
}

#[test]
#[ignore = "set STUDIO_SAMPLE_DIR to an empty directory for two clips with silent audio tracks"]
fn export_sample_scenes() {
    use crate::cards::{Animation, Card};
    let directory = sample_dir();
    for (scene, name) in [
        (Scene::Starting, "Starting-soon"),
        (Scene::Break, "Be-right-back"),
    ] {
        let animation = Animation::new(scene, &Card::for_scene(scene), scene.title());
        let output = directory.join(format!("{name}.mp4"));
        render_clip(
            &output,
            Quality::new(1280, 720, 30, 5000),
            720,
            |frame| animation.at((frame % 180) as f32 / 30.).bgra.clone(),
            &[0; 1600 * 4],
        );
        check_movie(&output);
        println!("Created {}", output.display());
    }
}

/// Compare release builds on the same machine. No threshold depends on the
/// machine's speed. Every source is generated locally and no file is saved.
#[test]
#[ignore = "measure portrait animation and composition with a changing foreground"]
fn avatar_frame_cost() {
    use crate::{
        avatar_sheet::Picture,
        scene::{AvatarBackground, BackgroundImage, Compositor, Program},
    };
    use std::{hint::black_box, sync::Arc};

    fn measure(name: &str, mut frame: impl FnMut(usize)) {
        let mut times = Vec::with_capacity(180);
        for i in 0..192 {
            let start = Instant::now();
            frame(i);
            if i >= 12 {
                times.push(start.elapsed().as_micros());
            }
        }
        times.sort_unstable();
        println!("{name}  median {} us  p95 {} us", times[90], times[170]);
    }
    let mut picture = Picture::template(&crate::art::LIBRARY[4]);
    picture.portrait = picture.layout;
    let design = Design::Picture(Arc::new(picture));
    let render = |i: usize| {
        let t = i as f32 / 30.;
        let pose = Pose {
            yaw: 0.75 * t.sin(),
            roll: 0.18 * (2. * t).sin(),
            pitch: 0.36 * (3. * t).cos(),
            ..Default::default()
        };
        into_pixels(design.render(pose, t, (9. * t).sin().max(0.)))
    };
    measure("portrait", |i| {
        black_box(render(i));
    });
    let frames = [Arc::new(render(0)), Arc::new(render(8))];
    let mut program = Program {
        avatar: true,
        background: AvatarBackground::Picture(Arc::new(BackgroundImage::new(&backdrop()).unwrap())),
        ..Default::default()
    };
    program.screen.set(backdrop());
    for (name, scene, w, h) in [
        ("overlay 1080p", Scene::Together, 1920, 1080),
        ("overlay 720p", Scene::Together, 1280, 720),
        ("solo 720p", Scene::Camera, 1280, 720),
        ("solo 1080p", Scene::Camera, 1920, 1080),
    ] {
        let mut mixer = Compositor::default();
        program.scene = scene;
        measure(name, |i| {
            program.camera.show(frames[i % 2].clone());
            black_box(mixer.render(&program, w, h).unwrap());
        });
    }
}
