//! Credentials never travel through command-line arguments, recording
//! metadata, project files or error messages. Saving is separately opt-in.
use windows::{
    Win32::Security::Credentials::{
        CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    },
    core::{PCWSTR, PWSTR, w},
};
use zeroize::Zeroizing;

pub type Secret = Zeroizing<String>;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Platform {
    YouTube = 1,
    Twitch = 2,
}

impl Platform {
    pub const BOTH: [Self; 2] = [Self::YouTube, Self::Twitch];
    pub fn label(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::Twitch => "Twitch",
        }
    }
    pub fn host(self) -> &'static str {
        match self {
            Self::YouTube => "a.rtmps.youtube.com",
            Self::Twitch => "ingest.global-contribute.live-video.net",
        }
    }
    pub fn app(self) -> &'static str {
        match self {
            Self::YouTube => "live2",
            Self::Twitch => "app",
        }
    }
    pub fn url(self) -> String {
        format!("rtmps://{}:443/{}", self.host(), self.app())
    }
    pub fn dashboard(self) -> &'static str {
        match self {
            Self::YouTube => "https://www.youtube.com/live_dashboard",
            Self::Twitch => "https://dashboard.twitch.tv/settings/stream",
        }
    }
    fn target(self) -> PCWSTR {
        match self {
            Self::YouTube => w!("Record By Me Studio/YouTube"),
            Self::Twitch => w!("Record By Me Studio/Twitch"),
        }
    }

    pub fn validate(self, key: &str) -> bool {
        (8..=256).contains(&key.len())
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            && key.starts_with("live_") == (self == Self::Twitch)
    }

    pub fn load(self) -> Option<Secret> {
        let mut ptr = std::ptr::null_mut();
        // SAFETY: CredReadW allocates the returned structure and blob together.
        // Copy only the reported bytes before releasing the Win32 allocation.
        unsafe {
            CredReadW(self.target(), CRED_TYPE_GENERIC, None, &mut ptr).ok()?;
            let cred = &*ptr;
            let result = if cred.CredentialBlob.is_null() || cred.CredentialBlobSize > 256 {
                None
            } else {
                let bytes = std::slice::from_raw_parts(
                    cred.CredentialBlob,
                    cred.CredentialBlobSize as usize,
                );
                std::str::from_utf8(bytes)
                    .ok()
                    .filter(|v| self.validate(v))
                    .map(|v| Secret::new(v.to_owned()))
            };
            CredFree(ptr.cast());
            result
        }
    }

    pub fn save(self, key: &str) -> bool {
        if !self.validate(key) {
            return false;
        }
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(self.target().0.cast_mut()),
            UserName: PWSTR(w!("Stream key").0.cast_mut()),
            CredentialBlobSize: key.len() as u32,
            CredentialBlob: key.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        // SAFETY: all buffers are live throughout this synchronous, input-only call.
        unsafe { CredWriteW(&credential, 0).is_ok() }
    }

    pub fn forget(self) -> bool {
        // SAFETY: the target is a static, null-terminated, app-specific name.
        match unsafe { CredDeleteW(self.target(), CRED_TYPE_GENERIC, None) } {
            Ok(()) => true,
            Err(error) => error.code() == windows::Win32::Foundation::ERROR_NOT_FOUND.to_hresult(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn platform_endpoints_are_fixed_and_do_not_accept_urls_or_query_options() {
        assert_eq!(
            Platform::YouTube.url(),
            "rtmps://a.rtmps.youtube.com:443/live2"
        );
        assert_eq!(
            Platform::Twitch.url(),
            "rtmps://ingest.global-contribute.live-video.net:443/app"
        );
        assert!(Platform::YouTube.validate("test-1234-1234-1234-1234"));
        assert!(Platform::Twitch.validate("live_sub_testing_only"));
        assert!(!Platform::YouTube.validate("live_testing_only"));
        assert!(!Platform::Twitch.validate("test-youtube-example"));
        for platform in Platform::BOTH {
            for invalid in [
                "",
                "  ",
                "rtmp://somewhere/live",
                "live_testing?redirect=1",
                "live_test\nkey",
                &"a".repeat(257),
            ] {
                assert!(!platform.validate(invalid));
            }
        }
    }
}
