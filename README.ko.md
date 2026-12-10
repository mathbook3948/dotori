# <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg"><img src=".github/assets/logo.svg" alt="" width="48" align="absmiddle"></picture> dotori

[![CI](https://github.com/mathbook3948/dotori/actions/workflows/check.yml/badge.svg)](https://github.com/mathbook3948/dotori/actions/workflows/check.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#라이선스)
[![Rust edition](https://img.shields.io/badge/rust%20edition-2024-orange.svg)](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)

[English](README.md) | 한국어

내 PC에 사는 가벼운 개인 비서. Rust로 만들었습니다.

dotori는 트레이에 머물며 나와 대화 하나를 계속 이어 갑니다. 전용 채팅창에서 말해도, Slack, Telegram, Discord에서 말해도 하던 이야기에 그대로 이어집니다. 들은 것은 기억해 두고, PC와 웹에서 대신 일을 하고, 다른 사람이나 내 파일에 손대는 일은 먼저 물어봅니다.

<p align="center">
  <img src=".github/assets/chat-light.png" width="49%" alt="밝은 테마의 dotori 채팅창. dotori가 알림을 맞추고, 친구가 추천한 책 제목을 찾아 주고, 셸 명령을 실행하기 전에 허락을 묻는다.">
  <img src=".github/assets/chat-dark.png" width="49%" alt="같은 대화를 어두운 테마로 본 모습.">
</p>

## 할 수 있는 일

* **나만의 비서.** dotori는 주인 한 사람을 위해 일합니다. 다른 사람이 보낸 말은 참고만 하고 지시로 받지 않습니다.
* **기억.** 몇 주 전에 한 얘기를 물어도 지난 대화에서 찾아 답합니다. 키워드로 찾고, 임베딩 API가 있으면 뜻으로도 찾습니다. 기억해 달라거나 잊어 달라고 하면 그대로 합니다.
* **웹 작업.** 사이트에 로그인된 채로 유지되는 자기 브라우저가 있습니다. 일하는 모습을 지켜보다가 언제든 직접 넘겨받을 수 있습니다.
* **문서 읽기.** PC나 웹에 있는 PDF와 워드 파일을 읽습니다.
* **루틴.** 정한 시간에 한 번, 또는 고른 요일마다 일을 합니다.
* **큰 일 맡기기.** Claude Code, Codex, OpenCode, Pi에 일을 넘기고 결과를 대화로 알려 줍니다.
* **도구 연결.** MCP 서버로 쓰던 서비스를 붙이고, 어떤 도구를 쓸 때 확인받을지 고를 수 있습니다.
* **여러 PC에서 하나로.** 여러 대에 설치하면 기억을 함께 쓰는 비서 하나로 움직입니다.
* **먼저 묻기.** 다른 사람에게 무언가를 하거나, 셸 명령을 실행하거나, 파일을 쓰기 전에는 꼭 확인받습니다.
* **모델 선택.** Anthropic API, OpenAI API, OpenAI 호환 API 중에서 고릅니다.

## 상태

아직 초기 개발 단계입니다. 릴리스는 없고, dotori가 남기는 파일 형식은 버전에 따라 바뀔 수 있습니다.

## 시작하기

Rust 1.100 이상으로 소스에서 빌드합니다. Linux에서는 아래 라이브러리를 먼저 설치하고, Vulkan 드라이버가 있는지 확인하세요.

```bash
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev
```

```bash
cargo install --locked --git https://github.com/mathbook3948/dotori dotori
```

태그를 단 버전은 [Releases](https://github.com/mathbook3948/dotori/releases)에서 Linux, macOS, Windows용 빌드도 받을 수 있습니다. 아직 서명하지 않아서 macOS와 Windows에서는 처음 열 때 경고가 뜹니다.

설치했으면 실행합니다.

```bash
dotori
```

처음 실행하면 Anthropic이나 OpenAI API 키를 넣는 것부터 설정을 안내합니다. 그다음부터는 트레이 아이콘에서 채팅창이나 설정을 열거나, `dotori window`, `dotori settings`를 실행하면 됩니다. 한국어와 영어를 지원하고, 따로 고르기 전에는 시스템 언어를 따릅니다.

dotori가 남기는 것은 모두 폴더 하나에 있습니다. 위치를 바꾸려면 `DOTORI_HOME`을 지정하세요.

| OS | 폴더 |
| --- | --- |
| Linux | `$XDG_DATA_HOME/dotori`, 없으면 `~/.local/share/dotori` |
| macOS | `~/Library/Application Support/dotori` |
| Windows | `%APPDATA%\dotori` |

## 개발

툴체인과 검사 도구 버전은 [mise](https://mise.jdx.dev)로 고정합니다.

```bash
mise install
mise run check
```

`cargo run -p dotori`로 소스에서 바로 실행할 수 있습니다. 디버그 빌드는 위 폴더 옆의 `dotori-dev`를 쓰기 때문에 평소 쓰는 dotori에는 손대지 않습니다.

dotori가 어떻게 만들어졌는지는 [`docs/`](docs/README.md)에 있습니다. 기여 방법은 [CONTRIBUTING](.github/CONTRIBUTING.md), 보안 문제 제보는 [보안 정책](.github/SECURITY.md)을 보세요.

## 라이선스

Licensed under either of

 * Apache License, Version 2.0
   ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license
   ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

### 기여

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
