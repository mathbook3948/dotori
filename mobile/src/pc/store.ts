import type { Link, LinkEvent } from "../link/link";
import {
  WAITS_IT_OUT,
  type JoinFailure,
  type Opened,
  type Pairing,
  type Pc,
} from "../link/pairing";
import { store, type Store } from "../store";
import { reached, told } from "./pcs";

export type Phase =
  "starting" | "unpaired" | "stuck" | "connecting" | "open" | "lost";

export type Connection = {
  readonly phase: Phase;
  readonly pc: Pc | null;
  readonly joining: boolean;
  readonly failure: JoinFailure | null;
  readonly blocked: JoinFailure | null;
  readonly pulling: boolean;
};

export type ConnectionStore = Store<Connection> & {
  readonly join: (code: string) => Promise<boolean>;
  readonly refresh: () => Promise<void>;
  readonly link: Link;
};

export const RETRY_MS: readonly number[] = [1_000, 2_000, 4_000, 8_000, 15_000];

const HEAD_START_MS = 800;

const WELCOMES = 2;

type Dialed =
  | (Extract<Opened, { readonly kind: "opened" }> & { readonly key: string })
  | (Extract<Opened, { readonly kind: "failed" }> & {
      readonly removed: boolean;
    });

const STARTING: Connection = {
  phase: "starting",
  pc: null,
  joining: false,
  failure: null,
  blocked: null,
  pulling: false,
};

export function connectionStore(
  pairing: Pairing,
  retries: readonly number[] = RETRY_MS,
  headStart: number = HEAD_START_MS,
): ConnectionStore {
  let state = STARTING;
  const listeners = new Set<() => void>();
  const receivers = new Set<(event: LinkEvent) => void>();
  let known: readonly Pc[] = [];
  let current: Link | null = null;
  let unhear: (() => void) | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let attempt = 0;
  let running = false;
  let round = 0;
  let forgotten = false;
  let stopping: ReturnType<typeof setTimeout> | null = null;

  function change(next: Connection) {
    state =
      next.phase === "connecting" || !next.pulling
        ? next
        : { ...next, pulling: false };
    for (const listener of listeners) {
      listener();
    }
  }

  function wait() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  }

  function tell(event: LinkEvent) {
    for (const receive of receivers) {
      receive(event);
    }
  }

  function tellNothingSaid() {
    tell({ kind: "forgot" });
    tell({ kind: "recalling" });
    tell({ kind: "topics", list: [], defaultUnread: false });
    tell({ kind: "recalled" });
  }

  function attach(opened: Link) {
    wait();
    forgotten = false;
    letGo();
    current = opened;
    attempt = 0;
    tell({ kind: "again" });
    unhear = opened.open(hear);
    change({
      ...state,
      phase: "open",
      failure: null,
      blocked: null,
    });
  }

  function letGo() {
    unhear?.();
    unhear = null;
    if (current !== null) {
      current.close();
      current = null;
      tell({ kind: "closed" });
    }
  }

  function know(next: readonly Pc[]) {
    const same = JSON.stringify(next) === JSON.stringify(known);
    known = next;
    if (same) {
      return;
    }
    void pairing.keep(next).catch(() => {});
  }

  function hear(event: LinkEvent) {
    if (event.kind === "pcs") {
      know(told(known, event.pcs, event.gone));
      return;
    }
    if (event.kind === "closed") {
      letGo();
      lost();
      return;
    }
    tell(event);
  }

  function lost() {
    if (!running || state.pc === null) {
      return;
    }
    wait();
    change({ ...state, phase: "lost" });
    const pause = retries[Math.min(attempt, retries.length - 1)] ?? 0;
    attempt += 1;
    timer = setTimeout(() => {
      timer = null;
      void connect();
    }, pause);
  }

  function dial(): Promise<Dialed> {
    return new Promise((settle) => {
      const [first, ...rest] = known;
      let others: readonly Pc[] = rest;
      let left = known.length;
      let why: JoinFailure | null = null;
      let done = false;
      let removed = false;
      let waiting: ReturnType<typeof setTimeout> | null = null;

      function finish(dialed: Dialed) {
        done = true;
        if (waiting !== null) {
          clearTimeout(waiting);
        }
        settle(dialed);
      }

      async function call(pc: Pc) {
        const opened = await pairing.open(pc);
        left -= 1;
        if (opened.kind === "opened") {
          if (done) {
            opened.link.close();
          } else {
            finish({ ...opened, key: pc.key });
          }
          return;
        }
        if (opened.kind === "removed") {
          removed = true;
          why = WAITS_IT_OUT;
        } else if (why !== WAITS_IT_OUT) {
          why = opened.why;
        }
        callOthers();
        if (left === 0 && !done) {
          finish({ kind: "failed", why: why ?? WAITS_IT_OUT, removed });
        }
      }

      function callOthers() {
        if (done) {
          return;
        }
        const calling = others;
        others = [];
        for (const pc of calling) {
          void call(pc);
        }
      }

      if (first === undefined) {
        finish({ kind: "failed", why: WAITS_IT_OUT, removed });
        return;
      }
      waiting = setTimeout(callOthers, headStart);
      void call(first);
    });
  }

  async function connect() {
    if (!running || known.length === 0) {
      return;
    }
    wait();
    round += 1;
    const mine = round;
    if (state.phase !== "lost") {
      change({ ...state, phase: "connecting" });
    }
    const opened = await dial();
    if (mine !== round || !running) {
      if (opened.kind === "opened") {
        opened.link.close();
      }
      return;
    }
    if (opened.kind === "opened") {
      know(reached(known, opened.key, opened.address));
      change({ ...state, pc: known[0] ?? state.pc });
      attach(opened.link);
      return;
    }
    if (opened.removed && !forgotten) {
      forgotten = true;
      tellNothingSaid();
      await pairing.forget().catch(() => {});
      if (mine !== round || !running) {
        return;
      }
    }
    if (opened.why === WAITS_IT_OUT) {
      lost();
      return;
    }
    change({ ...state, phase: "stuck", blocked: opened.why });
  }

  function recall(topic?: string | null): boolean {
    const events = pairing.recall(topic);
    for (const event of events ?? []) {
      tell(event);
    }
    return events !== null;
  }

  async function meet(pc: Pc) {
    const other = state.pc !== null && state.pc.key !== pc.key;
    known = [pc];
    await pairing.keep(known);
    round += 1;
    wait();
    letGo();
    if (other) {
      tellNothingSaid();
    }
    change({
      phase: "connecting",
      pc,
      joining: false,
      failure: null,
      blocked: null,
      pulling: state.pulling,
    });
    await connect();
  }

  async function welcomed(again = 0): Promise<boolean> {
    const free = () => running && state.pc === null && !state.joining;
    const said = free() ? await askedIn() : null;
    if (said === null || !free()) {
      return false;
    }
    if (said !== "busy") {
      change({ ...state, joining: true });
      const joined = await pairing.join(said.code);
      if (joined.kind === "joined") {
        await meet(joined.pc);
        return true;
      }
      change({ ...state, joining: false });
    }
    const pause = again < WELCOMES ? retries[again] : undefined;
    if (pause === undefined) {
      return false;
    }
    await new Promise<void>((then) => {
      setTimeout(then, pause);
    });
    return await welcomed(again + 1);
  }

  async function askedIn(): Promise<{ readonly code: string } | "busy" | null> {
    try {
      const code = await pairing.welcomed?.();
      return typeof code === "string" ? { code } : null;
    } catch {
      return "busy";
    }
  }

  async function start() {
    if (state.pc !== null) {
      await connect();
      return;
    }
    // ast-grep-ignore
    // react-doctor-disable-next-line react-doctor/async-defer-await
    const kept = await pairing.kept();
    if (!running || state.pc !== null) {
      return;
    }
    const pc = kept[0];
    if (pc === undefined) {
      if (!(await welcomed()) && running && state.pc === null) {
        change({ ...state, phase: "unpaired" });
      }
      return;
    }
    known = kept;
    if (!recall()) {
      tellNothingSaid();
    }
    change({ ...state, phase: "connecting", pc });
    await connect();
  }

  function stop() {
    running = false;
    round += 1;
    wait();
    letGo();
  }

  return {
    subscribe(listener) {
      listeners.add(listener);
      if (stopping !== null) {
        clearTimeout(stopping);
        stopping = null;
      }
      if (!running) {
        running = true;
        void start();
      }
      return () => {
        listeners.delete(listener);
        if (listeners.size === 0 && stopping === null) {
          stopping = setTimeout(() => {
            stopping = null;
            if (listeners.size === 0) {
              stop();
            }
          }, 0);
        }
      };
    },
    snapshot: () => state,
    async refresh() {
      if (!running || state.pc === null || state.joining) {
        return;
      }
      letGo();
      attempt = 0;
      change({ ...state, phase: "connecting", pulling: true });
      await connect();
    },
    async join(code) {
      const said = code.trim();
      if (said === "" || state.joining) {
        return false;
      }
      change({ ...state, joining: true, failure: null });
      const joined = await pairing.join(said);
      if (joined.kind === "failed") {
        change({ ...state, joining: false, failure: joined.why });
        return false;
      }
      await meet(joined.pc);
      return true;
    },
    link: {
      open(receive) {
        receivers.add(receive);
        return () => {
          receivers.delete(receive);
        };
      },
      say: (text, quote, carried, id, topic) =>
        current?.say(text, quote, carried, id, topic) ?? false,
      decide: (id, ok) => current?.decide(id, ok) ?? false,
      retry: (topic) => current?.retry(topic) ?? false,
      stopJob: (id) => current?.stopJob(id) ?? false,
      readFile: (path, at) => current?.readFile(path, at) ?? false,
      answerForm: (id, values) => current?.answerForm(id, values) ?? false,
      watchScreen: () => current?.watchScreen() ?? false,
      nextFrame: () => current?.nextFrame() ?? false,
      toScreen: (line) => current?.toScreen(line) ?? false,
      glance: () => current?.glance() ?? false,
      find: (query, before) => current?.find(query, before) ?? false,
      past: (id, toward) => current?.past(id, toward) ?? false,
      routines: () => current?.routines() ?? false,
      turnRoutine: (id, on) => current?.turnRoutine(id, on) ?? false,
      removeRoutine: (id) => current?.removeRoutine(id) ?? false,
      skills: () => current?.skills() ?? false,
      skill: (name) => current?.skill(name) ?? false,
      removeSkill: (name, base) => current?.removeSkill(name, base) ?? false,
      changeSkill: (name, base, body) =>
        current?.changeSkill(name, base, body) ?? false,
      memory: (query) => current?.memory(query) ?? false,
      fact: (id) => current?.fact(id) ?? false,
      forgetFact: (id) => current?.forgetFact(id) ?? false,
      splitFact: (id) => current?.splitFact(id) ?? false,
      splitAlias: (id) => current?.splitAlias(id) ?? false,
      splitGroupName: (id) => current?.splitGroupName(id) ?? false,
      leaveGroup: (entity, group) =>
        current?.leaveGroup(entity, group) ?? false,
      settings: (part) => current?.settings(part) ?? false,
      setSetting: (part, row, value, was) =>
        current?.setSetting(part, row, value, was) ?? false,
      vault: () => current?.vault() ?? false,
      changeSecret: (name, hosts, id, value) =>
        current?.changeSecret(name, hosts, id, value) ?? false,
      forgetSecret: (name) => current?.forgetSecret(name) ?? false,
      changeSite: (name, site, id, password, trusted) =>
        current?.changeSite(name, site, id, password, trusted) ?? false,
      unlinkSite: (name) => current?.unlinkSite(name) ?? false,
      connectors: () => current?.connectors() ?? false,
      addConnector: (input) => current?.addConnector(input) ?? false,
      changeConnector: (input) => current?.changeConnector(input) ?? false,
      connectorLogin: (step) => current?.connectorLogin(step) ?? false,
      removeConnector: (name) => current?.removeConnector(name) ?? false,
      setScriptConnectorAsk: (name, ask) =>
        current?.setScriptConnectorAsk(name, ask) ?? false,
      removeScriptConnector: (name) =>
        current?.removeScriptConnector(name) ?? false,
      usage: (span) => current?.usage(span) ?? false,
      watched: (watched, topic) => current?.watched(watched, topic) ?? false,
      notices: (stays, push) => current?.notices(stays, push) ?? false,
      openTopic: (topic) => current?.openTopic(topic) ?? false,
      recall,
      addTopic: (name) => current?.addTopic(name) ?? false,
      removeTopic: (id) => current?.removeTopic(id) ?? false,
      instructTopic: (id, before, instructions) =>
        current?.instructTopic(id, before, instructions) ?? false,
      arrangeTopics: (ids) => current?.arrangeTopics(ids) ?? false,
      close() {
        receivers.clear();
      },
    },
  };
}

export type DraftStore = Store<string> & {
  readonly write: (text: string) => void;
};

export function draftStore(): DraftStore {
  const draft = store("");
  return {
    subscribe: draft.subscribe,
    snapshot: draft.snapshot,
    write: draft.change,
  };
}

export type ScanGate = {
  readonly open: () => void;
  readonly take: () => boolean;
};

export function scanGate(): ScanGate {
  let waiting = false;
  return {
    open() {
      waiting = true;
    },
    take() {
      const first = waiting;
      waiting = false;
      return first;
    },
  };
}

export type Step = "greeting" | "joining";

export type StepStore = Store<Step> & {
  readonly go: (step: Step) => void;
  readonly forget: () => void;
};

export function stepStore(connection: ConnectionStore): StepStore {
  const chosen = store<Step | null>(null);
  return {
    subscribe(listener) {
      const unhear = chosen.subscribe(listener);
      const leave = connection.subscribe(listener);
      return () => {
        unhear();
        leave();
      };
    },
    snapshot: () =>
      chosen.snapshot() ??
      (connection.snapshot().phase === "stuck" ? "joining" : "greeting"),
    go: chosen.change,
    forget: () => chosen.change(null),
  };
}
