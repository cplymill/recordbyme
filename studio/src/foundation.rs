//! Windows Media Foundation. Objects using a Runtime are created, used and
//! released on one thread. Declare the Runtime last so COM objects drop first.
pub mod decode;
pub mod encode;
pub mod pixels;
mod transform;
use std::{marker::PhantomData, path::Path, rc::Rc};
pub use transform::{Packet, Transform};
use windows::{
    Win32::{Foundation::RPC_E_CHANGED_MODE, Media::MediaFoundation::*, System::Com::*},
    core::{GUID, HSTRING, Result},
};

pub struct Runtime {
    owned_apartment: bool,
    _thread: PhantomData<Rc<()>>,
}

impl Runtime {
    pub fn start() -> Result<Self> {
        // SAFETY: an existing UI apartment can also use MF. Balance successful
        // initializations (including S_FALSE) on this thread only.
        unsafe {
            let status = CoInitializeEx(None, COINIT_MULTITHREADED);
            if status != RPC_E_CHANGED_MODE {
                status.ok()?;
            }
            if let Err(e) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
                if status.is_ok() {
                    CoUninitialize();
                }
                return Err(e);
            }
            Ok(Self {
                owned_apartment: status.is_ok(),
                _thread: PhantomData,
            })
        }
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        // SAFETY: matches the successful calls above.
        unsafe {
            let _ = MFShutdown();
            if self.owned_apartment {
                CoUninitialize();
            }
        }
    }
}

pub fn attribute(a: &IMFAttributes, key: &GUID) -> String {
    // SAFETY: the buffer includes room for a trailing UTF-16 NUL.
    unsafe {
        let n = a.GetStringLength(key).unwrap_or(0);
        if n == 0 || n > 4096 {
            return String::new();
        }
        let mut buffer = vec![0; n as usize + 1];
        if a.GetString(key, &mut buffer, None).is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&buffer[..n as usize])
    }
}

pub struct Reader {
    pub source: IMFSourceReader,
    _runtime: Runtime,
}

impl Reader {
    pub fn file(path: &Path) -> Result<Self> {
        Self::open(path, false)
    }
    fn open(path: &Path, accelerated: bool) -> Result<Self> {
        let runtime = Runtime::start()?;
        let attrs = if accelerated {
            Some(video_device()?)
        } else {
            None
        };
        // SAFETY: MFCreateFile opens a local file as bytes. Never pass an
        // imported location to a network-capable URL resolver.
        unsafe {
            let stream = MFCreateFile(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                &HSTRING::from(path),
            )?;
            let source = MFCreateSourceReaderFromByteStream(&stream, attrs.as_ref())?;
            Ok(Self {
                source,
                _runtime: runtime,
            })
        }
    }

    pub fn duration_ms(&self) -> Result<f64> {
        use StructuredStorage::{PropVariantClear, PropVariantToUInt64};
        // SAFETY: the reader owns the presentation. We own and clear the copy.
        unsafe {
            let mut value = self
                .source
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
            let ticks = PropVariantToUInt64(&value);
            PropVariantClear(&mut value)?;
            Ok(ticks? as f64 / 10_000.)
        }
    }
}

/// The reader keeps the manager alive, and the manager retains the device.
/// Decode workers get their own device so a driver reset cannot interrupt
/// an unrelated recording or a separate editor preview.
fn video_device() -> Result<IMFAttributes> {
    use windows::{
        Win32::{
            Foundation::E_FAIL,
            Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*},
        },
        core::{Error, Interface},
    };
    let (mut device, mut manager, mut token, mut attrs) = (None, None, 0, None);
    // SAFETY: COM out parameters are owned after each success. Protect the
    // device's immediate context before handing it to MF's decoder threads.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            Default::default(),
            D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
        let device = device.ok_or_else(|| Error::from(E_FAIL))?;
        let _ = device
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = manager.ok_or_else(|| Error::from(E_FAIL))?;
        manager.ResetDevice(&device, token)?;
        MFCreateAttributes(&mut attrs, 2)?;
        let attrs = attrs.ok_or_else(|| Error::from(E_FAIL))?;
        attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager)?;
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
        Ok(attrs)
    }
}

fn buffer(data: &[u8], alignment: u32) -> Result<IMFSample> {
    let length = u32::try_from(data.len())
        .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG))?;
    // SAFETY: the buffer was allocated for length bytes and remains locked
    // during the copy. The sample holds a reference after AddBuffer.
    unsafe {
        let sample = MFCreateSample()?;
        let mem = MFCreateAlignedMemoryBuffer(length, alignment)?;
        let mut ptr = std::ptr::null_mut();
        mem.Lock(&mut ptr, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, length as usize);
        mem.Unlock()?;
        mem.SetCurrentLength(length)?;
        sample.AddBuffer(&mem)?;
        Ok(sample)
    }
}
pub fn bytes(sample: &IMFSample) -> Result<Vec<u8>> {
    // SAFETY: ConvertToContiguousBuffer exposes the current bytes of all sample buffers
    // contiguously. Do not retain pointers across Unlock.
    unsafe {
        let memory = sample.ConvertToContiguousBuffer()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0;
        memory.Lock(&mut ptr, None, Some(&mut len))?;
        let out = if len == 0 {
            vec![]
        } else {
            std::slice::from_raw_parts(ptr, len as usize).to_vec()
        };
        memory.Unlock()?;
        Ok(out)
    }
}
