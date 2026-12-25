//! ISO BMFF / QuickTime metadata missing from generic audio demuxers. Walk
//! bounded boxes, skip mdat without reading it, and keep movie and track times
//! in their original scales until the final conversion to milliseconds.
use super::{Info, presentation};
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
};

type Result<T> = io::Result<T>;
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid MP4 track or fragment.")
}

#[derive(Copy, Clone)]
struct Atom {
    tag: [u8; 4],
    start: u64,
    end: u64,
}

struct Input {
    file: BufReader<File>,
    remaining: u32,
}
impl Input {
    fn next(&mut self, parent: &mut Atom) -> Result<Option<Atom>> {
        if parent.start == parent.end {
            return Ok(None);
        }
        self.remaining = self.remaining.checked_sub(1).ok_or_else(invalid)?;
        let header = self.bytes::<8>(*parent, 0)?;
        let mut size = u32::from_be_bytes(header[..4].try_into().unwrap()) as u64;
        let tag = header[4..].try_into().unwrap();
        let mut start = parent.start + 8;
        if size == 0 {
            size = parent.end - parent.start
        } else if size == 1 {
            size = u64::from_be_bytes(self.bytes(*parent, 8)?);
            start += 8;
        }
        let end = parent
            .start
            .checked_add(size)
            .filter(|e| *e <= parent.end && *e >= start)
            .ok_or_else(invalid)?;
        parent.start = end;
        Ok(Some(Atom { tag, start, end }))
    }
    fn position(&mut self, a: Atom, offset: u64, count: u64) -> Result<()> {
        let pos = a.start.checked_add(offset).ok_or_else(invalid)?;
        if pos > a.end || count > a.end - pos {
            return Err(invalid());
        }
        // Seeking within a buffered table avoids a syscall per sample.
        let current = self.file.stream_position()?;
        if pos != current {
            self.file.seek(SeekFrom::Start(pos))?;
        }
        Ok(())
    }
    fn bytes<const N: usize>(&mut self, a: Atom, offset: u64) -> Result<[u8; N]> {
        self.position(a, offset, N as u64)?;
        let mut b = [0; N];
        self.file.read_exact(&mut b)?;
        Ok(b)
    }
    fn word(&mut self, a: Atom, offset: u64) -> Result<u32> {
        Ok(u32::from_be_bytes(self.bytes(a, offset)?))
    }
    fn time(&mut self, a: Atom, offset: u64, long: bool) -> Result<u64> {
        if long {
            Ok(u64::from_be_bytes(self.bytes(a, offset)?))
        } else {
            Ok(self.word(a, offset)? as u64)
        }
    }
    fn scale_and_duration(&mut self, a: Atom) -> Result<(u32, u64)> {
        let long = self.bytes::<1>(a, 0)?[0] == 1;
        let p = if long { 20 } else { 12 };
        let scale = self.word(a, p)?;
        if scale == 0 {
            return Err(invalid());
        }
        let ticks = self.time(a, p + 4, long)?;
        Ok((
            scale,
            if ticks == u64::MAX || !long && ticks == u32::MAX as u64 {
                0
            } else {
                ticks
            },
        ))
    }
}

#[derive(Default, Debug)]
struct Clock {
    frames: u64,
    ticks: u64,
    step: u32,
}
impl Clock {
    fn add(&mut self, count: u32, delta: u32) -> Result<()> {
        if count == 0 || delta == 0 {
            return Ok(());
        }
        self.frames = self.frames.checked_add(count as u64).ok_or_else(invalid)?;
        self.ticks = self
            .ticks
            .checked_add(count as u64 * delta as u64)
            .ok_or_else(invalid)?;
        if self.step == 0 || delta < self.step {
            self.step = delta
        }
        Ok(())
    }
    fn fps(&self, scale: u32) -> f64 {
        if self.step == 0 || self.ticks == 0 {
            return 30.;
        }
        let avg = self.frames as f64 * scale as f64 / self.ticks as f64;
        let nominal = scale as f64 / self.step as f64;
        if nominal <= 120. && nominal > avg * 1.01 {
            nominal
        } else if avg.is_finite() && avg > 0. {
            avg
        } else {
            30.
        }
    }
}

#[derive(Default, Debug)]
struct Track {
    id: u32,
    kind: [u8; 4],
    mix: Option<[bool; 2]>,
    scale: u32,
    media_ticks: u64,
    movie_ticks: u64,
    empty_ticks: u64,
    trim_ticks: Option<u64>,
    angle: u32,
    width: u32,
    height: u32,
    clock: Clock,
    first: Option<u64>,
    end: u64,
    default_step: u32,
}

impl Track {
    fn read(&mut self, r: &mut Input, mut root: Atom, depth: u8) -> Result<()> {
        if depth > 5 {
            return Err(invalid());
        }
        while let Some(a) = r.next(&mut root)? {
            match &a.tag {
                b"mdia" | b"minf" | b"stbl" | b"edts" => self.read(r, a, depth + 1)?,
                b"tkhd" => {
                    let long = r.bytes::<1>(a, 0)?[0] == 1;
                    self.id = r.word(a, if long { 20 } else { 12 })?;
                    let p = if long { 52 } else { 40 };
                    let x = r.word(a, p)? as i32;
                    let y = r.word(a, p + 4)? as i32;
                    // Positive matrix y is a clockwise display rotation.
                    self.angle = if y.unsigned_abs() > x.unsigned_abs() {
                        if y > 0 { 90 } else { 270 }
                    } else if x < 0 {
                        180
                    } else {
                        0
                    };
                    self.width = r.word(a, p + 36)? >> 16;
                    self.height = r.word(a, p + 40)? >> 16;
                }
                b"hdlr" if depth == 1 => {
                    self.kind = r.bytes(a, 8)?;
                    if &self.kind == b"soun" && a.end - a.start > 24 {
                        let n = (a.end - a.start - 24).min(128) as usize;
                        let mut name = [0u8; 128];
                        r.position(a, 24, n as u64)?;
                        r.file.read_exact(&mut name[..n])?;
                        let mut label = &name[..n];
                        // MOV uses a Pascal string, MP4 a null-terminated one.
                        if label[0] as usize == n - 1 {
                            label = &label[1..]
                        }
                        let label = label.split(|&b| b == 0).next().unwrap_or_default();
                        self.mix = crate::encoder::quick_sources(label);
                    }
                }
                b"mdhd" => (self.scale, self.media_ticks) = r.scale_and_duration(a)?,
                b"elst" => {
                    let long = r.bytes::<1>(a, 0)?[0] == 1;
                    let entries = r.word(a, 4)?;
                    if entries > 65536 {
                        return Err(invalid());
                    }
                    let size = if long { 8 } else { 4 };
                    let mut p = 8;
                    let mut leading = true;
                    for _ in 0..entries {
                        let ticks = r.time(a, p, long)?;
                        let media = r.time(a, p + size, long)?;
                        leading &= media == if long { u64::MAX } else { u32::MAX as u64 };
                        if !leading && self.trim_ticks.is_none() && media <= i64::MAX as u64 {
                            self.trim_ticks = Some(media);
                        }
                        if leading {
                            self.empty_ticks =
                                self.empty_ticks.checked_add(ticks).ok_or_else(invalid)?;
                        }
                        self.movie_ticks =
                            self.movie_ticks.checked_add(ticks).ok_or_else(invalid)?;
                        p += size * 2 + 4;
                    }
                }
                b"stts" => {
                    let n = r.word(a, 4)?;
                    if n > 80_000_000 {
                        return Err(invalid());
                    }
                    r.position(a, 8, 8 * n as u64)?;
                    for _ in 0..n {
                        let mut entry = [0; 8];
                        r.file.read_exact(&mut entry)?;
                        self.clock.add(
                            u32::from_be_bytes(entry[..4].try_into().unwrap()),
                            u32::from_be_bytes(entry[4..].try_into().unwrap()),
                        )?;
                    }
                }
                b"stsd" if &self.kind == b"vide" && a.end - a.start >= 44 => {
                    let dims = r.word(a, 40)?;
                    if dims >> 16 > 0 && dims & 65535 > 0 {
                        self.width = dims >> 16;
                        self.height = dims & 65535;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn interval(&self, movie_scale: u32) -> (f64, f64) {
        let unit = 1000. / self.scale.max(1) as f64;
        let start = self.first.unwrap_or(0) as f64 * unit;
        let movie = 1000. / movie_scale.max(1) as f64;
        if self.movie_ticks > self.empty_ticks && movie_scale > 0 {
            let ticks = self.movie_ticks - self.empty_ticks;
            let rounded = ticks as f64 * movie;
            let raw = self.clock.ticks as f64 * unit;
            // Keep fractional frame tails when elst merely rounds to movie ticks.
            let duration = if raw > 0. && (raw - rounded).abs() < movie.min(1.01) {
                raw
            } else {
                rounded
            };
            (self.empty_ticks as f64 * movie, duration)
        } else {
            let ticks = self.end.max(self.media_ticks).max(self.clock.ticks);
            (start, (ticks as f64 * unit - start).max(0.))
        }
    }
}

fn fragment(r: &mut Input, mut root: Atom, tracks: &mut [Track]) -> Result<()> {
    let mut current = None;
    let mut step = 0;
    let mut base = None;
    while let Some(a) = r.next(&mut root)? {
        match &a.tag {
            b"tfhd" => {
                let flags = r.word(a, 0)?;
                let id = r.word(a, 4)?;
                let Some(i) = tracks.iter().position(|t| t.id == id) else {
                    return Ok(());
                };
                current = Some(i);
                let mut p = 8;
                if flags & 1 != 0 {
                    p += 8
                }
                if flags & 2 != 0 {
                    p += 4
                }
                step = if flags & 8 != 0 {
                    r.word(a, p)?
                } else {
                    tracks[i].default_step
                };
            }
            b"tfdt" => {
                let long = r.bytes::<1>(a, 0)?[0] == 1;
                base = Some(r.time(a, 4, long)?);
            }
            b"trun" => {
                let track = &mut tracks[current.ok_or_else(invalid)?];
                let start = base
                    .take()
                    .unwrap_or_else(|| track.end.max(track.media_ticks));
                let before = track.clock.ticks;
                let flags = r.word(a, 0)?;
                let count = r.word(a, 4)?;
                let mut p = 8;
                if flags & 1 != 0 {
                    p += 4
                }
                if flags & 4 != 0 {
                    p += 4
                }
                let stride = (flags & 0xf00).count_ones() as usize * 4;
                r.position(a, p, stride as u64 * count as u64)?;
                if flags & 0x100 == 0 {
                    track.clock.add(count, step)?;
                } else {
                    if count > 80_000_000 {
                        return Err(invalid());
                    }
                    let mut entry = [0; 16];
                    for _ in 0..count {
                        r.file.read_exact(&mut entry[..stride])?;
                        track
                            .clock
                            .add(1, u32::from_be_bytes(entry[..4].try_into().unwrap()))?;
                    }
                }
                track.first.get_or_insert(start);
                track.end = track.end.max(
                    start
                        .checked_add(track.clock.ticks - before)
                        .ok_or_else(invalid)?,
                );
            }
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn probe(path: &Path) -> Result<Info> {
    let file = File::open(path)?;
    let mut root = Atom {
        tag: [0; 4],
        start: 0,
        end: file.metadata()?.len(),
    };
    let mut r = Input {
        file: BufReader::new(file),
        remaining: 2_000_000,
    };
    let mut tracks = Vec::new();
    let mut defaults = Vec::new();
    let mut scale = 0;
    let mut duration = 0;
    while let Some(mut a) = r.next(&mut root)? {
        match &a.tag {
            b"moov" => {
                while let Some(mut b) = r.next(&mut a)? {
                    match &b.tag {
                        b"mvhd" => (scale, duration) = r.scale_and_duration(b)?,
                        b"trak" => {
                            if tracks.len() >= 256 {
                                return Err(invalid());
                            }
                            let mut track = Track::default();
                            track.read(&mut r, b, 0)?;
                            tracks.push(track);
                        }
                        b"mvex" => {
                            while let Some(item) = r.next(&mut b)? {
                                if &item.tag == b"trex" {
                                    if defaults.len() >= 256 {
                                        return Err(invalid());
                                    }
                                    defaults.push((r.word(item, 4)?, r.word(item, 12)?));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                for t in &mut tracks {
                    if let Some((_, step)) = defaults.iter().find(|(id, _)| t.id == *id) {
                        t.default_step = *step
                    }
                }
            }
            b"moof" => {
                while let Some(b) = r.next(&mut a)? {
                    if &b.tag == b"traf" {
                        fragment(&mut r, b, &mut tracks)?
                    }
                }
            }
            _ => {}
        }
    }
    let mut info = Info::default();
    let mut first = f64::INFINITY;
    let mut last = 0_f64;
    let mut video = None;
    for t in tracks {
        let (at, len) = t.interval(scale);
        match &t.kind {
            b"soun" => {
                info.audio_count += 1;
                info.audio_offsets_ms.push(
                    at - t.trim_ticks.unwrap_or_default() as f64 * 1000. / t.scale.max(1) as f64,
                );
                if info.audio_count == 1 {
                    info.quick_sources = t.mix
                } else {
                    info.quick_sources = None
                }
            }
            b"vide" if video.is_none() && t.width > 0 && t.height > 0 => {
                info.width = t.width;
                info.height = t.height;
                info.rotation = t.angle;
                info.fps = t.clock.fps(t.scale);
                video = Some((at, len));
            }
            _ => continue,
        }
        first = first.min(at);
        last = last.max(at + len);
    }
    if !first.is_finite() {
        return Err(invalid());
    }
    let fallback = if last > first {
        last - first
    } else {
        duration as f64 * 1000. / scale.max(1) as f64
    };
    info.duration = presentation(video, first, fallback);
    info.video_delay_ms = video.map_or(0., |(at, _)| (at - first).max(0.));
    for ms in &mut info.audio_offsets_ms {
        *ms -= first;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_shared_preroll_and_retains_a_later_video_start() {
        let t = Track {
            movie_ticks: 5600,
            empty_ticks: 1600,
            scale: 48000,
            ..Default::default()
        };
        let interval = t.interval(1000);
        assert_eq!(interval, (1600., 4000.));
        assert_eq!(presentation(Some(interval), 1000., 9000.), 4600.);
        assert_eq!(presentation(Some((1600., 0.)), 1000., 4600.), 4600.);
    }
    #[test]
    fn fractional_and_variable_rate() {
        let mut clock = Clock::default();
        clock.add(120, 1001).unwrap();
        assert_eq!(clock.fps(30000), 30000. / 1001.);
        clock.add(1, 30030).unwrap();
        assert_eq!(clock.fps(30000), 30000. / 1001.);
    }
    #[test]
    fn malformed_boxes_cannot_read_past_the_parent() {
        for data in [
            b"\0\0\0\x04moov".as_slice(),
            b"\0\0\0\x01moov\xff\xff\xff\xff\xff\xff\xff\xff",
            b"\0\0\0\x10moov\0\0\0\x11trak",
        ] {
            let f = tempfile::NamedTempFile::new().unwrap();
            std::fs::write(f.path(), data).unwrap();
            assert!(probe(f.path()).is_err());
        }
    }
}
