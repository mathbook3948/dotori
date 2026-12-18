const ko = {
  message: "무엇을 도와드릴까요?",
  send: "보내기",
  reply: "답글",
  replyOff: "답글 취소",
  copy: "복사",
  toQuoted: "인용한 줄로 가기",
  toLatest: "맨 아래로 이동",
  me: "나",
  assistant: "도토리",
};

type Words = { readonly [Key in keyof typeof ko]: string };

const en: Words = {
  message: "What can I help with?",
  send: "Send",
  reply: "Reply",
  replyOff: "Cancel reply",
  copy: "Copy",
  toQuoted: "Go to quoted line",
  toLatest: "Scroll to bottom",
  me: "You",
  assistant: "dotori",
};

export function wordsFor(locale: string): Words {
  return locale.startsWith("ko") ? ko : en;
}

export const words = wordsFor(Intl.DateTimeFormat().resolvedOptions().locale);
