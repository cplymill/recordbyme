use super::{Result, model::Edit, project, session::Command};
use crate::library;
use eframe::egui::{Context, Key, Modifiers};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Binding {
    key: String,
    ctrl: bool,
    shift: bool,
    alt: bool,
}
impl Binding {
    pub fn display(&self) -> String {
        format!(
            "{}{}{}{}",
            if self.ctrl { "Ctrl + " } else { "" },
            if self.shift { "Shift + " } else { "" },
            if self.alt { "Alt + " } else { "" },
            self.key
        )
    }
    fn matches(&self, modifiers: Modifiers, key: Key) -> bool {
        modifiers.ctrl == self.ctrl
            && modifiers.alt == self.alt
            && modifiers.shift == self.shift
            && key.name() == self.key
    }
}
pub const COMMANDS: [(&str, Command); 6] = [
    ("Add zoom", Command::Zoom),
    ("Split clip", Command::Split),
    ("Add text", Command::Text),
    ("Add marker", Command::Mark),
    ("Delete selection", Command::Delete),
    ("Play or pause", Command::Play),
];
const LEGACY_KEYS: [&str; COMMANDS.len()] = [
    "addZoom",
    "splitClip",
    "addAnnotation",
    "addKeyframe",
    "deleteSelected",
    "playPause",
];

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub auto_zoom: bool,
    pub model: Option<PathBuf>,
    pub shortcuts: [Binding; COMMANDS.len()],
    pub presets: BTreeMap<String, Edit>,
    pub fonts: BTreeMap<String, String>,
    pub defaults: Option<Edit>,
    pub remember_style: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            auto_zoom: true,
            model: None,
            shortcuts: [Key::Z, Key::C, Key::A, Key::F, Key::D, Key::Space].map(|key| Binding {
                key: key.name().into(),
                ctrl: key == Key::D,
                alt: false,
                shift: false,
            }),
            presets: BTreeMap::new(),
            fonts: BTreeMap::new(),
            defaults: None,
            remember_style: true,
        }
    }
}
impl Settings {
    pub fn load() -> Self {
        if let Some(saved) = library::load::<Option<Self>>("editor.json") {
            return saved;
        }
        let Some(dir) = library::legacy() else {
            return Self::default();
        };
        let prefs = project::read_json(&dir.join("app-settings.json")).unwrap_or_default();
        let bindings = project::read_json(&dir.join("shortcuts.json")).unwrap_or_default();
        Self::migrate(&prefs, &bindings)
    }
    fn migrate(store: &Value, keys: &Value) -> Self {
        let mut settings = Self::default();
        let prefs = &store["recordly.editor.preferences"];
        settings.auto_zoom = prefs["autoApplyFreshRecordingAutoZooms"]
            .as_bool()
            .unwrap_or(true);
        settings.model = prefs["whisperModelPath"]
            .as_str()
            .and_then(|s| super::media::local_path(s, Path::new("")).ok())
            .filter(|p| super::media::extension_is(p, &["bin"]));
        settings.defaults = legacy_style(prefs);
        if let Some(items) = store["recordly.editor.presets"].as_array() {
            for item in items {
                let Some(name) = item["name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|n| !n.is_empty() && n.chars().count() <= 64)
                else {
                    continue;
                };
                if let Some(style) = legacy_style(&item["snapshot"]) {
                    settings.presets.entry(name.into()).or_insert(style);
                }
            }
        }
        // Resolve the whole set at once. An existing pair of swapped
        // shortcuts is valid even though either one alone would conflict.
        let mut mapped = settings.shortcuts.clone();
        for (i, id) in LEGACY_KEYS.iter().enumerate() {
            if let Ok(mut binding) = serde_json::from_value::<Binding>(keys[*id].clone())
                && let Some(key) = Key::from_name(&binding.key).or_else(|| {
                    Key::ALL
                        .iter()
                        .copied()
                        .find(|k| k.name().eq_ignore_ascii_case(&binding.key))
                })
                && !reserved(key, binding.ctrl)
            {
                binding.key = key.name().into();
                mapped[i] = binding;
            }
        }
        // Roll just the conflicting pair back. Each pass restores at least
        // one default, so even a chain of collisions terminates.
        while let Some((i, j)) = mapped
            .iter()
            .enumerate()
            .find_map(|(i, b)| mapped[..i].iter().position(|x| x == b).map(|j| (i, j)))
        {
            mapped[i] = settings.shortcuts[i].clone();
            mapped[j] = settings.shortcuts[j].clone();
        }
        settings.shortcuts = mapped;
        settings
    }
    pub fn remember(&mut self, edit: &Edit) -> Result<()> {
        if !self.remember_style {
            return Ok(());
        }
        let mut style = snapshot(edit);
        // Crop coordinates and caption visibility belong to a specific video.
        style.crop_region = Default::default();
        if self.defaults.as_ref() != Some(&style) {
            let old = self.defaults.replace(style);
            if let Err(e) = self.persist() {
                self.defaults = old;
                return Err(e);
            }
        }
        Ok(())
    }
    pub fn persist(&self) -> Result<()> {
        library::store("editor.json", self)
    }
    pub fn shortcut_tip(&self, command: Command, label: &str) -> String {
        match COMMANDS.iter().position(|(_, c)| *c == command) {
            Some(i) => format!("{label}  ·  {}", self.shortcuts[i].display()),
            None => label.to_owned(),
        }
    }
    pub fn focus_shortcut_available(&self) -> bool {
        !self
            .shortcuts
            .iter()
            .any(|b| b.matches(Modifiers::NONE, Key::F11))
    }
    pub fn shortcut(&self, ctx: &Context) -> Option<Command> {
        ctx.input(|i| {
            i.events.iter().find_map(|event| {
                if let eframe::egui::Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } = event
                {
                    self.shortcuts
                        .iter()
                        .position(|b| b.matches(*modifiers, *key))
                        .map(|i| COMMANDS[i].1)
                } else {
                    None
                }
            })
        })
    }
    pub fn assign(&mut self, index: usize, key: Key, modifiers: Modifiers) -> Result<()> {
        if index >= COMMANDS.len() || reserved(key, modifiers.ctrl) {
            return Err("That shortcut is already used by the editor.".into());
        }
        if let Some(i) = self
            .shortcuts
            .iter()
            .position(|b| b.matches(modifiers, key))
            && i != index
        {
            return Err(format!("That shortcut is used for {}.", COMMANDS[i].0));
        }
        let next = Binding {
            key: key.name().into(),
            ctrl: modifiers.ctrl,
            shift: modifiers.shift,
            alt: modifiers.alt,
        };
        let old = std::mem::replace(&mut self.shortcuts[index], next);
        if let Err(e) = self.persist() {
            self.shortcuts[index] = old;
            return Err(e);
        }
        Ok(())
    }
    pub fn store_preset(&mut self, name: &str, edit: &Edit) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 64 {
            return Err("Give the preset a name up to 64 characters.".into());
        }
        let old = self.presets.insert(name.to_owned(), snapshot(edit));
        if let Err(e) = self.persist() {
            self.presets.remove(name);
            if let Some(old) = old {
                self.presets.insert(name.to_owned(), old);
            }
            return Err(e);
        }
        Ok(())
    }
}

fn reserved(key: Key, ctrl: bool) -> bool {
    matches!(
        key,
        Key::Escape
            | Key::Tab
            | Key::Delete
            | Key::Backspace
            | Key::Home
            | Key::End
            | Key::ArrowRight
            | Key::ArrowLeft
            | Key::F1
    ) || (ctrl && matches!(key, Key::Z | Key::Y | Key::O | Key::S | Key::E))
}
fn legacy_style(data: &Value) -> Option<Edit> {
    let mut raw = data.as_object()?.clone();
    // Preferences and presets may contain paths or extensions. Only carry
    // over supported display fields, never an external executable or media.
    let keys = serde_json::to_value(Edit::default()).ok()?;
    if raw.get("borderRadiusUnit").and_then(Value::as_str) != Some("percent")
        && let Some(px) = raw.get("borderRadius").and_then(Value::as_f64)
    {
        raw.insert("borderRadius".into(), Value::from(px / 10.8));
    }
    raw.retain(|k, v| keys.get(k).is_some() && !v.is_null() && !v.is_array());
    let mut raw = Value::Object(raw);
    project::upgrade_controls(&mut raw);
    let mut e = snapshot(&serde_json::from_value(raw).ok()?);
    let mut warnings = vec![];
    if project::normalize_wallpaper(&mut e.wallpaper, Path::new(""), &mut warnings).is_err()
        || !warnings.is_empty()
    {
        e.wallpaper = Edit::default().wallpaper;
    }
    e.crop_region.constrain();
    e.webcam.crop_region.constrain();
    Some(e)
}
fn snapshot(edit: &Edit) -> Edit {
    let mut preset = Edit::default();
    apply_preset(&mut preset, edit);
    preset
}
pub fn apply_preset(edit: &mut Edit, preset: &Edit) {
    edit.wallpaper.clone_from(&preset.wallpaper);
    edit.shadow_intensity = preset.shadow_intensity;
    edit.border_radius = preset.border_radius;
    edit.background_blur = preset.background_blur;
    edit.aspect_ratio.clone_from(&preset.aspect_ratio);
    edit.motion.clone_from(&preset.motion);
    edit.pointer.clone_from(&preset.pointer);
    edit.output.clone_from(&preset.output);
    edit.padding.clone_from(&preset.padding);
    edit.crop_region.clone_from(&preset.crop_region);
    let old = std::mem::replace(
        &mut edit.auto_caption_settings,
        preset.auto_caption_settings.clone(),
    );
    edit.auto_caption_settings.enabled = old.enabled;
    edit.auto_caption_settings.extra = old.extra;
    let old = std::mem::replace(&mut edit.webcam, preset.webcam.clone());
    edit.webcam.extra = old.extra;
    edit.webcam.source_path = old.source_path;
    edit.webcam.enabled = old.enabled;
    edit.webcam.time_offset_ms = old.time_offset_ms;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn conflicting_old_shortcuts_keep_unrelated_customizations() {
        let keys = serde_json::json!({"addZoom":{"key":"q"},"splitClip":{"key":"q"},"addAnnotation":{"key":"u"}});
        let s = Settings::migrate(&Value::Null, &keys);
        assert_eq!(
            s.shortcuts.map(|b| b.display()),
            ["Z", "C", "U", "F", "Ctrl + D", "Space"]
        );
    }
    #[test]
    fn older_presets_and_swapped_shortcuts_keep_only_reusable_settings() {
        use serde_json::json;
        let input = json!({
            "recordly.editor.preferences":{
                "autoApplyFreshRecordingAutoZooms":false,
                "borderRadius":27,"wallpaper":"#4411ff",
                "webcam":{"enabled":true,"sourcePath":"private-video.mp4","width":36,"private":"private stuff"},
                "whisperExecutablePath":"would-not-run.exe",
                "autoCaptions":[{"text":"private"}],
                "padding":14
            },
            "recordly.editor.presets":[
                {"name":"Broadcast","snapshot":{"padding":5,"cropRegion":{"x":0.1,"width":0.7},
                    "borderRadiusUnit":"percent","borderRadius":6,"webcam":{"corner":"top-left","size":28}}},
                {"name":"invalid","snapshot":42}
            ]
        });
        let keys = json!({"addZoom":{"key":"c"},"splitClip":{"key":"z"},
            "addAnnotation":{"key":"B","shift":true},"addKeyframe":{"key":"s","ctrl":true},
            "playPause":{"key":" "}});
        let settings = Settings::migrate(&input, &keys);
        let defaults = settings.defaults.as_ref().unwrap();
        assert!(!settings.auto_zoom);
        assert_eq!(defaults.border_radius, 2.5);
        assert_eq!(defaults.padding.top, 14.);
        assert_eq!(defaults.wallpaper, "#4411ff");
        assert_eq!(defaults.webcam.width, 36.);
        assert!(!defaults.webcam.enabled);
        let json = serde_json::to_string(&settings).unwrap();
        assert!(!json.contains("private") && !json.contains("would-not-run"));
        assert_eq!(settings.presets.len(), 1);
        let p = &settings.presets["Broadcast"];
        assert_eq!(p.webcam.position_preset, "top-left");
        assert_eq!(p.webcam.width, 28.);
        assert_eq!(p.crop_region.width, 0.7);
        assert_eq!(p.border_radius, 6.);
        assert_eq!(
            settings.shortcuts.map(|s| s.display()),
            ["C", "Z", "Shift + B", "F", "Ctrl + D", "Space"]
        );
    }
    #[test]
    fn remember_style_preserves_a_new_recordings_own_crop_and_tracks() {
        let mut edit = Edit::default();
        edit.initialize(400.).unwrap();
        edit.crop_region.width = 0.5;
        edit.background_blur = 0.9;
        edit.webcam.source_path = Some("recording.mp4".into());
        let mut s = Settings::default();
        s.remember(&edit).unwrap();
        let prior = s.defaults.as_ref().unwrap();
        assert_eq!(prior.background_blur, 0.9);
        assert_eq!(prior.crop_region.width, 1.);
        assert!(prior.clip_regions.is_empty() && prior.webcam.source_path.is_none());
        assert!(s.assign(0, Key::S, Modifiers::CTRL).is_err());
        assert!(s.assign(0, Key::C, Modifiers::NONE).is_err());
        assert!(s.assign(25, Key::F, Modifiers::NONE).is_err());
    }
    #[test]
    fn presets_never_replace_footage() {
        let mut src = Edit::default();
        src.initialize(100.).unwrap();
        src.webcam.source_path = Some("private.mp4".into());
        src.add_cue(0., "private".into()).unwrap();
        src.padding.left = 11.;
        let mut s = Settings::default();
        s.store_preset("Reusable", &src).unwrap();
        let config = serde_json::to_string(&s).unwrap();
        assert!(!config.contains("private"));
        let mut dest = Edit::default();
        dest.initialize(300.).unwrap();
        dest.webcam.source_path = Some("local.mp4".into());
        apply_preset(&mut dest, &s.presets["Reusable"]);
        assert_eq!(dest.last_ms(), 300.);
        assert_eq!(dest.padding.left, 11.);
        assert_eq!(dest.webcam.source_path.as_deref(), Some("local.mp4"));
    }
}
