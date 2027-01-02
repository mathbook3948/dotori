# <picture><source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.svg"><img src=".github/assets/logo.svg" alt="" width="48" align="absmiddle"></picture> dotori

[![CI](https://github.com/mathbook3948/dotori/actions/workflows/check.yml/badge.svg)](https://github.com/mathbook3948/dotori/actions/workflows/check.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#라이선스)

[English](README.md) | 한국어

말해 준 것을 기억하고 일을 대신 해 주는 개인 비서입니다.

전용 대화창에서 말을 걸든 Slack, Telegram, Discord에서 말을 걸든 같은 대화로 이어집니다. 들은 내용은 기억해 두고 PC와 웹에서 할 일을 대신 처리합니다. 안전한 일은 알아서 하고, 위험할 수 있는 일은 함부로 하지 않습니다.

<p align="center">
  <img src=".github/assets/demo.ko.webp" width="800" alt="dotori가 일하는 모습. 두 가지 일을 채널 두 개에 나눠 맡기고, 폰으로 회사 PC에 주간 보고서를 부탁하고, 자전거로 출근하는 사람에게 아침 7시에 비 소식을 먼저 알린다.">
</p>

## 시작하기

[Releases](https://github.com/mathbook3948/dotori/releases)에서 운영체제에 맞는 파일을 받습니다. 아직 서명하지 않은 앱이라 처음 한 번은 운영체제가 실행을 막습니다.

* **Windows:** 설치 파일(`dotori-…-setup.exe`)을 실행합니다. SmartScreen이 막으면 **추가 정보**를 누른 뒤 **실행**을 누릅니다. 관리자 권한 없이 내 계정에 설치되고 시작 메뉴에 추가됩니다.
* **macOS:** `.dmg`를 열어 `dotori`를 응용 프로그램 폴더로 끌어 놓은 뒤 엽니다. 막히면 **시스템 설정 → 개인정보 보호 및 보안**에서 **그래도 열기**를 누릅니다.
* **Linux:** Debian이나 Ubuntu에서는 `sudo apt install ./<파일>.deb`로 `.deb`를 설치합니다. 다른 배포판에서는 `.tar.gz`를 풀고 `./dotori`를 실행합니다. Ubuntu 22.04 이상(glibc 2.35 이상)과 Vulkan 드라이버가 필요합니다.
* **화면 없는 Linux 서버:** 이름에 `linux-server`가 들어간 `.deb`를 설치하거나 `.tar.gz`를 풉니다. `dotori join`을 실행하고, 이미 dotori를 쓰는 PC의 **설정 → 기기**에서 만든 연결 코드를 붙여 넣습니다. PC가 꺼져 있어도 서버에서 dotori가 계속 실행되고, 대화는 폰이나 다른 PC에서 합니다. 새 버전은 `dotori update`로 설치합니다. Ubuntu 23.10 이상에서 dotori가 브라우저를 쓰게 하려면 Google Chrome도 설치해야 합니다. 설치 명령은 `dotori join`이 알려 줍니다.

처음 실행하면 시작하기 창이 열리고, Anthropic, OpenAI, OpenAI 호환 API 중 한 곳의 키를 넣는 것부터 안내합니다. 그다음부터는 트레이에서 dotori를 엽니다.

## 소스에서 빌드하기

Rust 1.100 이상이 필요합니다. Linux에서는 먼저 `libasound2-dev`와 `libfontconfig-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`를 설치합니다.

```bash
cargo install --locked --git https://github.com/mathbook3948/dotori dotori
```

개발에 참여하려면 [CONTRIBUTING](.github/CONTRIBUTING.md)을 보세요. 중요한 결정은 [`docs/`](docs/README.md)에 정리해 두었습니다.

## 라이선스

[Apache License 2.0](LICENSE-APACHE) 또는 [MIT 라이선스](LICENSE-MIT) 중 하나를 골라 사용할 수 있습니다.

따로 밝히지 않으면, 이 프로젝트에 넣으려고 보낸 기여(Apache-2.0 라이선스에서 정의한 기여)도 추가 조건 없이 위와 같이 두 라이선스 중 하나를 골라 쓸 수 있게 이중 라이선스됩니다.
