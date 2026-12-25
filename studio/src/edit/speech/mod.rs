//! Entirely local Whisper inference. Mixer blocks go directly into the
//! resampler and one sliding window. No intermediate recording or subtitles.
mod align;
mod decode;
mod mel;
mod network;
mod weights;

use super::{Result, job::Progress, mix::Mixer, model::Cue, subtitles};
use std::path::Path;

pub fn transcribe(
    mut mix: Mixer,
    path: &Path,
    lang: &str,
    total: f64,
    p: &Progress,
) -> Result<Vec<Cue>> {
    let mut convert = mel::Downsample::new();
    recognize(path, lang, total, p, |samples| {
        let block = mix.block()?;
        convert.push(block.as_deref(), samples);
        Ok(block.is_some())
    })
}

fn recognize(
    path: &Path,
    lang: &str,
    total: f64,
    p: &Progress,
    mut fill: impl FnMut(&mut Vec<f32>) -> Result<bool>,
) -> Result<Vec<Cue>> {
    p.check()?;
    let mut weights = weights::Weights::read(path, p).map_err(|e| e.to_string())?;
    let network = network::Network::load(&mut weights).map_err(|e| e.to_string())?;
    let mut vocab =
        decode::Vocabulary::new(weights.dims, weights.vocab, lang).map_err(|e| e.to_string())?;
    let mut buffer = Vec::with_capacity(mel::WINDOW + 16384);
    let mut more = true;
    let mut base = 0usize;
    let mut cues = vec![];
    loop {
        p.update(
            "Transcribing on this computer",
            0.1 + 0.84 * (base as f64 / 16. / total.max(1.)).min(1.) as f32,
        )?;
        while more && buffer.len() <= mel::WINDOW {
            p.check()?;
            more = fill(&mut buffer)?;
        }
        let count = buffer.len().min(mel::WINDOW);
        if count == 0 {
            break;
        }
        // Silence may occupy most of a window after an edit or a long pause.
        // Leave a short pre-roll and refill before asking the model to decide
        // which language it hears or where an utterance ends.
        let first = buffer[..count].iter().position(|s| s.abs() > 1e-5);
        let skip = first.map_or(count, |n| n.saturating_sub(3200) / 320 * 320);
        if skip >= 8000 || first.is_none() {
            buffer.drain(..skip);
            base += skip;
            continue;
        }
        let count = if buffer.len() > count {
            pause(&buffer[..count]).unwrap_or(count)
        } else {
            count
        };
        let samples = &buffer[..count];
        let mut next = count;
        if samples.iter().any(|s| s.abs() > 1e-5) {
            let mel = mel::features(samples, &weights.filters).map_err(|e| e.to_string())?;
            let decoder = network.encode(&mel, p).map_err(|e| e.to_string())?;
            let window = vocab
                .decode(decoder, count.div_ceil(320), buffer.len() > count, p)
                .map_err(|e| e.to_string())?;
            let limit = ((base + count) as f64 / 16.).min(total);
            for seg in window.segments {
                let words = align::words(seg, &vocab.words, base, limit);
                subtitles::group_words(&mut cues, words);
            }
            next = (window.next * 320).clamp(1, count);
        }
        buffer.drain(..next);
        base += next;
    }
    Ok(cues)
}

// Prefer a break in speech in the last ten seconds over a hard cut at 30.
// If there is no quiet gap, use the decoder's timestamp pairs instead.
fn pause(samples: &[f32]) -> Option<usize> {
    let energy: Vec<_> = samples
        .as_chunks::<320>()
        .0
        .iter()
        .map(|c| c.iter().map(|v| v * v).sum::<f32>() / 320.)
        .collect();
    let average = energy.iter().sum::<f32>() / energy.len().max(1) as f32;
    let threshold = (average * 0.005).clamp(1e-9, 1e-5);
    energy
        .windows(10)
        .enumerate()
        .skip(1000)
        .rev()
        .find_map(|(i, e)| e.iter().all(|v| *v <= threshold).then_some((i + 5) * 320))
}

pub(super) fn check_runtime() -> Result<()> {
    // Exercise the CPU tensor backend without fetching a model during setup.
    let x = candle_core::Tensor::new(&[[1f32, 0.], [0., 1.]], &candle_core::Device::Cpu)
        .map_err(|e| e.to_string())?;
    x.matmul(&x).map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::{path::PathBuf, time::Instant};

    pub(in crate::edit) fn local_test(
        path: &Path,
        pcm: &[f32],
        lang: &str,
        p: &Progress,
    ) -> Result<Vec<Cue>> {
        let mut it = pcm.chunks(4096);
        recognize(path, lang, pcm.len() as f64 / 16., p, |out| {
            if let Some(block) = it.next() {
                out.extend_from_slice(block);
                Ok(true)
            } else {
                Ok(false)
            }
        })
    }
    fn sample() -> (PathBuf, Vec<f32>) {
        let folder =
            PathBuf::from(std::env::var_os("RBM_SPEECH_FIXTURES").expect("speech fixtures"));
        let file = std::fs::read(folder.join("jfk.wav")).unwrap();
        let i = file.windows(4).position(|b| b == b"data").unwrap();
        let bytes = u32::from_le_bytes(file[i + 4..i + 8].try_into().unwrap()) as usize;
        let samples = file[i + 8..i + 8 + bytes]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&b| i16::from_le_bytes(b) as f32 / 32768.)
            .collect();
        let name = std::env::var("RBM_TEST_MODEL").unwrap_or_else(|_| "ggml-small.bin".into());
        (folder.join(name), samples)
    }
    #[test]
    #[ignore = "requires the local speech model and public jfk.wav fixture"]
    fn edited_voice_over_reaches_timed_subtitles() {
        use crate::edit::{
            model::{Audio, Span},
            project::Document,
            timeline::{Item, Map},
            verify,
        };
        let (model, _) = sample();
        let voice = model.with_file_name("jfk.wav");
        let dir = tempfile::tempdir().unwrap();
        let movie = dir.path().join("cut.mp4");
        verify::sample(&movie, crate::encoder::Quality::new(160, 90, 30, 500), 390).unwrap();
        let mut doc = Document::open(&movie, None).unwrap();
        let edit = &mut doc.project.editor;
        edit.split(Item::Video(0), 500.).unwrap();
        edit.delete(Item::Video(0)).unwrap();
        edit.add_audio(Audio {
            span: Span::new("", 1200., 12200.),
            audio_path: voice.to_string_lossy().into_owned(),
            is_voice_over: true,
            ..Default::default()
        });
        let map = Map::new(edit);
        let mixer = Mixer::new(&doc.source, edit, 0.).unwrap();
        let cues = transcribe(mixer, &model, "en", map.duration, &Progress::default()).unwrap();
        let start = cues[0].span.start_ms;
        let end = cues.last().unwrap().span.end_ms;
        assert!(
            (450.0..1500.).contains(&start) && end > 10000. && end <= map.duration,
            "{start}..{end}"
        );
        let timeline = subtitles::align(cues, &map);
        assert!((timeline[0].span.start_ms - start - 500.).abs() < 1.);
        let output = map.project_cues(&timeline);
        assert!((output[0].span.start_ms - start).abs() < 1.);
        for vtt in [false, true] {
            let text = subtitles::serialize(&output, vtt).to_lowercase();
            assert!(text.contains("americans"));
            assert_eq!(text.matches("country").count(), 2);
        }
    }

    #[test]
    #[ignore = "requires local Whisper model and public jfk.wav test recording"]
    fn local_speech_recognition() {
        let (model, pcm) = sample();
        let start = Instant::now();
        let cues = local_test(&model, &pcm, "auto", &Progress::default()).unwrap();
        let text = cues
            .iter()
            .map(|cue| cue.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        eprintln!(
            "Transcribed {:.2}s in {:.2}s. {text}",
            pcm.len() as f64 / 16000.,
            start.elapsed().as_secs_f64()
        );
        let mut end = 0.;
        for w in cues.iter().flat_map(|c| &c.words) {
            eprintln!("{} {:.0}..{:.0}", w.text, w.start_ms, w.end_ms);
            assert!(
                w.start_ms >= end && w.end_ms > w.start_ms && w.end_ms <= pcm.len() as f64 / 16.
            );
            end = w.end_ms;
        }
        let normalized = text
            .chars()
            .filter(|c| c.is_alphabetic())
            .collect::<String>()
            .to_lowercase();
        assert_eq!(
            normalized,
            "andsomyfellowamericansasknotwhatyourcountrycandoforyouaskwhatyoucandoforyourcountry"
        );
        assert!(end >= 9500.);
    }
    #[test]
    #[ignore = "requires local Whisper model and public jfk.wav test recording"]
    fn speech_window_boundaries() {
        let (model, pcm) = sample();
        let mut audio = vec![0f32; 24 * 16000];
        audio.extend_from_slice(&pcm);
        let cues = local_test(&model, &audio, "en", &Progress::default()).unwrap();
        let text = cues
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        eprintln!("{text}");
        assert!(text.contains("fellow americans") && text.contains("for your country"));
        assert_eq!(text.matches("country").count(), 2);
        assert!(cues[0].span.start_ms >= 23_500.);
        assert!(cues.last().unwrap().span.end_ms >= 33_000.);
    }
    #[test]
    #[ignore = "requires local Whisper model and public jfk.wav test recording"]
    fn multiple_utterances_across_windows() {
        let (model, pcm) = sample();
        let mut audio = vec![];
        for _ in 0..4 {
            audio.extend_from_slice(&pcm);
            audio.extend([0.; 8000]);
        }
        let cues = local_test(&model, &audio, "auto", &Progress::default()).unwrap();
        let text = cues
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        eprintln!("{text}");
        assert_eq!(text.matches("fellow americans").count(), 4);
        assert_eq!(text.matches("country").count(), 8);
        assert!(
            cues.windows(2)
                .all(|w| w[0].span.end_ms <= w[1].span.start_ms)
        );
        assert!(cues.last().unwrap().span.end_ms >= 44_000.);
    }
}
