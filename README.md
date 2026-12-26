<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/res-producer-dark.svg">
    <img src="docs/media/res-producer-light.svg" width="370" alt="RES Producer — Record. Edit. Stream.">
  </picture>
</p>

<p align="center">
  <a href="https://cplymill.github.io/RES-Producer/">Product tour</a> ·
  <a href="docs/using-record-by-me.md">First recording</a> ·
  <a href="docs/studio.md">Streaming guide</a> ·
  <a href="docs/avatar-v1.md">Make an avatar</a> ·
  <a href="docs/lexicon.md">Change the language</a> ·
  <a href="README.zh-CN.md" lang="zh-CN">简体中文</a>
</p>

# RES Producer for Windows

**A complete Rust rewrite of the Windows app and installer.** Record a screen, edit your take, or stream to YouTube and Twitch at the same time. You can keep a local MP4 while live, switch to a break clip with its own sound, and put a webcam or animated avatar anywhere in the picture.

**[Download Preview 13 for Windows x64](https://github.com/cplymill/RES-Producer/releases/download/v2.0.0-preview.13/RESProducer-2.0.0-preview.13-windows-x64.exe)** · [Release notes and SHA-256](https://github.com/cplymill/RES-Producer/releases/tag/v2.0.0-preview.13) · [Rust source ZIP](https://github.com/cplymill/RES-Producer/releases/download/v2.0.0-preview.13/RESProducer-2.0.0-preview.13-source.zip)

> The 52.9 MB installer is unsigned and includes all three tools. **Using Preview 7 or earlier?** Run the Preview 13 installer once to reconnect update checks to the renamed repository. For the previous desktop app, see [Record By Me 1.x releases](https://github.com/cplymill/RES-Producer/releases/tag/v1.6.0) and the [1.x user guide](https://github.com/cplymill/RES-Producer/blob/81a96258def6ffb3d8fb5edc42bec0f9a783ee8e/docs/using-record-by-me.md).

[![RES Producer Studio showing a sunset with Orbit in the lower left, the audio mixer, five scenes and two streaming destinations](docs/media/native-studio.png)](docs/media/native-studio.png)

**New in Preview 13** · Open the [built-in teleprompter](docs/using-record-by-me.md#read-from-the-built-in-teleprompter) with **Ctrl+P** in Studio or Quick Record. Rehearse with **Space** or turn on **Follow output** to scroll when you record or go live.

## Record a finished scene or keep the tracks separate

| Start in | Best for | What you get |
| --- | --- | --- |
| [Studio](docs/studio.md) | Live shows, demos and recording exactly what viewers see | One composed picture and a stereo mix. Record and stream independently. |
| [Quick Record](docs/using-record-by-me.md#record-a-screen-or-window) | Adjusting narration, desktop sound or camera placement later | A screen MP4 and separate companion files to keep alongside it. |
| [Video Editor](docs/using-record-by-me.md#edit-a-take) | Editing a take, an imported video or a saved project | Append videos on separate layers, move and trim clips, adjust speed and zoom, add captions or narration, and export an MP4 or GIF. |

[Append a video](docs/using-record-by-me.md#add-another-video-at-the-end) · [Close a gap after a cut](docs/using-record-by-me.md#move-a-trimmed-clip-to-the-start) · [Find your recordings](docs/using-record-by-me.md#find-or-change-the-recordings-folder)

![The Quick Record toolbar with source, sound, microphone, webcam and timer controls](docs/media/native-quick.png)

[![Video Editor with a split recording, caption track, zoom and voice-over controls](docs/media/native-editor.png)](docs/media/native-editor.png)

## Set up a broadcast

- **Send one scene to two channels.** Choose [YouTube, Twitch or both](docs/studio.md#stream-to-youtube-or-twitch). Check the picture and audio locally before going live. Stream keys stay in the session unless you choose to save them in Windows Credential Manager.
- **Give each break its own look and sound.** Use **F5** for Starting soon and **F4** for Be right back. Set a title, image or [looping video](docs/studio.md#set-up-starting-soon-and-be-right-back) for each. The clip plays its own audio while the live microphone and desktop audio stay muted.
- **Choose what viewers see.** Drag and resize your webcam or avatar. Pick from 20 characters, import a picture or create a four-expression `.rbm.png`. **Illustrated** shows the artwork. **Live face** shows your actual eyes and mouth on the character.

| [Avatar library](docs/avatar-v1.md#try-one-in-a-minute) | [Starting soon with clip audio](docs/studio.md#set-up-starting-soon-and-be-right-back) |
| --- | --- |
| [![Gallery of 20 illustrated characters including Orbit and Miso](docs/media/native-avatars.png)](docs/media/native-avatars.png) | [![Studio playing an opening clip with the desktop and microphone muted](docs/media/windows-clip-audio.png)](docs/media/windows-clip-audio.png) |

[Make a custom avatar](docs/avatar-v1.md) · [Illustrated PDF](docs/RES-Producer-Avatar-Guide.pdf) · [Miso sample file](docs/media/Miso.rbm.png) · [Place the eyes and mouth](docs/media/native-avatar-position.png)

## What changed in the rewrite

The Windows app and installer contain **no Recordly application code, artwork or language files**. The native build uses its own Rust interface, recording and editing engines, streaming tools, pointer designs, 39 backgrounds and language catalog. It uses Windows media services and compatible hardware encoders. No separate FFmpeg, FFprobe or Whisper executable is installed.

- **Language.** Choose from ten built-in languages or use **Settings → Language → Edit lexicon** to [rename a control or add a language](docs/lexicon.md).
- **Older projects.** Open `.recordly` and `.openscreen` projects and press **Ctrl+Shift+S** to save a copy. Older built-in pointers and backgrounds now use new designs. Keep your original media and companion files.
- **Installation.** One Windows x64 installer adds Studio, Quick Record and Video Editor. It upgrades earlier native previews. The older desktop app can stay installed.

## Build on Windows

Install stable Rust for Windows x64 MSVC, Visual Studio Build Tools with the C++ toolchain and the Windows SDK. From the native workspace root, run

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo test --release --locked --offline
cargo run --release --locked --offline --bin package -- windows
```

The installer appears in `release/native-<version>/`. [Build and test](studio/README.md) · [Rust source map and compatibility](docs/rust-migration.md) · [Contribute](CONTRIBUTING.md)

## Project history and license

This repository began as a fork of [Recordly](https://github.com/webadderallorg/Recordly/tree/v1.4.0) © 2026 webadderall and contributors, based on OpenScreen © 2025 Siddharth Vaddem. The earlier desktop code remains here for compatibility work. It is excluded from the native Windows application and standalone Rust source archive.

RES Producer was previously called Record By Me. Changes through December 25, 2026 include the Rust rewrite, dual streaming, custom scenes, avatars and an editable lexicon. I use OpenAI Codex and other AI tools for development, debugging and testing. [AGPL-3.0-only and original OpenScreen MIT notice](LICENSE.md)
