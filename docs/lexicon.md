# Edit the RES Producer lexicon

Change the words on your controls without editing the application. Each Windows account has its own optional UTF-8 text file. Studio, Quick Record and the video editor use the same file.

![Studio settings with the language menu, Edit lexicon and Check file](media/native-lexicon.png)

## Rename a button

1. Open **Settings**, find **Language** and select **Edit lexicon**. The first click creates `Lexicon.txt` and opens it in Notepad. If Notepad is unavailable, Windows selects the file in Explorer.
2. Find the section for your language. The first file starts with the language you selected. Search for the button by its English name or its built-in translation. For example, the Spanish template puts a `# Guardar` comment above `Save =`. Comments serve as a reference and leave future translation updates enabled.
3. Type your preferred wording on the right and save the file as UTF-8. Keep each entry on one line.
4. In Settings, select **Check file**. A check mark and the entry count show how many nonempty definitions were read. If a line number appears, correct that line and check again.
5. Close and reopen all RES Producer windows, including any that are minimized to the notification area. The app reads the file at startup. Finish active recordings and streams before closing.

For example, this changes the wording in English and Spanish.

```ini
[en]
Save = Save take
Record = Capture

[es]
Save = Guardar toma
Record = Capturar
```

To share a few changes, copy their language heading and lines into a text file. The recipient can paste those lines at the end of their own lexicon, check the file and restart. Keep a backup before merging, especially when a label is already customized.

Use the original **English** key on the left, even in other languages. To keep a standard translation, leave its value empty. The same label can appear on more than one screen. Renaming it affects every translated control that uses that label. Keep button names short.

## Add a language

Add a section to the end of the file. Enter a language code, a vertical bar and the name you want to see in the language menu. This example adds Swedish.

```ini
[sv | Svenska]
Save = Spara
Open project = Öppna projekt
Cancel = Avbryt
```

Save and check the file, reopen RES Producer and choose **Svenska** under **Language**. Missing Swedish entries use the original English control text. Windows must have a font that can display the characters.

For built-in languages, a heading such as `[fr]` is enough. Missing entries keep the built-in translations. The built-in codes are `en`, `es`, `fr`, `de`, `it`, `nl`, `ko`, `pt-BR`, `zh-CN` and `zh-TW`.

## Fix or reset changes

- Leave the text after `=` empty, delete a line, or put `#` at the beginning to disable it. The last nonempty valid definition for a key takes precedence.
- Use a distinct language name and a code of 2 to 24 letters, digits or hyphens. Keep values to 256 characters or fewer. The file supports up to 64 languages including the built-in ten and a maximum size of 2 MiB.
- Unknown keys, invalid values and malformed sections are skipped. Lines after an invalid section are ignored until a valid heading appears. An unreadable file leaves the built-in languages available.
- The file lives at `%LOCALAPPDATA%\Record By Me\Native\Lexicon.txt`. This folder is retained for upgrade compatibility. Neither setup nor an app update overwrites your file.
- To regenerate the full list after an update, rename the file to `Lexicon-backup.txt` and select **Edit lexicon** again. Copy the entries you want to keep from the backup. To reset everything, leave the file renamed and restart.
- This file controls localized interface labels. Project text, captions, file and device names, stream keys, keyboard shortcuts, avatar content, legal notices and the words displayed to viewers keep their own values. Adding a key cannot create a command or a new button.
