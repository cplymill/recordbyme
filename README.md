<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/res-producer-dark.svg">
    <img src="docs/media/res-producer-light.svg" width="370" alt="RES Producer — Record. Edit. Stream.">
  </picture>
</p>

<p align="center">
  <a href="https://cplymill.github.io/RES-Producer/">Product tour</a> ·
  <a href="docs/using-res-producer.md">User guide</a> ·
  <a href="docs/studio.md">Streaming guide</a> ·
  <a href="docs/avatar-v1.md">Make an avatar</a> ·
  <a href="docs/lexicon.md">Change the language</a> ·
  <a href="README.zh-CN.md" lang="zh-CN">简体中文</a>
</p>

# RES Producer for Windows

**Record, edit, and stream from one Windows app.** Capture a screen, cut a video, or go live on YouTube and Twitch together. Save a local MP4 while streaming, switch to a break video with sound, and place a webcam or animated avatar anywhere in the picture.

> **Why does GitHub say “commits behind”?** This repository began as a fork of Recordly. RES Producer is now an independent project with a Windows app and installer rewritten in Rust. GitHub counts changes on Recordly’s branch that aren’t in this one. To check for RES Producer updates, use [our releases](https://github.com/cplymill/RES-Producer/releases).

**[Download Preview 13 for Windows x64](https://github.com/cplymill/RES-Producer/releases/download/v2.0.0-preview.13/RESProducer-2.0.0-preview.13-windows-x64.exe)** · [Release notes and SHA-256](https://github.com/cplymill/RES-Producer/releases/tag/v2.0.0-preview.13) · [Preview 13 source ZIP](https://github.com/cplymill/RES-Producer/releases/download/v2.0.0-preview.13/RESProducer-2.0.0-preview.13-source.zip)

The unsigned 52.9 MB **RES Producer** installer includes Studio, Quick Record and Video Editor. If you use Preview 7 or earlier, run this installer once to restore automatic update checks.

[RES Producer user guide](docs/using-res-producer.md) · [Find your recordings](docs/using-res-producer.md#find-or-change-the-recordings-folder) · [Upgrade from an earlier version](docs/using-res-producer.md#install-or-upgrade-res-producer)

**In the [current source](studio/README.md#build)** · Preview 14 introduced `.resproj` projects. Preview 15 adds [custom stream endings](docs/studio.md#finish-a-stream). Check your installed version in **Settings → About and updates**.

[![RES Producer Studio showing a sunset with Orbit in the lower left, the audio mixer, five scenes and two streaming destinations](docs/media/native-studio.png)](docs/media/native-studio.png)

**New in Preview 13** · Open the [built-in teleprompter](docs/using-res-producer.md#read-from-the-built-in-teleprompter) with **Ctrl+P** in Studio or Quick Record. Rehearse with **Space** or turn on **Follow output** to scroll when you record or go live.

## Record a finished scene or keep the tracks separate

| Start in | Best for | What you get |
| --- | --- | --- |
| [Studio](docs/studio.md) | Live shows, demos and recording exactly what viewers see | One composed picture and a stereo mix. Record and stream independently. |
| [Quick Record](docs/using-res-producer.md#record-a-screen-or-window) | Adjusting narration, desktop sound or camera placement later | A screen MP4 and separate companion files to keep alongside it. |
| [Video Editor](docs/using-res-producer.md#edit-a-take) | Editing a take, an imported video or a saved project | Append videos on separate layers, move and trim clips, adjust speed and zoom, add captions or narration, and export an MP4 or GIF. |

[Append a video](docs/using-res-producer.md#add-another-video-at-the-end) · [Close a gap after a cut](docs/using-res-producer.md#move-a-trimmed-clip-to-the-start)

![The Quick Record toolbar with source, sound, microphone, webcam and timer controls](docs/media/native-quick.png)

[![Video Editor with a split recording, caption track, zoom and voice-over controls](docs/media/native-editor.png)](docs/media/native-editor.png)

## Set up a broadcast

- **Send one scene to two channels.** Choose [YouTube, Twitch or both](docs/studio.md#stream-to-youtube-or-twitch). Check the picture and audio locally before going live. Stream keys stay in the session unless you choose to save them in Windows Credential Manager.
- **Finish a stream in Preview 15.** Set up an [ending](docs/studio.md#finish-a-stream) with a message, picture or video. Press **F6** while live to confirm. Select **Record a local copy** when you go live to save an MP4.
- **Give each break its own look and sound.** Use **F5** for Starting soon and **F4** for Be right back. Set a title, image or [looping video](docs/studio.md#set-up-starting-soon-and-be-right-back) for each. The clip plays its own audio while the live microphone and desktop audio stay muted.
- **Choose what viewers see.** Drag and resize your webcam or avatar. Pick from 20 characters, import a picture or create a four-expression `.rbm.png`. **Illustrated** shows the artwork. **Live face** shows your actual eyes and mouth on the character.

| [Avatar library](docs/avatar-v1.md#try-one-in-a-minute) | [Starting soon with clip audio](docs/studio.md#set-up-starting-soon-and-be-right-back) |
| --- | --- |
| [![Gallery of 20 illustrated characters including Orbit and Miso](docs/media/native-avatars.png)](docs/media/native-avatars.png) | [![Studio playing an opening clip with the desktop and microphone muted](docs/media/windows-clip-audio.png)](docs/media/windows-clip-audio.png) |

[Make a custom avatar](docs/avatar-v1.md) · [Illustrated PDF](docs/RES-Producer-Avatar-Guide.pdf) · [Miso sample file](docs/media/Miso.rbm.png) · [Place the eyes and mouth](docs/media/native-avatar-position.png)

## What the Rust rewrite changes

Studio encodes the picture and audio once, then sends the same output to a local MP4, YouTube and Twitch through separate queues. The video clock runs on its own thread, so moving a window or minimizing Studio keeps the recording on schedule.

The native app uses Windows media services and can use a compatible hardware encoder. The [Preview 13 Windows installer](https://github.com/cplymill/RES-Producer/releases/tag/v2.0.0-preview.13) is 52.9 MB, about 71% smaller than the [184.5 MB desktop installer for 1.6.0](https://github.com/cplymill/RES-Producer/releases/tag/v1.6.0). The smaller download reflects both the Rust rewrite and changes to the bundled tools. See [how the media engine works](docs/rust-migration.md#runtime-boundaries).

- **Language.** Choose from ten built-in languages or use **Settings → Language → Edit lexicon** to [rename a control or add a language](docs/lexicon.md).
- **Project files in Preview 14 and later.** Save edits as `.resproj` files. For earlier projects, use **Open → All files**, then save a new copy. Keep your media with it.
- **Local processing.** The app handles editing and captions on this PC. You can generate captions offline after you download the optional speech model.

## Build on Windows

Install stable Rust for Windows x64 MSVC, Visual Studio Build Tools with the C++ toolchain and the Windows SDK. From the native workspace root, run

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo test --release --locked --offline
cargo run --release --locked --offline --bin package -- windows
```

The installer appears in `release/native-<version>/`. [Build and test](studio/README.md) · [Rust source map and compatibility](docs/rust-migration.md) · [Contribute](CONTRIBUTING.md)

## Project history and license

Changes through December 26, 2026 include the Rust rewrite, dual streaming, custom scenes, avatars and an editable lexicon. I use OpenAI Codex and other AI tools for development, debugging and testing. [AGPL-3.0-only and historical notices](LICENSE.md)
