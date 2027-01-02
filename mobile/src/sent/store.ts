import type { Chat, ChatStore } from "../chat/store";
import { isImage, sizeOf } from "../attach/names";
import type { Line, Link, LinkEvent, SentFile } from "../link/link";
import { store, type Store } from "../store";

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
  readonly unreadable: ReadonlySet<string>;
};

export type SentStore = Store<Got> & {
  readonly take: (file: SentFile, then: (uri: string) => void) => void;
  readonly see: (lines: readonly Line[]) => void;
};

type Wanted = {
  readonly file: SentFile;
  readonly then: ((uri: string) => void) | null;
};

type Active = Wanted & {
  readonly at: number;
  readonly first: Piece | null;
  readonly again: boolean;
  readonly writing: Writing | null;
};

type Piece = Extract<LinkEvent, { kind: "piece" }>;

export const UNASKED_MOST = 32 * 1024 * 1024;
export const UNASKED_LINES = 30;
export const PIECE_WAIT_MS = 75_000;

export function picturesIn(lines: readonly Line[]): readonly SentFile[] {
  return lines
    .slice(-UNASKED_LINES)
    .reduce<readonly SentFile[]>(
      // react-doctor-disable-next-line react-doctor/no-spread-accumulator-in-reduce
      (files, line) => [...line.files, ...files],
      [],
    )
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
  const got = store<Got>(
    {
      uris: new Map(),
      ratios: new Map(),
      coming: new Map(),
      away: new Set(),
      unreadable: new Set(),
    },
    start,
  );
  let seen: readonly Line[] | null = null;
  let inSight: readonly Line[] = [];
  let left: ReadonlySet<string> = new Set();
  let queue: readonly Wanted[] = [];
  let active: Active | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let linked = true;

  function change(to: Partial<Got>) {
    got.change({ ...got.snapshot(), ...to });
  }

  function came(id: string, part: number) {
    const away = new Set(got.snapshot().away);
    away.delete(id);
    change({ away, coming: new Map([...got.snapshot().coming, [id, part]]) });
  }

  function without(id: string): ReadonlyMap<string, number> {
    return new Map([...got.snapshot().coming].filter(([one]) => one !== id));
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
      cut();
    }
  }

  function next() {
    const [first, ...others] = queue;
    if (!linked || active !== null || first === undefined) {
      return;
    }
    queue = others;
    ask({ ...first, at: 0, first: null, again: false, writing: null });
  }

  function end(ended: Active) {
    rest();
    active = null;
    if (got.snapshot().coming.has(ended.file.id)) {
      change({ coming: without(ended.file.id) });
    }
  }

  function miss(missed: Active) {
    missed.writing?.drop();
    end(missed);
    change({ away: new Set([...got.snapshot().away, missed.file.id]) });
    next();
  }

  function heard(piece: Piece) {
    const now = active;
    if (now === null || piece.path !== now.file.id || piece.at !== now.at) {
      return;
    }
    const first = now.first ?? piece;
    const changed =
      first.modified !== piece.modified || first.size !== piece.size;
    if (piece.data !== null && changed && !now.again) {
      now.writing?.drop();
      came(now.file.id, 0);
      ask({ ...now, at: 0, first: null, again: true, writing: null });
      return;
    }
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
    ask({ ...now, at, first, writing });
  }

  function arrived({ file, then }: Active, uri: string) {
    rest();
    active = null;
    if (isImage(file.name)) {
      void place.ratio(uri).then(
        (ratio) => show(file.id, uri, ratio),
        () => {
          change({
            unreadable: new Set([...got.snapshot().unreadable, file.id]),
          });
          show(file.id, uri, 1);
        },
      );
    } else {
      show(file.id, uri, 1);
    }
    then?.(uri);
    next();
  }

  function show(id: string, uri: string, ratio: number) {
    change({
      coming: without(id),
      uris: new Map([...got.snapshot().uris, [id, uri]]),
      ratios: new Map([...got.snapshot().ratios, [id, ratio]]),
    });
  }

  function lookAtLines() {
    const { lines } = chat.snapshot();
    if (!linked || lines === seen) {
      return;
    }
    seen = lines;
    const ids = new Set(lines.map((line) => line.id));
    inSight = inSight.filter((line) => ids.has(line.id));
    fetchNew([...picturesIn(inSight), ...picturesIn(lines)]);
  }

  function fetchNew(files: readonly SentFile[]) {
    const { pictures } = chat.snapshot();
    const { uris, coming, away } = got.snapshot();
    const known = (id: string) =>
      [pictures, uris, coming, away, left].some((ids) => ids.has(id));
    const fresh = files.filter(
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
      coming: new Map([
        ...coming,
        ...fresh.map((file) => [file.id, 0] as const),
      ]),
    });
    next();
  }

  function startAgain(kept: readonly Wanted[]) {
    rest();
    active?.writing?.drop();
    active = null;
    queue = kept;
    seen = null;
    change({
      coming: new Map(kept.map((one) => [one.file.id, 0] as const)),
      away: new Set(),
    });
  }

  function cut() {
    linked = false;
    startAgain(
      [...(active === null ? [] : [active]), ...queue].filter(
        (one) => one.then !== null,
      ),
    );
  }

  function turned() {
    queue = queue.filter((one) => one.then !== null);
    seen = null;
    const going = [...(active === null ? [] : [active]), ...queue];
    const { coming } = got.snapshot();
    change({
      coming: new Map(
        going.map(({ file }) => [file.id, coming.get(file.id) ?? 0] as const),
      ),
      away: new Set(),
    });
    back();
  }

  function back() {
    linked = true;
    lookAtLines();
    next();
  }

  function start(): () => void {
    const unhear = link.open((event) => {
      if (event.kind === "piece") {
        heard(event);
      } else if (event.kind === "closed") {
        cut();
      } else if (event.kind === "again") {
        turned();
      }
    });
    const unwatch = chat.subscribe(lookAtLines);
    lookAtLines();
    return () => {
      unwatch();
      unhear();
      linked = true;
      startAgain([]);
    };
  }

  return {
    subscribe: got.subscribe,
    snapshot: got.snapshot,
    see(lines) {
      inSight = lines;
      if (linked) {
        fetchNew(picturesIn(lines));
      }
    },
    take(file, then) {
      const uri = got.snapshot().uris.get(file.id);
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
