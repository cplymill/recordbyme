use super::{
    Result,
    model::{Cue, Span, Word},
    timeline::{Clock, Map},
};

pub fn clock(ms: f64) -> String {
    let n = ms.round().max(0.) as u64;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        n / 3_600_000,
        n / 60_000 % 60,
        n / 1000 % 60,
        n % 1000
    )
}

fn timestamp(s: &str) -> Option<f64> {
    let mut parts = s.trim().split(':').rev();
    let sec = parts.next()?.replace(',', ".").parse::<f64>().ok()?;
    let m = parts.next()?.parse::<u64>().ok()?;
    let h = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() || h > 672 || m >= 60 || !(0.0..60.).contains(&sec) {
        return None;
    }
    Some((h * 3600 + m * 60) as f64 * 1000. + (sec * 1000.).round())
}
pub fn read(content: &str) -> Result<Vec<Cue>> {
    let normalized = content
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut cues = vec![];
    for block in normalized.split("\n\n") {
        let mut lines = block.lines();
        let Some((a, b)) = lines.find_map(|l| l.split_once("-->")) else {
            continue;
        };
        let Some(start) = timestamp(a) else { continue };
        let Some(end) = b.split_whitespace().next().and_then(timestamp) else {
            continue;
        };
        let text = lines.collect::<Vec<_>>().join("\n").trim().to_owned();
        if start < end && !text.is_empty() {
            cues.push(Cue {
                span: Span::new(format!("caption-{}", cues.len() + 1), start, end),
                text,
                ..Default::default()
            });
        }
    }
    if cues.is_empty() {
        return Err("No timed captions found. Choose an SRT or WebVTT file.".into());
    }
    Ok(cues)
}

pub fn serialize(cues: &[Cue], vtt: bool) -> String {
    let stamp = |t| {
        if vtt {
            clock(t)
        } else {
            clock(t).replace('.', ",")
        }
    };
    let mut text = String::new();
    if vtt {
        text.push_str("WEBVTT\n\n")
    }
    for (i, c) in cues
        .iter()
        .filter(|c| !c.text.trim().is_empty())
        .enumerate()
    {
        if !vtt {
            text.push_str(&format!("{}\n", i + 1))
        }
        text.push_str(&format!(
            "{} --> {}\n{}\n\n",
            stamp(c.span.start_ms),
            stamp(c.span.end_ms),
            c.text.trim()
        ));
    }
    text
}

pub fn align(mut cues: Vec<Cue>, map: &Map) -> Vec<Cue> {
    map.map_cues(&mut cues, Clock::Output, Clock::Timeline);
    cues
}

pub fn group_words(cues: &mut Vec<Cue>, words: Vec<Word>) {
    let mut group: Vec<Word> = vec![];
    let push = |cues: &mut Vec<Cue>, group: &mut Vec<Word>| {
        if let (Some(first), Some(last)) = (group.first(), group.last()) {
            cues.push(Cue {
                span: Span::new(
                    format!("caption-{}", cues.len() + 1),
                    first.start_ms,
                    last.end_ms,
                ),
                text: group
                    .iter()
                    .map(|w| w.text.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
                words: std::mem::take(group),
                ..Default::default()
            });
        }
    };
    for w in words {
        if group.len() >= 8
            || group.last().is_some_and(|p| {
                w.start_ms - p.end_ms > 500. || p.text.ends_with(['.', '?', '!', '。', '！', '？'])
            })
            || group.first().is_some_and(|p| w.end_ms - p.start_ms > 3600.)
        {
            push(cues, &mut group);
        }
        group.push(w)
    }
    push(cues, &mut group)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trips_multiline_srt_and_vtt() {
        let c = read("\u{feff}1\r\n00:00:00,123 --> 00:00:04,987\r\nHello\r\nWorld\r\n").unwrap();
        for vtt in [true, false] {
            assert_eq!(read(&serialize(&c, vtt)).unwrap(), c)
        }
        assert!(read("00:00:NaN --> 00:01:00,000\nHello").is_err());
    }
    #[test]
    fn groups_words_and_breaks_sentences() {
        let mut cues = Vec::new();
        let words = [
            ("Opening", 0., 240.),
            ("now.", 250., 900.),
            ("Welcome", 1200., 1500.),
        ]
        .into_iter()
        .map(|(text, start_ms, end_ms)| Word {
            text: text.into(),
            start_ms,
            end_ms,
            leading_space: start_ms > 0.,
        })
        .collect();
        group_words(&mut cues, words);
        assert_eq!(cues[0].text, "Opening now.");
        assert_eq!(cues[0].words.len(), 2);
        assert_eq!(cues[1].span.start_ms, 1200.);
    }
}
