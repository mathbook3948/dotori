import type { Ask, Failure, Line, Link } from "../link/link";
import { daysOf } from "./days";
import { quoteOf } from "./quote";

export type Frame = {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
};

export type Held = { readonly line: Line; readonly frame: Frame };

export type Answer =
  "waiting" | "sent" | "allowed" | "declined" | "lapsed" | "done";

export type Tried = "no" | "sent" | "yes";

export type Asking = {
  readonly kind: "ask";
  readonly id: string;
  readonly ask: Ask;
  readonly answer: Answer;
  readonly after: number;
};

export type Failed = {
  readonly kind: "failed";
  readonly id: string;
  readonly failure: Failure;
  readonly detail: string;
  readonly tried: Tried;
  readonly after: number;
};

export type Card = Asking | Failed;

export type Item =
  | { readonly kind: "line"; readonly id: string; readonly line: Line }
  | { readonly kind: "card"; readonly id: string; readonly card: Card };

function cardItem(card: Card): Item {
  return { kind: "card", id: card.id, card };
}

function askId(id: number): string {
  return `ask-${String(id)}`;
}

function itemsOf(lines: readonly Line[], cards: readonly Card[]): Item[] {
  return [
    ...lines.flatMap((line, index): Item[] => [
      ...cards.filter((card) => card.after === index).map(cardItem),
      { kind: "line", id: line.id, line },
    ]),
    ...cards.filter((card) => card.after >= lines.length).map(cardItem),
  ];
}

const ANSWERS: Readonly<Record<Answer, readonly Answer[]>> = {
  waiting: ["sent", "allowed", "declined", "lapsed"],
  sent: ["allowed", "declined", "lapsed", "done"],
  allowed: ["done"],
  declined: [],
  lapsed: [],
  done: [],
};

export type Chat = {
  readonly lines: readonly Line[];
  readonly replying: Line | null;
  readonly held: Held | null;
  readonly working: boolean;
  readonly days: ReadonlyMap<string, string>;
  readonly cards: readonly Card[];
  readonly items: readonly Item[];
};

export type ChatStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Chat;
  readonly say: (text: string) => boolean;
  readonly reply: (line: Line) => void;
  readonly stopReplying: () => void;
  readonly hold: (line: Line, frame: Frame) => void;
  readonly letGo: () => void;
  readonly decide: (id: number, ok: boolean) => void;
  readonly retry: () => void;
};

const EMPTY: Chat = {
  lines: [],
  replying: null,
  held: null,
  working: false,
  days: new Map(),
  cards: [],
  items: [],
};

export function chatStore(
  link: Link,
  now: () => Date = () => new Date(),
): ChatStore {
  let chat = EMPTY;
  const listeners = new Set<() => void>();
  let close: (() => void) | null = null;
  let failures = 0;

  function change(next: Chat) {
    const days =
      next.lines === chat.lines ? next.days : daysOf(next.lines, now());
    const items =
      next.lines === chat.lines && next.cards === chat.cards
        ? next.items
        : itemsOf(next.lines, next.cards);
    chat = { ...next, days, items };
    for (const listener of listeners) {
      listener();
    }
  }

  function receive(line: Line) {
    change({ ...chat, lines: [...chat.lines, line] });
  }

  function card(id: string): Card | undefined {
    return chat.cards.find((card) => card.id === id);
  }

  function changed(id: string, to: (card: Card) => Card) {
    change({
      ...chat,
      cards: chat.cards.map((card) => (card.id === id ? to(card) : card)),
    });
  }

  function asked(ask: Ask) {
    const id = askId(ask.id);
    if (card(id) !== undefined) {
      return;
    }
    const asking: Card = {
      kind: "ask",
      id,
      ask,
      answer: "waiting",
      after: chat.lines.length,
    };
    change({ ...chat, cards: [...chat.cards, asking] });
  }

  function answered(id: number, answer: Answer) {
    const asked = card(askId(id));
    if (asked?.kind !== "ask" || !ANSWERS[asked.answer].includes(answer)) {
      return;
    }
    changed(asked.id, (card) => ({ ...card, answer }));
  }

  function failed(failure: Failure, detail: string) {
    failures += 1;
    const card: Card = {
      kind: "failed",
      id: `failed-${String(failures)}`,
      failure,
      detail,
      tried: "no",
      after: chat.lines.length,
    };
    change({ ...chat, cards: [...chat.cards, card] });
  }

  function retried() {
    if (
      chat.cards.some((card) => card.kind === "failed" && card.tried !== "yes")
    ) {
      change({
        ...chat,
        cards: chat.cards.map((card) =>
          card.kind === "failed" ? { ...card, tried: "yes" } : card,
        ),
      });
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      close ??= link.open((event) => {
        if (event.kind === "line") {
          receive(event.line);
        } else if (event.kind === "ask") {
          asked(event.ask);
        } else if (event.kind === "decided") {
          answered(event.id, event.ok ? "allowed" : "declined");
        } else if (event.kind === "lapsed") {
          answered(event.id, "lapsed");
        } else if (event.kind === "ran") {
          answered(event.id, "done");
        } else if (event.kind === "failed") {
          failed(event.failure, event.detail);
        } else if (event.kind === "retried") {
          retried();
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
    decide(id, ok) {
      const asked = card(askId(id));
      if (
        asked?.kind !== "ask" ||
        asked.answer !== "waiting" ||
        !asked.ask.answerable ||
        !link.decide(id, ok)
      ) {
        return;
      }
      changed(asked.id, (card) => ({ ...card, answer: "sent" }));
    },
    retry() {
      const last = chat.items.at(-1);
      if (
        last?.kind !== "card" ||
        last.card.kind !== "failed" ||
        last.card.tried !== "no" ||
        last.card.failure === "key" ||
        !link.retry()
      ) {
        return;
      }
      changed(last.card.id, (card) => ({ ...card, tried: "sent" }));
    },
  };
}
