import type { Line, Link } from "../link/link";
import { daysOf } from "./days";
import { quoteOf } from "./quote";

export type Frame = {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
};

export type Held = { readonly line: Line; readonly frame: Frame };

export type Chat = {
  readonly lines: readonly Line[];
  readonly replying: Line | null;
  readonly held: Held | null;
  readonly working: boolean;
  readonly days: ReadonlyMap<string, string>;
};

export type ChatStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Chat;
  readonly say: (text: string) => boolean;
  readonly reply: (line: Line) => void;
  readonly stopReplying: () => void;
  readonly hold: (line: Line, frame: Frame) => void;
  readonly letGo: () => void;
};

const EMPTY: Chat = {
  lines: [],
  replying: null,
  held: null,
  working: false,
  days: new Map(),
};

export function chatStore(
  link: Link,
  now: () => Date = () => new Date(),
): ChatStore {
  let chat = EMPTY;
  const listeners = new Set<() => void>();
  let close: (() => void) | null = null;

  function change(next: Chat) {
    chat =
      next.lines === chat.lines
        ? next
        : { ...next, days: daysOf(next.lines, now()) };
    for (const listener of listeners) {
      listener();
    }
  }

  function receive(line: Line) {
    change({ ...chat, lines: [...chat.lines, line] });
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      close ??= link.open((event) => {
        if (event.kind === "line") {
          receive(event.line);
        } else if (event.kind === "again") {
          change({ ...EMPTY, replying: chat.replying });
        } else if (event.kind === "working") {
          if (event.busy !== chat.working) {
            change({ ...chat, working: event.busy });
          }
        } else if (chat.working) {
          change({ ...chat, working: false });
        }
      });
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
      const quote = chat.replying === null ? null : quoteOf(chat.replying);
      if (!link.say(said, quote)) {
        return false;
      }
      if (chat.replying !== null) {
        change({ ...chat, replying: null });
      }
      return true;
    },
    reply(line) {
      change({ ...chat, replying: line, held: null });
    },
    stopReplying() {
      if (chat.replying !== null) {
        change({ ...chat, replying: null });
      }
    },
    hold(line, frame) {
      change({ ...chat, held: { line, frame } });
    },
    letGo() {
      if (chat.held !== null) {
        change({ ...chat, held: null });
      }
    },
  };
}
