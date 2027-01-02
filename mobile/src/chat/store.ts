import { inOrder } from "../arranging/order";
import type { Back } from "../back/store";
import {
  CARRIED_MOST,
  retold,
  type Ask,
  type Came,
  type Failure,
  type FormAsk,
  type From,
  type Job,
  type JobNow,
  type Outcome,
  type Carried,
  type Line,
  type Link,
  type LinkEvent,
  type Quote,
  type Room,
  type TopicInfo,
} from "../link/link";
import { daysOf } from "./days";
import { SHOWN_FIRST } from "./follow";
import { going } from "./jobs";
import { sameOr, shared } from "./shared";
import { quoteOf } from "./quote";
import { tokens } from "../theme.gen";

export type Frame = {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
};

export type Point = { readonly x: number; readonly y: number };

export type Held = {
  readonly line: Line;
  readonly frame: Frame;
  readonly touch: Point;
  readonly room: Frame;
};

export type Answer =
  "waiting" | "sent" | "allowed" | "declined" | "lapsed" | "done";

export type Tried = "no" | "sent" | "yes";

export type Unfolded = {
  readonly title: string;
  readonly text: string;
  readonly code: boolean;
};

export type Asking = {
  readonly fresh: boolean;
  readonly kind: "ask";
  readonly id: string;
  readonly ask: Ask;
  readonly answer: Answer;
  readonly came: Came | null;
  readonly after: number;
  readonly from: From | null;
};

type FailedEvent = Extract<LinkEvent, { readonly kind: "failed" }>;

export type Failed = {
  readonly fresh: boolean;
  readonly kind: "failed";
  readonly id: string;
  readonly failure: Failure;
  readonly detail: string;
  readonly at: number;
  readonly tried: Tried;
  readonly after: number;
  readonly from: From | null;
};

export type Filling = {
  readonly fresh: boolean;
  readonly kind: "form";
  readonly id: string;
  readonly form: FormAsk;
  readonly sent: boolean;
  readonly said: string | null;
  readonly after: number;
  readonly from: From | null;
};

export type Settled = {
  readonly fresh: boolean;
  readonly kind: "settled";
  readonly id: string;
  readonly outcome: Outcome;
  readonly after: number;
  readonly from: From | null;
};

export type Handed = {
  readonly fresh: boolean;
  readonly kind: "job";
  readonly id: string;
  readonly job: Job;
  readonly after: number;
  readonly from: null;
};

export type Card = Asking | Failed | Filling | Settled | Handed;

export function roomKey(channel: string, place: string): string {
  return `${channel}\n${place}`;
}

export type Item = {
  readonly id: string;
  readonly head: From | null;
} & (
  | { readonly kind: "line"; readonly line: Line }
  | { readonly kind: "card"; readonly card: Card }
);

export function waitsOnOwner(card: Card): boolean {
  if (card.kind === "ask") {
    return card.answer === "waiting" || card.answer === "sent";
  }
  return card.kind === "form" && card.said === null;
}

function fromOf(item: Item): From | null {
  return item.kind === "line" ? (item.line.from ?? null) : item.card.from;
}

export function lastOwn(items: readonly Item[]): Item | undefined {
  return items.findLast((item) => fromOf(item) === null);
}

export function waitingIds(items: readonly Item[]): readonly string[] {
  return items.flatMap((item) =>
    item.kind === "card" && waitsOnOwner(item.card) ? [item.id] : [],
  );
}

function headed(items: readonly Item[]): Item[] {
  return items.map((item, index) => {
    const from = fromOf(item);
    const over = items[index - 1];
    const same =
      from !== null && over !== undefined && fromOf(over)?.topic === from.topic;
    return from === null || same ? item : { ...item, head: from };
  });
}

function cardItem(card: Card): Item {
  return { kind: "card", id: card.id, head: null, card };
}

function askId(id: number): string {
  return `ask-${String(id)}`;
}

function jobId(id: string): string {
  return `job-${id}`;
}

export const JOB_TICK_MS = 1000;

function runs(job: Job, now: JobNow | undefined): boolean {
  return going(job, now, 0).running;
}

function withoutJob(
  jobs: ReadonlyMap<string, JobNow>,
  id: string,
): ReadonlyMap<string, JobNow> {
  const next = new Map(jobs);
  next.delete(id);
  return next;
}

function withoutStopping(
  stopping: ReadonlySet<string>,
  id: string,
): ReadonlySet<string> {
  if (!stopping.has(id)) {
    return stopping;
  }
  const next = new Set(stopping);
  next.delete(id);
  return next;
}

function formId(id: number): string {
  return `form-${String(id)}`;
}

function besideId(
  kind: Card["kind"],
  lines: readonly Line[],
  cards: readonly Card[],
): string {
  const beside = cards.filter(
    (card) => card.kind === kind && card.after === lines.length,
  );
  return `${kind}-${lines.at(-1)?.id ?? ""}-${String(beside.length + 1)}`;
}

function itemsOf(lines: readonly Line[], cards: readonly Card[]): Item[] {
  return headed([
    ...lines.flatMap((line, index): Item[] => [
      ...cards.filter((card) => card.after === index).map(cardItem),
      { kind: "line", id: line.id, head: null, line },
    ]),
    ...cards.filter((card) => card.after >= lines.length).map(cardItem),
  ]);
}

function drawnOf(item: Item): unknown {
  return item.kind === "line"
    ? item
    : { ...item, card: { ...item.card, fresh: false, after: 0 } };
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

export type Seen = {
  readonly id: string;
  readonly name: string;
  readonly uri: string;
};

export type Looked = {
  readonly pictures: readonly Seen[];
  readonly at: number;
};

export type Sought = {
  readonly id: string;
  readonly line: string;
  readonly times: number;
};

export type Talk = {
  readonly id: string;
  readonly topic: string | null;
  readonly lines: readonly Line[];
  readonly items: readonly Item[];
  readonly days: ReadonlyMap<string, string>;
  readonly record: number;
  readonly working: boolean;
};

export type Placed = Talk & {
  readonly cards: readonly Card[];
  readonly waitedFrom: number;
};

export type Chat = {
  readonly id: string;
  readonly leaving: Placed | null;
  readonly kept: readonly Placed[];
  readonly lines: readonly Line[];
  readonly replying: Line | null;
  readonly held: Held | null;
  readonly looked: Looked | null;
  readonly sought: Sought | null;
  readonly working: boolean;
  readonly waitsOnOwner: boolean;
  readonly days: ReadonlyMap<string, string>;
  readonly cards: readonly Card[];
  readonly items: readonly Item[];
  readonly record: number;
  readonly drafts: readonly Draft[];
  readonly tooLarge: boolean;
  readonly pictures: ReadonlyMap<string, string>;
  readonly rooms: ReadonlyMap<string, Room | null>;
  readonly jobs: ReadonlyMap<string, JobNow>;
  readonly stoppingJobs: ReadonlySet<string>;
  readonly opened: string | null;
  readonly unfolded: Unfolded | null;
  readonly clock: number;
  readonly topic: string | null;
  readonly topics: readonly TopicInfo[];
  readonly defaultUnread: boolean;
  readonly arranges: boolean;
  readonly instructs: boolean;
  readonly defaultInstructions: string;
};

export function activeTopicName(
  topic: string | null,
  topics: readonly TopicInfo[],
): string | null {
  if (topic === null) {
    return null;
  }
  return topics.find((item) => item.id === topic)?.name ?? null;
}

export function hasOtherUnreadTopic(
  topic: string | null,
  topics: readonly TopicInfo[],
  defaultUnread: boolean,
): boolean {
  if (topic !== null && defaultUnread) {
    return true;
  }
  return topics.some((item) => item.id !== topic && item.unread);
}

export type ChatStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Chat;
  readonly say: (text: string) => boolean;
  readonly reply: (line: Line) => void;
  readonly stopReplying: () => void;
  readonly hold: (held: Held) => void;
  readonly letGo: () => void;
  readonly look: (pictures: readonly Seen[], id: string) => void;
  readonly lookBeside: (by: number) => void;
  readonly lookAway: () => void;
  readonly seek: (id: string) => void;
  readonly decide: (id: number, ok: boolean) => void;
  readonly retry: (id: string) => void;
  readonly answerForm: (
    id: number,
    values: Readonly<Record<string, string>> | null,
  ) => boolean;
  readonly attach: (picked: readonly Draft[]) => void;
  readonly detach: (id: string) => void;
  readonly openJob: (id: string) => void;
  readonly closeJob: (id: string) => void;
  readonly unfold: (long: Unfolded) => void;
  readonly fold: () => void;
  readonly stopJob: (id: string) => void;
  readonly openTopic: (topic: string | null) => boolean;
  readonly arrived: (id: string) => void;
  readonly stray: (id: string, far: boolean) => void;
  readonly addTopic: (name: string) => boolean;
  readonly removeTopic: (id: string) => void;
  readonly instructTopic: (
    id: string | null,
    before: string,
    instructions: string,
  ) => boolean;
  readonly arrangeTopics: (ids: readonly string[]) => void;
};

export const UNHEARD = "0";

const EMPTY: Chat = {
  id: UNHEARD,
  leaving: null,
  kept: [],
  lines: [],
  replying: null,
  held: null,
  looked: null,
  sought: null,
  working: false,
  waitsOnOwner: false,
  days: new Map(),
  cards: [],
  items: [],
  record: 0,
  drafts: [],
  tooLarge: false,
  pictures: new Map(),
  rooms: new Map(),
  jobs: new Map(),
  stoppingJobs: new Set(),
  opened: null,
  unfolded: null,
  clock: 0,
  topic: null,
  topics: [],
  arranges: false,
  instructs: false,
  defaultInstructions: "",
  defaultUnread: false,
};

export const STOP_WAIT_MS = 15_000;
export const GLOW_WAIT_MS = Number.parseInt(tokens.motion.glide.duration, 10);
export const GLOW_MS =
  GLOW_WAIT_MS + Number.parseInt(tokens.motion.settle.duration, 10);

export function soughtNext(last: Sought | null, line: string): Sought {
  const times = (last?.times ?? 0) + 1;
  return { id: `${line}#${times}`, line, times };
}

function sizeOf(drafts: readonly Draft[]): number {
  return drafts.reduce((sum, draft) => sum + draft.size, 0);
}

type Unheard = {
  readonly id: string;
  readonly text: string;
  readonly quote: Quote | null;
  readonly carried: readonly Carried[];
  readonly topic: string | null;
};

export const MAX_TOPIC_NAME = 60;
export const MAX_INSTRUCTIONS = 2000;

export function chatStore(
  link: Link,
  now: () => Date = () => new Date(),
  glowFor = GLOW_MS,
  back: Back | null = null,
  dismiss: () => void = () => {},
  stopFor = STOP_WAIT_MS,
  keeps = 0,
): ChatStore {
  let chat = EMPTY;
  let glowing: ReturnType<typeof setTimeout> | null = null;
  const stops = new Map<string, ReturnType<typeof setTimeout>>();
  const listeners = new Set<() => void>();
  let close: (() => void) | null = null;
  let heard: { readonly remove: () => void } | null = null;
  let ticking: ReturnType<typeof setInterval> | null = null;
  let live = true;
  let early: LinkEvent[] = [];
  let carrying: ReadonlyMap<string, string> = new Map();
  let quiet = false;
  let ahead = 0;
  let names = false;
  let named = 0;
  let unheard: readonly Unheard[] = [];
  let shownTopic: string | null = null;
  let aim: { readonly topic: string | null } | null = null;
  let owed = 0;
  let talks = 0;
  let waitedFrom = 0;
  const strayed = new Set<string>();
  const forgotten = new Set<string>();

  function pcClock(): number {
    return now().getTime() - ahead;
  }

  function waitingNow(cards: readonly Card[]): boolean {
    return cards
      .slice(waitedFrom)
      .some((card) => card.from === null && waitsOnOwner(card));
  }

  function running(next: Chat): boolean {
    return next.cards.some(
      (card) =>
        card.kind === "job" && runs(card.job, next.jobs.get(card.job.id)),
    );
  }

  function keepTicking(next: Chat) {
    if (running(next) && listeners.size > 0) {
      ticking ??= setInterval(() => {
        change({ ...chat, clock: pcClock() });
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
    show({ ...next, days, items, waitsOnOwner: waitingNow(next.cards) });
  }

  function show(next: Chat) {
    chat = next;
    keepTicking(chat);
    for (const listener of listeners) {
      listener();
    }
  }

  function receive(line: Line, from: From | null) {
    if (from === null) {
      waitedFrom = chat.cards.length;
      change({ ...chat, lines: [...chat.lines, line] });
      return;
    }
    const told = retold(line, { speaker: "assistant", origin: null, from });
    change({ ...chat, lines: [...chat.lines, told] });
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

  function asked(ask: Ask, from: From | null) {
    const id = askId(ask.id);
    if (card(id) !== undefined) {
      return;
    }
    const asking: Card = {
      kind: "ask",
      fresh: !quiet,
      id,
      ask,
      answer: "waiting",
      came: null,
      after: chat.lines.length,
      from,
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
      const knownNow = chat.jobs.get(job.id);
      const jobs =
        job.ended === null &&
        knownNow !== undefined &&
        knownNow.ended !== null &&
        knownNow.ended.at <= job.at
          ? withoutJob(chat.jobs, job.id)
          : chat.jobs;
      const next: Job = {
        ...job,
        at: known.job.at,
        title: job.title === "" ? known.job.title : job.title,
        ran: job.ran ?? known.job.ran,
      };
      if (job.ended !== null) {
        waitedFrom = chat.cards.length;
      }
      change({
        ...chat,
        cards: chat.cards.map((card) =>
          card.id === id ? { ...known, job: next } : card,
        ),
        jobs,
        stoppingJobs: stillStopping(job),
        clock: pcClock(),
      });
      return;
    }
    const handing: Card = {
      kind: "job",
      fresh: !quiet,
      id,
      job,
      after: chat.lines.length,
      from: null,
    };
    const cards = [...chat.cards, handing];
    if (job.ended !== null) {
      waitedFrom = cards.length;
    }
    change({
      ...chat,
      cards,
      stoppingJobs: stillStopping(job),
      clock: pcClock(),
    });
  }

  function stillStopping(job: Job): ReadonlySet<string> {
    return quiet && job.ended === null
      ? chat.stoppingJobs
      : withoutStopping(chat.stoppingJobs, job.id);
  }

  function notStopping(id: string) {
    const stoppingJobs = withoutStopping(chat.stoppingJobs, id);
    if (stoppingJobs !== chat.stoppingJobs) {
      change({ ...chat, stoppingJobs });
    }
  }

  function heardJob(news: JobNow) {
    const prior = chat.jobs.get(news.id);
    const restarted = prior !== undefined && news.started > prior.started;
    const stoppingJobs =
      news.ended !== null || restarted
        ? withoutStopping(chat.stoppingJobs, news.id)
        : chat.stoppingJobs;
    change({
      ...chat,
      jobs: new Map([...chat.jobs, [news.id, news]]),
      stoppingJobs,
      clock: pcClock(),
    });
  }

  function formed(form: FormAsk, from: From | null) {
    const id = formId(form.id);
    if (card(id) !== undefined) {
      return;
    }
    const filling: Card = {
      kind: "form",
      fresh: !quiet,
      id,
      form,
      sent: false,
      said: null,
      after: chat.lines.length,
      from,
    };
    change({ ...chat, cards: [...chat.cards, filling] });
  }

  function formClosed(id: number, said: string) {
    const closing = card(formId(id));
    if (closing?.kind === "form" && closing.said === null) {
      changed(closing.id, (card) => ({ ...card, said }));
    }
  }

  function settled(outcome: Outcome, from: From | null) {
    advanceTurn();
    const { card: of } = outcome;
    const cards =
      of === null
        ? chat.cards
        : chat.cards.filter((card) => card.id !== formId(of));
    const chip: Card = {
      kind: "settled",
      fresh: false,
      id: besideId("settled", chat.lines, cards),
      outcome,
      after: chat.lines.length,
      from,
    };
    change({ ...chat, cards: [...cards, chip] });
  }

  function triedAgain(from: From | null): readonly Card[] {
    return chat.cards.map((card) =>
      card.kind === "failed" &&
      card.tried !== "yes" &&
      card.from?.topic === from?.topic
        ? { ...card, tried: "yes" }
        : card,
    );
  }

  function failed({ failure, detail, at = 0 }: FailedEvent, from: From | null) {
    const card: Card = {
      kind: "failed",
      fresh: !quiet,
      id: besideId("failed", chat.lines, chat.cards),
      failure,
      detail,
      at,
      tried: "no",
      after: chat.lines.length,
      from,
    };
    const cards = [...(from === null ? chat.cards : triedAgain(from)), card];
    if (from === null) {
      waitedFrom = cards.length;
    }
    change({ ...chat, cards });
  }

  function retried(from: From | null) {
    if (from === null) {
      waitedFrom = chat.cards.length;
    }
    change({ ...chat, cards: triedAgain(from) });
  }

  function advanceTurn() {
    waitedFrom = chat.cards.length;
    if (chat.waitsOnOwner) {
      change({ ...chat });
    }
  }

  function hear(event: LinkEvent, from: From | null = null) {
    if (event.kind === "from") {
      hear(event.event, event.from);
    } else if (event.kind === "line") {
      receive(event.line, from);
    } else if (event.kind === "turn") {
      advanceTurn();
    } else if (event.kind === "ask") {
      asked(event.ask, from);
    } else if (event.kind === "decided") {
      answered(event.id, event.ok ? "allowed" : "declined");
    } else if (event.kind === "lapsed") {
      answered(event.id, "lapsed");
    } else if (event.kind === "ran") {
      answered(event.id, "done", event.came);
    } else if (event.kind === "failed") {
      failed(event, from);
    } else if (event.kind === "job") {
      handed(event.job);
    } else if (event.kind === "jobNow") {
      heardJob(event.now);
    } else if (event.kind === "jobStopFailed") {
      notStopping(event.id);
    } else if (event.kind === "named") {
      change({
        ...chat,
        rooms: new Map([
          ...chat.rooms,
          [roomKey(event.channel, event.place), event.room],
        ]),
      });
    } else if (event.kind === "form") {
      formed(event.form, from);
    } else if (event.kind === "formClosed") {
      formClosed(event.id, event.said);
    } else if (event.kind === "outcome") {
      settled(event.outcome, from);
    } else if (event.kind === "retried") {
      retried(from);
    } else if (event.kind === "again" || event.kind === "recalling") {
      waitedFrom = 0;
      change({
        ...EMPTY,
        id: chat.id,
        leaving: chat.leaving,
        kept: chat.kept,
        record: chat.record,
        replying: chat.replying,
        looked: chat.looked,
        drafts: chat.drafts,
        tooLarge: chat.tooLarge,
        pictures: chat.pictures,
        rooms: chat.rooms,
        jobs: chat.jobs,
        stoppingJobs: chat.stoppingJobs,
        opened: chat.opened,
        unfolded: chat.unfolded,
        topics: chat.topics,
        defaultUnread: chat.defaultUnread,
        arranges: chat.arranges,
        instructs: chat.instructs,
        defaultInstructions: chat.defaultInstructions,
      });
    } else if (event.kind === "topics") {
      change({
        ...chat,
        topics: event.list,
        kept: chat.kept.filter((talk) => isListed(talk.topic, event.list)),
        defaultUnread: event.defaultUnread,
        arranges: event.arranges === true,
        instructs: event.instructs === true,
        defaultInstructions: event.defaultInstructions ?? "",
      });
    } else if (event.kind === "topic") {
      change({ ...chat, topic: event.topic });
    } else if (event.kind === "working") {
      if (event.busy !== chat.working) {
        change({ ...chat, working: event.busy });
      }
    } else if (event.kind === "kept") {
      const kept = event.files.flatMap(({ id, path }) => {
        const uri = carrying.get(id);
        return uri === undefined ? [] : [[path, uri] as const];
      });
      const done = new Set(event.files.map((file) => file.id));
      carrying = new Map([...carrying].filter(([id]) => !done.has(id)));
      if (kept.length > 0) {
        change({ ...chat, pictures: new Map([...chat.pictures, ...kept]) });
      }
    } else if (event.kind === "closed") {
      carrying = new Map();
      owed = 0;
      aim ??= { topic: chat.topic };
      if (chat.working) {
        change({ ...chat, working: false });
      }
    }
  }

  function sayAgain() {
    if (!names) {
      unheard = [];
    }
    for (const sent of unheard) {
      link.say(sent.text, sent.quote, sent.carried, sent.id, sent.topic);
    }
  }

  function carriesOn(shown: readonly Item[], next: readonly Item[]): boolean {
    const last = shown.at(-1);
    if (last === undefined) {
      return next.length === 0;
    }
    const at = next.findLastIndex((item) => item.id === last.id);
    return at >= 0 && next.length - 1 - at <= SHOWN_FIRST;
  }

  function isListed(
    topic: string | null,
    topics: readonly TopicInfo[],
  ): boolean {
    return topic === null || topics.some((one) => one.id === topic);
  }

  function keptAfter(before: Placed, topic: string | null): readonly Placed[] {
    const others = chat.kept.filter(
      (talk) => talk.topic !== topic && talk.topic !== before.topic,
    );
    const stays =
      before.topic !== topic &&
      !strayed.has(before.id) &&
      !forgotten.has(before.id) &&
      before.items.length > 0 &&
      isListed(before.topic, chat.topics);
    return [...(stays ? [{ ...before, working: false }] : []), ...others].slice(
      0,
      keeps,
    );
  }

  function goBackTo(talk: Placed) {
    const { id, topic, lines, cards, items, days, record } = talk;
    const kept = keptAfter(talkNow(), topic);
    live = false;
    early = [];
    shownTopic = topic;
    waitedFrom = talk.waitedFrom;
    show({
      ...chat,
      id,
      topic,
      lines,
      cards,
      items,
      days,
      record,
      kept,
      leaving: null,
      replying: null,
      held: null,
      sought: null,
      working: false,
      waitsOnOwner: waitingNow(cards),
    });
  }

  function talkNow(): Placed {
    return (
      chat.leaving ?? {
        id: chat.id,
        topic: chat.topic,
        lines: chat.lines,
        items: chat.items,
        days: chat.days,
        record: chat.record,
        working: chat.working && !chat.waitsOnOwner,
        cards: chat.cards,
        waitedFrom,
      }
    );
  }

  function caughtUp() {
    const heard = early;
    const showing = chat;
    const before = talkNow();
    early = [];
    quiet = true;
    for (const event of heard) {
      hear(event);
    }
    quiet = false;
    const { topic, cards } = chat;
    const stays = topic === shownTopic;
    const known = stays
      ? showing
      : chat.kept.find((talk) => talk.topic === topic);
    const was =
      talks > 0 &&
      known !== undefined &&
      carriesOn(known.items, itemsOf(chat.lines, cards))
        ? known
        : null;
    const lines = shared(was?.lines ?? [], chat.lines);
    const items = shared(was?.items ?? [], itemsOf(lines, cards), drawnOf);
    shownTopic = topic;
    talks += was === null ? 1 : 0;
    show({
      ...chat,
      ...(was === null
        ? { id: String(talks), leaving: before }
        : stays
          ? {}
          : { id: was.id, leaving: null }),
      kept:
        was === null || stays
          ? chat.kept.filter((talk) => talk.topic !== topic)
          : keptAfter(before, topic),
      replying: stays ? chat.replying : null,
      lines,
      days: sameOr(was?.days, daysOf(lines, now())),
      items,
      waitsOnOwner: waitingNow(cards),
      record: was === null ? chat.record + 1 : recordAfter(was, items),
    });
  }

  function recordAfter(
    was: Pick<Chat, "items" | "record">,
    items: readonly Item[],
  ): number {
    const same =
      items.length === was.items.length &&
      items.every((item, at) => item.id === was.items[at]?.id);
    return same ? was.record : Math.max(was.record, chat.record) + 1;
  }

  function toldTopic(): string | null {
    const told = early.findLast((event) => event.kind === "topic");
    return told?.kind === "topic" ? told.topic : null;
  }

  function goesOnToAim(): boolean {
    if (owed > 1) {
      owed -= 1;
      return true;
    }
    if (
      owed === 0 &&
      aim !== null &&
      aim.topic !== toldTopic() &&
      link.openTopic(aim.topic)
    ) {
      owed = 1;
      return true;
    }
    return false;
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      keepTicking(chat);
      heard ??=
        back?.addEventListener("hardwareBackPress", () => {
          if (chat.looked === null && chat.held === null) {
            return false;
          }
          change({ ...chat, looked: null, held: null });
          return true;
        }) ?? null;
      close ??= link.open((event) => {
        if (event.kind === "taken") {
          unheard = unheard.filter((sent) => sent.id !== event.id);
        } else if (event.kind === "again" || event.kind === "recalling") {
          live = false;
          early = [event];
        } else if (event.kind === "forgot") {
          forgotten.add(talkNow().id);
          change({ ...chat, kept: [] });
        } else if (event.kind === "closed") {
          early = [];
          hear(event);
        } else if (event.kind === "recalled") {
          caughtUp();
          aim ??= { topic: chat.topic };
        } else if (event.kind === "live") {
          if (goesOnToAim()) {
            early = [];
            return;
          }
          owed = 0;
          aim = null;
          live = true;
          ahead = event.at === null ? 0 : now().getTime() - event.at;
          names = event.at !== null;
          caughtUp();
          sayAgain();
        } else if (live) {
          hear(event);
        } else {
          early = [...early, event];
        }
      });
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          close?.();
          close = null;
          heard?.remove();
          heard = null;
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
      const carried = chat.drafts.map(({ id, name, data }) => ({
        id,
        name,
        data,
      }));
      const waiting = carrying;
      carrying = new Map([
        ...waiting,
        ...chat.drafts
          .filter((draft) => draft.image)
          .map((draft) => [draft.id, draft.uri] as const),
      ]);
      named += 1;
      const id = `${now().getTime().toString(36)}-${named.toString(36)}-${Math.random().toString(36).slice(2)}`;
      const topic = chat.topic;
      if (!link.say(said, quote, carried, id, topic)) {
        carrying = waiting;
        return false;
      }
      if (names) {
        unheard = [...unheard, { id, text: said, quote, carried, topic }];
      }
      if (chat.replying !== null || chat.drafts.length > 0 || chat.tooLarge) {
        change({ ...chat, replying: null, drafts: [], tooLarge: false });
      }
      return true;
    },
    answerForm(id, values) {
      const filling = card(formId(id));
      if (
        !live ||
        filling?.kind !== "form" ||
        filling.sent ||
        filling.said !== null ||
        (values !== null && filling.form.onPc) ||
        !link.answerForm(id, values)
      ) {
        return false;
      }
      changed(filling.id, (card) => ({ ...card, sent: true }));
      return true;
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
        change({ ...chat, opened: id, clock: pcClock() });
      }
    },
    closeJob(id) {
      if (chat.opened === id) {
        change({ ...chat, opened: null });
      }
    },
    unfold(long) {
      change({ ...chat, unfolded: long });
    },
    fold() {
      if (chat.unfolded !== null) {
        change({ ...chat, unfolded: null });
      }
    },
    stopJob(id) {
      if (chat.stoppingJobs.has(id) || !link.stopJob(id)) {
        return;
      }
      clearTimeout(stops.get(id));
      stops.set(
        id,
        setTimeout(() => {
          stops.delete(id);
          notStopping(id);
        }, stopFor),
      );
      change({
        ...chat,
        stoppingJobs: new Set([...chat.stoppingJobs, id]),
        clock: pcClock(),
      });
    },
    openTopic(topic) {
      if (topic === (aim === null ? chat.topic : aim.topic)) {
        return true;
      }
      const before = aim;
      aim = { topic };
      const back = chat.kept.find((talk) => talk.topic === topic);
      if (back !== undefined) {
        goBackTo(back);
      }
      const recalled = back !== undefined || link.recall(topic);
      if (link.openTopic(topic)) {
        owed += 1;
        return true;
      }
      aim = recalled ? aim : before;
      return recalled;
    },
    arrived(id) {
      if (chat.leaving !== null && id === chat.id) {
        change({
          ...chat,
          kept: keptAfter(chat.leaving, chat.topic),
          leaving: null,
        });
      }
    },
    stray(id, far) {
      if (far) {
        strayed.add(id);
      } else {
        strayed.delete(id);
      }
    },
    addTopic(name) {
      const trimmed = name.trim();
      if (trimmed === "" || Array.from(trimmed).length > MAX_TOPIC_NAME) {
        return false;
      }
      if (!link.addTopic(trimmed)) {
        return false;
      }
      if (chat.replying !== null) {
        change({ ...chat, replying: null });
      }
      return true;
    },
    removeTopic(id) {
      if (id === "") {
        return;
      }
      link.removeTopic(id);
    },
    instructTopic(id, before, instructions) {
      const written = instructions.trim();
      return (
        chat.instructs &&
        Array.from(written).length <= MAX_INSTRUCTIONS &&
        link.instructTopic(id, before, written)
      );
    },
    arrangeTopics(ids) {
      if (chat.arranges && link.arrangeTopics(ids)) {
        change({ ...chat, topics: inOrder(chat.topics, ids) });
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
    hold(held) {
      change({ ...chat, held });
    },
    letGo() {
      if (chat.held !== null) {
        change({ ...chat, held: null });
      }
    },
    look(pictures, id) {
      const at = pictures.findIndex((picture) => picture.id === id);
      if (at >= 0 && chat.held === null) {
        dismiss();
        change({ ...chat, looked: { pictures, at } });
      }
    },
    lookBeside(by) {
      const looked = chat.looked;
      if (looked === null) {
        return;
      }
      const at = Math.min(
        looked.pictures.length - 1,
        Math.max(0, looked.at + by),
      );
      if (at !== looked.at) {
        change({ ...chat, looked: { ...looked, at } });
      }
    },
    lookAway() {
      if (chat.looked !== null) {
        change({ ...chat, looked: null });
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
        !live ||
        asked?.kind !== "ask" ||
        asked.answer !== "waiting" ||
        !asked.ask.answerable ||
        !link.decide(id, ok)
      ) {
        return;
      }
      changed(asked.id, (card) => ({ ...card, answer: "sent" }));
    },
    retry(id) {
      const failure = card(id);
      if (
        !live ||
        failure?.kind !== "failed" ||
        failure.tried !== "no" ||
        failure.failure === "key" ||
        (failure.from === null && lastOwn(chat.items)?.id !== id) ||
        !link.retry(failure.from?.topic ?? chat.topic)
      ) {
        return;
      }
      changed(id, (card) => ({ ...card, tried: "sent" }));
    },
  };
}
