# 문서

이 목록은 `mise run docs`로 만든다. 직접 고치지 않는다. 문서 규칙은 `docs/AGENTS.md`에 있다.

## architecture

- [에이전트 실행](architecture/agents.md): 세션을 무엇으로 실행하는지 정한다.
- [첨부 파일](architecture/attachments.md): 주인과 비서가 채팅창과 채널에서 주고받는 파일을 어디에 두고 모델에 어떻게 넘기는지 정한다.
- [백업](architecture/backup.md): 주인의 데이터를 파일 하나로 내보내고 그때로 되돌릴 때 무엇을 담고 어떻게 지키는지 정한다.
- [브라우저](architecture/browser.md): 에이전트가 쓰는 브라우저를 어떻게 띄우고, 모델과 사용자가 어떻게 움직이는지 정한다.
- [메신저 채널](architecture/channels.md): Slack, Telegram, Discord를 주인이 비서와 말하는 채널로 어떻게 쓰는지 정한다.
- [데스크톱 읽기와 조작](architecture/desktop.md): 메인 세션이 PC에 열린 창을 어떻게 나열하고 읽고 찍고 다루는지 정한다.
- [여러 PC](architecture/devices.md): 여러 PC에 설치한 dotori를 비서 하나로 묶는 방법을 정한다.
- [받아쓰기](architecture/dictation.md): 대화창에서 주인이 말한 것을 어디서 어떻게 글로 옮겨 입력칸에 넣는지 정한다.
- [문서 읽기](architecture/documents.md): 모델이 PDF, 워드, 한글 문서 파일을 어떻게 읽는지 정한다.
- [그래프 DB](architecture/graph.md): 메모리의 대상과 관계를 저장하고 질의하는 그래프 DB를 Rust로 직접 만든다.
- [dotori 폴더](architecture/home-folder.md): dotori가 쓰는 파일을 한 폴더 안에서 어떻게 나누는지 정한다.
- [언어](architecture/language.md): dotori가 주인에게 어떤 언어로 말하는지 정한다.
- [LLM 연결](architecture/llm.md): 메인 세션이 LLM API와 주고받는 방식을 정한다.
- [MCP](architecture/mcp.md): 에이전트가 쓰는 도구를 어떻게 제공하는지 정한다.
- [메모리](architecture/memory.md): 비서가 몇 달에서 몇 년 동안 기억을 유지하는 방법을 정한다.
- [알림](architecture/notifications.md): 주인이 대화창을 보지 않는 동안 일어난 일을 운영체제 알림으로 알리고, 알림을 누르면 그 자리로 가는 방식을 정한다.
- [프로세스 구조](architecture/processes.md): dotori를 어떤 프로세스로 나눠 실행하는지 정한다.
- [루틴](architecture/routines.md): 주인이 정해 둔 시간에 비서가 알아서 하는 일을 어떻게 다루는지 정한다.
- [샌드박스](architecture/sandbox.md): dotori의 모델이 실행하는 셸 명령, 서브 세션의 코딩 에이전트, 문서 파서를 어떤 샌드박스에서 돌리는지 정한다.
- [스크립트 커넥터](architecture/script-connectors.md): HTTP API와 TLS 프로토콜을 동적으로 도구화하는 스크립트 커넥터의 구조와 안전 규칙을 정한다.
- [세션](architecture/sessions.md): 주인이 어디서 비서와 말하고, 대화를 어떤 세션으로 나누는지 정한다.
- [설정](architecture/settings.md): 주인의 설정을 어디에 어떤 모양으로 두고, 여러 프로세스가 어떻게 읽고 쓰는지 정한다.
- [스킬](architecture/skills.md): 비서가 일하는 방법을 스킬로 남기고, 다시 찾아 읽고, 고치는 방법을 정한다.
- [비밀값 보관](architecture/vault.md): API 키, 봇 토큰, 연동한 사이트의 계정 같은 비밀값을 어디에 두고 어떻게 다른 PC로 옮기는지 정한다.
- [창](architecture/windows.md): 창의 모양을 무엇이 정하고, 코드만 봐서는 알 수 없는 창 전체의 규칙을 정한다.

## engineering

- [모바일 앱](engineering/mobile.md): 폰 앱을 무엇으로 만들고, 에이전트가 자주 하는 React 실수를 어떻게 막고, 어떻게 테스트하고 화면을 보는지 정한다.
- [운영체제 직접 호출](engineering/native.md): `unsafe` 코드를 어디에 두고 어떻게 감싸는지 정한다.
- [배포](engineering/release.md): dotori 실행 파일을 어떻게 만들어 사용자에게 내놓는지 정한다.
- [견고함](engineering/robustness.md): 외부 입력, 파일, 자식 프로세스, 실패를 다루는 코드가 처음부터 지킬 것을 정한다.
- [저장](engineering/storage.md): SQLite 파일의 테이블과 열을 어떻게 짓고 관리하는지 정한다.
- [테스트](engineering/testing.md): 창과 데몬을 어떻게 테스트하고, 에이전트가 화면을 어떻게 확인하는지 정한다.

## product

- [제품 방향](product/direction.md): dotori가 어떤 제품인지 정의한다.
