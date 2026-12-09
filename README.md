<p align="center"><img src="public/app-icons/recordbyme-128.png" width="96" alt="Record By Me logo" /></p>

# Record By Me

Record your screen on Windows, add a voice-over, and edit system audio and microphone tracks independently. The installer includes the recorder and editor.

**[Download for Windows x64](https://github.com/cplymill/recordbyme/releases/latest)** · [Make your first recording](docs/using-record-by-me.md)

[English](README.md) · [简体中文](README.zh-CN.md)

![Record By Me on Windows with a sample clip, the voice-over button beneath the preview, and the editing timeline](docs/media/windows-editor.png)

## Getting started

1. Run the Windows installer. Open Record By Me, choose a screen or window, and select the system audio and microphone inputs you want to capture.
2. Select **Record**, then **Stop** to open the editor. To narrate a passage, move the playhead, select **Record voice-over**, and choose **Keep take** after recording.
3. Press **Ctrl+S** to save your editable `.recordly` project. Keep the original video, audio, and webcam files at their existing paths. Use **Export** for an MP4 with audio or a silent GIF.

## Development

Install dependencies with `npm ci`, start the editor with `npm run dev`, and build the Windows installer with `npm run build:win`. I use OpenAI Codex and other AI tools to help develop, debug, and test Record By Me. [Setup and contributing](CONTRIBUTING.md)

## Project history and license

Record By Me is an independent fork of Recordly, created by webadderall and developed with the Recordly contributors. This fork adds Windows audio synchronization fixes, voice-over recording, and independent audio track editing. Recordly began as a fork of OpenScreen by Siddharth Vaddem. Record By Me uses the GNU Affero General Public License v3.0 only and includes the original OpenScreen copyright and MIT notice. [License](LICENSE.md) · [Original Recordly documentation and acknowledgements](https://github.com/webadderallorg/Recordly/tree/v1.4.0)
