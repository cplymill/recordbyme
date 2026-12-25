mod assets;
#[cfg(test)]
mod avatar_reel;
pub(crate) use assets::decode_image;
mod cues;
mod cursor;
mod effects;
mod export;
mod fonts;
mod gallery;
mod inspector;
mod job;
mod join;
pub(crate) use job::{Job, Progress};
mod layout;
mod letters;
pub(crate) mod media;
mod mix;
mod model;
mod motion;
mod paint;
mod peaks;
mod player;
mod popups;
mod probe;
pub(crate) mod project;
mod render;
mod scale;
mod session;
mod settings;
pub(crate) mod sound;
mod speech;
mod subtitles;
#[cfg(test)]
mod tests;
mod thumbnails;
mod timeline;
mod tracks;
mod transcribe;
#[cfg(test)]
mod ui_tests;
pub(crate) mod verify;
mod video;
mod voice;
mod workspace;
pub(crate) use model::CursorPoint;
pub use workspace::Workspace;

type Result<T> = std::result::Result<T, String>;
