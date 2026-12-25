# The Windows rewrite in Rust

RES Producer 2.x is a complete rewrite of the Windows application and installer in Rust. Studio adds simultaneous YouTube and Twitch streaming, custom scenes with sound, and face-tracked avatars. Quick Record keeps media tracks separate for the editor. The three windows share one editable language catalog.

The native build contains no Recordly application code, artwork or language files. The Git repository began as a fork of Recordly. Its history and [license notices](../LICENSE.md) remain. Reading previous project formats and finding existing recordings are deliberate compatibility features. The new [backgrounds and pointers](../studio/assets/ARTWORK.md) can change the appearance of older projects.

The 2.x Windows x64 application has a Cargo workspace at the repository root. `studio/src/main.rs` starts Studio, Quick Record or the video editor. Each window is another invocation of the same native program. There is no Node.js runtime, web server, preload bridge, web view or JavaScript bundle in the Windows package.

See the [build instructions](../studio/README.md), [recording and editing guide](using-record-by-me.md), [Studio guide](studio.md) and [Avatar v1 format](avatar-v1.md).

## What changed

| Workflow | Rust implementation under `studio/src` |
| --- | --- |
| App launch, native windows, dialogs, styling and translations | `main.rs`, `style.rs`, `style/`, `picker.rs`, `tray.rs` |
| Studio sources, previews, output controls and settings | `app.rs`, `surface.rs`, `panels.rs`, `dialogs.rs`, `preferences.rs` |
| Recorder toolbar, countdown, hotkeys, pausing and recovery | `quick/`, `wave.rs` |
| Display, window and camera capture, source outline, pointer metadata | `capture.rs`, `capture/camera.rs`, `capture/camera/`, `capture/outline.rs`, `quick/pointer.rs` |
| Microphone and system sound, echo and noise reduction, clip monitoring | `audio.rs`, `audio/cleanup.rs` |
| Camera placement, avatar design, tracking and scene rendering | `avatar.rs`, `avatar_dialog.rs`, `avatar_dialog/`, `avatar_sheet.rs`, `art.rs`, `art/`, `live_face.rs`, `live_face/`, `tracking.rs`, `scene.rs` |
| Starting soon and Be right back | `cards.rs`, `clip.rs`, `clip_dialog.rs` |
| Shared recording clock, encoding and MP4 output | `engine.rs`, `input.rs`, `encoder.rs`, `foundation/`, `stream.rs`, `stream/software.rs`, `mp4.rs`, `mp4/boxes.rs`, `recording.rs` |
| Media inspection and playback | `edit/probe.rs`, `edit/probe/iso.rs`, `edit/video.rs`, `edit/video/`, `edit/sound/` |
| YouTube and Twitch, independent output queues and credentials | `destination.rs`, `flv.rs`, `publish.rs` |
| File library, settings, thumbnails, projects and relinking | `library.rs`, `edit/settings.rs`, `edit/thumbnails.rs`, `edit/model.rs`, `edit/project.rs`, `edit/media.rs` |
| Editor window, inspector, shortcuts, undo and redo | `edit/workspace.rs`, `edit/layout.rs`, `edit/session.rs`, `edit/inspector.rs`, `edit/effects.rs`, `edit/popups.rs` |
| Cuts, joins, speed, timeline, playback, waveforms, voice-over and mixing | `edit/join.rs`, `edit/timeline.rs`, `edit/tracks.rs`, `edit/player.rs`, `edit/peaks.rs`, `edit/voice.rs`, `edit/mix.rs` |
| Backgrounds, camera, pointer, zoom, crop, text and drawing | `edit/render.rs`, `edit/scale.rs`, `edit/motion.rs`, `edit/paint.rs`, `edit/assets.rs`, `edit/gallery.rs`, `edit/cursor.rs`, `edit/letters.rs`, `edit/fonts.rs` |
| Local transcription, caption editing, SRT, WebVTT, MP4 and GIF | `edit/transcribe.rs`, `edit/speech/`, `edit/cues.rs`, `edit/subtitles.rs`, `edit/export.rs`, `edit/job.rs` |
| User-controlled update checks, installer downloads and notices | `updates/`, `http.rs` |
| Windows setup, removal, packaging, source archive and verification | `bundle.rs`, `bin/setup.rs`, `bin/install/`, `bin/package.rs`, `bin/runtime/`, `edit/verify.rs` |

The full development repository also retains the previous desktop client and platform helpers for compatibility work. The native source archive contains only the Rust workspace and its required data, documentation and notices. Both the full workspace and the archive can build the Windows installer without the previous client. The native preview targets Windows x64. The existing macOS and Linux clients are separate legacy builds.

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

Quick Record preserves a screen MP4, session metadata, and selected camera, audio and pointer companions. The MP4 audio track identifies the recorded sources even if its session file gets lost. When a separate audio file is missing, the editor falls back to the embedded mix. With all selected tracks present it uses just the separate tracks. Recovery writes a new take from an interrupted recording and leaves the original fragments alone. The native library does not automatically delete older recordings.

The editor accepts version 1 and 2 project JSON, including `.openscreen`, and saves version 2 `.recordly` files. Saving stores edits and references to media. Unknown top-level and editor settings are retained. A retimed split can carry an explicit `sourceStartMs`. Detached sound can carry a `recordingClipId`. Older versions may ignore newer fields. Use **Save As** to preserve the older project.

The timeline represents retained intervals. The editor maps original media time to editable positions and then to continuous output time. Gaps disappear in playback and export. Caption timestamps in project files use source time. SRT and WebVTT timestamps use the final output. Detached source audio follows its clip through cuts and speed changes. Independently moved sounds and narration keep their own timing.

Older recordings may include a `startDelayMs` field in a file such as `name.system.wav.json` or `name.mic.wav.json`. The editor uses a valid recorded delay once for playback, waveforms, export and detaching audio. Without timing data it preserves the older exporter's estimate for a microphone with a shortfall over 25 ms and up to 500 ms. It never estimates a system delay from the end of a track. Quick Record's native tracks already share a clock.

Editable cursors use the recorded click point. Older built-in pointer and wallpaper IDs resolve to the [new artwork](../studio/assets/ARTWORK.md). This changes the appearance of those projects without changing their saved references. A crop leaves the pointer at its chosen size relative to the video frame. Zoom scales it with the picture. Keep a custom pointer image with its project.

The editor reuses one Rust compositor for playback and export. It preserves older pipeline labels in project data and maps WebCodecs and Breeze to automatic native encoder selection with a software fallback. Preview and export use the selected output frame rate when sampling zoom blur. Automatic selection tries to encode a real keyframe at the requested size before advertising a GPU. A specific GPU choice requires a compatible driver. The renderer averages up to 61 weighted samples before clipping rounded edges. Camera motion is limited to the current clip. Fonts, anti-aliasing, blur and framing can look different from the previous renderer. Compare a short export before converting a large project.

## Files, accounts and updates

| Location | Contents |
| --- | --- |
| `%LOCALAPPDATA%\Programs\RES Producer` | New per-user installation, uninstaller, notices and resources. Upgrades keep the previous Record By Me Native directory. |
| `%USERPROFILE%\Videos\RES Producer` | Default for new accounts. A selected recordings folder takes priority. The previous Record By Me recordings folder is reused if it exists and the new default does not. |
| `%LOCALAPPDATA%\Record By Me\Native` | Personal lexicon, native preferences, recent items, optional speech model, fonts and update cache |
| `%LOCALAPPDATA%\Record By Me\Studio\layout.toml` | Studio layout, processing settings, encoding preferences and scene customizations |
| `%APPDATA%\Record By Me` | Older profile. Selected settings and recent items can be read from it. |
| Windows Credential Manager | Stream keys that you explicitly choose to remember |

Studio starts with capture sources and destinations off. Keys stay out of project files. **Go live** requires an explicit confirmation. A keyless connection check or local RTMP test cannot verify a real account, channel permissions, bitrate limits or audience delivery.

Update checks are manual by default. Optional background checks run when idle. The downloader uses the repository's published release metadata, requires the expected native filename and SHA-256 digest and never launches the downloaded program. The user runs setup after closing the app. No public release or signing step is part of the local build.

## Compatibility checks

The native tests include a synthetic project serialized by the 1.6 desktop editor. It uses relative paths and checks the camera layer, annotations, captions, audio levels and edits across a save and export. Use the [standard and opt-in tests](../studio/README.md) for code changes. Before a public release, try an isolated Windows install, upgrade and removal, then verify a real webcam and microphone on the intended hardware. Test a private or restricted broadcast only with a channel owner's permission. Check the recording, preview and export separately. Keep original projects and sidecars until you have checked their output.
