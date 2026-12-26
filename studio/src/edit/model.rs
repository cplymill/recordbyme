//! RES Producer project data, versions 2 and 3. Times are milliseconds on the editable timeline.
//! Keep extension fields so that editing a project does not erase unrelated settings.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub type Extra = BTreeMap<String, Value>;
pub type TrackSettings = BTreeMap<String, Gain>;

// Each field has the same default for a new document and a missing JSON property.
macro_rules! record {
    ($name:ident { $($(#[$meta:meta])* $field:ident : $ty:ty = $default:expr),* $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, rename_all="camelCase")]
        pub struct $name {
            $($(#[$meta])* pub $field: $ty,)*
        }
        impl Default for $name {
            fn default() -> Self { Self { $($field: $default,)* } }
        }
    }
}

record!(Project {
    version: u32 = 2,
    #[serde(alias = "recordByMePreview", skip_serializing_if = "Option::is_none")]
    res_producer_preview: Option<String> = None,
    #[serde(skip_serializing_if = "Option::is_none")]
    project_id: Option<String> = None,
    video_path: String = String::new(),
    editor: Edit = Edit::default(),
    #[serde(flatten)]
    extra: Extra = Extra::new()
});

record!(Crop {
    x: f32 = 0.,
    y: f32 = 0.,
    width: f32 = 1.,
    height: f32 = 1.
});
impl Crop {
    pub fn constrain(&mut self) {
        self.x = self.x.clamp(0., 0.99);
        self.y = self.y.clamp(0., 0.99);
        self.width = self.width.clamp(0.01, 1.).min(1. - self.x);
        self.height = self.height.clamp(0.01, 1.).min(1. - self.y);
    }
}

record!(Padding {
    top: f32 = 20.,
    bottom: f32 = 20.,
    left: f32 = 20.,
    right: f32 = 20.,
    linked: bool = true
});

record!(Webcam {
    enabled: bool = false,
    source_path: Option<String> = None,
    time_offset_ms: f64 = 0.,
    mirror: bool = true,
    crop_region: Crop = Crop::default(),
    corner: String = "bottom-right".into(),
    position_preset: String = "bottom-right".into(),
    position_x: f32 = 1., position_y: f32 = 1.,
    size: f32 = 40., width: f32 = 40., height: f32 = 40.,
    react_to_zoom: bool = true,
    roundness: f32 = 100.,
    shadow: f32 = 0.3, margin: f32 = 24.,
    #[serde(flatten)]
    extra: Extra = Extra::new()
});

record!(Span {
    id: String = String::new(),
    start_ms: f64 = 0.,
    end_ms: f64 = 0.
});
impl Span {
    pub fn new(id: impl Into<String>, start_ms: f64, end_ms: f64) -> Self {
        Self {
            id: id.into(),
            start_ms,
            end_ms,
        }
    }
    pub fn contains(&self, t: f64) -> bool {
        self.start_ms <= t && t < self.end_ms
    }
    pub fn duration(&self) -> f64 {
        (self.end_ms - self.start_ms).max(0.)
    }
}

record!(Clip {
    #[serde(flatten)]
    span: Span = Span::default(),
    speed: f64 = 1.,
    muted: bool = false,
    show_source_audio: bool = true,
    // A split inside a retimed clip may not start at its source timestamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    source_start_ms: Option<f64> = None,
    #[serde(flatten)]
    extra: Extra = Extra::new()
});
impl Clip {
    pub fn source_start(&self) -> f64 {
        self.source_start_ms.unwrap_or(self.span.start_ms)
    }
    pub fn source_at(&self, t: f64) -> f64 {
        self.source_start() + (t - self.span.start_ms) * self.speed
    }
}

record!(Focus {
    cx: f32 = 0.5,
    cy: f32 = 0.5
});
record!(Zoom {
    #[serde(flatten)]
    span: Span = Span::default(),
    depth: u8 = 3,
    focus: Focus = Focus::default(),
    mode: String = "manual".into(),
    #[serde(flatten)]
    extra: Extra = Extra::new()
});
record!(Position {
    x: f32 = 50.,
    y: f32 = 50.
});
record!(Size {
    width: f32 = 30.,
    height: f32 = 20.
});
record!(TextStyle {
    color: String = "#FFFFFF".into(),
    background_color: String = "transparent".into(),
    font_size: f32 = 32.,
    font_family: String = "Segoe UI".into(),
    font_weight: String = "bold".into(),
    font_style: String = "normal".into(),
    text_decoration: String = "none".into(),
    text_align: String = "center".into(),
    border_radius: f32 = 8.
});
record!(Figure {
    arrow_direction: String = "right".into(),
    color: String = "#38D9B6".into(),
    stroke_width: f32 = 4.
});
record!(Annotation {
    #[serde(flatten)]
    span: Span = Span::default(),
    #[serde(rename="type")]
    kind: String = "text".into(),
    content: String = String::new(),
    #[serde(skip_serializing_if = "Option::is_none")]
    text_content: Option<String> = None,
    #[serde(skip_serializing_if = "Option::is_none")]
    image_content: Option<String> = None,
    position: Position = Position::default(), size: Size = Size::default(),
    style: TextStyle = TextStyle::default(), z_index: i32 = 1, track_index: usize = 0,
    figure_data: Figure = Figure::default(),
    blur_intensity: f32 = 20., blur_color: String = "transparent".into(),
    #[serde(flatten)]
    extra: Extra = Extra::new()
});
impl Annotation {
    pub fn value(&self) -> &str {
        match self.kind.as_str() {
            "text" => self.text_content.as_deref(),
            "image" => self.image_content.as_deref(),
            _ => None,
        }
        .unwrap_or(&self.content)
    }
}

record!(Gain {
    volume: f32 = 1.,
    normalize: bool = false
});
impl Gain {
    pub fn level(&self) -> f32 {
        self.volume.clamp(0., 4.) * if self.normalize { 1.35 } else { 1. }
    }
}
// A local movie on its own timeline row. Source offsets are independent of
// the primary recording and survive moving, trimming and splitting.
record!(VideoLayer {
    #[serde(flatten)]
    span: Span = Span::default(),
    video_path: String = String::new(),
    track_index: usize = 0,
    source_offset_ms: f64 = 0.,
    source_duration_ms: f64 = 0.,
    speed: f64 = 1.,
    aspect: f32 = 16. / 9.,
    has_audio: bool = false,
    muted: bool = false,
    gain: Gain = Gain::default(),
    size: f32 = 100.,
    position: Position = Position::default(),
    #[serde(flatten)]
    extra: Extra = Extra::new()
});

record!(Audio {
    #[serde(flatten)]
    span: Span = Span::default(),
    audio_path: String = String::new(),
    #[serde(skip_serializing_if = "Option::is_none")]
    unfiltered_audio_path: Option<String> = None,
    source_offset_ms: f64 = 0.,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_duration_ms: Option<f64> = None,
    stream: usize = 0, speed: f64 = 1.,
    track_index: usize = 0,
    #[serde(flatten)]
    gain: Gain = Gain::default(),
    ducking_amount: f32 = 0., is_voice_over: bool = false, is_microphone: bool = false,
    #[serde(flatten)]
    extra: Extra = Extra::new()
});
impl Audio {
    pub fn voice(&self) -> bool {
        self.is_voice_over || self.is_microphone
    }
}

record!(Word {
    text: String = String::new(),
    start_ms: f64 = 0.,
    end_ms: f64 = 0.,
    leading_space: bool = false
});
record!(Cue {
    #[serde(flatten)]
    span: Span = Span::default(),
    text: String = String::new(), words: Vec<Word> = vec![],
    #[serde(flatten)]
    extra: Extra = Extra::new()
});
record!(CaptionStyle {
    enabled: bool = false,
    timeline_quick_add: bool = true,
    language: String = "auto".into(),
    font_family: String = "Segoe UI".into(),
    font_size: f32 = 30.,
    bottom_offset: f32 = 3.,
    max_width: f32 = 62.,
    max_rows: usize = 1,
    animation_style: String = "fade".into(),
    box_radius: f32 = 17.5,
    text_color: String = "#FFFFFF".into(),
    inactive_text_color: String = "#A3A3A3".into(),
    background_opacity: f32 = 0.9,
    #[serde(flatten)]
    extra: Extra = Extra::new()
});

record!(CursorPoint {
    time_ms: f64 = 0.,
    cx: f32 = 0.5,
    cy: f32 = 0.5,
    interaction_type: String = "move".into(),
    cursor_type: String = "arrow".into()
});

record!(BlurTuning {
    pan_velocity_threshold: f32 = 0.,
    zoom_velocity_threshold: f32 = 0.,
    max_directional_blur_px: f32 = 41.8,
    max_radial_blur_strength: f32 = 1.,
    #[serde(flatten)]
    extra: Extra = Extra::new()
});

// Unrecognized curve identifiers have always used the classic cubic curve.
// Normalize on input, including imported presets, so saves use the same vocabulary as the UI.
fn read_easing<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let curve = String::deserialize(deserializer)?;
    Ok(match curve.as_str() {
        "glide" | "linear" | "smooth" | "snappy" | "classic" => curve,
        _ => "classic".into(),
    })
}

record!(Motion {
    connect_zooms: bool = true, zoom_in_duration_ms: f64 = 1522.575, zoom_in_overlap_ms: f64 = 500.,
    zoom_out_duration_ms: f64 = 1015.05, connected_zoom_gap_ms: f64 = 1500.,
    connected_zoom_duration_ms: f64 = 1000.,
    #[serde(deserialize_with = "read_easing")]
    zoom_in_easing: String = "classic".into(),
    #[serde(deserialize_with = "read_easing")]
    zoom_out_easing: String = "classic".into(),
    #[serde(deserialize_with = "read_easing")]
    connected_zoom_easing: String = "glide".into(),
    zoom_motion_blur: f32 = 0.35, zoom_smoothness: f32 = 0.5, zoom_classic_mode: bool = false,
    zoom_motion_blur_tuning: BlurTuning = BlurTuning::default(),
    zoom_temporal_motion_blur: f32 = 0.35, zoom_motion_blur_sample_count: Option<u32> = None,
    zoom_motion_blur_shutter_fraction: Option<f32> = None,
    camera_spring_stiffness_multiplier: f32 = 1., camera_spring_damping_multiplier: f32 = 1.13,
    camera_spring_mass_multiplier: f32 = 1.12
});
impl Motion {
    pub const MAX_SAMPLES: usize = 61;
    pub const MAX_SHUTTER: f32 = 3.;
}
record!(Pointer {
    show_cursor: bool = true,
    loop_cursor: bool = false,
    cursor_style: String = "windows11".into(),
    cursor_click_effect: String = "none".into(),
    cursor_click_effect_color: String = "#2563EB".into(),
    cursor_click_effect_scale: f32 = 1.,
    cursor_click_effect_opacity: f32 = 1.,
    cursor_click_effect_duration_ms: f64 = 600.,
    cursor_size: f32 = 3.,
    cursor_smoothing: f32 = 0.67,
    cursor_motion_blur: f32 = 0.6,
    cursor_click_bounce: f32 = 2.,
    cursor_click_bounce_duration: f64 = 350.,
    cursor_sway: f32 = 0.4,
    cursor_spring_stiffness_multiplier: f32 = 1.,
    cursor_spring_damping_multiplier: f32 = 1.,
    cursor_spring_mass_multiplier: f32 = 1.
});
record!(Output {
    export_encoding_mode: String = "balanced".into(),
    export_backend_preference: String = "auto".into(),
    export_pipeline_model: String = "modern".into(),
    export_quality: String = "source".into(),
    mp4_frame_rate: u32 = 30,
    export_format: String = "mp4".into(),
    gif_frame_rate: u32 = 15,
    gif_loop: bool = true,
    gif_size_preset: String = "medium".into(),
    write_srt: bool = false,
    write_vtt: bool = false,
    burn_captions: bool = true
});
impl Output {
    pub fn frame_rate(&self) -> u32 {
        if self.export_format == "gif" {
            self.gif_frame_rate.clamp(1, 30)
        } else {
            self.mp4_frame_rate.clamp(1, 120)
        }
    }
}
record!(Edit {
    markers: Vec<f64> = vec![],
    wallpaper: String = "/wallpapers/mint-current.jpg".into(),
    shadow_intensity: f32 = 0.35, background_blur: f32 = 0., border_radius: f32 = 3.,
    padding: Padding = Padding::default(), crop_region: Crop = Crop::default(),
    aspect_ratio: String = "native".into(),
    webcam: Webcam = Webcam::default(),
    #[serde(flatten)]
    motion: Motion = Motion::default(),
    #[serde(flatten)]
    pointer: Pointer = Pointer::default(),
    zoom_regions: Vec<Zoom> = vec![], trim_regions: Vec<Span> = vec![],
    clip_regions: Vec<Clip> = vec![], speed_regions: Vec<Clip> = vec![],
    #[serde(skip_serializing_if = "Vec::is_empty")]
    video_layers: Vec<VideoLayer> = vec![],
    annotation_regions: Vec<Annotation> = vec![], audio_regions: Vec<Audio> = vec![],
    auto_captions: Vec<Cue> = vec![], auto_caption_settings: CaptionStyle = CaptionStyle::default(),
    source_audio_track_settings_by_clip: BTreeMap<String, TrackSettings> = BTreeMap::new(),
    default_source_audio_track_settings: TrackSettings = TrackSettings::new(),
    #[serde(flatten)]
    output: Output = Output::default(),
    #[serde(flatten)]
    extra: Extra = Extra::new()
});
