# RES Producer user guide for Windows

[Record a window](#record-a-screen-or-window) · [Find your recordings](#find-or-change-the-recordings-folder) · [Go live](studio.md#stream-to-youtube-or-twitch) · [Use the teleprompter](#read-from-the-built-in-teleprompter) · [Edit](#edit-a-take) · [Export](#save-reopen-and-share)

This guide covers **RES Producer 2.x for Windows x64**. Download the [Windows installer from RES Producer releases](https://github.com/cplymill/RES-Producer/releases). One installer adds three shortcuts under **Start → RES Producer**.

**Check your version in Settings → About and updates.** The Windows download is Preview 13. This guide also marks features added in the [Preview 14 and 15 source builds](../studio/README.md#build).

| What you want to do | Open | What to expect |
| --- | --- | --- |
| Record a presentation or go live | **RES Producer** | [Studio](studio.md#make-a-first-recording) combines your screen, camera or [avatar](avatar-v1.md) and sound into one picture and stereo mix. |
| Adjust the camera or microphone after recording | **Quick Record** | A floating toolbar records the screen and saves the selected camera and audio tracks separately for editing. |
| Cut a recording or import a video | **Video Editor** | Drop a video or project onto the window. You can [append another clip](#add-another-video-at-the-end), add narration and captions, then export. |

## Record your first MP4 in Studio

1. Open **RES Producer** and choose a display or window under **Sources**. Select **Screen** or **Screen + cam**. For a camera overlay, drag it into position in the preview.
2. In **Audio mixer**, select **Microphone** for your voice and **Desktop audio** for computer sound. Both start off. Check the meters before recording.
3. Select **Record**, make a short test, then select **Stop rec**. Choose **Recordings** at the bottom right and play the MP4 to check picture and sound.
4. To edit the last take, stop all outputs and choose **Edit last take** or press **Ctrl+E**.

**Streaming and recording are separate controls.** To save a copy while streaming, start **Record** and confirm the **REC** indicator. Then choose **Go live** and confirm your [YouTube or Twitch destinations](studio.md#stream-to-youtube-or-twitch). In Preview 15, you can instead select **Record a local copy** in the **Go live** window. At the end of your show, [choose an outro](studio.md#finish-a-stream) and decide whether to keep recording.

## Install or upgrade RES Producer

Close Studio, Quick Record and Video Editor before installing an update. The installer puts the app in `%LOCALAPPDATA%\Programs\RES Producer` and refreshes the Start menu shortcuts and any existing desktop shortcut.

- If you have **Preview 7 or earlier**, run the latest RES Producer installer once to restore update checks.
- **Preview 8** users can select **Settings → About and updates → Include preview releases**, then **Check for updates**.
- **Preview 9 and later** check for updates automatically by default. See [Get updates](#get-updates) to review the settings.
- **Upgrading from the 1.x desktop app?** You can keep it installed. The [archived 1.6.0 release](https://github.com/cplymill/RES-Producer/releases/tag/v1.6.0) and [original 1.x manual](https://github.com/cplymill/RES-Producer/blob/81a96258def6ffb3d8fb5edc42bec0f9a783ee8e/docs/using-record-by-me.md) cover that earlier version.

In **Settings**, use **Language → Edit lexicon** to [rename controls or add a language](lexicon.md). To see your changes, save the text file, choose **Check file** and restart all app windows.

Older projects with built-in pointers or backgrounds display new designs. Custom artwork stays linked to its original file. To check the version and read about the rewrite, open **Settings → About and updates**.

Recording and playback use Windows media components. On a Windows N edition, install the [Media Feature Pack](https://support.microsoft.com/en-us/windows/experience/platform-variants/media-feature-pack-for-windows-n) and restart before opening the app.

## Find or change the recordings folder

The default folder is **Videos → RES Producer**. If you chose another folder, Studio keeps using it. Select **Recordings** in the lower right to open the active folder in File Explorer.

| Where you are | How to change the folder |
| --- | --- |
| Setup | Select **Change folder…** beside **Recordings folder**. Choose **Use default** to restore the default. Setup saves your choice when installation finishes. |
| Studio | Stop recording and streaming. Select **Output settings** to see the path next to **Save to**, or use **Change folder…** beside **Recordings**. |
| Quick Record | Select the gear near the right end of the toolbar and choose **Recordings folder**. |
| Video Editor | Open preferences with the gear and choose **Recordings folder**. |

![Studio output settings showing the save location and the Change folder button](media/native-lexicon.png)

Choose a writable local folder and reopen any other RES Producer windows. The new location applies to future recordings. Existing videos and editing files stay in their [original folders](rust-migration.md#files-accounts-and-updates).

## Record a screen or window

![Quick Record toolbar with source, sound, microphone, camera, timer, Record, Studio and Prompter](media/native-quick.png)

1. Open **Quick Record**. Choose a display or a visible window. Check the brief outline around it. A single window keeps the rest of the desktop out of the picture.
2. Select **Sound** for audio playing through an output device. Select **Mic** for your voice. Both start off. Microphone filters can reduce steady noise and speaker echo or even out voice volume. Speaker echo reduction uses the selected system sound as a reference.
3. To include a webcam, select **Camera**. A floating preview helps you frame the shot. The editor uses a separate camera file so you can change its position, crop, mirror and timing later.
4. Select the timer to choose a countdown or start immediately. The gear lets you change the recordings folder, resolution, frame rate, capture protection and whether the editor opens automatically.
5. Select **Record**. Pause and resume with **Ctrl+Alt+P**. Stop and save with **Ctrl+Alt+R**. These system-wide shortcuts apply during a take. If another program uses them, use the toolbar or right-click the notification icon in the Windows taskbar.

**What to keep.** The screen MP4 plays outside the editor. Keep its matching audio, camera, pointer and session files alongside it for editing. A saved project references these files. Share the exported video when you only want to send the finished result.

If Quick Record was interrupted, open **Video Editor** and look for **Interrupted recording**. Choose **Recover copy**. The editor leaves the original fragments in place. Very short captures may not contain a decodable frame. Review picture, sound and duration before removing any original files.

## Read from the built-in teleprompter

In Preview 12 or later, choose **Prompter** in Studio or Quick Record, or press **Ctrl+P** with either window focused. The reader stays on top. Drag its title bar close to your camera or onto another monitor, then drag an edge to resize it.

![The script editor with a sample draft, estimated reading time and Follow output selected](media/native-script.png)

1. Type, click the clipboard button, press **Ctrl+V**, or choose **Open** for a UTF-8 `.txt` file. To replace a section, select it before pasting. If a paste would put the script over 50,000 characters, the editor keeps the original draft. Check the word count and time estimate before a take.
2. To rehearse, leave **Follow output** off. Choose **Read script** or press **Ctrl+Enter**, then press **Space** or click **Play**. You can rehearse without recording or connecting to a service.
3. For hands-free reading, turn on **Follow output**, choose **Read script**, then start recording or streaming in the main window. The chain button in the reader turns this setting on or off. The prompter never starts a recording or a stream.
4. Adjust the speed in words per minute and the type size with **−** and **+**. The arrows mark your reading line. The timer shows the estimated time left. You can resize the reader or change the type size without restarting. Use the mirror button to reverse the text for reflective glass.

![Reader showing a highlighted line, seek bar, time remaining, speed, text size, mirror, follow and edit controls](media/native-prompter.png)

| With the reader focused | Action |
| --- | --- |
| Space or click the script | Play or pause manually. This turns off Follow output. |
| Up / Down | Move one line back or forward |
| Wheel or trackpad over the text | Move one or more lines at a time |
| Page Up / Page Down | Move three lines |
| Drag the progress bar | Jump to any point in the script |
| Home or the skip-back button | Return to the beginning |
| Esc or the pencil button | Edit the script. Changing the text resets the reading position. |

**Follow output** waits through the Quick Record countdown. It holds your place while a take is paused and during Studio’s **Starting soon**, **Be right back** and [**Ending**](studio.md#finish-a-stream) scenes. If you record and stream together, scrolling continues while at least one output is working on a presenter scene. If the only live stream is reconnecting, scrolling pauses until it returns. A Twitch bandwidth test alone does not start scrolling. At the end, use **Home** to cue another take.

**Keeping a script.** Closing just the prompter keeps the draft and your place in the current Studio or Quick Record window. **Save as…** writes a text file you can reopen later. Each window has its own draft, which is discarded when you exit that window. Open and save files before or after recording or streaming. You can still type and paste while live.

**Before going live.** Studio and Quick Record both exclude the teleprompter from the window picker. The prompter asks Windows to exclude its window from capture, even if capture protection is disabled for the Quick Record toolbar. If Windows cannot confirm exclusion, the script stays hidden. Check a short recording with your actual setup before sharing a display. Aim your camera away from the screen and check for reflections in glasses.

## Edit a take

![Video editor with three pieces of a sample recording, captions and a zoom on the timeline](media/native-editor.png)

**Preview 13** users can select **Open file** or press **Ctrl+O** in **Video Editor** to open a recording or project. Press **Ctrl+Shift+S** to save a separate copy when you try an older project.

**Starting with Preview 14**, the Windows installer registers `.resproj` projects with **Video Editor**. Double-click a project to open it. If another app is already the default, use **Open with** and choose RES Producer. You can also press **Ctrl+O** in **Video Editor** to choose a video or project.

To import a project from an earlier preview, choose **All files** or drag the file into the editor. Press **Ctrl+S** to choose a new project name. The original file stays in place. Keep the source recordings, audio and camera files with the project.

Use the tools down the left side to adjust the frame, pointer, camera, captions, clips, zooms, layers and audio. In a smaller window, hover over an icon for its name. Press **F11** to enlarge the preview and **Esc** to return to the same tool and selection. If you assigned **F11** to another action, use the arrows on the playback bar instead.

| Goal | Steps |
| --- | --- |
| Remove a section | Select the video and point to the first cut on the timeline. Press **C**. Split again at the other end, select the middle piece and press **Delete**. **Ctrl+Z** undoes the change. |
| Rejoin a split | Select either piece and choose **Join previous** or **Join next** in the clip controls. The pieces must touch, refer to consecutive footage and have matching playback and audio settings. |
| Speed up a clip | Select it and choose a playback speed. A slower clip needs room before the following one. |
| Follow the pointer | In Quick Record, enable editable pointer capture before recording. In the editor choose **Add layer → Suggest zooms**, or press **Z** for a zoom you position yourself. |
| Highlight a detail | Choose **Add layer** and select text, image, arrow or blur. Adjust the layer in the preview and drag its timeline ends to change the duration. |
| Reframe the picture | Use **Canvas** for the aspect ratio, padding, background, crop, shadow and rounded corners. The camera controls are separate. |
| Reuse a look | Save a named **Preset**. To stop copying the last saved style to new recordings, turn off **Reuse saved styles on new recordings** in Preferences. |

### Add another video at the end

![Append video and a second row with a closing clip after the recording](media/native-append.png)

1. Open your first recording in **Video Editor**. Click **Append video** beside **Add layer** above the timeline, then choose one video. You can also use **Add layer → Append video**.
2. The playhead jumps to the join. The new clip starts on **Video 2** at the end of the current edit. Repeat for **Video 3** and later rows. Click the ruler just before a join and press **Space** to play through it.
3. Select a new clip to adjust its speed, size, position or audio. Each video brings its first embedded audio track, if present. Overlapping videos play together, with the newer row drawn over earlier rows. Use **Mute this clip** or lower the volume if you only want one soundtrack.
4. Press **Ctrl+S** to save the project. Keep the original media files with it. If an added file moves, select its clip and choose **Relink video file**. This updates all added pieces that use that file. Reopen projects with video layers in Preview 11 or later. To keep a copy for an older preview, use **Ctrl+Shift+S** to save the layered edit under a new name.
5. Press **Ctrl+E** and choose **Export MP4…** to make one video to share. The editor leaves the source files unchanged.

### Move a trimmed clip to the start

Place the playhead where the footage should begin and press **C**. Select the piece to the left and press **Delete**. Grab the **middle of the remaining clip** and drag it left until its leading edge reaches **00:00**. The frame you kept stays at the start. Audio linked to the clip moves with it. A single **Ctrl+Z** undoes the drag. When the gap is too long to drag across, select the remaining clip on the main video row and choose **Close gap before clip** in **Clip**. It stops at the previous clip or at zero. [See the button and the gap on the timeline](media/native-close-gap.png).

Drag a clip’s edge to trim it. Drag the ruler or an empty part of the timeline to scrub through the video. Clips on the same row stop at their neighbors. Video on a separate row can overlap them. Empty gaps are skipped in playback and export. Use **Expand tracks** to see more rows.

## Add narration and edit sound

**Record a voice-over.** Move the playhead to your starting point and choose a microphone in the Audio panel. Select **Record voice-over**, speak as the video plays, then choose **Stop voice-over**. Play the take. **Keep take** places it on the timeline. **Redo** records another take, and **Discard** drops it.

**Adjust original tracks.** Select the video clip and choose **Add layer → Detach recording audio**. Quick Record can provide separate microphone and system audio tracks. A Studio recording has one stereo mix. Select an audio region to change its volume or trim it. Detached sound follows its video through cuts and speed changes. Moving or duplicating a sound gives it independent timing.

**Join sounds.** Select an audio clip and choose **Join previous** or **Join next**. Clips must share a track and the same background reduction setting. Joining closes a gap on continuous video and preserves timing across removed video. If the files or levels differ, keep the new `Joined-*.wav` files with the project. Undo restores the separate clips.

**Clean up speech.** Choose a kept voice-over or a detached microphone track and enable **Reduce fan and HVAC noise**. The original file stays intact. To reduce a background track during narration, select the background audio, turn on **Lower audio while I speak** and adjust **Lower volume by**.

## Add captions

Open **Captions** and enable **Show captions**. Add a cue manually, import an SRT or WebVTT file, or generate captions on this PC. The app runs speech recognition locally in Rust. You can reuse a compatible Whisper GGML model (`.bin`) or download the Small model once, about 488 MB. The audio stays on the computer. After the model is available, you can generate captions offline.

Select a caption to correct its text or change the start and end times in seconds. **Split** uses a nearby word boundary. **Merge next** joins the next caption in time order. Use **Save SRT file** or **Save VTT file** to write just the subtitles. Both use the timing of the edited video.

With **Quick add on timeline** on, hover over an empty space in the Captions row to preview a new cue. Click to add it and change its text. The new cue ends before the next one starts.

## Save, reopen and share

1. Press **Ctrl+S** to save an editable project. Back up the project file, the original recording and companion files, and any imported backgrounds, narration, images, custom pointers or audio. Keep their paths intact.
2. Press **Ctrl+E** or choose **Export**. Select **MP4 video** for a movie with audio, or **GIF animation** for a silent animation. Choose a size and frame rate. MP4 and GIF remember their own frame rates. Check the output dimensions and duration above the export button. If you have captions, choose whether to put them on the picture or save separate subtitle files.
3. Give the export a new filename. Use **Show in folder** to find the result. Check the exported file before sharing it.

**F1** opens editor help. The gear opens preferences, including theme, language, keyboard shortcuts, the recordings folder and **About and updates**.

## Get updates

**Why does GitHub say “commits behind”?** RES Producer began as a fork of Recordly. The Windows app and installer were rewritten in Rust and now follow their own release schedule. GitHub compares this branch with the upstream branch. To check your installed version, open **Settings → About and updates** and compare it with [RES Producer releases](https://github.com/cplymill/RES-Producer/releases).

From Preview 9 onward, RES Producer checks for updates every six hours while the app is open and idle. Preview builds include preview releases by default. Stable builds default to stable releases. Saved choices carry over when you upgrade. To change either option or check now, open **Settings → About and updates**.

When a newer version is available, select **Update available** in the toolbar. In Quick Record and smaller windows, look for the highlighted gear with a down arrow. The notice waits while you record or stream. It never opens a dialog on its own.

Read the release notes, choose **Remind me later** for a three-hour delay, or select **Skip this version**. To install, choose **Download installer** and wait for verification. Select **Show in folder**, close all RES Producer windows and run the installer.

## Move a project

Keep the recording, webcam, audio and session files together. If a saved project asks for the missing video, select the original screen recording in its new folder. The editor reconnects matching recording files and keeps your camera placement and timing. Save a new project to remember the new paths.

For a missing soundtrack or voice-over, select an affected audio clip and choose **Relink audio file**. Select the original audio in its new location. This updates all cuts that use the same file. Press **Ctrl+Z** to undo. If the original camera video is missing, use **Choose camera video** in the camera controls.

## If a recording sounds wrong

- Listen to the original MP4, the same moment in the editor, and the export. Note which version first develops the problem and whether the delay grows over time.
- Check the selected Windows devices and meters, clip mute and volume, background reduction and whether the voice-over was kept. Restore missing companion files to their original location.
- For a repeatable issue, include the app version, Windows build, recording source and preview/export results in a [bug report](https://github.com/cplymill/RES-Producer/issues/new?template=bug_report.yml). Leave out keys, personal footage and private paths.
