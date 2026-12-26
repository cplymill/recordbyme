//! Salvage closed MP4 fragments from an interrupted Quick Record session.
//! Write a new set of files. Only mark the take after its main movie is safe.
use super::{
    record::{Ready, Saved},
    take::{self, Take},
};
use crate::{
    edit::{CursorPoint, Progress, media::Info},
    recording, wave,
};
use std::{
    io::{BufRead, BufReader, Read},
    path::Path,
};
use tempfile::NamedTempFile;

type Result<T> = std::result::Result<T, String>;

// Both earlier and current recorders write an initialization section followed
// by self-contained moof/mdat pairs. Preserve the original file offsets and
// ignore a torn final pair. Never modify or open a second path to the take.
fn complete_fragments(
    mut source: std::fs::File,
    output: &mut std::fs::File,
    progress: &Progress,
) -> Result<()> {
    use std::io::{Seek, SeekFrom, Write};
    let length = source.metadata().map_err(|e| e.to_string())?.len();
    let (mut at, mut last) = (0u64, 0u64);
    let (mut movie, mut fragment) = (false, false);
    while length - at >= 8 {
        progress.check()?;
        source
            .seek(SeekFrom::Start(at))
            .map_err(|e| e.to_string())?;
        let mut head = [0; 8];
        source.read_exact(&mut head).map_err(|e| e.to_string())?;
        let mut size = u64::from(u32::from_be_bytes(head[..4].try_into().unwrap()));
        let mut header = 8;
        if size == 1 && length - at >= 16 {
            let mut extra = [0; 8];
            source.read_exact(&mut extra).map_err(|e| e.to_string())?;
            size = u64::from_be_bytes(extra);
            header = 16;
        }
        if size < header || size > length - at {
            break;
        }
        at += size;
        match &head[4..] {
            b"ftyp" if !movie => {}
            b"moov" if !movie => movie = true,
            b"moof" if movie && !fragment => fragment = true,
            b"mdat" if fragment && size > header => {
                last = at;
                fragment = false;
            }
            b"free" | b"skip" | b"sidx" | b"styp" => {}
            _ => break,
        }
    }
    if last == 0 {
        return Err(
            "No complete video fragments were found. The original take is unchanged.".into(),
        );
    }
    source.rewind().map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 1024 * 1024];
    while last > 0 {
        progress.check()?;
        let n = last.min(buf.len() as u64) as usize;
        source
            .read_exact(&mut buf[..n])
            .map_err(|e| e.to_string())?;
        output.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        last -= n as u64;
    }
    Ok(())
}

fn remux(
    root: &Path,
    take: &Take,
    name: &str,
    progress: &Progress,
) -> Result<(NamedTempFile, Info)> {
    let source = take.read(name).map_err(|e| e.to_string())?;
    let mut output = tempfile::Builder::new()
        .prefix(".salvage-")
        .suffix(".mp4")
        .tempfile_in(root)
        .map_err(|e| e.to_string())?;
    complete_fragments(source, output.as_file_mut(), progress)?;
    let info = Info::probe(output.path())
        .map_err(|e| format!("Could not verify the recovered recording. {e}"))?;
    if info.duration <= 0. || info.width == 0 || info.height == 0 {
        return Err(
            "No complete video fragments were found. The original take is unchanged.".into(),
        );
    }
    output.as_file().sync_all().map_err(|e| e.to_string())?;
    Ok((output, info))
}

fn cursor(take: &Take, duration: f64) -> Vec<CursorPoint> {
    let Ok(file) = take.read(take::CURSOR) else {
        return vec![];
    };
    BufReader::new(file.take(64 * 1024 * 1024))
        .split(b'\n')
        .map_while(|line| serde_json::from_slice::<CursorPoint>(&line.ok()?).ok())
        .take_while(|p| p.time_ms <= duration)
        .take(350_000)
        .collect()
}

pub fn recover(root: &Path, dir: &Path, progress: &Progress) -> Result<Saved> {
    let source = recordbyme::recordings::library_roots(root)
        .find(|folder| dir.parent() == Some(folder.as_path()))
        .ok_or("This interrupted recording is no longer available.")?;
    let take = Take::open(&source, dir).map_err(|e| e.to_string())?;
    progress.update("Recovering screen video", 0.05)?;
    let (main, info) = remux(root, &take, take::SCREEN, progress)?;
    progress.update("Recovering camera", 0.4)?;
    let camera = take.camera.then(|| {
        remux(root, &take, take::CAMERA, progress)
            .map(|(f, _)| f)
            .map_err(|e| format!("Camera unavailable. {e}"))
    });
    progress.update("Recovering audio", 0.65)?;
    let sound = [0, 1].map(|i| {
        take.audio[i].then(|| {
            let file = take.read(take::SOUND[i]).map_err(|e| e.to_string())?;
            wave::recover(file, root, (info.duration * 48.).round() as u64, || {
                progress.check()
            })
        })
    });
    progress.update("Recovering pointer", 0.9)?;
    let cursor = cursor(&take, info.duration);
    progress.update("Saving recovered files", 0.98)?;
    let path = root.join(recording::file_name().replacen("Studio-", "Recovered-", 1));
    let mut saved = Ready {
        main,
        camera,
        sound,
        cursor,
        warnings: vec![],
    }
    .save(path)?;
    if saved.warning.is_none()
        && let Err(e) = take.mark_restored()
    {
        saved.warning = Some(format!(
            "The recovered copy is saved. The original may still appear in the library. {e}"
        ));
    }
    Ok(saved)
}
