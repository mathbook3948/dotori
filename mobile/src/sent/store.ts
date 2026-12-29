import type { Chat, ChatStore } from "../chat/store";
import { isImage, sizeOf } from "../attach/names";
import type { Line, Link, LinkEvent, SentFile } from "../link/link";

export type Writing = {
  readonly put: (data: string) => void;
  readonly done: () => string;
  readonly drop: () => void;
};

export type Place = {
  readonly start: (name: string) => Writing;
  readonly ratio: (uri: string) => Promise<number>;
};

export type Got = {
  readonly uris: ReadonlyMap<string, string>;
  readonly ratios: ReadonlyMap<string, number>;
  readonly coming: ReadonlyMap<string, number>;
  readonly away: ReadonlySet<string>;
};

export type SentStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Got;
  readonly take: (file: SentFile, then: (uri: string) => void) => void;
};

type Wanted = {
  readonly file: SentFile;
  readonly then: ((uri: string) => void) | null;
};

type Active = Wanted & {
  readonly at: number;
  readonly modified: number | null;
  readonly writing: Writing | null;
};

type Piece = Extract<LinkEvent, { kind: "piece" }>;

export const UNASKED_MOST = 8 * 1024 * 1024;
export const UNASKED_LINES = 30;
export const PIECE_WAIT_MS = 75_000;

export function picturesIn(lines: readonly Line[]): readonly SentFile[] {
  return lines
    .slice(-UNASKED_LINES)
    .reduce<readonly SentFile[]>((files, line) => [...line.files, ...files], [])
    .filter((file) => isImage(file.name));
}

export function sentStore(
  link: Pick<Link, "open" | "readFile">,
  chat: Pick<ChatStore, "subscribe"> & {
    readonly snapshot: () => Pick<Chat, "lines" | "pictures">;
  },
  place: Place,
  waitFor = PIECE_WAIT_MS,
): SentStore {
  const listeners = new Set<() => void>();
  let got: Got = {
    uris: new Map(),
    ratios: new Map(),
    coming: new Map(),
    away: new Set(),
  };
  let stop: (() => void) | null = null;
  let seen: readonly Line[] | null = null;
  let left: ReadonlySet<string> = new Set();
  let queue: readonly Wanted[] = [];
  let active: Active | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;

  function change(next: Got) {
    got = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function came(id: string, part: number) {
    const away = new Set(got.away);
    away.delete(id);
    change({ ...got, away, coming: new Map([...got.coming, [id, part]]) });
  }

  function without(id: string): ReadonlyMap<string, number> {
    return new Map([...got.coming].filter(([one]) => one !== id));
  }

  function rest() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  function ask(asking: Active) {
    active = asking;
    rest();
    timer = setTimeout(() => miss(asking), waitFor);
    if (!link.readFile(asking.file.id, asking.at)) {
      miss(asking);
    }
  }

  function next() {
    const [first, ...others] = queue;
    if (active !== null || first === undefined) {
      return;
    }
    queue = others;
    ask({ ...first, at: 0, modified: null, writing: null });
  }

  function end(ended: Active) {
    rest();
    active = null;
    if (got.coming.has(ended.file.id)) {
      change({ ...got, coming: without(ended.file.id) });
    }
  }

  function miss(missed: Active) {
    missed.writing?.drop();
    end(missed);
    change({ ...got, away: new Set([...got.away, missed.file.id]) });
    next();
  }

  function heard(piece: Piece) {
    const now = active;
    if (now === null || piece.path !== now.file.id || piece.at !== now.at) {
      return;
    }
    const changed = now.modified !== null && now.modified !== piece.modified;
    if (piece.data === null || changed) {
      miss(now);
      return;
    }
    if (now.then === null && piece.size > UNASKED_MOST) {
      left = new Set([...left, now.file.id]);
      end(now);
      next();
      return;
    }
    const at = now.at + sizeOf(piece.data);
    if (at === now.at && at < piece.size) {
      miss(now);
      return;
    }
    let writing = now.writing;
    try {
      writing ??= place.start(now.file.name);
      writing.put(piece.data);
      if (at >= piece.size) {
        arrived(now, writing.done());
        return;
      }
    } catch {
      miss({ ...now, writing });
      return;
    }
    came(now.file.id, at / piece.size);
    ask({ ...now, at, modified: piece.modified, writing });
  }

  function arrived({ file, then }: Active, uri: string) {
    rest();
    active = null;
    if (isImage(file.name)) {
      void place.ratio(uri).then(
        (ratio) => show(file.id, uri, ratio),
        () => show(file.id, uri, 1),
      );
    } else {
      show(file.id, uri, 1);
    }
    then?.(uri);
    next();
  }

  function show(id: string, uri: string, ratio: number) {
    change({
      ...got,
      coming: without(id),
      uris: new Map([...got.uris, [id, uri]]),
      ratios: new Map([...got.ratios, [id, ratio]]),
    });
  }

  function lookAtLines() {
    const { lines, pictures } = chat.snapshot();
    if (lines === seen) {
      return;
    }
    seen = lines;
    const known = (id: string) =>
      pictures.has(id) ||
      got.uris.has(id) ||
      got.coming.has(id) ||
      got.away.has(id) ||
      left.has(id);
    const fresh = picturesIn(lines).filter(
      (file, n, all) =>
        !known(file.id) && all.findIndex((one) => one.id === file.id) === n,
    );
    if (fresh.length === 0) {
      return;
    }
    queue = [
      ...queue.filter((one) => one.then !== null),
      ...fresh.map((file) => ({ file, then: null })),
      ...queue.filter((one) => one.then === null),
    ];
    change({
      ...got,
      coming: new Map([
        ...got.coming,
        ...fresh.map((file) => [file.id, 0] as const),
      ]),
    });
    next();
  }

  function startAgain() {
    rest();
    active?.writing?.drop();
    active = null;
    queue = [];
    seen = null;
    change({ ...got, coming: new Map(), away: new Set() });
  }

  function start(): () => void {
    const unhear = link.open((event) => {
      if (event.kind === "piece") {
        heard(event);
      } else if (event.kind === "closed") {
        startAgain();
      }
    });
    const unwatch = chat.subscribe(lookAtLines);
    lookAtLines();
    return () => {
      unwatch();
      unhear();
      startAgain();
    };
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      stop ??= start();
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          stop?.();
          stop = null;
        }
      };
    },
    snapshot: () => got,
    take(file, then) {
      const uri = got.uris.get(file.id);
      if (uri !== undefined) {
        then(uri);
        return;
      }
      if (active?.file.id === file.id) {
        active = { ...active, then };
        return;
      }
      queue = [
        { file, then },
        ...queue.filter((one) => one.file.id !== file.id),
      ];
      came(file.id, 0);
      next();
    },
  };
}
