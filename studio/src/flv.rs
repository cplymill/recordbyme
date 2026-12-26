//! Encode once. Each destination receives its own bounded queue
//! starting with codec configuration and a fresh keyframe, rebased to zero.
use bytes::Bytes;
use std::{
    io::{self, Read, Write},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
};

const MAX_PAYLOAD: usize = 0xff_ffff; // FLV and RTMP use a 24-bit size field.
pub const HEADER: &[u8] = b"FLV\x01\x05\x00\x00\x00\x09\x00\x00\x00\x00";

#[derive(Clone)]
pub struct Tag {
    pub video: bool,
    pub ms: u32,
    pub data: Bytes,
}

impl Tag {
    pub fn write(&self, out: &mut impl Write) -> io::Result<()> {
        if self.data.len() > MAX_PAYLOAD {
            return Err(io::Error::other("Oversized encoder packet"));
        }
        let mut head = [0; 11];
        head[0] = if self.video { 9 } else { 8 };
        let len = self.data.len() as u32;
        head[1..4].copy_from_slice(&len.to_be_bytes()[1..]);
        head[4..8].copy_from_slice(&self.ms.rotate_left(8).to_be_bytes());
        out.write_all(&head)?;
        out.write_all(&self.data)?;
        out.write_all(&(len + 11).to_be_bytes())
    }

    pub fn is_keyframe(&self) -> bool {
        self.video && self.data.starts_with(&[0x17, 1])
    }
}

struct Sink {
    id: usize,
    start: Option<u32>,
    end: Option<u32>,
    tx: SyncSender<Tag>,
}

#[derive(Default)]
struct Fan {
    headers: [Option<Tag>; 2],
    sinks: Vec<Sink>,
    closed: bool,
}

#[derive(Default, Clone)]
pub struct Hub(Arc<Mutex<Fan>>);

impl Hub {
    pub fn subscribe(&self, id: usize) -> Receiver<Tag> {
        let (tx, rx) = mpsc::sync_channel(240);
        let mut fan = self.0.lock().unwrap();
        if !fan.closed {
            fan.sinks.push(Sink {
                id,
                start: None,
                end: None,
                tx,
            });
        }
        rx
    }

    pub fn remove(&self, id: usize) {
        self.0.lock().unwrap().sinks.retain(|s| s.id != id);
    }

    /// Mark only existing network subscribers. The encoder can finish their
    /// last packets without interrupting the local writer or a later broadcast.
    pub fn finish_streams_at(&self, ms: u32) {
        for sink in &mut self.0.lock().unwrap().sinks {
            if sink.id != 0 {
                sink.end = Some(ms);
            }
        }
    }

    pub fn close(&self) {
        let mut fan = self.0.lock().unwrap();
        fan.closed = true;
        fan.sinks.clear();
    }

    pub fn push(&self, mut tag: Tag) -> io::Result<()> {
        if !(2..=MAX_PAYLOAD).contains(&tag.data.len()) {
            return Err(io::Error::other("Invalid encoder packet size"));
        }
        let mut fan = self.0.lock().unwrap();
        if tag.data[1] == 0 {
            tag.ms = 0;
            let index = usize::from(!tag.video);
            fan.headers[index] = Some(tag);
            return Ok(());
        }
        if tag.data[1] != 1 {
            return Ok(());
        }
        let Fan { headers, sinks, .. } = &mut *fan;
        sinks.retain_mut(|sink| {
            if sink
                .end
                .is_some_and(|end| tag.ms.wrapping_sub(end) <= i32::MAX as u32)
            {
                return false;
            }
            if sink.start.is_none() {
                if !tag.is_keyframe() || headers.iter().any(Option::is_none) {
                    return true;
                }
                sink.start = Some(tag.ms);
                for h in headers.iter().flatten() {
                    if sink.tx.try_send(h.clone()).is_err() {
                        return false;
                    }
                }
            }
            let ms = tag.ms.wrapping_sub(sink.start.unwrap());
            if ms > i32::MAX as u32 {
                return true;
            }
            // A destination that falls behind disconnects independently.
            sink.tx.try_send(Tag { ms, ..tag.clone() }).is_ok()
        });
        Ok(())
    }

    pub fn read(&self, mut input: impl Read) -> io::Result<()> {
        let mut header = [0; 13];
        input.read_exact(&mut header)?;
        if header != HEADER {
            return Err(io::Error::other("Missing encoded video or audio"));
        }
        let mut head = [0; 11];
        while input.read(&mut head[..1])? != 0 {
            input.read_exact(&mut head[1..])?;
            let len = u32::from_be_bytes([0, head[1], head[2], head[3]]) as usize;
            // Bound allocation when importing an external FLV stream.
            if len > 4 * 1024 * 1024 {
                return Err(io::Error::other("Oversized encoder packet"));
            }
            let mut data = vec![0; len];
            input.read_exact(&mut data)?;
            let mut end = [0; 4];
            input.read_exact(&mut end)?;
            if u32::from_be_bytes(end) as usize != len + 11 {
                return Err(io::Error::other("Damaged encoder output"));
            }
            if matches!(head[0], 8 | 9) && len >= 2 {
                self.push(Tag {
                    video: head[0] == 9,
                    ms: u32::from_be_bytes([head[7], head[4], head[5], head[6]]),
                    data: data.into(),
                })?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn test_tag(code: u8, kind: u8, ms: u32) -> Tag {
        Tag {
            video: code != 0xaf,
            ms,
            data: Bytes::from(vec![code, kind, 42]),
        }
    }

    #[test]
    fn ending_cutoff_retains_late_packets_and_only_applies_to_existing_streams() {
        for end in [1000u32, 8, u32::MAX] {
            let hub = Hub::default();
            let local = hub.subscribe(0);
            let old = hub.subscribe(1);
            hub.push(test_tag(0x17, 0, 0)).unwrap();
            hub.push(test_tag(0xaf, 0, 0)).unwrap();
            hub.push(test_tag(0x17, 1, end.wrapping_sub(32))).unwrap();
            hub.finish_streams_at(end);
            let next = hub.subscribe(2);
            hub.push(test_tag(0x27, 1, end.wrapping_sub(12))).unwrap();
            hub.push(test_tag(0xaf, 1, end.wrapping_sub(1))).unwrap();
            hub.push(test_tag(0x17, 1, end)).unwrap();
            hub.push(test_tag(0xaf, 1, end.wrapping_add(10))).unwrap();
            let times = |rx: &Receiver<Tag>| rx.try_iter().map(|t| t.ms).collect::<Vec<_>>();
            assert_eq!(times(&old), [0, 0, 0, 20, 31]);
            assert!(matches!(
                old.try_recv(),
                Err(mpsc::TryRecvError::Disconnected)
            ));
            assert_eq!(times(&local), [0, 0, 0, 20, 31, 32, 42]);
            assert_eq!(times(&next), [0, 0, 0, 10]);
        }
    }

    #[test]
    fn a_large_keyframe_reaches_the_recording_intact() {
        let hub = Hub::default();
        let rx = hub.subscribe(1);
        hub.push(test_tag(0x17, 0, 0)).unwrap();
        hub.push(test_tag(0xaf, 0, 0)).unwrap();
        let mut bytes = vec![0; 4 * 1024 * 1024 + 1];
        bytes[..2].copy_from_slice(&[0x17, 1]);
        hub.push(Tag {
            video: true,
            ms: 0,
            data: bytes.into(),
        })
        .unwrap();
        assert_eq!(
            rx.try_iter().last().unwrap().data.len(),
            4 * 1024 * 1024 + 1
        );
    }
    #[test]
    fn rejects_oversize_before_reading_body() {
        let mut input = HEADER.to_vec();
        input.extend_from_slice(&[9, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            Hub::default().read(&input[..]).unwrap_err().to_string(),
            "Oversized encoder packet"
        );
    }

    #[test]
    fn joining_mid_stream_waits_for_both_headers_and_next_keyframe() {
        let hub = Hub::default();
        let rx = hub.subscribe(1);
        let mut buffer = HEADER.to_vec();
        for tag in [
            test_tag(0x17, 0, 0),
            test_tag(0x17, 1, 100),
            test_tag(0xaf, 0, 0),
            test_tag(0x27, 1, 200),
            test_tag(0x17, 1, 18_000_000),
            test_tag(0xaf, 1, 18_000_018),
        ] {
            tag.write(&mut buffer).unwrap();
        }
        hub.read(&buffer[..]).unwrap();
        let tags: Vec<_> = rx.try_iter().collect();
        assert_eq!(tags.iter().map(|t| t.ms).collect::<Vec<_>>(), [0, 0, 0, 18]);
        assert!(tags[2].is_keyframe());
        assert!(!tags[3].video);
    }

    #[test]
    fn stalling_or_stopping_a_sink_never_blocks_the_others() {
        let hub = Hub::default();
        let slow = hub.subscribe(0);
        let fast = hub.subscribe(1);
        hub.push(test_tag(0x17, 0, 0)).unwrap();
        hub.push(test_tag(0xaf, 0, 0)).unwrap();
        for n in 0..500 {
            hub.push(test_tag(0x17, 1, n)).unwrap();
            assert_eq!(fast.try_iter().last().unwrap().ms, n);
        }
        assert_eq!(slow.into_iter().count(), 240);
        hub.remove(1);
        assert!(fast.recv().is_err());
        hub.close();
        assert!(hub.subscribe(2).recv().is_err());
    }
}
