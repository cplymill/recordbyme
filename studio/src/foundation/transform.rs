//! Drive synchronous Windows codecs and event-driven hardware encoders on
//! their owning worker thread. No callbacks can outlive a capture session.
use super::{Runtime, buffer, bytes};
use std::{
    mem::ManuallyDrop,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, ERROR_TIMEOUT},
        Media::MediaFoundation::*,
    },
    core::{Error, Interface, Result},
};

pub struct Packet {
    pub data: Vec<u8>,
    /// Presentation timestamp and duration in 100 ns units.
    pub pts: i64,
    pub duration: i64,
    pub sync: bool,
}

pub struct Transform {
    pub(crate) inner: IMFTransform,
    activation: IMFActivate,
    events: Option<IMFMediaEventGenerator>,
    ready: usize,
    alignment: u32,
    running: bool,
    _runtime: Runtime,
}

impl Transform {
    pub(crate) fn open(activation: IMFActivate, runtime: Runtime) -> Result<Self> {
        // SAFETY: activation is an encoder enumerated by MFTEnumEx.
        unsafe {
            let inner: IMFTransform = activation.ActivateObject()?;
            let mut this = Self {
                inner,
                activation,
                events: None,
                ready: 0,
                alignment: 0,
                running: false,
                _runtime: runtime,
            };
            if let Ok(attr) = this.inner.GetAttributes()
                && attr.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0
            {
                attr.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                this.events = Some(this.inner.cast()?);
            }
            Ok(this)
        }
    }
    pub(crate) fn start(&mut self) -> Result<()> {
        // SAFETY: codecs with a single input and output use stream ID 0.
        unsafe {
            let mut info = MFT_INPUT_STREAM_INFO::default();
            self.inner.GetInputStreamInfo(0, &mut info)?;
            self.alignment = info.cbAlignment;
            self.inner
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            self.running = true;
            self.inner
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
        }
    }
    /// Some drivers supply the H.264 parameter sets on the negotiated
    /// output type, independently of the samples returned by ProcessOutput.
    pub(crate) fn sequence_header(&self) -> Option<Vec<u8>> {
        // SAFETY: stream zero belongs to this transform. GetBlob checks the
        // destination size, even if the attribute changed between queries.
        unsafe {
            let ty = self.inner.GetOutputCurrentType(0).ok()?;
            let key = &MF_MT_MPEG_SEQUENCE_HEADER;
            let size = ty.GetBlobSize(key).ok()?;
            if !(1..=1024 * 1024).contains(&size) {
                return None;
            }
            let mut bytes = vec![0; size as usize];
            let mut written = 0;
            ty.GetBlob(key, &mut bytes, Some(&mut written)).ok()?;
            bytes.truncate(written as usize);
            Some(bytes)
        }
    }
    pub fn submit(&mut self, data: &[u8], pts: i64, duration: i64) -> Result<Vec<Packet>> {
        if !self.running {
            return Err(Error::new(E_FAIL, "Encoder has stopped."));
        }
        let mut packets = Vec::new();
        if self.events.is_some() {
            if self.ready == 0 {
                self.poll(&mut packets, Wait::Input)?
            }
            self.ready = self
                .ready
                .checked_sub(1)
                .ok_or_else(|| Error::new(E_FAIL, "Encoder drained before the next frame."))?;
        }
        let sample = buffer(data, self.alignment)?;
        // SAFETY: the buffer has its own copy of the entire input sample.
        unsafe {
            sample.SetSampleTime(pts)?;
            sample.SetSampleDuration(duration)?;
            self.inner.ProcessInput(0, &sample, 0)?;
        }
        if self.events.is_some() {
            self.poll(&mut packets, Wait::Available)?
        } else {
            self.receive_all(&mut packets)?
        }
        Ok(packets)
    }

    fn receive_all(&mut self, packets: &mut Vec<Packet>) -> Result<()> {
        for _ in 0..4096 {
            if !self.receive(packets)? {
                return Ok(());
            }
        }
        Err(Error::new(
            E_FAIL,
            "The encoder did not return to the ready state.",
        ))
    }
    fn receive(&self, packets: &mut Vec<Packet>) -> Result<bool> {
        // SAFETY: each successful ProcessOutput transfers the sample reference
        // and any events to the caller. Take both on error paths as well.
        unsafe {
            let spec = self.inner.GetOutputStreamInfo(0)?;
            let provided = (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0
                | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32;
            let sample = if spec.dwFlags & provided != 0 {
                None
            } else {
                let sample = MFCreateSample()?;
                let mem = MFCreateAlignedMemoryBuffer(spec.cbSize.max(65536), spec.cbAlignment)?;
                sample.AddBuffer(&mem)?;
                Some(sample)
            };
            let mut output = MFT_OUTPUT_DATA_BUFFER {
                pSample: ManuallyDrop::new(sample),
                ..Default::default()
            };
            let mut status = 0;
            let result =
                self.inner
                    .ProcessOutput(0, std::slice::from_mut(&mut output), &mut status);
            let sample = ManuallyDrop::take(&mut output.pSample);
            let _events = ManuallyDrop::take(&mut output.pEvents);
            if let Err(e) = result {
                if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT {
                    return Ok(false);
                }
                if e.code() == MF_E_TRANSFORM_STREAM_CHANGE {
                    let ty = self.inner.GetOutputAvailableType(0, 0)?;
                    self.inner.SetOutputType(0, &ty, 0)?;
                    return Ok(true);
                }
                return Err(e);
            }
            if let Some(sample) = sample
                && sample.GetTotalLength()? > 0
            {
                packets.push(Packet {
                    pts: sample.GetSampleTime().unwrap_or(-1),
                    duration: sample.GetSampleDuration().unwrap_or(0),
                    sync: sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0,
                    data: bytes(&sample)?,
                });
            }
            Ok(true)
        }
    }
    fn poll(&mut self, packets: &mut Vec<Packet>, wait: Wait) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let Some(events) = &self.events else {
            return Ok(());
        };
        loop {
            if Instant::now() >= deadline {
                return Err(Error::new(
                    ERROR_TIMEOUT.to_hresult(),
                    "The graphics encoder timed out.",
                ));
            }
            // SAFETY: nonblocking reads on this transform's event generator.
            let event = unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) };
            match event {
                Ok(event) => {
                    // SAFETY: event is valid until the local reference drops.
                    let kind = unsafe {
                        event.GetStatus()?.ok()?;
                        event.GetType()?
                    };
                    if kind == METransformNeedInput.0 as u32 {
                        self.ready += 1;
                        if wait == Wait::Input {
                            return Ok(());
                        }
                    } else if kind == METransformHaveOutput.0 as u32 {
                        self.receive(packets)?;
                    } else if kind == METransformDrainComplete.0 as u32 {
                        return Ok(());
                    } else if kind == MEError.0 as u32 {
                        return Err(Error::new(E_FAIL, "Hardware encoding failed."));
                    }
                }
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                    if wait == Wait::Available {
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(1))
                }
                Err(e) => return Err(e),
            }
        }
    }
    pub fn finish(&mut self) -> Result<Vec<Packet>> {
        if !self.running {
            return Ok(vec![]);
        }
        let mut packets = vec![];
        // SAFETY: signal EOS then drain all pending outputs before shutdown.
        unsafe {
            self.inner
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.inner.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        if self.events.is_some() {
            self.poll(&mut packets, Wait::Drain)?
        } else {
            self.receive_all(&mut packets)?
        }
        unsafe {
            self.inner
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0)?
        };
        self.running = false;
        Ok(packets)
    }
}
#[derive(PartialEq, Eq)]
enum Wait {
    Available,
    Input,
    Drain,
}
impl Drop for Transform {
    fn drop(&mut self) {
        // SAFETY: on error or cancellation discard queued samples, then release
        // the activated transform before the owning runtime shuts down.
        unsafe {
            if self.running {
                let _ = self.inner.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
                let _ = self
                    .inner
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            }
            let _ = self.activation.ShutdownObject();
        }
    }
}
