const ko = {
  message: "무엇을 도와드릴까요?",
  send: "보내기",
  reply: "답글",
  replyOff: "답글 취소",
  copy: "복사",
  share: "공유",
  toQuoted: "인용한 줄로 가기",
  toLatest: "맨 아래로 이동",
  me: "나",
  assistant: "도토리",
  thinking: "답을 생각하고 있어요",
  allow: "허락",
  decline: "거절",
  declined: "거절했어요",
  expired: "이제 할 수 없어요. 다시 부탁해 보세요.",
  answerOnPc: "누를 곳은 PC 대화창에서 사진으로 보고 허락해 주세요",
  cut: "PC 대화창에서 전부 볼 수 있어요",
  noAnswer: "답하지 못했어요",
  attach: "파일 첨부",
  photos: "사진",
  files: "파일",
  takeOff: "빼기",
  signInOnPc: "이 커넥터는 PC 대화창에서 브라우저로 로그인해 주세요",
  routineChannel: "루틴",
  alsoSent: "{name}에도 보냈어요",
  sentTo: "{name}에 보낸 메시지",
  sentFrom: "{name}에서 보낸 메시지",
  directRoom: "{app} DM",
  threadRoom: "{room} 스레드",
  tooLarge: "한 번에 24MB까지 보낼 수 있어요",
  retry: "다시 해 보기",
  details: "자세히",
  failedKey:
    "모델 서버가 키를 받지 않았어요. PC의 설정 창에서 키를 다시 넣어 주세요.",
  failedMissing:
    "모델 서버가 이 모델이나 주소를 찾지 못했어요. PC의 설정 창에서 주소와 모델 이름을 확인해 보세요.",
  failedBusy: "모델 서버가 지금 붐벼요. 잠시 뒤에 다시 시도해 보세요.",
  failedUnreachable:
    "모델 서버에 닿지 못했어요. PC의 인터넷 연결을 확인해 보세요.",
  failedUnfinished: "모델이 쓸 수 있는 답을 주지 않았어요",
  failedOther: "모델 서버가 요청을 받지 않았어요",
  today: "오늘",
  yesterday: "어제",
  weekdays: "일 월 화 수 목 금 토",
  months: "1 2 3 4 5 6 7 8 9 10 11 12",
  dayThisYear: "{month}월 {day}일 {weekday}요일",
  dayOtherYear: "{year}년 {month}월 {day}일 {weekday}요일",
  hello: "안녕하세요, 도토리예요",
  askAnything: "어떤 일이든 부탁해 보세요",
  onIt: "대신 해드릴게요",
  scheduleAsk: "매일 아침 9시에 할 일 알려 줘",
  scheduleReply: "알겠어요. 매일 아침 9시에 오늘 할 일을 알려 드릴게요.",
  webAsk: "이 키보드 제일 싸게 파는 곳 찾아 줘",
  webReply: "세 곳을 찾았어요. 가장 싼 곳은 89,000원이에요.",
  pcAsk: "다운로드 폴더 좀 정리해 줘",
  pcReply: "영수증 12개를 문서 폴더로 옮겼어요",
  start: "시작하기",
  back: "이전",
  connectTitle: "PC에 연결해 주세요",
  connectHint:
    'PC의 설정 → 기기에서 "새 PC 연결"을 누르고, 나온 QR 코드를 찍어 주세요',
  code: "연결 코드",
  paste: "붙여넣기",
  scan: "QR 코드 찍기",
  closeScan: "닫기",
  cameraOff:
    "카메라를 쓸 수 없어요. 설정에서 도토리가 카메라를 쓰도록 허용해 주세요.",
  join: "연결하기",
  joining: "연결하고 있어요",
  unreadable:
    "코드를 읽지 못했어요. 코드 전체를 다시 붙여 넣거나, PC에서 새 코드를 만들어 보세요.",
  otherVersion:
    "PC와 버전이 달라서 연결하지 못했어요. PC의 도토리를 새 버전으로 바꾼 뒤 다시 해 보세요.",
  refused: "PC가 연결을 받지 않았어요. PC에서 새 코드를 만들어 다시 해 보세요.",
  joinFailed:
    "연결하지 못했어요. PC에서 도토리가 켜져 있는지 보고 새 코드로 다시 해 보세요.",
};

type Words = { readonly [Key in keyof typeof ko]: string };

const en: Words = {
  message: "What can I help with?",
  send: "Send",
  reply: "Reply",
  replyOff: "Cancel reply",
  copy: "Copy",
  share: "Share",
  toQuoted: "Go to quoted line",
  toLatest: "Scroll to bottom",
  me: "You",
  assistant: "dotori",
  thinking: "Thinking of an answer",
  allow: "Allow",
  decline: "Decline",
  declined: "Declined",
  expired: "I can't do this anymore. Ask me again.",
  answerOnPc:
    "See where it clicks in the chat window on your PC, and allow it there.",
  cut: "See all of it in the chat window on your PC",
  noAnswer: "I couldn't answer",
  attach: "Attach files",
  photos: "Photos",
  files: "Files",
  takeOff: "Remove",
  signInOnPc: "Sign in to this connector from the chat window on your PC",
  routineChannel: "Routine",
  alsoSent: "Also sent to {name}",
  sentTo: "Sent to {name}",
  sentFrom: "Sent from {name}",
  directRoom: "{app} DM",
  threadRoom: "{room} thread",
  tooLarge: "You can send up to 24 MB at once",
  retry: "Try again",
  details: "Details",
  failedKey:
    "The model server didn't accept the key. Enter the key again in the settings window on your PC.",
  failedMissing:
    "The model server couldn't find this model or address. Check the address and model name in the settings window on your PC.",
  failedBusy: "The model server is busy right now. Try again in a moment.",
  failedUnreachable:
    "I couldn't reach the model server. Check your PC's internet connection.",
  failedUnfinished: "The model didn't give an answer I could use.",
  failedOther: "The model server didn't accept the request.",
  today: "Today",
  yesterday: "Yesterday",
  weekdays: "Sunday Monday Tuesday Wednesday Thursday Friday Saturday",
  months:
    "January February March April May June July August September October November December",
  dayThisYear: "{weekday}, {month} {day}",
  dayOtherYear: "{weekday}, {month} {day}, {year}",
  hello: "Hi, I'm dotori",
  askAnything: "Ask me for anything.",
  onIt: "I'll take care of it.",
  scheduleAsk: "Tell me my to-dos at 9 every morning",
  scheduleReply: "Got it. I'll tell you today's to-dos at 9 every morning.",
  webAsk: "Find the cheapest place to buy this keyboard",
  webReply: "I found three shops. The cheapest is $65.",
  pcAsk: "Tidy up my Downloads folder",
  pcReply: "I moved 12 receipts to your Documents folder.",
  start: "Get started",
  back: "Back",
  connectTitle: "Connect to your PC",
  connectHint:
    'On your PC, open Settings → Devices, press "Connect a new PC", and scan the QR code.',
  code: "Link code",
  paste: "Paste",
  scan: "Scan QR code",
  closeScan: "Close",
  cameraOff: "Can't use the camera. Allow dotori to use it in Settings.",
  join: "Connect",
  joining: "Connecting",
  unreadable:
    "Couldn't read the code. Paste the whole code again, or make a new one on your PC.",
  otherVersion:
    "Your PC runs another version, so they couldn't connect. Update dotori on your PC and try again.",
  refused:
    "Your PC didn't take the connection. Make a new code on your PC and try again.",
  joinFailed:
    "Couldn't connect. Check that dotori is running on your PC and try again with a new code.",
};

export function wordsFor(locale: string): Words {
  return locale.startsWith("ko") ? ko : en;
}

export const words = wordsFor(Intl.DateTimeFormat().resolvedOptions().locale);

export function filled(
  pattern: string,
  parts: Readonly<Record<string, string>>,
): string {
  return pattern.replace(/\{(\w+)\}/g, (whole, name: string) => {
    return parts[name] ?? whole;
  });
}
