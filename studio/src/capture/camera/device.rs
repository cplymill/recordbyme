//! Media Foundation camera reader. A callback copies one owned surface per
//! request and the camera worker handles conversion, cancellation and release.
use super::{CameraDevice, Sink};
use crate::foundation::{
    attribute,
    encode::media_type,
    pixels::{Converter, pixel_bytes},
};
use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_UNEXPECTED},
        Media::MediaFoundation::*,
        System::Com::CoTaskMemFree,
    },
    core::{Error, HRESULT, HSTRING, Ref, Result, implement},
};

fn attributes() -> Result<IMFAttributes> {
    let mut a = None;
    // SAFETY: the output pointer is an initialized Option. The returned
    // store and its COM references remain owned until dropped.
    unsafe { MFCreateAttributes(&mut a, 4)? }
    a.ok_or_else(|| Error::from(E_UNEXPECTED))
}
fn video_source() -> Result<IMFAttributes> {
    let a = attributes()?;
    unsafe {
        a.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?
    }
    Ok(a)
}

pub(super) fn list() -> Result<Vec<CameraDevice>> {
    let mut array = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: MFEnumDeviceSources allocates an array of count references.
    // Take every reference once before freeing the outer COM allocation.
    unsafe {
        MFEnumDeviceSources(&video_source()?, &mut array, &mut count)?;
        if array.is_null() {
            return Ok(vec![]);
        }
        let slice = std::slice::from_raw_parts_mut(array, count as usize);
        let devices = slice
            .iter_mut()
            .filter_map(Option::take)
            .filter_map(|a| {
                CameraDevice::from_id(
                    attribute(&a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME),
                    attribute(&a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK),
                    None,
                )
            })
            .collect();
        CoTaskMemFree(Some(array.cast()));
        Ok(devices)
    }
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
type Message = Result<Option<Converter>>;
#[implement(IMFSourceReaderCallback)]
struct Callback(SyncSender<Message>);

impl IMFSourceReaderCallback_Impl for Callback_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _index: u32,
        flags: u32,
        _pts: i64,
        sample: Ref<IMFSample>,
    ) -> Result<()> {
        let event = (|| {
            status.ok()?;
            if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
                return Err(Error::from(E_FAIL));
            }
            let Some(sample) = sample.as_ref() else {
                return Ok(None);
            };
            let mut surface = Converter::default();
            surface
                .copy_sample(sample)
                .map_err(|_| Error::from(MF_E_INVALIDMEDIATYPE))?;
            Ok(Some(surface))
        })();
        let _ = self.0.try_send(event);
        Ok(())
    }
    fn OnEvent(&self, _index: u32, _event: Ref<IMFMediaEvent>) -> Result<()> {
        Ok(())
    }
    fn OnFlush(&self, _index: u32) -> Result<()> {
        Ok(())
    }
}

fn asynchronous() -> Result<(IMFAttributes, Receiver<Message>)> {
    let (tx, rx) = mpsc::sync_channel(1);
    let a = attributes()?;
    let callback: IMFSourceReaderCallback = Callback(tx).into();
    // SAFETY: the attribute retains the callback, which contains a thread
    // safe sender only. The reader never outlives its worker apartment.
    unsafe {
        a.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &callback)?;
        a.SetUINT32(&MF_LOW_LATENCY, 1)?;
        a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        a.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
    }
    Ok((a, rx))
}

fn configure(reader: &IMFSourceReader) -> Result<()> {
    // Prefer 720p30. Give a higher score to native modes with useful cadence
    // than to a 4K mode limited by USB bandwidth.
    let mut modes = Vec::new();
    // SAFETY: inspect only native types advertised on this video stream.
    unsafe {
        for i in 0..512 {
            let Ok(t) = reader.GetNativeMediaType(VIDEO, i) else {
                break;
            };
            let Ok(size) = t.GetUINT64(&MF_MT_FRAME_SIZE) else {
                continue;
            };
            let w = (size >> 32) as u32;
            let h = size as u32;
            if pixel_bytes([w, h]).is_err() {
                continue;
            }
            let rate = t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or(0);
            // Rank 30000/1001 with 30 fps. A missing denominator is unknown.
            let denominator = rate & u32::MAX as u64;
            let fps = ((rate >> 32) + denominator / 2)
                .checked_div(denominator)
                .unwrap_or(0) as u32;
            let score = w.abs_diff(1280)
                + h.abs_diff(720)
                + 30u32.saturating_sub(fps) * 80
                + fps.saturating_sub(30).min(1000);
            modes.push((score, t));
        }
        modes.sort_by_key(|m| m.0);
        for (_, t) in modes.into_iter().take(8) {
            if reader.SetCurrentMediaType(VIDEO, None, &t).is_err() {
                continue;
            }
            let target = t.GetGUID(&MF_MT_SUBTYPE)?;
            if [
                MFVideoFormat_NV12,
                MFVideoFormat_P010,
                MFVideoFormat_YUY2,
                MFVideoFormat_I420,
                MFVideoFormat_IYUV,
                MFVideoFormat_RGB32,
            ]
            .contains(&target)
            {
                return Ok(());
            }
            if uncompressed(reader).is_ok() {
                return Ok(());
            }
        }
    }
    uncompressed(reader)
}

fn uncompressed(reader: &IMFSourceReader) -> Result<()> {
    for kind in [
        MFVideoFormat_NV12,
        MFVideoFormat_YUY2,
        MFVideoFormat_I420,
        MFVideoFormat_RGB32,
        MFVideoFormat_P010,
    ] {
        let ty = media_type(&MFMediaType_Video, &kind)?;
        if unsafe { reader.SetCurrentMediaType(VIDEO, None, &ty) }.is_ok() {
            return Ok(());
        }
    }
    Err(Error::from(MF_E_INVALIDMEDIATYPE))
}

fn pump(reader: &IMFSourceReader, rx: &Receiver<Message>, sink: &mut Sink) -> Result<()> {
    let mut rgba = vec![];
    while !sink.stopped() {
        // SAFETY: an asynchronous reader requires null output arguments.
        // There is only ever one outstanding sample request.
        unsafe { reader.ReadSample(VIDEO, 0, None, None, None, None)? }
        let surface = loop {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(r) => break r?,
                Err(RecvTimeoutError::Timeout) if !sink.stopped() => continue,
                Err(_) => return Ok(()),
            }
        };
        if let Some(surface) = surface {
            let ty = unsafe { reader.GetCurrentMediaType(VIDEO)? };
            let size = surface
                .render(&ty, None, &mut rgba)
                .map_err(|_| Error::from(MF_E_INVALIDMEDIATYPE))?;
            sink.show(size, &rgba, true)
                .map_err(|_| Error::from(MF_E_INVALIDMEDIATYPE))?;
        }
    }
    Ok(())
}

pub(super) fn capture(id: &str, sink: &mut Sink) -> Result<()> {
    let source_attrs = video_source()?;
    let (a, rx) = asynchronous()?;
    // SAFETY: activate only this enumerated link. Shutdown even on setup
    // errors or timeout so the camera is released before switching devices.
    unsafe {
        source_attrs.SetString(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            &HSTRING::from(id),
        )?;
        if sink.stopped() {
            return Ok(());
        }
        let source = MFCreateDeviceSource(&source_attrs)?;
        let result = (|| {
            let reader = MFCreateSourceReaderFromMediaSource(&source, &a)?;
            configure(&reader)?;
            let r = pump(&reader, &rx, sink);
            let _ = reader.Flush(VIDEO);
            r
        })();
        let _ = source.Shutdown();
        result
    }
}

#[test]
fn asynchronous_capture_receives_a_real_decoded_surface() {
    // Use the production callback on a finite local test pattern. It has no
    // camera permissions and cannot inadvertently activate a capture device.
    use super::{Feed, Runtime};
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("bars.mp4");
    crate::edit::verify::sample(&file, crate::encoder::Quality::new(320, 192, 30, 600), 4).unwrap();
    let _runtime = Runtime::start().unwrap();
    let (a, rx) = asynchronous().unwrap();
    let reader = unsafe {
        let stream = MFCreateFile(
            MF_ACCESSMODE_READ,
            MF_OPENMODE_FAIL_IF_NOT_EXIST,
            MF_FILEFLAGS_NONE,
            &HSTRING::from(file.as_path()),
        )
        .unwrap();
        MFCreateSourceReaderFromByteStream(&stream, &a).unwrap()
    };
    configure(&reader).unwrap();
    let mut sink = Sink::new(Feed::default());
    // A finite file eventually signals end of stream (a device disconnect).
    assert_eq!(pump(&reader, &rx, &mut sink).unwrap_err().code(), E_FAIL);
    assert!(sink.received);
    let p = sink.feed.get().unwrap();
    assert_eq!((p.width, p.height), (1280, 720));
    assert!(
        p.bgra
            .as_chunks::<4>()
            .0
            .iter()
            .any(|[b, _, r, a]| r.abs_diff(*b) > 60 && *a == 255)
    );
    unsafe {
        let _ = reader.Flush(VIDEO);
    }
}
