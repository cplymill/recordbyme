//! Preserve word timings when captions are edited, moved, split or joined.
//! Text-only subtitles remain text-only until an operation needs word bounds.
use super::{
    Result,
    model::{Cue, Edit, Word},
};
use std::cmp::Ordering;

fn compare(left: &Cue, right: &Cue) -> Ordering {
    left.span
        .start_ms
        .total_cmp(&right.span.start_ms)
        .then_with(|| left.span.end_ms.total_cmp(&right.span.end_ms))
}

impl Cue {
    pub fn words_to_text(&mut self) {
        let mut text = String::new();
        for word in &self.words {
            if !text.is_empty() && word.leading_space {
                text.push(' ');
            }
            text.push_str(&word.text);
        }
        self.text = text;
    }

    fn distribute(&self) -> Vec<Word> {
        let tokens: Vec<_> = self.text.split_whitespace().collect();
        let time = |i: usize| {
            self.span.start_ms + self.span.duration() * i as f64 / tokens.len().max(1) as f64
        };
        tokens
            .iter()
            .enumerate()
            .map(|(i, token)| Word {
                text: token.to_string(),
                start_ms: time(i),
                end_ms: time(i + 1),
                leading_space: i > 0,
            })
            .collect()
    }

    pub fn edited_text(&mut self) {
        if self.words.is_empty() {
            return;
        }
        let mut edited = self.distribute();
        if edited.len() == self.words.len() {
            // A spelling correction shouldn't shift synchronized highlights.
            for (word, replacement) in self.words.iter_mut().zip(edited) {
                word.text = replacement.text;
                word.leading_space = replacement.leading_space;
            }
        } else if edited.is_empty() {
            self.words.clear();
        } else {
            // Anchor unchanged words on both sides of an insertion or
            // deletion. Only the affected phrase needs fresh timings.
            let mut left = edited
                .iter()
                .zip(&self.words)
                .take_while(|(a, b)| a.text == b.text)
                .count();
            let mut right = edited[left..]
                .iter()
                .rev()
                .zip(self.words[left..].iter().rev())
                .take_while(|(a, b)| a.text == b.text)
                .count();
            let (start, end, count) = loop {
                let start = if left == 0 {
                    self.span.start_ms
                } else {
                    self.words[left - 1].end_ms
                };
                let end = if right == 0 {
                    self.span.end_ms
                } else {
                    self.words[self.words.len() - right].start_ms
                };
                let count = edited.len() - left - right;
                if count == 0 || end - start >= count as f64 || (left == 0 && right == 0) {
                    break (start, end, count);
                }
                // Adjacent words can have no gap. Include just one neighbor.
                if right > 0 {
                    right -= 1;
                } else {
                    left -= 1;
                }
            };
            let n = edited.len();
            for (i, word) in edited.iter_mut().enumerate() {
                if i < left || i >= n - right {
                    let old = &self.words[if i < left {
                        i
                    } else {
                        self.words.len() - (n - i)
                    }];
                    word.start_ms = old.start_ms;
                    word.end_ms = old.end_ms;
                } else {
                    let dx = (end - start) / count as f64;
                    word.start_ms = start + (i - left) as f64 * dx;
                    word.end_ms = start + (i + 1 - left) as f64 * dx;
                }
            }
            self.words = edited;
        }
    }

    /// Fit any overlapping recognition tokens into the available span.
    /// Reserve space for each remaining word, even after an extreme trim.
    fn ordered_words(&self) -> Vec<Word> {
        let mut words = self.words.clone();
        words.retain(|w| !w.text.trim().is_empty());
        if words.is_empty() {
            return self.distribute();
        }
        words.sort_by(|a, b| a.start_ms.total_cmp(&b.start_ms));
        let count = words.len();
        let step = (self.span.duration() / count as f64).min(1.);
        let mut cursor = self.span.start_ms;
        for (i, w) in words.iter_mut().enumerate() {
            let last = self.span.end_ms - (count - i - 1) as f64 * step;
            w.start_ms = w.start_ms.max(cursor).min((last - step).max(cursor));
            w.end_ms = w.end_ms.max(w.start_ms + step).min(last);
            cursor = w.end_ms;
        }
        words
    }

    pub fn resize(&mut self, start: f64, end: f64) {
        if !self.words.is_empty() {
            let old = self.span.start_ms;
            let scale = (end - start) / self.span.duration().max(f64::EPSILON);
            let map = |t: f64| start + (t - old) * scale;
            for w in &mut self.words {
                w.start_ms = map(w.start_ms);
                w.end_ms = map(w.end_ms);
            }
        }
        self.span.start_ms = start;
        self.span.end_ms = end;
        if !self.words.is_empty() {
            self.words = self.ordered_words();
        }
    }
}

impl Edit {
    pub fn caption_order(&self) -> Vec<usize> {
        let mut order = (0..self.auto_captions.len()).collect::<Vec<_>>();
        order.sort_by(|&a, &b| compare(&self.auto_captions[a], &self.auto_captions[b]));
        order
    }
    pub fn split_caption(&mut self, index: usize, at: f64) -> Result<()> {
        let Some(cue) = self.auto_captions.get(index) else {
            return Err("Select a caption.".into());
        };
        if !at.is_finite() || at < cue.span.start_ms || at > cue.span.end_ms {
            return Err("Place the playhead inside the caption.".into());
        }
        let mut words = cue.ordered_words();
        let boundary = |i: usize| ((words[i - 1].end_ms + words[i].start_ms) * 0.5 - at).abs();
        let split = (1..words.len())
            .min_by(|&a, &b| boundary(a).total_cmp(&boundary(b)))
            .ok_or("A caption needs at least two words to split.")?;
        let mut right = cue.clone();
        right.span.id = self.caption_id();
        right.words = words.split_off(split);
        right.span.start_ms = right.words[0].start_ms;
        right.words_to_text();
        let left = &mut self.auto_captions[index];
        left.span.end_ms = words[split - 1].end_ms;
        left.words = words;
        left.words_to_text();
        self.auto_captions.insert(index + 1, right);
        Ok(())
    }
    pub fn merge_next_caption(&mut self, index: usize) -> Result<usize> {
        let order = self.caption_order();
        let next = order
            .windows(2)
            .find(|v| v[0] == index)
            .map(|v| v[1])
            .ok_or("There is no following caption.")?;
        let mut words = self.auto_captions[index].ordered_words();
        let right = &self.auto_captions[next];
        let mut tail = right.ordered_words();
        if words.is_empty() || tail.is_empty() {
            return Err("Enter text in both captions before merging.".into());
        }
        // The first word in an independent recognition segment often
        // lacks a preceding space. Avoid joining two Latin words together.
        if tail[0].text.starts_with(|c: char| c.is_alphanumeric()
            && !matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')) {
            tail[0].leading_space = true;
        }
        words.append(&mut tail);
        let end = right.span.end_ms;
        let left = &mut self.auto_captions[index];
        left.span.end_ms = left.span.end_ms.max(end);
        left.words = words;
        left.words = left.ordered_words();
        left.words_to_text();
        self.auto_captions.remove(next);
        Ok(if next < index { index - 1 } else { index })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{
        model::{Project, Span},
        subtitles,
        timeline::{Item, Map},
    };

    fn sample() -> Cue {
        Cue {
            span: Span::new("caption-7", 100., 1700.),
            words: vec![
                Word {
                    text: "One".into(),
                    start_ms: 100.,
                    end_ms: 400.,
                    leading_space: false,
                },
                Word {
                    text: "two".into(),
                    start_ms: 500.,
                    end_ms: 1000.,
                    leading_space: true,
                },
                Word {
                    text: "three.".into(),
                    start_ms: 1200.,
                    end_ms: 1700.,
                    leading_space: true,
                },
            ],
            text: "One two three.".into(),
            ..Default::default()
        }
    }

    #[test]
    fn splitting_uses_the_nearest_pair_of_words_and_merge_preserves_the_left_id() {
        let mut e = Edit::default();
        e.initialize(2000.).unwrap();
        e.auto_captions.push(sample());
        assert!(e.split(Item::Caption(0), f64::NAN).is_err());
        e.split(Item::Caption(0), 890.).unwrap();
        assert_eq!(e.auto_captions[0].text, "One two");
        assert_eq!(e.auto_captions[0].span, Span::new("caption-7", 100., 1000.));
        assert_eq!(e.auto_captions[1].text, "three.");
        assert_eq!(
            e.auto_captions[1].span,
            Span::new("caption-8", 1200., 1700.)
        );
        let old = e.clone();
        assert!(e.split(Item::Caption(1), 1380.).is_err());
        assert!(e.merge_next_caption(1).is_err());
        assert_eq!(old, e);
        e.auto_captions.reverse();
        assert_eq!(e.merge_next_caption(1).unwrap(), 0);
        assert_eq!(e.auto_captions, [sample()]);
        e.auto_captions[0].words.clear();
        e.split(Item::Caption(0), 600.).unwrap();
        assert_eq!(e.auto_captions[0].text, "One");
        assert_eq!(e.auto_captions[1].text, "two three.");
    }

    #[test]
    fn an_insertion_or_deletion_preserves_other_timings() {
        let mut c = sample();
        c.text = "One and two three.".into();
        c.edited_text();
        assert_eq!(c.words[0].end_ms, 400.);
        assert_eq!(c.words[1].end_ms, 500.);
        assert_eq!(c.words[2].start_ms, 500.);
        assert_eq!(c.words[3].start_ms, 1200.);
        c.text = "One three.".into();
        c.edited_text();
        assert_eq!(c.words[0].end_ms, 400.);
        assert_eq!(c.words[1].start_ms, 1200.);
        c.text = "One three. Again".into();
        c.edited_text();
        assert_eq!(c.words.last().unwrap().end_ms, 1700.);
        assert!(c.words.iter().all(|w| w.end_ms > w.start_ms));
        assert!(c.words.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
    }

    #[test]
    fn editing_and_retiming_keep_real_words_ordered_even_in_a_very_short_cue() {
        let mut e = Edit::default();
        e.initialize(4000.).unwrap();
        e.auto_captions.push(sample());
        let c = &mut e.auto_captions[0];
        c.text = "One two more.".into();
        c.edited_text();
        assert_eq!(c.words[2].start_ms, 1200.);
        assert_eq!(c.words[2].text, "more.");
        e.set_range(Item::Caption(0), 200., 3400., false).unwrap();
        assert_eq!(e.auto_captions[0].words[1].start_ms, 1000.);
        assert_eq!(e.auto_captions[0].words[1].end_ms, 2000.);
        e.set_range(Item::Caption(0), 50., 51., false).unwrap();
        let c = &mut e.auto_captions[0];
        assert_eq!(c.span.end_ms, 53.);
        assert!(c.words.iter().all(|w| w.end_ms - w.start_ms >= 1.));
        assert!(c.words.windows(2).all(|w| w[0].end_ms <= w[1].start_ms));
        c.text = "Two words".into();
        c.edited_text();
        assert_eq!(c.words.len(), 2);
        c.words.clear();
        c.edited_text();
        assert!(c.words.is_empty());
    }

    #[test]
    fn cuts_remove_hidden_words_and_round_trip_through_project_and_subtitle_clocks() {
        let mut p = Project {
            video_path: "source.mov".into(),
            ..Default::default()
        };
        let e = &mut p.editor;
        e.initialize(2500.).unwrap();
        e.auto_captions.push(sample());
        let mut cut = Cue {
            span: Span::new("deleted", 600., 900.),
            text: "removed".into(),
            ..Default::default()
        };
        e.auto_captions.push(cut.clone());
        e.split(Item::Video(0), 450.).unwrap();
        e.split(Item::Video(1), 1100.).unwrap();
        e.delete(Item::Video(1)).unwrap();
        assert_eq!(e.auto_captions.len(), 1);
        assert_eq!(e.auto_captions[0].text, "One three.");
        e.retime(1, 2.).unwrap();
        assert_eq!(e.auto_captions[0].words[1].start_ms, 1150.);
        let map = Map::new(e);
        let projected = map.project_cues(&e.auto_captions);
        assert_eq!(projected[0].span, Span::new("caption-7", 100., 750.));
        assert_eq!(projected[0].words[1].start_ms, 500.);
        assert_eq!(subtitles::align(projected.clone(), &map), e.auto_captions);
        let srt = subtitles::serialize(&projected, false);
        assert!(srt.contains("One three.") && !srt.contains("two"));
        // Simulate a legacy project still holding an invisible and a
        // collapsed cue. A broken caption must never strand the video.
        let json = serde_json::from_slice(&p.encode(2500.).unwrap()).unwrap();
        let mut loaded = Project::decode(json).unwrap();
        loaded.editor.auto_captions.push(cut.clone());
        cut.span.start_ms = cut.span.end_ms;
        loaded.editor.auto_captions.push(cut);
        loaded.editor.initialize(2500.).unwrap();
        assert_eq!(loaded.editor.auto_captions, p.editor.auto_captions);
        loaded
            .editor
            .set_range(Item::Video(0), 0., 90., false)
            .unwrap();
        assert_eq!(loaded.editor.auto_captions[0].text, "three.");
        assert_eq!(loaded.editor.auto_captions[0].span.start_ms, 1100.);
        loaded.editor.delete(Item::Video(1)).unwrap();
        assert!(loaded.editor.auto_captions.is_empty());
    }

    #[test]
    fn cuts_do_not_move_boundary_words_or_add_spaces_to_non_latin_subtitles() {
        let mut edit = Edit::default();
        edit.initialize(3500.).unwrap();
        edit.split(Item::Video(0), 500.).unwrap();
        edit.split(Item::Video(1), 1500.).unwrap();
        edit.delete(Item::Video(1)).unwrap();
        let mut c = sample();
        for (w, text) in c.words.iter_mut().zip(["你好", "世界", "！"]) {
            w.text = text.into();
            w.leading_space = false;
        }
        c.words[2].start_ms = 1500.;
        c.words_to_text();
        let map = Map::new(&edit);
        let v = map.project_cues(&[c]);
        assert_eq!(v[0].text, "你好！");
        assert_eq!(v[0].words.len(), 2);
        assert_eq!(v[0].words[1].start_ms, 500.);
        let aligned = subtitles::align(
            vec![
                Cue {
                    span: Span::new("left", 1., 500.),
                    ..Default::default()
                },
                Cue {
                    span: Span::new("right", 500., 600.),
                    ..Default::default()
                },
            ],
            &map,
        );
        assert_eq!(aligned[0].span.end_ms, 500.);
        assert_eq!(aligned[1].span.start_ms, 1500.);
    }
}
