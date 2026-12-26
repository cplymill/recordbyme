# RES Producer for Windows x64

**Record. Edit. Stream.** RES Producer is a complete Rust rewrite of the Windows application and installer. Preview 15 adds [custom stream endings](../docs/studio.md#finish-a-stream) and an option to record a local copy when you go live. Projects use the .resproj format introduced in Preview 14. See [the rewrite and compatibility notes](../docs/rust-migration.md) for the runtime dependencies and [the license](../LICENSE.md) for historical notices.

The Cargo workspace builds **recordbyme.exe**, the **setup** program and the **package** build tool. Studio, Quick Record, the project library and the video editor run in the same executable. The installer contains the application, assets, licenses and an uninstaller.

[RES Producer user guide](../docs/using-res-producer.md) · [Teleprompter](../docs/using-res-producer.md#read-from-the-built-in-teleprompter) · [Studio](../docs/studio.md) · [Avatar v1](../docs/avatar-v1.md) · [Edit the lexicon](../docs/lexicon.md) · [Artwork](assets/ARTWORK.md) · [Source map and compatibility](../docs/rust-migration.md)

## Build

Use a Windows x64 computer with stable Rust for the MSVC target. Install the Windows SDK and Visual Studio Build Tools with the x64 MSVC toolchain. The Rust build uses the Windows resource compiler, linker and system `tar.exe`. Keep `.cargo/config.toml` with the workspace so the app and setup link the MSVC runtime statically. These commands work in the repository and in the native source archive.

Run these commands at the workspace root, beside `Cargo.lock`. Cargo supplies the current checkout path even when you reuse a build folder. If you run `package.exe` directly, start in the intended workspace root or its `studio` directory.

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo fmt --all --check
cargo clippy --release --locked --offline --all-targets --all-features -- -D warnings
cargo test --release --locked --offline
cargo run --release --locked --offline --bin package -- windows
```

The last command writes `release/native-<version>/RESProducer-<version>-windows-x64.exe`. Run that one file to install. Setup shows the per-user application folder and a separate [recordings folder](../docs/using-res-producer.md#find-or-change-the-recordings-folder). Preview 10 upgrades earlier native installations to `%LOCALAPPDATA%\Programs\RES Producer` and refreshes Start menu and existing desktop shortcuts. The checkbox adds a desktop shortcut if one is missing.

The first build needs an internet connection or a populated Cargo cache. After `cargo fetch`, the Windows build, standard tests and package verification work offline. The project uses Windows Media Foundation. If you have a Windows N edition, see [Microsoft’s Media Feature Pack instructions](https://support.microsoft.com/en-us/windows/experience/platform-variants/media-feature-pack-for-windows-n).

**Development.** Use the debug profile to load assets from the checkout. A standalone release executable expects its installed neighbors.

```powershell
cargo run --locked --bin recordbyme -- --studio
cargo run --locked --bin recordbyme -- --quick
cargo run --locked --bin recordbyme -- --edit
cargo run --locked --bin recordbyme -- --edit "C:\Videos\Demo.resproj"
```

**Source distribution.** To make a separate, buildable developer archive, run `cargo run --release --locked --offline --bin package -- source`. It writes `release/native-source/RESProducer-<version>-source.zip`. It includes Rust code, locked dependency versions, UI text, media assets, notices and documentation. It excludes downloaded programs, tooling caches and local state.

## Verify a package

Packaging runs the new installer's `--verify` mode before replacing an existing build. In a temporary directory it creates an installation under the previous name, upgrades it to `RES Producer`, checks shortcut retargeting and removal, then repeats the upgrade at the new location and checks cleanup. The installed app encodes and opens a temporary video, checks the speech engine, loads a background, renders the included cursor styles, saves and reloads a project and produces sample MP4, caption and GIF exports. The check leaves the real installation, Start menu, desktop, registry and capture devices alone. It does not exercise uninstaller self-deletion.

To repeat this on a local installer, set `$installer` to its full path, then run the following.

```powershell
& $installer --verify | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Installer check failed with exit code $LASTEXITCODE" }
Get-FileHash -LiteralPath $installer -Algorithm SHA256
Get-AuthenticodeSignature -LiteralPath $installer | Select-Object Status
```

The local build is unsigned. The package's file hashes detect corruption. They do not establish publisher identity.

## Test coverage

The default release suite uses temporary media, egui input events, Windows ML, two local RTMP receivers and locally generated test certificates. It checks recording and streaming together, audio routing, timeline drags, layered video imports, frame and audio timing across cuts, voice-over, export, project compatibility, interrupted recording recovery, credential-free UI behavior and setup routines. The source archive includes small compatibility samples in `studio/tests/data/`. The tests use no external media commands.

Run an individual opt-in test with `cargo test --release --locked --offline --bin recordbyme TEST_NAME -- --ignored --nocapture`. Read its requirements before running it.

| Test | What it uses |
| --- | --- |
| `captures_its_own_window_and_stops_on_close` | A blank test window on an interactive Windows desktop |
| `blank_window_through_quick_record_pause_project_edit_and_export` | A blank test window on an interactive desktop, temporary screen-only capture, pause, resume, project round trip, MP4, captions and GIF |
| `preview_outline_is_temporary_excluded_and_nonactivating` | Temporary off-screen windows and Windows capture exclusion |
| `icon_on_a_hidden_test_window_follows_state_and_is_removed` | A temporary Windows notification icon on a hidden test window |
| `lists_installed_camera_inputs_without_recording` | Media Foundation and DirectShow enumeration with software-camera filtering. No frames are captured. |
| `windows_monitor_accepts_silent_stereo_without_capture` | The default playback device and digital silence |
| `follows_a_face_across_frames` | Set `STUDIO_TEST_FACE` to a local copy of the [scikit-image astronaut sample](https://scikit-image.org/docs/stable/api/skimage.data.html#skimage.data.astronaut). |
| `local_full_size_rehearsal` | Set `STUDIO_SAMPLE_DIR` to a writable scratch directory for synthetic 720p30 and 1080p60 MP4s. |
| `export_custom_avatar_preview` | Point `STUDIO_SAMPLE_AVATAR` at a local avatar and `STUDIO_SAMPLE_DIR` at an empty folder. Generates a transparent APNG and a silent MP4 with a synthetic scene. Treat these previews as copies of the original artwork. |
| `export_live_face_comparison` | Set `STUDIO_SAMPLE_DIR` to an empty folder. Compare the built-ins and template versions with simulated eyes and lips. |
| `distinct_faces_block_live_samples` | Set `STUDIO_TEST_FACE` as for the tracking test. Verifies single and multiple face detections on a local still. |
| `live_face_pipeline_reacts_to_an_input_and_a_stalled_camera` | Set `STUDIO_TEST_PORTRAIT` to a consenting adult's clear, front-facing photo. Tests tracking with a synthetic feed, then stops the feed. The test keeps the image in memory. |
| `export_avatar_reel` | Set `STUDIO_SAMPLE_DIR` to an existing empty folder for the silent gallery demo. The test simulates face movement and speech for all 20 avatars, then decodes every frame of the resulting 1080p MP4. |
| `export_sample_scenes` | An empty `STUDIO_SAMPLE_DIR` for two silent scene videos |
| `full_size_clip_rehearsal` | The preceding scene videos in the same directory. Records scene changes and an avatar at 1080p60. |
| `layered_full_hd_project_exports_with_audio_and_subtitles` | Temporary 1080p60 project, cut and move, appended video with audio, camera overlay, zoom, arrow, captions, automatic and CPU MP4 exports with full decode |
| `public_ingest_handshakes_without_keys_or_media` | TLS and RTMP handshakes with both services. Stops before publication, authentication or media transfer. |
| `hardware_dual_stream_and_recording` | An H.264 GPU encoder, two encrypted loopback receivers and a simultaneous 1080p60 MP4. Checks matching packets, keyframes, clip sound and mute. |
| `downloaded_model_loads_in_rust` | Downloads and verifies the Small model in temporary storage, then runs local transcription on silence. |
| `local_speech_recognition`, `edited_voice_over_reaches_timed_subtitles`, `speech_window_boundaries` and `multiple_utterances_across_windows` | Set `RBM_SPEECH_FIXTURES` to a folder containing the public speech test file `jfk.wav` and `ggml-small.bin`. Override the model filename with `RBM_TEST_MODEL`. |
| `import_matrix`, `audio_matrix` and `video_matrix` | Set `RBM_FORMAT_FIXTURES` to the 1.5-second compatibility set. The video check can compare with independent 24 fps RGBA frames under `RBM_REFERENCE_FRAMES`. Use the presentation timeline, including any delay before the first picture. |
| `marker_matrix` and `video_seek_matrix` | Set `RBM_AUDIO_MARKERS` to seven-second timing fixtures and their stereo 48 kHz signed 16-bit PCM references. Include videos as well as audio files. Each file needs a matching `<filename>.pcm` aligned to the presentation timeline. |
| `google_font_can_be_loaded_offline_after_import` | A font download into a temporary cache, followed by offline loading |

For the library tests, use `--lib` in place of `--bin recordbyme`. Run hardware tests separately with `--test-threads=1` to avoid competing encoder sessions.

| Library check | What it covers |
| --- | --- |
| `installed_encoders`, `hardware_h264` and `encoder_sizes` | Installed transforms, 1080p60 keyframes and driver limits at different frame sizes. The size report lists modes the driver rejected. |
| `hardware_decode` | Direct3D surfaces and decoded pictures. Point `RBM_FORMAT_FIXTURES` at the 36-frame compatibility clips, including `mpeg.mp4` with H.264. |
| `compressed_codecs` and `windows_codecs` | Diagnostic reports on the compressed tracks and installed decoders for those same files |
| `hardware_fast_start_and_live_recordings` and `software_color_and_motion` | Hardware MP4 recordings, CPU export presets and a moving color check. Set `RBM_MP4_OUT` to an empty directory to retain the test files. |

The optional `screenshots` feature supplies synthetic preview states and disables access to stored keys. Set `EFRAME_SCREENSHOT_TO` to a PNG path for a self-closing UI check. Use `STUDIO_VIEW=avatar` or `creator` for the avatar gallery or the four-expression editor. Use `live-face`, `features`, `fit-live`, `fit-portrait`, `background` and `backdrop` for the camera-free avatar demo, positioning and background screens. Set `STUDIO_COMPACT=1` for the minimum window or `STUDIO_SIZE=1160x755` for a specific Studio size. The production packager rejects binaries with this feature.

The [English creator guide](../docs/RES-Producer-Avatar-Guide.pdf) is included in Studio. Keep its Miso attachment synchronized with the example when changing the format. The built-in avatars are drawn in Rust from `src/art/`. The export and import tests round-trip the full library. To regenerate the [Miso sample](../docs/media/Miso.rbm.png) in the workspace scratch directory, run `cargo test --release --locked --offline --bin recordbyme -- avatar_sheet::tests::export_documentation_avatar --ignored`.

## Runtime boundaries

The application, UI, recording decisions, media clock, timeline, composition, audio routing, streaming control, update checks and installer logic are Rust. Windows supplies graphics capture, audio and device access, credential storage, system fonts, file dialogs and machine learning. Rust reads media metadata, writes MP4 and FLV, processes audio and handles speech recognition with local Whisper weights. The app uses Media Foundation for hardware encoding, low-latency software recording, AAC encoding and media decoding. CPU video exports use OxideAV’s Rust H.264 encoder. It can also record crops below the minimum size of the Windows software encoder. Additional Rust decoders cover formats outside the installed Windows codecs. Driver and media extension availability can affect individual files. See [native media and project compatibility](../docs/rust-migration.md).

`assets/yunet.onnx` is the [OpenCV Zoo YuNet model](https://github.com/opencv/opencv_zoo/tree/eb9f4f2d4b79b58e5513b5d25d5f0243a8357bf4/models/face_detection_yunet). Its SHA-256 is `ebafce4e3c118d6554634be5c27ab333b4c047a9a8c3faf1d7cf93101c22f0f0`. The application embeds it for offline face tracking. Keep the [YuNet license](assets/YuNet-LICENSE.txt), [project license](../LICENSE.md) and third-party notices with distributions.
