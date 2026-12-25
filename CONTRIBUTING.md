# Contributing to RES Producer

File bugs and feature requests in this fork. Include the app version and, for recording issues, whether the problem occurs in the original recording, editor preview, or export. [RES Producer issues](https://github.com/cplymill/RES-Producer/issues)

## Develop on Windows

Clone your fork and start a topic branch from the current default branch. The Windows application, setup program and packaging tools live in the Cargo workspace. Follow the [native build and test instructions](studio/README.md) and check the [migration notes](docs/rust-migration.md) for media and project compatibility.

Run these checks from the repository root after fetching the locked Rust dependencies for the Windows target.

```powershell
cargo fmt --all --check
cargo clippy --release --locked --offline --all-targets --all-features -- -D warnings
cargo test --release --locked --offline
cargo run --release --locked --offline --bin package -- windows
```

For a recording or export change, describe the source, Windows version and results from the raw recording, editor playback and exported video. Use synthetic material for regression tests. Keep stream keys, private recordings and local paths out of screenshots and logs.

Changes to the older Electron client still use its Node.js 22 environment and separate compatibility checks. Those commands are `npm ci`, `npx tsc --noEmit`, `npm run lint`, `npm run i18n:check` and `npm test`.

Push the topic branch and open a PR against the default branch of [cplymill/RES-Producer](https://github.com/cplymill/RES-Producer). Check the base repository when GitHub suggests the original Recordly project.

## Website and screenshots

The GitHub Pages site is a static page under `docs/`. Open [index.html](docs/index.html) in a browser to test it locally. The page uses relative asset paths so that it works at the repository URL. To check a link to a specific screen on a web server, add `?view=editor` or `?pose=blink#avatars`. The original images are also accessible without JavaScript.

Use the [synthetic screenshot modes](studio/README.md) for public examples. Keep account names, real keys, private recordings and personal avatars out of the images. Check both README languages, the narrow mobile layout, keyboard focus, enlarged images and the downloadable Miso file after a change. Confirm that download links point to the intended release before changing the preview notice.

## Maintainer guides

- [Build, verify, and publish a release](docs/maintainers/releasing.md)
- [Publish an in-app announcement](docs/maintainers/announcements.md)
- [Translate the interface and README](docs/maintainers/translation.md)

## License

RES Producer uses the GNU Affero General Public License v3.0 only (`AGPL-3.0-only`). Contributions follow the project license. The original OpenScreen notice is included in the [license file](LICENSE.md).
