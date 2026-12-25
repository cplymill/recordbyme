//! Bounded, synchronous HTTPS for public downloads. Never send Windows
//! login credentials. Only call on a worker thread or in the build tool.
use sha2::{Digest, Sha256};
use std::{ffi::c_void, fs, io::Write, path::Path, ptr};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{HSTRING, PCWSTR, w},
};

type Result<T> = std::result::Result<T, String>;

struct Handle(*mut c_void);
impl Handle {
    fn open(raw: *mut c_void) -> Result<Self> {
        if raw.is_null() {
            Err("Cannot open a connection to the download server.".into())
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: uniquely owned live WinHTTP handle.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

fn endpoint(address: &str) -> Result<(HSTRING, HSTRING)> {
    let url = url::Url::parse(address).map_err(|_| "Invalid download URL.")?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return Err("Expected a public HTTPS address.".into());
    }
    let mut path = url.path().to_owned();
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query)
    }
    Ok((
        HSTRING::from(url.domain().ok_or("Expected a host name.")?),
        HSTRING::from(path),
    ))
}

pub fn get(address: &str, limit: u64, mut consume: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
    let (host, path) = endpoint(address)?;
    let failed = |e: windows::core::Error| format!("HTTPS request failed. {e}");
    // SAFETY: all calls are synchronous. Handles and strings outlive the
    // operations that use them, buffers are sized in bytes, with no callbacks.
    unsafe {
        let session = Handle::open(WinHttpOpen(
            w!("RES Producer"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 15000, 15000, 30000, 30000).map_err(failed)?;
        let conn = Handle::open(WinHttpConnect(session.0, &host, 443, 0))?;
        let req = Handle::open(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        for (key, value) in [
            (
                WINHTTP_OPTION_AUTOLOGON_POLICY,
                WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
            ),
            (
                WINHTTP_OPTION_REDIRECT_POLICY,
                WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
            ),
        ] {
            WinHttpSetOption(Some(req.0), key, Some(&value.to_ne_bytes())).map_err(failed)?;
        }
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).map_err(failed)?;
        WinHttpReceiveResponse(req.0, ptr::null_mut()).map_err(failed)?;
        let mut status = 0u32;
        let mut len = 4;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut len,
            ptr::null_mut(),
        )
        .map_err(failed)?;
        if status != 200 {
            return Err(format!("Download server returned HTTP {status}."));
        }
        let mut data = vec![0; 65536];
        let mut remaining = limit;
        loop {
            let mut count = 0;
            WinHttpReadData(
                req.0,
                data.as_mut_ptr().cast(),
                data.len() as u32,
                &mut count,
            )
            .map_err(failed)?;
            if count == 0 {
                break;
            }
            remaining = remaining
                .checked_sub(count as u64)
                .ok_or("Download exceeds the size limit.")?;
            consume(&data[..count as usize])?;
        }
    }
    Ok(())
}

/// Replace a local artifact only after receiving every byte, confirming the
/// digest, and giving the caller a final cancellation opportunity.
pub fn verified(
    address: &str,
    path: &Path,
    sha256: &str,
    limit: u64,
    mut progress: impl FnMut(u64) -> Result<()>,
) -> Result<()> {
    let dir = path.parent().ok_or("Missing download directory.")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut new = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut size = 0;
    let mut hash = Sha256::new();
    progress(0)?;
    get(address, limit, |bytes| {
        hash.update(bytes);
        size += bytes.len() as u64;
        new.write_all(bytes).map_err(|e| e.to_string())?;
        progress(size)
    })?;
    if format!("{:x}", hash.finalize()) != sha256 {
        return Err(
            "The downloaded file is incomplete or changed. Your existing file is unchanged.".into(),
        );
    }
    new.as_file().sync_all().map_err(|e| e.to_string())?;
    progress(size)?;
    new.persist(path).map_err(|e| e.error.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_https_without_embedded_login_or_custom_port() {
        for target in [
            "http://example.net",
            "https://user@example.org",
            "https://example.com:9999",
            "file:///tmp/file",
            "https://127.0.0.1",
            "https://example.org/a#b",
        ] {
            assert!(endpoint(target).is_err())
        }
        let (host, path) = endpoint("https://example.org/a%20b?tag=release").unwrap();
        assert_eq!(host.to_string_lossy(), "example.org");
        assert_eq!(path.to_string_lossy(), "/a%20b?tag=release");
    }
}
