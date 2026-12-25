//! WASAPI microphones and render-device loopback in one 48 kHz stereo mix.
mod cleanup;
use crate::input::RATE;
use cleanup::Microphone;
pub use cleanup::{Cleanup, Reference};
use cpal::{
    Device, FromSample, SampleFormat, SizedSample, Stream,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Instant,
};

type Stereo = [f32; 2];
const MAX_FRAMES: usize = RATE as usize / 5;

#[derive(Default)]
struct Buffer {
    frames: VecDeque<Stereo>,
    meter: Option<(Instant, f32)>,
    lost: bool,
}

#[derive(Default, Clone)]
pub struct Feed(Arc<Mutex<Buffer>>);

impl Feed {
    fn capture(&self, samples: &[Stereo]) {
        let peak = samples
            .iter()
            .flatten()
            .fold(0f32, |peak, s| peak.max(s.abs()));
        let mut b = self.0.lock().unwrap();
        b.frames.extend(samples.iter().copied());
        let n = b.frames.len().saturating_sub(MAX_FRAMES);
        b.frames.drain(..n);
        let now = Instant::now();
        let decay = b.meter.map_or(0., |(at, v)| {
            v * (-5. * now.duration_since(at).as_secs_f32()).exp()
        });
        b.meter = Some((now, peak.max(decay)));
    }
    pub fn level(&self) -> f32 {
        self.0.lock().unwrap().meter.map_or(0., |(at, peak)| {
            peak * (1. - (at.elapsed().as_secs_f32() - 0.05).max(0.) * 4.).max(0.)
        })
    }
    pub fn lost(&self) -> bool {
        self.0.lock().unwrap().lost
    }
    pub fn clear(&self) {
        self.0.lock().unwrap().frames.clear();
    }
    fn device_error(&self, error: cpal::Error) {
        if !matches!(
            error.kind(),
            cpal::ErrorKind::Xrun
                | cpal::ErrorKind::RealtimeDenied
                | cpal::ErrorKind::DeviceChanged
        ) {
            self.0.lock().unwrap().lost = true;
        }
    }
    fn begin_listening(&self) {
        let mut b = self.0.lock().unwrap();
        b.lost = false;
        // Keep at most the most recent frame of the clip when re-enabling
        // local playback. The listener can lag without delaying the program.
        let discard = b.frames.len().saturating_sub(RATE as usize / 30);
        b.frames.drain(..discard);
    }
    pub fn push_clip(&self, bytes: &[u8]) {
        let mut b = self.0.lock().unwrap();
        let mut peak = 0.0f32;
        for &[a, b0, c, d] in bytes.as_chunks::<4>().0 {
            let pair = [i16::from_le_bytes([a, b0]), i16::from_le_bytes([c, d])]
                .map(|v| v as f32 / 32768.);
            peak = peak.max(pair[0].abs()).max(pair[1].abs());
            b.frames.push_back(pair);
        }
        b.meter = Some((Instant::now(), peak));
        let excess = b.frames.len().saturating_sub(MAX_FRAMES);
        b.frames.drain(..excess);
    }
}

// A local monitor receives a copy of the post-volume clip samples. The
// recording/stream never depends on an output device being present.
pub struct Monitor {
    source: Feed,
    _stream: Stream,
}

impl Monitor {
    pub fn follows(&self, input: &Feed) -> bool {
        Arc::ptr_eq(&self.source.0, &input.0)
    }
    pub fn open(source: Feed, reference: Option<Reference>) -> Option<Self> {
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        if config.channels() == 0 || config.sample_rate() == 0 {
            return None;
        }
        source.begin_listening();
        let stream = match config.sample_format() {
            SampleFormat::F32 => {
                monitor_stream::<f32>(&device, config.config(), source.clone(), reference)
            }
            SampleFormat::I16 => {
                monitor_stream::<i16>(&device, config.config(), source.clone(), reference)
            }
            SampleFormat::I24 => {
                monitor_stream::<cpal::I24>(&device, config.config(), source.clone(), reference)
            }
            SampleFormat::I32 => {
                monitor_stream::<i32>(&device, config.config(), source.clone(), reference)
            }
            _ => return None,
        }
        .ok()?;
        stream.play().ok()?;
        Some(Self {
            source,
            _stream: stream,
        })
    }
}

fn monitor_stream<T: SizedSample + FromSample<f32>>(
    device: &Device,
    config: cpal::StreamConfig,
    source: Feed,
    reference: Option<Reference>,
) -> Result<Stream, cpal::Error> {
    let channels = config.channels as usize;
    let target = config.sample_rate;
    let mut phase = target;
    let mut previous = [0., 0.];
    let mut current = [0., 0.];
    let errors = source.clone();
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            let mut feed = source.0.lock().unwrap();
            let mut tap = reference.as_ref().map(Reference::tap);
            for frame in data.chunks_exact_mut(channels) {
                while phase >= target {
                    previous = current;
                    current = feed.frames.pop_front().unwrap_or_default();
                    if let Some(tap) = &mut tap {
                        tap.push(current)
                    }
                    phase -= target;
                }
                let ratio = phase as f32 / target as f32;
                let [left, right]: Stereo =
                    std::array::from_fn(|i| previous[i] + (current[i] - previous[i]) * ratio);
                frame.fill(T::EQUILIBRIUM);
                if channels == 1 {
                    frame[0] = T::from_sample((left + right) * 0.5);
                } else {
                    frame[0] = T::from_sample(left);
                    frame[1] = T::from_sample(right);
                }
                phase += RATE;
            }
        },
        move |error| errors.device_error(error),
        None,
    )
}

#[derive(Clone)]
pub struct Channel {
    pub source: Option<Feed>,
    pub gain: f32,
    pub muted: bool,
}
impl Default for Channel {
    fn default() -> Self {
        Self {
            source: None,
            gain: 1.,
            muted: false,
        }
    }
}

impl Channel {
    pub fn audible(&self) -> bool {
        self.source.as_ref().is_some_and(|feed| !feed.lost()) && !self.muted && self.gain > 0.
    }

    pub fn flush(&self) {
        if let Some(feed) = &self.source {
            feed.clear();
        }
    }
}

pub fn mix(channels: &[Channel], count: usize, silent: bool) -> Vec<u8> {
    let mut samples = vec![[0., 0.]; count];
    for channel in channels {
        let Some(feed) = &channel.source else {
            continue;
        };
        let mut b = feed.0.lock().unwrap();
        if silent || channel.muted || b.lost || channel.gain == 0. {
            b.frames.clear();
            continue;
        }
        let remove = b.frames.len().saturating_sub(count + RATE as usize / 25);
        b.frames.drain(..remove);
        // Insert silence for a missing device period instead of stretching a
        // recording or playing old samples from before a mute.
        let offset = count.saturating_sub(b.frames.len());
        for dst in &mut samples[offset..] {
            let [l, r] = b.frames.pop_front().unwrap();
            dst[0] += l * channel.gain;
            dst[1] += r * channel.gain;
        }
    }
    samples
        .into_iter()
        .flatten()
        .flat_map(|s| {
            let v = (s.clamp(-1., 1.) * i16::MAX as f32).round() as i16;
            v.to_le_bytes()
        })
        .collect()
}

#[derive(Default)]
pub struct DeviceList {
    pub speakers: Vec<Device>,
    pub microphones: Vec<Device>,
}

impl DeviceList {
    pub fn enumerate() -> Self {
        let host = cpal::default_host();
        let mut speakers = host
            .output_devices()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let mut microphones = host
            .input_devices()
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let speakers_default = host.default_output_device();
        let mic_default = host.default_input_device();
        speakers.sort_by_key(|d| Some(d) != speakers_default.as_ref());
        microphones.sort_by_key(|d| Some(d) != mic_default.as_ref());
        Self {
            speakers,
            microphones,
        }
    }
}

pub fn device_name(device: &Device) -> String {
    device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| "Audio device".into())
}

pub enum Input {
    System,
    Mic(Cleanup),
}
pub fn open(
    device: &Device,
    input: Input,
    reference: Option<Reference>,
) -> Result<(Stream, Feed), &'static str> {
    let config = if matches!(input, Input::System) {
        device.default_output_config()
    } else {
        device.default_input_config()
    }
    .map_err(|_| "This audio device is unavailable.")?;
    if config.channels() == 0 || config.sample_rate() == 0 {
        return Err("The device reported an invalid audio format.");
    }
    let feed = Feed::default();
    let (mic, tap) = match input {
        Input::System => (None, reference),
        Input::Mic(options) => (Microphone::start(&feed, options, reference)?, None),
    };
    // CPAL uses WASAPI loopback when an input stream is opened on a render device.
    let stream = match config.sample_format() {
        SampleFormat::F32 => build::<f32>(device, config.config(), &feed, mic, tap),
        SampleFormat::I16 => build::<i16>(device, config.config(), &feed, mic, tap),
        SampleFormat::I32 => build::<i32>(device, config.config(), &feed, mic, tap),
        SampleFormat::I24 => build::<cpal::I24>(device, config.config(), &feed, mic, tap),
        _ => return Err("Unsupported audio format. Try 48 kHz stereo in Windows Sound."),
    }
    .map_err(|_| "Cannot capture this device. Check Windows Sound and microphone access.")?;
    stream
        .play()
        .map_err(|_| "This audio device could not start.")?;
    Ok((stream, feed))
}

fn build<T: SizedSample>(
    device: &Device,
    config: cpal::StreamConfig,
    feed: &Feed,
    mut mic: Option<Microphone>,
    reference: Option<Reference>,
) -> Result<Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let mut rate = Resampler::new(config.sample_rate);
    let source = feed.clone();
    let errors = feed.clone();
    let mut output = Vec::new();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            output.clear();
            for frame in data.chunks_exact(channels) {
                let at = |i: usize| frame[i].to_sample::<f32>();
                let [mut l, mut r] = [at(0), at(1.min(channels - 1))];
                // Mix center and surrounds into the stereo program, excluding LFE.
                if channels == 3 || channels >= 5 {
                    let center = at(2) * std::f32::consts::FRAC_1_SQRT_2;
                    l += center;
                    r += center;
                }
                if channels >= 4 {
                    for pair in frame[if channels >= 6 {
                        4
                    } else if channels == 5 {
                        3
                    } else {
                        2
                    }..]
                        .as_chunks::<2>()
                        .0
                    {
                        l += 0.5 * pair[0].to_sample::<f32>();
                        r += 0.5 * pair[1].to_sample::<f32>();
                    }
                }
                rate.push([l, r], &mut output);
            }
            if let Some(cleaner) = &mut mic {
                if !cleaner.push(&output) {
                    source.0.lock().unwrap().lost = true;
                }
            } else {
                if let Some(reference) = &reference {
                    let mut tap = reference.tap();
                    for &sample in &output {
                        tap.push(sample);
                    }
                }
                source.capture(&output);
            }
        },
        move |error| errors.device_error(error),
        None,
    )
}

// Integer phase carries fractional sample positions across device callbacks.
struct Resampler {
    rate: u32,
    phase: u32,
    previous: Stereo,
}
impl Resampler {
    fn new(rate: u32) -> Self {
        Self {
            rate,
            phase: rate,
            previous: [0., 0.],
        }
    }
    fn push(&mut self, pair: Stereo, dst: &mut Vec<Stereo>) {
        while self.phase <= RATE {
            let t = self.phase as f32 / RATE as f32;
            dst.push(std::array::from_fn(|i| {
                self.previous[i] + t * (pair[i] - self.previous[i])
            }));
            self.phase += self.rate;
        }
        self.phase -= RATE;
        self.previous = pair;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires a Windows playback device, writes digital silence only"]
    fn windows_monitor_accepts_silent_stereo_without_capture() {
        let feed = Feed::default();
        let monitor = Monitor::open(feed.clone(), None).expect("No usable default Windows output");
        assert!(monitor.follows(&feed));
        feed.push_clip(&[0; 6400]);
        let start = Instant::now();
        while !feed.0.lock().unwrap().frames.is_empty() {
            assert!(
                start.elapsed().as_secs() < 3,
                "The playback callback did not drain its buffer"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(!feed.lost());
        assert_eq!(feed.level(), 0.);
    }

    #[test]
    fn clip_monitor_is_bounded_and_restarts_at_the_current_sound() {
        let copy = Feed::default();
        copy.push_clip(&[0, 64, 0, 192].repeat(MAX_FRAMES * 2));
        assert_eq!(copy.0.lock().unwrap().frames.len(), MAX_FRAMES);
        assert!(copy.level() > 0.45);
        copy.push_clip(&[0, 32, 0, 224].repeat(1600));
        copy.begin_listening();
        let buffer = copy.0.lock().unwrap();
        assert_eq!(buffer.frames.len(), 1600);
        assert!(buffer.frames.iter().all(|&v| v == [0.25, -0.25]));
    }

    #[test]
    fn sample_counts_match_across_device_formats() {
        for rate in [16000, 44100, 48000, 96000, 192000] {
            let mut resampler = Resampler::new(rate);
            let mut frames = Vec::new();
            for _ in 0..rate {
                resampler.push([0.25, -0.25], &mut frames);
            }
            assert_eq!(frames.len(), RATE as usize);
            assert_eq!(frames.last().unwrap(), &[0.25, -0.25]);
        }
    }

    #[test]
    fn break_and_mute_discard_pending_sound_and_mix_clamps_without_wrapping() {
        let one = Feed::default();
        let two = Feed::default();
        let mut tracks = [
            Channel {
                source: Some(one.clone()),
                gain: 0.5,
                muted: false,
            },
            Channel {
                source: Some(two.clone()),
                gain: 1.,
                muted: false,
            },
        ];
        one.0.lock().unwrap().frames.extend([[1., -1.]; 3]);
        two.0.lock().unwrap().frames.extend([[1., -1.]; 3]);
        assert_eq!(mix(&tracks, 1, false), [255, 127, 1, 128]);
        tracks[1].muted = true;
        assert_eq!(mix(&tracks, 1, false), [0, 64, 0, 192]);
        tracks[1].muted = false;
        assert_eq!(mix(&tracks, 2, true), [0; 8]);
        assert_eq!(mix(&tracks, 2, false), [0; 8]);
    }
}
