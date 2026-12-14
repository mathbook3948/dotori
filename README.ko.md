# <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg"><img src=".github/assets/logo.svg" alt="" width="48" align="absmiddle"></picture> dotori

[![CI](https://github.com/mathbook3948/dotori/actions/workflows/check.yml/badge.svg)](https://github.com/mathbook3948/dotori/actions/workflows/check.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#라이선스)

[English](README.md) | 한국어

트레이에 상주하는 개인 비서입니다.

전용 채팅창에서 말을 걸든 Slack, Telegram, Discord에서 말을 걸든 같은 대화로 이어집니다. 들은 내용을 기억하고, PC와 웹에서 일을 대신 처리하며, 파일을 건드리거나 다른 사람과 관련된 일은 먼저 물어봅니다.

<p align="center">
  <img src=".github/assets/chat-light.png" width="49%" alt="밝은 테마의 dotori 채팅창. dotori가 알림을 맞추고, 친구가 추천한 책 제목을 찾아 주고, 셸 명령을 실행하기 전에 허락을 묻는다.">
  <img src=".github/assets/chat-dark.png" width="49%" alt="같은 대화를 어두운 테마로 본 모습.">
</p>

## 시작하기

[Releases](https://github.com/mathbook3948/dotori/releases)에서 운영체제에 맞는 파일을 받아 압축을 풉니다. 아직 서명하지 않은 앱이라 처음 한 번은 운영체제가 실행을 막습니다.

* **Windows:** `dotori.exe`를 실행합니다. SmartScreen이 막으면 **추가 정보**를 누른 뒤 **실행**을 누릅니다.
* **macOS:** `dotori.app`을 응용 프로그램 폴더로 옮기고 엽니다. 막히면 **시스템 설정 → 개인정보 보호 및 보안**에서 **그래도 열기**를 누릅니다.
* **Linux:** `./dotori`를 실행합니다. Ubuntu 22.04 이상(glibc 2.35 이상)과 Vulkan 드라이버가 필요합니다.

처음 실행하면 설정을 안내합니다. Anthropic API, OpenAI API, 또는 OpenAI 호환 API 키부터 넣으면 됩니다. 그 뒤로는 트레이에서 dotori를 열 수 있습니다.

아직 초기 단계라 디스크에 저장하는 형식이 버전마다 바뀔 수 있습니다.

## 소스에서 빌드하기

Rust 1.100 이상이 필요합니다. Linux에서는 먼저 `libxkbcommon-dev`와 `libxkbcommon-x11-dev`를 설치합니다.

```bash
cargo install --locked --git https://github.com/mathbook3948/dotori dotori
```

개발에 참여하려면 [CONTRIBUTING](.github/CONTRIBUTING.md)을 보세요. 내부 동작은 [`docs/`](docs/README.md)에 정리되어 있습니다.

## 라이선스

[Apache License 2.0](LICENSE-APACHE) 또는 [MIT 라이선스](LICENSE-MIT) 중 하나를 골라 사용할 수 있습니다.

명시적으로 달리 밝히지 않는 한, Apache-2.0 라이선스에 정의된 대로 이 프로젝트에 포함되도록 제출한 기여는 추가 조건 없이 위의 두 라이선스로 이중 라이선스됩니다.
