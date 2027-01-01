import { sizeOf } from "../attach/names";
import { inOrder } from "../arranging/order";
import type { ScreenState } from "../browser/screen";
import { plainBlocks } from "./blocks";
import {
  ROUTINE,
  type Ask,
  type Block,
  type Came,
  type ConnectorList,
  type From,
  type Line,
  type Link,
  type LinkEvent,
  type MemoryList,
  type Origin,
  type Quote,
  type RoutineList,
  type SkillList,
  type TopicInfo,
  type VaultItem,
  type VaultList,
  type VaultNote,
  type SettingsPart,
  type SettingsRow,
} from "./link";
import {
  withoutAlias,
  withoutFact,
  withoutGroupName,
  withoutMember,
} from "./remembered";
import { WAITS_IT_OUT, type Pairing, type Pc } from "./pairing";
import {
  fakeAddConnector,
  fakeChangeConnector,
  fakeRemoveConnector,
  fakeRemoveScriptConnector,
  fakeSetScriptAsk,
  initialConnectors,
  localizedConnectors,
  loginGoing,
  loginUnfound,
  comesBack,
  signedIn,
} from "./fakeConnectors";
import { cardItem } from "../connectors/where";
import {
  SAMPLE_ASK,
  SAMPLE_CONNECTOR_ICONS,
  SAMPLE_JOB_BRIEF,
  SAMPLE_JOB_ASK,
  SAMPLE_JOB_BACK,
  SAMPLE_JOB_LIMIT_ASK,
  SAMPLE_JOB_LIMITED,
  SAMPLE_LIMIT_MS,
  SAMPLE_JOB_STEP_MS,
  SAMPLE_JOB_RAN,
  SAMPLE_JOB_STEPS,
  SAMPLE_JOB_TITLE,
  SAMPLE_JOB_TOLD,
  SAMPLE_BROWSER_DONE,
  SAMPLE_FILL,
  SAMPLE_FILL_ASK,
  SAMPLE_FILLED,
  SAMPLE_KEPT,
  SAMPLE_KEPT_ASK,
  SAMPLE_PAGE,
  SAMPLE_PAGE_ASK,
  SAMPLE_PICTURE,
  SAMPLE_PAGE_URL,
  SAMPLE_CITIES,
  SAMPLE_CONFIRM,
  SAMPLE_PAGE_START,
  sampleHeldPage,
  sampleSpot,
  type SamplePage,
  type SampleSaid,
  SAMPLE_SITE_LOGIN,
  SAMPLE_SITE_LOGIN_ASK,
  SAMPLE_BLOCKS,
  SAMPLE_CARD,
  SAMPLE_CARD_ASK,
  SAMPLE_CHANNEL,
  SAMPLE_CHANNELS,
  SAMPLE_CHANNEL_ASK,
  SAMPLE_CHANNEL_CARD,
  SAMPLE_CHANNEL_TOLD,
  SAMPLE_FAILURE_ASK,
  SAMPLE_FAILURE_DETAIL,
  SAMPLE_FORM,
  SAMPLE_FORM_ASK,
  SAMPLE_FORM_KEPT,
  SAMPLE_FORM_LATER,
  SAMPLE_PLUG,
  SAMPLE_PLUG_ASK,
  SAMPLE_PLUG_KEPT,
  SAMPLE_FILES,
  SAMPLE_FILES_ASK,
  SAMPLE_FILES_TEXT,
  SAMPLE_PICTURES,
  SAMPLE_PICTURES_ASK,
  SAMPLE_GOT,
  SAMPLE_CHART,
  SAMPLE_RETRIED,
  SAMPLE_SENT,
  SAMPLE_LONG,
  SAMPLE_LONG_ASK,
  SAMPLE_LONG_CAME,
  SAMPLE_LONG_SAID,
  SAMPLE_SHELL,
  SAMPLE_SHELL_ASK,
  SAMPLE_SHELL_CAME,
  SAMPLE_SHELL_SAID,
  SAMPLE_ROOM,
  SAMPLE_ROUTINE,
  SAMPLE_CHANGED_DAY,
  SAMPLE_FOUND_DAY,
  SAMPLE_FOUND_NONE,
  SAMPLE_PAST,
  SAMPLE_PAST_NEAR,
  SAMPLE_PAST_NEWEST,
  SAMPLE_GLANCED_FACTS,
  SAMPLE_GLANCED_ROUTINES,
  SAMPLE_GLANCED_SKILLS,
  SAMPLE_LEARNED_DAY,
  SAMPLE_ROUTINES,
  SAMPLE_FACTS,
  SAMPLE_MEMORY,
  SAMPLE_NO_MATCH,
  SAMPLE_NO_USAGE,
  SAMPLE_USAGE,
  SAMPLE_PC_PERSONA,
  SAMPLE_SITE_ICONS,
  sampleBody,
  SAMPLE_REFUSED,
  SAMPLE_SKILL,
  SAMPLE_SKILLS,
  SAMPLE_VAULT,
  sampleRoutines,
  sampleSkills,
  SAMPLE_ROUTINE_TOLD,
  SAMPLE_TEXT,
  SAMPLE_THINK,
  SAMPLE_PERSONA,
  SAMPLE_PERSONA_ASK,
  SAMPLE_TRAFFIC_ASK,
  SAMPLE_TRAFFIC_ASKED,
  SAMPLE_TRAFFIC_TOLD,
  sampleBacklog,
  SAMPLE_CODE_ASK,
  SAMPLE_CODE_BLOCKS,
  SAMPLE_CODE_TEXT,
  SAMPLE_LINK_ASK,
  SAMPLE_LINK_BLOCKS,
  SAMPLE_LINK_TEXT,
  sampleTyped,
  SAMPLE_QUOTE_ANSWERS,
  SAMPLE_QUOTE_ASK,
  SAMPLE_QUOTE_TEXT,
  SAMPLE_WRAP_ASK,
  SAMPLE_WRAP_BLOCKS,
  SAMPLE_WRAP_TEXT,
} from "./sample";
import {
  SAMPLE_BARE_SETTINGS,
  SAMPLE_SETTINGS,
  settingsPage,
  settingsRefusal,
  type KeptSettings,
} from "./samplesettings";
import {
  deviceRows,
  devicesAfter,
  SAMPLE_DEVICES,
  SAMPLE_NO_DEVICES,
  type SampleDevices,
} from "./sampledevices";
import {
  runnersAfter,
  runnersRow,
  SAMPLE_NO_RUNNERS,
  SAMPLE_RUNNERS,
  type SampleRunners,
} from "./samplerunners";

export const REPLY_DELAY_MS = 150;

const LANGUAGE_ROW = "language";

const IDLE: ScreenState = {
  mode: "idle",
  url: null,
  asked: null,
  login: null,
  card: null,
  picker: null,
};

const BROWSER_ASKS: ReadonlyMap<string, ScreenState> = new Map([
  [SAMPLE_FILL_ASK, { ...IDLE, mode: "agent", card: SAMPLE_FILL }],
  [SAMPLE_KEPT_ASK, { ...IDLE, mode: "agent", card: SAMPLE_KEPT }],
  [SAMPLE_SITE_LOGIN_ASK, { ...IDLE, mode: "agent", login: SAMPLE_SITE_LOGIN }],
  [
    SAMPLE_PAGE_ASK,
    { ...IDLE, mode: "agent", url: SAMPLE_PAGE_URL, asked: SAMPLE_PAGE },
  ],
]);

export type FakePc = {
  readonly quiet: boolean;
  readonly bare: boolean;
  readonly away: boolean;
  readonly removed: number | null;
  readonly later: string | null;
  readonly backlog: number;
  readonly more: number;
  readonly silent: boolean;
  readonly drops: number | null;
  readonly grows: number;
  readonly channels: number;
  readonly keeps: number;
  readonly hops: number | null;
};

type Drop = { readonly after: number; readonly done: () => void };

export const PLAIN_PC: FakePc = {
  quiet: false,
  bare: false,
  away: false,
  removed: null,
  later: null,
  backlog: 0,
  more: 0,
  silent: false,
  drops: null,
  grows: 0,
  channels: 0,
  keeps: 0,
  hops: null,
};

const RUNS: readonly {
  readonly asked: string;
  readonly card: Ask;
  readonly came: Came | null;
  readonly said: string;
}[] = [
  { asked: SAMPLE_CARD_ASK, card: SAMPLE_CARD, came: null, said: SAMPLE_SENT },
  {
    asked: SAMPLE_SHELL_ASK,
    card: SAMPLE_SHELL,
    came: SAMPLE_SHELL_CAME,
    said: SAMPLE_SHELL_SAID,
  },
  {
    asked: SAMPLE_LONG_ASK,
    card: SAMPLE_LONG,
    came: SAMPLE_LONG_CAME,
    said: SAMPLE_LONG_SAID,
  },
];

const HOPS: readonly (string | null)[] = [SAMPLE_CHANNEL.topic, null];

type Told = Map<string | null, readonly LinkEvent[]>;

const REMEMBERED: ReadonlySet<LinkEvent["kind"]> = new Set<LinkEvent["kind"]>([
  "line",
  "from",
  "ask",
  "decided",
  "lapsed",
  "ran",
  "failed",
  "retried",
  "form",
  "formClosed",
  "job",
  "jobNow",
]);

function idOf(
  item: VaultItem & { readonly kind: "secret" },
  id: string | null,
): Pick<typeof item, "username" | "label"> {
  const username = id === null ? item.username : id.trim() || null;
  return { username, label: username ?? "토큰" };
}

function backlogLine(
  { speaker, text }: SampleSaid,
  id: string,
  at: number,
): LinkEvent {
  return {
    kind: "line",
    line: {
      id,
      speaker,
      origin: null,
      text,
      files: [],
      blocks: plainBlocks(text),
      at,
      quote: null,
    },
  };
}

function recalledFor(
  topic: string | null,
  said: readonly LinkEvent[],
): readonly LinkEvent[] {
  return [
    { kind: "recalling" },
    { kind: "topic", topic },
    ...said,
    { kind: "recalled" },
  ];
}

function channelInfo(channel: From): TopicInfo {
  return {
    id: channel.topic,
    name: channel.name,
    preview: null,
    lastAt: null,
    unread: false,
    instructions: "",
  };
}

export function fakeLink(
  talk: readonly string[] = [],
  pc: FakePc = PLAIN_PC,
  drop: Drop | null = null,
  told: Told = new Map(),
): Link {
  const receivers = new Set<(event: LinkEvent) => void>();
  let count = 0;
  const waiting = new Set<number>();
  let failed = false;
  let asking = false;
  let screen: ScreenState = IDLE;
  let routines: RoutineList = pc.bare
    ? { ...SAMPLE_ROUTINES, routines: [], broken: [] }
    : sampleRoutines(pc.more);
  let skill = SAMPLE_SKILL;
  let skills: SkillList = pc.bare
    ? { ...SAMPLE_SKILLS, skills: [], broken: [] }
    : sampleSkills(pc.more);
  let vault: VaultList = pc.bare
    ? { ...SAMPLE_VAULT, items: [] }
    : SAMPLE_VAULT;
  let connectors: ConnectorList = initialConnectors(pc.bare);
  let loginEnds: ConnectorList = connectors;
  let memory: MemoryList = pc.bare
    ? { ...SAMPLE_MEMORY, facts: [], parts: [] }
    : SAMPLE_MEMORY;
  let devices: SampleDevices = pc.bare ? SAMPLE_NO_DEVICES : SAMPLE_DEVICES;
  let runners: SampleRunners = pc.bare ? SAMPLE_NO_RUNNERS : SAMPLE_RUNNERS;
  let kept: KeptSettings = pc.bare ? SAMPLE_BARE_SETTINGS : SAMPLE_SETTINGS;

  function rowsOf(part: SettingsPart): readonly SettingsRow[] | null {
    if (part === "sub_sessions") {
      return [runnersRow(runners)];
    }
    return part === "devices" ? deviceRows(devices) : null;
  }

  let held: SamplePage = SAMPLE_PAGE_START;
  const split = new Set<string>();

  function inEnglish(): boolean {
    return kept[LANGUAGE_ROW] === "en";
  }

  function answer(event: LinkEvent) {
    if (!pc.quiet) {
      setTimeout(() => tell(event), REPLY_DELAY_MS);
    }
    return true;
  }

  function listSkills(list: SkillList) {
    skills = list;
    return answer({ kind: "skills", list });
  }

  function listVault(list: VaultList) {
    vault = { ...list, note: null };
    return answer({ kind: "vault", list });
  }

  function showConnectors(kept: ConnectorList): boolean {
    return listConnectors({
      kept,
      sent: localizedConnectors(kept, inEnglish()),
    });
  }

  function beginLogin(item: string, ends: ConnectorList): boolean {
    loginEnds = { ...ends, login: null };
    return showConnectors({
      ...connectors,
      login: loginGoing(item, item === "add", inEnglish()),
    });
  }

  function listConnectors(next: {
    readonly kept: ConnectorList;
    readonly sent: ConnectorList;
  }) {
    connectors = next.kept;
    return answer({ kind: "connectors", list: next.sent });
  }

  function listRoutines(list: RoutineList) {
    routines = list;
    return answer({ kind: "routines", list });
  }

  function show(next: ScreenState) {
    screen = next;
    tell({ kind: "screen", said: { kind: "state", state: screen } });
  }

  function browserAsked(text: string): boolean {
    const next = BROWSER_ASKS.get(text);
    if (next === undefined) {
      return false;
    }
    show(next);
    return true;
  }

  function browserAnswered() {
    show(IDLE);
    setTimeout(() => {
      const said =
        lastAsked === SAMPLE_FILL_ASK ? SAMPLE_FILLED : SAMPLE_BROWSER_DONE;
      broadcast("assistant", said, plainBlocks(said), null);
      tell({ kind: "working", busy: false });
    }, REPLY_DELAY_MS);
  }

  function heldPage(said: unknown) {
    const field = (name: string): unknown => Reflect.get(Object(said), name);
    const kind = field("kind");
    if (kind === "mouse" && field("event") === "down") {
      const spot = sampleSpot(Number(field("y")));
      held = {
        ...held,
        checked: spot === "check" ? !held.checked : held.checked,
        typing: spot === "name",
      };
      if (spot === "go") {
        show({
          ...screen,
          picker: {
            id: `dialog@${String(field("x"))},${String(field("y"))}`,
            kind: "dialog",
            asks: true,
            message: SAMPLE_CONFIRM,
            value: null,
          },
        });
      }
      if (spot === "city") {
        show({
          ...screen,
          picker: {
            id: `select@${String(field("x"))},${String(field("y"))}`,
            kind: "select",
            selected: held.city,
            options: SAMPLE_CITIES.map((label, n) => ({
              id: String(n),
              label,
              disabled: false,
            })),
          },
        });
      }
    } else if (kind === "text" && held.typing) {
      held = { ...held, name: held.name + String(field("text")) };
    } else if (
      kind === "key" &&
      field("event") === "down" &&
      field("key") === "Backspace" &&
      held.typing
    ) {
      held = { ...held, name: Array.from(held.name).slice(0, -1).join("") };
    } else if (kind === "pick") {
      const value = field("value");
      held = {
        ...held,
        city: typeof value === "number" ? value : held.city,
        sent: held.sent || field("accept") === true,
      };
      show({ ...screen, picker: null });
    }
  }

  let lastAsked = "";
  let topics: readonly TopicInfo[] =
    pc.channels === 0 ? [] : SAMPLE_CHANNELS.map(channelInfo);
  let topic: string | null = null;
  let nextTopic = 0;
  let defaultInstructions = "";

  function tell(event: LinkEvent) {
    if (REMEMBERED.has(event.kind)) {
      told.set(topic, [...(told.get(topic) ?? []), event]);
    }
    for (const receive of receivers) {
      receive(event);
    }
  }

  function tellTopics() {
    tell({
      kind: "topics",
      list: topics,
      defaultUnread: false,
      arranges: true,
      instructs: true,
      defaultInstructions,
    });
  }

  function showTopic(next: string | null) {
    topic = next;
    const said =
      told.get(next) ??
      sampleBacklog(next === null ? 0 : pc.channels).map((line, index) =>
        backlogLine(
          { ...line, text: `${nameOf(next)} ${line.text}` },
          `${String(next)}-${String(index)}`,
          Date.now(),
        ),
      );
    told.set(next, said);
    for (const receive of receivers) {
      for (const event of [
        { kind: "again" },
        { kind: "topic", topic: next },
        ...said,
        { kind: "live", at: Date.now() },
      ] satisfies readonly LinkEvent[]) {
        receive(event);
      }
    }
  }

  function nameOf(id: string | null): string {
    return topics.find((one) => one.id === id)?.name ?? "";
  }

  function broadcast(
    speaker: Line["speaker"],
    text: string,
    blocks: readonly Block[],
    quote: Quote | null,
    files: readonly string[] = [],
    origin: Origin | null = null,
  ) {
    count += 1;
    tell({
      kind: "line",
      line: {
        id: String(count),
        speaker,
        origin,
        text,
        files: files.map((name) => ({ id: `${String(count)}/${name}`, name })),
        blocks,
        at: Date.now(),
        quote,
      },
    });
  }

  function heard(speaker: Line["speaker"], text: string, origin: Origin) {
    broadcast(speaker, text, plainBlocks(text), null, [], origin);
  }

  function heardElsewhere() {
    tell({ kind: "named", channel: "slack", place: "C1", room: SAMPLE_ROOM });
    const slack = { channel: "slack", place: "C1", alsoTo: null };
    heard("owner", SAMPLE_TRAFFIC_ASKED, slack);
    heard("assistant", SAMPLE_TRAFFIC_TOLD, slack);
    heard("assistant", SAMPLE_ROUTINE_TOLD, {
      channel: ROUTINE,
      place: SAMPLE_ROUTINE,
      alsoTo: "telegram",
    });
  }

  let activeJob: {
    readonly id: string;
    readonly started: number;
    readonly steps: readonly {
      readonly id: string;
      readonly at: number;
      readonly said: string;
    }[];
    shown: number;
    timers: readonly ReturnType<typeof setTimeout>[];
  } | null = null;

  let stopTimer: ReturnType<typeof setTimeout> | null = null;

  function clearActiveJob() {
    if (stopTimer !== null) {
      clearTimeout(stopTimer);
      stopTimer = null;
    }
    if (activeJob === null) {
      return;
    }
    for (const timer of activeJob.timers) {
      clearTimeout(timer);
    }
    activeJob = null;
  }

  function inChannel(event: LinkEvent) {
    tell({ kind: "from", from: SAMPLE_CHANNEL, event });
  }

  function askedInChannel() {
    count += 1;
    inChannel({
      kind: "line",
      line: {
        id: String(count),
        speaker: "assistant",
        origin: null,
        text: SAMPLE_CHANNEL_TOLD,
        files: [],
        blocks: plainBlocks(SAMPLE_CHANNEL_TOLD),
        at: Date.now(),
        quote: null,
      },
    });
    waiting.add(SAMPLE_CHANNEL_CARD.id);
    inChannel({ kind: "ask", ask: SAMPLE_CHANNEL_CARD });
  }

  function handOff(limited: boolean) {
    clearActiveJob();
    const id = "sample-job";
    const started = Date.now();
    tell({
      kind: "job",
      job: {
        id,
        title: SAMPLE_JOB_TITLE,
        brief: SAMPLE_JOB_BRIEF,
        at: started,
        ended: null,
        ran: null,
      },
    });
    broadcast("assistant", SAMPLE_JOB_TOLD, plainBlocks(SAMPLE_JOB_TOLD), null);
    tell({ kind: "working", busy: false });
    const steps = SAMPLE_JOB_STEPS.map((said, index) => ({
      id: String(index),
      at: started + (index + 1) * SAMPLE_JOB_STEP_MS,
      said,
    }));
    const current: {
      readonly id: string;
      readonly started: number;
      readonly steps: readonly {
        readonly id: string;
        readonly at: number;
        readonly said: string;
      }[];
      shown: number;
      timers: readonly ReturnType<typeof setTimeout>[];
    } = {
      id,
      started,
      steps,
      shown: 0,
      timers: [],
    };
    activeJob = current;
    const news = (shown: number, ended: number | null) => {
      current.shown = shown;
      tell({
        kind: "jobNow",
        now: {
          id,
          started,
          steps: steps.slice(0, shown),
          count: shown,
          ended:
            ended === null
              ? null
              : {
                  at: ended,
                  finished: !limited,
                  stopped: false,
                  limit: limited ? { resets: ended + SAMPLE_LIMIT_MS } : null,
                },
          ran: SAMPLE_JOB_RAN,
        },
      });
    };
    news(0, null);
    const stepTimers = steps.map((_, index) => {
      const shown = index + 1;
      return setTimeout(() => {
        if (activeJob === current) {
          news(shown, null);
        }
      }, shown * SAMPLE_JOB_STEP_MS);
    });
    const end = (steps.length + 1) * SAMPLE_JOB_STEP_MS;
    const endTimer = setTimeout(() => {
      if (activeJob !== current) {
        return;
      }
      activeJob = null;
      news(steps.length, started + end);
      const back = limited ? SAMPLE_JOB_LIMITED : SAMPLE_JOB_BACK;
      broadcast("assistant", back, plainBlocks(back), null);
    }, end);
    current.timers = [...stepTimers, endTimer];
  }

  let untold = talk;

  function talkAlong() {
    const [first, ...rest] = untold;
    untold = rest;
    if (first !== undefined && link.say(first, null, [], "first")) {
      setTimeout(talkAlong, REPLY_DELAY_MS * 2);
    }
  }

  const link: Link = {
    open(receive) {
      receivers.add(receive);
      receive({
        kind: "persona",
        persona: pc.silent
          ? { ...SAMPLE_PC_PERSONA, language: "" }
          : SAMPLE_PC_PERSONA,
      });
      setTimeout(() => {
        told.delete(null);
        if (topics.length > 0) {
          tellTopics();
        }
        for (const said of sampleBacklog(pc.backlog)) {
          broadcast(said.speaker, said.text, plainBlocks(said.text), null);
        }
        receive({ kind: "live", at: Date.now() });
      }, REPLY_DELAY_MS);
      if (drop !== null) {
        setTimeout(() => {
          if (receivers.has(receive)) {
            drop.done();
            tell({ kind: "closed" });
          }
        }, drop.after);
      }
      const { hops, later } = pc;
      if (hops !== null) {
        for (const [nth, next] of HOPS.entries()) {
          setTimeout(
            () => {
              if (receivers.has(receive)) {
                showTopic(next);
              }
            },
            hops * (nth + 1),
          );
        }
      }
      if (later !== null) {
        setTimeout(() => {
          kept = { ...kept, [LANGUAGE_ROW]: later };
          tell({
            kind: "persona",
            persona: { ...SAMPLE_PC_PERSONA, language: later },
          });
        }, REPLY_DELAY_MS * 4);
      }
      setTimeout(talkAlong, REPLY_DELAY_MS);
      return () => {
        receivers.delete(receive);
      };
    },
    say(text, quote, carried, id) {
      const files = carried.map((file) => file.name);
      tell({ kind: "taken", id });
      if (carried.length > 0) {
        tell({
          kind: "kept",
          files: carried.map(({ id, name }) => ({
            id,
            path: `${String(count + 1)}/${name}`,
          })),
        });
      }
      broadcast("owner", text, sampleTyped(text), quote, files);
      tell({ kind: "working", busy: true });
      if (text === SAMPLE_THINK) {
        return true;
      }
      setTimeout(() => {
        if (text === SAMPLE_FAILURE_ASK) {
          failed = true;
          tell({
            kind: "failed",
            failure: "busy",
            detail: SAMPLE_FAILURE_DETAIL,
          });
          tell({ kind: "working", busy: false });
          return;
        }
        if (text === SAMPLE_FORM_ASK) {
          asking = true;
          tell({ kind: "form", form: SAMPLE_FORM });
          return;
        }
        if (text === SAMPLE_PLUG_ASK) {
          tell({ kind: "form", form: SAMPLE_PLUG });
          return;
        }
        if (browserAsked(text)) {
          lastAsked = text;
          return;
        }
        if (text === SAMPLE_PERSONA_ASK) {
          tell({ kind: "persona", persona: SAMPLE_PERSONA });
          tell({ kind: "working", busy: false });
          return;
        }
        if (text === SAMPLE_JOB_ASK || text === SAMPLE_JOB_LIMIT_ASK) {
          handOff(text === SAMPLE_JOB_LIMIT_ASK);
          return;
        }
        if (text === SAMPLE_TRAFFIC_ASK) {
          heardElsewhere();
          tell({ kind: "working", busy: false });
          return;
        }
        if (text === SAMPLE_CHANNEL_ASK) {
          askedInChannel();
          tell({ kind: "working", busy: false });
          return;
        }
        const run = RUNS.find((one) => one.asked === text);
        if (run !== undefined) {
          waiting.add(run.card.id);
          tell({ kind: "ask", ask: run.card });
          return;
        }
        if (text === SAMPLE_FILES_ASK) {
          const said = SAMPLE_FILES_TEXT;
          broadcast("assistant", said, plainBlocks(said), null, SAMPLE_FILES);
        } else if (text === SAMPLE_PICTURES_ASK) {
          const said = SAMPLE_FILES_TEXT;
          broadcast(
            "assistant",
            said,
            plainBlocks(said),
            null,
            SAMPLE_PICTURES,
          );
        } else if (files.length > 0) {
          broadcast("assistant", SAMPLE_GOT, plainBlocks(SAMPLE_GOT), null);
        } else if (text === SAMPLE_ASK) {
          broadcast("assistant", SAMPLE_TEXT, SAMPLE_BLOCKS, null);
        } else if (text === SAMPLE_CODE_ASK) {
          broadcast("assistant", SAMPLE_CODE_TEXT, SAMPLE_CODE_BLOCKS, null);
        } else if (text === SAMPLE_LINK_ASK) {
          broadcast("assistant", SAMPLE_LINK_TEXT, SAMPLE_LINK_BLOCKS, null);
        } else if (text === SAMPLE_QUOTE_ASK) {
          broadcast(
            "assistant",
            SAMPLE_QUOTE_TEXT,
            sampleTyped(SAMPLE_QUOTE_TEXT),
            null,
          );
          for (const said of SAMPLE_QUOTE_ANSWERS) {
            broadcast("owner", said, sampleTyped(said), {
              by: "assistant",
              text: SAMPLE_QUOTE_TEXT,
              at: 0,
            });
          }
        } else if (text === SAMPLE_WRAP_ASK) {
          broadcast("assistant", SAMPLE_WRAP_TEXT, SAMPLE_WRAP_BLOCKS, null);
        } else {
          broadcast("assistant", `${text}?`, sampleTyped(`${text}?`), null);
        }
        tell({ kind: "working", busy: false });
      }, REPLY_DELAY_MS);
      return true;
    },
    decide(id, ok) {
      if (!waiting.delete(id)) {
        return false;
      }
      if (id === SAMPLE_CHANNEL_CARD.id) {
        setTimeout(() => {
          inChannel({ kind: "decided", id, ok });
          if (ok) {
            inChannel({ kind: "ran", id, came: null });
          }
        }, REPLY_DELAY_MS);
        return true;
      }
      setTimeout(() => {
        tell({ kind: "decided", id, ok });
        if (!ok) {
          tell({ kind: "working", busy: false });
          return;
        }
        const run = RUNS.find((one) => one.card.id === id);
        const said = run?.said ?? SAMPLE_SENT;
        setTimeout(() => {
          tell({ kind: "ran", id, came: run?.came ?? null });
          broadcast("assistant", said, plainBlocks(said), null);
          tell({ kind: "working", busy: false });
        }, REPLY_DELAY_MS);
      }, REPLY_DELAY_MS);
      return true;
    },
    answerForm(id, values) {
      if (!asking || id !== SAMPLE_FORM.id) {
        return false;
      }
      asking = false;
      setTimeout(() => {
        tell({
          kind: "formClosed",
          id,
          said: values === null ? SAMPLE_FORM_LATER : SAMPLE_FORM_KEPT,
        });
        tell({ kind: "working", busy: false });
      }, REPLY_DELAY_MS);
      return true;
    },
    watchScreen() {
      setTimeout(() => show(screen), 0);
      return true;
    },
    nextFrame() {
      setTimeout(() => {
        if (screen.asked !== null || screen.mode === "owner") {
          tell({
            kind: "screen",
            said: {
              kind: "frame",
              picture:
                screen.mode === "owner" ? sampleHeldPage(held) : SAMPLE_PICTURE,
            },
          });
        }
      }, REPLY_DELAY_MS);
      return true;
    },
    glance() {
      return answer({
        kind: "glance",
        glance: {
          coming: routines.routines
            .flatMap((row) =>
              row.next === null
                ? []
                : [{ id: row.id, title: row.name, under: row.next }],
            )
            .filter((_, n) => n < SAMPLE_GLANCED_ROUTINES),
          learned: memory.facts.flatMap((row, n) =>
            n < SAMPLE_GLANCED_FACTS
              ? [{ id: row.id, title: row.text, under: SAMPLE_LEARNED_DAY }]
              : [],
          ),
          changed: skills.skills.flatMap((row, n) =>
            n < SAMPLE_GLANCED_SKILLS
              ? [
                  {
                    id: row.name,
                    title: row.name,
                    under: n === 0 ? SAMPLE_CHANGED_DAY : null,
                  },
                ]
              : [],
          ),
        },
      });
    },
    find(query, before) {
      const words = query.trim().toLowerCase().split(/\s+/);
      const typed = query.trim() !== "" && !pc.bare;
      const hits = SAMPLE_PAST_NEWEST.flatMap(({ id, nth, line }) => {
        const said = line.text.toLowerCase();
        const from = said.indexOf(words[0] ?? "");
        return typed && words.every((word) => said.indexOf(word) >= 0)
          ? [
              {
                id: line.id,
                record: id,
                nth,
                who: line.speaker === "owner" ? "나" : SAMPLE_PERSONA.name,
                text: line.text,
                marks: [{ from, to: from + (words[0] ?? "").length }],
                day: SAMPLE_FOUND_DAY,
              },
            ]
          : [];
      });
      return answer({
        kind: "found",
        query,
        before,
        found: { hits, next: null, none: SAMPLE_FOUND_NONE, failed: null },
      });
    },
    past(id, toward) {
      const at = SAMPLE_PAST.findIndex((said) => said.id === id);
      const from =
        toward === "after" ? at + 1 : Math.max(0, at - SAMPLE_PAST_NEAR);
      const to =
        toward === "before"
          ? at
          : Math.min(SAMPLE_PAST.length, at + 1 + SAMPLE_PAST_NEAR);
      return answer({
        kind: "past",
        id,
        toward,
        run: {
          lines: SAMPLE_PAST.filter((_, n) => n >= from && n < to),
          older:
            toward !== "after" && from > 0
              ? (SAMPLE_PAST[from]?.id ?? null)
              : null,
          newer:
            toward !== "before" && to < SAMPLE_PAST.length
              ? (SAMPLE_PAST[to - 1]?.id ?? null)
              : null,
          failed: null,
        },
      });
    },
    routines() {
      return listRoutines(routines);
    },
    turnRoutine(id, on) {
      return listRoutines({
        ...routines,
        routines: routines.routines.map((row) =>
          row.id === id
            ? {
                ...row,
                on,
                next: on
                  ? (SAMPLE_ROUTINES.routines.find((was) => was.id === id)
                      ?.next ?? null)
                  : null,
              }
            : row,
        ),
      });
    },
    removeRoutine(id) {
      return listRoutines({
        ...routines,
        routines: routines.routines.filter((row) => row.id !== id),
      });
    },
    skills() {
      if (!pc.bare) {
        answer({ kind: "siteIcons", icons: SAMPLE_SITE_ICONS });
      }
      return listSkills(skills);
    },
    skill(name) {
      return answer({
        kind: "skill",
        name,
        skill: name === skill.name ? skill : null,
        changed: false,
        refused: null,
      });
    },
    changeSkill(name, base, text) {
      const refused = text.trim() === "" ? SAMPLE_REFUSED : null;
      if (refused === null) {
        skill = { ...skill, text, body: sampleBody(text), base: `${base}+` };
      }
      return answer({
        kind: "skill",
        name,
        skill,
        changed: refused === null,
        refused,
      });
    },
    removeSkill(name) {
      return listSkills({
        ...skills,
        skills: skills.skills.filter((row) => row.name !== name),
      });
    },
    memory(query) {
      const found = query.trim();
      const facts = memory.facts.filter((row) => row.text.includes(found));
      const list: MemoryList = {
        ...memory,
        query: found,
        facts,
        parts: found === "" ? memory.parts : [],
        empty: found === "" ? memory.empty : SAMPLE_NO_MATCH,
      };
      return answer({ kind: "memory", list });
    },
    fact(id) {
      const row = memory.facts.find((one) => one.id === id);
      const sample = SAMPLE_FACTS.get(id);
      const fact =
        sample === undefined
          ? row === undefined
            ? null
            : { ...row, heard: [], around: [] }
          : {
              ...sample,
              around: sample.around.filter(
                (around) =>
                  around.undo === null || !split.has(around.undo.fact),
              ),
            };
      return answer({ kind: "fact", id, fact });
    },
    usage(span) {
      const usage = pc.bare
        ? { ...SAMPLE_NO_USAGE, span }
        : { ...SAMPLE_USAGE, span };
      return answer({ kind: "usage", usage });
    },
    settings(part) {
      const page = settingsPage(part, kept, null, pc.bare);
      return answer({
        kind: "settings",
        page: { ...page, rows: rowsOf(part) ?? page.rows },
      });
    },
    setSetting(part, row, value) {
      if (part === "sub_sessions") {
        runners = runnersAfter(runners, row, value);
        return this.settings(part);
      }
      if (part === "devices") {
        devices = devicesAfter(devices, row, value);
        return this.settings(part);
      }
      const note = settingsRefusal(row, value);
      if (note === null) {
        kept = { ...kept, [row]: value.trim() };
      }
      if (note === null && row === LANGUAGE_ROW) {
        tell({
          kind: "persona",
          persona: { ...SAMPLE_PC_PERSONA, language: value },
        });
      }
      if (note === null && (row === "theme" || row === "look")) {
        tell({
          kind: "persona",
          persona: {
            ...SAMPLE_PC_PERSONA,
            theme: kept["theme"] ?? "acorn",
            look: kept["look"] ?? "system",
          },
        });
      }
      return answer({
        kind: "settings",
        page: settingsPage(part, kept, note, pc.bare),
      });
    },
    vault() {
      if (!pc.bare) {
        answer({ kind: "siteIcons", icons: SAMPLE_SITE_ICONS });
      }
      return listVault(vault);
    },
    changeSecret(name, hosts, id, value) {
      const cleaned = hosts
        .map((host) => host.trim().toLowerCase())
        .filter((host) => host !== "");
      const key = `secret:${name}`;
      const found = vault.items.find(
        (item) => item.kind === "secret" && item.name === name,
      );
      if (cleaned.length === 0 || cleaned.some((host) => !host.includes("."))) {
        const note: VaultNote = {
          item: key,
          field: "hosts",
          text: "api.example.com처럼 호스트 이름만 쉼표로 구분해 적어 주세요",
        };
        return answer({ kind: "vault", list: { ...vault, note } });
      }
      if (found?.kind === "secret") {
        const existing = new Set(found.hosts);
        if (
          value.trim() === "" &&
          cleaned.some((host) => !existing.has(host))
        ) {
          const note: VaultNote = {
            item: key,
            field: "value",
            text: "새 주소를 추가하려면 값을 다시 입력해 주세요",
          };
          return answer({ kind: "vault", list: { ...vault, note } });
        }
      }
      return listVault({
        ...vault,
        items: vault.items.map((item) =>
          item.kind === "secret" && item.name === name
            ? { ...item, hosts: cleaned, ...idOf(item, id) }
            : item,
        ),
      });
    },
    forgetSecret(name) {
      return listVault({
        ...vault,
        items: vault.items.filter(
          (item) => !(item.kind === "secret" && item.name === name),
        ),
      });
    },
    changeSite(name, site, id, _password, trusted) {
      const label = site.trim();
      if (label === "") {
        const note: VaultNote = {
          item: name,
          field: "label",
          text: "이름을 입력해 주세요",
        };
        return answer({ kind: "vault", list: { ...vault, note } });
      }
      const nextId = id.trim();
      const target = vault.items.find(
        (item) => item.kind === "site" && item.id === name,
      );
      return listVault({
        ...vault,
        items: vault.items.map((item) => {
          if (item.kind !== "site") {
            return item;
          }
          if (item.id === name) {
            const allowTrust = trusted && (item.trusted || item.canTrust);
            return {
              ...item,
              site: label,
              username: nextId === "" ? null : nextId,
              account: nextId === "" ? "아이디 없는 계정" : nextId,
              trusted: allowTrust,
              detail: allowTrust
                ? "자동으로 로그인해요"
                : "로그인할 때마다 승인을 요청해요",
            };
          }
          if (target?.kind === "site" && item.host === target.host) {
            return { ...item, site: label };
          }
          return item;
        }),
      });
    },
    unlinkSite(name) {
      return listVault({
        ...vault,
        items: vault.items.filter(
          (item) => !(item.kind === "site" && item.id === name),
        ),
      });
    },
    connectors() {
      if (!pc.bare) {
        answer({ kind: "siteIcons", icons: SAMPLE_CONNECTOR_ICONS });
      }
      return answer({
        kind: "connectors",
        list: localizedConnectors(connectors, inEnglish()),
      });
    },
    addConnector(input) {
      const next = fakeAddConnector(connectors, input, inEnglish());
      const signs =
        input.signsIn && !input.byProgram && input.token.trim() === "";
      return next.sent.note === null && signs
        ? beginLogin("add", next.kept)
        : listConnectors(next);
    },
    connectorLogin(step) {
      const { login } = connectors;
      if (step.kind === "start") {
        const item = `mcp:${step.name}`;
        return beginLogin(item, signedIn(connectors, item));
      }
      if (step.kind === "card") {
        return beginLogin(cardItem(step.id), connectors);
      }
      if (step.kind === "cancel" || login === null) {
        return showConnectors({ ...connectors, login: null });
      }
      if (login.item === cardItem(SAMPLE_PLUG.id) && comesBack(step.address)) {
        tell({
          kind: "formClosed",
          id: SAMPLE_PLUG.id,
          said: SAMPLE_PLUG_KEPT,
        });
        tell({ kind: "working", busy: false });
      }
      return showConnectors(
        comesBack(step.address)
          ? loginEnds
          : { ...connectors, login: loginUnfound(login, inEnglish()) },
      );
    },
    changeConnector(input) {
      return listConnectors(
        fakeChangeConnector(connectors, input, inEnglish()),
      );
    },
    removeConnector(name) {
      return listConnectors(fakeRemoveConnector(connectors, name, inEnglish()));
    },
    setScriptConnectorAsk(name, ask) {
      return listConnectors(
        fakeSetScriptAsk(connectors, name, ask, inEnglish()),
      );
    },
    removeScriptConnector(name) {
      return listConnectors(
        fakeRemoveScriptConnector(connectors, name, inEnglish()),
      );
    },
    watched: () => true,
    notices: () => true,
    openTopic(next) {
      setTimeout(() => showTopic(next), REPLY_DELAY_MS);
      return true;
    },
    recall: () => false,
    addTopic(name) {
      const trimmed = name.trim();
      if (trimmed === "") {
        return false;
      }
      nextTopic += 1;
      const id = `topic-${String(nextTopic)}`;
      topics = [...topics, channelInfo({ topic: id, name: trimmed })];
      setTimeout(() => {
        tellTopics();
        showTopic(id);
      }, REPLY_DELAY_MS);
      return true;
    },
    removeTopic(id) {
      topics = topics.filter((item) => item.id !== id);
      setTimeout(() => {
        tellTopics();
        if (topic === id) {
          showTopic(null);
        }
      }, REPLY_DELAY_MS);
      return true;
    },
    instructTopic(id, _before, instructions) {
      defaultInstructions = id === null ? instructions : defaultInstructions;
      topics = topics.map((item) =>
        item.id === id ? { ...item, instructions } : item,
      );
      setTimeout(tellTopics, REPLY_DELAY_MS);
      return true;
    },
    arrangeTopics(ids) {
      topics = inOrder(topics, ids);
      setTimeout(tellTopics, REPLY_DELAY_MS);
      return true;
    },
    splitAlias(id) {
      memory = withoutAlias(memory, id);
      return true;
    },
    splitGroupName(id) {
      memory = withoutGroupName(memory, id);
      return true;
    },
    leaveGroup(entity, group) {
      memory = withoutMember(memory, entity, group);
      return true;
    },
    splitFact(id) {
      split.add(id);
      const taken = [...SAMPLE_FACTS.values()]
        .flatMap((page) => page.around)
        .find((around) => around.undo?.fact === id);
      if (taken !== undefined) {
        memory = {
          ...memory,
          facts: [
            { id, text: taken.text, learned: taken.when, subject: "" },
            ...memory.facts,
          ],
        };
      }
      return true;
    },
    forgetFact(id) {
      memory = withoutFact(memory, id);
      return true;
    },
    toScreen(line) {
      if (screen === IDLE) {
        return false;
      }
      const said: unknown = JSON.parse(line);
      const kind = Reflect.get(Object(said), "kind");
      if (kind === "take") {
        show({ ...screen, mode: "waiting" });
        setTimeout(() => show({ ...screen, mode: "owner" }), REPLY_DELAY_MS);
      } else if (kind === "give") {
        held = SAMPLE_PAGE_START;
        browserAnswered();
      } else if (screen.mode === "owner") {
        heldPage(said);
      } else {
        browserAnswered();
      }
      return true;
    },
    retry() {
      if (!failed) {
        return false;
      }
      failed = false;
      setTimeout(() => {
        tell({ kind: "retried" });
        tell({ kind: "working", busy: true });
        setTimeout(() => {
          broadcast(
            "assistant",
            SAMPLE_RETRIED,
            plainBlocks(SAMPLE_RETRIED),
            null,
          );
          tell({ kind: "working", busy: false });
        }, REPLY_DELAY_MS);
      }, REPLY_DELAY_MS);
      return true;
    },
    readFile(path, at) {
      const picture = path.endsWith(".png");
      const data = picture ? SAMPLE_CHART : "JVBERi0xLjc=";
      setTimeout(() => {
        tell({
          kind: "piece",
          path,
          at,
          size: sizeOf(data),
          modified: 1,
          data,
        });
      }, REPLY_DELAY_MS);
      return true;
    },
    stopJob(id) {
      if (activeJob === null || activeJob.id !== id) {
        return false;
      }
      const stopped = activeJob;
      clearActiveJob();
      stopTimer = setTimeout(() => {
        stopTimer = null;
        tell({
          kind: "jobNow",
          now: {
            id: stopped.id,
            started: stopped.started,
            steps: stopped.steps.slice(0, stopped.shown),
            count: stopped.shown,
            ended: { at: Date.now(), finished: false, stopped: true },
            ran: SAMPLE_JOB_RAN,
          },
        });
      }, REPLY_DELAY_MS);
      return true;
    },
    close() {
      clearActiveJob();
      receivers.clear();
    },
  };
  return link;
}

export const FAKE_SEAL = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

const FAKE_ADDRESS = "100.88.12.7:47100";

export const FAKE_PC: Pc = {
  key: "fake-pc",
  name: "서재 PC",
  addresses: [FAKE_ADDRESS],
};

const READABLE = /^dotori:\/\/\S+#\S+$/;

export function fakePairing(
  first: Pc | null = FAKE_PC,
  talk: readonly string[] = [],
  pc: FakePc = PLAIN_PC,
): Pairing {
  let kept: readonly Pc[] = first === null ? [] : [first];
  let dropped = false;
  const told: Told = new Map();

  let forgot = false;

  function recall(topic?: string | null): readonly LinkEvent[] | null {
    if (topic !== undefined) {
      const said = told.get(topic);
      return said === undefined ? null : recalledFor(topic, said);
    }
    return pc.keeps === 0 || forgot
      ? null
      : recalledFor(
          null,
          sampleBacklog(pc.keeps).map((line, index) =>
            backlogLine(line, String(index + 1), Date.now()),
          ),
        );
  }

  function soon<T>(value: T, after = REPLY_DELAY_MS): Promise<T> {
    return new Promise((done) => setTimeout(() => done(value), after));
  }

  return {
    kept: () => Promise.resolve(kept),
    seal: () => Promise.resolve(FAKE_SEAL),
    recall,
    forget() {
      forgot = true;
      told.clear();
      return Promise.resolve();
    },
    keep(pcs) {
      kept = pcs;
      return Promise.resolve();
    },
    join(code) {
      return soon(
        READABLE.test(code)
          ? { kind: "joined", pc: FAKE_PC }
          : { kind: "failed", why: "unreadable" },
      );
    },
    open() {
      if (pc.removed !== null) {
        return soon({ kind: "removed" }, pc.removed);
      }
      if (pc.away) {
        return soon({ kind: "failed", why: WAITS_IT_OUT });
      }
      const after = dropped ? null : pc.drops;
      const done = () => {
        dropped = true;
      };
      return Promise.resolve({
        kind: "opened",
        link: fakeLink(
          talk,
          dropped ? { ...pc, backlog: pc.backlog + pc.grows } : pc,
          after === null ? null : { after, done },
          told,
        ),
        address: FAKE_ADDRESS,
      });
    },
  };
}
