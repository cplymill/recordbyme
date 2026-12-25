# Releasing RES Producer

## Native Windows 2.x

The Rust package version in `studio/Cargo.toml` determines the installer name. Use the [native build instructions](../../studio/README.md) or the Windows job in [Build RES Producer](../../.github/workflows/build.yml). The build produces a single Windows installer and a separate developer source archive. This workflow creates build artifacts without publishing a release.

1. Confirm the source revision, Cargo lockfile, third-party notices, matching source archive and Windows installer all belong to the intended release. Run the packaged verification. Check that setup contains no separate media binaries. Test a fresh install, an upgrade from native preview 1, a new project, editing an older project saved under a new name, a short local recording and uninstall in a disposable Windows account.
2. Verify the checksum and check the actual signing status of the final installer. The local preview installer is unsigned. Its manifest is located at the end of the file. Appending a signature without updating and retesting the package reader can break verification.
3. For an approved native Windows-only publication, use the tag `v<version>`, the exact marker `<!-- release-scope: windows-manual -->` in the release body and the matching prerelease status. Keep the filename `RESProducer-<version>-windows-x64.exe`. Publish corresponding source and required notices. To support the update check in native preview 5 and earlier, upload the identical installer under the earlier name `RecordByMe-<version>-windows-x64.exe` as a compatibility alias. Verify both downloads have the same digest. End users run just one copy. The older all-platform publisher uses the previous desktop project's version and build chain.
4. Confirm that the release API lists the uploaded installer with a SHA-256 digest. Check the app's **About and updates** panel on an earlier native version. Preview releases are visible only when previews are enabled. The native downloader verifies the exact installer, leaves it for manual launch and does not consume Electron update metadata.

## Older desktop releases

Version 1.6.0 shipped a Windows x64 installer, its blockmap, and `latest.yml`. The installer was unsigned. Check the assets and signing status for the version you are documenting. [Release history](https://github.com/cplymill/recordbyme/releases)

### Build and verify the legacy client on Windows x64

1. On Windows x64, check out the intended release commit. Confirm that the version in `package.json` and the root package in `package-lock.json` match the intended Git tag without its leading `v`. Use the [development prerequisites and checks](../../CONTRIBUTING.md).
2. Run these commands from the repository root. The smoke check verifies the unpacked application's helpers and invokes its bundled FFmpeg.

   ```powershell
   npm ci
   npm run build:win -- --publish never
   npm run smoke:packaged-binaries
   ```

3. Identify this version's files in `release/`, which may also hold older installers. Check the installer signature and SHA-256. Verify that the updater metadata names the same version and installer.

   ```powershell
   $releaseVersion = (Get-Content -Raw package.json | ConvertFrom-Json).version
   $installer = "release/RecordByMe-$releaseVersion-windows-x64.exe"
   Get-AuthenticodeSignature -LiteralPath $installer | Select-Object Status, SignerCertificate
   Get-FileHash -Algorithm SHA256 -LiteralPath $installer
   Get-Item -LiteralPath "$installer.blockmap"
   Get-Content -LiteralPath release/latest.yml
   ```

4. Run the installer on a Windows test machine. Record a short clip with system and microphone audio, add a voice-over, save and reopen the project, and export an MP4. Listen to the same passage in the preview and the exported file.

## Publish a verified Windows build

1. Push a `vX.Y.Z` tag for the verified commit and create a **draft** GitHub release for that existing tag. Include the changes, tested platform, signature result, and installer SHA-256 in the notes.
2. For a manually built Windows-only release, include the exact marker `<!-- release-scope: windows-manual -->` in the draft body. It skips the all-platform CI build on publication. The maintainer supplies and verifies the Windows assets.
3. Upload the installer, its matching `.exe.blockmap`, and `latest.yml` from the same build. Publish after checking all three filenames and the tag. Download the public installer and compare its SHA-256 with the recorded value. Check the published update metadata as well.

## Multi-platform automation

The [Publish Release workflow](../../.github/workflows/release.yml) handles published releases without the manual Windows marker. A stable CI release targets Windows x64, Linux AppImage, and macOS x64 and arm64. The workflow also accepts manual dispatch for an existing tag. Use its `all` scope for stable releases and review its beta metadata requirements for prereleases.

Windows CI uses `WINDOWS_SIGNING_CERTIFICATE_P12_BASE64` and `WINDOWS_SIGNING_CERTIFICATE_PASSWORD` when both secrets are available. Inspect the resulting installer before describing it as signed. macOS signing and notarization require `APPLE_SIGNING_CERTIFICATE_P12_BASE64`, `APPLE_SIGNING_CERTIFICATE_PASSWORD`, `APPLE_ID`, `APPLE_APP_SPECIFIC_PASSWORD`, and `APPLE_TEAM_ID`. The pipeline produces DMGs, updater ZIPs, and merged macOS metadata.

Advertise an additional platform once its artifacts are published and tested on that platform. The [Homebrew workflow](../../.github/workflows/homebrew-tap.yml) needs both published DMGs and `HOMEBREW_TAP_TOKEN`. Its optional settings are `HOMEBREW_TAP_REPO` and `HOMEBREW_TAP_AUTO_MERGE`.
