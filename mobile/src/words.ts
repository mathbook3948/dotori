const ko = {
  message: "메시지",
  send: "보내기",
};

type Words = { readonly [Key in keyof typeof ko]: string };

const en: Words = {
  message: "Message",
  send: "Send",
};

export function wordsFor(locale: string): Words {
  return locale.startsWith("ko") ? ko : en;
}

export const words = wordsFor(Intl.DateTimeFormat().resolvedOptions().locale);
