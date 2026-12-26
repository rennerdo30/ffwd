# Installing ffwd

Download from [Releases](https://github.com/rennerdo30/ffwd/releases).

## Windows

- **Setup:** run `ffwd-<version>-setup.exe`.
  - It installs per user to `%LOCALAPPDATA%\Programs\ffwd` without admin rights, and adds a Start menu entry and an Installed apps entry.
  - It does not change PATH or file types.
  - The installed copy updates itself.
- **Silent install:** `ffwd-<version>-setup.exe /S`.
- **Portable:** unpack `ffwd-<version>-windows-x64.zip` anywhere and run `ffwd.exe`. A portable copy reports updates but does not install them.
- **Uninstall:** Settings → Apps → Installed apps → ffwd, or `"%LOCALAPPDATA%\Programs\ffwd\uninstall.exe" /S`. Your settings in `%APPDATA%\ffwd` stay.

Builds are not signed yet, so SmartScreen warns on the first run (More info → Run anyway).

## macOS

- **Disk image (recommended):** open `ffwd-<version>-macos-arm64.dmg` and drag `ffwd.app` into `Applications` (or `~/Applications`).
- **Installer package:** run `ffwd-<version>-macos-arm64.pkg` to install into `/Applications` or `~/Applications`.
- **Portable zip / tarball:** unpack `ffwd-<version>-macos-arm64.zip` (for `ffwd.app`) or `ffwd-<version>-macos-aarch64.tar.gz` (bare CLI/GUI binary).
- **In-app updates:** a `ffwd.app` copy in `/Applications` or `~/Applications` updates itself in place from `ffwd-<version>-macos-arm64.zip` after verifying `SHA256SUMS.txt` and its bundle signature. Portable copies and copies outside `Applications` report updates with a link to the release page.
- **Unsigned builds:** until Apple Developer ID signing and notarization are enabled, the first start of an unsigned app needs right-click → Open (or System Settings → Privacy & Security → Open Anyway).
- **Uninstall:** move `ffwd.app` to the Trash. Your settings in `~/Library/Application Support/ffwd` stay.

## Linux

Unpack `ffwd-<version>-linux-x86_64.tar.gz` and run `ffwd`.
- Linux builds report updates with a link to the release page.

ffwd needs Git (`git` on PATH).

## From crates.io

With Rust 1.100 or newer, on any of the three systems:

```sh
cargo install --locked ffwd@<version>   # e.g. ffwd@0.2.0-beta.15
```

- While ffwd is in beta, name the version (the newest is on [crates.io](https://crates.io/crates/ffwd)); `cargo install` skips prereleases otherwise.
- A copy installed this way names the `cargo install` command when a new version is out.

## Verifying a download

`SHA256SUMS.txt` in each release lists every package:

```sh
sha256sum -c SHA256SUMS.txt --ignore-missing          # Linux
shasum -a 256 -c SHA256SUMS.txt --ignore-missing      # macOS
```

On Windows, compare it with `Get-FileHash .\ffwd-<version>-setup.exe`.
