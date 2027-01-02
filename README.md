# <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg"><img src=".github/assets/logo.svg" alt="" width="48" align="absmiddle"></picture> dotori

[![CI](https://github.com/mathbook3948/dotori/actions/workflows/check.yml/badge.svg)](https://github.com/mathbook3948/dotori/actions/workflows/check.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

English | [한국어](README.ko.md)

A personal assistant that remembers what you tell it and gets things done for you.

Talk to it in its chat window or from Slack, Telegram, or Discord, and it picks up the same conversation. It remembers what you tell it, gets things done on your PC and the web, does what is safe on its own, and holds back from anything that could do harm.

<p align="center">
  <img src=".github/assets/demo.webp" width="800" alt="dotori at work. Two jobs go to two channels at once, a phone asks the office PC for a weekly report, and a rain alert comes at 7 am to someone who bikes to work.">
</p>

## Getting started

Download the file for your system from [Releases](https://github.com/mathbook3948/dotori/releases). dotori isn't signed yet, so your system asks once before the first run:

* **Windows:** run the installer (`dotori-…-setup.exe`). If SmartScreen stops it, click **More info**, then **Run anyway**. It installs for your account without admin rights and adds dotori to the Start menu.
* **macOS:** open the `.dmg`, drag `dotori` to Applications, and open it from there. If macOS blocks it, go to **System Settings → Privacy & Security** and click **Open Anyway**.
* **Linux:** on Debian or Ubuntu, install the `.deb` with `sudo apt install ./<file>.deb`. Elsewhere, unpack the `.tar.gz` and run `./dotori`. It needs glibc 2.35 or later, as in Ubuntu 22.04, and a Vulkan driver.
* **Linux server without a desktop:** install the `.deb` with `linux-server` in its name, or unpack that `.tar.gz`. Then run `dotori join` and paste the code from **Settings → Devices** on a PC that already runs dotori. The server keeps dotori running while your PCs are off, and you talk to it from your phone or another PC. `dotori update` installs a new version. On Ubuntu 23.10 or later, install Google Chrome too if dotori should use a browser. `dotori join` shows the command.

The first run walks you through setup, starting with a key for the Anthropic API, the OpenAI API, or any OpenAI-compatible API. After that, dotori is in your tray.

## Building from source

With Rust 1.100 or later (on Linux, `libasound2-dev`, `libfontconfig-dev`, `libxkbcommon-dev` and `libxkbcommon-x11-dev` first):

```bash
cargo install --locked --git https://github.com/mathbook3948/dotori dotori
```

To work on dotori, see [CONTRIBUTING](.github/CONTRIBUTING.md). The main decisions are written down in [`docs/`](docs/README.md), in Korean.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
