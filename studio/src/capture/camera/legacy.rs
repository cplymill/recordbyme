//! Support video input filters that have no Media Foundation device.
//! The graph has no audio pin and ends in a null renderer.
use super::{CameraDevice, Sink};
use std::{
    ffi::c_void,
    mem::ManuallyDrop,
    sync::mpsc::{self, RecvTimeoutError, SyncSender},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_INVALIDARG},
        Media::{DirectShow::*, MediaFoundation::*},
        System::{
            Com::{StructuredStorage::IPropertyBag, *},
            Variant::VARIANT,
        },
    },
    core::{
        BSTR, Error, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, Result, implement,
        interface, w,
    },
};

// Qedit's interfaces are no longer included in the current Windows SDK.
// Keep their vtable order and use only the buffer callback.
const GRABBER: GUID = GUID::from_u128(0xc1f400a0_3f08_11d3_9f0b_006008039e37);
const NULL_RENDERER: GUID = GUID::from_u128(0xc1f400a4_3f08_11d3_9f0b_006008039e37);

#[interface("6b652fff-11fe-4fce-92ad-0266b5d7c78f")]
unsafe trait ISampleGrabber: IUnknown {
    fn set_one_shot(&self, one_shot: i32) -> HRESULT;
    fn set_media_type(&self, ty: *const AM_MEDIA_TYPE) -> HRESULT;
    fn connected_media_type(&self, ty: *mut AM_MEDIA_TYPE) -> HRESULT;
    fn set_buffer_samples(&self, store: i32) -> HRESULT;
    fn get_current_buffer(&self, len: *mut i32, data: *mut i32) -> HRESULT;
    fn get_current_sample(&self, sample: *mut *mut c_void) -> HRESULT;
    fn set_callback(&self, callback: *mut c_void, mode: i32) -> HRESULT;
}

#[interface("0579154a-2b53-4994-b0d0-e773148eff85")]
unsafe trait ISampleGrabberCB: IUnknown {
    fn sample_cb(&self, time: f64, sample: *mut c_void) -> HRESULT;
    fn buffer_cb(&self, time: f64, buf: *mut u8, len: i32) -> HRESULT;
}

#[implement(ISampleGrabberCB)]
struct Callback {
    tx: SyncSender<Vec<u8>>,
    bytes: usize,
}

impl ISampleGrabberCB_Impl for Callback_Impl {
    unsafe fn sample_cb(&self, _time: f64, _sample: *mut c_void) -> HRESULT {
        E_FAIL
    }
    unsafe fn buffer_cb(&self, _time: f64, buf: *mut u8, len: i32) -> HRESULT {
        if buf.is_null() || len < 0 || (len as usize) < self.bytes {
            return E_INVALIDARG;
        }
        // SAFETY: DirectShow owns the callback slice for this invocation. Copy
        // the negotiated rows only and never block the capture filter.
        let pixels = unsafe { std::slice::from_raw_parts(buf, self.bytes) };
        let _ = self.tx.try_send(pixels.to_vec());
        HRESULT(0)
    }
}

fn property(bag: &IPropertyBag, key: PCWSTR) -> String {
    let mut v = VARIANT::default();
    // SAFETY: v owns its result and releases the BSTR on drop.
    unsafe { bag.Read(key, &mut v, None) }
        .and_then(|_| BSTR::try_from(&v))
        .map(|s| s.to_string())
        .unwrap_or_default()
}
fn inputs() -> Result<Vec<(String, IMoniker)>> {
    let mut devices = vec![];
    // SAFETY: query the system's video-input category only. Reading a
    // display name or binding to metadata never starts the capture graph.
    unsafe {
        let system: ICreateDevEnum =
            CoCreateInstance(&CLSID_SystemDeviceEnum, None, CLSCTX_INPROC_SERVER)?;
        let mut iter = None;
        system.CreateClassEnumerator(&CLSID_VideoInputDeviceCategory, &mut iter, 0)?;
        let Some(iter) = iter else { return Ok(devices) };
        let ctx = CreateBindCtx(0)?;
        loop {
            let mut m = [None];
            if iter.Next(&mut m, None).is_err() {
                break;
            }
            let Some(entry) = m[0].take() else { break };
            let Ok(display) = entry.GetDisplayName(&ctx, None) else {
                continue;
            };
            if display.is_null() {
                continue;
            }
            let name = display.to_string();
            CoTaskMemFree(Some(display.0.cast()));
            if let Ok(name) = name {
                devices.push((name, entry))
            }
        }
    }
    Ok(devices)
}

pub(super) fn list() -> Result<Vec<CameraDevice>> {
    let mut devices = vec![];
    for (key, entry) in inputs()? {
        let Ok(bag) = (unsafe { entry.BindToStorage::<_, _, IPropertyBag>(None, None) }) else {
            continue;
        };
        let name = property(&bag, w!("FriendlyName"));
        let mut id = property(&bag, w!("DevicePath"));
        if id.is_empty() {
            id = key.strip_prefix("@device:pnp:").unwrap_or(&key).to_owned()
        }
        if let Some(d) = CameraDevice::from_id(name, id, Some(key)) {
            devices.push(d)
        }
    }
    Ok(devices)
}

fn layout(grabber: &ISampleGrabber) -> Result<(u32, u32, bool)> {
    let mut ty = AM_MEDIA_TYPE::default();
    // SAFETY: the sample grabber fills a caller-owned AM_MEDIA_TYPE. Check
    // the block before reading and release both of its owned allocations.
    unsafe {
        grabber.connected_media_type(&mut ty).ok()?;
        let header = if ty.formattype == FORMAT_VideoInfo
            && ty.subtype == MEDIASUBTYPE_RGB32
            && !ty.pbFormat.is_null()
            && ty.cbFormat as usize >= size_of::<VIDEOINFOHEADER>()
        {
            Some(
                ty.pbFormat
                    .cast::<VIDEOINFOHEADER>()
                    .read_unaligned()
                    .bmiHeader,
            )
        } else {
            None
        };
        CoTaskMemFree(Some(ty.pbFormat.cast()));
        ManuallyDrop::drop(&mut ty.pUnk);
        let h = header.ok_or_else(|| Error::from(E_INVALIDARG))?;
        if h.biWidth <= 0 || h.biBitCount != 32 {
            return Err(Error::from(E_INVALIDARG));
        }
        let size = [h.biWidth as u32, h.biHeight.unsigned_abs()];
        crate::foundation::pixels::pixel_bytes(size).map_err(|_| Error::from(E_INVALIDARG))?;
        Ok((size[0], size[1], h.biHeight > 0))
    }
}

pub(super) fn capture(id: &str, sink: &mut Sink) -> Result<()> {
    let (_, entry) = inputs()?
        .into_iter()
        .find(|(key, _)| key == id)
        .ok_or_else(|| Error::from(E_FAIL))?;
    if sink.stopped() {
        return Ok(());
    }
    let source: IBaseFilter = unsafe { entry.BindToObject(None, None)? };
    // SAFETY: the camera, graph, filters and callback remain in scope until
    // the graph stops. No window, audio renderer or file sink is created.
    unsafe {
        let graph: IGraphBuilder =
            CoCreateInstance(&CLSID_FilterGraph, None, CLSCTX_INPROC_SERVER)?;
        let builder: ICaptureGraphBuilder2 =
            CoCreateInstance(&CLSID_CaptureGraphBuilder2, None, CLSCTX_INPROC_SERVER)?;
        builder.SetFiltergraph(&graph)?;
        let tap: IBaseFilter = CoCreateInstance(&GRABBER, None, CLSCTX_INPROC_SERVER)?;
        let output: IBaseFilter = CoCreateInstance(&NULL_RENDERER, None, CLSCTX_INPROC_SERVER)?;
        let grabber: ISampleGrabber = tap.cast()?;
        let ty = AM_MEDIA_TYPE {
            majortype: MEDIATYPE_Video,
            subtype: MEDIASUBTYPE_RGB32,
            formattype: FORMAT_VideoInfo,
            ..Default::default()
        };
        grabber.set_media_type(&ty).ok()?;
        graph.AddFilter(&source, w!("Camera"))?;
        graph.AddFilter(&tap, w!("Frames"))?;
        graph.AddFilter(&output, w!("End"))?;
        builder.RenderStream(
            Some(&PIN_CATEGORY_CAPTURE),
            &MEDIATYPE_Video,
            &source,
            &tap,
            &output,
        )?;
        let (w, h, bottom_up) = layout(&grabber)?;
        let (tx, rx) = mpsc::sync_channel(1);
        let callback: ISampleGrabberCB = Callback {
            tx,
            bytes: (w * h * 4) as usize,
        }
        .into();
        let control: IMediaControl = graph.cast()?;
        grabber.set_callback(callback.as_raw(), 1).ok()?;
        let result = (|| {
            if sink.stopped() {
                return Ok(());
            }
            control.Run()?;
            while !sink.stopped() {
                let mut data = match rx.recv_timeout(Duration::from_millis(40)) {
                    Ok(data) => data,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(_) => break,
                };
                if bottom_up {
                    let (top, bottom) = data.split_at_mut(h as usize / 2 * w as usize * 4);
                    for (a, b) in top
                        .chunks_exact_mut(w as usize * 4)
                        .zip(bottom.rchunks_exact_mut(w as usize * 4))
                    {
                        a.swap_with_slice(b)
                    }
                }
                sink.show([w, h], &data, false)
                    .map_err(|_| Error::from(E_FAIL))?;
            }
            Ok(())
        })();
        let _ = control.Stop();
        let _ = grabber.set_callback(std::ptr::null_mut(), 1);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_grabber_accepts_our_com_interface_without_a_camera() {
        let _runtime = crate::foundation::Runtime::start().unwrap();
        let (tx, rx) = mpsc::sync_channel(1);
        let callback: ISampleGrabberCB = Callback { tx, bytes: 4 }.into();
        unsafe {
            let grabber: ISampleGrabber =
                CoCreateInstance(&GRABBER, None, CLSCTX_INPROC_SERVER).unwrap();
            grabber.set_callback(callback.as_raw(), 1).ok().unwrap();
            let mut data = [2u8, 3, 19, 255];
            assert!(callback.buffer_cb(0., data.as_mut_ptr(), 3).is_err());
            callback.buffer_cb(0., data.as_mut_ptr(), 4).ok().unwrap();
            assert_eq!(rx.try_recv().unwrap(), data);
            grabber.set_callback(std::ptr::null_mut(), 1).ok().unwrap();
        }
    }
}
