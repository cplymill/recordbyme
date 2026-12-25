# Make your own RES Producer avatar

[Try the Miso example](media/Miso.rbm.png) · [Read the illustrated PDF](RES-Producer-Avatar-Guide.pdf) · [Recording and streaming in Studio](studio.md)

You can start with one picture. Studio can move it with a webcam, animate a set of expressions from your microphone, or show your real eyes and mouth over the drawing. Everything you need to share the artwork fits in one **`.rbm.png` file**.

For the offline guide, open **Studio → Sources → Avatar → ? → Save creator guide (PDF, English)…**. The PDF includes the Miso example as an attachment.

## Try one in a minute

1. Open **Studio → Sources → Avatar**. Choose one of 20 built-in characters, or search for a name or type such as “Miso” or “dragon”.
2. To try a finished file, save [Miso.rbm.png](media/Miso.rbm.png) to your computer, keeping both file extensions. Select **Import avatar** and open it. You can also drop the file into the gallery. A picture viewer shows four drawings together. Studio reads them as expressions.
3. Start in **Illustrated**. Click **Rest**, **Speaking**, **Blink** and **Both** to check the expressions. **Auto** shows sample movement. Browsing and previewing a design never starts a new camera or microphone.
4. Choose **No camera · Voice only** and **Use avatar**. In **Audio mixer**, turn on a microphone and speak. To add head tracking, reopen **Avatar**, select a webcam and click **Start camera tracking**.
5. Choose a screen source, then **Screen + avatar** (default shortcut **F2**). Drag the character to move it. Drag the mint handle in the lower-right corner to resize. **Avatar** (**F3**) shows the character alone. Use **Record** for a short local test.

![Gallery with built-in characters and expression previews](media/native-avatars.png)

## Choose how your avatar moves

| | Illustrated | Live face |
| --- | --- | --- |
| What viewers see | Your artwork and its drawn expressions | Your artwork plus live camera areas around both eyes and the mouth |
| Webcam | Optional for movement and turns | Required for the three live areas and head movement |
| Speaking | The microphone level selects or animates the mouth | Your real mouth moves on camera, even if you mute the microphone |
| Blinking | Timed automatically when a blink drawing is available | Your actual eyes blink on camera |
| Starting artwork | Rest, plus up to three optional expressions | Rest, plus any expressions you want during tracking loss |

**Live face is visible to viewers.** It can include skin, glasses or facial hair near the selected features. It can reveal your identity. If you want only the drawing to appear, choose **Illustrated**. Neither option hides other apps or webcam previews visible on a screen you are sharing.

## 1. Prepare the artwork

Choose the approach that fits your starting material.

- **A drawing or portrait** can be a regular PNG or JPEG. Select **Import avatar**. Studio centers it in the Rest tile. A single picture moves, but it needs additional artwork to draw a speech or blink expression in Illustrated.
- **A built-in starting point** is available under **Use as template**. You get an editable copy of all four poses. Change its name, then click any tile to replace that drawing. The original character stays in the gallery.
- **A finished sheet** can be opened with **Import avatar**. A sheet is one square PNG containing four poses. The [file specification](#file-specification) explains how to make one outside Studio.

### From a photo

Use a sharp, front-facing reference at eye level, with even light on the forehead, both eyes visible, and minimal glare on glasses. If you have a second reference, use it to check the smile, hairline, beard or frames. Use photos and artwork you have permission to share.

In your drawing app, start with a **512 × 512** transparent canvas. Draw the head and rounded shoulders with some space all around. Leave about 20-30 pixels of clear padding where possible. Keep the mouth closed and eyes open. Separate the glasses, eyebrows, eyelids, lips and fixed artwork into layers if your editor allows it.

A transparent PNG gives a cutout. A JPEG, a painted white rectangle or an image of a checkerboard keeps that background. Hide or remove the background layer before export. Check the outside edge on both a very light and a very dark layer, then hide those test layers.

### Optional illustration prompt

If you use an image generator, adapt this starting description and supply your own references. You can also give these directions to an illustrator.

> Draw a friendly, front-facing illustrated bust of [subject] in [clothing]. Match the hairstyle, face shape, glasses and smile in my references. Use soft, even light and clear, natural eyes. Make a transparent square sheet with two columns and two rows. Repeat the same head at the same size and position with an identical outline. In the top row draw open eyes with a closed mouth, then open eyes with a speaking mouth. In the bottom row draw closed eyes with a closed mouth, then closed eyes with a speaking mouth. Keep the glasses, mouth corners, shoulders and lighting fixed. Include only the character with clear padding on every side. Omit text, grid lines and shadows outside the silhouette.

Check the result before importing. If details change between poses, use the first drawing as the base for all four and copy only the eyelids and mouth from the other drawings. Export separate square PNGs or assemble a sheet at the exact dimensions below.

## 2. Create four matching poses

Duplicate your Rest drawing three times. Use identical canvas dimensions for every pose. Align all layers before exporting. A 50% opacity copy of Rest above the other poses makes drifting ears and glasses easy to spot.

| Tile | Change only these details |
| --- | --- |
| **Rest** | Open eyes, relaxed closed lips. Keep this drawing visible. |
| **Speaking** | Open the mouth mainly downward. Keep the corners anchored and leave room below the lower lip. |
| **Blink** | Close both eyelids behind the same frames. Keep the smile and eyebrows still. |
| **Speaking + blink** | Combine the closed eyelids and the speaking mouth. Keep the rest of the picture identical. |

![Custom editor showing the four matching Miso poses](media/native-avatar-creator.png)

In **Custom**, give the avatar a name. Click a tile to choose its picture. The small **×** removes an optional expression. Use **Import avatar** only when you want to load a whole new design. Click the manual preview buttons and then **Auto**. If the shirt or glasses jump, realign the pose files.

### Smoother portrait animation

For a front-facing portrait with matching poses, enable **Portrait motion**. The head turns with a rounded depth effect, the shoulders move less, and Studio blends the eyelids and mouth. This is a drawn portrait with simulated depth. It cannot reveal the back or a full side view of the head.

Choose **Position features**. Center the two eye guides inside the glasses. Center the mouth guide over the lips with space for the lower lip when speaking. A good starting width is about one and a half times the smile width. Test a few syllables and blinks. If your artwork changes across the whole face, switch off Portrait motion to use complete pose swaps.

## 3. Fit Live face

Open **Live face** with a built-in character or an imported picture. The **Demo** label identifies simulated eyes and a mouth. You can adjust their positions with the camera off.

![Live face mode showing simulated features on a built-in character](media/native-live-face.png)

1. Choose **Position features**. **Left eye** and **Right eye** refer to the sides as you see them in the picture.
2. Select a feature or click its oval. Drag the middle to move it. For a one-pixel adjustment, select the feature, finish editing any number and use the arrow keys. Drag the little handle at the bottom right to resize around the center. For precise work, adjust **X**, **Y**, **Width** and **Height**. **Reset** restores the layout for the current mode from the imported file or built-in character. If the file has no saved positions, it uses the default guides.
3. Cover each drawn pupil while keeping frames and brows clear. Center the mouth over the smile and test the open position. If a second mouth or iris peeks out, recenter or enlarge that oval. If the two designs still conflict, make a dedicated Live face version with quiet, plain areas behind the eyes and lips. Keep a complete drawing for tracking loss if you want a natural fallback.
4. Select **Done**. For a built-in character, **Use as template** copies your adjusted positions to a custom sheet. For a custom picture, use **Save as…** to keep the placement. The live positions and Portrait motion positions can be adjusted separately.
5. Select a camera and click **Start live face**. If you just connected it, use **Refresh cameras** beside the picker. Refreshing never starts a new camera. Check the Studio preview before recording or going live. Speak, blink and turn your head gently. Use even light, keep your face large enough to see both eyes, and avoid strong glare. Set your voice separately in **Audio mixer**.

![Feature guides and numeric placement controls](media/native-avatar-position.png)

The local detector estimates eye centers, the nose and both mouth corners. Studio mirrors three softly edged camera samples and places them over Rest. Moving an oval changes its destination on the artwork. It does not move the camera sampling area. A head turn changes the character's pose. An ordinary custom image moves as a layer, while Portrait motion can also simulate depth.

**Keep one person in view.** The tracker checks positions and cannot verify identity. After a pause it can follow someone else who steps into frame. If a face is missing, too close to the frame edge, or ambiguous, Studio falls back to the drawing. If you see **Multiple faces**, clear the background and wait for a stable view. Switch to **Illustrated** to stop showing real features. To remove the entire avatar, select **Off** in the main **Sources** camera row. To keep the drawing and stop only the tracking camera, choose **Illustrated → No camera · Voice only → Use avatar**.

## 4. Choose a background

Open **Background**. The large preview shows the whole **Avatar** scene. The smaller square shows what will sit over your game in **Screen + avatar**.

- **Transparent** is the default. Your screen shows around the artwork. With the avatar alone, empty areas show a dark navy canvas.
- **Solid color** offers preset swatches and a custom color picker. Test light and dark colors to spot rough edges.
- **Picture** opens a PNG or JPEG. You can also drop a picture onto the background panel. It fills the target by cropping the center. Keep anything important near the middle of a 16:9 landscape image. The square overlay crops more of the sides. Use **Change picture** to replace it.

![Full scene and square preview with a background picture](media/native-avatar-background.png)

Select **Done**, then use the button at the bottom right to apply the avatar. In **Screen + avatar**, a color or picture stays within the movable square. In **Avatar**, it fills the frame. A transparent source picture can still have opaque pixels inside it. Changing the setting cannot remove a wall, room or solid color painted into your artwork.

The background belongs to the current Studio session. It stays out of saved avatar files and resets when you leave the avatar source or close Studio. A recorded MP4 or stream contains the composed scene. Only the artwork itself keeps reusable transparency.

## 5. Save and share one file

| Action | Result |
| --- | --- |
| **Use avatar**, **Start camera tracking** or **Start live face** | Apply the design to Studio. Save a separate file to use it later. |
| **Add to library** | Make a new local copy under **Custom → My avatars**. Pick another name if it is taken. |
| **Save as…** | Write a portable file such as `River.rbm.png`. Keep both extensions. Send this one file as a document or attachment to preserve the pixels and optional placement settings. |

The recipient opens **Studio → Sources → Avatar → Import avatar**, chooses the file, selects a mode and applies it. They can use **Add to library** to keep a local copy. Each person chooses their own camera, microphone and background.

**Privacy.** Anyone with a copy of the file can use or forward it. There is no account lock. Keep personal avatars in a private folder, check shared or synced locations and send only the file you intend to share. A person watching a stream can also capture what they see. Live camera frames, recordings, scene backgrounds and microphone settings stay out of the exported sheet. Anything visible in the artwork itself is included.

To organize your library, open the folder button next to **My avatars**. Windows stores the files in `%LOCALAPPDATA%\Record By Me\Native\Avatars`. Rename or remove copies there, then reopen **Avatar**. Studio keeps up to 40 letters, numbers, spaces, underscores, hyphens or parentheses in the suggested filename. An empty cleaned name becomes `Avatar`. Reserved Windows names receive an extra word. Changing capitalization alone may still match an existing file.

## 6. Rehearse before going live

1. Reopen the exported file. Verify the poses individually, then watch **Auto**. For Live face, check the demo alignment, start the camera, and make sure **Live face** appears in the source row.
2. Record 10 seconds locally. Smile, blink, turn both ways and say “maybe, baby, welcome.” Pause and step out of view. Check that the drawing returns and that it follows you again when you come back.
3. Play back the recording. Check sound, edges, eye position, mouth corners and whether the avatar hides anything important. A shared display can show file dialogs, camera windows or private messages. Prefer capturing the specific game window.
4. During a broadcast, switch to **Be right back** before browsing for files. Applying a new camera source while it is on air switches Studio to a silent break. Select your intended scene to resume.

| What you see | What to check |
| --- | --- |
| Four heads at once | Check that the filename ends in `.rbm.png` and use **Import avatar** for the whole sheet. Show file extensions in Explorer if you suspect an extra suffix. |
| A white box around the drawing | Select **Transparent** and export the drawing with real alpha. A JPEG or a painted checkerboard remains visible. |
| Double lips or a torn smile | Align the upper lip and both corners across poses. For Portrait motion, adjust the mouth guide. For Live face, cover the entire old smile or simplify the Rest drawing. |
| Stiff mouth in Illustrated | Check the Speaking tile, chosen microphone, mute, volume and meter. A Rest-only picture has no speaking drawing. |
| Tracking unavailable | Connect a supported webcam, check camera access in Windows and click **Refresh cameras**. Close other apps using the device. Illustrated can run voice-only. |
| Settings vanish after sharing | Some editors and chat apps strip PNG text or resize images. Send the original as a file. Reopen it in Studio and save a new copy after adjusting the guides. |
| Image rejected | Check actual format, dimensions, file size and a visible Rest tile. Renaming a JPEG cannot convert it to a sheet. |

## File specification

A plain sheet needs no extra software, metadata or registration. You can create it in any image editor that exports transparent PNGs.

| Property | RES Producer Avatar v1 |
| --- | --- |
| Name | `<name>.rbm.png`, case-insensitive. The filename supplies the display name. A file called `River.png` loads as one picture even if it contains a grid. |
| Encoding | One still PNG, exactly 1024 × 1024 pixels. Use 8-bit RGBA with straight alpha and sRGB colors for interchange. |
| Grid | Four equal 512 × 512 cells. No dividers, labels, gutters or borders. The origin is the top-left pixel. |
| Input limits | 16 MiB per sheet or image. Individual poses and backgrounds accept PNG or JPEG up to 4096 pixels per side. Studio honors photo orientation on import. A `.rbm.png` sheet always uses its original grid. |
| Empty cells | Rest must contain visible artwork. A completely transparent optional cell counts as missing. |
| Single files | Studio fits each individual picture inside a square without stretching it and centers it on transparency. |

| Cell | Origin (x, y) | Expression | Default if absent |
| --- | --- | --- | --- |
| Top left | (0, 0) | Rest | Required |
| Top right | (512, 0) | Speaking | Rest |
| Bottom left | (0, 512) | Blink | Rest |
| Bottom right | (512, 512) | Speaking + blink | Blink, then Speaking, then Rest |

The table describes a regular sheet. Portrait motion can combine the separate mouth and eyelid drawings when the fourth pose is missing. Studio re-encodes the artwork on export. Color values can round slightly at soft edges. Keep a layered source file for future work.

### Optional feature positions for tool authors

An exported sheet can contain two standard, uncompressed PNG `tEXt` chunks before the first `IDAT`. Each key appears at most once. Readers that ignore them still see a normal four-pose PNG. Studio ignores unknown keys and invalid layouts.

- `rbm.face.v1` holds a compact JSON array of three destination boxes in screen-left eye, screen-right eye, mouth order. Each box is `[center_x, center_y, width, height]` in one 512 × 512 pose. Increasing x moves right and increasing y moves down.
- `rbm.motion.v1` enables Portrait motion. Use the literal text `portrait` to reuse a valid `rbm.face.v1` layout, or supply a separate layout array. Omit the motion key for ordinary pose swaps.

Use unsigned integers. Width is 24-256 and height is 14-180. Leave at least half the width and height, rounded up, between each center and the corresponding edges of the 512-unit canvas. The limit is 192 ASCII bytes per JSON value. For a width of 101, for example, X can range from 51 to 461. If any box is invalid, Studio ignores that entire layout. The default layout for a new picture is

```json
[[188,219,106,74],[324,219,106,74],[256,313,151,81]]
```

Only the destination boxes travel with the file. These settings cannot select a device, enable Live face, embed an external file or control which area of the camera is sampled. The safest way to author them is to adjust the guides and choose **Save as…**.
