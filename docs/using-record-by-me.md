# Your first Windows recording

Download the Windows x64 setup file ending in `.exe` and run it. Start **Record By Me** from the Start menu. [Windows release downloads](https://github.com/cplymill/recordbyme/releases/latest)

## Record a screen or window

1. Use the source selector on the recording toolbar. Choose a screen or a visible window. Keep the selected window open while you record.
2. Enable **system audio** for sound playing on the computer. Enable the **microphone** and choose an input for your voice. You can use either or both. To pick where new recordings are stored, open **More → Recordings Path**.
3. Select **Record**, perform the steps you want to capture, then select **Stop**. Play the result in the editor. For an existing clip, use **More → Open video file** from the recording toolbar.

![Windows editor with the Export button at top right, Record voice-over under the preview, and a clip on the timeline](media/windows-editor.png)

## Remove part of a video

Move the playhead to a cut and select **Split Clip** (scissors), or press **C** with the timeline focused. The piece to the left of the cut is selected. Press **Delete** or **Backspace** to remove it, or click a different piece first. To cut out a middle section, split at both ends and delete the middle piece. Use **Ctrl+Z** to undo.

## Add a voice-over or edit recorded audio

- **Record a take.** Move the playhead to the start of the passage on an empty part of the narration track. Select **Record voice-over** beneath the preview, speak as the video plays, then select **Stop voice-over**. Listen to the take. **Keep take** adds it to the timeline, **Redo** records it again, and **Discard** drops it.
- **Edit the original audio separately.** Select the video clip, then **Add Layer → Audio → Detach recording audio**. The available tracks depend on what the recording contains. A recording with one mixed audio stream yields one editable track. Select an audio clip to adjust its volume or trim it at the playhead from the same Audio menu.
- **Lower background sound during speech.** Select the background audio clip, enable **Lower audio while I speak**, then adjust **Lower volume by** while previewing the passage. This needs a kept voice-over or a detached, separately recorded microphone track.
- **See more tracks.** Use **Expand Timeline** above the timeline when editing multiple clips.
- **Reduce steady fan or HVAC noise.** Select a kept voice-over or a detached **Microphone** clip. In its Audio controls, turn on **Reduce fan and HVAC noise**. Once processing finishes, play the same passage and switch the filter off to compare. The original microphone file is preserved. Preview and MP4 export use the version you choose.

## Save, reopen, and share

| What you want to do | How |
| --- | --- |
| Keep editing later | Press **Ctrl+S**, name the project when prompted, and save it. The `.recordly` file stores the edits and references to the source media. |
| Reopen your work | Choose **More → Open project** on the recording toolbar, or use the folder button at the top left of the editor. Select the saved project. |
| Back up a project | Keep the project file, original video, and any webcam, narration, detached audio, or imported media used in it. Preserve their paths. Reopen the project and check playback before removing an original. |
| Share a video | Choose **Export** at the top right and select **MP4 Video** for picture and audio. Select **GIF Animation** for a silent animation. When the export finishes, choose **Show In Folder** to find the file. |

## If audio is missing or out of sync

1. Play the **original recording**, then listen to the same moment in the **editor preview** and in an **exported MP4**. Note where the issue first appears, which audio source is affected, and whether the offset stays constant or grows over time.
2. If voice or system sound is missing in the original, make a short recording with the intended input enabled. If it only goes missing after editing, check the relevant clip volume and any **Lower audio while I speak** setting. For a missing voice-over, verify that you selected **Keep take**.
3. If a project reports a missing video after files were moved, restore the source to its original path and reopen the project. For a reproducible problem, include the app version, Windows build, recording source, and preview/export results in a [bug report](https://github.com/cplymill/recordbyme/issues/new?template=bug_report.yml).
