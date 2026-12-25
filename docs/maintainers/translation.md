# Translating RES Producer

For Windows 2.x, [edit your personal lexicon](../lexicon.md) to try out wording without a build. For shared changes, edit the matching English key in `studio/assets/labels.txt`. Keep all columns in header order and test with `cargo test --release --locked --offline --bin recordbyme -- style::labels`. Check changes in the smallest affected window as well as at normal size.

## Earlier desktop client

The language menu reads `SUPPORTED_LOCALES`. The same configuration lists the seven namespaces. The repository also contains a Russian (`ru`) locale folder that is checked for key parity and is currently outside the language menu. [Language configuration](../../src/i18n/config.ts) · [Locale files](../../src/i18n/locales/)

## Update an interface string

1. Start a branch from the fork's default branch. Add or edit the English source under `src/i18n/locales/en/`. Choose the namespace for the feature.
2. Mirror new keys in every locale folder, keeping key paths and interpolation placeholders such as `{{name}}`. Use the existing translation calls in the component for new UI text.
3. Run `npm run i18n:check` to check for missing namespace files, missing keys, and extra keys across the folders.
4. Run `npm run dev`, switch to the affected language, and open the relevant control. Check meaning, layout, and interpolation. Some controls still use English strings directly.

## Maintain the Chinese README

Keep the Windows download, first-recording guide, development instructions, and attribution aligned across the [English README](../../README.md) and [Simplified Chinese README](../../README.zh-CN.md). The [translation workflow](../../.github/workflows/auto-translate-zh.yml) targets this README pair on the fork's default branch. A push that updates both files keeps the supplied Chinese text.
