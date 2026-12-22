import {
  CARRIED_MOST,
  type Ask,
  type Came,
  type Failure,
  type FormAsk,
  type Job,
  type JobNow,
  type Line,
  type Link,
  type LinkEvent,
  type Room,
  type Traffic,
} from "../link/link";
import { daysOf } from "./days";
import { quoteOf } from "./quote";
import { tokens } from "../theme.gen";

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
  readonly came: Came | null;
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

export type Filling = {
  readonly kind: "form";
  readonly id: string;
  readonly form: FormAsk;
  readonly sent: boolean;
  readonly said: string | null;
  readonly after: number;
};

export type Heard = {
  readonly kind: "traffic";
  readonly id: string;
  readonly traffic: Traffic;
  readonly after: number;
};

export type Handed = {
  readonly kind: "job";
  readonly id: string;
  readonly job: Job;
  readonly after: number;
};

export type Card = Asking | Failed | Filling | Heard | Handed;

export function roomKey(channel: string, place: string): string {
  return `${channel}\n${place}`;
}

export type Item =
  | { readonly kind: "line"; readonly id: string; readonly line: Line }
  | { readonly kind: "card"; readonly id: string; readonly card: Card };

export function waitsOnOwner(card: Card): boolean {
  if (card.kind === "ask") {
    return card.answer === "waiting" || card.answer === "sent";
  }
  return card.kind === "form" && card.said === null;
}

function cardItem(card: Card): Item {
  return { kind: "card", id: card.id, card };
}

function askId(id: number): string {
  return `ask-${String(id)}`;
}

function jobId(id: string): string {
  return `job-${id}`;
}

export const JOB_TICK_MS = 1000;

export function runs(job: Job, now: JobNow | undefined): boolean {
  return job.ended === null && now !== undefined && now.ended === null;
}

function formId(id: number): string {
  return `form-${String(id)}`;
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

export type Draft = {
  readonly id: string;
  readonly name: string;
  readonly data: string;
  readonly size: number;
  readonly image: boolean;
  readonly uri: string;
};

export type Sought = {
  readonly id: string;
  readonly line: string;
  readonly times: number;
};

export type Chat = {
  readonly lines: readonly Line[];
  readonly replying: Line | null;
  readonly held: Held | null;
  readonly sought: Sought | null;
  readonly working: boolean;
  readonly days: ReadonlyMap<string, string>;
  readonly cards: readonly Card[];
  readonly items: readonly Item[];
  readonly drafts: readonly Draft[];
  readonly tooLarge: boolean;
  readonly pictures: ReadonlyMap<string, string>;
  readonly rooms: ReadonlyMap<string, Room | null>;
  readonly jobs: ReadonlyMap<string, JobNow>;
  readonly opened: string | null;
  readonly clock: number;
};

export type ChatStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Chat;
  readonly say: (text: string) => boolean;
  readonly reply: (line: Line) => void;
  readonly stopReplying: () => void;
  readonly hold: (line: Line, frame: Frame) => void;
  readonly letGo: () => void;
  readonly seek: (id: string) => void;
  readonly decide: (id: number, ok: boolean) => void;
  readonly retry: () => void;
  readonly answerForm: (
    id: number,
    values: Readonly<Record<string, string>> | null,
  ) => void;
  readonly attach: (picked: readonly Draft[]) => void;
  readonly detach: (id: string) => void;
  readonly openJob: (id: string) => void;
  readonly closeJob: () => void;
};

const EMPTY: Chat = {
  lines: [],
  replying: null,
  held: null,
  sought: null,
  working: false,
  days: new Map(),
  cards: [],
  items: [],
  drafts: [],
  tooLarge: false,
  pictures: new Map(),
  rooms: new Map(),
  jobs: new Map(),
  opened: null,
  clock: 0,
};

export const GLOW_WAIT_MS = Number.parseInt(tokens.motion.glide.duration, 10);
export const GLOW_MS =
  GLOW_WAIT_MS + Number.parseInt(tokens.motion.settle.duration, 10);

export function soughtNext(last: Sought | null, line: string): Sought {
  const times = (last?.times ?? 0) + 1;
  return { id: `${line}#${times}`, line, times };
}

function apart(name: string, taken: ReadonlySet<string>): string {
  if (!taken.has(name)) {
    return name;
  }
  const dot = name.lastIndexOf(".");
  const [stem, ending] =
    dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ""];
  let count = 2;
  while (taken.has(`${stem} ${count}${ending}`)) {
    count += 1;
  }
  return `${stem} ${count}${ending}`;
}

function sizeOf(drafts: readonly Draft[]): number {
  return drafts.reduce((sum, draft) => sum + draft.size, 0);
}

export function chatStore(
  link: Link,
  now: () => Date = () => new Date(),
  glowFor = GLOW_MS,
): ChatStore {
  let chat = EMPTY;
  let glowing: ReturnType<typeof setTimeout> | null = null;
  const listeners = new Set<() => void>();
  let close: (() => void) | null = null;
  let failures = 0;
  let heard = 0;
  let ticking: ReturnType<typeof setInterval> | null = null;
  let live = true;
  let early: LinkEvent[] = [];
  let quiet = false;

  function running(next: Chat): boolean {
    return next.cards.some(
      (card) =>
        card.kind === "job" && runs(card.job, next.jobs.get(card.job.id)),
    );
  }

  function keepTicking(next: Chat) {
    if (running(next) && listeners.size > 0) {
      ticking ??= setInterval(() => {
        change({ ...chat, clock: now().getTime() });
      }, JOB_TICK_MS);
    } else if (ticking !== null) {
      clearInterval(ticking);
      ticking = null;
    }
  }

  function change(next: Chat) {
    if (quiet) {
      chat = next;
      return;
    }
    const days =
      next.lines === chat.lines ? next.days : daysOf(next.lines, now());
    const items =
      next.lines === chat.lines && next.cards === chat.cards
        ? next.items
        : itemsOf(next.lines, next.cards);
    chat = { ...next, days, items };
    keepTicking(chat);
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
      came: null,
      after: chat.lines.length,
    };
    change({ ...chat, cards: [...chat.cards, asking] });
  }

  function answered(id: number, answer: Answer, came: Came | null = null) {
    const asked = card(askId(id));
    if (asked?.kind !== "ask" || !ANSWERS[asked.answer].includes(answer)) {
      return;
    }
    changed(asked.id, (card) => ({ ...card, answer, came }));
  }

  function handed(job: Job) {
    const id = jobId(job.id);
    const known = card(id);
    if (known?.kind === "job") {
      changed(id, () => ({ ...known, job }));
      return;
    }
    const handing: Card = { kind: "job", id, job, after: chat.lines.length };
    change({
      ...chat,
      cards: [...chat.cards, handing],
      clock: now().getTime(),
    });
  }

  function heardJob(news: JobNow) {
    change({
      ...chat,
      jobs: new Map([...chat.jobs, [news.id, news]]),
      clock: now().getTime(),
    });
  }

  function formed(form: FormAsk) {
    const id = formId(form.id);
    if (card(id) !== undefined) {
      return;
    }
    const filling: Card = {
      kind: "form",
      id,
      form,
      sent: false,
      said: null,
      after: chat.lines.length,
    };
    change({ ...chat, cards: [...chat.cards, filling] });
  }

  function formClosed(id: number, said: string) {
    const closing = card(formId(id));
    if (closing?.kind === "form" && closing.said === null) {
      changed(closing.id, (card) => ({ ...card, said }));
    }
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

  function hear(event: LinkEvent) {
    if (event.kind === "line") {
      receive(event.line);
    } else if (event.kind === "ask") {
      asked(event.ask);
    } else if (event.kind === "decided") {
      answered(event.id, event.ok ? "allowed" : "declined");
    } else if (event.kind === "lapsed") {
      answered(event.id, "lapsed");
    } else if (event.kind === "ran") {
      answered(event.id, "done", event.came);
    } else if (event.kind === "failed") {
      failed(event.failure, event.detail);
    } else if (event.kind === "traffic") {
      heard += 1;
      const card: Card = {
        kind: "traffic",
        id: `traffic-${String(heard)}`,
        traffic: event.traffic,
        after: chat.lines.length,
      };
      change({ ...chat, cards: [...chat.cards, card] });
    } else if (event.kind === "job") {
      handed(event.job);
    } else if (event.kind === "jobNow") {
      heardJob(event.now);
    } else if (event.kind === "named") {
      change({
        ...chat,
        rooms: new Map([
          ...chat.rooms,
          [roomKey(event.channel, event.place), event.room],
        ]),
      });
    } else if (event.kind === "form") {
      formed(event.form);
    } else if (event.kind === "formClosed") {
      formClosed(event.id, event.said);
    } else if (event.kind === "retried") {
      retried();
    } else if (event.kind === "again") {
      change({
        ...EMPTY,
        replying: chat.replying,
        drafts: chat.drafts,
        tooLarge: chat.tooLarge,
        pictures: chat.pictures,
        rooms: chat.rooms,
        jobs: chat.jobs,
        opened: chat.opened,
      });
    } else if (event.kind === "working") {
      if (event.busy !== chat.working) {
        change({ ...chat, working: event.busy });
      }
    } else if (event.kind === "closed" && chat.working) {
      change({ ...chat, working: false });
    }
  }

  function caughtUp() {
    live = true;
    const heard = early;
    early = [];
    quiet = true;
    for (const event of heard) {
      hear(event);
    }
    quiet = false;
    chat = {
      ...chat,
      days: daysOf(chat.lines, now()),
      items: itemsOf(chat.lines, chat.cards),
    };
    keepTicking(chat);
    for (const listener of listeners) {
      listener();
    }
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      keepTicking(chat);
      close ??= link.open((event) => {
        if (event.kind === "again") {
          live = false;
          early = [];
          hear(event);
        } else if (event.kind === "live") {
          caughtUp();
        } else if (live) {
          hear(event);
        } else {
          early = [...early, event];
        }
      });
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && close !== null) {
          close();
          close = null;
        }
        keepTicking(chat);
      };
    },
    snapshot: () => chat,
    say(text) {
      const said = text.trim();
      if (said === "" && chat.drafts.length === 0) {
        return false;
      }
      const quote = chat.replying === null ? null : quoteOf(chat.replying);
      const taken = new Set(chat.pictures.keys());
      const drafts = chat.drafts.map((draft) => {
        const name = apart(draft.name, taken);
        taken.add(name);
        return { ...draft, name };
      });
      const carried = drafts.map(({ name, data }) => ({ name, data }));
      if (!link.say(said, quote, carried)) {
        return false;
      }
      if (chat.replying !== null || chat.drafts.length > 0 || chat.tooLarge) {
        const pictures = new Map([
          ...chat.pictures,
          ...drafts
            .filter((draft) => draft.image)
            .map((draft) => [draft.name, draft.uri] as const),
        ]);
        change({
          ...chat,
          replying: null,
          drafts: [],
          tooLarge: false,
          pictures,
        });
      }
      return true;
    },
    answerForm(id, values) {
      const filling = card(formId(id));
      if (
        filling?.kind !== "form" ||
        filling.sent ||
        filling.said !== null ||
        (values !== null && filling.form.onPc) ||
        !link.answerForm(id, values)
      ) {
        return;
      }
      changed(filling.id, (card) => ({ ...card, sent: true }));
    },
    attach(picked) {
      const fresh = picked.filter(
        (draft) => !chat.drafts.some((kept) => kept.id === draft.id),
      );
      const fits = sizeOf(chat.drafts) + sizeOf(fresh) <= CARRIED_MOST;
      change({
        ...chat,
        drafts: fits ? [...chat.drafts, ...fresh] : chat.drafts,
        tooLarge: !fits,
      });
    },
    openJob(id) {
      if (chat.opened !== id) {
        change({ ...chat, opened: id, clock: now().getTime() });
      }
    },
    closeJob() {
      if (chat.opened !== null) {
        change({ ...chat, opened: null });
      }
    },
    detach(id) {
      change({
        ...chat,
        drafts: chat.drafts.filter((draft) => draft.id !== id),
        tooLarge: false,
      });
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
    seek(id) {
      const sought = soughtNext(chat.sought, id);
      change({ ...chat, sought });
      if (glowing !== null) {
        clearTimeout(glowing);
      }
      glowing = setTimeout(() => {
        glowing = null;
        if (chat.sought?.id === sought.id) {
          change({ ...chat, sought: null });
        }
      }, glowFor);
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
