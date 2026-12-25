//! Turn token probabilities into monotone word times on the 20 ms audio
//! clock. Restrict the alignment to the segment the decoder actually heard.
use super::decode::{Segment, Token};
use crate::edit::model::Word;

fn boundaries(tokens: &[Token], start: usize, end: usize) -> Vec<usize> {
    let n = tokens.len();
    let frames = end - start;
    let heads = tokens.first().map_or(0, |t| t.attention.len());
    if n < 2 || frames <= n || heads == 0 || tokens.iter().any(|t| t.attention.len() != heads) {
        return (0..=n).map(|i| start + i * frames / n.max(1)).collect();
    }
    let mut similarity = vec![0f32; n * frames];
    // Normalize each attention head across the text, then apply a short
    // median filter so individual spikes do not move a word boundary.
    let mut line = vec![0.; n * frames];
    for h in 0..heads {
        for j in 0..frames {
            let mut sum = 0.;
            let mut sq = 0.;
            for (i, t) in tokens.iter().enumerate() {
                let value = t.attention[h][start + j];
                line[i * frames + j] = value;
                sum += value;
                sq += value * value;
            }
            let mean = sum / n as f32;
            let scale = (sq / n as f32 - mean * mean).max(1e-12).sqrt().recip();
            for i in 0..n {
                let v = &mut line[i * frames + j];
                *v = (*v - mean) * scale;
            }
        }
        for (row, out) in line
            .chunks_exact(frames)
            .zip(similarity.chunks_exact_mut(frames))
        {
            for (j, score) in out.iter_mut().enumerate() {
                let input = &row[j.saturating_sub(3)..(j + 4).min(frames)];
                let mut filter = [0.; 7];
                filter[..input.len()].copy_from_slice(input);
                filter[..input.len()].sort_unstable_by(f32::total_cmp);
                *score += filter[input.len() / 2];
            }
        }
    }
    // Every token must own a positive interval. At each frame either stay
    // on the current token or advance one. Record only the path decisions.
    let mut advance = vec![false; frames * n];
    let mut cost = vec![f32::NEG_INFINITY; n];
    cost[0] = 0.;
    for j in 0..frames {
        for i in (0..=(n - 1).min(j)).rev() {
            if i > 0 && cost[i - 1] > cost[i] {
                cost[i] = cost[i - 1];
                advance[i * frames + j] = true;
            }
            cost[i] += similarity[i * frames + j];
        }
    }
    let mut result = vec![start; n + 1];
    result[n] = end;
    let mut i = n - 1;
    for j in (1..frames).rev() {
        if i == 0 {
            break;
        }
        if advance[i * frames + j] {
            result[i] = start + j;
            i -= 1
        }
    }
    result
}

pub(super) fn words(segment: Segment, vocab: &[Vec<u8>], base: usize, limit: f64) -> Vec<Word> {
    let Segment { start, end, text } = segment;
    let times = boundaries(&text, start, end);
    let mut out = Vec::<Word>::new();
    let mut bytes = vec![];
    let mut space = false;
    let time = |i: usize| {
        if end - start < text.len() {
            start as f64 + (end - start) as f64 * i as f64 / text.len() as f64
        } else {
            times[i] as f64
        }
    };
    let mut from = start as f64;
    for (i, t) in text.iter().enumerate() {
        if bytes.is_empty() {
            from = time(i)
        }
        bytes.extend_from_slice(&vocab[t.id]);
        // Tokens may split a UTF-8 code point in any language.
        let Ok(piece) = std::str::from_utf8(&bytes) else {
            continue;
        };
        space |= piece.starts_with(char::is_whitespace);
        let s = piece.trim();
        let a = base as f64 / 16. + from * 20.;
        let b = (base as f64 / 16. + time(i + 1) * 20.).min(limit);
        if !s.is_empty() && b > a {
            if !space && let Some(word) = out.last_mut() {
                word.text.push_str(s);
                word.end_ms = b;
            } else {
                out.push(Word {
                    text: s.to_owned(),
                    start_ms: a,
                    end_ms: b,
                    leading_space: !out.is_empty(),
                });
            }
        }
        space = piece.ends_with(char::is_whitespace);
        bytes.clear();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aligns_to_acoustic_evidence_and_preserves_split_unicode() {
        let tok = |id, start, end| Token {
            id,
            attention: vec![
                (0..50)
                    .map(|i| if i >= start && i < end { 1. } else { 0. })
                    .collect(),
            ],
        };
        let text = vec![
            tok(0, 0, 10),
            tok(1, 10, 15),
            tok(2, 15, 40),
            tok(3, 40, 50),
        ];
        let vocab = [
            b" Caf\xc3".to_vec(),
            b"\xa9".to_vec(),
            b" now".to_vec(),
            b".".to_vec(),
        ];
        let words = words(
            Segment {
                start: 0,
                end: 50,
                text,
            },
            &vocab,
            16000,
            2000.,
        );
        assert_eq!(words[0].text, "Café");
        assert_eq!(words[0].start_ms, 1000.);
        assert_eq!(words[1].text, "now.");
        assert_eq!(words[1].start_ms, 1300.);
        assert_eq!(words[1].end_ms, 2000.);
    }
}
