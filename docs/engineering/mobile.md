# 모바일 앱

폰 앱을 무엇으로 만들고, 에이전트가 자주 하는 React 실수를 어떻게 막고, 어떻게 테스트하고 화면을 보는지 정한다.

## 배경

폰 앱은 Expo(React Native)로 만들고, 데몬과 같은 말을 하도록 dotori 레포 안에 둔다. 에이전트가 React 코드를 쓰면 effect 훅, 손으로 하는 메모이제이션, 인덱스 키 같은 실수가 PR마다 다시 나와서, 리뷰가 찾기 전에 검사가 막아야 한다.

## 내용

- 앱은 `mobile/`에 있고, 라우트는 `mobile/app/`, 화면과 로직은 `mobile/src/`에 둔다.
- `app/`의 라우트 파일은 그릴 화면을 고르기만 하고, 화면은 `src/`에서 가져온다.
- JavaScript 도구는 bun 하나만 쓴다.
- 설치는 `bun install`, 포맷은 `bun fmt`, 타입 검사는 `bun check`, 테스트는 `bun test`로 한다.
- 폰에서 도는 `app/`과 `src/`는 `tsconfig.app.json`으로 Hermes가 가진 ES2022까지만 DOM 없이 타입 검사하고, 그 뒤 API는 Hermes에 있다고 확인한 것만 `hermes.d.ts`에 적는다.
- 타입으로 못 잡는 Hermes의 빈 곳(`Intl.Segmenter`, 정규식 `d` 플래그)은 가드 `what-hermes-lacks`가 막는다.
- ESLint, Prettier, Biome, Jest, Vitest는 들이지 않는다.
- `package.json`에는 `scripts`를 두지 않는다.
- 할 일은 `mise.toml`에 둔다.
- `app/`, `src/`, `checks/`, `tools/`, `e2e/`, `native/`에는 `.ts`와 `.tsx` 파일만 둔다.
- 쓸 수 있는 패키지는 `guards/mobile-deps.txt`에 적은 것뿐이다.
- `mobile/` 바로 아래에 둘 수 있는 것은 `guards/mobile-entries.txt`에 적은 것뿐이다.
- `any`, `as const`가 아닌 `as` 변환, `!` 단언, enum, 주석은 쓰지 않는다.
- React 규칙은 `guards/react.yml`, React Native 규칙은 `guards/react-native.yml`, TypeScript 규칙은 `guards/typescript.yml`에 ast-grep으로 둔다.
- 가드마다 걸려야 할 코드와 걸리면 안 될 코드를 `guard-tests/`에 둔다.
- `useEffect`, `useLayoutEffect`, `useInsertionEffect`, `useEffectEvent`, `useFocusEffect`처럼 이름에 Effect가 든 훅은 모두 쓰지 않는다.
- 값은 그리는 동안 계산하고, 누르거나 보낸 뒤의 일은 그 처리기에서 한다.
- 바깥(링크, 시계, 키보드)을 듣는 일은 `src/`의 스토어가 맡고, 컴포넌트는 `useSyncExternalStore`로 읽는다.
- 스토어는 첫 구독자가 오면 연결을 열고, 마지막 구독자가 떠나면 닫는다.
- 리스너를 붙이는 일은 스토어와 링크에서만 하고, 스토어와 링크에는 훅을 두지 않는다.
- 타이머는 스토어(`src/**/store.ts`)와 링크(`src/link/`)에서만 건다.
- `ref`에는 그 컴포넌트가 `useRef`로 만든 ref나 받은 `ref` prop만 넘긴다.
- 요소는 JSX로만 만들고 `createElement`와 `cloneElement`를 쓰지 않는다.
- JSX에서 props를 펼쳐 넘기지 않는다.
- 상태는 상수, 이름이 `initial`로 시작하는 prop, 아무것도 읽지 않는 지연 초기화로만 시작한다.
- React Compiler를 켜고, 컴파일러가 거절한 코드는 빌드와 `checks/compiler.ts`가 실패시킨다.
- 그래서 조건 안의 훅, 그리는 중 상태 바꾸기, 그리는 중 ref 읽기, props 바꾸기가 막힌다.
- 컴파일러를 끄는 `"use no memo"`, 손으로 하는 `useMemo`, `useCallback`, `memo`는 쓰지 않는다.
- 컴포넌트는 파일 맨 위에 함수로 선언한다.
- 클래스, `forwardRef`, `FC`는 쓰지 않는다.
- 목록의 `key`와 `keyExtractor`는 항목 자신의 `id`만 쓴다.
- 목록 콜백은 그 자리에 쓰고, 항목 하나만 받고, 돌려주는 JSX 맨 바깥에 `key`를 단다.
- 배열은 제자리에서 바꾸지 않고 새로 만든다.
- JSX를 `&&`, `||`, `??`로 고르지 않고, 요소를 고르는 삼항식의 다른 쪽은 요소나 `null`이다.
- `Text` 밖의 `{...}` 자식은 JSX, JSX를 고르는 삼항식, 목록의 `.map`, `children`만 된다.
- 긴 목록은 `FlatList`로 그리고, `ScrollView` 안에서 `.map`으로 그리지 않는다.
- 누르는 것은 `Pressable`, 화면 크기는 `useWindowDimensions`로 다룬다.
- 주인이 읽는 문구는 `src/words.ts`의 한국어와 영어 표에만 쓰고, JSX에는 글자를 직접 쓰지 않는다.
- 색, 간격, 모서리, 글자 크기는 `DESIGN.md`에서 만든 `src/theme.gen.ts`에서만 가져온다.
- `DESIGN.md`를 바꾸면 `mise run design`이 창 테마와 함께 이 파일도 다시 쓰고, `mise run mobile`이 낡은 파일을 잡는다.
- 글꼴은 창과 같은 `crates/app/fonts`의 Kakao Small Sans를 `expo-font` 플러그인으로 앱에 넣고, 웹 빌드에는 `tools/web.ts`가 같은 파일을 내준다.
- 글자 스타일은 `src/theme.ts`의 `typography`에서 가져오고, 거기에 글꼴과 합자 끄기가 들어 있다.
- 그림자는 `src/ink.ts`의 `soft`로 만들고, 창의 두 겹 그림자와 같은 값을 쓴다.
- 스타일은 `StyleSheet.create`로 만들고, 밝은 모양과 어두운 모양의 시트를 미리 만들어 고른다.
- 앱은 `src/link`의 링크로만 PC와 말하고, `fetch`나 WebSocket을 직접 열지 않는다.
- 앱 코드는 `globalThis`, `window`, `require`, `import()`, `eval`을 쓰지 않는다.
- 웹 빌드는 테스트와 화면 확인에만 쓰고, 가짜 링크에 붙는다.
- PC와의 연결은 `src/pc`의 스토어가 맡고, 맞춘 PC가 없으면 첫 실행 화면을, 있으면 대화 화면을 보여 준다.
- 첫 실행은 PC 시작하기 창과 같은 인사, 살아 있는 캐릭터, 샘플 대화로 시작하고, 시작하기를 누르면 PC 연결 단계로 넘어간다.
- 캐릭터 모양은 `crates/app`의 `figure.rs`에서 만든 `src/character.gen.ts`를 쓰고, 두 쪽이 어긋나면 Rust 테스트가 실패한다.
- 연결이 끊기거나 PC가 받지 않으면 스토어가 점점 긴 간격을 두고 다시 붙는다.
- 연결이 열려 있지 않은 동안 입력칸은 흐려지고 보내기가 꺼진다.
- 대화 화면 위에는 PC 대화창처럼 살아 있는 캐릭터와 이름표가 있고, 하루의 첫 줄 위에는 그날이 적힌다.
- 날짜 이름은 대화 스토어가 줄이 바뀔 때 PC 창과 같은 말(오늘, 어제, 날짜)로 정한다.
- 허락 카드의 제목과 항목은 PC가 `ToWindow::Ask`의 `face`에 채운 말(채팅방 카드와 같은 `asked::face`)을 그대로 쓰고, 명령이나 파일 내용처럼 `code`로 표시된 값은 PC 창처럼 고정폭 글꼴로 쓴다.
- 허락한 카드 아래의 결과(명령 출력, 오류, 늦은 답)도 PC가 `ToWindow::Ran`의 `face`에 창과 같은 말로 채우고, 폰은 출력 칸을 가로로 넘겨 본다.
- 허락 카드는 PC가 `decided`, `lapsed`, `ran`으로 알려 줄 때만 끝난 모습으로 바뀐다.
- 입력 카드도 PC가 `ToWindow::Form`의 `face`와 `FormClosed`의 `said`에 채운 말을 쓰고, 브라우저로 로그인하는 커넥터는 폰에서 맡기지 않는다.
- 폰이 고른 사진과 파일은 `FromWindow::Say`의 `carried`에 base64로 실려 가고, PC는 폰 창의 경로(`files`)는 버린 채 이것만 첨부 폴더에 저장한다.
- 다른 채팅 앱과 루틴의 줄은 PC가 보내는 `Traffic`과 `Named`를 받아 PC 창과 같은 머리말(앱 이름, 방 이름, 루틴 이름, 같이 보낸 곳)로 그린다.
- 봇 브라우저가 주인에게 묻는 카드(입력, 금고 계정 로그인, 사이트 로그인, 페이지에서 마저 할 일)는 PC 창과 같은 말로 그리고, 페이지를 넘겨받는 일은 PC에서 한다.
- 대화 화면 왼쪽 위 메뉴는 PC 창의 서랍처럼 다음 루틴, 최근 기억, 최근 스킬을 보여 주고, 그 목록과 날짜는 PC가 `Glanced`에 채운 말을 쓴다.
- 루틴 페이지의 목록과 문구는 PC가 `RoutinesListed`에 PC 창의 루틴 표와 같은 말로 채우고, 켜고 끄기와 지우기도 `TurnRoutine`, `RemoveRoutine`으로 PC가 한다.
- 스킬 페이지도 PC가 `SkillsListed`, `SkillShown`에 채운 것을 보여 주고, 지울 때는 본 그대로의 지문(`base`)을 `RemoveSkill`에 실어 다른 곳에서 바뀐 스킬은 지우지 않는다.
- 답하지 못한 카드는 PC 창처럼 대화의 마지막 항목일 때만 다시 해 보기를 띄우고, 키 문제는 PC 설정에서만 고친다.
- 단위 테스트는 스토어와 로직을 `bun test`로 확인한다.
- e2e 테스트는 웹 빌드를 Playwright의 Chromium에서 폰 크기로 열어 `bun test ./e2e`로 돌린다.
- 테스트는 bun이 단언마다 최대 1초씩 멈추는 `expect(promise).resolves`와 `.rejects` 대신 값을 먼저 `await`로 받아 `expect`한다.
- e2e가 누를 요소에는 `testID`를 붙인다.
- 폰이 PC와 말하는 코드는 Rust의 `crates/mobile-ffi`에 두고, 앱은 UniFFI가 만든 바인딩으로 부른다.
- 창이 주고받는 말은 FFI를 JSON으로 건너고, 그 모양은 `crates/link`에서 정한다.
- 앱은 그중 보여 줄 말만 골라 읽고, 모르는 말은 넘긴다.
- 폰의 키와 기기 id는 처음 한 번 Rust가 만들고, 기기 id는 공개 키에서 따온다.
- 초대 코드(`dotori://…#…`)를 링크로 열면 앱이 연결 단계를 열고 코드 칸을 채운다.
- PC는 초대 코드를 QR 코드로도 보여 주고, 앱은 연결 단계에서 카메라로 찍은 QR 코드가 초대 코드일 때만 그 코드로 바로 연결한다.
- 폰은 키와 맞춘 PC를 `src/link/vault.ts`의 보관함에 두고, 다음에는 코드 없이 그 PC를 연다.
- 보관한 기기 기록을 읽지 못하면 기기와 PC 기록을 함께 지우고 코드부터 다시 받는다.
- PC가 다른 버전이거나 폰이 제 몫을 못 하는 것처럼 기다려도 풀리지 않는 실패면, 다시 붙기를 멈추고 연결 단계에서 이유를 보여 준다.
- PC가 받지 않을 때와 PC에 닿지 않을 때는 계속 다시 붙는다.
- 바인딩은 커밋하지 않고 `mobile/ffi/`에 만든다.
- 앱 안의 Rust는 `mobile/link`의 turbo module로 들어가고, 커밋하는 것은 그 설정뿐이며 나머지는 빌드할 때 uniffi-bindgen-react-native가 만든다.
- 앱은 `src/link/index.native.ts`에서 실제 Rust pairing을, 웹 빌드는 `src/link/index.ts`에서 가짜를 쓴다.
- 웹 빌드의 가짜는 PC를 짝지은 채로 시작하고, 주소에 `?first`를 붙이면 짝지은 PC 없는 첫 실행으로 시작한다.
- 폰의 보관함은 `expo-secure-store`로 iOS Keychain과 Android Keystore에 두고, 이 기기에만 남긴다.
- CI는 Android 디버그 APK와 iOS 시뮬레이터 앱을 Rust를 넣어 arm64 하나로만 빌드한다.
- iOS 시뮬레이터 앱은 Keychain 권한이 들어가도록 인증서 없는 로컬 서명(`CODE_SIGN_IDENTITY=-`)으로 빌드한다.
- CI는 모바일 검사와 Android 빌드를 Windows에서도 돌린다.
- Android의 모든 네이티브 빌드에서 CMake는 `plugins/cmake.ts`에 따라 250자가 넘는 오브젝트 파일 경로를 줄여서, Windows의 긴 경로 설정 없이도 260자 안에 든다.
- CI의 Windows Android 빌드는 긴 경로 설정을 끄고 돈다.
- `typescript` 패키지는 Expo가 `plugins/`의 TypeScript config plugin을 읽을 때만 쓰고, 타입 검사는 `bun check`가 한다.
- 모바일 스크립트는 파일 URL을 `fileURLToPath`로 경로로 바꾸고, npm 패키지의 CLI는 실행 중인 bun으로 부른다.
- uniffi-bindgen-react-native는 인자를 공백으로 이어 붙이는 런처를 거치지 않고 `tools/ubrn.ts`에서 cargo로 바로 불러서, 공백이 든 경로도 인자 하나로 넘어간다.
- `native/` 테스트는 bun에서 Node용 바인딩으로 실제 Rust 라이브러리를 불러, 앱의 pairing으로 테스트용 PC에 합류하고, 말을 주고받고, 다시 연다.
- `mise run mobile-native`가 라이브러리와 바인딩을 만들고 이 테스트를 돌린다.
- 에이전트는 `mise run mobile-shot`으로 밝기, 배율, 보낼 말, 밀 줄, 꾹 누를 줄, 입력칸 글, 누를 요소, 고를 사진과 파일, 기다릴 시간을 적은 순서대로 해 보고 화면을 찍는다.
- e2e와 `mobile-shot`은 `tools/touch.ts`로 말풍선 밀기와 꾹 누르기를 마우스로 한다.
- 제스처는 `react-native-gesture-handler`의 훅으로 만들고, 처리기는 JS 스레드에서 돌린다.
- 진동은 `src/feel.ts`로만 내고, 웹에서는 내지 않는다.
- 말풍선 메뉴의 공유는 그 줄을 시스템 공유 시트로 넘긴다.
- 대화의 한글은 음절 사이에 단어 이음표(U+2060)를 넣어 그려서, 어느 플랫폼에서도 단어 가운데가 아니라 띄어쓰기에서 줄을 바꾼다.
- 대화를 맨 위에서 당기면 PC와의 연결을 지금 다시 열고, 다시 시도를 기다리던 중이면 기다림을 건너뛴다.
- 당김 표시는 연결 상태의 `pulling`을 따르고, 끼어든 시도가 있어도 연결이 열리거나 실패로 끝날 때까지 돈다.
- 답장은 창과 같은 `dotori_core::markdown` 규칙으로 Rust가 읽은 블록을 받아 그린다.
- 웹 빌드의 가짜 링크는 `샘플`을 받으면 블록을 손으로 적은 견본 답장을 내고, `native/` 테스트가 그 블록이 Rust가 읽은 것과 같은지 본다.
- 폰의 표는 옆으로 밀지 않고, 말풍선 폭 안에서 칸의 글이 줄을 바꾼다.
- PC가 일하는 중이라고 알리면 대화 맨 아래에 숨 쉬는 점 세 개를 담은 말풍선을 보이고, PC가 멈췄다고 하거나 연결이 끊기면 지운다.
- 움직임의 길이와 곡선은 `DESIGN.md`의 `motion`에서 `src/theme.gen.ts`로 가져온다.
- 유리 표면은 `expo-glass-effect`의 `GlassView`로 그리고, Liquid Glass가 없는 곳에서는 테마 색을 칠한다.
- 움직임은 Reanimated의 CSS 애니메이션과 공유 값으로 그린다.
- Reanimated, 제스처, 키보드 라이브러리에서는 `guards/react-native.yml`이 허용한 API만 제 이름으로 가져오고, 다시 내보내지 않으며, worklets는 직접 쓰지 않는다.
- 값이 바뀔 때나 매 프레임 도는 훅, 애니메이션이 끝날 때 부르는 콜백은 쓰지 않는다.
- 공유 값은 처리기 안에서만 쓰고, 그리는 중이나 `useAnimatedStyle` 안에서는 쓰지 않는다.
- `style`에는 시트의 스타일(`styles.x`, `moving.x`), `useAnimatedStyle` 결과, 실행 중에 잰 위치를 담는 `placed(...)`만 넘긴다.
- CI는 모바일 앱, 가드, `DESIGN.md`, `mise.toml`, 폰이 쓰는 Rust 연결 코드가 바뀐 PR에서만 모바일 검사를 돌린다.

## 미정

- iOS와 Android 실제 기기 화면의 e2e와 스크린샷.
- QR로 코드 읽기.
- 앱이 데몬에 붙은 뒤 데몬의 언어 설정을 따르는 방법. 지금은 폰의 언어를 따른다.
