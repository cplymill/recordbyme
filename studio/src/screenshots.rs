//! Repeatable local UI checks with eframe's single-frame screenshot feature.
//! Excluded from packaged builds. Never open input devices or load keys.
use crate::{
    app::{Dialog, Studio},
    scene::Scene,
};

pub fn prepare(mut studio: Studio) -> Studio {
    let sample = std::env::var("STUDIO_VIEW").unwrap_or_default();
    studio.focus = sample == "focus";
    let sample = if studio.focus {
        "guide"
    } else {
        sample.as_str()
    };
    match sample {
        "avatar" | "creator" | "features" | "live-face" | "fit-live" | "fit-portrait"
        | "background" | "backdrop" => {
            studio.show(Dialog::Avatar);
            if sample != "avatar" {
                studio.avatar_options.index = 4;
                if matches!(sample, "background" | "backdrop") {
                    studio.avatar_options.background_open = true;
                    studio.avatar_options.background = if sample == "background" {
                        crate::scene::AvatarBackground::Color([43, 65, 136])
                    } else {
                        crate::scene::AvatarBackground::Picture(std::sync::Arc::new(
                            crate::scene::BackgroundImage::new(&crate::fixture::backdrop())
                                .unwrap(),
                        ))
                    };
                } else if !matches!(sample, "live-face" | "features") {
                    studio.avatar_options.template();
                }
                studio.avatar_options.live =
                    matches!(sample, "live-face" | "features" | "fit-live");
                if matches!(sample, "features" | "fit-live" | "fit-portrait") {
                    studio.avatar_options.start_fit();
                }
            }
        }
        "clips" => studio.show(Dialog::Clips),
        "video" | "custom" => {
            studio.listen = false;
            let path = std::env::var_os("STUDIO_TEST_CLIP").expect("Set STUDIO_TEST_CLIP");
            std::sync::Arc::make_mut(&mut studio.engine.program.cards)
                .starting
                .file = Some(path.into());
            studio.engine.switch(Scene::Starting);
            for _ in 0..400 {
                studio.engine.sync();
                if studio.engine.can_start() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            if sample == "custom" {
                studio.show(Dialog::Clips);
            }
        }
        "soon" => studio.engine.switch(Scene::Starting),
        "break" => studio.engine.switch(Scene::Break),
        "live" => studio.dialog = Some(Dialog::Live),
        "settings" => studio.dialog = Some(Dialog::Settings),
        "key" => studio.dialog = Some(Dialog::Key(crate::destination::Platform::YouTube)),
        "mic" => studio.dialog = Some(Dialog::Device(1)),
        "guide" | "orbit" | "nova" => {
            if sample == "guide" {
                studio.engine.program.screen.set(crate::fixture::backdrop());
                studio.screen = Some((
                    "Display 1  ·  1920 × 1080".into(),
                    crate::capture::Screen::sample(),
                ));
                studio.engine.program.placement = crate::scene::Placement {
                    x: 0.045,
                    y: 0.88,
                    size: 0.51,
                };
            }
            if sample == "nova" {
                studio.avatar_options.index = 1;
            }
            studio.change_camera(None, true).unwrap();
            studio.engine.program.scene = if sample == "guide" {
                Scene::Together
            } else {
                Scene::Camera
            };
            for _ in 0..50 {
                if studio.engine.program.camera.get().is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        _ => {}
    }
    studio
}
