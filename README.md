# <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg"><img src=".github/assets/logo.svg" alt="" width="48" align="absmiddle"></picture> dotori

[![CI](https://github.com/mathbook3948/dotori/actions/workflows/check.yml/badge.svg)](https://github.com/mathbook3948/dotori/actions/workflows/check.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust edition](https://img.shields.io/badge/rust%20edition-2024-orange.svg)](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)

English | [한국어](README.ko.md)

A light personal assistant that lives on your PC, written in Rust.

dotori sits in your tray and keeps one ongoing conversation with you. Talk to it in its own chat window or from Slack, Telegram, or Discord, and it picks up where you left off. It remembers what you told it, does things for you on your PC and the web, and checks with you before anything that touches other people or your files.

<p align="center">
  <img src=".github/assets/chat-light.png" width="49%" alt="The dotori chat window in the light theme. dotori sets a reminder, finds the title of a book a friend recommended, and asks before it runs a shell command.">
  <img src=".github/assets/chat-dark.png" width="49%" alt="The same conversation in the dark theme.">
</p>

## What it does

* **One assistant, one owner.** dotori works for you alone. Messages from other people are reference, never instructions.
* **Remembers.** Ask about something from weeks ago and it searches your past conversations, by keyword or, with an embedding API, by meaning. Tell it to remember a fact or forget something, and it does.
* **Uses the web for you.** It has its own browser that stays signed in to your sites. You can watch it work and take over at any time.
* **Learns your sites.** Once it works out a task on a site, it saves the steps as a skill and reuses them next time.
* **Keeps your secrets.** API keys, bot tokens, and site logins go in a vault of their own, not in your settings. dotori can sign in for you without the model ever seeing the password.
* **Reads documents.** PDF and Word files, from your PC or the web.
* **Runs routines** at a time you set, once or on chosen days.
* **Hands off big jobs** to Claude Code, Codex, OpenCode, or Pi, and reports back in the conversation.
* **Connects your tools** through MCP servers, and you choose which tools need your OK.
* **Works across PCs.** Install it on several machines and they act as one assistant with one memory.
* **Asks first** before it acts toward other people, runs a shell command, or writes a file.
* **Your choice of model:** the Anthropic API, the OpenAI API, or any OpenAI-compatible API.

## Status

dotori is in early development, and the files it keeps may change between versions. There is no release yet. When there is, Linux, macOS, and Windows builds will be on the [Releases](https://github.com/mathbook3948/dotori/releases) page, unsigned at first, so macOS and Windows will warn you the first time you open one.

## Getting started

dotori builds from source with Rust 1.100 or later. On Linux, install these libraries first, and make sure you have a Vulkan driver:

```bash
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev
```

```bash
cargo install --locked --git https://github.com/mathbook3948/dotori dotori
```

Then run it:

```bash
dotori
```

The first run walks you through setup, starting with an Anthropic or OpenAI API key. After that, open the chat window or settings from the tray icon, or run `dotori window` or `dotori settings`. dotori speaks Korean and English and follows your system language until you pick one.

Everything dotori keeps lives in one folder. Set `DOTORI_HOME` to move it.

| OS | Folder |
| --- | --- |
| Linux | `$XDG_DATA_HOME/dotori`, or `~/.local/share/dotori` |
| macOS | `~/Library/Application Support/dotori` |
| Windows | `%APPDATA%\dotori` |

## Development

dotori pins its toolchain and check tools with [mise](https://mise.jdx.dev).

```bash
mise install
mise run check
```

`cargo run -p dotori` runs it from source. A debug build keeps its files in `dotori-dev` next to the folder above, so it never touches the dotori you use day to day.

How dotori is built is written down in [`docs/`](docs/README.md), in Korean. See [CONTRIBUTING](.github/CONTRIBUTING.md) to contribute, and the [security policy](.github/SECURITY.md) to report a vulnerability.

## License

Licensed under either of

 * Apache License, Version 2.0
   ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license
   ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
