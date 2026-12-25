//! Timestamp-constrained token selection and 30-second window boundaries.
use super::{Progress, network::Decoder, weights::Dimensions};
use candle_core::{Error, Result};

// Language codes occur in this fixed order in multilingual model vocabularies.
const LANGUAGES: &str = "en zh de es ru ko fr ja pt tr pl ca nl ar sv it id hi fi vi he uk el ms cs ro da hu ta no th ur hr bg lt la mi ml cy sk te fa lv bn sr az sl kn et mk br eu is hy ne mn bs kk sq sw gl mr pa si km sn yo so af oc ka be tg sd gu am yi lo uz fo ps tk nn mt sa lb my bo tl mg as tt haw ln ha ba jw su yue";

pub(super) struct Token {
    pub id: usize,
    pub attention: Vec<Vec<f32>>,
}
pub(super) struct Segment {
    pub start: usize,
    pub end: usize,
    pub text: Vec<Token>,
}
pub(super) struct Window {
    pub segments: Vec<Segment>,
    pub next: usize,
}

pub(super) struct Vocabulary {
    pub words: Vec<Vec<u8>>,
    pub dims: Dimensions,
    eot: usize,
    timestamp: usize,
    suppress: Vec<usize>,
    language: Option<usize>,
}

fn best(values: &[f32]) -> usize {
    values
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|p| p.0)
        .unwrap_or(0)
}
fn logsum(values: &[f32]) -> f32 {
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if !max.is_finite() {
        return max;
    }
    max + values.iter().map(|v| (*v - max).exp()).sum::<f32>().ln()
}

impl Vocabulary {
    pub fn new(dims: Dimensions, words: Vec<Vec<u8>>, lang: &str) -> Result<Self> {
        let multi = dims.vocab != 51864;
        let eot = 50256 + usize::from(multi);
        let timestamp = dims.vocab - 1501;
        if words.len() < eot {
            candle_core::bail!("Incomplete Whisper vocabulary.")
        }
        let language = if !multi || lang.eq_ignore_ascii_case("auto") {
            None
        } else {
            let code = lang.split('-').next().unwrap_or(lang);
            let num = LANGUAGES
                .split_whitespace()
                .take(dims.vocab - 51766)
                .position(|s| s.eq_ignore_ascii_case(code))
                .ok_or_else(|| Error::msg("This language is not available for this model."))?;
            Some(eot + 2 + num)
        };
        let mut suppress = vec![];
        for (id, b) in words[..eot].iter().enumerate() {
            if let Ok(token) = std::str::from_utf8(b) {
                let text = token.trim_start();
                if text.starts_with(['[', '(', '{', '<', '♪', '♫', '♬', '♩'])
                    || matches!(
                        text,
                        "]" | ")" | "}" | ">" | "--" | "---" | "##" | "***" | "~" | "*" | "#"
                    )
                {
                    suppress.push(id);
                }
            }
        }
        Ok(Self {
            words,
            dims,
            eot,
            timestamp,
            suppress,
            language,
        })
    }
    fn choose(&self, scores: &mut [f32], ids: &[usize]) -> Result<(usize, f32)> {
        let ban = f32::NEG_INFINITY;
        let ts = self.timestamp;
        let end = self.eot;
        scores[end + 1..ts].fill(ban);
        for &i in &self.suppress {
            scores[i] = ban
        }
        if ids.is_empty() {
            scores[..ts].fill(ban);
            scores[ts + 51..].fill(ban);
        } else {
            let last_time = ids
                .iter()
                .rev()
                .find(|&&id| id >= ts)
                .copied()
                .unwrap_or(ts);
            let last = ids[ids.len() - 1] >= ts;
            let opening = last && (ids.len() == 1 || ids[ids.len() - 2] >= ts);
            if opening {
                scores[ts..].fill(ban);
                if ids.len() == 1 {
                    scores[end] = ban;
                    scores[220] = ban;
                }
            } else {
                if last {
                    scores[..end].fill(ban)
                }
                scores[ts..last_time + usize::from(!last)].fill(ban);
                if logsum(&scores[ts..]) > scores[..=end].iter().copied().fold(ban, f32::max) {
                    scores[..=end].fill(ban);
                }
            }
        }
        let id = best(scores);
        if !scores[id].is_finite() {
            candle_core::bail!("Speech model returned invalid scores.")
        }
        Ok((id, scores[id] - logsum(scores)))
    }
    pub fn decode(
        &mut self,
        mut decoder: Decoder<'_>,
        frames: usize,
        more: bool,
        p: &Progress,
    ) -> Result<Window> {
        let (mut logits, mut attention) = decoder.step(self.eot + 1, &[])?;
        let no_speech = (logits[self.dims.vocab - 1503] - logsum(&logits)).exp();
        if self.dims.vocab != 51864 {
            let first = self.eot + 2;
            let language = *self
                .language
                .get_or_insert_with(|| first + best(&logits[first..self.dims.vocab - 1507]));
            decoder.step(language, &[])?;
            (logits, attention) = decoder.step(self.dims.vocab - 1506, &[])?;
        }
        let mut out = Window {
            segments: vec![],
            next: frames,
        };
        let mut ids = Vec::new();
        let mut text = vec![];
        let mut start = 0;
        let mut logp = 0.;
        let mut complete = false;
        let selected = heads(self.dims);
        for _ in 0..self.dims.context / 2 {
            p.check().map_err(Error::msg)?;
            let (id, score) = self.choose(&mut logits, &ids)?;
            if id == self.eot {
                complete = true;
                break;
            }
            ids.push(id);
            logp += score;
            if id >= self.timestamp {
                let end = (id - self.timestamp).min(frames);
                if !text.is_empty() && end > start {
                    out.segments.push(Segment {
                        start,
                        end,
                        text: std::mem::take(&mut text),
                    });
                }
                start = end;
                if end >= frames {
                    complete = true;
                    break;
                }
            } else {
                text.push(Token {
                    id,
                    attention: std::mem::take(&mut attention),
                });
            }
            if ids.len() >= 12
                && (1..=8).any(|k| {
                    ids.len() >= k * 5
                        && ids[ids.len() - k * 5..]
                            .windows(k * 2)
                            .all(|w| w[..k] == w[k..])
                })
            {
                break;
            }
            (logits, attention) = decoder.step(id, selected)?;
        }
        if no_speech > 0.6 && logp < -(ids.len() as f32) {
            out.segments.clear();
            return Ok(out);
        }
        // A pair of time tokens closes one utterance and opens another. If
        // the window ended mid-utterance, decode its tail with the next window.
        let unfinished = !complete
            || !text.is_empty()
            || ids.last().is_some_and(|&i| i >= self.timestamp)
                && ids.len() > 1
                && ids[ids.len() - 2] >= self.timestamp;
        if more
            && unfinished
            && let Some(last) = out.segments.last()
            && last.end >= 50
        {
            out.next = last.end;
        } else if !text.is_empty() && start < frames {
            out.segments.push(Segment {
                start,
                end: frames,
                text,
            });
        }
        Ok(out)
    }
}

// Per-model cross-attention head indices from the OpenAI Whisper model
// metadata. See third-party notices for the upstream license.
fn heads(d: Dimensions) -> &'static [(usize, usize)] {
    match (d.width, d.decoder, d.bins, d.vocab == 51864) {
        (384, 4, 80, true) => &[
            (1, 0),
            (2, 0),
            (2, 5),
            (3, 0),
            (3, 1),
            (3, 2),
            (3, 3),
            (3, 4),
        ],
        (384, 4, 80, false) => &[(2, 2), (3, 0), (3, 2), (3, 3), (3, 4), (3, 5)],
        (512, 6, 80, true) => &[(3, 3), (4, 7), (5, 1), (5, 5), (5, 7)],
        (512, 6, 80, false) => &[
            (3, 1),
            (4, 2),
            (4, 3),
            (4, 7),
            (5, 1),
            (5, 2),
            (5, 4),
            (5, 6),
        ],
        (768, 12, 80, true) => &[
            (6, 6),
            (7, 0),
            (7, 3),
            (7, 8),
            (8, 2),
            (8, 5),
            (8, 7),
            (9, 0),
            (9, 4),
            (9, 8),
            (9, 10),
            (10, 0),
            (10, 1),
            (10, 2),
            (10, 3),
            (10, 6),
            (10, 11),
            (11, 2),
            (11, 4),
        ],
        (768, 12, 80, false) => &[
            (5, 3),
            (5, 9),
            (8, 0),
            (8, 4),
            (8, 7),
            (8, 8),
            (9, 0),
            (9, 7),
            (9, 9),
            (10, 5),
        ],
        (1024, 24, 80, true) => &[
            (11, 4),
            (14, 1),
            (14, 12),
            (14, 14),
            (15, 4),
            (16, 0),
            (16, 4),
            (16, 9),
            (17, 12),
            (17, 14),
            (18, 7),
            (18, 10),
            (18, 15),
            (20, 0),
            (20, 3),
            (20, 9),
            (20, 14),
            (21, 12),
        ],
        (1024, 24, 80, false) => &[(13, 15), (15, 4), (15, 15), (16, 1), (20, 0), (23, 4)],
        (1280, 32, 80, false) => &[
            (10, 12),
            (13, 17),
            (16, 11),
            (16, 12),
            (16, 13),
            (17, 15),
            (17, 16),
            (18, 4),
            (18, 11),
            (18, 19),
            (19, 11),
            (21, 2),
            (21, 3),
            (22, 3),
            (22, 9),
            (22, 12),
            (23, 5),
            (23, 7),
            (23, 13),
            (25, 5),
            (26, 1),
            (26, 12),
            (27, 15),
        ],
        (1280, 32, 128, false) => &[
            (7, 0),
            (10, 17),
            (12, 18),
            (13, 12),
            (16, 1),
            (17, 14),
            (19, 11),
            (21, 4),
            (24, 1),
            (25, 6),
        ],
        (1280, 4, 128, false) => &[(2, 4), (2, 11), (3, 3), (3, 6), (3, 11), (3, 14)],
        _ => &[],
    }
}
