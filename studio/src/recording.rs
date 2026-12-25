use crate::{encoder::Quality, flv::Tag, publish::Progress};
use std::{
    path::{Path, PathBuf},
    sync::{atomic::Ordering, mpsc::Receiver},
    time::Duration,
};
use windows::Win32::System::SystemInformation::GetLocalTime;

pub fn file_name() -> String {
    // SAFETY: the Windows clock query takes no pointers or handles.
    let t = unsafe { GetLocalTime() };
    format!(
        "Studio-{:04}-{:02}-{:02}-{:02}{:02}{:02}-{:03}.mp4",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

pub struct Saved {
    pub path: PathBuf,
    pub interrupted: bool,
}

pub fn record(
    q: Quality,
    dir: &Path,
    rx: Receiver<Tag>,
    progress: &Progress,
) -> Result<Saved, &'static str> {
    let path = dir.join(file_name());
    let mut output = None;
    let failure = "Could not finish the MP4. Check the recordings folder and free space.";
    while let Ok(tag) = rx.recv_timeout(Duration::from_secs(10)) {
        if output.is_none() {
            let file =
                std::fs::File::create_new(&path).map_err(|_| "Cannot open the MP4 writer.")?;
            output = Some(
                recordbyme::mp4::Writer::live(file, q, Some("RES Producer"))
                    .map_err(|_| failure)?,
            );
        }
        output.as_mut().unwrap().push(&tag).map_err(|_| failure)?;
        if tag.is_keyframe() || progress.sent.load(Ordering::Relaxed) > 0 {
            progress
                .sent
                .fetch_add(tag.data.len() as u64, Ordering::Relaxed);
        }
    }
    let Some(writer) = output else {
        return Err("No video reached the recorder. Check the source and try again.");
    };
    // A lost subscription can still leave a playable take. Only publish
    // its path after both the index and the last fragment are on disk.
    let interrupted = !progress.stopped();
    writer.finish().map_err(|_| failure)?;
    Ok(Saved { path, interrupted })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        encoder::{Codec, Encoder, Quality},
        flv::Hub,
    };
    use std::{sync::Arc, thread};

    #[test]
    fn mp4_is_readable_with_picture_orientation_and_audio_intact() {
        let hub = Hub::default();
        let rx = hub.subscribe(0);
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().to_path_buf();
        let q = Quality::new(320, 180, 30, 600);
        let recorder = thread::spawn(move || record(q, &dir, rx, &p));
        let mut encoder = Encoder::start(q, Codec::Cpu, hub).unwrap();
        let mut frame = [0, 0, 255, 255].repeat(320 * 180);
        frame[320 * 90 * 4..].copy_from_slice(&[255, 0, 0, 255].repeat(320 * 90));
        let frame = Arc::new(crate::capture::Pixels {
            width: 320,
            height: 180,
            bgra: frame,
        });
        let stereo: Vec<u8> = (0..1600)
            .flat_map(|i| {
                let level = ((i as f32 * std::f32::consts::TAU / 48.).sin() * 9000.) as i16;
                [level, -level].into_iter().flat_map(i16::to_le_bytes)
            })
            .collect();
        for n in 0..90 {
            encoder.push(n * 1000 / 30, &frame, stereo.clone()).unwrap();
        }
        progress.stop();
        encoder.finish().unwrap();
        let saved = recorder.join().unwrap().unwrap();
        assert!(!saved.interrupted);
        let path = saved.path;
        crate::rehearsal::check_movie(&path);
        let info = crate::edit::media::Info::probe(&path).unwrap();
        let mut video = crate::edit::media::Decoder::new(&path, [320, 180], &info);
        let rgba = video.frame(0.).unwrap();
        assert_eq!(rgba.len(), 320 * 180 * 4);
        assert!(
            rgba[0] > 220 && rgba[2] < 32 && rgba[rgba.len() - 2] > 220,
            "top pixel {:?}",
            &rgba[..4]
        );
        drop(video);
        let audio = crate::rehearsal::samples(&path);
        assert!(audio.len().abs_diff(3 * 48000) < 2048);
        assert!(audio.iter().any(|&[l, r]| l > 6000 && r < -6000));
        root.close().unwrap();
    }
}
