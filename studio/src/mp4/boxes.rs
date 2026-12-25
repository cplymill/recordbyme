//! ISO BMFF boxes shared by recoverable recordings and fast-start exports.
//! All numeric fields here are big endian. Movie/track times are 64-bit.
use super::{Movie, Sample};
use crate::stream::AUDIO_CONFIG;

#[derive(Default)]
struct Boxes(Vec<u8>);
impl Boxes {
    fn atom(&mut self, id: &[u8; 4], body: impl FnOnce(&mut Self)) {
        let from = self.0.len();
        self.u32(0);
        self.add(id);
        body(self);
        let length = (self.0.len() - from) as u32;
        self.0[from..from + 4].copy_from_slice(&length.to_be_bytes());
    }
    fn full(&mut self, id: &[u8; 4], flags: u32, body: impl FnOnce(&mut Self)) {
        self.atom(id, |b| {
            b.u32(flags);
            body(b)
        });
    }
    fn add(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b)
    }
    fn u16(&mut self, v: u16) {
        self.add(&v.to_be_bytes())
    }
    fn u32(&mut self, v: u32) {
        self.add(&v.to_be_bytes())
    }
    fn u64(&mut self, v: u64) {
        self.add(&v.to_be_bytes())
    }
    fn zero(&mut self, n: usize) {
        self.0.resize(self.0.len() + n, 0)
    }
    fn matrix(&mut self) {
        for v in [65536, 0, 0, 0, 65536, 0, 0, 0, 1 << 30] {
            self.u32(v)
        }
    }
    fn avc(&mut self, m: &Movie) {
        self.atom(b"avc1", |b| {
            b.zero(6);
            b.u16(1);
            b.zero(16);
            b.u16(m.q.width as u16);
            b.u16(m.q.height as u16);
            b.u32(72 << 16);
            b.u32(72 << 16);
            b.zero(4);
            b.u16(1);
            b.zero(32);
            b.u16(24);
            b.u16(0xffff);
            b.atom(b"avcC", |b| b.add(&m.avc));
            b.atom(b"colr", |b| {
                b.add(b"nclx");
                b.u16(1);
                b.u16(1);
                b.u16(1);
                b.add(&[0]); // BT.709, limited range
            });
        });
    }
    fn aac(&mut self, bitrate: u32) {
        self.atom(b"mp4a", |b| {
            b.zero(6);
            b.u16(1);
            b.zero(8);
            b.u16(2);
            b.u16(16);
            b.zero(4);
            b.u32(48000 << 16);
            b.full(b"esds", 0, |b| {
                // ES_Descriptor, DecoderConfigDescriptor, DecoderSpecificInfo
                // and SLConfigDescriptor. Each length excludes tag and length.
                b.add(&[3, 25, 0, 2, 0, 4, 17, 0x40, 0x15, 0, 6, 0]);
                b.u32(bitrate);
                b.u32(bitrate);
                b.add(&[5, 2]);
                b.add(&AUDIO_CONFIG);
                b.add(&[6, 1, 2]);
            })
        });
    }

    fn table(&mut self, m: &Movie, audio: bool, entries: &[Sample]) {
        let count = entries.len() as u32;
        self.atom(b"stbl", |b| {
            b.full(b"stsd", 0, |b| {
                b.u32(1);
                if audio {
                    b.aac(m.audio_kbps * 1000)
                } else {
                    b.avc(m)
                }
            });
            b.full(b"stts", 0, |b| {
                b.u32(u32::from(count > 0));
                if count > 0 {
                    b.u32(count);
                    b.u32(if audio { 1024 } else { 1000 })
                }
            });
            b.full(b"stsc", 0, |b| {
                b.u32(u32::from(count > 0));
                if count > 0 {
                    b.u32(1);
                    b.u32(1);
                    b.u32(1)
                }
            });
            b.full(b"stsz", 0, |b| {
                b.u32(0);
                b.u32(count);
                for s in entries {
                    b.u32(s.size)
                }
            });
            b.full(b"co64", 0, |b| {
                b.u32(count);
                for s in entries {
                    b.u64(s.offset)
                }
            });
            if !audio && count > 0 {
                b.full(b"stss", 0, |b| {
                    b.u32(entries.iter().filter(|s| s.key).count() as u32);
                    for (i, s) in entries.iter().enumerate() {
                        if s.key {
                            b.u32(i as u32 + 1)
                        }
                    }
                });
            }
        })
    }
    fn track(&mut self, m: &Movie, audio: bool) {
        let index = usize::from(audio);
        let id = index as u32 + 1;
        let scale = if audio { 48000 } else { m.q.fps * 1000 };
        let duration = m.counts[index] * if audio { 1024 } else { 1000 };
        let ticks = duration * 48000 / u64::from(scale);
        let label = if audio { &m.label } else { "RES Producer" };
        self.atom(b"trak", |b| {
            b.full(b"tkhd", 0x01000007, |b| {
                b.zero(16);
                b.u32(id);
                b.zero(4);
                b.u64(ticks);
                b.zero(12);
                b.u16(if audio { 256 } else { 0 });
                b.zero(2);
                b.matrix();
                b.u32(if audio { 0 } else { m.q.width << 16 });
                b.u32(if audio { 0 } else { m.q.height << 16 });
            });
            b.atom(b"mdia", |b| {
                b.full(b"mdhd", 1 << 24, |b| {
                    b.zero(16);
                    b.u32(scale);
                    b.u64(if m.fragmented { 0 } else { duration });
                    b.u16(0x55c4);
                    b.u16(0); // language und
                });
                b.full(b"hdlr", 0, |b| {
                    b.zero(4);
                    b.add(if audio { b"soun" } else { b"vide" });
                    b.zero(12);
                    b.add(label.as_bytes());
                    b.zero(1);
                });
                b.atom(b"minf", |b| {
                    if audio {
                        b.full(b"smhd", 0, |b| b.zero(4))
                    } else {
                        b.full(b"vmhd", 1, |b| b.zero(8))
                    }
                    b.atom(b"dinf", |b| {
                        b.full(b"dref", 0, |b| {
                            b.u32(1);
                            b.full(b"url ", 1, |_| {});
                        })
                    });
                    b.table(m, audio, &m.index[index]);
                });
            });
        });
    }
}
pub(super) fn init(m: &Movie) -> Vec<u8> {
    let mut b = Boxes::default();
    b.atom(b"ftyp", |b| {
        b.add(b"isom");
        b.u32(512);
        b.add(b"isomiso6avc1mp41")
    });
    let duration = (m.counts[0] * 48000 / u64::from(m.q.fps)).max(m.counts[1] * 1024);
    b.atom(b"moov", |b| {
        b.full(b"mvhd", 1 << 24, |b| {
            b.zero(16);
            b.u32(48000);
            b.u64(duration);
            b.u32(65536);
            b.u16(256);
            b.zero(10);
            b.matrix();
            b.zero(24);
            b.u32(3);
        });
        b.track(m, false);
        if m.audio_kbps != 0 {
            b.track(m, true)
        }
        if m.fragmented {
            b.atom(b"mvex", |b| {
                b.full(b"mehd", 1 << 24, |b| b.u64(duration));
                for id in 1..=if m.audio_kbps > 0 { 2 } else { 1 } {
                    b.full(b"trex", 0, |b| {
                        b.u32(id);
                        b.u32(1);
                        b.u32(if id == 1 { 1000 } else { 1024 });
                        b.zero(8);
                    });
                }
            });
        }
    });
    b.0
}

pub(super) fn fragment(m: &Movie, base: u32) -> Vec<u8> {
    let mut b = Boxes::default();
    let mut offset = base;
    b.atom(b"moof", |b| {
        b.full(b"mfhd", 0, |b| b.u32(m.sequence));
        for (i, samples) in m.part.iter().enumerate() {
            if samples.is_empty() {
                continue;
            }
            let step = if i == 0 { 1000 } else { 1024 };
            b.atom(b"traf", |b| {
                b.full(b"tfhd", 0x020008, |b| {
                    b.u32(1 + i as u32);
                    b.u32(step)
                });
                b.full(b"tfdt", 1 << 24, |b| {
                    b.u64((m.counts[i] - samples.len() as u64) * u64::from(step))
                });
                b.full(b"trun", 0x601, |b| {
                    b.u32(samples.len() as u32);
                    b.u32(offset);
                    for (key, data) in samples {
                        b.u32(data.len() as u32);
                        b.u32(if *key { 0x02000000 } else { 0x01010000 });
                        offset += data.len() as u32;
                    }
                });
            });
        }
    });
    b.0
}

pub(super) fn random_access(m: &Movie) -> Vec<u8> {
    let mut b = Boxes::default();
    b.atom(b"mfra", |b| {
        b.full(b"tfra", 1 << 24, |b| {
            b.u32(1);
            b.u32(0);
            b.u32(m.fragments.len() as u32);
            for &(time, offset) in &m.fragments {
                b.u64(time);
                b.u64(offset);
                b.add(&[1, 1, 1]);
            }
        });
        let size = b.0.len() as u32 + 16;
        b.full(b"mfro", 0, |b| b.u32(size));
    });
    b.0
}
