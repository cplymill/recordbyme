//! Shared facilities used by the Windows app and its Rust packaging tools.
pub mod bundle;
pub mod flv;
pub mod foundation;
pub mod http;
pub mod mp4;
pub mod recordings;
pub mod storage;
pub mod stream;
pub mod wallpapers;

/// Locate development assets for the current Cargo invocation. Cargo can
/// reuse the same executable in different checkouts sharing a target folder.
/// The compiled location is only a fallback for direct test/debug launches.
pub fn workspace_root() -> std::path::PathBuf {
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    let mut root = std::path::PathBuf::from(manifest);
    root.pop();
    root
}
