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
  connectTitle: "PC에 연결하기",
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
  connectTitle: "Connect to your PC",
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
