<div align="center">

<img src="logo/Logo_banner.png" alt="TZip" width="360" />

### A fast, secure, cross-platform archiver that runs entirely on your machine

Written in **Rust** · **Tauri 2 + React** desktop app · One shared core for library, CLI and GUI

[![CI](https://github.com/TinyActive/tzip/actions/workflows/ci.yml/badge.svg)](https://github.com/TinyActive/tzip/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/TinyActive/tzip?label=release)](https://github.com/TinyActive/tzip/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.85%2B-orange?logo=rust)
![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-lightgrey)

[Tiếng Việt](README.md) · **English**

[Download](https://github.com/TinyActive/tzip/releases/latest) ·
[Install](#installation) ·
[Features](#features) ·
[CLI](#command-line-cli) ·
[Documentation](#documentation) ·
[Contributing](#contributing)

</div>

---

## Overview

**TZip** is a modern compression and extraction toolkit for both end users and developers. It combines a lightweight desktop app, a full-featured command-line tool and a thoroughly tested Rust library, all built on **a single shared core** so behavior stays consistent no matter how you use it.

What sets TZip apart:

- **Secure by default.** Every archive is treated as untrusted input: path traversal / Zip Slip, absolute paths, UNC paths, Windows device names, malicious symlinks and archive bombs (limits on size, entry count, depth and compression ratio) are all blocked.
- **Fully private.** Everything runs locally: no telemetry, no accounts, and no files or passwords ever leave your machine.
- **High performance.** Streaming I/O means files are never loaded into RAM in full, and the native **`.tzip`** format compresses and extracts in parallel across all CPU cores.
- **Familiar workflow.** Drag and drop, browse archive contents without extracting, a WinRAR-style context menu, real-time progress, and every task can be cancelled.
- **Cross-platform.** Windows, macOS and Linux, with installers, `deb`/`rpm` packages, an AppImage and self-updating apt/rpm repositories.

### Components

| Component | Description |
|---|---|
| `archive-core` | Rust library: create, list, test and safely extract archives |
| `tzip` (`archive-cli`) | Command-line tool built on `archive-core` |
| **TZip** / `tzip-desktop` (`archive-desktop` + `apps/desktop-ui`) | Tauri 2 + React/TypeScript desktop app (Vietnamese by default, English available) |
| `archive-shell` | OS integration: context menu, file associations, registering the `tzip` command on `PATH` |

### Desktop interface

<p align="center"><img src="image/image.png" alt="TZip desktop interface" width="900" /></p>

> The desktop UI is Vietnamese by default; English is available in the app.

## Table of contents

- [Installation](#installation)
- [Features](#features)
- [Supported formats](#supported-formats)
- [Platform support](#platform-support)
- [Quick start](#quick-start)
- [Command line (CLI)](#command-line-cli)
- [Security](#security)
- [Building from source](#building-from-source)
- [Documentation](#documentation)
- [Contributing](#contributing)
- [Known limitations](#known-limitations)
- [License](#license)

## Installation

New builds are produced and published **automatically** whenever the source changes. Always grab the latest from [Releases](https://github.com/TinyActive/tzip/releases/latest). Linux package repository page: <https://tinyactive.github.io/tzip/>.

| Platform | Quick install |
|---|---|
| Windows | `TZip_<version>_x64-setup.exe` (no admin rights needed) or `.msi` |
| macOS | `TZip_<version>_universal.dmg` (Intel and Apple Silicon) |
| Debian / Ubuntu | apt repository (`amd64`, `arm64`) |
| Fedora | rpm repository (`x86_64`, `aarch64`) |
| Other Linux | `TZip_<version>_amd64.AppImage` |
| CLI only | `tzip-<version>-<os>-<arch>.tar.gz` or `cargo install --path crates/archive-cli` |

<details open>
<summary><b>Debian / Ubuntu (apt, amd64 and arm64)</b></summary>

Requires Ubuntu 22.04+ or Debian 12+ (needs `libwebkit2gtk-4.1`). Add the repository once, then install and update like any other package:

```bash
sudo install -d -m 0755 /etc/apt/keyrings
curl -fsSL https://tinyactive.github.io/tzip/tzip-archive-keyring.gpg | sudo tee /etc/apt/keyrings/tzip.gpg >/dev/null
echo "deb [signed-by=/etc/apt/keyrings/tzip.gpg] https://tinyactive.github.io/tzip/apt stable main" | sudo tee /etc/apt/sources.list.d/tzip.list
sudo apt update
sudo apt install tzip
```

The `deb ...` line can also be pasted into `/etc/apt/sources.list` (a dedicated file under `sources.list.d` is recommended). For the deb822 format, download [tzip.sources](https://tinyactive.github.io/tzip/apt/tzip.sources) into `/etc/apt/sources.list.d/`.

Update: `sudo apt update && sudo apt upgrade`. Remove: `sudo apt remove tzip` (and `sudo rm /etc/apt/sources.list.d/tzip.list /etc/apt/keyrings/tzip.gpg` to drop the repository).

</details>

<details>
<summary><b>Fedora (rpm, x86_64 and aarch64)</b></summary>

```bash
sudo curl -fsSL -o /etc/yum.repos.d/tzip.repo https://tinyactive.github.io/tzip/rpm/tzip.repo
sudo dnf install tzip
```

Update: `sudo dnf upgrade tzip`. Remove: `sudo dnf remove tzip`. The rpm package requires `webkit2gtk4.1`, so it targets current Fedora releases; RHEL/Rocky/Alma 9 do not ship that library and are **not supported**; openSUSE has not been tested.

</details>

> The `tzip` package (deb/rpm) installs both the GUI app (`tzip-desktop`, listed as "TZip" in your application menu) and the `tzip` command (`/usr/bin/tzip`).

<details>
<summary><b>Other Linux (AppImage)</b></summary>

Download `TZip_<version>_amd64.AppImage` from Releases, then:

```bash
chmod +x TZip_*.AppImage && ./TZip_*.AppImage
```

The AppImage bundles the `tzip` command. On first launch, TZip copies it to `~/.local/share/tzip/bin`, creates a `~/.local/bin/tzip` link and adds `~/.local/bin` to `PATH` in `~/.profile` (skipped if the deb/rpm package is installed). To register without opening the GUI: `./TZip_*.AppImage --cli-register`. Open a new terminal to use `tzip`.

</details>

<details>
<summary><b>Windows</b></summary>

Download `TZip_<version>_x64-setup.exe` (per-user install, no admin rights needed) or `TZip_<version>_x64_en-US.msi` from Releases. Both install `tzip.exe` next to the app and **add the install directory to `PATH`** automatically (NSIS: user `PATH`; MSI: machine `PATH`), so just open a **new terminal window** and run `tzip`. Uninstalling removes that `PATH` entry.

Portable build: `TZip_<version>_windows-x64-portable.zip` (`tzip-desktop.exe` + `tzip.exe`); run `tzip path install` to add its folder to your user `PATH`.

No Microsoft Visual C++ Redistributable is required (the CRT is statically linked into `tzip.exe` and `tzip-desktop.exe`). Windows may show a SmartScreen warning because releases are not code-signed yet: choose *More info -> Run anyway*.

</details>

<details>
<summary><b>macOS</b></summary>

Download `TZip_<version>_universal.dmg` (Intel and Apple Silicon) and drag TZip into Applications. Releases are not signed or notarized, so the first launch may be blocked: right-click the app -> *Open*, or run:

```bash
xattr -dr com.apple.quarantine /Applications/TZip.app
```

The `tzip` command lives at `TZip.app/Contents/MacOS/tzip`. On first launch, TZip creates a `~/.local/bin/tzip` link and adds `~/.local/bin` to `PATH` in `~/.zprofile` (no admin rights needed). To register without opening the GUI: `/Applications/TZip.app/Contents/MacOS/tzip path install`. Open a new terminal to use `tzip`. For shells other than zsh/bash (e.g. fish) you must add `~/.local/bin` to `PATH` yourself.

</details>

<details>
<summary><b>Command line only (<code>tzip</code>)</b></summary>

Download `tzip-<version>-<os>-<arch>.tar.gz` (or use the apt/rpm packages above), extract it and run `./tzip path install` to register the command for the current user (Windows: user `PATH`; macOS/Linux: `~/.local/bin` + your shell profile), or copy `tzip` into any directory on your `PATH`. You can also build from source: `cargo install --path crates/archive-cli`.

Managing the registration:

```bash
tzip path status      # will it be found in a new terminal?
tzip path uninstall   # remove it and do not re-register when the app starts
tzip path install     # register again (--force replaces a ~/.local/bin/tzip that isn't TZip's)
```

</details>

### Verifying downloads

Every release ships a `SHA256SUMS` file:

```bash
sha256sum -c SHA256SUMS --ignore-missing
```

The apt/rpm repositories are GPG-signed (the key fingerprint is shown on the repository page).

## Features

### Compress and extract

- Compress multiple files and folders via drag and drop or file dialogs; choose the format, compression level, destination, and whether to keep the root folder.
- Open an archive and browse its contents (name, original/compressed size, modification time, CRC, permissions) **without extracting**; search, sort and multi-select.
- Extract everything or just the selected entries; existing-file policy: ask / skip / overwrite / rename.
- Integrity testing (ZIP CRC, gzip/bzip2/xz/zstd checksums, full-stream read for TAR).
- Real-time progress (bytes, entries, speed, time remaining) and **cancellation** for every task.
- Streaming processing: files are never read fully into RAM.

### The high-performance `.tzip` format

- **Parallel** compression and extraction across multiple cores by default (for many files as well as a single large file).
- Automatic read-back verification of the archive before it is saved.
- Precise detection of corrupt blocks/files, while the rest of the archive can still be extracted.
- Password protection that also **encrypts file names**.

### Multi-volume archives

Split an archive into files of a chosen maximum size, then open, test or extract starting from any volume. Two conventions are supported:

- Raw split `.001`, `.002`… (compatible with 7-Zip and WinRAR; any format).
- Spanned ZIP `.z01`… `.zip` (compatible with WinZip; ZIP only).

Details: [docs/FORMATS.md](docs/FORMATS.md#archive-nhiều-phần-multi-volume) (Vietnamese).

### Encryption

- **AES-256** encrypted ZIP (create and extract).
- Legacy ZipCrypto ZIPs can be read, but TZip **never creates** ZipCrypto.
- `.tzip` uses XChaCha20-Poly1305 and BLAKE3.

### Operating system integration

- **Context menu** (WinRAR-style): regular files/folders show "Compress to .zip / .tar.gz / …" and "Add to archive…"; archives show "Extract here / to a same-name folder / to… / Test / Open with TZip". You choose which entries appear and whether they are grouped under a "TZip" submenu.
- **File associations**: double-click to open archives with TZip.
- **Automatic `tzip` command registration** on `PATH` during installation.

### Extraction safeguards

Blocks path traversal/Zip Slip, absolute/UNC/drive-letter paths, Windows device names, symlinks and archive bombs. See [Security](#security).

## Supported formats

| Format | Create | Read/extract | Notes |
|---|:-:|:-:|---|
| ZIP | Yes | Yes | Store/Deflate on create; also reads bzip2/zstd; AES-256 |
| **TZIP** (`.tzip`) | Yes | Yes | Native format: parallel multi-core compression/extraction by default, BLAKE3, read-back verification, XChaCha20-Poly1305 encryption; only TZip can open it. See [docs/TZIP.md](docs/TZIP.md) |
| TAR | Yes | Yes | |
| TAR.GZ / TGZ | Yes | Yes | |
| TAR.BZ2 / TBZ2 | Yes | Yes | |
| TAR.XZ / TXZ | Yes | Yes | |
| TAR.ZST | Yes | Yes | |
| GZ, BZ2, XZ, ZST | Yes | Yes | Single file (not a multi-file archive) |

**Not supported yet:** 7Z, RAR (including their `.part1.rar`/`.r00`/`.7z.001` volumes), recovery records (error correction) for TZIP, TAR encryption, restoring symlinks/hard links, and the context menu on macOS. See [docs/FORMATS.md](docs/FORMATS.md).

## Platform support

The code is written to run on Windows 10/11, Linux and macOS. Actual verification status (see [docs/BUILD.md](docs/BUILD.md)):

- **Windows 10/11 x64**: built, tested and the GUI exercised on the development machine (`x86_64-pc-windows-msvc` toolchain).
- **Linux, macOS**: `archive-core` and `archive-cli` pass `cargo check`/`clippy` for `x86_64-unknown-linux-gnu`. The CI workflow (`.github/workflows/ci.yml`) builds and tests on Ubuntu, Windows and macOS on every push to GitHub; see the CI badge above.
- Installers for Linux/macOS/Windows are built by the Release workflow and have **not been installed on real machines** beyond the CI environment. The Release workflow test-installs NSIS, MSI, dmg and AppImage on CI runners and runs `tzip --version` in a fresh terminal before publishing (`scripts/smoke-install-*`).

## Quick start

### Double-click to open (file associations)

The Windows installer registers TZip as the handler for `.tzip` files (per user, no admin rights). For the portable build or other file types, use the **Open with TZip** toolbar button (or the prompt bar shown the first time if `.tzip` isn't associated with TZip) to open a file-type picker (`.tzip`, `.zip`, `.tar.gz`…), then **Apply**; **Clear** a type to give it back to the previous program.

Windows does not let apps take over a file type the user previously assigned to another program (`UserChoice` protection). Those types are clearly flagged with an **Open Windows Settings** button (TZip's Default apps page) so you can confirm with one click.

### Context menu

Open the app → **Context menu** → pick the entries to show → **Apply** (**Remove** to uninstall). Equivalent CLI:

```bash
tzip shell install                                   # default entries, "TZip" submenu
tzip shell install --items extract_here,extract_folder,compress_zip --no-cascade --lang en
tzip shell status
tzip shell uninstall
```

Compress/extract entries run immediately, like WinRAR: select several files and "Compress to .zip" creates **one** archive containing all of them; "Extract here" prompts you when a file already exists; a password is requested for encrypted archives; the window closes by itself on completion if there were no errors or skipped entries.

- **Windows**: writes to `HKCU\Software\Classes` (no admin rights, and it does not change the default program for `.zip` etc.). On Windows 11 the entries appear under **"Show more options"** (Shift+F10); the new Windows 11 menu requires an MSIX/COM package and is not supported. The NSIS uninstaller removes these entries.
- **Linux**: Dolphin (service menu), Nemo (actions) and Nautilus (scripts) under `~/.local/share`. These file managers cannot hide the compress entries when an archive is selected.
- **macOS**: not supported yet.

## Command line (CLI)

```bash
# Create archives
tzip create --format zip --output backup.zip ./Documents ./Photos
tzip create --format tar.gz --compression normal --output backup.tar.gz ./data
tzip create --output backup.tzip ./Documents ./Photos              # parallel, self-verified after compression
tzip create --output logs.tzip --compression high ./logs           # High level: about the old Maximum ratio at a fraction of the time
tzip create --output big.tzip --threads 8 --block-size 8M ./data   # tune threads / block size
tzip create --output secret.tzip --password ./Documents            # encrypted (file names too)

# Multi-volume archives
tzip create --output backup.zip --volume-size 100M ./data          # backup.zip.001, .002… (7-Zip/WinRAR)
tzip create --output backup.zip -v 700M --volume-style zip ./data  # backup.z01… backup.zip (WinZip)

# List, extract, test
tzip list backup.zip
tzip extract backup.zip --output ./restored
tzip extract backup.zip.002 --output ./restored                    # any volume of the set
tzip extract backup.zip --output ./restored --include "docs/*"
tzip test backup.zip

# Single-file compression
tzip compress --format gz --input report.log --output report.log.gz
tzip decompress report.log.gz --output report.log

tzip formats                                                       # list supported formats
```

The installers (NSIS/MSI, dmg, AppImage, deb/rpm) register the `tzip` command automatically (see [Installation](#installation)); for the portable or tar.gz builds use `tzip path install`, or `cargo install --path crates/archive-cli`. The GUI app is `tzip-desktop` (or use the installer's "TZip" shortcut).

**Global options:** `--quiet`, `--json`, `--help`, `--version`. Passwords are **never** accepted as command-line arguments: use `--password` (hidden prompt) or `--password-env VAR`.

**For `.tzip`:** `--threads N` (default: number of CPU cores), `--block-size` (64K–64M), `--verify`/`--no-verify` (on by default for tzip); `extract`/`test` also accept `--threads`; `list` needs `--password` if the archive is encrypted.

**Overwrite behavior:** existing files are **not overwritten** by default. `create`/`compress`/`decompress` fail if the destination exists (use `--overwrite`); `extract` skips conflicting files and lists them (`--on-conflict skip|rename|overwrite|ask`).

**Exit codes:**

| Code | Meaning |
|:-:|---|
| `0` | Success |
| `1` | Error |
| `2` | Invalid usage / syntax |
| `3` | Completed, but some entries failed |
| `4` | Corrupt archive |
| `130` | Cancelled (Ctrl+C) |

## Security

TZip treats every archive as untrusted data. All extraction paths go through the same checks in `archive-core`:

- Path normalization and validation (`safe_path`): blocks `..`, absolute paths, UNC paths, drive letters and Windows device names.
- Symlinks, hard links and device files are never created from an archive (they are reported as skipped), and writes never go through an existing symlink in the destination.
- Archive-bomb limits: total size, entry count, directory depth and compression ratio.
- Passwords are held in a `Secret` type and are never logged or serialized.
- No telemetry and no network access during compression or extraction.

Threat model and limitations: [docs/SECURITY.md](docs/SECURITY.md) (Vietnamese).

## Building from source

Requirements: Rust 1.85+, Node.js (for the UI) and the system dependencies of [Tauri 2](https://v2.tauri.app/start/prerequisites/).

```bash
cargo test --workspace                       # core + CLI + desktop backend
cargo run -p archive-cli -- --help
cd apps/desktop-ui && npm ci && cd ../..     # UI
cd crates/archive-desktop && ../../apps/desktop-ui/node_modules/.bin/tauri build
```

Full guide, install/uninstall and packaging: [docs/BUILD.md](docs/BUILD.md).

### Architecture

```text
crates/
  archive-core/     Core: create / list / test / extract, .tzip format, multi-volume, safety limits
  archive-cli/      The `tzip` command
  archive-desktop/  Tauri 2 backend and packaging config (NSIS, MSI, dmg, AppImage, deb, rpm)
  archive-shell/    Context menu, file associations, PATH registration
  archive-shellext/ Windows Explorer context-menu handler (COM, Windows only)
apps/desktop-ui/    React + TypeScript UI (Vite)
docs/               Technical documentation
```

All archive logic lives in `archive-core`; the CLI, the Tauri backend and the UI are thin layers on top. See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Documentation

The in-depth documents in `docs/` are currently written in Vietnamese.

| Document | Contents |
|---|---|
| [docs/BUILD.md](docs/BUILD.md) | Building, testing, packaging, install/uninstall |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Architecture and crate responsibilities |
| [docs/FORMATS.md](docs/FORMATS.md) | Format matrix, compression levels, encryption, multi-volume |
| [docs/TZIP.md](docs/TZIP.md) | `.tzip` format specification |
| [docs/SECURITY.md](docs/SECURITY.md) | Security model and limitations |
| [docs/RELEASING.md](docs/RELEASING.md) | Automated release process |
| [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md) | Third-party libraries and licenses |
| [CHANGELOG.md](CHANGELOG.md) | Change history |

## Contributing

Contributions are welcome.

- Work on a `<type>/<slug>` branch (e.g. `feat/rpm-repo`), open a PR against `main`, and **squash merge**.
- Commits and **PR titles** follow [Conventional Commits](https://www.conventionalcommits.org/): `feat(ui): ...`, `fix(core): ...`, `docs: ...`; use `feat(core)!: ...` for breaking changes. Install the check hook with `bash scripts/setup-hooks.sh`.
- Versioning is **automatic**: once CI is green on `main`, the Release workflow computes the version from git tags (`feat` -> minor, other types -> patch, breaking -> major, non-conforming -> patch with a warning), builds every platform, creates the GitHub Release and updates the apt/rpm repositories. Do not edit versions in code.
- Before opening a PR, run the checks listed in [AGENTS.md](AGENTS.md) (`cargo fmt`, `cargo clippy`, `cargo test`, `npm run typecheck/lint/test`).

More detail, including how non-conforming commits are handled and the one-time maintainer setup: [CONTRIBUTING.md](CONTRIBUTING.md), [docs/RELEASING.md](docs/RELEASING.md).

## Known limitations

- ZIP modification times are written/read by TZip in UTC (the ZIP format stores no time zone); other tools may display a time-zone offset.
- The first release runs one task at a time in the GUI.
- TZip cannot defend against a local attacker racing to modify the destination directory itself during extraction; see the TOCTOU section in [docs/SECURITY.md](docs/SECURITY.md).
- Non-UTF-8 file names (Unix) are converted lossily to UTF-8 when compressing.

## License

Released under the [MIT License](LICENSE). Third-party libraries and licenses: [docs/THIRD_PARTY.md](docs/THIRD_PARTY.md).
