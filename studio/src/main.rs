#![windows_subsystem = "windows"]

mod app;
mod art;
mod audio;
mod avatar;
mod avatar_dialog;
mod avatar_sheet;
mod capture;
mod cards;
mod clip;
mod clip_dialog;
mod destination;
mod dialogs;
mod edit;
mod encoder;
mod engine;
#[cfg(any(test, feature = "screenshots"))]
mod fixture;
use recordbyme::{flv, foundation};
mod input;
mod library;
mod live_face;
mod panels;
mod picker;
mod preferences;
mod prompter;
mod publish;
mod quick;
mod recording;
#[cfg(test)]
mod rehearsal;
mod scene;
#[cfg(feature = "screenshots")]
mod screenshots;
mod style;
mod surface;
mod tracking;
mod tray;
#[cfg(test)]
mod ui_tests;
mod updates;
mod wave;

use eframe::egui::{ColorImage, IconData, ViewportBuilder};
use std::path::PathBuf;
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW},
    core::w,
};

fn main() {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        if let Err(e) = edit::verify::installed() {
            eprintln!("RES Producer check failed. {e}");
            std::process::exit(1)
        }
        return;
    }
    if run().is_err() {
        // SAFETY: both strings are static, zero-terminated Windows literals.
        unsafe {
            let _ = MessageBoxW(
                None,
                w!(
                    "RES Producer could not start. Check your recordings folder and graphics driver."
                ),
                w!("RES Producer"),
                MB_OK | MB_ICONERROR,
            );
        }
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let first = args.next().unwrap_or_default();
    // Retain the old host's argument layout. Ignore its former codec path.
    let editor = first == "--editor"
        && std::env::current_exe()?
            .file_stem()
            .is_some_and(|s| s == "recordbyme-studio");
    let file = if first == "--edit" {
        args.next().map(std::path::absolute).transpose()?
    } else if std::path::Path::new(&first).is_absolute() {
        Some(PathBuf::from(&first))
    } else {
        None
    };
    let editing = first == "--edit" || file.is_some();
    let quick = first == "--quick";
    let dir = if editor {
        PathBuf::from(args.nth(1).ok_or("Missing recordings folder")?)
    } else {
        library::recordings()?
    };
    if !dir.is_absolute() {
        return Err("Invalid recordings folder".into());
    }
    if editor && !cfg!(feature = "screenshots") {
        std::fs::create_dir_all(&dir)?;
    }
    let image =
        image::load_from_memory(include_bytes!("../assets/RES-Producer-128.png"))?.to_rgba8();
    let logo = ColorImage::from_rgba_unmultiplied([128, 128], &image);
    let min = if quick {
        quick::SIZE
    } else if editing {
        [960., 640.]
    } else {
        [900., 596.]
    };
    #[cfg(feature = "screenshots")]
    let prompt_sample = crate::prompter::sample_view();
    #[cfg(feature = "screenshots")]
    let min = if prompt_sample {
        crate::prompter::MIN
    } else {
        min
    };
    let size =
        if quick || cfg!(feature = "screenshots") && std::env::var_os("STUDIO_COMPACT").is_some() {
            min
        } else if editing {
            [1320., 830.]
        } else {
            [1160., 755.]
        };
    #[cfg(feature = "screenshots")]
    let size = if !quick && let Ok(dimensions) = std::env::var("STUDIO_SIZE") {
        let (w, h) = dimensions
            .split_once('x')
            .ok_or("STUDIO_SIZE is WIDTHxHEIGHT")?;
        [
            f32::from(w.parse::<u16>()?).clamp(min[0], 1920.),
            f32::from(h.parse::<u16>()?).clamp(min[1], 1080.),
        ]
    } else {
        size
    };
    let viewport = if quick {
        ViewportBuilder::default()
            .with_resizable(false)
            .with_decorations(false)
            .with_always_on_top()
    } else {
        ViewportBuilder::default()
    };
    let options = eframe::NativeOptions {
        centered: true,
        viewport: viewport
            .with_inner_size(size)
            .with_min_inner_size(min)
            .with_icon(IconData {
                width: 128,
                height: 128,
                rgba: image.into_raw(),
            }),
        ..Default::default()
    };
    eframe::run_native(
        if quick {
            "RES Producer Quick Record"
        } else if editing {
            "RES Producer"
        } else {
            "RES Producer Studio"
        },
        options,
        Box::new(move |cc| {
            #[cfg(feature = "screenshots")]
            if prompt_sample {
                return Ok(crate::prompter::sample(&cc.egui_ctx));
            }
            if quick {
                return Ok(Box::new(quick::Quick::new(&cc.egui_ctx, dir, logo)));
            }
            if editing {
                return Ok(Box::new(edit::Workspace::new(
                    &cc.egui_ctx,
                    dir,
                    logo,
                    file,
                )));
            }
            let studio = app::Studio::new(&cc.egui_ctx, dir, editor, logo);
            #[cfg(feature = "screenshots")]
            let studio = screenshots::prepare(studio);
            Ok(Box::new(studio))
        }),
    )?;
    Ok(())
}
