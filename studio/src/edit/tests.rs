use super::{media::*, model::*, project::*, timeline::*};
use crate::rehearsal::fixture;
use serde_json::json;
use std::{fs, path::Path};

pub fn sample(dir: &Path) -> std::path::PathBuf {
    let video = dir.join("My clip – 001.mp4");
    super::verify::sample(&video, crate::encoder::Quality::new(320, 180, 30, 700), 60).unwrap();
    video
}

#[test]
fn legacy_fields_and_extra_properties_survive() {
    let raw = json!({
        "version":1,"videoPath":"movie.mp4","projectId":"sample","plugin":{"enabled":true},
        "editor":{"padding":40,"showBlur":true,"cursorStyle":"mono","cursorClickEffect":"burst",
            "webcam":{"size":50,"corner":"top-left","vendor":9},
            "annotationRegions":[{"id":"note-1","type":"text","startMs":100,"endMs":2100,"textContent":"Notes","colorSpace":"p3"}],
            "trimRegions":[{"id":"trim-1","startMs":1200,"endMs":2100}],
            "audioRegions":[{"id":"a","audioPath":"speech.wav","startMs":80,"endMs":500,"volume":0.5,"normalize":true,"unknown":3}],
            "customProperty":"keep","mp4FrameRate":60}
    });
    let mut project = Project::decode(raw).unwrap();
    let e = &mut project.editor;
    e.initialize(3000.).unwrap();
    assert_eq!(e.clip_regions.len(), 2);
    assert_eq!(e.webcam.position_preset, "top-left");
    assert_eq!(e.webcam.width, 50.);
    assert_eq!(e.padding.bottom, 40.);
    assert_eq!(e.pointer.cursor_click_effect, "echo");
    assert_eq!(e.pointer.cursor_style, "tahoe-inverted");
    assert_eq!(e.output.mp4_frame_rate, 60);
    assert_eq!(e.background_blur, 2.);
    assert_eq!(e.audio_regions[0].gain.level(), 0.675);
    assert_eq!(e.annotation_regions[0].value(), "Notes");
    let saved: serde_json::Value = serde_json::from_slice(&project.encode(3000.).unwrap()).unwrap();
    assert_eq!(saved["version"], 2);
    assert_eq!(saved["projectId"], "sample");
    assert_eq!(saved["plugin"]["enabled"], true);
    let edit = &saved["editor"];
    assert_eq!(edit["customProperty"], "keep");
    assert_eq!(edit["audioRegions"][0]["unknown"], 3);
    assert_eq!(edit["annotationRegions"][0]["colorSpace"], "p3");
    assert_eq!(edit["webcam"]["vendor"], 9);
    assert_eq!(edit["mp4FrameRate"], 60);
    assert_eq!(edit["cursorClickEffect"], "echo");
    let mut reopened = Project::decode(saved).unwrap();
    reopened.editor.initialize(3000.).unwrap();
    assert_eq!(reopened.editor.clip_regions, project.editor.clip_regions);
}

#[test]
fn only_an_unedited_legacy_full_take_grows_to_the_final_duration() {
    let project = Project::decode(json!({
        "version":2,"videoPath":"recording.mp4","editor":{
            "autoFullTrackClipId":"auto","autoFullTrackClipEndMs":1800,
            "clipRegions":[{"id":"auto","startMs":0,"endMs":1800,"speed":1}]
        }
    }))
    .unwrap();
    let mut e = project.editor.clone();
    e.initialize(3000.).unwrap();
    assert_eq!(e.last_ms(), 3000.);
    let mut split = project.editor.clone();
    split.clip_regions.push(Clip {
        span: Span::new("second", 1800., 2200.),
        ..Default::default()
    });
    split.initialize(3000.).unwrap();
    assert_eq!(split.clip_regions[0].span.end_ms, 1800.);
    let mut saved = project.clone();
    saved.editor = e;
    let mut reopened =
        Project::decode(serde_json::from_slice(&saved.encode(3000.).unwrap()).unwrap()).unwrap();
    reopened.editor.initialize(4000.).unwrap();
    assert_eq!(reopened.editor.last_ms(), 3000.);
    for (id, end, offset, speed) in [
        ("other", 1800., 0., 1.),
        ("auto", 1700., 0., 1.),
        ("auto", 1800., 30., 1.),
        ("auto", 1800., 0., 0.75),
    ] {
        let mut e = project.editor.clone();
        e.clip_regions[0].span.id = id.into();
        e.clip_regions[0].span.end_ms = end;
        e.clip_regions[0].source_start_ms = Some(offset);
        e.clip_regions[0].speed = speed;
        e.initialize(3000.).unwrap();
        assert_eq!(e.last_ms(), end);
    }
}

#[test]
fn pan_and_zoom_tuning_roundtrip_and_act_on_separate_movements() {
    use super::motion::{Camera, Rect};
    let mut project = Project::decode(json!({
        "version":2,"videoPath":"movie.mp4","editor":{
            "zoomMotionBlur":1.0,"zoomTemporalMotionBlur":0.,
            "zoomMotionBlurTuning":{"panVelocityThreshold":200,
            "zoomVelocityThreshold":0.2,"maxDirectionalBlurPx":41.8,
            "maxRadialBlurStrength":1.25,"zoomSafeZoneRadiusPx":17}
        }
    }))
    .unwrap();
    project.editor.initialize(3000.).unwrap();
    let a = Camera {
        cx: 0.5,
        cy: 0.5,
        scale: 2.,
    };
    let target = Rect::canvas([1920, 1080]);
    let m = &project.editor.motion;
    let shutter = |b| m.shutter_ms(a, b, target, 30.);
    assert_eq!(shutter(a), 0.);
    assert_eq!(shutter(Camera { cx: 0.501, ..a }), 0.);
    assert_eq!(shutter(Camera { scale: 2.001, ..a }), 0.);
    let pan = shutter(Camera { cx: 0.51, ..a });
    assert!((pan - 1000. / 60.).abs() < 0.01);
    let zoom = shutter(Camera {
        cx: 0.51,
        scale: 2.1,
        ..a
    });
    assert!((zoom - pan * 1.25).abs() < 0.01);
    let raw: serde_json::Value = serde_json::from_slice(&project.encode(3000.).unwrap()).unwrap();
    assert_eq!(
        raw["editor"]["zoomMotionBlurTuning"]["zoomSafeZoneRadiusPx"],
        17
    );
    let decoded = Project::decode(raw).unwrap();
    assert_eq!(&decoded.editor.motion, m);
}

#[test]
fn older_codec_preferences_keep_automatic_software_fallback() {
    for (choice, expected) in [
        ("webcodecs", "auto"),
        ("breeze", "auto"),
        ("auto", "auto"),
        ("cpu", "cpu"),
        ("amf", "amf"),
        ("nvenc", "nvenc"),
        ("qsv", "qsv"),
    ] {
        let p = Project::decode(json!({
            "version":2,"videoPath":"movie.mp4","editor":{
                "exportBackendPreference":choice,
                "exportPipelineModel":"legacy",
                "zoomMotionBlurTuning":null
            }
        }))
        .unwrap();
        assert_eq!(p.editor.output.export_backend_preference, expected);
        assert_eq!(p.editor.output.export_pipeline_model, "legacy");
        assert_eq!(
            p.editor.motion.zoom_motion_blur_tuning,
            BlurTuning::default()
        );
    }
}

#[test]
fn rejects_invalid_project_and_constrains_crop() {
    for raw in [
        json!({"videoPath":"movie.mp4","editor":{}}),
        json!({"version":2,"videoPath":" ","editor":{}}),
        json!({"version":3,"videoPath":"a","editor":{}}),
    ] {
        assert!(Project::decode(raw).is_err());
    }
    let mut e = Edit::default();
    e.trim_regions.push(Span::new("bad", 0., 2000.));
    assert!(e.initialize(2000.).is_err());
    let mut c = Crop {
        x: 10.,
        y: -2.,
        width: 50.,
        height: 0.,
    };
    c.constrain();
    assert!(c.x + c.width <= 1. && c.height > 0. && c.y == 0.);
}

#[test]
fn clock_skips_deleted_content_and_maps_captions() {
    let mut e = Edit::default();
    e.initialize(5000.).unwrap();
    e.split(Item::Video(0), 1500.).unwrap();
    e.split(Item::Video(1), 3200.).unwrap();
    e.delete(Item::Video(1)).unwrap();
    let map = Map::new(&e);
    assert_eq!(map.duration, 3300.);
    assert_eq!(map.at_output(1500.).source, 3200.);
    assert_eq!(map.at_timeline(2000.).output, 1500.);
    assert_eq!(map.at_output(3299.).timeline, 4999.);
    let cues = map.project_cues(&[
        Cue {
            span: Span::new("c", 1200., 3500.),
            ..Default::default()
        },
        Cue {
            span: Span::new("cut", 1800., 2050.),
            ..Default::default()
        },
    ]);
    assert_eq!(cues.len(), 1);
    assert_eq!(cues[0].span, Span::new("c", 1200., 1800.));
    e.delete(Item::Video(0)).unwrap();
    assert!(e.delete(Item::Video(0)).is_err());
}

#[test]
fn split_after_speed_change_retains_source_and_audio() {
    let mut p = Project {
        video_path: "test.mp4".into(),
        ..Default::default()
    };
    let e = &mut p.editor;
    e.initialize(6000.).unwrap();
    e.add_cue(2000., "A cue".into()).unwrap();
    e.retime(0, 2.).unwrap();
    e.split(Item::Video(0), 1200.).unwrap();
    assert_eq!(e.auto_captions[0].span.start_ms, 1000.);
    assert_eq!(e.clip_regions[1].source_start(), 2400.);
    assert!(e.retime(0, 0.5).is_err());
    let tracks = [Track {
        id: "mic".into(),
        label: "Voice".into(),
        path: "mic.wav".into(),
        stream: 0,
        ..Default::default()
    }];
    e.detach(1, &tracks).unwrap();
    assert!(e.audio_regions[0].voice());
    assert_eq!(e.audio_regions[0].source_offset_ms, 2400.);
    e.split(Item::Audio(0), 1500.).unwrap();
    assert_eq!(e.audio_regions[1].source_offset_ms, 3000.);
    let v = serde_json::from_slice(&p.encode(6000.).unwrap()).unwrap();
    let mut reloaded = Project::decode(v).unwrap();
    reloaded.editor.initialize(6000.).unwrap();
    assert_eq!(reloaded.editor.auto_captions, p.editor.auto_captions);
    assert_eq!(Map::new(&reloaded.editor).at_output(2400.).source, 4800.);
}

#[test]
fn unrepresentable_windows_paths_cannot_open_a_different_file() {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut name: Vec<u16> = r"C:\sample\clip-".encode_utf16().collect();
    name.push(0xd800);
    name.extend(".mp4".encode_utf16());
    let path = std::path::PathBuf::from(OsString::from_wide(&name));
    assert!(matches!(Document::open(&path,None),Err(message) if message.contains("Unicode")));
}

#[test]
fn video_to_project_and_back() {
    let tmp = tempfile::tempdir().unwrap();

    let video = sample(tmp.path());
    fs::write(
        cursor_path(&video),
        r#"{"version":2,"samples":[{"timeMs":333,"cx":0.2,"cy":0.9,"interactionType":"click"}]}"#,
    )
    .unwrap();
    fs::write(
        video.with_extension("res-session.json"),
        r#"{"version":2,"webcamFileName":"cam.mp4","timeOffsetMs":80}"#,
    )
    .unwrap();
    fs::copy(&video, tmp.path().join("cam.mp4")).unwrap();
    let mut doc = Document::open(&video, None).unwrap();
    assert_eq!(doc.source.info.width, 320);
    assert_eq!(doc.source.info.height, 180);
    assert_eq!(doc.source.info.fps, 30.);
    assert_eq!(doc.source.cursor.len(), 1);
    assert_eq!(doc.source.tracks[0].id, "mixed");
    assert!(doc.source.uses_file(&doc.project.editor, &video));
    assert!(doc.project.editor.webcam.enabled);
    assert_eq!(doc.project.editor.webcam.time_offset_ms, 80.);
    let mut decoder = Decoder::new(&video, [160, 90], &doc.source.info);
    let first = decoder.frame(0.).unwrap().to_vec();
    assert_eq!(first.len(), 160 * 90 * 4);
    assert_ne!(decoder.frame(1600.).unwrap(), first);
    assert_eq!(decoder.frame(0.).unwrap(), first);
    doc.project.editor.split(Item::Video(0), 1000.).unwrap();
    let icon = tmp.path().join("Pointer.PNG");
    image::RgbaImage::new(16, 16).save(&icon).unwrap();
    doc.project.editor.pointer.cursor_style = "Pointer.PNG".into();
    let path = tmp.path().join("Test.resproj");
    doc.save(&path).unwrap();
    doc.project.editor.delete(Item::Video(0)).unwrap();
    doc.save(&path).unwrap();
    let reopened = Document::open(&path, None).unwrap();
    assert_eq!(reopened.project.editor.clip_regions[0].span.start_ms, 1000.);
    assert_eq!(
        Path::new(&reopened.project.editor.pointer.cursor_style),
        icon
    );
    assert!(reopened.source.uses_file(&reopened.project.editor, &icon));
    assert_eq!(reopened.source.video, video);
}

#[test]
fn split_before_or_after_detaching_preserves_both_source_tracks() {
    let tmp = tempfile::tempdir().unwrap();

    let video = sample(tmp.path());
    let doc = Document::open(&video, None).unwrap();
    let tracks = ["system", "mic"].map(|id| Track {
        id: id.into(),
        label: id.into(),
        path: video.clone(),
        stream: 0,
        ..Default::default()
    });
    let mut project = doc.project.clone();
    let e = &mut project.editor;
    e.detach(0, &tracks).unwrap();
    e.audio_regions[1].gain.volume = 0.82;
    e.split(Item::Video(0), 500.).unwrap();
    e.split(Item::Video(1), 1300.).unwrap();
    assert_eq!(e.audio_regions.len(), 6);
    assert_eq!(
        e.audio_regions
            .iter()
            .map(|a| &a.span.id)
            .collect::<std::collections::HashSet<_>>()
            .len(),
        6
    );
    e.delete(Item::Video(1)).unwrap();
    e.retime(1, 2.).unwrap();
    e.set_range(Item::Video(1), 1420., 1600., false).unwrap();
    assert_eq!(e.audio_regions.len(), 4);
    for (i, a) in e.audio_regions.iter().enumerate() {
        let side = i % 2;
        let clip = &e.clip_regions[side];
        assert_eq!(a.extra["recordingClipId"], clip.span.id);
        assert_eq!(a.span.start_ms, clip.span.start_ms);
        assert_eq!(a.span.end_ms, clip.span.end_ms);
        assert_eq!(a.gain.volume, if i < 2 { 1. } else { 0.82 });
        assert_eq!(a.voice(), i >= 2);
        assert_eq!(a.source_offset_ms, if side == 0 { 0. } else { 1540. });
        assert_eq!(a.speed, if side == 0 { 1. } else { 2. });
    }
    let expected = e.audio_regions.clone();
    let mut p =
        Project::decode(serde_json::from_slice(&project.encode(2000.).unwrap()).unwrap()).unwrap();
    p.editor.initialize(2000.).unwrap();
    assert_eq!(p.editor.audio_regions, expected);
    let mut mix = super::mix::Mixer::new(&doc.source, &p.editor, 0.).unwrap();
    let mut size = 0;
    while let Some(block) = mix.block().unwrap() {
        size += block.len();
    }
    assert_eq!(size, (500 + 180) * 48 * 4);
    // A separately positioned mic clip is not removed with its old parent.
    p.editor
        .set_range(Item::Audio(3), 160., 340., true)
        .unwrap();
    p.editor.delete(Item::Video(1)).unwrap();
    assert_eq!(p.editor.audio_regions.len(), 3);
    let moved = &p.editor.audio_regions[2];
    assert_eq!(moved.source_offset_ms, 1540.);
    assert!(!moved.extra.contains_key("recordingClipId"));
    assert_eq!(moved.span.start_ms, 160.);
}

#[test]
fn portrait_vfr_seeks_hold_the_same_picture_before_and_after_export() {
    let tmp = tempfile::tempdir().unwrap();
    let video = fixture("portrait.mp4");
    let mut doc = Document::open(&video, None).unwrap();
    let e = &mut doc.project.editor;
    e.output.export_backend_preference = "cpu".into();
    e.wallpaper = "#1d2128".into();
    let output = tmp.path().join("final.mp4");
    for path in [&video, &output] {
        let info = Info::probe(path).unwrap();
        assert_eq!([info.width, info.height], [90, 160]);
        assert!((info.duration - 4000.).abs() < 1., "{path:?} {info:?}");
        assert_eq!(info.fps, 30.);
        let mut video = Decoder::new(path, [90, 160], &info);
        let held = video.frame(1000.).unwrap().to_vec();
        video.frame(1400.).unwrap();
        let middle = video.frame(1600.).unwrap().to_vec();
        let last = video.frame(1999.).unwrap().to_vec();
        let moving = video.frame(2000.).unwrap().to_vec();
        // The source must repeat exactly. The lossy H.264 encode can vary
        // slightly between repeated pictures, but the cut must stay at 2 s.
        let distance = |frame: &[u8]| -> usize {
            frame
                .iter()
                .zip(&held)
                .map(|(&a, &b)| usize::from(a.abs_diff(b)))
                .sum()
        };
        let drift = distance(&middle).max(distance(&last));
        if path != &output {
            assert_eq!(drift, 0);
        }
        assert!(
            distance(&moving) > (4 * drift).max(moving.len()),
            "cut = {}, drift = {drift}",
            distance(&moving)
        );
        video.frame(3999.).unwrap();
        assert!(video.frame(1600.).unwrap() == middle);
        assert!(video.frame(1999.).unwrap() == last);
        assert!(video.frame(2000.).unwrap() == moving);
        if path != &output {
            super::export::export(&doc.source, e, &output, &super::job::Progress::default())
                .unwrap();
        }
    }
}

#[test]
fn delayed_pcm_respects_container_timestamps_at_start_and_after_seeking() {
    // The left channel contains one marker 100 ms into a PCM track delayed by 600 ms.
    let video = fixture("delayed.mov");
    let mut doc = Document::open(&video, None).unwrap();
    let e = &mut doc.project.editor;
    let peaks = super::peaks::extract(&(video, 0), &Default::default()).unwrap();
    assert_eq!(peaks.level(0., 600.), 0.);
    assert!(peaks.level(680., 40.) > 0.);
    for seek in [0, 400, 640, 710] {
        let mut mix = super::mix::Mixer::new(&doc.source, e, seek as f64).unwrap();
        let mut bytes = vec![];
        while let Some(block) = mix.block().unwrap() {
            bytes.extend(block)
        }
        let marker = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .position(|frame| frame[1] != 0);
        assert_eq!(marker, 700usize.checked_sub(seek).map(|t| t * 48));
        assert_eq!(bytes.len(), (2000 - seek) * 48 * 4);
    }
}

#[test]
fn fractional_mkv_seeks_match_continuous_playback() {
    let file = fixture("fractional.mkv");
    let info = Info::probe(&file).unwrap();
    let mut decoder = Decoder::new(&file, [160, 90], &info);
    let time = |i| f64::from(i) * 1000. / info.fps;
    let frames: Vec<_> = (0..120)
        .map(|i| decoder.frame(time(i)).unwrap().to_vec())
        .collect();
    assert!(frames.windows(2).all(|p| p[0] != p[1]));
    assert!(decoder.frame(5600.).is_err());
    for i in [38, 54, 29, 101, 119, 13] {
        assert!(
            decoder.frame(time(i)).unwrap() == frames[i as usize],
            "seek frame {i}"
        );
    }
}

#[test]
fn locating_a_moved_recording_reconnects_only_its_own_files() {
    let tmp = tempfile::tempdir().unwrap();

    let dir = tmp.path().join("new");
    fs::create_dir(&dir).unwrap();
    let video = sample(&dir);
    let camera = dir.join("view-webcam.mp4");
    fs::copy(&video, &camera).unwrap();
    fs::write(video.with_extension("res-session.json"),
        r#"{"version":2,"webcamFileName":"view-webcam.mp4","timeOffsetMs":42,"expectedTracks":1,"embeddedAudio":"mix"}"#).unwrap();
    let mic = video.with_extension("mic.wav");
    let mut writer = crate::wave::Writer::new(&dir).unwrap();
    writer.append(&vec![0u8; 2 * 48000 * 4]).unwrap();
    writer.finish().unwrap().persist(&mic).unwrap();
    let old = tmp.path().join("old");
    let original = old.join(video.file_name().unwrap());
    let other = tmp.path().join("other").join(mic.file_name().unwrap());
    let mut project = Project {
        video_path: original.to_string_lossy().into_owned(),
        ..Default::default()
    };
    let e = &mut project.editor;
    e.initialize(2000.).unwrap();
    e.webcam.source_path = Some(old.join("view-webcam.mp4").to_string_lossy().into_owned());
    e.webcam.enabled = true;
    e.webcam.time_offset_ms = 112.;
    e.detach(
        0,
        &[
            Track {
                id: "mixed".into(),
                label: "Original".into(),
                path: original.clone(),
                stream: 0,
                ..Default::default()
            },
            Track {
                id: "mic".into(),
                label: "Mic".into(),
                path: original.with_extension("mic.wav"),
                stream: 0,
                ..Default::default()
            },
        ],
    )
    .unwrap();
    e.split(Item::Video(0), 850.).unwrap();
    e.add_audio(Audio {
        span: Span::new("", 0., 1000.),
        audio_path: other.to_string_lossy().into_owned(),
        ..Default::default()
    });
    let path = tmp.path().join("old.legacy");
    let bytes = project.encode(2000.).unwrap();
    fs::write(&path, &bytes).unwrap();
    assert!(Document::open(&path, None).is_err());
    let mut doc = Document::open(&path, Some(&video)).unwrap();
    assert_eq!(doc.warnings.len(), 1);
    let e = &mut doc.project.editor;
    assert_eq!(e.webcam.source_path.as_deref(), camera.to_str());
    assert_eq!(e.webcam.time_offset_ms, 112.);
    assert_eq!(e.audio_regions.len(), 5);
    for (before, after) in project.editor.audio_regions.iter().zip(&e.audio_regions) {
        let expected = if before.is_microphone {
            &mic
        } else if Path::new(&before.audio_path) == original {
            &video
        } else {
            &other
        };
        assert_eq!(after.span, before.span);
        assert_eq!(after.source_offset_ms, before.source_offset_ms);
        assert_eq!(Path::new(&after.audio_path), expected);
    }
    assert!(super::mix::Mixer::new(&doc.source, e, 0.).is_err());
    e.relink_audio(4, &mic, &Info::probe(&mic).unwrap())
        .unwrap();
    let copy = tmp.path().join("moved.resproj");
    doc.save(&copy).unwrap();
    let opened = Document::open(&copy, None).unwrap();
    assert!(opened.warnings.is_empty());
    let mut mixer = super::mix::Mixer::new(&opened.source, &opened.project.editor, 0.).unwrap();
    assert!(mixer.block().unwrap().is_some());
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn audio_relink_validates_every_cut_before_updating_paths() {
    let mut edit = Edit::default();
    edit.initialize(3000.).unwrap();
    edit.add_audio(Audio {
        span: Span::new("", 0., 2000.),
        audio_path: "old.wav".into(),
        ..Default::default()
    });
    edit.split(Item::Audio(0), 800.).unwrap();
    edit.audio_regions[1].stream = 1;
    let old = edit.clone();
    let new = Path::new(r"D:\Moved\new.mkv");
    let mut info = Info {
        duration: 3000.,
        audio_count: 1,
        ..Default::default()
    };
    assert!(edit.relink_audio(0, new, &info).is_err());
    assert_eq!(edit, old);
    info.audio_count = 2;
    info.duration = 700.;
    assert!(edit.relink_audio(0, new, &info).is_err());
    assert_eq!(edit, old);
    info.duration = 2800.;
    edit.relink_audio(0, new, &info).unwrap();
    for (i, a) in edit.audio_regions.iter().enumerate() {
        assert_eq!(a.audio_path, new.to_str().unwrap());
        assert_eq!(a.source_duration_ms, Some(2800.));
        assert_eq!(a.source_offset_ms, i as f64 * 800.);
        assert_eq!(a.stream, i);
        assert_eq!(a.span, old.audio_regions[i].span);
    }
}

#[test]
fn imports_legacy_speech_roles_without_changing_explicit_track_types() {
    let doc = Project::decode(
        json!({"version":1,"videoPath":"test.mp4","editor":{"audioRegions":[
            {"audioPath":r"C:\Edits\Narration-Fa01-4a.wav"},
            {"audioPath":"./microphone-239c-d512.wav"},
            {"audioPath":"dir/video.mic.webm"},
            {"audioPath":"./narration-session.wav"},
            {"audioPath":"./video.mic.wav","isMicrophone":false},
            {"audioPath":"./soundtrack.wav"}
        ]}}),
    )
    .unwrap();
    let sounds = &doc.editor.audio_regions;
    assert!(sounds[0].is_voice_over);
    assert!(sounds[1].is_microphone && sounds[2].is_microphone);
    assert!(sounds[3..].iter().all(|a| !a.voice()));
}

#[test]
fn legacy_companion_offsets_match_after_cuts_detaching_reopen_and_export() {
    use super::{export::export, job::Progress, mix::Mixer};
    let tmp = tempfile::tempdir().unwrap();

    let video = sample(tmp.path());
    let pcm = |s: &Source, e: &Edit, ms: f64| {
        let mut mix = Mixer::new(s, e, ms).unwrap();
        let mut data = vec![];
        while let Some(part) = mix.block().unwrap() {
            data.extend(
                part.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|p| i16::from_le_bytes([p[0], p[1]])),
            );
        }
        data
    };
    for (name, delay, sample) in [("system", 400, 18000i16), ("mic", 900, -15000i16)] {
        let path = video.with_extension(format!("{name}.wav"));
        let mut writer = crate::wave::Writer::new(tmp.path()).unwrap();
        let mut bytes = vec![0; 48000 * 4];
        for offset in [100, 550] {
            let start = offset * 48 * 4;
            bytes[start..start + 4 * 48 * 12]
                .copy_from_slice(&sample.to_le_bytes().repeat(2 * 48 * 12));
        }
        writer.append(&bytes).unwrap();
        writer.finish().unwrap().persist(path).unwrap();
        fs::write(
            video.with_extension(format!("{name}.wav.json")),
            format!("\u{feff}{{\"startDelayMs\":{delay}}}"),
        )
        .unwrap();
    }
    let mut doc = Document::open(&video, None).unwrap();
    let s = &doc.source;
    assert_eq!(s.tracks.len(), 2);
    assert_eq!(s.tracks[0].start_delay_ms, 400.);
    assert_eq!(s.tracks[1].start_delay_ms, 900.);
    let e = &mut doc.project.editor;
    e.output.export_backend_preference = "cpu".into();
    e.output.mp4_frame_rate = 60;
    let original = pcm(s, e, 0.);
    assert_eq!(original.len(), 96000);
    assert_eq!(original[..500 * 48].iter().filter(|&&x| x != 0).count(), 0);
    assert!(original[500 * 48] > 17000 && original[1000 * 48] < -14000);
    assert!(original[950 * 48] > 17000 && original[1450 * 48] < -14000);
    assert!(original[750 * 48..] == pcm(s, e, 750.));
    let peaks = super::peaks::extract(&(s.tracks[0].path.clone(), 0), &Default::default()).unwrap();
    assert_eq!(peaks.level(-400., 300.), 0.);
    assert!(peaks.level(100., 15.) > 0.4);
    let mut partial = e.clone();
    partial.split(Item::Video(0), 700.).unwrap();
    partial.detach(0, &s.tracks).unwrap();
    assert_eq!(partial.audio_regions.len(), 1);
    assert!(!partial.audio_regions[0].is_microphone);
    assert_eq!(partial.audio_regions[0].span.start_ms, 400.);
    assert_eq!(partial.audio_regions[0].span.end_ms, 700.);
    assert_eq!(pcm(s, &partial, 0.), original);
    e.split(Item::Video(0), 200.).unwrap();
    let before = e.clone();
    assert!(e.detach(0, &s.tracks).is_err());
    assert_eq!(*e, before);
    e.delete(Item::Video(0)).unwrap();
    assert!(pcm(s, e, 0.) == original[200 * 48..]);
    let mut retimed = e.clone();
    retimed.retime(0, 2.).unwrap();
    retimed.detach(0, &s.tracks).unwrap();
    assert_eq!(retimed.audio_regions[0].span.start_ms, 300.);
    assert_eq!(retimed.audio_regions[1].span.start_ms, 550.);
    assert_eq!(retimed.audio_regions[1].span.end_ms, 1050.);
    e.detach(0, &s.tracks).unwrap();
    assert_eq!(e.audio_regions[0].span.start_ms, 400.);
    assert_eq!(e.audio_regions[1].span.start_ms, 900.);
    assert!(pcm(s, e, 0.) == original[200 * 48..]);
    let path = tmp.path().join("timed.resproj");
    doc.save(&path).unwrap();
    let opened = Document::open(&path, None).unwrap();
    assert!(pcm(&opened.source, &opened.project.editor, 0.) == original[200 * 48..]);
    let export_path = tmp.path().join("markers.mp4");
    export(
        &opened.source,
        &opened.project.editor,
        &export_path,
        &Progress::default(),
    )
    .unwrap();
    let result = Document::open(&export_path, None).unwrap();
    let after = pcm(&result.source, &result.project.editor, 0.);
    assert_eq!(after.len(), 1800 * 48);
    for expected in [300, 750, 800, 1250] {
        let start = (expected - 20) * 48;
        let marker = after[start..]
            .iter()
            .position(|x| x.unsigned_abs() > 5000)
            .unwrap()
            + start;
        assert!(
            marker.abs_diff(expected * 48) <= 48,
            "expected {expected}ms, got sample {marker}"
        );
    }
}

#[test]
fn old_timing_fallbacks_do_not_shift_system_audio_or_native_quick_recordings() {
    let tmp = tempfile::tempdir().unwrap();
    let video = sample(tmp.path());
    let info = Info::probe(&video).unwrap();
    let companion = |id: &str| {
        let mut writer = crate::wave::Writer::new(tmp.path()).unwrap();
        writer.append(&vec![0; 1600 * 48 * 4]).unwrap();
        writer
            .finish()
            .unwrap()
            .persist(video.with_extension(format!("{id}.wav")))
            .unwrap();
    };
    companion("mic");
    // Legacy video can still have system-only AAC plus a separate mic.
    let old = info.tracks(&video, &read_session(&video).unwrap());
    assert_eq!(old.len(), 2);
    assert_eq!(old[0].path, video);
    assert_eq!(old[0].id, "system");
    assert_eq!(old[1].id, "mic");
    companion("system");
    let tracks = info.tracks(&video, &read_session(&video).unwrap());
    assert_eq!(tracks[0].start_delay_ms, 0.);
    assert_eq!(tracks[1].start_delay_ms, 400.);
    for delay in [json!(-10), json!("invalid")] {
        fs::write(
            video.with_extension("mic.wav.json"),
            json!({"startDelayMs":delay}).to_string(),
        )
        .unwrap();
        assert_eq!(
            info.tracks(&video, &read_session(&video).unwrap())[1].start_delay_ms,
            400.
        );
    }
    fs::write(
        video.with_extension("system.wav.json"),
        r#"{"startDelayMs":999999}"#,
    )
    .unwrap();
    fs::write(
        video.with_extension("mic.wav.json"),
        r#"{"startDelayMs":0}"#,
    )
    .unwrap();
    assert!(
        info.tracks(&video, &read_session(&video).unwrap())
            .iter()
            .all(|t| t.start_delay_ms == 0.)
    );
    fs::write(
        video.with_extension("system.wav.json"),
        r#"{"startDelayMs":100}"#,
    )
    .unwrap();
    fs::write(
        video.with_extension("mic.wav.json"),
        r#"{"startDelayMs":200}"#,
    )
    .unwrap();
    fs::write(
        video.with_extension("res-session.json"),
        r#"{"version":2,"embeddedAudio":"mix","expectedTracks":2}"#,
    )
    .unwrap();
    assert!(
        info.tracks(&video, &read_session(&video).unwrap())
            .iter()
            .all(|t| t.start_delay_ms == 0.)
    );
}

// Synthetic version 1.6 project with a non-native extension and classic motion.
#[test]
fn previous_desktop_project_reopens_with_its_original_layers_and_timings() {
    use super::{export::export, job::Progress, render::Renderer};
    let dir = tempfile::tempdir().unwrap();

    fs::copy(sample(dir.path()), dir.path().join("screen.mp4")).unwrap();
    let old = dir.path().join("desktop.legacy");
    let raw = include_bytes!("../../tests/data/desktop-1.6.json");
    fs::write(&old, raw).unwrap();
    let mut doc = Document::open(&old, None).unwrap();
    assert!(doc.warnings.is_empty(), "{:?}", doc.warnings);
    let e = &doc.project.editor;
    assert_eq!(e.motion.zoom_motion_blur_sample_count, Some(13));
    assert_eq!(e.motion.zoom_motion_blur_shutter_fraction, Some(0.94));
    assert_eq!(e.clip_regions.len(), 2);
    assert_eq!(e.annotation_regions.len(), 3);
    assert_eq!(e.audio_regions.len(), 1);
    assert_eq!(e.audio_regions[0].source_offset_ms, 50.);
    assert_eq!(
        e.track(&e.clip_regions[1], &doc.source.tracks[0]).level(),
        0.675
    );
    assert!(e.webcam.enabled && e.webcam.time_offset_ms == 67.);
    let map = Map::new(e);
    assert_eq!(map.duration, 1550.);
    assert_eq!(map.project_cues(&e.auto_captions)[0].span.start_ms, 650.);
    let at = map.at_output(852.);
    let size = e.dimensions(&doc.source.info, None);
    let pix = Renderer::new(&doc.source, size).frame(e, at).unwrap();
    let path = dir.path().join("new.RESPROJ");
    assert!(doc.save(&old).is_err());
    assert_eq!(fs::read(&old).unwrap(), raw);
    doc.save(&path).unwrap();
    assert_eq!(fs::read(&old).unwrap(), raw);
    let mut next = Document::open(&path, None).unwrap();
    // Saving writes the explicit gap implied by the two clips and retires
    // the two null markers that are only used while a capture is finishing.
    let mut expected = doc.project.clone();
    expected.editor.trim_regions = vec![Span::new("trim-gap-1", 650., 1100.)];
    for key in ["autoFullTrackClipId", "autoFullTrackClipEndMs"] {
        assert_eq!(
            expected.editor.extra.remove(key),
            Some(serde_json::Value::Null)
        );
    }
    assert_eq!(next.project, expected);
    let s = &next.source;
    let e = &mut next.project.editor;
    let repeated = Renderer::new(s, size).frame(e, at).unwrap();
    assert!(pix.data() == repeated.data());
    e.output.export_backend_preference = "cpu".into();
    e.output.write_srt = true;
    let out = dir.path().join("reopened.mp4");
    export(s, e, &out, &Progress::default()).unwrap();
    let info = Info::probe(&out).unwrap();
    assert_eq!(
        (info.width, info.height, info.fps, info.audio_count),
        (320, 180, 60., 1)
    );
    let srt = fs::read_to_string(out.with_extension("srt")).unwrap();
    assert!(srt.contains("00:00:00,650") && srt.contains("After cut"));
    assert_eq!(fs::read(&old).unwrap(), raw);
}

#[test]
fn curve_names_survive_import_and_unknown_curves_follow_the_classic_path() {
    for curve in ["classic", "glide", "linear", "smooth", "snappy", "previous"] {
        let motion: Motion = serde_json::from_value(json!({
            "zoomInEasing":curve,"zoomOutEasing":curve,"connectedZoomEasing":curve
        }))
        .unwrap();
        let actual = serde_json::to_value(motion).unwrap();
        let expected = if curve == "previous" {
            "classic"
        } else {
            curve
        };
        for key in ["zoomInEasing", "zoomOutEasing", "connectedZoomEasing"] {
            assert_eq!(actual[key], expected);
        }
    }
}

#[test]
fn imported_companions_match_one_recording_and_native_metadata_takes_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let cam = dir.path().join("camera.mp4");
    fs::copy(&video, &cam).unwrap();
    let metadata = json!({"videoFileName":video.file_name().unwrap().to_str().unwrap(),
        "version":2, "webcamFileName":"camera.mp4", "timeOffsetMs":98,
        "embeddedAudio":"mix", "expectedTracks":1});
    let pair = video.with_extension("desktop-session.json");
    fs::write(&pair, metadata.to_string()).unwrap();
    let mut wrong = metadata.clone();
    wrong["videoFileName"] = json!("different.mp4");
    let other = video.with_extension("other-session.json");
    fs::write(&other, wrong.to_string()).unwrap();
    let doc = Document::open(&video, None).unwrap();
    assert!(doc.warnings.is_empty());
    assert_eq!(
        doc.project.editor.webcam.source_path.as_deref(),
        cam.to_str()
    );
    assert_eq!(doc.project.editor.webcam.time_offset_ms, 98.);
    fs::write(other, metadata.to_string()).unwrap();
    let doc = Document::open(&video, None).unwrap();
    assert!(!doc.warnings.is_empty() && !doc.project.editor.webcam.enabled);
    let native = session_path(&video);
    fs::write(&native, b"invalid").unwrap();
    assert!(read_session(&video).is_err());
    fs::write(&native, r#"{"version":2,"timeOffsetMs":54}"#).unwrap();
    assert_eq!(read_session(&video).unwrap()["timeOffsetMs"], 54);
}

#[test]
fn import_requires_a_project_and_does_not_overwrite_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let video = sample(dir.path());
    let path = video.with_extension("import");
    fs::write(&path, br#"{"version":2,"editor":{}}"#).unwrap();
    assert!(Document::open(&path, None).is_err());
    let data = format!(
        "\u{feff}  \n{}",
        json!({
            "version":2, "videoPath":video.file_name().unwrap().to_str().unwrap(),
            "editor":{"zoomInEasing":"prior","zoomOutEasing":"prior","markers":[120.,420.]}
        })
    );
    fs::write(&path, &data).unwrap();
    let mut doc = Document::open(&path, None).unwrap();
    assert_eq!(doc.file.as_deref(), Some(path.as_path()));
    assert!(doc.save(&path).is_err());
    let output = path.with_extension(PROJECT_EXT);
    doc.save(&output).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), data);
    let reopened = Document::open(&output, None).unwrap();
    assert_eq!(reopened.project.editor.motion.zoom_in_easing, "classic");
    assert_eq!(reopened.project.editor.markers, vec![120., 420.]);
    assert_eq!(reopened.source.video, video);
}
