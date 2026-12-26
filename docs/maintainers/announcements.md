# In-app announcements

## RES Producer for Windows

The 2.x Windows app shows text notices under **Settings → About and updates**. It reads [announcements.json](../../announcements.json) on the default branch during an update check. A notice needs a unique `id`, a `title` and a `body`. Use `audience` set to `all` or `editor`. Scope version-specific instructions with `minVersion` or `maxVersion`, since earlier clients read the same feed. The native app ignores media, buttons and presentation settings.

For a Windows 2.0 preview notice, use this example inside the `announcements` array. Replace the ID when publishing a new message so that an earlier dismissal does not hide it.

```json
{
  "id": "res-lexicon-example",
  "minVersion": "2.0.0-preview.6",
  "audience": "all",
  "title": "Customize your controls",
  "body": "Open Settings and choose Edit lexicon to change button names.",
  "maxImpressions": 2
}
```

To disable announcement requests for a session, set RES_PRODUCER_ANNOUNCEMENTS_URL to **off** before starting the app. This leaves release checks available.
