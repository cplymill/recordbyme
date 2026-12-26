//! Only processing and presentation settings and explicitly applied scene assets persist.
//! Startup never opens an input, asset, destination or on-air session.
use crate::{audio::Cleanup, cards::Cards, encoder::Quality, engine::Engine, scene::Placement};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_SETTINGS: usize = 32768;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preferences {
    height: u32,
    fps: u32,
    pub use_hardware: bool,
    pub overlay: Placement,
    #[serde(default)]
    pub cards: Cards,
    #[serde(default = "unprocessed")]
    pub microphone: Cleanup,
}

// Preserve the original Studio mix for profiles created before input filters.
fn unprocessed() -> Cleanup {
    Cleanup::OFF
}

fn location() -> Option<PathBuf> {
    if cfg!(any(test, feature = "screenshots")) {
        return None;
    }
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    base.is_absolute()
        .then(|| base.join("Record By Me/Studio/layout.toml"))
}

impl Preferences {
    pub fn new(engine: &Engine, use_hardware: bool) -> Self {
        Self {
            height: engine.quality.height,
            fps: engine.quality.fps,
            use_hardware,
            overlay: engine.program.placement,
            cards: (*engine.program.cards).clone(),
            microphone: engine.microphone,
        }
    }

    pub fn quality(&self) -> Quality {
        Quality::PRESETS
            .into_iter()
            .find(|preset| (preset.height, preset.fps) == (self.height, self.fps))
            .unwrap_or(Quality::PRESETS[0])
    }

    pub fn load() -> Option<Self> {
        Self::read(&location()?)
    }

    fn read(file: &Path) -> Option<Self> {
        let mut text = String::new();
        let input = fs::File::open(file).ok()?;
        if !input.metadata().ok()?.is_file()
            || input
                .take(MAX_SETTINGS as u64 + 1)
                .read_to_string(&mut text)
                .ok()?
                > MAX_SETTINGS
        {
            return None;
        }
        let mut prefs: Self = toml::from_str(&text).ok()?;
        prefs.cards.ending_seconds = prefs.cards.duration();
        let p = prefs.overlay;
        ((0.0..=1.0).contains(&p.x) && (0.0..=1.0).contains(&p.y) && (0.08..=1.0).contains(&p.size))
            .then_some(prefs)
    }

    pub fn save(self) {
        if let Some(file) = location() {
            // A read-only profile should never interfere with saving a take.
            let _ = self.write(&file);
        }
    }

    fn write(&self, file: &Path) -> std::io::Result<()> {
        let data = toml::to_string(self).map_err(std::io::Error::other)?;
        if data.len() > MAX_SETTINGS {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Scene settings are too long",
            ));
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp = file.with_extension(format!("{}-{nonce}.tmp", std::process::id()));
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = fs::File::create_new(&temp)?;
        let result = output.write_all(data.as_bytes());
        drop(output);
        result
            .and_then(|()| fs::rename(&temp, file))
            .inspect_err(|_| {
                let _ = fs::remove_file(&temp);
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ending_defaults_preserve_existing_scene_settings_and_limit_manually_edited_times() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("layout.toml");
        let base = Preferences::new(&Engine::new(dir.path().to_owned()), false);
        let mut data = toml::Value::try_from(&base).unwrap();
        let cards = data["cards"].as_table_mut().unwrap();
        cards.retain(|k, _| matches!(k, "starting" | "away"));
        cards["starting"]["title"] = "Weekly show".into();
        cards["away"]
            .as_table_mut()
            .unwrap()
            .insert("file".into(), "break.mp4".into());
        fs::write(&file, toml::to_string(&data).unwrap()).unwrap();
        let loaded = Preferences::read(&file).unwrap().cards;
        assert_eq!(loaded.starting.title, "Weekly show");
        assert_eq!(loaded.away.file.unwrap(), PathBuf::from("break.mp4"));
        assert_eq!(loaded.ending, Cards::default().ending);
        assert_eq!(loaded.ending_seconds, 10);
        assert!(loaded.fade_to_ending && !loaded.stop_recording);
        for (value, expected) in [(0, 1), (1000, 120)] {
            data["cards"]
                .as_table_mut()
                .unwrap()
                .insert("ending_seconds".into(), toml::Value::Integer(value));
            fs::write(&file, toml::to_string(&data).unwrap()).unwrap();
            assert_eq!(
                Preferences::read(&file).unwrap().cards.ending_seconds,
                expected
            );
        }
    }

    #[test]
    fn remembered_presentation_settings_exclude_capture_sources() {
        let mut engine = Engine::new("private-folder".into());
        engine.quality = Quality::PRESETS[3];
        engine.program.placement = Placement {
            x: 0.13,
            y: 0.358,
            size: 0.62,
        };
        engine.program.avatar = true;
        engine.microphone = Cleanup::default();
        let mut prefs = Preferences::new(&engine, false);
        prefs.cards.starting.file = Some("C:/Studio samples/Intro.mp4".into());
        prefs.cards.away.title = "Coffee break".into();
        prefs.cards.starting.volume = 68;
        prefs.cards.ending.title = "Until next week".into();
        prefs.cards.ending_seconds = 18;
        prefs.cards.fade_to_ending = false;
        prefs.cards.stop_recording = true;
        let dir = std::env::temp_dir().join(format!("studio-layout-{}", std::process::id()));
        let file = dir.join("layout.toml");
        prefs.write(&file).unwrap();
        let recovered = Preferences::read(&file).unwrap();
        assert_eq!(recovered, prefs);
        assert_eq!(recovered.quality(), Quality::PRESETS[3]);
        let data = fs::read_to_string(&file).unwrap();
        let mut oversized = prefs.clone();
        oversized.cards.away.title = "x".repeat(MAX_SETTINGS);
        assert!(oversized.write(&file).is_err());
        assert_eq!(Preferences::read(&file).unwrap(), prefs);
        assert!(
            !data.contains("private-folder")
                && !data.contains("avatar")
                && !data.contains("local-encoder")
        );
        prefs.fps = 9999;
        prefs.write(&file).unwrap();
        assert_eq!(
            Preferences::read(&file).unwrap().quality(),
            Quality::PRESETS[0]
        );
        prefs.overlay.x = f32::NAN;
        prefs.write(&file).unwrap();
        assert!(Preferences::read(&file).is_none());
        fs::write(&file, "{bad").unwrap();
        assert!(Preferences::read(&file).is_none());
        let legacy = data.split("[cards").next().unwrap();
        fs::write(&file, legacy).unwrap();
        let legacy = Preferences::read(&file).unwrap();
        assert_eq!(legacy.cards, Cards::default());
        assert_eq!(legacy.microphone, Cleanup::OFF);
        let exact = format!("{data: <MAX_SETTINGS$}");
        fs::write(&file, &exact).unwrap();
        assert!(Preferences::read(&file).is_some());
        fs::write(&file, exact + " ").unwrap();
        assert!(Preferences::read(&file).is_none());
        fs::remove_file(&file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
