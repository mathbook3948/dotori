import type { LinkEvent } from "./link";

export type Drawer = {
  readonly names: () => readonly string[];
  readonly read: (name: string) => string | null;
  readonly write: (name: string, words: string) => void;
  readonly forget: (name: string) => void;
  readonly clear?: () => void;
};

export type Shelf = {
  readonly begin: () => void;
  readonly hear: (line: string, event: LinkEvent) => void;
  readonly recall: (topic?: string | null) => readonly string[] | null;
  readonly close: () => void;
};

export const KEPT_SAID = 120;

export const WRITE_AFTER_MS = 1_000;

const LAST = "last";

const KNOWN = "known";

const CONVERSATION = "conversation-";

const SAID: ReadonlySet<LinkEvent["kind"]> = new Set<LinkEvent["kind"]>([
  "line",
  "turn",
  "from",
  "ask",
  "decided",
  "lapsed",
  "ran",
  "failed",
  "retried",
  "form",
  "formClosed",
  "outcome",
  "job",
]);

function knownAs(event: LinkEvent): string | null {
  if (event.kind === "persona" || event.kind === "topics") {
    return event.kind;
  }
  return event.kind === "named"
    ? `named ${JSON.stringify([event.channel, event.place])}`
    : null;
}

function drawerOf(topic: string | null): string {
  return `${CONVERSATION}${encodeURIComponent(topic ?? "")}`;
}

function listed(written: string | null): readonly unknown[] | null {
  if (written === null) {
    return null;
  }
  try {
    const list: unknown = JSON.parse(written);
    return Array.isArray(list) ? list : null;
  } catch {
    return null;
  }
}

function isLine(line: unknown): line is string {
  return typeof line === "string";
}

type Conversation = {
  readonly topic: string | null;
  readonly opening: string | null;
  readonly jobs: ReadonlyMap<string, string>;
  readonly said: readonly string[];
};

const NOTHING_SAID: Conversation = {
  topic: null,
  opening: null,
  jobs: new Map(),
  said: [],
};

export const NO_SHELF: Shelf = {
  begin() {},
  hear() {},
  recall: () => null,
  close() {},
};

export function shelfOver(
  drawer: Drawer,
  writeAfter: number = WRITE_AFTER_MS,
): Shelf {
  let known: ReadonlyMap<string, string> = new Map(
    (listed(drawer.read(KNOWN)) ?? []).flatMap((pair) => {
      const [name, line]: readonly unknown[] = Array.isArray(pair) ? pair : [];
      return isLine(name) && isLine(line) ? [[name, line] as const] : [];
    }),
  );
  let now = NOTHING_SAID;
  let whole = false;
  let closed = false;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function wait() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  function write() {
    wait();
    if (whole && !closed) {
      drawer.write(KNOWN, JSON.stringify([...known]));
      drawer.write(
        drawerOf(now.topic),
        JSON.stringify([
          ...(now.opening === null ? [] : [now.opening]),
          ...now.jobs.values(),
          ...now.said,
        ]),
      );
    }
  }

  function writeLast(topic: string | null) {
    if (!closed) {
      drawer.write(LAST, JSON.stringify([topic]));
    }
  }

  function lastTopic(): string | null {
    const topic = listed(drawer.read(LAST))?.[0];
    return isLine(topic) ? topic : null;
  }

  function read(topic: string | null): readonly string[] | null {
    return listed(drawer.read(drawerOf(topic)))?.filter(isLine) ?? null;
  }

  function keepOnly(topics: readonly string[]) {
    const stay = new Set([null, ...topics].map(drawerOf));
    if (!stay.has(drawerOf(now.topic))) {
      whole = false;
    }
    for (const name of drawer.names()) {
      if (name.startsWith(CONVERSATION) && !stay.has(name)) {
        drawer.forget(name);
      }
    }
  }

  return {
    begin() {
      write();
      now = NOTHING_SAID;
      whole = false;
    },
    hear(line, event) {
      const name = knownAs(event);
      if (event.kind === "live") {
        whole = true;
        write();
        writeLast(now.topic);
        return;
      }
      if (event.kind === "topic") {
        now = { ...now, topic: event.topic, opening: line };
      } else if (event.kind === "jobNow") {
        now = { ...now, jobs: new Map([...now.jobs, [event.now.id, line]]) };
      } else if (SAID.has(event.kind)) {
        now = { ...now, said: [...now.said, line].slice(-KEPT_SAID) };
      } else if (name !== null) {
        known = new Map([...known, [name, line]]);
      } else {
        return;
      }
      if (event.kind === "topics") {
        keepOnly(event.list.map((topic) => topic.id));
      }
      if (whole) {
        timer ??= setTimeout(write, writeAfter);
      }
    },
    recall(topic) {
      write();
      if (topic === undefined) {
        const said = read(lastTopic()) ?? read(null);
        return said === null ? null : [...known.values(), ...said];
      }
      const said = read(topic);
      if (said !== null) {
        writeLast(topic);
      }
      return said;
    },
    close() {
      wait();
      closed = true;
      for (const name of drawer.names()) {
        drawer.forget(name);
      }
    },
  };
}

export type Sealing = {
  readonly seal: (place: string, words: string) => string | undefined;
  readonly open: (place: string, sealed: string) => string | undefined;
};

export function sealedDrawer(files: Drawer, sealing: Sealing): Drawer {
  return {
    names: files.names,
    read(name) {
      const sealed = files.read(name);
      return sealed === null ? null : (sealing.open(name, sealed) ?? null);
    },
    write(name, words) {
      const sealed = sealing.seal(name, words);
      if (sealed !== undefined) {
        files.write(name, sealed);
      }
    },
    forget: files.forget,
  };
}

export function memoryDrawer(): Drawer {
  const kept = new Map<string, string>();
  return {
    names: () => [...kept.keys()],
    read: (name) => kept.get(name) ?? null,
    write(name, words) {
      kept.set(name, words);
    },
    forget(name) {
      kept.delete(name);
    },
  };
}
