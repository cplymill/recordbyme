//! Microphone processing stays off the device callback. Only audio already
//! being played by the editor or explicitly captured as system sound can
//! serve as the echo reference. It never enters the microphone mix.
use super::{Feed, RATE, Stereo};
use serde::{Deserialize, Serialize};
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{AdaptiveDigital, EchoCanceller, GainController2, NoiseSuppression},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{self, SyncSender, TrySendError},
    },
    thread,
};

const PERIOD: usize = RATE as usize / 100;
type Block = [f32; PERIOD];

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Cleanup {
    pub noise_suppression: bool,
    pub echo_cancellation: bool,
    pub auto_gain_control: bool,
}
impl Default for Cleanup {
    fn default() -> Self {
        Self {
            noise_suppression: true,
            echo_cancellation: true,
            auto_gain_control: false,
        }
    }
}
impl Cleanup {
    pub const OFF: Self = Self {
        noise_suppression: false,
        echo_cancellation: false,
        auto_gain_control: false,
    };
    fn config(self, render: bool) -> Config {
        Config {
            noise_suppression: self.noise_suppression.then(NoiseSuppression::default),
            echo_canceller: (self.echo_cancellation && render).then(EchoCanceller::default),
            // Digital only. A take must never change the Windows input level.
            gain_controller2: self.auto_gain_control.then(|| GainController2 {
                adaptive_digital: Some(AdaptiveDigital {
                    initial_gain_db: 3.,
                    max_gain_db: 24.,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
}

/// The output callback appends 48 kHz frames as it consumes them, after
/// applying the playback gain. This excludes any buffered future playback.
#[derive(Clone)]
pub struct Reference(Arc<Mutex<VecDeque<f32>>>);
impl Default for Reference {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(VecDeque::with_capacity(6 * PERIOD))))
    }
}
fn mono([l, r]: Stereo) -> f32 {
    ((l + r) * 0.5).clamp(-1., 1.)
}
pub(super) struct Tap<'a>(MutexGuard<'a, VecDeque<f32>>);
impl Tap<'_> {
    pub(super) fn push(&mut self, frame: Stereo) {
        if self.0.len() == 6 * PERIOD {
            self.0.pop_front();
        }
        self.0.push_back(mono(frame));
    }
}
impl Reference {
    pub fn clear(&self) {
        self.0.lock().unwrap().clear();
    }
    pub(super) fn tap(&self) -> Tap<'_> {
        Tap(self.0.lock().unwrap())
    }
    fn read(&self) -> Block {
        let mut speaker = self.0.lock().unwrap();
        let mut frame = [0.; PERIOD];
        let n = PERIOD.min(speaker.len());
        for (dst, sample) in frame[PERIOD - n..].iter_mut().zip(speaker.drain(..n)) {
            *dst = sample;
        }
        frame
    }
}

struct Processor {
    apm: AudioProcessing,
    reference: Option<Reference>,
}
impl Processor {
    fn new(settings: Cleanup, reference: Option<Reference>) -> Self {
        let config = settings.config(reference.is_some());
        let apm = AudioProcessing::builder()
            .config(config)
            .capture_config(StreamConfig::new(RATE, 1))
            .render_config(StreamConfig::new(RATE, 1))
            .build();
        Self { apm, reference }
    }
    fn process(&mut self, input: &Block) -> Result<Block, sonora::Error> {
        let mut output = [0.; PERIOD];
        if let Some(reference) = &self.reference {
            let render = reference.read();
            self.apm
                .process_render_f32(&[&render], &mut [&mut output])?;
            // Initial estimate of one shared-mode device buffer each way.
            // AEC3 tracks drift between the capture and rendering devices.
            self.apm.set_stream_delay_ms(20)?;
        }
        self.apm.process_capture_f32(&[input], &mut [&mut output])?;
        // AEC adds low-level comfort noise even to device-muted frames.
        // Keep adapting to the render reference but preserve digital silence.
        if input.iter().all(|&s| s == 0.) {
            output.fill(0.);
        }
        Ok(output)
    }
}

pub(super) struct Microphone {
    send: SyncSender<Block>,
    block: Block,
    pending: usize,
}
impl Microphone {
    pub(super) fn start(
        output: &Feed,
        mut options: Cleanup,
        reference: Option<Reference>,
    ) -> Result<Option<Self>, &'static str> {
        options.echo_cancellation &= reference.is_some();
        if options == Cleanup::OFF {
            return Ok(None);
        }
        let reference = reference.filter(|_| options.echo_cancellation);
        let (send, receive) = mpsc::sync_channel::<Block>(6);
        let output = output.clone();
        // The capture stream owns the only sender. Closing the stream ends
        // this worker after at most six pending 10 ms periods.
        thread::Builder::new()
            .name("microphone cleanup".into())
            .spawn(move || {
                let mut engine = Processor::new(options, reference);
                while let Ok(input) = receive.recv() {
                    let Ok(frame) = engine.process(&input) else {
                        output.0.lock().unwrap().lost = true;
                        return;
                    };
                    let stereo = frame.map(|s| [s; 2]);
                    output.capture(&stereo);
                }
            })
            .map_err(|_| "Cannot start microphone cleanup.")?;
        Ok(Some(Self {
            send,
            block: [0.; PERIOD],
            pending: 0,
        }))
    }
    pub(super) fn push(&mut self, data: &[Stereo]) -> bool {
        for &sample in data {
            self.block[self.pending] = mono(sample);
            self.pending += 1;
            if self.pending == PERIOD {
                self.pending = 0;
                // Never block WASAPI. A device overrun becomes a short gap
                // just like a missed period in unprocessed capture.
                if matches!(
                    self.send.try_send(self.block),
                    Err(TrySendError::Disconnected(_))
                ) {
                    return false;
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_device_change_drops_the_previous_speaker_reference() {
        let reference = Reference::default();
        let processor = reference.clone();
        reference.tap().push([1., 1.]);
        assert_eq!(processor.read()[PERIOD - 1], 1.);
        reference.tap().push([1., 1.]);
        reference.clear();
        assert!(processor.read().iter().all(|v| *v == 0.));
    }
    #[test]
    fn cleaning_is_optional_and_never_changes_device_volume() {
        let feed = Feed::default();
        assert!(
            Microphone::start(&feed, Cleanup::OFF, None)
                .unwrap()
                .is_none()
        );
        let echo_only = Cleanup {
            echo_cancellation: true,
            ..Cleanup::OFF
        };
        assert!(Microphone::start(&feed, echo_only, None).unwrap().is_none());
        let all = Cleanup {
            auto_gain_control: true,
            ..Default::default()
        };
        let config = all.config(true);
        let gain = config.gain_controller2.unwrap();
        assert!(!gain.input_volume_controller);
        assert!(gain.adaptive_digital.is_some());
        assert!(config.echo_canceller.is_some() && config.noise_suppression.is_some());
        assert_eq!(
            serde_json::from_str::<Cleanup>("{}").unwrap(),
            Cleanup::default()
        );
    }
    #[test]
    fn a_silent_mic_stays_silent_with_an_active_speaker_reference() {
        let reference = Reference::default();
        let mut engine = Processor::new(Cleanup::default(), Some(reference.clone()));
        for i in 0..55 {
            let mut tap = reference.tap();
            for t in 0..PERIOD {
                tap.push([if (i + t) % 17 == 0 { 0.35 } else { 0. }; 2]);
            }
            drop(tap);
            let result = engine.process(&[0.; PERIOD]).unwrap();
            assert_eq!(result, [0.; PERIOD]);
        }
    }
    #[test]
    fn a_delayed_copy_of_the_speakers_is_cancelled() {
        let reference = Reference::default();
        let options = Cleanup {
            echo_cancellation: true,
            ..Cleanup::OFF
        };
        let mut engine = Processor::new(options, Some(reference.clone()));
        let (mut before, mut after) = (0., 0.);
        let mut seed = 17u32;
        let mut past = VecDeque::from([[0.; PERIOD]; 3]);
        for i in 0..410 {
            let mut tap = reference.tap();
            let render = std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let s = (seed as i32 as f32 / i32::MAX as f32) * 0.3;
                tap.push([s; 2]);
                s
            });
            drop(tap);
            past.push_back(render);
            let input = past.pop_front().unwrap().map(|s| s * 0.17);
            let output = engine.process(&input).unwrap();
            if i >= 300 {
                before += input.iter().map(|s| s * s).sum::<f32>();
                after += output.iter().map(|s| s * s).sum::<f32>();
            }
        }
        assert!(
            before > 0. && after < before * 0.2,
            "power ratio {}",
            after / before
        );
        eprintln!("echo attenuation {:.1} dB", 10. * (before / after).log10());
    }
    #[test]
    fn steady_noise_is_attenuated_without_changing_sample_count() {
        let mut engine = Processor::new(
            Cleanup {
                noise_suppression: true,
                ..Cleanup::OFF
            },
            None,
        );
        let (mut before, mut after) = (0., 0.);
        let mut seed = 97u32;
        for i in 0..180 {
            let input = std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as i32 as f32 / i32::MAX as f32) * 0.02
            });
            let output = engine.process(&input).unwrap();
            if i >= 80 {
                before += input.iter().map(|s| s * s).sum::<f32>();
                after += output.iter().map(|s| s * s).sum::<f32>();
            }
        }
        eprintln!("noise attenuation {:.1} dB", 10. * (before / after).log10());
        assert!(
            after > 0. && after < before * 0.4,
            "power ratio {}",
            after / before
        );
    }
    #[test]
    fn irregular_callbacks_are_framed_without_loss() {
        let feed = Feed::default();
        let mut processor = Microphone::start(&feed, Cleanup::default(), None)
            .unwrap()
            .unwrap();
        for n in [133, 600, 100, 127] {
            assert!(processor.push(&vec![[0.; 2]; n]));
        }
        drop(processor);
        let start = std::time::Instant::now();
        while feed.0.lock().unwrap().frames.len() < PERIOD * 2 {
            assert!(start.elapsed().as_secs() < 3);
            thread::sleep(std::time::Duration::from_millis(4));
        }
        assert_eq!(feed.0.lock().unwrap().frames.len(), PERIOD * 2);
    }
}
