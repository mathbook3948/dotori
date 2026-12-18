import type { Link, LinkEvent } from "../link/link";
import type { JoinFailure, Pairing, Pc } from "../link/pairing";

export type Phase =
  "starting" | "unpaired" | "joining" | "connecting" | "open" | "lost";

export type Connection = {
  readonly phase: Phase;
  readonly pc: Pc | null;
  readonly failure: JoinFailure | null;
};

export type ConnectionStore = {
  readonly subscribe: (listener: () => void) => () => void;
  readonly snapshot: () => Connection;
  readonly join: (code: string) => Promise<boolean>;
  readonly link: Link;
};

export const RETRY_MS: readonly number[] = [1_000, 2_000, 4_000, 8_000, 15_000];

const STARTING: Connection = { phase: "starting", pc: null, failure: null };

export function connectionStore(
  pairing: Pairing,
  retries: readonly number[] = RETRY_MS,
): ConnectionStore {
  let state = STARTING;
  const listeners = new Set<() => void>();
  const receivers = new Set<(event: LinkEvent) => void>();
  let current: Link | null = null;
  let unhear: (() => void) | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let attempt = 0;
  let running = false;
  let round = 0;

  function change(next: Connection) {
    state = next;
    for (const listener of listeners) {
      listener();
    }
  }

  function letGo() {
    unhear?.();
    unhear = null;
    current?.close();
    current = null;
  }

  function hear(event: LinkEvent) {
    if (event.kind === "closed") {
      letGo();
      lost();
      return;
    }
    for (const receive of receivers) {
      receive(event);
    }
  }

  function lost() {
    if (!running || state.pc === null) {
      return;
    }
    change({ ...state, phase: "lost" });
    const wait = retries[Math.min(attempt, retries.length - 1)] ?? 0;
    attempt += 1;
    timer = setTimeout(() => {
      timer = null;
      void connect();
    }, wait);
  }

  async function connect() {
    const pc = state.pc;
    if (!running || pc === null) {
      return;
    }
    round += 1;
    const mine = round;
    if (state.phase !== "lost") {
      change({ ...state, phase: "connecting" });
    }
    const opened = await pairing.open(pc);
    if (mine !== round || !running) {
      opened?.close();
      return;
    }
    if (opened === null) {
      lost();
      return;
    }
    current = opened;
    attempt = 0;
    unhear = opened.open(hear);
    change({ ...state, phase: "open", failure: null });
  }

  async function start() {
    if (state.pc !== null) {
      await connect();
      return;
    }
    const pc = await pairing.kept();
    if (!running) {
      return;
    }
    if (pc === null) {
      change({ phase: "unpaired", pc: null, failure: null });
      return;
    }
    change({ phase: "connecting", pc, failure: null });
    await connect();
  }

  function stop() {
    running = false;
    round += 1;
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    letGo();
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (!running) {
        running = true;
        void start();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
          stop();
        }
      };
    },
    snapshot: () => state,
    async join(code) {
      const said = code.trim();
      if (said === "" || state.phase === "joining") {
        return false;
      }
      const before = state;
      change({ ...state, phase: "joining", failure: null });
      const joined = await pairing.join(said);
      if (joined.kind === "failed") {
        change({ ...before, failure: joined.why });
        return false;
      }
      await pairing.keep(joined.pc);
      letGo();
      change({ phase: "connecting", pc: joined.pc, failure: null });
      await connect();
      return true;
    },
    link: {
      open(receive) {
        receivers.add(receive);
        return () => {
          receivers.delete(receive);
        };
      },
      say: (text, quote) => current?.say(text, quote) ?? false,
      close() {
        receivers.clear();
      },
    },
  };
}
