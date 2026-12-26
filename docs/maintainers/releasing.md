# Releasing RES Producer

## Native Windows 2.x

The Rust package version in `studio/Cargo.toml` determines the installer name. Use the [native build instructions](../../studio/README.md) or the Windows job in [Build RES Producer](../../.github/workflows/build.yml). The build produces a single Windows installer and a separate developer source archive. This workflow creates build artifacts without publishing a release.

1. Confirm the source revision, Cargo lockfile, third-party notices, matching source archive and Windows installer all belong to the intended release. Run the packaged verification. Check that setup contains no separate media binaries. Test a fresh install, an upgrade from native preview 1, a new project, editing an older project saved under a new name, a short local recording and uninstall in a disposable Windows account.
2. Verify the checksum and check the actual signing status of the final installer. The local preview installer is unsigned. Its manifest is located at the end of the file. Appending a signature without updating and retesting the package reader can break verification.
3. For an approved native Windows-only publication, use the tag `v<version>`, and the matching prerelease status. Keep the filename `RESProducer-<version>-windows-x64.exe`. Publish corresponding source and required notices. Publish a single installer. Previews through 7 validate the old repository path, so an alias cannot restore their update checks. Users of those versions need to install Preview 8 or later manually once.
4. Confirm that the release API lists the uploaded installer with a SHA-256 digest. Compare the download URL with the repository in `studio/Cargo.toml`. Check **About and updates** on Preview 8 or later. Preview releases are visible only when previews are enabled. The native downloader verifies the installer and leaves it for manual launch.
