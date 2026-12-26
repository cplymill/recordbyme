# Record or go live in RES Producer Studio

[First recording](#make-a-first-recording) · [Break scenes](#set-up-starting-soon-and-be-right-back) · [Streaming](#stream-to-youtube-or-twitch) · [End a stream](#finish-a-stream) · [Avatar guide](avatar-v1.md) · [Editing a take](using-res-producer.md#edit-a-take)

Open **RES Producer** from the Windows Start menu. This opens Studio. From Quick Record, select **Studio** or press **Alt+S**. The microphone, desktop audio, camera and streaming destinations start off. You can record locally without a streaming account.

![Studio with a synthetic display and Orbit in voice-only mode](media/native-studio.png)

## Make a first recording

1. Under **Sources**, choose a window or display. Sharing one window keeps other apps out of the picture.
2. For a picture-in-picture view, select the camera row and choose a webcam, or use **Avatar**. Select **Screen + cam** or **Screen + avatar**.
3. Drag the overlay anywhere on the preview. Hover over it and drag the mint square at the lower right to resize. The gear also offers a size slider and four corner presets. Position changes go to all active outputs.
4. In **Audio mixer**, select **Desktop audio** to capture a playback device, **Microphone** to choose an input, or both. Before connecting a microphone, choose any noise reduction, speaker echo reduction or automatic volume adjustments you want. To change these later, turn the microphone **Off** first. Check the meters. The speaker and microphone icons toggle mute, and each slider sets the level.
5. Select **Record**, then **Stop rec**. Open **Recordings** to find the MP4. After all outputs have stopped, **Edit last take** or **Ctrl+E** opens the clip in the editor. If recording stops unexpectedly and Studio finishes writing a partial take, it reports the interruption and makes that take available here. Check its ending before export.

Use **F11** or the arrows above the preview to enlarge the picture. You can still move the overlay, start or stop your outputs, and mute audio. Press **Esc** to restore the panels.

Studio saves the composed picture and one mixed stereo track. For independent microphone and desktop tracks in the editor, use the [quick recorder](using-res-producer.md).

**Where does the MP4 go?** Select **Recordings** at the bottom right to open the folder. The default is **Videos → RES Producer**. **Output settings** shows the save location and video quality. **Change folder…** sits between it and **Recordings**. Stop recording and streaming before you [choose a different folder](using-res-producer.md#find-or-change-the-recordings-folder).

When you close Studio, it remembers your overlay, quality, hardware encoding preference, microphone filters and scene customizations. You choose what to capture and where to stream each time.

## Read a script on camera

Choose **Prompter** beside the gear or press **Ctrl+P**. Move the reading window close to the lens. To begin when your presentation starts, turn on **Follow output** and choose **Read script**. Switch from **Starting soon** to a presenter scene when you are ready. The reader holds your place on **Be right back** and resumes when you return.

See the [teleprompter guide](using-res-producer.md#read-from-the-built-in-teleprompter) for script files, keyboard controls, mirrored glass and a capture check.

## Set up Starting soon and Be right back

Use **F5** for **Starting soon** and **F4** for **Be right back**. Each has its own silent animation. You can record or stream either scene before selecting a screen or camera.

1. Before you record or stream, select **Customize** next to **Scenes**. Choose the tab for the scene you want.
2. Enter a title, optional subtitle and color for the built-in animation. To replace it, select **Choose video or image**. Videos can be local MP4, M4V, MOV, MKV or WebM files. Stills can be PNG or JPEG. A 16∶9 picture fills the scene. Other shapes keep their proportions with black bars.
3. Check **Volume** and **Mute clip audio** for each video. You can set up all your scenes before clicking **Save and preview**. The selected tab starts playing.
4. Choose your opening scene, check the preview, and start **Record** or **Go live**. Press **F1**, **F2** or **F3** when you want to appear. Select an opening or break scene again to restart its video. See [Finish a stream](#finish-a-stream) for F6.

![Customize a Starting soon video and its audio](media/windows-scene-settings.png)

Videos loop with their first audio track by default. The video sets the length of each pass. A shorter track ends in silence, and a longer track starts over with the picture. Studio plays scene videos at 30 fps, including in a 60 fps output. Both scenes exclude the microphone and desktop mix. Images, built-in animations and videos without a soundtrack are silent.

During playback, **Clip audio** adjusts the sound for the recording, streams and local speakers. Click its speaker icon to mute it. Use the circular arrow beside the filename to restart the video. Turn off **Listen on this PC** to silence only your local playback. If Windows loses its output device, viewers can still hear the clip. Reconnect your speakers or headphones and check **Listen on this PC** again.

![A video scene with its own sound and local listening turned off](media/windows-clip-audio.png)

Studio remembers the local file location on this PC. Keep that file in place. If it cannot be read, Studio shows the silent built-in animation. Choose **Replace video or image** or **Use built-in animation** under **Customize** to change it. Stop your outputs before changing scene files and titles. You can still adjust the active clip's volume and mute while live.

## Use a face-tracked avatar

Open **Sources → Avatar**. Choose one of 20 characters, import a single picture or open a four-pose `.rbm.png` file. The preview uses simulated motion. [Make your own avatar](avatar-v1.md) walks through the artwork, positioning and sharing steps with [a working example](media/Miso.rbm.png). For an offline copy, select **? → Save creator guide (PDF, English)…** in the Avatar window.

**Illustrated** shows the drawing. Use **No camera · Voice only** and **Use avatar** for speech without a webcam. Turn on a microphone in **Audio mixer**. The microphone level drives the mouth and blinks happen automatically when the relevant artwork is present. For head movement, choose a webcam under **Face tracking** and select **Start camera tracking**. Look for **Tracking face** in the source row. For aligned custom portraits, try **Portrait motion**.

**Live face** shows real camera areas around both eyes and the mouth. Select **Position features**, adjust each oval on the drawing, choose **Done**, select a webcam and click **Start live face**. Muting the mic leaves the real mouth visible. Face detection runs locally. If tracking is lost or multiple faces are detected, the drawing returns. Keep one person in view. Tracking does not verify identity. Check the preview and a local recording before going live.

**Background** lets you leave the overlay transparent, choose a color or load a PNG or JPEG. In **Screen + avatar** the background moves with the avatar. In **Avatar** it fills the scene. The default solo canvas is dark. Click **Done**, then apply the avatar. Backgrounds are session settings and stay out of shared avatar files.

Use **Add to library** for a local copy or **Save as…** to share a portable sheet. Anyone who has the file can reuse it. While broadcasting, switch to **Be right back** before opening file dialogs. Applying a replacement camera source on air selects a silent break. Choose your scene to resume.

If there is no camera, connect it and select **Refresh cameras** beside the list in **Avatar**. A new camera stays off until you select it and start tracking. If the selected camera disappears, Studio never switches to another one automatically. For a supported virtual camera, first start its feed in the provider app. Studio and the quick recorder filter some software cameras. If you see **Tracking unavailable**, check camera access in Windows and restart tracking. Select **Off** in the camera row to remove the avatar, or choose a regular webcam there to show its full picture. Check other apps visible on a shared screen for private content.

## Stream to YouTube or Twitch

1. Set up the broadcast on the platform first. Check your title and visibility in [YouTube Studio](https://studio.youtube.com/) or your channel settings in the [Twitch Creator Dashboard](https://dashboard.twitch.tv/). Keep the key private.
2. Under **Destinations**, choose **Set key** beside **YouTube** or **Twitch**. Paste just that service's stream key. **Use key** enables that destination. Repeat for the second platform if needed.
3. Keys stay in the Studio session unless you check **Remember in Windows Credential Manager**. Select the service again to replace or remove its key. Saved destinations must be enabled each time you launch Studio.
4. Choose a scene and click **Go live**. Confirm the destinations, scene, audio and upload requirement. When a camera or avatar is on screen, check its name. **Live face** shows a reminder that your real eyes and mouth will be visible. The final button names the channels that will receive the stream. Sending can make the channel live immediately.
5. In Preview 15, choose **Record a local copy** before confirming if you want an MP4. This is off for each new stream. **Recording locally** means an existing recording will continue. You can also select **Record** while live.
6. Check each service's dashboard for stream health, preview and live status. **Sending** means Studio is transmitting. Select **End stream** to [finish the broadcast](#finish-a-stream).

**Stop rec** leaves the stream running. By default a recording continues if a stream ends or a connection fails. Look for **REC** in the preview and check for any recording error. Right-click the RES Producer notification icon in Windows to show controls, stop the recording or request confirmation to end a stream.

**For a rehearsal**, select Twitch alone and check **Twitch bandwidth test only**. This sends media to [Twitch Inspector](https://inspector.twitch.tv/) with live viewing disabled, as described in [Twitch's broadcasting guide](https://dev.twitch.tv/docs/video-broadcast/). For YouTube, check visibility in the [Live Control Room](https://support.google.com/youtube/answer/2907883?hl=en) before sending video.

## Finish a stream

In Preview 13, choose **End stream** and confirm to disconnect both destinations. A local recording continues until you select **Stop rec**.

In Preview 15, **End stream** and **F6** both open a confirmation while you’re live. You can play an ending, disconnect right away with **End now**, or choose **Cancel** to stay on air.

### Set up your ending

1. Before recording or streaming, open **Scenes → Customize → Ending**.
2. For the built-in animation, enter a message and optional channel name and choose a color. You can also choose a PNG or JPEG. **Show for** sets the duration from 1 to 120 seconds. The default is 10 seconds.
3. For a video, select **Choose video or image**. Use **Volume** or **Mute clip audio** to set the soundtrack. The video plays once at its own length. The microphone and desktop audio stay muted for every ending.
4. **Fade into ending** blends the last picture already on air into the ending over 0.4 seconds. Turn it off for a direct cut. Choose **Stop local recording with the stream** if you normally want the MP4 to finish with the broadcast.
5. Select **Save and preview**. Press **F6** again to replay the preview. Choose another scene before going live. During a local recording without a stream, F6 switches scenes and leaves the recorder running.

![Preview 15 ending controls for the closing message, duration, fade and recording](media/native-ending.png)

### While you’re live

Choose **End stream → Play outro and end**. The confirmation lets you change the recording choice for this broadcast. A countdown replaces the top controls. Studio disconnects all active destinations at the end, even if the window is minimized. Check each channel’s dashboard to confirm its status.

![Preview 15 confirmation with Play outro and end, End now and Cancel](media/native-end-stream.png)

- **Cancel ending** takes you back to the previous scene. A scene video restarts from the beginning. If the source is gone, Studio stays on a silent break.
- **End now** skips the remaining time and disconnects. If the ending has already started, a continuing recording stays on a silent card.
- **If a file is missing or fails to play**, Studio uses the silent built-in ending for the saved duration. Keep your local file in place and preview it before each show.

A recording that continues after the outro stays on the silent ending or the video’s last frame. Choose a presenter scene to bring your sources back, or select **Stop rec** to finish the MP4. Open **Recordings** to find it. A Twitch bandwidth test uses the ordinary stop confirmation.

## Switch scenes

These shortcuts work while Studio has focus and no dialog is open.

| Key | Action |
| --- | --- |
| F1 | Screen only |
| F2 | Screen with camera or avatar |
| F3 | Camera or avatar alone |
| F4 | Be right back, with only the assigned clip's audio |
| F5 | Starting soon, with only the assigned clip's audio |
| F6 | Preview the ending or, while streaming, open the confirmation in Preview 15 |
| F11 | Enlarge or restore the preview. Esc also restores the controls. |
| Ctrl+M | Mute or unmute your microphone, or choose one if it is off |
| Ctrl+P | Open or bring forward the teleprompter. Also works in Quick Record. |
| Ctrl+R | Start or stop local recording |
| Ctrl+E | Open the editor or the last saved take after all outputs stop |

A break keeps the outputs running. If you replace an on-air video source or a required source closes, Studio switches to a silent break and skips your assigned video. Pick a ready scene to resume. Before browsing files or opening dashboards while sharing your display, switch to a break and check the preview.

## Picture quality

Use the gear or the quality summary to choose a single quality for recording and streaming. Taller windows also show presets below Destinations. Studio uses H.264 video, stereo AAC at 128 kbps, and a two-second keyframe interval. It tests the Windows H.264 encoders available through your graphics driver. The choices can include NVIDIA NVENC, Intel Quick Sync and AMD AMF. Automatic selection can fall back to software H.264. Check a short local recording at the intended resolution and frame rate before going live.

| Picture | Frame rate | Video bitrate |
| --- | ---: | ---: |
| 720p | 30 fps | 3,000 kbps |
| 720p | 60 fps | 4,500 kbps |
| 1080p | 30 fps | 5,000 kbps |
| 1080p | 60 fps | 6,000 kbps |

Start with 720p at 30 fps. Sending to both platforms needs twice the upload capacity of one. Leave extra bandwidth for network overhead and other apps. If Studio reports skipped frames or frequent reconnects, stop the outputs and try a lower preset. If the camera will not open, close other camera apps, check Windows camera permissions and refresh the device list.
