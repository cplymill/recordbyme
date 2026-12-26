# Translating RES Producer

For Windows 2.x, [edit your personal lexicon](../lexicon.md) to try out wording without a build. For shared changes, edit the matching English key in `studio/assets/labels.txt`. Keep all columns in header order and test with `cargo test --release --locked --offline --bin recordbyme -- style::labels`. Check changes in the smallest affected window as well as at normal size.

## Maintain the Chinese README

Keep the Windows download, first-recording guide, development instructions, and attribution aligned across the [English README](../../README.md) and [Simplified Chinese README](../../README.zh-CN.md). The [translation workflow](../../.github/workflows/auto-translate-zh.yml) targets this README pair on the repository’s default branch. A push that updates both files keeps the supplied Chinese text.
