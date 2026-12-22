# Groundloop

A music studio for Windows 10 and 11, written in Rust. Free and open source.

![Groundloop](docs/screens.png)

**[Download](https://brokenv0lt.github.io/groundloop/)** · [Every release](https://github.com/BrokenV0lt/groundloop/releases) · [Privacy](PRIVACY.md) · [Code signing policy](CODE_SIGNING.md)

## What it does
- Beat grid with step levels, piano roll with slides, a 64-track song view and a 32-track mixer with sends
- Loops that follow the tempo without changing pitch
- 140 built-in sounds, including 46 real instruments and 4 drum kits
- Jam: launch patterns and loops live in time, and record the performance into the song
- 20 effects, a synth, a sampler and VST3 plugins, with Surge XT, Dexed and Airwindows included
- Records microphones, audio interfaces (Windows audio or ASIO) and MIDI keyboards, with several takes to pick from; exports MP3, WAV, separate tracks and MIDI
- Themes, your own colors, wallpaper and app icons

## Is the download safe?
- Every release is built by GitHub from the source here, not on someone's PC.
- Each installer is scanned with Microsoft Defender and tested on Windows before it's published.
- The app updates only from this repository, over HTTPS, and only installs a file whose SHA-256 matches.
- To check a download yourself: `gh attestation verify Groundloop-Setup-X.Y.Z.exe --repo BrokenV0lt/groundloop`

## Build it
On Ubuntu 24.04 with Rust 1.97:
```sh
sudo apt install mingw-w64 nsis libasound2-dev pkg-config libclang-dev
rustup target add x86_64-pc-windows-gnu
cargo test --profile fast
cargo build --release --target x86_64-pc-windows-gnu
tools/plugins.sh
cp target/x86_64-pc-windows-gnu/release/groundloop.exe installer/Groundloop.exe
cd installer && LC_ALL=C.UTF-8 makensis -DVERSION=X.Y.Z setup.nsi
```

## Release a version
1. Change the version in `Cargo.toml` and `assets/app.rc`, and add its notes at the top of `history.json`.
2. Push to `main`. GitHub sees the new version number, builds, scans and tests it, and publishes it only if everything passes. Installed copies then offer the update.

## Licenses
Groundloop is under the [MIT License](LICENSE). The included plugins are separate programs under the GNU GPL version 3; see [where to get their source](installer/Where%20to%20get%20the%20source.txt). Real instruments come from Fluid R3 GM by Frank Wen (MIT). MP3s are made with LAME (LGPL) and loops are fitted with Signalsmith Stretch (MIT). Fonts are Inter and Chakra Petch (SIL OFL 1.1). All notices are in [installer/Licenses.txt](installer/Licenses.txt).

VST and ASIO are trademarks of Steinberg Media Technologies GmbH.
