# Contributing to Record By Me

File bugs and feature requests in this fork. Include the app version and, for recording issues, whether the problem occurs in the original recording, editor preview, or export. [Record By Me issues](https://github.com/cplymill/recordbyme/issues)

## Develop on Windows

Use Node.js 22 and npm. To rebuild the Windows native helpers, install Visual Studio Build Tools with Desktop development with C++, a Windows SDK, and CMake. Clone your fork with `git clone https://github.com/YOUR-USERNAME/recordbyme.git`, enter the directory, and create a topic branch from the current default branch.

```sh
npm ci
npm run dev
```

Run these checks before submitting changes. For recording, audio, or export changes, describe what you tried in the running app and which results you observed.

```sh
npx tsc --noEmit
npm run lint
npm run i18n:check
npm test
```

Push the topic branch and open a PR against the default branch of [cplymill/recordbyme](https://github.com/cplymill/recordbyme). Check the base repository when GitHub suggests the original Recordly project.

## Maintainer guides

- [Build, verify, and publish a release](docs/maintainers/releasing.md)
- [Publish an in-app announcement](docs/maintainers/announcements.md)
- [Translate the interface and README](docs/maintainers/translation.md)

## License

Record By Me uses the GNU Affero General Public License v3.0 only (`AGPL-3.0-only`). Contributions follow the project license. The original OpenScreen notice is included in the [license file](LICENSE.md).
