# The Windows rewrite in Rust

RES Producer 2.x is a complete rewrite of the Windows application and installer in Rust. Studio adds simultaneous YouTube and Twitch streaming, custom scenes with sound, and face-tracked avatars. Quick Record keeps media tracks separate for the editor. The three windows share one editable language catalog.

The Windows application, installer and packaging tools are written in Rust. Older projects can be imported without installing a previous client. Built-in [backgrounds and pointers](../studio/assets/ARTWORK.md) may look different in an imported project. See [license notices](../LICENSE.md) for the project history.

The 2.x Windows x64 application has a Cargo workspace at the repository root. `studio/src/main.rs` starts Studio, Quick Record or the video editor. Each window is another invocation of the same native program. There is no Node.js runtime, web server, preload bridge, web view or JavaScript bundle in the Windows package.

See the [build instructions](../studio/README.md), [RES Producer user guide](using-res-producer.md), [Studio guide](studio.md) and [Avatar v1 format](avatar-v1.md).

## What changed

| Workflow | Rust implementation under `studio/src` |
| --- | --- |
| App launch, native windows, dialogs, styling and translations | `main.rs`, `style.rs`, `style/`, `picker.rs`, `tray.rs` |
| Studio sources, previews, output controls and settings | `app.rs`, `surface.rs`, `panels.rs`, `dialogs.rs`, `preferences.rs` |
| Recorder toolbar, countdown, hotkeys, pausing and recovery | `quick/`, `wave.rs` |
| Display, window and camera capture, source outline, pointer metadata | `capture.rs`, `capture/camera.rs`, `capture/camera/`, `capture/outline.rs`, `quick/pointer.rs` |
| Microphone and system sound, echo and noise reduction, clip monitoring | `audio.rs`, `audio/cleanup.rs` |
| Camera placement, avatar design, tracking and scene rendering | `avatar.rs`, `avatar_dialog.rs`, `avatar_dialog/`, `avatar_sheet.rs`, `art.rs`, `art/`, `live_face.rs`, `live_face/`, `tracking.rs`, `scene.rs` |
| Starting soon, Be right back and Ending | `cards.rs`, `clip.rs`, `clip_dialog.rs` |
| Stream countdown, cancellation and local recording choice | `engine/ending.rs`, `engine.rs`, `flv.rs`, `publish.rs` |
| Shared recording clock, encoding and MP4 output | `engine.rs`, `input.rs`, `encoder.rs`, `foundation/`, `stream.rs`, `stream/software.rs`, `mp4.rs`, `mp4/boxes.rs`, `recording.rs` |
| Media inspection and playback | `edit/probe.rs`, `edit/probe/iso.rs`, `edit/video.rs`, `edit/video/`, `edit/sound/` |
| YouTube and Twitch, independent output queues and credentials | `destination.rs`, `flv.rs`, `publish.rs` |
| File library, settings, thumbnails, projects and relinking | `library.rs`, `edit/settings.rs`, `edit/thumbnails.rs`, `edit/model.rs`, `edit/project.rs`, `edit/media.rs` |
| Editor window, inspector, shortcuts, undo and redo | `edit/workspace.rs`, `edit/layout.rs`, `edit/session.rs`, `edit/inspector.rs`, `edit/effects.rs`, `edit/popups.rs` |
| Cuts, joins, speed, timeline, playback, waveforms, voice-over and mixing | `edit/join.rs`, `edit/layers.rs`, `edit/timeline.rs`, `edit/tracks.rs`, `edit/player.rs`, `edit/peaks.rs`, `edit/voice.rs`, `edit/mix.rs` |
| Backgrounds, camera, pointer, zoom, crop, text and drawing | `edit/render.rs`, `edit/scale.rs`, `edit/motion.rs`, `edit/paint.rs`, `edit/assets.rs`, `edit/gallery.rs`, `edit/cursor.rs`, `edit/letters.rs`, `edit/fonts.rs` |
| Local transcription, caption editing, SRT, WebVTT, MP4 and GIF | `edit/transcribe.rs`, `edit/speech/`, `edit/cues.rs`, `edit/subtitles.rs`, `edit/export.rs`, `edit/job.rs` |
| User-controlled update checks, installer downloads and notices | `updates/`, `http.rs` |
| Windows setup, removal, packaging, source archive and verification | `bundle.rs`, `bin/setup.rs`, `bin/install/`, `bin/package.rs`, `bin/runtime/`, `edit/verify.rs` |

The repository and the standalone source archive both build the Windows x64 application and installer from the Rust workspace. The separate desktop client and its platform helpers have been retired.

## Runtime boundaries

- **Windows** supplies capture, WASAPI, system fonts, native file pickers, the notification area, machine learning, TLS and Credential Manager. Windows Graphics Capture can limit what is visible for protected or minimized windows. The editor uses pointer metadata only when cursor-free capture is available.
- **Rust** drives the interface, recording and streaming logic, native frame composition, timing, playback, editing, audio decisions, packaging and installation. The project uses third-party crates including egui, CPAL, Sonora, tiny-skia and RML RTMP.
- **Codecs** run in the app. Windows Media Foundation provides access to H.264 hardware encoders, low-latency software recording and AAC audio. Software MP4 exports use the Rust H.264 encoder. It also handles recording sizes the Windows software encoder declines. The file reader can use [Direct3D video decoding](https://learn.microsoft.com/en-us/windows/win32/medfound/mf-source-reader-d3d-manager) and fall back to system-memory decoding. Rust decoders handle additional formats and profiles, including ProRes, high-bit-depth H.264, lossless FFV1, multichannel Opus, AC-3 and E-AC-3. Device capture uses Media Foundation with DirectShow support for older cameras.
- **Speech recognition** uses Candle on the CPU, with Rust code for reading GGML weights, feature extraction, token decoding and word alignment. Model downloads remain optional.
- **Data** includes the offline YuNet face detector, original backgrounds, UI strings and icons. The app draws vector pointers and embeds the native ten-language catalog. A per-user [lexicon](lexicon.md) can override individual interface labels or add languages. The optional speech model and downloaded fonts are stored locally outside the installer.

The native package no longer installs FFmpeg, FFprobe, whisper-cli or their runtime DLLs. The Windows build links the MSVC runtime into the app and installer. [Rust’s runtime linkage reference](https://doc.rust-lang.org/reference/linkage.html#static-and-dynamic-c-runtimes) explains the `crt-static` setting in `.cargo/config.toml`. Setup recognises the native preview 1 inventory for upgrades only. It checks file hashes before retiring the old helpers and preserves unrelated files.

## Recording and editing

Studio sends the same composited output to independent recording and streaming queues. The video clock runs on a worker. Each new output waits for codec headers and a keyframe. Changing scenes keeps that clock running. Each 30 Hz scene-video frame has 1,600 stereo samples at 48 kHz. At 60 fps, the clock consumes two 800-sample blocks per scene frame. The program uses only clip audio during custom start and break scenes. Automatic source loss switches to the silent safety scene.

Custom videos and the editor use the same local video decoder and stereo audio reader. A bounded queue pairs each picture with its block of sound. If audio ends early, the rest of the pass is silent. If audio runs long, the last picture ends the pass. The next pass starts from the beginning of both tracks.

Quick Record preserves a screen MP4, a companion named `name.res-session.json`, and selected camera, audio and pointer companions. The MP4 audio track identifies the recorded sources even if its session file gets lost. When a separate audio file is missing, the editor falls back to the embedded mix. With all selected tracks present it uses just the separate tracks. Recovery writes a new take from an interrupted recording and leaves the original fragments alone. The native library does not automatically delete older recordings.

Preview 14 saves editable projects with the .resproj extension. Use **Open → All files** or drag an older file into the editor. The importer checks the document structure for versions 1 and 2 and for version 3 with layers. Saving an imported project prompts for a new .resproj file. One video source uses version 2. Adding a video layer switches the saved project to version 3 so older native previews cannot silently export only the first video. Removing all added video layers returns the next save to version 2. Saving stores edits and references to media. Unknown top-level and editor settings are retained. A retimed split can carry an explicit `sourceStartMs`. Detached sound can carry a `recordingClipId`. Older versions may ignore newer fields. Use **Save As** to preserve the older project.

Version 3 requires a nonempty `videoLayers` list. Each added clip references a local file, its own source offset, speed, row, placement and audio settings. Split pieces stay on one row. A drag changes timeline placement while retaining the original source offset. Detached source audio linked to a clip follows its cuts, moves and speed changes. Independently moved sounds and narration keep their own timing.

Playback and export use the union of video intervals. Empty gaps disappear and overlaps count once. Video layers composite in row order above the main recording and below annotations and captions. Each added video contributes its first embedded soundtrack unless muted. Single-source projects store captions in source time. Projects with video layers store captions in timeline time. SRT and WebVTT use output time. Open layered projects in Preview 11 or later.

Older recordings may include a `startDelayMs` field in a file such as `name.system.wav.json` or `name.mic.wav.json`. The editor uses a valid recorded delay once for playback, waveforms, export and detaching audio. Without timing data it preserves the older exporter's estimate for a microphone with a shortfall over 25 ms and up to 500 ms. It never estimates a system delay from the end of a track. Quick Record's native tracks already share a clock.

Editable cursors use the recorded click point. Older built-in pointer and wallpaper IDs resolve to the [new artwork](../studio/assets/ARTWORK.md). This changes the appearance of those projects without changing their saved references. A crop leaves the pointer at its chosen size relative to the video frame. Zoom scales it with the picture. Keep a custom pointer image with its project.

The editor reuses one Rust compositor for playback and export. It preserves older pipeline labels in project data and maps WebCodecs and Breeze to automatic native encoder selection with a software fallback. Preview and export use the selected output frame rate when sampling zoom blur. Automatic selection tries to encode a real keyframe at the requested size before advertising a GPU. A specific GPU choice requires a compatible driver. The renderer averages up to 61 weighted samples before clipping rounded edges. Camera motion is limited to the current clip. Fonts, anti-aliasing, blur and framing can look different from the previous renderer. Compare a short export before converting a large project.

## Files, accounts and updates

| Location | Contents |
| --- | --- |
| `%LOCALAPPDATA%\Programs\RES Producer` | Starting with Preview 10, both fresh installs and upgrades use this per-user folder. Setup refreshes the Windows app entry and managed shortcuts before removing verified application files from `Programs\Record By Me Native`. |
| Windows Videos folder → `RES Producer` | Default for new recordings and upgrades. A valid saved local folder takes priority. The app follows the Windows Videos location on a local drive, normally `%USERPROFILE%\Videos`. |
| `%USERPROFILE%\Videos\Record By Me` | Earlier recordings stay in place so project references keep working. With the new default selected, the library also looks here for existing media, projects and recoverable takes. |
| `%LOCALAPPDATA%\Record By Me\Native` | Personal lexicon, native preferences, recent items, optional speech model, fonts and update cache |
| `%LOCALAPPDATA%\Record By Me\Studio\layout.toml` | Studio layout, processing settings, encoding preferences and scene customizations |
| `%APPDATA%\Record By Me` | Earlier local recording paths, shortcut bindings and recent items. RES Producer manages its own appearance, editor preferences, backgrounds, narration and update preferences. |
| Windows Credential Manager | Stream keys that you explicitly choose to remember |

Studio starts with capture sources and destinations off. Keys stay out of project files. **Go live** requires an explicit confirmation. A keyless connection check or local RTMP test cannot verify a real account, channel permissions, bitrate limits or audience delivery.

Starting with Preview 9, RES Producer checks GitHub for updates and text announcements by default when idle. A preview build includes prereleases, and a stable build looks for stable releases. Saved choices take precedence. Turn either option off in **Settings → About and updates**.

The first automatic check waits at least 15 seconds after launch. A successful check starts a six-hour interval shared by Studio, Quick Record and Video Editor. Active recording, streaming, playback and export defer checks and notifications. The toolbar notice opens the release details. Only **Download installer** starts a download. The app checks the exact release URL, filename, size and SHA-256 digest. Close the app and run the verified installer yourself. A local build does not sign or publish a release.

## Compatibility checks

The native tests include a synthetic version 1.6 project. It uses relative paths and checks the camera layer, annotations, captions, audio levels and edits across a save and export. Use the [standard and opt-in tests](../studio/README.md) for code changes. Before a public release, try an isolated Windows install, upgrade and removal, then verify a real webcam and microphone on the intended hardware. Test a private or restricted broadcast only with a channel owner's permission. Check the recording, preview and export separately. Keep original projects and sidecars until you have checked their output.
