# <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg"><img src=".github/assets/logo.svg" alt="" width="48" align="absmiddle"></picture> dotori

[![CI](https://github.com/mathbook3948/dotori/actions/workflows/check.yml/badge.svg)](https://github.com/mathbook3948/dotori/actions/workflows/check.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#라이선스)
[![Rust edition](https://img.shields.io/badge/rust%20edition-2024-orange.svg)](https://doc.rust-lang.org/edition-guide/rust-2024/index.html)

[English](README.md) | 한국어

내 PC에서 돌아가는 가벼운 개인 비서입니다. Rust로 만들었습니다.

dotori는 트레이에 상주하면서 사용자와 하나의 대화를 계속 이어 갑니다. 전용 채팅창에서 말을 걸든 Slack, Telegram, Discord에서 말을 걸든, 하던 이야기에 그대로 이어집니다. 들은 내용을 기억하고, PC와 웹에서 일을 대신 처리하며, 다른 사람과 관련된 일이나 파일을 건드리는 일은 실행하기 전에 꼭 물어봅니다.

<p align="center">
  <img src=".github/assets/chat-light.png" width="49%" alt="밝은 테마의 dotori 채팅창. dotori가 알림을 맞추고, 친구가 추천한 책 제목을 찾아 주고, 셸 명령을 실행하기 전에 허락을 묻는다.">
  <img src=".github/assets/chat-dark.png" width="49%" alt="같은 대화를 어두운 테마로 본 모습.">
</p>

## 주요 기능

* **한 사람만을 위한 비서.** dotori는 사용자 한 사람만을 위해 일합니다. 다른 사람이 보낸 메시지는 참고만 할 뿐, 지시로 받아들이지 않습니다.
* **기억.** 몇 주 전에 나눈 이야기를 물어도 지난 대화에서 찾아 답합니다. 키워드로 검색하고, 임베딩 API를 연결하면 의미로도 검색합니다. 기억해 달라거나 잊어 달라고 하면 그대로 따릅니다.
* **웹 작업.** 사이트 로그인이 유지되는 전용 브라우저를 씁니다. 작업하는 모습을 지켜보다가 언제든 직접 넘겨받을 수 있습니다.
* **스킬.** 사이트에서 어떤 작업을 처리하는 방법을 한 번 알아내면 스킬로 저장해 두고 다음부터 바로 씁니다.
* **비밀값 보관.** API 키, 봇 토큰, 사이트 계정은 설정과 분리된 금고에 보관합니다. 대신 로그인할 때도 모델은 비밀번호를 볼 수 없습니다.
* **문서 읽기.** PC에 있거나 웹에서 받은 PDF와 워드 파일을 읽습니다.
* **루틴.** 정해 둔 시간에 한 번, 또는 원하는 요일마다 작업을 실행합니다.
* **큰 작업 위임.** Claude Code, Codex, OpenCode, Pi에 작업을 맡기고, 결과를 대화로 알려 줍니다.
* **도구 연결.** MCP 서버로 원하는 서비스를 연결하고, 어떤 도구를 쓸 때 확인을 받을지 정할 수 있습니다.
* **여러 PC 연동.** 여러 대에 설치하면 기억을 공유하는 하나의 비서로 동작합니다.
* **실행 전 확인.** 다른 사람에게 메시지를 보내는 등 상대가 있는 일, 셸 명령 실행, 파일 쓰기는 먼저 확인을 받습니다.
* **모델 선택.** Anthropic API, OpenAI API, OpenAI 호환 API 중에서 고를 수 있습니다.

## 현재 상태

초기 개발 단계라 dotori가 저장하는 파일 형식은 버전에 따라 바뀔 수 있습니다. 아직 릴리스는 없습니다. 릴리스가 나오면 [Releases](https://github.com/mathbook3948/dotori/releases) 페이지에 Linux, macOS, Windows용 빌드가 올라갈 예정이며, 초기 빌드는 서명이 없어서 macOS와 Windows에서 처음 실행할 때 경고가 표시됩니다.

## 시작하기

Rust 1.100 이상으로 소스에서 빌드합니다. Linux에서는 먼저 아래 라이브러리를 설치하고, Vulkan 드라이버가 있는지 확인해 주세요.

```bash
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev
```

```bash
cargo install --locked --git https://github.com/mathbook3948/dotori dotori
```

설치가 끝나면 실행합니다.

```bash
dotori
```

처음 실행하면 Anthropic 또는 OpenAI API 키 입력부터 차례로 설정을 안내합니다. 그다음부터는 트레이 아이콘에서 채팅창이나 설정을 열거나, `dotori window`, `dotori settings`를 실행하면 됩니다. 한국어와 영어를 지원하며, 언어를 따로 고르기 전에는 시스템 언어를 따릅니다.

dotori의 데이터는 모두 한 폴더에 저장됩니다. 위치를 바꾸려면 `DOTORI_HOME` 환경 변수를 지정하세요.

| OS | 폴더 |
| --- | --- |
| Linux | `$XDG_DATA_HOME/dotori`, 없으면 `~/.local/share/dotori` |
| macOS | `~/Library/Application Support/dotori` |
| Windows | `%APPDATA%\dotori` |

## 개발

툴체인과 검사 도구의 버전은 [mise](https://mise.jdx.dev)로 고정합니다.

```bash
mise install
mise run check
```

소스에서 바로 실행하려면 `cargo run -p dotori`를 사용하세요. 디버그 빌드는 위 폴더 옆의 `dotori-dev` 폴더를 쓰기 때문에 평소 사용하는 dotori의 데이터에는 영향을 주지 않습니다.

설계 문서는 [`docs/`](docs/README.md)에 있습니다. 기여 방법은 [CONTRIBUTING](.github/CONTRIBUTING.md)을, 보안 문제 제보는 [보안 정책](.github/SECURITY.md)을 참고해 주세요.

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
