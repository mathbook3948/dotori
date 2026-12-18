import type { Line, Link } from "../link/link";

export type Chat = {
  readonly lines: readonly Line[];
};

export type ChatStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Chat;
  readonly say: (text: string) => boolean;
};

export function chatStore(link: Link): ChatStore {
  let chat: Chat = { lines: [] };
  const listeners = new Set<() => void>();
  let close: (() => void) | null = null;

  function receive(line: Line) {
    chat = { lines: [...chat.lines, line] };
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      close ??= link.open((event) => receive(event.line));
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && close !== null) {
          close();
          close = null;
        }
      };
    },
    snapshot: () => chat,
    say(text) {
      const said = text.trim();
      if (said === "") {
        return false;
      }
      link.say(said);
      return true;
    },
  };
}
