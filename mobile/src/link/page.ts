import type { Device, JoinedPc, RustCalls, WindowLine } from "./rust";
import type { Tab } from "./tab";

export type PageLine = {
  readonly take: () => Uint8Array<ArrayBuffer>;
  readonly hear: (bytes: Uint8Array) => string[];
  readonly pcName: () => string | undefined;
  readonly say: (line: string) => boolean;
  readonly ping: () => boolean;
  readonly free: () => void;
};

export type PageRust = {
  readonly newKey: () => string;
  readonly deviceOf: (key: string) => string;
  readonly codeKey: (code: string) => string;
  readonly PageLine: {
    readonly open: (key: string, name: string, pcKey: string) => PageLine;
    readonly join: (key: string, name: string, code: string) => PageLine;
  };
  readonly newSeal: () => string;
  readonly sealWords: RustCalls["sealWords"];
  readonly openWords: RustCalls["openWords"];
  readonly blocks: (text: string) => string;
  readonly typed: (text: string) => string;
};

export type Socket = {
  readonly send: (bytes: Uint8Array<ArrayBuffer>) => void;
  readonly close: () => void;
};

export type Ears = {
  readonly opened: () => void;
  readonly heard: (data: unknown) => void;
  readonly closed: () => void;
};

export type Place = {
  readonly host: string;
  readonly dial: (path: string, ears: Ears) => Socket;
  readonly ask: (path: string) => Promise<string | null>;
  readonly tab: Tab;
};

export const PING_MS = 15_000;

export const SILENT_MS = 45_000;

const LONGEST_SENT = 512 * 1024;

const ANSWER_MS = 10_000;

const LINE = "/line";

const OWN = "/own";

const OWN_LINK = /^http:\/\/[^/#\s]+\/own\/#[\w-]{64}$/;

function failure(tag: string): Error {
  return Object.defineProperty(new Error(tag), "tag", { value: tag });
}

function named<T>(act: () => T): T {
  try {
    return act();
  } catch (thrown) {
    throw failure(typeof thrown === "string" ? thrown : "Failed");
  }
}

type Settled<T> = {
  readonly promise: Promise<T>;
  readonly resolve: (value: T) => void;
  readonly reject: (why: Error) => void;
};

function settled<T>(): Settled<T> {
  let resolve: Settled<T>["resolve"] = () => {};
  let reject: Settled<T>["reject"] = () => {};
  const promise = new Promise<T>((give, fail) => {
    resolve = give;
    reject = fail;
  });
  return { promise, resolve, reject };
}

type Carried = {
  readonly answered: Promise<string>;
  readonly over: Promise<void>;
  readonly line: WindowLine;
};

function carry(line: PageLine, place: Place, path: string): Carried {
  const answered = settled<string>();
  const over = settled<void>();
  const heard = new Map<number, string>();
  let arrived = 0;
  let read = 0;
  let waiting: ((line: string | undefined) => void) | null = null;
  let heardAt = Date.now();
  let open = false;
  let ended = false;
  let pinged = Date.now();

  function flush() {
    if (ended) {
      return;
    }
    const bytes = line.take();
    for (let at = 0; at < bytes.length; at += LONGEST_SENT) {
      socket.send(bytes.slice(at, at + LONGEST_SENT));
    }
  }

  function end(why: string) {
    if (ended) {
      return;
    }
    ended = true;
    clearInterval(ticking);
    socket.close();
    line.free();
    answered.reject(failure(why));
    over.resolve();
    waiting?.(undefined);
    waiting = null;
  }

  const ticking = setInterval(() => {
    const now = Date.now();
    if (now - heardAt > (open ? SILENT_MS : ANSWER_MS)) {
      end("Refused");
      return;
    }
    if (open && now - pinged >= PING_MS) {
      pinged = now;
      line.ping();
      flush();
    }
  }, 1_000);

  function give(said: string) {
    if (waiting === null) {
      heard.set(arrived, said);
      arrived += 1;
      return;
    }
    const then = waiting;
    waiting = null;
    then(said);
  }

  function hear(data: unknown) {
    if (ended || !(data instanceof ArrayBuffer)) {
      return;
    }
    heardAt = Date.now();
    try {
      for (const said of line.hear(new Uint8Array(data))) {
        give(said);
      }
      flush();
    } catch (thrown) {
      end(typeof thrown === "string" ? thrown : "Refused");
      return;
    }
    const name = line.pcName();
    if (!open && name !== undefined) {
      open = true;
      answered.resolve(name);
    }
  }

  const socket = place.dial(path, {
    opened: flush,
    heard: hear,
    closed: () => end("Refused"),
  });

  return {
    answered: answered.promise,
    over: over.promise,
    line: {
      say(said) {
        if (ended) {
          return false;
        }
        const goes = line.say(said);
        flush();
        return goes;
      },
      next() {
        const said = heard.get(read);
        if (said !== undefined) {
          heard.delete(read);
          read += 1;
        }
        if (said !== undefined || ended) {
          return Promise.resolve(said);
        }
        return new Promise((then) => {
          waiting = then;
        });
      },
      close: () => end("Refused"),
      address: () => place.host,
    },
  };
}

export function webCalls(rust: PageRust, place: Place): RustCalls {
  return {
    newDevice(name): Device {
      const key = named(rust.newKey);
      return { key, device: named(() => rust.deviceOf(key)), name };
    },
    async join(device, code): Promise<JoinedPc> {
      const publicKey = named(() => rust.codeKey(code));
      const line = named(() =>
        rust.PageLine.join(device.key, device.name, code),
      );
      const path = OWN_LINK.test(code) ? `${OWN}${LINE}` : LINE;
      const { answered, over } = carry(line, place, path);
      const name = await answered;
      await over;
      return { publicKey, name, address: place.host };
    },
    async welcomed() {
      const link = await place.ask(OWN);
      return link !== null && OWN_LINK.test(link) ? link : null;
    },
    async open(device, pcKey, addresses): Promise<WindowLine> {
      if (!addresses.includes(place.host)) {
        throw failure("Refused");
      }
      await place.tab.turn();
      const line = named(() =>
        rust.PageLine.open(device.key, device.name, pcKey),
      );
      const carried = carry(line, place, LINE);
      const free = place.tab.held(carried.line.close);
      void carried.over.then(free);
      await carried.answered;
      return carried.line;
    },
    blocks: rust.blocks,
    typed: rust.typed,
    newSeal: () => named(rust.newSeal),
    sealWords: rust.sealWords,
    openWords: rust.openWords,
  };
}
