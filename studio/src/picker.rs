use std::{
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};
use windows::{
    Win32::UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::GetActiveWindow},
    core::{PCWSTR, PWSTR, w},
};

pub enum Media {
    Avatar,
    Background,
    Scene,
    Video,
    Audio,
    Project,
    Any,
    Image,
    Captions,
    Script,
    Font,
    Model,
}

pub fn choose(media: Media) -> Result<Option<PathBuf>, &'static str> {
    let (filter, title) = match media {
        Media::Avatar => (
            w!(
                "Avatar sheets and pictures\0*.rbm.png;*.png;*.jpg;*.jpeg\0Avatar v1 (*.rbm.png)\0*.rbm.png\0"
            ),
            w!("Choose an avatar sheet or picture"),
        ),
        Media::Background => (
            w!("Background pictures\0*.png;*.jpg;*.jpeg\0"),
            w!("Choose a background"),
        ),
        Media::Scene => (
            w!(
                "Scene videos and images\0*.mp4;*.m4v;*.mov;*.mkv;*.webm;*.png;*.jpg;*.jpeg\0Videos\0*.mp4;*.m4v;*.mov;*.mkv;*.webm\0Images\0*.png;*.jpg;*.jpeg\0"
            ),
            w!("Choose a scene video or image"),
        ),
        Media::Video => (
            w!("Video\0*.mp4;*.mov;*.m4v;*.webm;*.mkv;*.avi;*.gif;*.mts;*.ts;*.wmv\0"),
            w!("Choose video"),
        ),
        Media::Audio => (
            w!(
                "Audio and video\0*.wav;*.mp3;*.flac;*.m4a;*.aac;*.ogg;*.opus;*.wma;*.aiff;*.mp4;*.mov;*.webm;*.mkv;*.avi\0"
            ),
            w!("Add audio track"),
        ),
        Media::Project => (
            w!("RES Producer projects (*.resproj)\0*.resproj\0All files\0*.*\0"),
            w!("Open project"),
        ),
        Media::Any => (
            w!(
                "Projects and video\0*.resproj;*.mp4;*.mov;*.m4v;*.webm;*.mkv;*.avi;*.gif;*.mts;*.ts;*.wmv\0RES Producer projects (*.resproj)\0*.resproj\0Videos\0*.mp4;*.mov;*.m4v;*.webm;*.mkv;*.avi;*.gif;*.mts;*.ts;*.wmv\0All files\0*.*\0"
            ),
            w!("Open in RES Producer"),
        ),
        Media::Image => (
            w!("Images\0*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.gif\0"),
            w!("Select image"),
        ),
        Media::Script => (
            w!("Plain text (*.txt)\0*.txt\0"),
            w!("Open teleprompter script"),
        ),
        Media::Captions => (w!("Subtitles\0*.srt;*.vtt\0"), w!("Import captions")),
        Media::Font => (w!("Fonts\0*.ttf;*.otf;*.ttc\0"), w!("Select local font")),
        Media::Model => (w!("Whisper model\0*.bin\0"), w!("Choose a Whisper model")),
    };
    dialog(filter, title, PCWSTR::null(), None)
}

pub fn save(suggested: &Path) -> Result<Option<PathBuf>, &'static str> {
    let (filter, title, extension) = match suggested.extension().and_then(|s| s.to_str()) {
        Some(crate::edit::media::PROJECT_EXT) => (
            w!("RES Producer project (*.resproj)\0*.resproj\0"),
            w!("Save project"),
            w!("resproj"),
        ),
        Some("png") if crate::avatar_sheet::is_sheet(suggested) => (
            w!("RES Producer Avatar v1\0*.rbm.png\0"),
            w!("Save an avatar sheet"),
            w!("png"),
        ),
        Some("pdf") => (
            w!("PDF document\0*.pdf\0"),
            w!("Save creator guide"),
            w!("pdf"),
        ),
        Some("mp4") => (w!("MP4 video\0*.mp4\0"), w!("Export video"), w!("mp4")),
        Some("gif") => (
            w!("GIF animation\0*.gif\0"),
            w!("Export animation"),
            w!("gif"),
        ),
        Some("txt") => (
            w!("Plain text (*.txt)\0*.txt\0"),
            w!("Save teleprompter script"),
            w!("txt"),
        ),
        Some("srt") => (
            w!("SubRip subtitles\0*.srt\0"),
            w!("Save captions"),
            w!("srt"),
        ),
        Some("vtt") => (
            w!("WebVTT subtitles\0*.vtt\0"),
            w!("Save captions"),
            w!("vtt"),
        ),
        _ => return Err("Choose a supported output format."),
    };
    dialog(filter, title, extension, Some(suggested))
}

fn dialog(
    filter: PCWSTR,
    title: PCWSTR,
    extension: PCWSTR,
    suggested: Option<&Path>,
) -> Result<Option<PathBuf>, &'static str> {
    let mut path = vec![0_u16; 32768];
    if let Some(p) = suggested {
        let name: Vec<_> = p.as_os_str().encode_wide().collect();
        if name.len() >= path.len() {
            return Err("Choose a shorter file name.");
        }
        path[..name.len()].copy_from_slice(&name);
    }
    // SAFETY: the buffer, string literals and owner remain valid for the synchronous picker.
    let selected = unsafe {
        let mut dialog = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: GetActiveWindow(),
            lpstrFile: PWSTR(path.as_mut_ptr()),
            nMaxFile: path.len() as u32,
            lpstrFilter: filter,
            lpstrTitle: title,
            lpstrDefExt: extension,
            Flags: OFN_NOCHANGEDIR
                | OFN_PATHMUSTEXIST
                | OFN_DONTADDTORECENT
                | if suggested.is_some() {
                    OFN_OVERWRITEPROMPT
                } else {
                    OFN_FILEMUSTEXIST
                },
            ..Default::default()
        };
        if suggested.is_some() {
            GetSaveFileNameW(&mut dialog).as_bool()
        } else {
            GetOpenFileNameW(&mut dialog).as_bool()
        }
    };
    if !selected {
        // SAFETY: the common dialog records errors on this calling thread.
        if unsafe { CommDlgExtendedError() }.0 != 0 {
            return Err("Windows could not display the file dialog.");
        }
        return Ok(None);
    }
    let len = path
        .iter()
        .position(|c| *c == 0)
        .ok_or("Invalid file path.")?;
    let file = PathBuf::from(OsString::from_wide(&path[..len]));
    Ok(Some(file))
}
