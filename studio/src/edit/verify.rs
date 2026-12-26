//! Noninteractive post-package verification with local throwaway media.
//! No extra executables, network, capture devices or saved settings.
use super::{
    Result, assets, export, job::Progress, media::Info, project::Document, timeline::Item,
};
use crate::encoder::{Codec, Quality};
use std::{fs::File, io, path::Path};

pub fn installed() -> Result<()> {
    let license = crate::updates::license_text();
    if !license.contains("GNU AFFERO GENERAL PUBLIC LICENSE") || !license.contains("Copyright") {
        return Err("Missing the installed license or copyright notices.".into());
    }
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let path = root.path().join("Source clip – 01.mp4");
    sample(&path, Quality::new(320, 180, 30, 700), 30).map_err(|e| e.to_string())?;
    edit_take(&root, &path, 1000., 1)?;
    super::speech::check_runtime()
}

/// Encode moving color bars with a silent stereo track. This checks that
/// both codecs are actually usable on the machine running verification.
pub(crate) fn sample(path: &Path, q: Quality, frames: u64) -> io::Result<()> {
    use recordbyme::{mp4::Writer, stream::Stream};
    let mut stream = Stream::new(Codec::Cpu, q, Some(128))?;
    let mut writer = Writer::export(File::create_new(path)?, q, true, frames)?;
    let (w, h) = (q.width as usize, q.height as usize);
    let mut video = vec![0; w * h * 3 / 2];
    let pcm = vec![0; 48000 * 4 / q.fps as usize];
    for n in 0..frames as usize {
        for (y, row) in video[..w * h].chunks_exact_mut(w).enumerate() {
            for (x, pixel) in row.iter_mut().enumerate() {
                *pixel = if (x + n * 3) % w < w / 8 {
                    224
                } else {
                    32 + ((y / 12 + x / 24) % 5 * 32) as u8
                }
            }
        }
        for row in video[w * h..].chunks_exact_mut(w) {
            for (x, uv) in row.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                *uv = [[64, 160], [180, 96], [112, 184], [152, 56]][(x * 8 / w).min(3)];
            }
        }
        for tag in stream.frame(&video, &pcm)? {
            writer.push(&tag)?
        }
    }
    for tag in stream.finish()? {
        writer.push(&tag)?
    }
    writer.finish()
}

pub(crate) fn edit_take(
    root: &tempfile::TempDir,
    source: &std::path::Path,
    duration: f64,
    tracks: usize,
) -> Result<()> {
    if source.parent() != Some(root.path()) {
        return Err("Package verification needs a temporary input.".into());
    }
    let mut doc = Document::open(source, None)?;
    let edit = &mut doc.project.editor;
    edit.split(Item::Video(0), 300.)?;
    edit.delete(Item::Video(0))?;
    edit.add_cue(460., "RES Producer".into())?;
    edit.add_note(550., "figure", String::new())?;
    let kept = edit.clip_regions[0].span.duration();
    edit.set_range(Item::Video(0), 0., kept, true)?;
    edit.output.export_backend_preference = "cpu".into();
    edit.output.mp4_frame_rate = 30;
    edit.output.write_srt = true;
    edit.wallpaper = "/wallpapers/tahoe-light.jpg".into();
    assets::decode_image(&edit.wallpaper)?;
    super::cursor::verify_assets()?;
    let backgrounds = assets::backgrounds();
    if recordbyme::wallpapers::COLLECTION
        .iter()
        .any(|(_, file)| !backgrounds.contains(&format!("/wallpapers/{file}")))
    {
        return Err("Built-in editor assets are missing.".into());
    }
    let project = source.with_extension(super::media::PROJECT_EXT);
    doc.save(&project)?;
    let mut doc = Document::open(&project, None)?;
    let output = root.path().join("Edited.mp4");
    let progress = Progress::default();
    export::export(&doc.source, &doc.project.editor, &output, &progress)?;
    let info = Info::probe(&output)?;
    if (info.duration - (duration - 300.)).abs() > 65.
        || info.audio_count != tracks
        || !output.with_extension("srt").is_file()
    {
        return Err("MP4 or captions failed verification.".into());
    }
    doc.project.editor.output.export_format = "gif".into();
    doc.project.editor.output.write_srt = false;
    let gif = output.with_extension("gif");
    export::export(&doc.source, &doc.project.editor, &gif, &progress)?;
    if (Info::probe(&gif)?.duration - (duration - 300.)).abs() > 90. {
        return Err("GIF failed verification.".into());
    }
    Ok(())
}
